//! A `use` that does not resolve is one diagnostic, at that `use`, and changes nothing else: the
//! module's other imports keep their own state and the names they bring in resolve. Only a name
//! found nowhere may mention a glob that does not resolve, as a note on its own diagnostic.

#![cfg(feature = "vm")]

mod common;

use common::*;
use hot_ui::{EvalLimits, HotDiagnostic, HotEngine};

const HELPERS: &str = "pub fn twice(n: i64) -> i64 { n * 2 }\npub fn half(n: i64) -> i64 { n / 2 }";
const LIB: &str = "pub struct Thing { pub n: i64 }";

fn engine(modules: &[(&str, &str)]) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    for (name, src) in modules {
        if let Err(errs) = e.upsert_module(name, src) {
            panic!("{name}: {errs:?}");
        }
    }
    e
}

/// The diagnostics `compile_all` reports for `module`, as `(line, message)`.
fn reported(e: &HotEngine, module: &str) -> Vec<(u32, String)> {
    match e.compile_all(module) {
        Ok(_) => Vec::new(),
        Err(ds) => ds.into_iter().map(|d| (d.line, d.message)).collect(),
    }
}

fn only_at(e: &HotEngine, module: &str, lines: &[u32], says: &str) {
    let got = reported(e, module);
    let at: Vec<u32> = got.iter().map(|(l, _)| *l).collect();
    assert_eq!(at, lines, "{module}: {got:?}");
    for (_, m) in &got {
        assert!(m.contains(says), "{module}: {got:?}");
    }
}

#[test]
fn a_glob_that_does_not_resolve_leaves_the_other_imports_alone() {
    let page = "use lib::prelude::*;\nuse helpers::twice;\npub fn f() -> i64 { twice(2) }";
    let e = engine(&[("helpers", HELPERS), ("lib", LIB), ("page", page)]);
    assert_eq!(
        reported(&e, "page"),
        [(
            1,
            "unresolved import `lib::prelude::*`: module `lib` has no `prelude`".to_string()
        )]
    );
    assert_eq!(show_data(&e, "page", "f"), "4");
}

#[test]
fn two_globs_that_do_not_resolve_are_two_diagnostics_and_nothing_else() {
    let page = "use lib::prelude::*;\nuse lib::extra::*;\nuse helpers::twice;\n\
                pub fn f() -> i64 { twice(3) }";
    let e = engine(&[("helpers", HELPERS), ("lib", LIB), ("page", page)]);
    assert_eq!(
        reported(&e, "page"),
        [
            (
                1,
                "unresolved import `lib::prelude::*`: module `lib` has no `prelude`".to_string()
            ),
            (
                2,
                "unresolved import `lib::extra::*`: module `lib` has no `extra`".to_string()
            ),
        ]
    );
    assert_eq!(show_data(&e, "page", "f"), "6");
}

#[test]
fn a_working_glob_beside_a_failing_one_still_brings_its_names_in() {
    let page = "use lib::prelude::*;\nuse helpers::*;\npub fn f() -> i64 { twice(4) + half(4) }";
    let e = engine(&[("helpers", HELPERS), ("lib", LIB), ("page", page)]);
    only_at(
        &e,
        "page",
        &[1],
        "`lib::prelude::*`: module `lib` has no `prelude`",
    );
    assert_eq!(show_data(&e, "page", "f"), "10");
}

#[test]
fn a_failing_glob_in_a_module_others_import_from_stays_in_that_module() {
    let mid = "use lib::prelude::*;\npub use helpers::twice;\npub fn own() -> i64 { 1 }";
    let by_name = "use mid::twice;\npub fn f() -> i64 { twice(5) }";
    let by_glob = "use mid::*;\npub fn f() -> i64 { twice(5) + own() }";
    let e = engine(&[
        ("helpers", HELPERS),
        ("lib", LIB),
        ("mid", mid),
        ("by_name", by_name),
        ("by_glob", by_glob),
    ]);
    only_at(
        &e,
        "mid",
        &[1],
        "`lib::prelude::*`: module `lib` has no `prelude`",
    );
    only_at(&e, "by_name", &[], "");
    only_at(&e, "by_glob", &[], "");
    assert_eq!(show_data(&e, "by_name", "f"), "10");
    assert_eq!(show_data(&e, "by_glob", "f"), "11");
}

#[test]
fn a_single_import_that_does_not_resolve_does_not_taint_its_neighbours() {
    let page = "use helpers::missing;\nuse helpers::twice;\nuse lib::Thing;\n\
                pub fn f() -> i64 { twice(Thing { n: 3 }.n) }";
    let e = engine(&[("helpers", HELPERS), ("lib", LIB), ("page", page)]);
    only_at(&e, "page", &[1], "module `helpers` has no `missing`");
    assert_eq!(show_data(&e, "page", "f"), "6");
}

#[test]
fn a_name_found_nowhere_notes_the_glob_that_does_not_resolve() {
    let src = "use lib::prelude::*;\nuse helpers::twice;\npub fn g() -> i64 { thrice(2) }";
    let e = engine(&[("helpers", HELPERS), ("lib", LIB), ("page", src)]);
    let d = fails_data(&e, "page", "g");
    assert_eq!((d.line, d.col), place_of(src, "thrice(2)"), "{d}");
    assert!(d.message.contains("`thrice`"), "{d}");
    assert!(!d.message.contains("unresolved import"), "{d}");
    let note = d.hint.clone().unwrap_or_default();
    assert!(
        note.contains("use lib::prelude::*") && note.contains("module `lib` has no `prelude`"),
        "{d:?}"
    );
    // A name the module does resolve says nothing about the glob.
    let ok = "use lib::prelude::*;\nuse helpers::twice;\npub fn g() -> i64 { twice(no_such) }";
    let e = engine(&[("helpers", HELPERS), ("lib", LIB), ("page", ok)]);
    let d: HotDiagnostic = fails_data(&e, "page", "g");
    assert!(d.message.contains("no_such"), "{d}");
}

#[test]
fn a_glob_of_a_module_that_is_not_loaded_is_silent_until_a_name_needs_it() {
    // `use missing::*;` may name a host module or one not upserted yet: no diagnostic for the
    // `use` itself.
    let src = "use missing::*;\nuse helpers::twice;\npub fn f() -> i64 { twice(1) }\n\
               pub fn g() -> i64 { thrice(2) }";
    let mut e = engine(&[("helpers", HELPERS), ("page", src)]);
    only_at(&e, "page", &[], "");
    assert_eq!(show_data(&e, "page", "f"), "2");
    // A name found nowhere, when that glob is the only place it could come from, says so.
    let d = fails_data(&e, "page", "g");
    let note = d.hint.clone().unwrap_or_default();
    assert!(
        note.contains("use missing::*") && note.contains("no module `missing` is loaded"),
        "{d:?}"
    );
    // Once the module arrives, the glob brings the name in.
    e.upsert_module("missing", "pub fn thrice(n: i64) -> i64 { n * 3 }")
        .expect("upserts");
    assert_eq!(show_data(&e, "page", "g"), "6");
}
