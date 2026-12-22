//! Review 3 of the branch: defects in the fixes for review 2, each a failing test kept
//! `#[ignore]`d. Every expectation is what the same code gives compiled by rustc.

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

/// `break 'l value` out of a `&mut` loop puts the element back before it evaluates the value:
/// a change the value makes to the element is lost.
#[test]
fn review3_break_value_changing_the_element_is_lost() {
    rust_ints(
        r#"pub fn f(U) -> i64 { let mut v = vec![1, 2, 3]; let r = 'o: loop { for x in v.iter_mut() { break 'o { *x += 100; 7 }; } break 0; }; v[0] * 10 + r }
pub fn plain(U) -> i64 { let mut v = vec![1, 2, 3]; let mut r = 0; for x in v.iter_mut() { r = loop { break { *x += 100; 7 }; }; break; } v[0] * 10 + r }
fn rf(v: &mut Vec<i64>) -> i64 { for x in v.iter_mut() { return { *x += 100; 7 }; } 0 }
pub fn ret(U) -> i64 { let mut v = vec![1, 2, 3]; let r = rf(&mut v); v[0] * 10 + r }
fn qf(v: &mut Vec<i64>) -> Option<i64> { for x in v.iter_mut() { let y: Option<i64> = { *x += 100; None }; y?; } Some(0) }
pub fn q(U) -> i64 { let mut v = vec![1, 2, 3]; let r = qf(&mut v); v[0] * 10 + 7 + r.unwrap_or(0) }"#,
        &[("f", 1017), ("plain", 1017), ("ret", 1017), ("q", 1017)],
    );
}

/// A `move` closure that captures a `&mut` is compiled as a closure without `move`: the
/// copied variables it captures are shared with the function, so a change on either side is
/// seen by the other.
#[test]
fn review3_move_closure_with_a_mut_ref_shares_its_copies() {
    rust_ints(
        r#"
pub fn inside(U) -> i64 { let mut n = 1; let r = &mut state.count; let mut f = move || { n += 1; *r += n; }; f(); f(); state.count * 10 + n }
pub fn outside(U) -> i64 { let mut n = 1; let r = &mut state.count; let mut f = move || { *r += n; }; n = 100; f(); state.count * 1000 + n }
"#,
        &[("inside", 51), ("outside", 1100)],
    );
}

/// A widget built over a `&mut` loop element and added after the loop (valid Rust: the
/// element borrows live as long as the list's) edits the element's copy, which was put back
/// already: the edit is lost without a diagnostic.
#[test]

fn review3_widget_over_a_loop_element_added_later_is_a_silent_copy() {
    rust_ints(
        r#"
pub fn after(U) -> i64 { let mut vs = vec![1.0, 2.0]; let mut ks = Vec::new(); for x in vs.iter_mut() { ks.push(Knob::new(x)); } for k in ks { ui.add(k); } (vs[0] * 100.0 + vs[1]) as i64 }
pub fn kept(U) -> i64 { let mut vs = vec![1, 2]; let mut hs = Vec::new(); for x in vs.iter_mut() { hs.push(move || *x += 10); } for mut h in hs { h(); } vs[0] * 100 + vs[1] }
pub fn last(U) -> i64 { let mut vs = vec![1, 2]; let mut h = None; for x in vs.iter_mut() { h = Some(move || *x += 10); } if let Some(mut h) = h { h(); } vs[0] * 100 + vs[1] }
pub fn numbered(U) -> i64 { let mut vs = vec![1.0, 2.0]; let mut ks = Vec::new(); for (i, x) in vs.iter_mut().enumerate() { if i == 1 { continue; } *x += 10.0; ks.push(Knob::new(x)); } for k in ks { ui.add(k); } (vs[0] * 100.0 + vs[1]) as i64 - 3 }
pub fn fields(U) -> i64 { let mut ks = Vec::new(); for it in state.items.iter_mut() { ks.push(Knob::new(&mut it.on)); ks.len(); } let mut s = S { n: 0, xs: vec![1, 2] }; let mut hs = Vec::new(); for x in s.xs.iter_mut() { hs.push(move || *x += 1); } for mut h in hs { h(); } s.xs[0] * 10 + s.xs[1] }
pub fn now(U) -> i64 { let mut vs = vec![1.0, 2.0]; for x in vs.iter_mut() { ui.add(Knob::new(x)); *x += 0.0; } (vs[0] * 100.0 + vs[1]) as i64 }
pub fn changed(U) -> i64 { let mut vs = vec![1.0, 2.0]; let mut ks = Vec::new(); for x in vs.iter_mut() { *x += 10.0; ks.push(Knob::new(x)); } for k in ks { ui.add(k); } (vs[0] * 100.0 + vs[1]) as i64 }
"#,
        &[
            ("after", 203),
            ("changed", 1213),
            ("kept", 1112),
            ("last", 112),
            ("numbered", 1199),
            ("fields", 23),
            ("now", 203),
        ],
    );
}

/// `place op= &value` evaluates the place first in Rust; the index hoisting leaves a variable
/// index in place, so a right side that changes the variable moves the write.
#[test]
fn review3_compound_assign_reads_a_variable_index_after_the_right_side() {
    rust_ints(
        r#"pub fn f(U) -> i64 { let mut v = vec![String::new(), String::new()]; let mut i = 0; v[i] += &{ i += 1; format!("{i}") }; v[0].len() as i64 * 10 + v[1].len() as i64 }"#,
        &[("f", 10)],
    );
}

/// The smallest render-op budget `f` of `body` runs within.
fn min_ops(body: &str, f: &str) -> u32 {
    let (mut lo, mut hi) = (1u32, 10_000_000u32);
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let limits = EvalLimits::DEFAULT
            .with_max_render_ops(mid)
            .with_max_callback_ops(mid);
        let mut e = HotEngine::new(limits);
        e.upsert_module("m", &format!("{TYPES}\n{}", body.replace("U", U)))
            .expect("upserts");
        if try_run(&e, f).0.is_ok() {
            hi = mid
        } else {
            lo = mid + 1
        }
    }
    lo
}

/// `sort` and `sort_by_key` charge nothing for comparing numbers or strings (only parts of
/// lists and structs are counted): a sort of 4000 integers, about 46k comparisons, costs no
/// operation, so `loop { v.sort(); .. }` over a 16k list runs one sort per operation, about
/// 50k sorts in a default render budget (minutes of host time in a debug build).
#[test]
fn review3_sort_charges_fuel_for_its_comparisons() {
    let body = r#"
pub fn base(U) -> i64 { let v: Vec<i64> = (0..4000).map(|i| (i * 7919) % 4000).collect(); v.len() as i64 }
pub fn sort(U) -> i64 { let mut v: Vec<i64> = (0..4000).map(|i| (i * 7919) % 4000).collect(); v.sort(); v.len() as i64 }
pub fn key(U) -> i64 { let mut v: Vec<i64> = (0..4000).map(|i| (i * 7919) % 4000).collect(); v.sort_by_key(|x| *x); v.len() as i64 }
"#;
    let base = min_ops(body, "base");
    let sort = min_ops(body, "sort") - base;
    let key = min_ops(body, "key") - base;
    // At least one operation per element: a merge sort of 4000 does ~12 comparisons each.
    assert!(sort >= 4000, "sort: {sort} operations");
    assert!(
        key >= 2 * 4000,
        "sort_by_key: {key} operations (4000 of them key calls)"
    );
}

/// `f32` constants are `f32` values widened to `f64`; printed, they show the `f64` digits,
/// not the `f32` ones compiled Rust prints.
#[test]
fn review3_f32_constants_print_as_rust_prints_them() {
    let e = engine(
        &"pub fn f(U) -> String { format!(\"{} {} {}\", f32::EPSILON, std::f32::consts::PI, f32::MAX) }"
            .replace("U", U),
    );
    assert_eq!(
        outcome(&e, "f"),
        Ok(HotVal::Str(
            "0.00000011920929 3.1415927 340282350000000000000000000000000000000".into()
        ))
    );
}

/// `break`/`continue` naming a loop outside the closure they are in is a compile error, as in
/// rustc, even when the closure is never called; so is `break` outside any loop.
#[test]
fn a_label_outside_the_closure_is_a_compile_error() {
    for (src, want) in [
        (
            "pub fn f() -> i64 { 'o: for _ in 0..3 { let g = || { continue 'o; }; let _ = g; } 1 }",
            "names no loop",
        ),
        (
            "pub fn f() -> i64 { 'o: loop { let g = || { break 'o; }; let _ = g; break; } 1 }",
            "names no loop",
        ),
        (
            "pub fn f() -> i64 { let g = || { break; }; let _ = g; 1 }",
            "outside of a loop",
        ),
    ] {
        let mut e = HotEngine::new(EvalLimits::DEFAULT);
        let msg = match e.upsert_module("m", src) {
            Err(d) => format!("{d:?}"),
            Ok(_) => match e.call(&Imm::new(), "m", "f", vec![], None, None, &mut ()) {
                Err(d) => d.message,
                Ok(_) => panic!("{src}: ran"),
            },
        };
        assert!(msg.contains(want), "{src}: {msg}");
    }
}

/// On a primitive the right side comes first, so a variable index it changes is read after it.
#[test]
fn compound_assign_on_a_primitive_reads_the_index_after_the_right_side() {
    rust_ints(
        "pub fn f(U) -> i64 { let mut v = vec![0, 0]; let mut i = 0; v[i] += { i += 1; 5 }; v[0] * 10 + v[1] }",
        &[("f", 5)],
    );
}

/// A sort that runs out of operations at any point leaves the list exactly as it was.
#[test]
fn a_sort_out_of_fuel_leaves_the_list_as_it_was() {
    let src =
        "pub fn f(ui: &mut Ui, xs: &mut Vec<String>) { xs.push(String::from(\"z\")); xs.sort(); }";
    let start: Vec<HotVal> = (0..300)
        .map(|i| HotVal::str(format!("k{}", (i * 7919) % 301)))
        .collect();
    let mut done = false;
    for ops in (1..8000).step_by(31) {
        let limits = EvalLimits::DEFAULT.with_max_render_ops(ops);
        let mut e = HotEngine::new(limits);
        e.upsert_module("m", src).expect("upserts");
        let place = HotPlace::new(HotVal::list(start.clone()));
        let mut ui = Ui::default();
        let r = e.call(
            &Imm::new(),
            "m",
            "f",
            vec![RtVal::Window, RtVal::MutRef(place.clone())],
            None,
            Some(&mut ui),
            &mut (),
        );
        let got = place.get();
        match r {
            Ok(_) => {
                let mut want = start.clone();
                want.push(HotVal::str("z"));
                let mut want: Vec<String> = want.iter().map(|v| format!("{v:?}")).collect();
                want.sort();
                let got: Vec<String> = match got {
                    HotVal::List(l) => l.iter().map(|v| format!("{v:?}")).collect(),
                    _ => panic!(),
                };
                assert_eq!(got, want);
                done = true;
                break;
            }
            Err(d) => {
                assert!(
                    d.message.contains("operations") || d.message.contains("limit"),
                    "{}",
                    d.message
                );
                let HotVal::List(l) = got else { panic!() };
                assert!(l.len() == 300 || l.len() == 301, "{ops}");
                assert_eq!(&l[..300], &start[..], "{ops}: the list changed");
            }
        }
    }
    assert!(done, "the sort never finished within 8000 operations");
}

/// A binding the `&mut` alias pass renames (it shadows the variable an alias points into) is
/// named in diagnostics as the user wrote it.
#[test]
fn a_renamed_binding_is_named_as_written_in_diagnostics() {
    for (body, want) in [
        (
            "let mut v = vec![1]; let r = &mut v[0]; let v = 3; let k = v(); *r += 1; k",
            "`v`",
        ),
        (
            "let mut v = vec![1]; let r = &mut v[0]; let v = 5u8; let s = v.nope(); *r += 1; s",
            "`.nope()`",
        ),
        (
            "let mut v = vec![1]; let r = &mut v[0]; let v = \"a\"; let k = v - 1; *r += 1; k",
            "subtract",
        ),
    ] {
        let e = engine(&format!("pub fn f({U}) -> i64 {{ {body} }}"));
        let msg = outcome(&e, "f").unwrap_err();
        assert!(
            msg.contains(want) && !msg.contains("__hot"),
            "{body}: {msg}"
        );
    }
}

/// A `&mut` loop element handed out of the body is the element whatever place the list is:
/// a list of a list element (nested loops), an indexed list (`rows[j]`, `j` as at the loop's
/// start), a range of a list (`&mut v[a..b]`: the element `v[a + i]`), a list behind an alias
/// or a `&mut` parameter. Each value is what rustc gives (checked with a `Knob` that adds 1).
#[test]
fn a_loop_element_handed_out_is_the_element_of_any_list_place() {
    rust_ints(
        r#"
pub struct Row { pub cells: Vec<f64> }
pub fn nested(U) -> i64 { let mut rows = vec![Row { cells: vec![1.0, 2.0] }, Row { cells: vec![3.0] }]; let mut ks = Vec::new(); for row in rows.iter_mut() { for cell in row.cells.iter_mut() { *cell += 10.0; ks.push(Knob::new(cell)); } } for k in ks { ui.add(k); } (rows[0].cells[0] * 10000.0 + rows[0].cells[1] * 100.0 + rows[1].cells[0]) as i64 }
pub fn ranged(U) -> i64 { let mut rows = vec![vec![1.0, 2.0, 3.0], vec![4.0, 5.0, 6.0]]; let mut ks = Vec::new(); let mut a = 1; for row in rows.iter_mut() { for x in &mut row[a..] { a = 0; *x += 10.0; ks.push(Knob::new(x)); } a = 2; } for k in ks { ui.add(k); } let r = &rows; (r[0][0] + r[0][1] * 10.0 + r[0][2] * 100.0 + r[1][0] * 1000.0 + r[1][1] * 10000.0 + r[1][2] * 100000.0) as i64 }
pub fn indexed(U) -> i64 { let mut rows = vec![vec![1.0, 2.0], vec![3.0]]; let mut ks = Vec::new(); let mut j = 0; for x in rows[j].iter_mut() { j = 1; ks.push(Knob::new(x)); } for k in ks { ui.add(k); } (rows[0][0] * 10000.0 + rows[0][1] * 100.0 + rows[1][0]) as i64 + j }
pub fn kept(U) -> i64 { let mut rows = vec![vec![1, 2], vec![3]]; let mut hs = Vec::new(); for row in rows.iter_mut() { for (i, x) in row.iter_mut().enumerate() { *x += 10; hs.push(move || *x += 100 * (i as i64 + 1)); } } for mut h in hs { h(); } rows[0][0] * 10000 + rows[0][1] * 100 + rows[1][0] - 1000000 }
pub fn aliased(U) -> i64 { let mut rows = vec![vec![1.0], vec![2.0, 3.0]]; let mut ks = Vec::new(); let r = &mut rows[1]; for x in r.iter_mut() { ks.push(Knob::new(x)); } for k in ks { ui.add(k); } (rows[0][0] * 100.0 + rows[1][0] * 10.0 + rows[1][1]) as i64 }
fn knobs(xs: &mut Vec<f64>, ks: &mut Vec<Knob>) { for x in xs.iter_mut() { ks.push(Knob::new(x)); } }
fn knobs_bare(xs: &mut Vec<f64>, ks: &mut Vec<Knob>) { for x in xs { ks.push(Knob::new(x)); } }
pub fn param(U) -> i64 { let mut v = vec![1.0, 2.0]; let mut w = vec![5.0]; let mut ks = Vec::new(); knobs(&mut v, &mut ks); knobs_bare(&mut w, &mut ks); for k in ks { ui.add(k); } (v[0] * 100.0 + v[1] * 10.0 + w[0]) as i64 }
pub fn labeled(U) -> i64 { let mut rows = vec![vec![1.0, 2.0], vec![3.0, 4.0]]; let mut ks = Vec::new(); 'o: for row in rows.iter_mut() { for x in row.iter_mut() { if *x == 2.0 { continue 'o; } let rows = 0; ks.push(Knob::new(x)); ks.len() + rows; } } for k in ks { ui.add(k); } (rows[0][0] * 1000.0 + rows[0][1] * 100.0 + rows[1][0] * 10.0 + rows[1][1]) as i64 }
"#,
        &[
            ("nested", 121314),
            ("ranged", 1755531),
            ("indexed", 20304),
            ("kept", 131313),
            ("aliased", 134),
            ("labeled", 2245),
            ("param", 236),
        ],
    );
}

/// A place handed out over a list element, written after the list changed length (which
/// Rust forbids while the place lives), is a diagnostic: never a write to the element that
/// moved into its index.
#[test]
fn a_place_into_a_list_that_changed_length_is_a_diagnostic() {
    let e = engine(&format!(
        r#"
pub fn removed({U}) -> i64 {{ let mut v = vec![1.0, 2.0, 3.0]; let mut ks = Vec::new(); for x in v.iter_mut() {{ ks.push(Knob::new(x)); }} v.remove(0); for k in ks {{ ui.add(k); }} v.len() as i64 }}
pub fn cleared({U}) -> i64 {{ let mut v = vec![1.0, 2.0]; let k = Knob::new(&mut v[1]); v.clear(); ui.add(k); 0 }}
pub fn pushed({U}) -> i64 {{ let mut v = vec![1.0, 2.0]; let k = Knob::new(&mut v[0]); v.push(3.0); ui.add(k); 0 }}
"#
    ));
    for f in ["removed", "cleared", "pushed"] {
        let msg = outcome(&e, f).unwrap_err();
        assert!(msg.contains("changed length"), "{f}: {msg}");
    }
}

/// The place a method gives a `&mut` to, handed on, assigned and called on: `.get_mut(i)`,
/// a part of a list, `&mut self` methods below a variable, the `Option` methods. The values
/// are rustc's (`DIFF_PROBE`).
#[test]
fn a_place_a_method_returns_is_the_place() {
    rust_ints(
        r#"
fn up(a: i64, r: &mut i64) { *r += a; }
pub struct Bag { pub n: i64, pub xs: Vec<i64>, pub m: Option<i64> }
impl Bag {
    pub fn insert(&mut self, x: i64) -> bool { self.xs.push(x); true }
    pub fn grow(&mut self, k: i64) -> i64 { self.n += k; self.n }
}
pub struct Hold { pub b: Bag, pub bs: Vec<Bag> }
fn hold() -> Hold { Hold { b: Bag { n: 1, xs: vec![], m: Some(4) }, bs: vec![Bag { n: 2, xs: vec![], m: None }] } }
pub fn handed(U) -> i64 { let mut v = vec![1, 2, 3]; let mut i = 0; up({ i += 1; 10 }, v.get_mut(i).unwrap()); up(100, v.last_mut().unwrap()); let mut o = Some(5); up(1, o.as_mut().unwrap()); v[0] * 1000000 + v[1] * 1000 + v[2] + o.unwrap() }
pub fn order(U) -> i64 { let mut v = vec![0, 0, 0]; let mut i = 0; *v.get_mut(i).unwrap() += { i += 1; 5 }; v[0] * 100 + v[1] * 10 + i as i64 }
pub fn slices(U) -> i64 { let mut v = vec![1, 2, 3, 4]; up(10, &mut v[1..3][1]); v[2..][1] *= 5; if let Some(x) = v[..2].last_mut() { *x = 7; } v[0] * 1000 + v[1] * 100 + v[2] * 10 + v[3] }
pub fn receivers(U) -> i64 { let mut h = hold(); let a = h.b.grow(3); h.bs[0].grow(5); let mut f = || h.b.grow(1); f(); f(); let t = h.bs[0].grow(0); a * 10000 + h.b.n * 100 + t }
pub fn declared_insert_wins(U) -> i64 { let mut h = hold(); h.b.insert(6); h.bs[0].insert(7); h.b.xs[0] * 10 + h.bs[0].xs[0] }
pub fn taken(U) -> i64 { let mut h = hold(); let t = h.b.m.take().unwrap_or(0); let gone = h.b.m.is_none(); *h.b.m.get_or_insert(20) += 1; let old = h.b.m.replace(3).unwrap_or(0); if gone { t * 1000 + old * 10 + h.b.m.unwrap_or(0) } else { 0 } }
"#,
        &[
            ("handed", 1012109),
            ("order", 51),
            ("slices", 1850),
            ("receivers", 40607),
            ("declared_insert_wins", 67),
            ("taken", 4213),
        ],
    );
}
