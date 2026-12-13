//! Which item a name means when both the engine and the host table could answer it. Names
//! resolve in the engine first, as Rust resolves them (a local, an item of the module, an
//! import, the module tree); the host answers only a path nothing in the engine names: by the
//! path it was registered at, then at a registered path that agrees with its qualifier (see
//! `host_qualifiers.rs`). Guest code is never
//! redirected to a host function because of how a name is spelled.

#![cfg(feature = "vm")]

mod common;
use common::*;

use hot_ui::{EvalLimits, HotEngine, HotVal, RtVal};

fn engine_with(modules: &[(&str, &str)]) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    for (name, src) in modules {
        e.upsert_module(name, src).expect("upserts");
    }
    e
}

fn host() -> Data {
    Data::with_host(|t| {
        let s = |v: &'static str| {
            move |_: Vec<RtVal<Data>>, _: &mut hot_ui::Ctx<'_, Data>| {
                Ok(RtVal::Data(HotVal::str(v)))
            }
        };
        t.register_fn("Other::make", s("host alias"));
        t.register_fn("make_exact", s("host exact"));
        t.register_fn("Counter::new", s("host ctor"));
        t.register_fn("theme::accent", s("host accent"));
        t.register_fn("shout", s("host shout"));
        t.register_const("brand::LIMIT", HotVal::str("host const"));
        t.register_const("EXACT", HotVal::str("host exact const"));
        t.register_const("brand::NAME", HotVal::str("host name"));
    })
}

const LIB: &str = r#"
pub fn make() -> i64 { 7 }
pub fn make_exact() -> i64 { 8 }
pub const LIMIT: i64 = 3;
pub const EXACT: i64 = 4;
pub struct Counter { pub n: i64 }
impl Counter {
    pub fn new() -> Counter { Counter { n: 0 } }
    pub fn bump(mut self) -> Counter { self.n += 1; self }
    pub fn get(&self) -> i64 { self.n }
}
pub fn inside() -> i64 { Counter::new().bump().n }
"#;

#[test]
fn a_method_declared_in_another_module_runs_on_a_value_of_its_type() {
    let user = r#"
use a::Counter;
pub fn outside() -> i64 { Counter::new().bump().n }
pub fn by_ref() -> i64 { let c = Counter::new().bump().bump(); c.get() }
pub fn by_path() -> i64 { a::Counter::new().bump().get() }
"#;
    let e = engine_with(&[("a", LIB), ("b", user)]);
    assert_eq!(show_data(&e, "a", "inside"), "1");
    assert_eq!(show_data(&e, "b", "outside"), "1");
    assert_eq!(show_data(&e, "b", "by_ref"), "2");
    assert_eq!(show_data(&e, "b", "by_path"), "1");
}

#[test]
fn an_imported_or_declared_item_is_not_shadowed_by_the_host() {
    let user = r#"
use a::{make, make_exact, Counter, LIMIT, EXACT};
pub fn alias() -> i64 { make() }
pub fn exact() -> i64 { make_exact() }
pub fn ctor() -> i64 { Counter::new().bump().get() }
pub fn limit() -> i64 { LIMIT }
pub fn exact_const() -> i64 { EXACT }
pub fn by_path() -> i64 { a::make() + a::LIMIT }
fn shout() -> i64 { 9 }
pub fn declared() -> i64 { shout() }
const NAME: i64 = 5;
pub fn declared_const() -> i64 { NAME }
"#;
    let e = engine_with(&[("a", LIB), ("b", user)]);
    let h = host();
    for (f, want) in [
        ("alias", "7"),
        ("exact", "8"),
        ("ctor", "1"),
        ("limit", "3"),
        ("exact_const", "4"),
        ("by_path", "10"),
        ("declared", "9"),
        ("declared_const", "5"),
    ] {
        assert_eq!(call_on(&e, &h, "b", f), want, "{f}");
    }
}

#[test]
fn an_import_from_a_module_not_loaded_yet_does_not_reach_the_host() {
    // `make` is imported from `a`, which has not arrived: the call fails naming the import,
    // and runs `a::make` once `a` is upserted; the host's `Other::make` never answers it.
    let user =
        "use a::make;\npub fn f() -> i64 { make() }\nuse a::LIMIT;\npub fn g() -> i64 { LIMIT }";
    let mut e = engine_with(&[("b", user)]);
    let h = host();
    for f in ["f", "g"] {
        let out = call_on(&e, &h, "b", f);
        assert!(
            !out.contains("host const") && !out.contains("host alias"),
            "{f}: {out}"
        );
        assert!(out.starts_with("b.rs:"), "{f}: {out}");
    }
    e.upsert_module("a", LIB).expect("upserts");
    assert_eq!(call_on(&e, &h, "b", "f"), "7");
    assert_eq!(call_on(&e, &h, "b", "g"), "3");
}

#[test]
fn the_host_answers_names_nothing_in_the_engine_names() {
    let user = r#"
pub fn by_alias() -> String { accent() }
pub fn by_path() -> String { theme::accent() }
pub fn by_tail() -> String { app::theme::accent() }
pub fn by_const_alias() -> String { NAME }
pub fn ctor() -> String { Counter::new() }
"#;
    let e = engine_with(&[("b", user)]);
    let h = host();
    for (f, want) in [
        ("by_alias", "\"host accent\""),
        ("by_path", "\"host accent\""),
        ("by_tail", "\"host accent\""),
        ("by_const_alias", "\"host name\""),
        ("ctor", "\"host ctor\""),
    ] {
        assert_eq!(call_on(&e, &h, "b", f), want, "{f}");
    }
}

#[test]
fn a_path_into_an_engine_module_without_the_item_is_not_sent_to_an_alias() {
    // `a` is loaded and has no `shout`: the path names the engine, so the host's bare `shout`
    // does not answer it.
    let user = "pub fn f() -> String { a::shout() }";
    let e = engine_with(&[("a", LIB), ("b", user)]);
    let out = call_on(&e, &host(), "b", "f");
    assert!(
        out.contains("cannot resolve `a::shout`") && !out.contains("host"),
        "{out}"
    );
}
