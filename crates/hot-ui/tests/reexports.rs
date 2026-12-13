//! A name a loaded module brings in from outside the engine with a `use` is a name of that
//! module for whoever reaches it through the module (a named import, a rename, a glob, a chain
//! of modules, a full path): it stands for the external path it was imported from, and that
//! path, plus whatever follows, is what the host is asked for.

#![cfg(feature = "vm")]

mod common;
use common::*;

use hot_ui::{EvalLimits, HostTable, HotEngine, HotVal, RtVal};

fn engine(modules: &[(&str, &str)]) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    for (name, src) in modules {
        if let Err(errs) = e.upsert_module(name, src) {
            panic!("{name}: {errs:?}");
        }
    }
    e
}

fn says(t: &mut HostTable<Data>, path: &str, what: &'static str) {
    t.register_fn_exact(
        path,
        move |_: Vec<RtVal<Data>>, _: &mut hot_ui::Ctx<'_, Data>| {
            Ok(RtVal::Data(HotVal::str(what)))
        },
    );
}

/// A host that answers only the external paths, each exactly.
fn host() -> Data {
    Data::with_host(|t| {
        says(t, "kit::Button::new", "kit button");
        says(t, "web::Button::new", "web button");
        says(t, "kit::theme::accent", "accent");
        says(t, "kit::make", "made");
        t.register_const_exact("kit::ACCENT", HotVal::str("accent const"));
    })
}

const UI: &str = r#"
pub use kit::Button;
pub use kit::theme;
pub use kit::make;
pub use kit::ACCENT;
pub fn own() -> i64 { 1 }
"#;

/// The imports `compile_all` reports for `module`, as `(line, message)`.
fn reported(e: &HotEngine, module: &str) -> Vec<(u32, String)> {
    match e.compile_all(module) {
        Ok(_) => Vec::new(),
        Err(ds) => ds.into_iter().map(|d| (d.line, d.message)).collect(),
    }
}

#[test]
fn a_reexported_external_name_stands_for_its_external_path() {
    let page = r#"
use ui::Button;
use ui::Button as B;
use ui::make;
use ui::ACCENT;
pub fn named() -> String { Button::new() }
pub fn renamed() -> String { B::new() }
pub fn by_path() -> String { ui::Button::new() }
pub fn module_by_path() -> String { ui::theme::accent() }
pub fn function() -> String { make() }
pub fn constant() -> String { ACCENT }
pub fn typed(b: Button) -> Button { b }
"#;
    let e = engine(&[("ui", UI), ("page", page)]);
    assert_eq!(reported(&e, "page"), []);
    let h = host();
    for (f, want) in [
        ("named", "kit button"),
        ("renamed", "kit button"),
        ("by_path", "kit button"),
        ("module_by_path", "accent"),
        ("function", "made"),
        ("constant", "accent const"),
    ] {
        assert_eq!(call_on(&e, &h, "page", f), format!("{want:?}"), "{f}");
    }
    let v = e
        .call(
            &h,
            "page",
            "typed",
            vec![RtVal::Data(HotVal::str("b"))],
            None,
            None,
            &mut (),
        )
        .map(|v| v.into_hot().unwrap_or(HotVal::Unit));
    assert_eq!(v, Ok(HotVal::str("b")));
}

#[test]
fn a_glob_of_a_reexporting_module_asks_for_the_external_path() {
    let page = "use ui::*;\npub fn f() -> String { Button::new() }\n\
                pub fn g() -> String { make() }";
    let e = engine(&[("ui", UI), ("page", page)]);
    assert_eq!(call_on(&e, &host(), "page", "f"), "\"kit button\"");
    assert_eq!(call_on(&e, &host(), "page", "g"), "\"made\"");
}

#[test]
fn a_chain_of_reexports_reaches_the_first_external_path() {
    let mid = "pub use kit::Button;";
    let top = "pub use mid::Button;";
    let page = "use top::Button;\npub fn f() -> String { Button::new() }\n\
                pub fn g() -> String { top::Button::new() }";
    let e = engine(&[("mid", mid), ("top", top), ("page", page)]);
    assert_eq!(reported(&e, "page"), []);
    for f in ["f", "g"] {
        assert_eq!(call_on(&e, &host(), "page", f), "\"kit button\"", "{f}");
    }
}

#[test]
fn what_a_module_neither_declares_nor_imports_still_fails_at_the_import() {
    let page = "use ui::Nothing;\npub fn f() -> i64 { ui::own::x() }";
    let e = engine(&[("ui", UI), ("page", page)]);
    let got = reported(&e, "page");
    assert_eq!(got.len(), 1, "{got:?}");
    assert_eq!(got[0].0, 1);
    assert!(
        got[0]
            .1
            .contains("unresolved import `ui::Nothing`: module `ui` has no `Nothing`"),
        "{got:?}"
    );
    let d = call_on(&e, &host(), "page", "f");
    assert!(d.contains("`own` is not a module or a type"), "{d}");
}

#[test]
fn two_globs_bringing_one_name_from_two_external_paths_are_ambiguous() {
    let other = "pub use web::Button;";
    let same = "pub use kit::Button;";
    let page = "use ui::*;\nuse other::*;\npub fn f() -> String { Button::new() }";
    let e = engine(&[("ui", UI), ("other", other), ("page", page)]);
    let d = call_on(&e, &host(), "page", "f");
    assert!(d.contains("`Button` is ambiguous"), "{d}");
    // The same external path through both globs is one name.
    let page = "use ui::*;\nuse same::*;\npub fn f() -> String { Button::new() }";
    let e = engine(&[("ui", UI), ("same", same), ("page", page)]);
    assert_eq!(call_on(&e, &host(), "page", "f"), "\"kit button\"");
}

#[test]
fn a_name_only_an_external_glob_can_supply_stands_for_that_glob() {
    // `ui` re-exports everything of `kit`: the engine cannot know what `kit` holds, so a name
    // reached through `ui` that nothing else answers stands for `kit::<name>`.
    let ui = "pub use kit::*;\npub use web::Button as WebButton;\npub fn own() -> i64 { 1 }";
    let page = "use ui::Button;\nuse ui::WebButton;\npub fn f() -> String { Button::new() }\n\
                pub fn g() -> String { WebButton::new() }\npub fn h() -> i64 { ui::own() }";
    let e = engine(&[("ui", ui), ("page", page)]);
    assert_eq!(reported(&e, "page"), []);
    for (f, want) in [("f", "\"kit button\""), ("g", "\"web button\""), ("h", "1")] {
        assert_eq!(call_on(&e, &host(), "page", f), want, "{f}");
    }
    // Two external globs: the engine cannot tell which holds the name.
    let two = "pub use kit::*;\npub use web::*;";
    let page = "use two::Button;\npub fn f() -> String { Button::new() }";
    let e = engine(&[("two", two), ("page", page)]);
    let got = reported(&e, "page");
    assert!(
        got.len() == 1 && got[0].1.contains("kit::*") && got[0].1.contains("web::*"),
        "{got:?}"
    );
}

#[test]
fn changing_or_removing_the_reexport_relinks_the_importer() {
    let page = "use ui::Button;\npub fn f() -> String { Button::new() }";
    let mut e = engine(&[("ui", "pub use kit::Button;"), ("page", page)]);
    let h = host();
    assert_eq!(call_on(&e, &h, "page", "f"), "\"kit button\"");
    e.upsert_module("ui", "pub use web::Button;")
        .expect("upserts");
    assert_eq!(call_on(&e, &h, "page", "f"), "\"web button\"");
    assert!(e.remove_module("ui"));
    let d = call_on(&e, &h, "page", "f");
    assert!(!d.contains("button\""), "{d}");
    e.upsert_module("ui", "pub use kit::Button;")
        .expect("upserts");
    assert_eq!(call_on(&e, &h, "page", "f"), "\"kit button\"");
}

#[test]
fn a_host_miss_through_a_reexport_names_the_external_path() {
    let h = Data::with_host(|t| says(t, "other::Button::new", "other"));
    let page = "use ui::Button;\npub fn f() -> String { Button::new() }\n\
                pub fn g() -> String { ui::Button::new() }";
    let e = engine(&[("ui", UI), ("page", page)]);
    for (f, written) in [("f", "Button::new"), ("g", "ui::Button::new")] {
        let d = call_on(&e, &h, "page", f);
        assert!(
            d.contains(&format!("unknown function `{written}`")) && d.contains("kit::Button"),
            "{f}: {d}"
        );
    }
}
