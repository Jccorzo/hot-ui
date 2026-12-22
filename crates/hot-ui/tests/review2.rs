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
    e.upsert_module("m", &format!("{TYPES}\n{body}"))
        .expect("upserts");
    e
}

fn try_run(e: &HotEngine, f: &str) -> (Result<HotVal, hot_ui::HotDiagnostic>, HotPlace, Ui) {
    let backend = Imm::new();
    let init = e
        .call(&backend, "m", "init", Vec::new(), None, None, &mut ())
        .expect("init runs")
        .into_hot()
        .unwrap_or(HotVal::Unit);
    let place = HotPlace::new(init);
    let mut ui = Ui::default();
    let out = e
        .call(
            &backend,
            "m",
            f,
            vec![RtVal::Window, RtVal::MutRef(place.clone())],
            None,
            Some(&mut ui),
            &mut (),
        )
        .map(|v| v.into_hot().unwrap_or(HotVal::Unit));
    (out, place, ui)
}

fn run(e: &HotEngine, f: &str) -> (HotVal, HotVal, Vec<String>) {
    let (out, place, ui) = try_run(e, f);
    match out {
        Ok(v) => (v, place.get(), ui.log),
        Err(d) => panic!("{f} failed: {d}"),
    }
}

/// Runs each `pub fn name(ui: &mut Ui, state: &mut State) -> i64` of `body` and compares.
fn ints(body: &str, want: &[(&str, i64)]) {
    let e = engine(body);
    for (f, n) in want {
        let (out, _, _) = run(&e, f);
        assert_eq!(out, HotVal::Int(*n), "{f}");
    }
}

fn field<'a>(v: &'a HotVal, path: &str) -> &'a HotVal {
    let mut cur = v;
    for seg in path.split('.') {
        cur = match seg.parse::<usize>() {
            Ok(i) => match cur {
                HotVal::List(items) => &items[i],
                HotVal::Opt(Some(b)) if i == 0 => b,
                other => panic!("no index {i} in {other:?}"),
            },
            Err(_) => cur
                .field(seg)
                .unwrap_or_else(|| panic!("no field {seg} in {cur:?}")),
        };
    }
    cur
}

fn fails(body: &str, f: &str, needle: &str) {
    let e = engine(body);
    let (out, _, _) = try_run(&e, f);
    match out {
        Err(d) => assert!(d.message.contains(needle), "{f}: {d}"),
        Ok(v) => panic!("{f} returned {v:?} instead of failing with {needle}"),
    }
}

const U: &str = "ui: &mut Ui, state: &mut State";

/// Runs `f`; `Err(text)` when the run failed, panics with the host panic's message when the
/// host panicked (which the engine promises never happens).
fn outcome(e: &HotEngine, f: &str) -> Result<HotVal, String> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| try_run(e, f).0)) {
        Ok(Ok(v)) => Ok(v),
        Ok(Err(d)) => Err(d.message),
        Err(p) => {
            let msg = p
                .downcast_ref::<String>()
                .cloned()
                .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                .unwrap_or_default();
            panic!("{f}: the host panicked: {msg}")
        }
    }
}

/// Each function returns what the same code returns compiled by rustc (checked by hand).
fn rust_ints(body: &str, want: &[(&str, i64)]) {
    let e = engine(&body.replace("U", U));
    let mut bad = Vec::new();
    for (f, n) in want {
        match outcome(&e, f) {
            Ok(HotVal::Int(got)) if got == *n => {}
            other => bad.push(format!("{f}: rustc gives {n}, the engine {other:?}")),
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

/// An alias stands for a place rooted at a variable; a later binding of the same name (a
/// shadowing `let` in an inner block, a `match`/`if let` binding, a closure parameter, a `for`
/// variable) makes the rewritten place name the new variable: the write lands there, silently.
#[test]
fn review2_alias_root_shadowed_writes_the_wrong_variable() {
    rust_ints(
        r#"
pub fn block(U) -> i64 { let mut v = vec![1, 2]; { let r = &mut v[0]; let v = vec![7, 7]; *r = 10; let _ = v; } v[0] }
pub fn match_arm(U) -> i64 { let mut x = 1; let r = &mut x; match 5 { x => { *r = x * 2; } } x }
pub fn if_let(U) -> i64 { let mut x = 1; let r = &mut x; if let Some(x) = Some(7) { *r = x; } x }
pub fn closure_param(U) -> i64 { let mut x = 1; let r = &mut x; let mut f = |x: i64| { *r += x; }; f(10); x }
pub fn for_var(U) -> i64 { let mut s = S { n: 0, xs: vec![] }; let n = &mut s.n; for s in vec![1, 2, 3] { *n += s; } s.n }
pub fn param(U) -> i64 { let n = &mut state.count; let state = 5; *n += state; 0 }
"#,
        &[
            ("block", 10),
            ("match_arm", 10),
            ("if_let", 7),
            ("closure_param", 11),
            ("for_var", 6),
            ("param", 0),
        ],
    );
}

/// `for x in &mut v[1..]` is accepted as a `&mut` loop, but the element is put back into a
/// copy of the sub-slice: nothing reaches `v`, and there is no diagnostic.
#[test]
fn review2_mut_loop_over_a_sub_slice_is_a_silent_copy() {
    rust_ints(
        "pub fn f(U) -> i64 { let mut v = vec![1, 2, 3]; for x in &mut v[1..] { *x += 10; } v[0] + v[1] + v[2] }",
        &[("f", 26)],
    );
}

/// `?` leaving a `&mut` loop does not put the current element back (break, continue and return
/// do): its changes are lost.
#[test]
fn review2_question_mark_out_of_a_mut_loop_loses_the_element() {
    rust_ints(
        r#"
fn q_in(v: &mut Vec<i64>) -> Option<i64> { for x in v.iter_mut() { *x += 10; let _y: i64 = if *x == 12 { None? } else { 0 }; } Some(0) }
pub fn f(U) -> i64 { let mut v = vec![1, 2, 3]; let _ = q_in(&mut v); v[0] + v[1] + v[2] }
"#,
        &[("f", 26)],
    );
}

/// The put-back that `break`, `continue` and `return` emit (`place[i] = row`) is compiled in
/// the body's scope: a binding there that shadows the loop variable, or the root of the list,
/// is what gets written.
#[test]
fn review2_mut_loop_exits_put_back_a_shadowing_binding() {
    rust_ints(
        r#"
pub fn brk(U) -> i64 { let mut v = vec![1, 2, 3]; for x in v.iter_mut() { *x += 1; let x = 100; if x > 0 { break; } } v[0] + v[1] + v[2] }
pub fn cont(U) -> i64 { let mut v = vec![1, 2, 3]; for x in v.iter_mut() { *x += 1; let x = 100; if x > 0 { continue; } } v[0] + v[1] + v[2] }
fn sr(v: &mut Vec<i64>) -> i64 { for x in v.iter_mut() { *x += 1; let x = 50; return x; } 0 }
pub fn ret(U) -> i64 { let mut v = vec![1, 2, 3]; let r = sr(&mut v); v[0] + v[1] + v[2] + r * 1000 }
pub fn root(U) -> i64 { let mut v = vec![1, 2, 3]; for x in v.iter_mut() { *x += 1; let v = vec![9, 9, 9]; if v[0] > 0 { break; } } v[0] + v[1] + v[2] }
"#,
        &[("brk", 7), ("cont", 9), ("ret", 50007), ("root", 7)],
    );
}

/// `sort_by` hands the guest's comparator to `slice::sort_by`, which panics ("does not
/// correctly implement a total order") when the comparator is inconsistent.
#[test]
fn review2_sort_by_with_an_inconsistent_comparator_panics_the_host() {
    let e = engine(&r#"
use std::cmp::Ordering;
pub fn f(U) -> i64 { let mut v: Vec<i64> = (0..21).map(|i| (i * 7919 + 31) % 97).collect(); v.sort_by(|a, b| if (a ^ b) % 3 == 0 { Ordering::Less } else { Ordering::Greater }); v.len() as i64 }
"#.replace("U", U));
    let _ = outcome(&e, "f");
}

/// `sort` compares floats with `partial_cmp(..).unwrap_or(Equal)`: NaN is "equal" to
/// everything, which is not a total order, and `slice::sort_by` panics.
#[test]
fn review2_sort_of_floats_with_nan_panics_the_host() {
    let e = engine(&r#"
pub fn f(U) -> i64 { let mut v: Vec<f64> = Vec::new(); for i in 0..64 { if i % 3 == 0 { v.push(0.0 / 0.0); } else { v.push(((i * 37) % 23) as f64); } } v.sort(); v.len() as i64 }
"#.replace("U", U));
    let _ = outcome(&e, "f");
}

/// `drain(a..=usize::MAX)`: `drain_bounds` adds 1 to the end without overflow checking; a
/// debug build panics, a release build wraps to `drain(a..0)`.
#[test]
fn review2_drain_to_usize_max_inclusive_overflows() {
    let e = engine(&"pub fn f(U) -> i64 { let mut a = vec![1, 2, 3]; let d: Vec<i64> = a.drain(0..=usize::MAX).collect(); d.len() as i64 }".replace("U", U));
    assert!(outcome(&e, "f").is_err(), "Rust panics on this range");
}

/// `v[i()] += x()` on a `String` element: Rust evaluates the place (and so `i()`) first for a
/// non-primitive compound assignment, the right side first only for primitives.
#[test]
fn review2_compound_assignment_order_on_a_string_element() {
    rust_ints(
        r#"
fn nxt(c: &mut i64) -> i64 { *c += 1; *c }
pub fn f(U) -> i64 { let mut c = 0; let mut v = vec![String::new(), String::new(), String::new()]; v[nxt(&mut c)] += &nxt(&mut c).to_string(); if v[1] == "2" { 1 } else if v[2] == "1" { 2 } else { 3 } }
"#,
        &[("f", 1)],
    );
}

/// More binders that shadow the root of an alias: a struct shorthand pattern, `while let`,
/// `let .. else`, a nested closure parameter, and a `&mut` loop item shadowed in the body.
#[test]
fn shadowing_binders_leave_an_alias_on_the_variable_it_borrowed() {
    ints(
        &r#"
pub fn shorthand(U) -> i64 { let mut n = 1; let r = &mut n; let S { n, .. } = S { n: 5, xs: vec![] }; *r += n; let _ = n; 0 }
pub fn shorthand_after(U) -> i64 { let mut n = 1; { let r = &mut n; let S { n, .. } = S { n: 5, xs: vec![] }; *r += n; } n }
pub fn while_let(U) -> i64 { let mut x = 0; let r = &mut x; let mut q = vec![1, 2, 3]; while let Some(x) = q.pop() { *r += x; } x }
pub fn let_else(U) -> i64 { let mut x = 1; let r = &mut x; let Some(x) = Some(4) else { return 0; }; *r += x; let _ = x; 0 }
pub fn let_else_after(U) -> i64 { let mut x = 1; { let r = &mut x; let Some(x) = Some(4) else { return 0; }; *r += x; } x }
pub fn nested(U) -> i64 { let mut x = 1; let r = &mut x; let f = |x: i64| x + 1; *r = f(2); x }
pub fn item(U) -> i64 { let mut v = vec![1, 2]; for x in v.iter_mut() { let y = &mut *x; let x = 10; *y += x; } v[0] + v[1] }
"#
        .replace("U", U),
        &[
            ("shorthand", 0),
            ("shorthand_after", 6),
            ("while_let", 6),
            ("let_else", 0),
            ("let_else_after", 5),
            ("nested", 3),
            ("item", 23),
        ],
    );
}

/// The order of a compound assignment: the right side first on primitives, the place first on
/// a `String` (a reference or a string on the right), below a field too.
#[test]
fn compound_assignment_order_follows_the_operand_types() {
    ints(
        &r#"
fn nxt(c: &mut i64) -> i64 { *c += 1; *c }
pub fn prim(U) -> i64 { let mut c = 0; let mut v = vec![0, 0, 0]; v[nxt(&mut c) as usize] += nxt(&mut c); v[2] * 10 + v[1] }
pub fn lit(U) -> i64 { let mut c = 0; let mut v = vec![String::new(), String::new()]; v[nxt(&mut c) as usize - 1] += "a"; v[0].len() as i64 }
pub fn deep(U) -> i64 { let mut c = 0; state.items[nxt(&mut c) as usize - 1].name += &nxt(&mut c).to_string(); if state.items[0].name == "x2" { 1 } else { 0 } }
"#
        .replace("U", U),
        &[("prim", 10), ("lit", 1), ("deep", 1)],
    );
}

/// Labeled `break` and `continue` leave the loop they name, out of `for`, `while` and `loop`,
/// and out of `&mut` loops, whose elements go back.
#[test]
fn labeled_break_and_continue_leave_the_loop_they_name() {
    rust_ints(
        r#"
pub fn brk(U) -> i64 { let mut n = 0; 'outer: for i in 0..5 { for j in 0..5 { if j == 2 { continue 'outer; } if i == 3 { break 'outer; } n += 1; } } n }
pub fn val(U) -> i64 { let mut i = 0; let v = 'a: loop { loop { i += 1; if i > 4 { break 'a i * 10; } } }; v }
pub fn wh(U) -> i64 { let mut i = 0; let mut n = 0; 'w: while i < 10 { i += 1; for k in 0..3 { if k == 1 { continue 'w; } n += 1; } } n * 100 + i }
pub fn deep(U) -> i64 { let mut n = 0; 'a: for _ in 0..3 { for _ in 0..3 { for k in 0..3 { if k == 1 { continue 'a; } n += 1; } } } let mut m = 0; for i in 0..4 { m += i; } n * 100 + m }
pub fn muts(U) -> i64 { let mut v = vec![vec![1, 2], vec![3, 4], vec![5, 6]]; 'r: for row in v.iter_mut() { for x in row.iter_mut() { *x += 10; if *x == 13 { continue 'r; } if *x == 15 { break 'r; } } } v[0][0] + v[0][1] + v[1][0] + v[1][1] + v[2][0] + v[2][1] }
pub fn shadow(U) -> i64 { let mut n = 0; 'a: for i in 0..3 { 'a: for j in 0..3 { if j == 1 { continue 'a; } n += 1; } let _ = i; } n }
"#,
        &[
            ("brk", 6),
            ("val", 50),
            ("wh", 1010),
            ("deep", 306),
            ("muts", 61),
            ("shadow", 6),
        ],
    );
    fails(
        "pub fn f(ui: &mut Ui, state: &mut State) { loop { break 'nope; } }",
        "f",
        "names no loop",
    );
    fails(
        "pub fn f(ui: &mut Ui, state: &mut State) -> i64 { 'a: { 1 } }",
        "f",
        "labeled block",
    );
}

/// The constants of the float types and `std::f64::consts` are numbers, written out or through
/// a `use`; a constant the engine does not know is a diagnostic, not an enum value.
#[test]
fn float_constants_are_numbers() {
    let e = engine(&format!(
        r#"
use std::f64::consts::PI;
use std::f32::consts;
pub fn f({U}) -> String {{
    let xs = [f32::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX, f64::MIN_POSITIVE, f64::EPSILON];
    format!("{{}} {{}} {{}} {{}} {{}} {{}} {{}} {{}} {{}} {{}}", xs[0].is_nan(), xs[1] > f64::MAX, xs[2] < 0.0, xs[3] == f64::MAX,
        PI == std::f64::consts::PI, (consts::PI - 3.14159).abs() < 1e-5, (std::f64::consts::TAU - 2.0 * PI).abs() < 1e-12,
        f32::MAX as f64 > 3.4e38, f64::RADIX + u8::MAX as u32 as i64, 1.0 + f64::EPSILON > 1.0)
}}
"#
    ));
    assert_eq!(
        outcome(&e, "f"),
        Ok(HotVal::str(
            "true true true true true true true true 257 true"
        ))
    );
    fails(
        &format!("pub fn f({U}) -> f64 {{ f64::NOPE }}"),
        "f",
        "not a constant",
    );
    fails(
        &format!("pub fn f({U}) -> i64 {{ i64::NOPE }}"),
        "f",
        "not a constant",
    );
}

/// A closure keeps the copies it captures and changes from one call to the next (a `move`
/// counter); the function's variable stays as it was, and each closure has its own.
#[test]
fn a_move_closure_keeps_what_it_changes_across_calls() {
    rust_ints(
        r#"
pub fn counter(U) -> i64 { let mut n = 0; let mut f = move || { n += 1; n }; f(); f(); let c = f(); c * 10 + n }
pub fn two(U) -> i64 { let n = 5; let mut a = move || { let mut m = n; m += 1; m }; let mut v = vec![1]; let mut g = move || { v.push(2); v.len() as i64 }; a(); g(); g() * 100 + a() }
pub fn each(U) -> i64 { let mk = |start: i64| move || { let mut s = start; s += 1; s }; let mut k = 0; let mut f = move || { k += 1; k }; let mut h = move || { k += 10; k }; f(); h(); f() * 100 + h() + mk(1)() * 0 }
"#,
        &[("counter", 30), ("two", 306), ("each", 220)],
    );
}

/// A variant of the module's own enum named `Some`, written with its type (`E::Some`), is that
/// variant in calls, patterns and `&mut` bindings below it; a bare `Some` is `Option`'s (a
/// `use E::*` does not make it the enum's, as it does in Rust).
#[test]
fn a_user_variant_named_some_is_the_enums() {
    rust_ints(
        r#"
#[derive(Clone, Debug)]
pub enum E { Some(i64), Nothing }
pub fn g(U) -> i64 { let mut e = E::Some(1); if let E::Some(x) = &mut e { *x += 5; } match &mut e { E::Some(y) => { *y *= 2; } E::Nothing => {} } match e { E::Some(v) => v, E::Nothing => 0 } }
pub fn k(U) -> i64 { let e = E::Some(1); match e { E::Some(v) => v, E::Nothing => 0 } }
pub fn k2(U) -> i64 { let e = E::Some(1); if let E::Some(v) = e { v } else { 7 } }
pub fn k3(U) -> i64 { let e = E::Nothing; match e { E::Some(v) => v, E::Nothing => 1 } }
pub fn o(U) -> i64 { let mut o = Some(3); if let Option::Some(z) = &mut o { *z += 1; } if let Some(w) = &mut o { *w += 1; } o.unwrap() }
"#,
        &[("g", 12), ("k", 1), ("k2", 1), ("k3", 1), ("o", 5)],
    );
}

/// The place-first order of a `String` compound assignment, seen in the state the run leaves.
#[test]
fn compound_assignment_on_the_state_writes_the_element_the_place_named() {
    let e = engine(&format!(
        "fn nxt(c: &mut i64) -> i64 {{ *c += 1; *c }}\npub fn f({U}) {{ let mut c = 0; state.items[nxt(&mut c) as usize].name += &nxt(&mut c).to_string(); }}"
    ));
    let (_, state, _) = run(&e, "f");
    assert_eq!(field(&state, "items.1.name"), &HotVal::str("y2"));
    assert_eq!(field(&state, "items.0.name"), &HotVal::str("x"));
}

/// The length of a range is Rust's `usize`: 0 for an empty or reversed range, up to
/// `u64::MAX`, wrapped by `as` as Rust wraps it; a length past `u64::MAX` is a diagnostic.
/// `count()` gives the same without stepping through the range.
#[test]
fn range_lengths_are_rusts_usize() {
    let e = engine(&format!(
        r#"
pub fn f({U}) -> String {{
    format!("{{}} {{}} {{}} {{}} {{}} {{}} {{}} {{}}",
        (i64::MIN..i64::MAX).len() as i64, (i64::MIN..i64::MAX).len(), (5..1).len(), (5..=1).len(),
        (0..300).len() as u8, (0..i64::MAX).count(), (3..1).count(), (-5..=5).count())
}}
pub fn g({U}) -> usize {{ (i64::MIN..=i64::MAX).len() }}
"#
    ));
    assert_eq!(
        outcome(&e, "f"),
        Ok(HotVal::str(
            "-1 18446744073709551615 0 0 44 9223372036854775807 0 11"
        ))
    );
    assert!(outcome(&e, "g").unwrap_err().contains("too long"));
}

/// `v[nxt()] += &nxt().to_string()` and `v[nxt()] += &format!(..)` evaluate the place first.
#[test]
fn compound_assignment_with_a_reference_or_format_evaluates_the_place_first() {
    rust_ints(
        r#"
fn nxt(c: &mut i64) -> i64 { *c += 1; *c }
pub fn r(U) -> i64 { let mut c = 0; let mut v = vec![String::new(), String::new(), String::new()]; v[nxt(&mut c) as usize] += &nxt(&mut c).to_string(); if v[1] == "2" { 1 } else { 0 } }
pub fn f(U) -> i64 { let mut c = 0; let mut v = vec![String::new(), String::new(), String::new()]; v[nxt(&mut c) as usize] += &format!("{}", nxt(&mut c)); if v[1] == "2" { 1 } else { 0 } }
"#,
        &[("r", 1), ("f", 1)],
    );
}

/// `.clone()` of a closure copies what it owns: the two count apart, as compiled by rustc.
#[test]
fn a_cloned_closure_has_its_own_state() {
    rust_ints(
        "pub fn f(U) -> i64 { let mut n = 0; let mut a = move || { n += 1; n }; let mut b = a.clone(); a(); b() }
         pub fn g(U) -> i64 { let mut n = 0; let mut a = move || { n += 1; n }; a(); let mut b = a; b(); b(); a() * 10 + b() }",
        &[("f", 1), ("g", 24)],
    );
}
