//! A bare `None` in a pattern is `Option::None`, as in Rust, not a new binding named `None`
//! that matches anything: with or without glob imports in the file, in `match`, `if let`,
//! `matches!` and nested patterns.

#![cfg(feature = "vm")]

mod common;
use common::*;

use hot_ui::{EvalLimits, HotEngine};

fn engine(modules: &[(&str, &str)]) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    for (name, src) in modules {
        if let Err(errs) = e.upsert_module(name, src) {
            panic!("{name}: {errs:?}");
        }
    }
    e
}

const BODY: &str = "
pub fn first(x: Option<i64>) -> i64 { match x { None => -1, Some(v) => v } }
pub fn if_let(x: Option<i64>) -> i64 { if let None = x { -1 } else { 1 } }
pub fn is_none(x: Option<i64>) -> bool { matches!(x, None) }
pub fn nested(x: (Option<i64>, i64)) -> i64 { match x { (None, n) => n, (Some(v), _) => v } }
pub fn all() -> Vec<i64> {
    vec![
        first(Some(7)), first(None),
        if_let(Some(7)), if_let(None),
        is_none(Some(7)) as i64, is_none(None) as i64,
        nested((Some(7), 2)), nested((None, 2)),
    ]
}
";

#[test]
fn a_bare_none_pattern_matches_only_none() {
    let e = engine(&[("m", BODY)]);
    assert_eq!(show_data(&e, "m", "all"), "[7, -1, 1, -1, 0, 1, 7, 2]");
}

#[test]
fn a_bare_none_pattern_matches_only_none_in_a_file_with_a_glob_import() {
    let e = engine(&[
        ("other", "pub fn helper() -> i64 { 0 }\n"),
        ("m", &format!("use crate::other::*;\n{BODY}")),
    ]);
    assert_eq!(show_data(&e, "m", "all"), "[7, -1, 1, -1, 0, 1, 7, 2]");
}

#[test]
fn a_none_the_file_imports_by_name_is_what_it_imports() {
    let e = engine(&[
        ("modes", "pub enum Mode { None, Some }\n"),
        (
            "m",
            "use crate::modes::Mode;\nuse crate::modes::Mode::None;\n\
             pub fn name(m: Mode) -> i64 { match m { None => 0, Mode::Some => 1 } }\n\
             pub fn all() -> Vec<i64> { vec![name(Mode::None), name(Mode::Some)] }\n",
        ),
    ]);
    assert_eq!(show_data(&e, "m", "all"), "[0, 1]");
}
