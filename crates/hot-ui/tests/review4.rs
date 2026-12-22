//! Review 4 of the branch: defects in the fixes for review 3 (and two older ones found on the
//! way), each a failing test kept `#[ignore]`d. Every expected value is what the same code gives
//! compiled by rustc.

#![cfg(feature = "vm")]

mod imm;
use imm::*;

use hot_ui::{EvalLimits, HotEngine, HotPlace, HotVal, RtVal};

const TYPES: &str = r#"
#[derive(Clone, Debug, Default)]
pub struct Item { pub on: bool, pub name: String }

#[derive(Clone, Debug, Default)]
pub enum Mode { #[default] Off, Custom(f64), Named { label: String } }

#[derive(Clone, Debug, Default)]
pub struct State {
    pub on: bool, pub name: String, pub v: f64, pub count: i64,
    pub items: Vec<Item>, pub selected: Option<Item>, pub mode: Mode,
}

#[derive(Clone, Debug, Default)]
pub struct S { pub n: i64, pub xs: Vec<i64> }

pub fn init() -> State {
    State {
        on: false,
        name: "a".to_string(),
        v: 1.0,
        count: 0,
        items: vec![Item { on: false, name: "x".to_string() }, Item { on: true, name: "y".to_string() }],
        selected: Some(Item { on: false, name: "sel".to_string() }),
        mode: Mode::Custom(1.0),
    }
}
"#;

fn engine(body: &str) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("m", &format!("{TYPES}\n{}", body.replace("(P)", P)))
        .expect("upserts");
    e
}

fn try_run(e: &HotEngine, f: &str) -> Result<HotVal, hot_ui::HotDiagnostic> {
    let backend = Imm::new();
    let init = e
        .call(&backend, "m", "init", Vec::new(), None, None, &mut ())
        .expect("init runs")
        .into_hot()
        .unwrap_or(HotVal::Unit);
    let place = HotPlace::new(init);
    let mut ui = Ui::default();
    e.call(
        &backend,
        "m",
        f,
        vec![RtVal::Window, RtVal::MutRef(place)],
        None,
        Some(&mut ui),
        &mut (),
    )
    .map(|v| v.into_hot().unwrap_or(HotVal::Unit))
}

/// The parameters of every test function: `(P)` in a body.
const P: &str = "ui: &mut Ui, state: &mut State";

/// Runs `f`; `Err(text)` when the run failed, panics when the host panicked.
fn outcome(e: &HotEngine, f: &str) -> Result<HotVal, String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| try_run(e, f))) {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(d)) => Err(d.message),
        Err(_) => panic!("{f}: the host panicked"),
    }
}

/// Each function returns what rustc-compiled code returns (`want`).
fn rust_gives(body: &str, want: &[(&str, HotVal)]) {
    let e = engine(body);
    let mut bad = Vec::new();
    for (f, w) in want {
        let got = outcome(&e, f);
        if got.as_ref() != Ok(w) {
            bad.push(format!("{f}: rustc gives {w:?}, the engine {got:?}"));
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

fn ints(body: &str, want: &[(&str, i64)]) {
    let want: Vec<(&str, HotVal)> = want.iter().map(|(f, n)| (*f, HotVal::Int(*n))).collect();
    rust_gives(body, &want);
}

/// A closure parameter given a value, handed on bare to another closure (`inc(n)`), takes
/// back what the callee left in its own `mut` parameter: the untyped-parameter write-back
/// does not check that the caller's parameter was a place this call. 46012a9 gave rustc's
/// result.
#[test]
#[ignore = "review4: a by-value closure parameter passed on to a closure is overwritten by the callee's copy"]
fn review4_a_value_parameter_passed_to_a_closure_is_written_back() {
    ints(
        r#"
pub fn twice((P)) -> i64 { let inc = |mut n: i64| { n += 1; n }; let f = |n: i64| { let a = inc(n); let b = inc(n); a * 10 + b + n * 100 }; f(5) }
pub fn mapped((P)) -> i64 { let inc = |mut k: i64| { k += 1; k }; let xs = vec![1, 2, 3]; xs.into_iter().map(|n| { let a = inc(n); n * 10 + a }).sum() }
"#,
        &[("twice", 566), ("mapped", 69)],
    );
}

/// The same hand-on to a closure whose parameter is a pattern is refused as "a closure
/// parameter given a `&mut` place cannot be destructured", though it was given a value.
/// 46012a9 ran it.
#[test]
#[ignore = "review4: a by-value closure parameter passed on to a destructuring closure is refused"]
fn review4_a_value_parameter_passed_to_a_destructuring_closure_is_refused() {
    ints(
        r#"
pub fn direct((P)) -> i64 { let sum = |(a, b): (i64, i64)| a + b; let f = |p: (i64, i64)| sum(p); f((1, 2)) }
pub fn mapped((P)) -> i64 { let sum = |(a, b): (i64, i64)| a + b; let pairs = vec![(1, 2), (3, 4)]; pairs.into_iter().map(|p| sum(p)).sum() }
"#,
        &[("direct", 3), ("mapped", 10)],
    );
}

/// A `move` closure that moves `r = &mut s.xs` shares all of `s` (`by_ref` holds the root
/// variable), so the closure's copy of another field `s.n` is the function's.
#[test]
#[ignore = "review4: a move closure moving `&mut s.f` shares the whole of `s`, not only the field"]
fn review4_move_closure_with_an_alias_into_a_field_shares_the_whole_struct() {
    ints(
        r#"
pub fn outside((P)) -> i64 { let mut s = S { n: 1, xs: vec![] }; let r = &mut s.xs; let mut f = move || { r.push(s.n); }; s.n = 100; f(); s.xs[0] * 1000 + s.n }
pub fn inside((P)) -> i64 { let mut s = S { n: 1, xs: vec![] }; let r = &mut s.xs; let mut f = move || { s.n += 1; r.push(s.n); s.n }; let a = f(); let b = f(); s.n * 1000 + s.xs[1] * 100 + a * 10 + b }
"#,
        &[("outside", 1100), ("inside", 1323)],
    );
}

/// The index form of a `&mut` loop over `row`, itself the element of an outer `&mut` loop
/// (which is not in index form: its body only calls `row.iter_mut()`), points into the outer
/// loop's copy of the row, put back at the end of its iteration: the kept closures write a
/// dead copy, silently.
#[test]
#[ignore = "review4: an inner &mut loop over the outer loop's element hands out a place in a dead copy"]
fn review4_a_kept_element_of_a_nested_loop_writes_a_dead_copy() {
    ints(
        r#"
fn grow(x: &mut Vec<i64>) { x.push(0); }
pub fn nested((P)) -> i64 { let mut grid = vec![vec![1, 2], vec![3, 4]]; let mut hs = Vec::new(); for row in grid.iter_mut() { for c in row.iter_mut() { hs.push(move || *c += 10); } } for mut h in hs { h(); } grid[0][0] * 1000 + grid[0][1] * 100 + grid[1][0] * 10 + grid[1][1] }
pub fn grown((P)) -> i64 { let mut grid = vec![vec![1, 2], vec![3, 4]]; let mut hs = Vec::new(); for row in grid.iter_mut() { grow(row); for c in row.iter_mut() { hs.push(move || *c += 10); } } for mut h in hs { h(); } grid[0][0] * 1000 + grid[0][1] * 100 + grid[1][0] * 10 + grid[1][1] + grid[1].len() as i64 * 100000 }
"#,
        &[("nested", 12344), ("grown", 312344)],
    );
}

/// An untyped closure parameter given a place is the place only by its own name: moved into
/// another binding (`let w = v;`, `match v { w => .. }`) the write goes to a copy, silently.
/// Typed `|v: &mut i64|`, the same bodies write through.
#[test]
#[ignore = "review4: an untyped &mut closure parameter rebound (`let w = v`) writes a copy"]
fn review4_an_untyped_place_parameter_rebound_writes_a_copy() {
    ints(
        r#"
fn twice(mut f: impl FnMut(&mut i64)) -> i64 { let mut n = 1; f(&mut n); f(&mut n); n }
fn list(mut f: impl FnMut(&mut Vec<i64>)) -> i64 { let mut v = vec![1]; f(&mut v); v.len() as i64 * 10 + v[0] }
pub fn rebound((P)) -> i64 { twice(|v| { let w = v; *w += 1; }) }
pub fn matched((P)) -> i64 { twice(|v| { match v { w => *w += 4 } }) }
pub fn pushed((P)) -> i64 { list(|v| { let w = v; w.push(4); }) }
pub fn typed((P)) -> i64 { twice(|v: &mut i64| { let w = v; *w += 1; }) }
"#,
        &[("rebound", 3), ("matched", 9), ("pushed", 21), ("typed", 3)],
    );
}

/// A `&mut` loop element kept in data (`Some(x)`, `refs.push(x)`) switches the loop to its
/// index form, but what is kept is still a copy: the write after the loop is lost.
#[test]
#[ignore = "review4: a &mut loop element kept in an Option or a list is a silent copy"]
fn review4_a_loop_element_kept_in_data_is_a_copy() {
    ints(
        r#"
pub fn last((P)) -> i64 { let mut v = vec![1, 2, 3]; let mut last = None; for x in v.iter_mut() { last = Some(x); } if let Some(l) = last { *l += 100; } v[0] * 1000 + v[2] }
pub fn refs((P)) -> i64 { let mut v = vec![1, 2, 3]; let mut refs = Vec::new(); for x in v.iter_mut() { refs.push(x); } for r in refs { *r += 1; } v[0] * 100 + v[1] * 10 + v[2] }
"#,
        &[("last", 1103), ("refs", 234)],
    );
}

/// `f32` constants are now the `f64` of their shortest digits, so widening one to `f64`
/// (`f32::EPSILON as f64`) gives a different number from rustc's, which 46012a9 matched.
#[test]
#[ignore = "review4: `f32::EPSILON as f64` is not rustc's value since the constants are parsed from their digits"]
fn review4_an_f32_constant_widened_to_f64_is_not_rusts() {
    rust_gives(
        r#"
pub fn shown((P)) -> String { format!("{} {} {} {}", f32::EPSILON as f64, f32::MAX as f64, std::f32::consts::PI as f64, f32::MIN_POSITIVE as f64) }
pub fn below((P)) -> i64 { let x: f64 = 1.192092896e-7; (x < f32::EPSILON as f64) as i64 }
"#,
        &[
            (
                "shown",
                HotVal::str(
                    "0.00000011920928955078125 340282346638528860000000000000000000000 \
                     3.1415927410125732 0.000000000000000000000000000000000000011754943508222875",
                ),
            ),
            ("below", HotVal::Int(0)),
        ],
    );
}

/// Older than this range: a substring search costs one operation whatever the length, so a
/// default render budget buys some 20k searches of 200 KB (two minutes in a debug build).
#[test]
#[ignore = "review4: `str::contains` on long strings costs one operation; a run is not bounded in time"]
fn review4_a_string_search_is_charged_for_its_length() {
    let mut e = HotEngine::new(EvalLimits::DEFAULT.with_max_render_ops(2_000));
    e.upsert_module(
        "m",
        &format!(
            "{TYPES}\npub fn f({P}) -> i64 {{ let s = \"x\".repeat(200000); let t = \"x\".repeat(100000) + \"y\"; let mut n = 0; for _ in 0..100 {{ if s.contains(&t) {{ n += 1; }} }} n }}"
        ),
    )
    .expect("upserts");
    // 100 searches of 200 KB: at one operation per 64 bytes, far more than 2000 operations.
    let r = outcome(&e, "f");
    assert!(
        matches!(&r, Err(m) if m.contains("fuel")),
        "ran within 2000 operations: {r:?}"
    );
}
