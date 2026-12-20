//! Comparing values is counted and does not recurse on the native stack. Two lists of 2,048
//! references to lists of 2,048 references to one string hold a few hundred KiB, and comparing
//! them visits four million strings; one level more is eight billion, minutes of work for one
//! `==`. Every built-in that compares whole values (`==`, `!=`, `<` and the other orderings,
//! `.contains(..)`, `.sort_by_key(..)`) counts each value it visits inside a list, tuple,
//! option, struct or enum as one of the run's operations, so it stops at the run's fuel with
//! its diagnostic at the guest's call. A value nested thousands deep compares without
//! overflowing the stack.

#![cfg(feature = "vm")]

mod common;
use common::*;

use std::time::{Duration, Instant};

use hot_ui::{EvalLimits, HotDiagnostic, HotEngine, HotVal, RtVal};

const OPS: u32 = 50_000;

fn limits() -> EvalLimits {
    EvalLimits::DEFAULT
        .with_max_render_ops(OPS)
        .with_max_collection_len(2048)
}

fn engine(limits: EvalLimits, src: &str) -> HotEngine {
    let mut e = HotEngine::new(limits);
    if let Err(errs) = e.upsert_module("m", src) {
        panic!("the source compiles: {errs:?}\n{src}");
    }
    e
}

/// Runs `f` of `m` as a render (a window and an app context, placeholders here), returning its
/// value as debug text or its diagnostic.
fn run(e: &HotEngine, f: &str) -> Result<String, HotDiagnostic> {
    e.call(
        &Data::new(),
        "m",
        f,
        vec![RtVal::Window, RtVal::Cx],
        None,
        Some(&mut ()),
        &mut (),
    )
    .map(|v| format!("{:?}", v.into_hot().unwrap_or(HotVal::Unit)))
}

/// Two equal values of 2,048 × 2,048 parts that share nothing at the top two levels (so no
/// comparison is decided by two references being one list), then `body` on the line marked.
const TOWERS: &str = "pub fn NAME(window: &mut W, cx: &mut C) -> String {
    let s = String::from(\"x\");
    let a1 = vec![s.clone(); 2048];
    let a2 = vec![s.clone(); 2048];
    let b1 = vec![a1.clone(); 2048];
    let b2 = vec![a2.clone(); 2048];
    BODY
}
";

const COMPARISONS: &[(&str, &str)] = &[
    ("eq", "format!(\"{}\", b1 == b2)"),
    ("ne", "format!(\"{}\", b1 != b2)"),
    ("lt", "format!(\"{}\", b1 < b2)"),
    ("ge", "format!(\"{}\", b1 >= b2)"),
    (
        "tuple_eq",
        "format!(\"{}\", (b1.clone(), 1) == (b2.clone(), 1))",
    ),
    (
        "option_eq",
        "format!(\"{}\", Some(b1.clone()) == Some(b2.clone()))",
    ),
    (
        "contains",
        "format!(\"{}\", vec![b1.clone()].contains(&b2))",
    ),
    (
        "sort_by_key",
        "let mut v = vec![3, 1, 2]; v.sort_by_key(|_| b1.clone()); format!(\"{:?}\", v)",
    ),
];

#[test]
fn comparing_values_with_millions_of_parts_stops_at_the_runs_fuel() {
    let mut src = String::new();
    let mut lines = Vec::new();
    for (name, body) in COMPARISONS {
        let start = src.lines().count() as u32;
        src.push_str(&TOWERS.replace("NAME", name).replace("BODY", body));
        lines.push(start + 7);
    }
    let e = engine(limits(), &src);
    let mut failures = Vec::new();
    for ((name, _), line) in COMPARISONS.iter().zip(lines) {
        let start = Instant::now();
        let got = run(&e, name);
        let took = start.elapsed();
        println!("{name}: {got:?} in {took:?}");
        match &got {
            Err(d)
                if d.line == line
                    && d.message
                        .contains(&format!("render fuel ({OPS} operations)")) => {}
            other => failures.push(format!("{name}: {other:?}")),
        }
        if took > Duration::from_secs(2) {
            failures.push(format!("{name}: took {took:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn comparing_values_charges_each_part_it_visits() {
    // 2,048 strings in each of 4 lists: about 8,200 parts per comparison.
    let src = "pub fn eq(window: &mut W, cx: &mut C) -> String {
    let s = String::from(\"x\");
    let a1 = vec![s.clone(); 2048];
    let a2 = vec![s.clone(); 2048];
    let b1 = vec![a1.clone(); 4];
    let b2 = vec![a2.clone(); 4];
    format!(\"{}\", b1 == b2)
}
";
    let plenty = engine(limits(), src);
    assert_eq!(
        run(&plenty, "eq").map_err(|d| d.to_string()),
        Ok("\"true\"".into())
    );
    let short = engine(limits().with_max_render_ops(5_000), src);
    let d = run(&short, "eq").expect_err("8,200 parts are more than 5,000 operations");
    assert_eq!(d.line, 7, "{d}");
    assert!(d.message.contains("render fuel (5000 operations)"), "{d}");
}

fn on_stack<T: Send + 'static>(mb: usize, f: impl FnOnce() -> T + Send + 'static) -> T {
    std::thread::Builder::new()
        .stack_size(mb << 20)
        .spawn(f)
        .expect("a thread")
        .join()
        .expect("the thread finished")
}

/// 0.2.4 compares nested values recursively and overflows a 4 MiB stack (in a test build) from
/// about 5,000 levels; building and dropping the value fits up to about 9,000.
const DEPTH: usize = 6_000;

#[test]
fn values_nested_thousands_deep_compare_without_overflowing_the_stack() {
    let got = on_stack(4, || {
        let src = format!(
            "pub fn nested() -> Vec<i64> {{ let mut x = Vec::new(); for _ in 0..{DEPTH} {{ x = vec![x]; }} x }}\n\
             pub fn eq(window: &mut W, cx: &mut C) -> bool {{ nested() == nested() }}\n\
             pub fn lt(window: &mut W, cx: &mut C) -> bool {{ nested() < nested() }}\n\
             pub fn le(window: &mut W, cx: &mut C) -> bool {{ nested() <= nested() }}\n\
             pub fn contains(window: &mut W, cx: &mut C) -> bool {{ vec![nested()].contains(&nested()) }}\n"
        );
        // Values this deep are refused by default (`max_value_depth`): allowed here, to see
        // the comparison walk them.
        let e = engine(
            EvalLimits::DEFAULT.with_max_value_depth(DEPTH as u16 + 8),
            &src,
        );
        ["eq", "lt", "le", "contains"].map(|f| run(&e, f).map_err(|d| d.to_string()))
    });
    assert_eq!(
        got,
        [
            Ok("true".into()),
            Ok("false".into()),
            Ok("true".into()),
            Ok("true".into())
        ]
    );
}

#[test]
fn comparisons_that_fit_answer_as_before() {
    let src = "#[derive(Clone, PartialEq)]
pub struct P { pub x: i64, pub y: f64 }
#[derive(Clone, PartialEq)]
pub enum E { A, T(i64, String), N { a: Vec<i64> } }
pub fn all(window: &mut W, cx: &mut C) -> Vec<bool> {
    let nan = 0.0 / 0.0;
    vec![
        vec![1, 2] == vec![1, 2],
        vec![1, 2] < vec![1, 3],
        vec![1, 2] < vec![1, 2, 0],
        vec![2] > vec![1, 9],
        vec![nan] == vec![nan],
        vec![nan] < vec![nan],
        vec![nan] >= vec![nan],
        (1, \"a\") == (1, \"a\"),
        (1, \"a\") < (1, \"b\"),
        Some(1) < Some(2),
        None < Some(0),
        Some(vec![1]) == Some(vec![1]),
        P { x: 1, y: 2.0 } == P { x: 1, y: 2.0 },
        P { x: 1, y: 2.0 } != P { x: 1, y: 3.0 },
        E::A == E::A,
        E::T(1, String::from(\"s\")) == E::T(1, String::from(\"s\")),
        E::T(1, String::from(\"s\")) == E::T(2, String::from(\"s\")),
        E::N { a: vec![1] } == E::N { a: vec![1] },
        vec![vec![1], vec![2]].contains(&vec![2]),
        vec![vec![1], vec![2]].contains(&vec![3]),
        vec![1.0, 2.0] == vec![1.0, 2.0],
    ]
}
pub fn sorted(window: &mut W, cx: &mut C) -> Vec<i64> {
    let mut v = vec![3, 1, 2, 5, 4];
    v.sort_by_key(|i| vec![i % 2, -i]);
    v
}
";
    let e = engine(EvalLimits::DEFAULT, src);
    assert_eq!(
        run(&e, "all").map_err(|d| d.to_string()),
        Ok("[true, true, true, true, false, false, false, true, true, true, true, true, true, true, true, true, false, true, true, false, true]".into())
    );
    assert_eq!(
        run(&e, "sorted").map_err(|d| d.to_string()),
        Ok("[4, 2, 5, 3, 1]".into())
    );
}
