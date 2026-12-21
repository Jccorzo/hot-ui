//! Ranges as values: a range is its bounds (`HotVal::range`), which a host reads with
//! `HotVal::as_range`; guest code that iterates or collects it gets its numbers.

#![cfg(feature = "vm")]

mod imm;
use imm::*;

use hot_ui::{EvalLimits, HotEngine, HotVal, RtVal};

fn run(src: &str) -> Result<HotVal, hot_ui::HotDiagnostic> {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("m", src).expect("upserts");
    let backend = Imm::new();
    let mut ui = Ui::default();
    e.call(
        &backend,
        "m",
        "f",
        vec![RtVal::Window],
        None,
        Some(&mut ui),
        &mut (),
    )
    .map(|v| v.into_hot().unwrap_or(HotVal::Unit))
}

fn text(src: &str) -> String {
    match run(src) {
        Ok(v) => v
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("{v:?}")),
        Err(d) => panic!("failed: {d}"),
    }
}

#[test]
fn hosts_read_float_and_int_ranges() {
    let out = text(
        r#"pub fn f(ui: &mut Ui) -> String {
            let a = bounds(0.0..=2.0);
            let b = bounds(0.5..1.5);
            let c = ui.bounds(0..=100_000);
            let d = ui.bounds(3..3);
            let lo = 1;
            let e = bounds(lo..lo + 4);
            format!("{a}|{b}|{c}|{d}|{e}")
        }"#,
    );
    assert_eq!(
        out,
        "0.0 2.0 true|0.5 1.5 false|0 100000 true|3 3 false|1 5 false"
    );
}

#[test]
fn a_float_range_in_a_let_reaches_the_host() {
    let out = text(
        r#"pub fn f(ui: &mut Ui) -> String {
            let r = 0.25..=0.75;
            let s = format!("{:?} {:?}", r, 1..4);
            format!("{} {} {} {}", bounds(r.clone()), r.contains(&0.5), r.contains(&0.8), s)
        }"#,
    );
    assert_eq!(out, "0.25 0.75 true true false 0.25..=0.75 1..4");
}

#[test]
fn integer_ranges_in_guest_code_still_work() {
    let out = text(
        r#"
        fn sum(r: std::ops::Range<i64>) -> i64 {
            let mut t = 0;
            for i in r.clone() { t += i; }
            t + r.map(|x| x * 10).sum::<i64>() + r.start
        }
        pub fn f(ui: &mut Ui) -> String {
            let mut v: Vec<i64> = Vec::new();
            v.extend(0..3);
            let z: Vec<(i64, i64)> = v.iter().cloned().zip(5..8).collect();
            let t = sum(1..4);
            let n = (0..5).filter(|x| x % 2 == 0).count();
            format!("{v:?} {z:?} {t} {n} {}", (2..=4).contains(&4))
        }"#,
    );
    assert_eq!(out, "[0, 1, 2] [(0, 5), (1, 6), (2, 7)] 67 3 true");
}

#[test]
fn stepping_through_a_float_range_is_an_error() {
    let d = run(r#"pub fn f(ui: &mut Ui) { for x in 0.0..1.0 { let _ = x; } }"#).unwrap_err();
    assert!(d.message.contains("integer"), "{d}");
    let d = run(r#"pub fn f(ui: &mut Ui) { let r = 0.0..1.0; for x in r { let _ = x; } }"#)
        .unwrap_err();
    assert!(d.message.contains("float range"), "{d}");
    let d = run(r#"pub fn f(ui: &mut Ui) { let _ = bounds(0..1.0); }"#).unwrap_err();
    assert!(d.message.contains("same type"), "{d}");
}

#[test]
fn a_wide_integer_range_reaches_the_host_without_its_numbers() {
    let out = text(
        r#"pub fn f(ui: &mut Ui) -> String {
            let r = 0..=1_000_000;
            let mut v: Vec<i64> = Vec::new();
            let small = 2..5;
            v.extend(small);
            let w: Vec<i64> = (0..2).collect();
            format!("{} {} {:?} {:?} {}", ui.bounds(r.clone()), r.len(), v, w, r.contains(&7))
        }"#,
    );
    assert_eq!(out, "0 1000000 true 1000001 [2, 3, 4] [0, 1] true");
    let d = run(r#"pub fn f(ui: &mut Ui) { let v: Vec<i64> = (0..1_000_000).collect(); }"#)
        .unwrap_err();
    assert!(d.message.contains("collection length"), "{d}");
}

#[test]
fn reversed_and_empty_integer_ranges() {
    let out = text(
        r#"pub fn f(ui: &mut Ui) -> String {
            let mut n = 0;
            for _ in 10..=0 { n += 1; }
            for _ in 3..3 { n += 1; }
            let v: Vec<i64> = (10..0).collect();
            let r = 10..=0;
            format!("{} {:?} {} {} {} {}", n, v, r.is_empty(), r.len(), ui.bounds(r.clone()), r.contains(&5))
        }"#,
    );
    assert_eq!(out, "0 [] true 0 10 0 true false");
}
