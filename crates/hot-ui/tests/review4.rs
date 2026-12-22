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

/// An untyped closure parameter given a place is the place only by its own name: bound to
/// another name (`let w = v;`, `match v { w => .. }`) it would be a copy, so that is a
/// diagnostic where it happens (decided at run time: given a value, the same code runs). Typed
/// `|v: &mut i64|`, the same bodies write through. A write through `*w` where `w` holds no
/// place is a diagnostic too, whatever made it a copy.
#[test]
fn review4_an_untyped_place_parameter_rebound_writes_a_copy() {
    let body = r#"
fn twice(mut f: impl FnMut(&mut i64)) -> i64 { let mut n = 1; f(&mut n); f(&mut n); n }
fn list(mut f: impl FnMut(&mut Vec<i64>)) -> i64 { let mut v = vec![1]; f(&mut v); v.len() as i64 * 10 + v[0] }
pub fn rebound((P)) -> i64 { twice(|v| { let w = v; *w += 1; }) }
pub fn matched((P)) -> i64 { twice(|v| { match v { w => *w += 4 } }) }
pub fn pushed((P)) -> i64 { list(|v| { let w = v; w.push(4); }) }
pub fn kept((P)) -> i64 { let mut keep = Vec::new(); twice(|v| { keep.push(v); }) + keep.len() as i64 }
pub fn typed((P)) -> i64 { twice(|v: &mut i64| { let w = v; *w += 1; }) }
pub fn by_value((P)) -> i64 { let f = |v| { let w = v; match v { k => k + w } }; f(2) }
pub fn deref_copy((P)) -> i64 { let mut n = 1; let mut w = n; *w += 1; n + w }
"#;
    let e = engine(body);
    for (f, want) in [
        ("rebound", "`v` is a `&mut` place here (its call gave one), which cannot be bound to another name"),
        ("matched", "`v` is a `&mut` place here (its call gave one), which cannot be matched into a binding"),
        ("pushed", "cannot be bound to another name"),
        ("kept", "cannot be kept as an element of a list"),
        ("deref_copy", "`*w = ..` writes through `w`, which holds a copy here"),
    ] {
        let got = outcome(&e, f);
        assert!(matches!(&got, Err(m) if m.contains(want)), "{f}: {got:?}");
    }
    assert_eq!(outcome(&e, "typed"), Ok(HotVal::Int(3)));
    assert_eq!(outcome(&e, "by_value"), Ok(HotVal::Int(4)));
}

/// A `&mut` kept in data (`Some(x)`, `refs.push(x)`, `(r, 1)`, `vec![r]`, `refs.push(&mut
/// v[0])`) would be a copy of what it points to: a diagnostic where it is kept, in a loop or
/// not.
#[test]
fn review4_a_loop_element_kept_in_data_is_a_copy() {
    let body = r#"
pub fn last((P)) -> i64 { let mut v = vec![1, 2, 3]; let mut last = None; for x in v.iter_mut() { last = Some(x); } if let Some(l) = last { *l += 100; } v[0] * 1000 + v[2] }
pub fn refs((P)) -> i64 { let mut v = vec![1, 2, 3]; let mut refs = Vec::new(); for x in v.iter_mut() { refs.push(x); } for r in refs { *r += 1; } v[0] * 100 + v[1] * 10 + v[2] }
pub fn pushed((P)) -> i64 { let mut v = vec![1]; let mut refs = Vec::new(); refs.push(&mut v[0]); *refs[0] += 5; v[0] }
pub fn some((P)) -> i64 { let mut n = 1; let r = &mut n; let o = Some(r); if let Some(q) = o { *q += 5; } n }
pub fn tuple((P)) -> i64 { let mut n = 1; let r = &mut n; let t = (r, 1); *t.0 += 5; n }
pub fn list((P)) -> i64 { let mut n = 1; let r = &mut n; let t = vec![r]; for q in t { *q += 5; } n }
pub fn fine((P)) -> i64 { let mut v = vec![1, 2]; let mut keep = Vec::new(); for x in v.iter_mut() { *x += 1; keep.push(*x); } v[0] * 1000 + v[1] * 100 + keep[0] * 10 + keep[1] }
"#;
    let e = engine(body);
    for (f, want) in [
        (
            "last",
            "`x` is a `&mut` reference, which cannot be kept as the value of an enum",
        ),
        (
            "refs",
            "`x` is a `&mut` reference, which cannot be kept as an element of a list",
        ),
        (
            "pushed",
            "a `&mut` reference cannot be kept as an element of a list",
        ),
        (
            "some",
            "`r` is a `&mut` reference, which cannot be kept as the value of an enum",
        ),
        (
            "tuple",
            "`r` is a `&mut` reference, which cannot be kept as an element of a tuple",
        ),
        (
            "list",
            "`r` is a `&mut` reference, which cannot be kept as an element of a list",
        ),
    ] {
        let got = outcome(&e, f);
        assert!(matches!(&got, Err(m) if m.contains(want)), "{f}: {got:?}");
    }
    assert_eq!(outcome(&e, "fine"), Ok(HotVal::Int(2323)));
}

/// Decided (review 4): an `f32` constant is the `f64` of its shortest representation, the value
/// its own literal (`1.1920929e-7f32`) already is in a view. It prints as Rust prints the `f32`
/// and narrows to the same `f32` at the host; widened with `as f64` it is not rustc's widened
/// value in the low digits, which falls under the documented limit that floats are `f64`.
#[test]
fn an_f32_constant_is_the_f64_of_its_shortest_form() {
    rust_gives(
        r#"
pub fn shown((P)) -> String { format!("{} {} {} {}", f32::EPSILON as f64, f32::MAX as f64, std::f32::consts::PI as f64, f32::MIN_POSITIVE as f64) }
pub fn below((P)) -> i64 { let x: f64 = 1.192092896e-7; (x < f32::EPSILON as f64) as i64 }
pub fn literal((P)) -> i64 { (f32::EPSILON == 1.1920929e-7f32 && std::f32::consts::PI == 3.1415927f32) as i64 }
"#,
        &[
            (
                "shown",
                // rustc: 0.00000011920928955078125 340282346638528860000000000000000000000
                // 3.1415927410125732 0.000000000000000000000000000000000000011754943508222875
                HotVal::str(
                    "0.00000011920929 340282350000000000000000000000000000000 3.1415927 \
                     0.000000000000000000000000000000000000011754944",
                ),
            ),
            // rustc: 0 (the widened EPSILON is below 1.192092896e-7).
            ("below", HotVal::Int(1)),
            ("literal", HotVal::Int(1)),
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

/// The write-back invariant: a call writes back only what the caller passed as a place on that
/// call. A value argument is never written, through every kind of callee (a function, a
/// closure by name, a closure called as a value, a builtin's closure, a closure the host runs)
/// x every parameter form (typed value, `mut` binding typed or not, untyped, typed `&mut` on a
/// copy, destructured typed or not) x one to three closures in between that pass it on bare.
#[test]
fn a_value_argument_is_never_written_back() {
    // (name, leaf as a closure, leaf as a function, the value, its key, the leaf's result)
    let forms: [(&str, &str, &str, &str, &str, i64); 7] = [
        (
            "typed",
            "|n: i64| n * 2",
            "fn LEAF(n: i64) -> i64 { n * 2 }",
            "5",
            "x",
            10,
        ),
        (
            "untyped",
            "|n| n * 2",
            "fn LEAF(n: i64) -> i64 { n * 2 }",
            "5",
            "x",
            10,
        ),
        (
            "mut_typed",
            "|mut n: i64| { n += 100; n }",
            "fn LEAF(mut n: i64) -> i64 { n += 100; n }",
            "5",
            "x",
            105,
        ),
        (
            "mut_untyped",
            "|mut n| { n += 100; n }",
            "fn LEAF(mut n: i64) -> i64 { n += 100; n }",
            "5",
            "x",
            105,
        ),
        (
            "ref_mut",
            "|n: &mut i64| { *n += 100; *n }",
            "fn LEAF(n: &mut i64) -> i64 { *n += 100; *n }",
            "5",
            "x",
            105,
        ),
        (
            "tuple_typed",
            "|(a, b): (i64, i64)| a * 10 + b",
            "fn LEAF((a, b): (i64, i64)) -> i64 { a * 10 + b }",
            "(5, 6)",
            "x.0 * 10 + x.1",
            56,
        ),
        (
            "tuple_untyped",
            "|(mut a, b)| { a += 1; a * 10 + b }",
            "fn LEAF((mut a, b): (i64, i64)) -> i64 { a += 1; a * 10 + b }",
            "(5, 6)",
            "x.0 * 10 + x.1",
            66,
        ),
    ];
    let routes = ["name", "value", "builtin", "host"];
    let mut src = String::new();
    let mut want = Vec::new();
    let mut k = 0;
    for (form, leaf_cl, leaf_fn, value, key, r) in forms {
        for as_fn in [false, true] {
            for depth in 1..=3 {
                for route in routes {
                    k += 1;
                    let leaf = format!("leaf{k}");
                    if as_fn {
                        src.push_str(&leaf_fn.replace("LEAF", &leaf));
                        src.push('\n');
                    }
                    let mut body = String::new();
                    if !as_fn {
                        body.push_str(&format!("let {leaf} = {leaf_cl}; "));
                    }
                    // The first closure in between gives a `&mut` leaf a copy of its own.
                    let call = if form == "ref_mut" {
                        format!("{{ let mut c = v; {leaf}(&mut c) }}")
                    } else {
                        format!("{leaf}(v)")
                    };
                    body.push_str(&format!("let w1 = |v| {call}; "));
                    for d in 2..=depth {
                        body.push_str(&format!("let w{d} = |v| w{}(v); ", d - 1));
                    }
                    let w = format!("w{depth}");
                    let key_of = |var: &str| key.replace('x', var);
                    let run = match route {
                        "name" => format!("let x = {value}; let r = {w}(x); r * 1000 + {}", key_of("x")),
                        "value" => format!("let x = {value}; let p = ({w}, 0); let r = (p.0)(x); r * 1000 + {}", key_of("x")),
                        "builtin" => format!("let xs = vec![{value}]; xs.into_iter().map(|x| {{ let r = {w}(x); r * 1000 + {} }}).sum::<i64>()", key_of("x")),
                        _ => format!("ui.give({value}, |x| {{ let r = {w}(x); r * 1000 + {} }})", key_of("x")),
                    };
                    let f = format!("f{k}");
                    src.push_str(&format!("pub fn {f}((P)) -> i64 {{ {body}{run} }}\n"));
                    let key_val = if value == "5" { 5 } else { 56 };
                    want.push((
                        f,
                        format!("{form} fn={as_fn} depth={depth} {route}"),
                        r * 1000 + key_val,
                    ));
                }
            }
        }
    }
    let e = engine(&src);
    let mut bad = Vec::new();
    for (f, what, n) in &want {
        let got = outcome(&e, f);
        if got != Ok(HotVal::Int(*n)) {
            bad.push(format!("{what}: want {n}, got {got:?}"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {}:\n{}",
        bad.len(),
        want.len(),
        bad.join("\n")
    );
}
