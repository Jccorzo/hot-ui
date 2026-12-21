//! A closure without `move` shares the locals it changes with its function, as in Rust: a
//! change made by the closure is seen by the function and the other way round, whether the
//! closure is called directly, by a builtin method (`.for_each`, `.retain`, ..), or nested in
//! another closure. A `move` closure keeps a copy.

#![cfg(feature = "vm")]

mod common;
use common::*;

use hot_ui::{EvalLimits, HotEngine, HotVal};

fn engine(src: &str) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("m", src).expect("upserts");
    e
}

fn int(e: &HotEngine, f: &str) -> i64 {
    match call_data(e, "m", f, Vec::new()) {
        Ok(HotVal::Int(n)) => n,
        other => panic!("{f}: {other:?}"),
    }
}

#[test]
fn a_closure_changes_the_variable_of_its_function() {
    let e = engine(
        r#"
pub fn probe() -> i64 {
    let mut n = 0;
    let mut bump = |by: i64| { n += by; };
    bump(2);
    bump(3);
    n
}
pub fn counter() -> i64 {
    let mut n = 0;
    let mut next = || { n += 1; n };
    let a = next();
    let b = next();
    a * 10 + b
}
"#,
    );
    assert_eq!(int(&e, "probe"), 5);
    assert_eq!(int(&e, "counter"), 12);
}

#[test]
fn nested_closures_share_the_variable() {
    let e = engine(
        r#"
pub fn nested() -> i64 {
    let mut total = 0;
    let mut outer = |k: i64| {
        let mut inner = |j: i64| { total += j * k; };
        inner(1);
        inner(2);
        total += 100;
    };
    outer(1);
    outer(10);
    total
}
"#,
    );
    assert_eq!(int(&e, "nested"), 3 + 30 + 200);
}

#[test]
fn a_change_after_the_closure_is_made_is_seen_inside() {
    let e = engine(
        r#"
pub fn later() -> i64 {
    let mut base = 1;
    let mut seen = 0;
    let mut look = || { seen = base * 10; };
    look();
    base = 7;
    look();
    seen
}
"#,
    );
    assert_eq!(int(&e, "later"), 70);
}

#[test]
fn a_move_closure_keeps_its_copy() {
    let e = engine(
        r#"
pub fn moved() -> i64 {
    let mut n = 1;
    let read = move || n * 10;
    n = 5;
    let mut bump = || { n += 1; };
    bump();
    read() + n
}
"#,
    );
    assert_eq!(int(&e, "moved"), 10 + 6);
}

#[test]
fn builtin_methods_run_closures_that_change_captures() {
    let e = engine(
        r#"
pub fn for_each() -> i64 {
    let xs = vec![1, 2, 3, 4];
    let mut total = 0;
    xs.iter().for_each(|x| total += *x);
    total
}
pub fn retain_counts() -> i64 {
    let mut xs = vec![1, 2, 3, 4, 5, 6];
    let mut seen = 0;
    xs.retain(|x| { seen += 1; *x % 2 == 0 });
    seen * 100 + xs.len() as i64
}
pub fn map_counts() -> i64 {
    let mut calls = 0;
    let ys: Vec<i64> = (0..4).map(|i| { calls += 1; i * 2 }).collect();
    calls * 100 + ys.iter().sum::<i64>()
}
pub fn struct_field() -> i64 {
    let mut acc = Acc { total: 0, seen: Vec::new() };
    let mut add = |v: i64| { acc.total += v; acc.seen.push(v); };
    add(4);
    add(5);
    acc.total * 10 + acc.seen.len() as i64
}
#[derive(Clone, Debug, Default)]
pub struct Acc { pub total: i64, pub seen: Vec<i64> }
"#,
    );
    assert_eq!(int(&e, "for_each"), 10);
    assert_eq!(int(&e, "retain_counts"), 603);
    assert_eq!(int(&e, "map_counts"), 412);
    assert_eq!(int(&e, "struct_field"), 92);
}

#[test]
fn closures_made_in_a_loop_each_get_their_own_variable() {
    let e = engine(
        r#"
pub fn per_iteration() -> i64 {
    let mut out = 0;
    for i in 1..=3 {
        let mut local = i;
        let mut twice = || { local *= 2; };
        twice();
        twice();
        out += local;
    }
    out
}
"#,
    );
    assert_eq!(int(&e, "per_iteration"), 4 + 8 + 12);
}

#[test]
fn a_mut_parameter_changed_by_a_closure_is_written_back() {
    let e = engine(
        r#"
#[derive(Clone, Debug, Default)]
pub struct Acc { pub total: i64, pub seen: Vec<i64> }
fn helper(s: &mut Acc, n: &mut i64) {
    let mut add = |v: i64| { s.total += v; s.seen.push(v); *n += 1; };
    add(2);
    add(3);
}
pub fn via_helper() -> i64 {
    let mut acc = Acc { total: 0, seen: Vec::new() };
    let mut n = 0;
    helper(&mut acc, &mut n);
    acc.total * 100 + acc.seen.len() as i64 * 10 + n
}
"#,
    );
    assert_eq!(int(&e, "via_helper"), 522);
}
