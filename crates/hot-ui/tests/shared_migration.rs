//! Carrying a kept value over to the types declared after a reload keeps what it shares. A
//! value with shared references holds little memory and can have billions of parts: a list of
//! 2,048 references to one list of 2,048 references to one list of 2,048 structs is three lists
//! and a struct. Checking it for stale types, checking a migrated field against its declared
//! type and migrating it each visit a shared part once and share the result, so their work is
//! what the value holds, not what it would be written out.

#![cfg(feature = "vm")]

mod common;
use common::*;

use std::rc::Rc;
use std::time::{Duration, Instant};

use hot_ui::{EvalLimits, HotEngine, HotVal};

fn engine(modules: &[(&str, &str)]) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    for (name, src) in modules {
        if let Err(errs) = e.upsert_module(name, src) {
            panic!("{name}: {errs:?}");
        }
    }
    e
}

fn upsert(e: &mut HotEngine, name: &str, src: &str) {
    if let Err(errs) = e.upsert_module(name, src) {
        panic!("{name}: {errs:?}");
    }
}

const LINE_V1: &str = "#[derive(Default)]\npub struct Line { pub qty: u32 }\n";
const LINE_V2: &str = "#[derive(Default)]\npub struct Line { pub qty: u32, pub note: String }\n";

/// A cart whose grid is `outer` references to one list of `middle` references to one list of
/// `inner` references to one line.
fn cart(outer: usize, middle: usize, inner: usize) -> String {
    format!(
        "use crate::types::Line;\n\
         pub struct Cart {{ pub grid: Vec<Vec<Vec<Line>>> }}\n\
         pub fn make() -> Cart {{ let a = vec![Line {{ qty: 3 }}; {inner}]; let b = vec![a; {middle}]; Cart {{ grid: vec![b; {outer}] }} }}\n"
    )
}

/// The grid of a migrated cart, and the line at its first corner.
fn grid(v: &HotVal) -> (&[HotVal], String) {
    let HotVal::Struct(c) = v else {
        panic!("a cart: {v:?}")
    };
    let HotVal::List(grid) = &c.fields[0].1 else {
        panic!("a grid")
    };
    let HotVal::List(b) = &grid[0] else {
        panic!("a row")
    };
    let HotVal::List(a) = &b[0] else {
        panic!("a column")
    };
    (grid, format!("{:?}", a[0]))
}

fn same(a: &HotVal, b: &HotVal) -> bool {
    matches!((a, b), (HotVal::List(x), HotVal::List(y)) if Rc::ptr_eq(x, y))
}

#[test]
fn a_migrated_value_shares_what_the_kept_value_shared() {
    let mut e = engine(&[("types", LINE_V1), ("cart", &cart(2, 64, 64))]);
    let v = call_data(&e, "cart", "make", vec![]).expect("the cart is made");
    upsert(&mut e, "types", LINE_V2);
    let checked = e
        .with_types(|t| t.migrate_checked(&v))
        .expect("the cart migrates")
        .expect("the line was stale");
    let plain = e.migrate_value(&v);
    for migrated in [&checked, &plain] {
        let (grid, line) = grid(migrated);
        assert_eq!(line, "Line { qty: 3, note: \"\" }");
        assert_eq!(grid.len(), 2);
        assert!(
            same(&grid[0], &grid[1]),
            "the two rows are one list, as before"
        );
    }
}

#[test]
fn a_kept_value_with_billions_of_parts_is_checked_and_migrated_quickly() {
    let mut e = engine(&[("types", LINE_V1), ("cart", &cart(2048, 2048, 2048))]);
    let v = call_data(&e, "cart", "make", vec![]).expect("the cart is made");
    upsert(&mut e, "types", LINE_V2);
    let start = Instant::now();
    let checked = e
        .with_types(|t| t.migrate_checked(&v))
        .expect("the cart migrates")
        .expect("the line was stale");
    let plain = e.migrate_value(&v);
    let (_, line) = grid(&checked);
    assert_eq!(line, "Line { qty: 3, note: \"\" }");
    let (_, line) = grid(&plain);
    assert_eq!(line, "Line { qty: 3, note: \"\" }");
    // A value that holds no stale type, with 8.6 billion parts, is found current.
    assert!(!e.with_types(|t| t.is_stale(&checked)));
    let took = start.elapsed();
    assert!(took < Duration::from_secs(2), "took {took:?}");
}
