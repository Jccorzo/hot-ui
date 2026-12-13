//! The qualifier of a qualified path is never ignored: `A::f` is answered by a host item only
//! when the item's registered path agrees with what was written (the same path, a longer path
//! that ends with it, or a shorter one it ends with). `TypeA::f` never reaches a function
//! registered as `TypeB::f`. A one-segment name keeps its last-segment alias.

#![cfg(feature = "vm")]

mod common;
use common::*;

use hot_ui::{EvalLimits, HostTable, HotEngine, HotVal, RtVal};

fn engine_with(modules: &[(&str, &str)]) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    for (name, src) in modules {
        e.upsert_module(name, src).expect("upserts");
    }
    e
}

fn says(t: &mut HostTable<Data>, path: &str, what: &'static str) {
    t.register_fn(
        path,
        move |_: Vec<RtVal<Data>>, _: &mut hot_ui::Ctx<'_, Data>| {
            Ok(RtVal::Data(HotVal::str(what)))
        },
    );
}

fn run(src: &str, h: &Data, f: &str) -> String {
    call_on(&engine_with(&[("page", src)]), h, "page", f)
}

#[test]
fn a_type_qualified_call_is_not_answered_by_another_types_function() {
    for registered in ["Camera::default", "scene::Camera::default"] {
        let h = Data::with_host(|t| says(t, registered, "orbit"));
        let src = "pub fn wrong() -> String { Vault::default() }\n\
                   pub fn right() -> String { Camera::default() }";
        let out = run(src, &h, "wrong");
        assert!(!out.contains("orbit\""), "{registered}: {out}");
        assert!(
            out.contains("unknown function `Vault::default`")
                && out.contains(&format!("the host has `{registered}`")),
            "{registered}: {out}"
        );
        assert_eq!(run(src, &h, "right"), "\"orbit\"", "{registered}");
    }
    // `new` is no different: a constructor registered for one type is not every type's.
    let h = Data::with_host(|t| says(t, "Counter::new", "counter"));
    let out = run("pub fn f() -> String { AnyType::new() }", &h, "f");
    assert!(
        out.contains("unknown function `AnyType::new`") && out.contains("`Counter::new`"),
        "{out}"
    );
}

#[test]
fn a_qualified_path_reaches_a_host_item_that_agrees_with_what_was_written() {
    let h = Data::with_host(|t| {
        says(t, "kit::button::Button::new", "button");
        says(t, "app::theme::accent", "accent");
        says(t, "theme::tint", "tint");
        says(t, "rgb", "rgb");
    });
    let src = r#"
pub fn shorter() -> String { Button::new() }
pub fn middle() -> String { button::Button::new() }
pub fn module_shorter() -> String { theme::accent() }
pub fn longer() -> String { app::theme::tint() }
pub fn global() -> String { gpui::rgb() }
pub fn one_segment() -> String { accent() }
"#;
    for (f, want) in [
        ("shorter", "button"),
        ("middle", "button"),
        ("module_shorter", "accent"),
        ("longer", "tint"),
        ("global", "rgb"),
        ("one_segment", "accent"),
    ] {
        assert_eq!(run(src, &h, f), format!("{want:?}"), "{f}");
    }
    // A qualifier that disagrees is refused, whether it names a module or a type.
    for (src, written) in [
        ("pub fn f() -> String { other::accent() }", "other::accent"),
        ("pub fn f() -> String { Toggle::new() }", "Toggle::new"),
        ("pub fn f() -> String { web::tint() }", "web::tint"),
    ] {
        let out = run(src, &h, "f");
        assert!(
            out.contains(&format!("unknown function `{written}`")),
            "{written}: {out}"
        );
    }
}

#[test]
fn a_name_brought_in_by_use_or_an_alias_asks_the_host_for_the_real_path() {
    let h = Data::with_host(|t| {
        says(t, "Other::new", "other");
        says(t, "Orbit::new", "orbit");
        says(t, "kit::Button::new", "button");
    });
    let src = r#"
use kit::Button as B;
use scene::Orbit;
type O = scene::Orbit;
pub fn renamed() -> String { B::new() }
pub fn imported() -> String { Orbit::new() }
pub fn aliased() -> String { O::new() }
"#;
    for (f, want) in [
        ("renamed", "button"),
        ("imported", "orbit"),
        ("aliased", "orbit"),
    ] {
        assert_eq!(run(src, &h, f), format!("{want:?}"), "{f}");
    }
    // An alias of a type the host has nothing for is not answered by another type's `new`.
    let out = run(
        "type W = Widget;\npub fn f() -> String { W::new() }",
        &h,
        "f",
    );
    assert!(
        !out.contains("\"other\"") && !out.contains("\"orbit\""),
        "{out}"
    );
}

#[test]
fn several_host_items_that_agree_with_a_path_are_a_diagnostic_naming_them() {
    let h = Data::with_host(|t| {
        says(t, "a::Button::new", "a");
        says(t, "b::Button::new", "b");
    });
    let out = run("pub fn f() -> String { Button::new() }", &h, "f");
    assert!(
        out.contains("`Button::new`")
            && out.contains("`a::Button::new`")
            && out.contains("`b::Button::new`"),
        "{out}"
    );
    assert_eq!(
        run("pub fn f() -> String { b::Button::new() }", &h, "f"),
        "\"b\""
    );
}

#[test]
fn host_consts_follow_the_same_rule() {
    let h = Data::with_host(|t| {
        t.register_const("ui::Color::RED", HotVal::str("red"));
        t.register_const("brand::NAME", HotVal::str("name"));
    });
    let src = r#"
pub fn shorter() -> String { Color::RED }
pub fn longer() -> String { app::brand::NAME }
pub fn one_segment() -> String { NAME }
pub fn other_type() -> String { Paint::RED }
"#;
    for (f, want) in [
        ("shorter", "\"red\""),
        ("longer", "\"name\""),
        ("one_segment", "\"name\""),
    ] {
        assert_eq!(run(src, &h, f), want, "{f}");
    }
    assert!(!run(src, &h, "other_type").contains("\"red\""));
}
