//! Loops that change the elements of a list where they are (`for row in &mut rows`,
//! `rows.iter_mut()`, `.iter_mut().enumerate()`, a `&mut Vec` parameter), alone and with host
//! calls handed `&mut row.on`, on the immediate-mode backend of `imm` (the setup is that of
//! `host_places.rs`).
//!
//! `&mut` places handed to host calls, on an immediate-mode backend shaped like egui (see
//! `imm`): a host widget writes the guest's place while it runs (`ui.checkbox(&mut s.on, ..)`),
//! or later through a widget it returned (`ui.add(Knob::new(&mut s.v))`), from the function
//! itself or from closures the host runs at once (`ui.group(|ui| ..)`); and the `&mut`
//! parameter of the entry function, passed as a `HotPlace`, holds its final value when the run
//! ends.

#![cfg(feature = "vm")]

mod imm;
use imm::*;

use hot_ui::{EvalLimits, HotEngine, HotPlace, HotVal, RtVal};

const TYPES: &str = r#"
#[derive(Clone, Debug, Default)]
pub struct Item { pub on: bool, pub name: String }

#[derive(Clone, Debug, Default)]
pub struct State { pub on: bool, pub name: String, pub v: f64, pub count: i64, pub items: Vec<Item> }

pub fn init() -> State {
    State {
        on: false,
        name: "a".to_string(),
        v: 1.0,
        count: 0,
        items: vec![Item { on: false, name: "x".to_string() }, Item { on: true, name: "y".to_string() }],
    }
}
"#;

fn engine(body: &str) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("m", &format!("{TYPES}\n{body}"))
        .expect("upserts");
    e
}

/// Runs `f(ui, state)` with the state of `init()` passed as a place; returns what `f` returned,
/// the state left in the place, and the ui's log.
fn run(e: &HotEngine, f: &str) -> (HotVal, HotVal, Vec<String>) {
    let (out, place, ui) = try_run(e, f);
    match out {
        Ok(v) => (v, place.get(), ui.log),
        Err(d) => panic!("{f} failed: {d}"),
    }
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

fn field<'a>(v: &'a HotVal, path: &str) -> &'a HotVal {
    let mut cur = v;
    for seg in path.split('.') {
        cur = match seg.parse::<usize>() {
            Ok(i) => match cur {
                HotVal::List(items) => &items[i],
                other => panic!("no index {i} in {other:?}"),
            },
            Err(_) => cur
                .field(seg)
                .unwrap_or_else(|| panic!("no field {seg} in {cur:?}")),
        };
    }
    cur
}

#[test]
fn assigning_an_element_writes_the_list() {
    let e = engine(
        r#"
fn all_on(rows: &mut Vec<Item>) {
    for row in rows { row.on = true; }
}
fn rename(rows: &mut Vec<Item>) {
    for row in rows.iter_mut() { row.name.push('!'); }
}
pub fn view(ui: &mut Ui, state: &mut State) -> Vec<i64> {
    all_on(&mut state.items);
    rename(&mut state.items);
    for row in &mut state.items { row.name.push('?'); }
    for (i, row) in state.items.iter_mut().enumerate() { row.name = format!("{}{}", row.name, i); }
    let mut nums = vec![1, 2, 3];
    for n in nums.iter_mut() { *n *= 10; }
    for n in &mut nums { *n += 1; }
    nums
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(
        out,
        HotVal::list(vec![HotVal::Int(11), HotVal::Int(21), HotVal::Int(31)])
    );
    assert_eq!(field(&state, "items.0.on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "items.1.on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "items.0.name"), &HotVal::str("x!?0"));
    assert_eq!(field(&state, "items.1.name"), &HotVal::str("y!?1"));
}

#[test]
fn a_host_call_in_the_loop_writes_the_element() {
    let e = engine(
        r#"
fn rows(ui: &mut Ui, rows: &mut Vec<Item>) {
    for row in rows.iter_mut() {
        ui.group(|ui| { ui.text(&mut row.name); });
    }
}
pub fn view(ui: &mut Ui, state: &mut State) {
    for row in &mut state.items {
        ui.checkbox(&mut row.on, "row");
    }
    rows(ui, &mut state.items);
    for (i, row) in state.items.iter_mut().enumerate() {
        if i == 0 { continue; }
        ui.text(&mut row.name);
    }
}
"#,
    );
    let (_, state, log) = run(&e, "view");
    assert_eq!(log, vec!["checkbox row", "checkbox row"]);
    assert_eq!(field(&state, "items.0.on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "items.1.on"), &HotVal::Bool(false));
    assert_eq!(field(&state, "items.0.name"), &HotVal::str("x+"));
    assert_eq!(field(&state, "items.1.name"), &HotVal::str("y++"));
}

#[test]
fn break_and_return_keep_what_the_iteration_changed() {
    let e = engine(
        r#"
fn first_off(rows: &mut Vec<Item>) -> bool {
    for row in rows.iter_mut() {
        if !row.on { row.on = true; row.name = String::from("found"); return true; }
    }
    false
}
pub fn view(ui: &mut Ui, state: &mut State) -> bool {
    let found = first_off(&mut state.items);
    for row in &mut state.items { row.name.push('-'); break; }
    found
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(out, HotVal::Bool(true));
    assert_eq!(field(&state, "items.0.on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "items.0.name"), &HotVal::str("found-"));
    assert_eq!(field(&state, "items.1.name"), &HotVal::str("y"));
}

#[test]
fn by_value_and_by_ref_loops_are_unchanged() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) -> i64 {
    let mut n = 0;
    for row in &state.items { if row.on { n += 1; } }
    for mut row in state.items.clone() { row.on = !row.on; if row.on { n += 10; } }
    n
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(out, HotVal::Int(11));
    assert_eq!(field(&state, "items.0.on"), &HotVal::Bool(false));
}

#[test]
fn iter_mut_outside_a_for_loop_is_a_diagnostic() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) {
    state.items.iter_mut().for_each(|row| row.on = true);
}
"#,
    );
    let (out, _, _) = try_run(&e, "view");
    let d = out.unwrap_err();
    assert!(d.message.contains("`.iter_mut()`"), "{d}");
}

#[test]
fn assigning_a_place_below_a_local() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) -> Vec<i64> {
    let mut v = vec![1, 2, 3];
    v[0] = 10;
    v[1] += 5;
    let i = 2;
    v[i] *= 3;
    state.items[1].name = String::from("z");
    state.items[0].on = !state.items[0].on;
    let mut grid = vec![vec![0, 0], vec![0, 0]];
    grid[1][0] = 7;
    for x in 0..2 {
        if x == 1 { break; }
        v[x] -= 1;
    }
    v.push(grid[1][0]);
    v
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(
        out,
        HotVal::list(vec![
            HotVal::Int(9),
            HotVal::Int(7),
            HotVal::Int(9),
            HotVal::Int(7)
        ])
    );
    assert_eq!(field(&state, "items.1.name"), &HotVal::str("z"));
    assert_eq!(field(&state, "items.0.on"), &HotVal::Bool(true));
    let (out, _, _) = try_run(
        &engine("pub fn view(ui: &mut Ui, state: &mut State) { let mut v = vec![1]; v[3] = 2; }"),
        "view",
    );
    assert!(out.is_err());
}

#[test]
fn compound_assignment_below_a_parameter_and_a_capture() {
    let e = engine(
        r#"
#[derive(Clone, Debug, Default)]
pub struct In { pub x: f64 }
#[derive(Clone, Debug, Default)]
pub struct Out { pub i: In, pub n: Vec<i64> }
fn flip(s: &mut State, i: usize) { s.items[i].on = !s.items[i].on; }
pub fn view(ui: &mut Ui, state: &mut State) -> (f64, i64) {
    flip(state, 0);
    state.items[1].name += "!";
    let mut o = Out { i: In { x: 1.0 }, n: vec![1, 2] };
    o.i.x -= 0.25;
    o.n[1] += 40;
    ui.group(|ui| { o.i.x *= 2.0; state.items[0].name = String::from("c"); });
    let mut go = || o.n[0] -= 1;
    go();
    (o.i.x, o.n[0] + o.n[1])
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(
        out,
        HotVal::tuple(vec![HotVal::Float(1.5), HotVal::Int(42)])
    );
    assert_eq!(field(&state, "items.0.on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "items.0.name"), &HotVal::str("c"));
    assert_eq!(field(&state, "items.1.name"), &HotVal::str("y!"));
}

#[test]
fn a_move_closure_writes_through_a_mut_reference_it_captures() {
    let e = engine(
        r#"
fn inc(s: &mut State) { s.count += 1; }
fn twice(s: &mut State) { let mut f = move || inc(s); f(); f(); }
pub fn view(ui: &mut Ui, state: &mut State) -> (i64, i64) {
    let mut f = move || state.count += 1;
    f();
    ui.group(move |ui| { state.count += 10; ui.checkbox(&mut state.on, "on"); });
    twice(state);
    let mut n = 5;
    let mut g = move || { n += 1; n };
    g();
    (state.count, n)
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(out, HotVal::tuple(vec![HotVal::Int(13), HotVal::Int(5)]));
    assert_eq!(field(&state, "on"), &HotVal::Bool(true));
}

#[test]
fn list_methods_change_the_list_in_place() {
    let e = engine(
        r#"
use std::cmp::Ordering;
fn tidy(v: &mut Vec<i64>) { v.sort(); v.dedup(); }
pub fn view(ui: &mut Ui, state: &mut State) -> String {
    let mut v = vec![3, 1, 2, 3, 3, 9];
    let r = v.remove(0);
    v.insert(1, 7);
    v.swap(0, 1);
    tidy(&mut v);
    let mut w = v.clone();
    w.reverse();
    w.truncate(2);
    let d: Vec<i64> = v.drain(1..3).collect();
    let mut all = vec![1, 2, 3];
    let rest = all.drain(1..);
    let gone = all.drain(..);
    state.items.sort_by(|a, b| b.name.cmp(&a.name));
    state.items.insert(0, Item { on: true, name: String::from("w") });
    let first = state.items.remove(1);
    state.items[0].name.insert_str(0, "<");
    state.items[0].name.insert(1, '-');
    let mut s = String::from("héllo");
    s.truncate(3);
    let c = s.remove(1);
    let mut t = String::from("x");
    t.clear();
    let mut e: Vec<i64> = vec![5];
    e.clear();
    let o = 1.cmp(&2);
    let p = 2.5_f64.partial_cmp(&1.0);
    format!(
        "{} {:?} {:?} {:?} {:?} {:?} {:?} {} {} {} {:?} {} {:?} {:?} {}",
        r, v, w, d, rest, gone, all, first.name, s, c, t, e.len(), o, p,
        o == Ordering::Less && o.reverse() == Ordering::Greater
    )
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(
        out,
        HotVal::str("3 [1, 7, 9] [9, 7] [2, 3] [2, 3] [1] [] y h é \"\" 0 Less Some(Greater) true")
    );
    assert_eq!(field(&state, "items.0.name"), &HotVal::str("<-w"));
    assert_eq!(field(&state, "items.1.name"), &HotVal::str("x"));
}

#[test]
fn list_methods_fail_as_rust_panics() {
    for (src, want) in [
        (
            "let mut v = vec![1]; v.remove(3);",
            "removal index (is 3) should be < len (is 1)",
        ),
        (
            "let mut v = vec![1]; v.insert(3, 0);",
            "insertion index (is 3) should be <= len (is 1)",
        ),
        (
            "let mut v = vec![1]; v.swap(0, 2);",
            "the len is 1 but the index is 2",
        ),
        (
            "let mut v = vec![1]; v.drain(0..4);",
            "range end index 4 out of range",
        ),
        (
            "let mut s = String::from(\"é\"); s.truncate(1);",
            "not a char boundary",
        ),
    ] {
        let e = engine(&format!(
            "pub fn view(ui: &mut Ui, state: &mut State) {{ {src} }}"
        ));
        let (out, _, _) = try_run(&e, "view");
        let d = out.unwrap_err();
        assert!(d.message.contains(want), "{src}: {d}");
    }
}

#[test]
fn an_ordering_matches_its_variants() {
    let e = engine(
        r#"
use std::cmp::Ordering;
pub fn view(ui: &mut Ui, state: &mut State) -> i64 {
    let mut n = 0;
    for (a, b) in [(1, 2), (2, 2), (3, 2)] {
        n = n * 10 + match a.cmp(&b) {
            Ordering::Less => 1,
            Ordering::Equal => 2,
            Ordering::Greater => 3,
        };
    }
    if "b".cmp("a").then(Ordering::Less).is_gt() { n += 1000; }
    n
}
"#,
    );
    let (out, _, _) = run(&e, "view");
    assert_eq!(out, HotVal::Int(1123));
}

#[test]
fn sorting_and_ranges_never_panic_and_follow_rust() {
    let e = engine(
        r#"
use std::cmp::Ordering;
pub fn view(ui: &mut Ui, state: &mut State) -> String {
    let mut f = vec![2.5, -1.0, 0.0 / 0.0, 1.0];
    f.sort_by(|a, b| a.total_cmp(b));
    let mut w: Vec<i64> = vec![5, 3, 9, 1];
    w.sort_by(|_, _| Ordering::Less);
    let mut k = vec![(2, "b"), (1, "a"), (2, "a")];
    k.sort_by_key(|p| p.0);
    let r = 0.0..=(0.0 / 0.0);
    format!("{:?} {} {:?} {} {} {} {}", (f[1], f[2]), w.len(), k, r.contains(&1.0), (1..1).is_empty(), (2..=1).is_empty(), (0..=i64::MAX).len())
}
"#,
    );
    let (out, _, _) = run(&e, "view");
    assert_eq!(
        out,
        HotVal::str("(-1.0, 1.0) 4 [(1, \"a\"), (2, \"b\"), (2, \"a\")] false true true 9223372036854775808")
    );
    for (src, want) in [
        ("let mut v = vec![1.0, 0.5]; v.sort();", "total_cmp"),
        (
            "let mut v = vec![1, 2]; v.sort_by_key(|x| *x as f64 * 0.5);",
            "total_cmp",
        ),
        ("let x = 1.0_f64.clamp(2.0, 1.0);", "at most the maximum"),
        ("let n = (i64::MIN..=i64::MAX).len();", "too long"),
        ("let b = (0..=3).contains(&1.5);", "expects an integer"),
        (
            "let mut v = vec![(1.0, 2)]; v.push((0.0 / 0.0, 1)); v.sort_by_key(|p| p.clone());",
            "no order",
        ),
    ] {
        let e = engine(&format!(
            "pub fn view(ui: &mut Ui, state: &mut State) {{ {src} }}"
        ));
        let (out, _, _) = try_run(&e, "view");
        let d = match out {
            Err(d) => d,
            Ok(v) => panic!("{src}: ok {v:?}"),
        };
        assert!(d.message.contains(want), "{src}: {d}");
    }
}

/// Each way out of an iteration of a `&mut` loop puts the element back: the end of the body,
/// `continue`, `break`, `return`, `?`, a `let .. else` that returns; a `return` in a closure
/// the body makes leaves the closure only. Over a sub-slice the elements are those of the list.
#[test]
fn every_way_out_of_an_iteration_puts_the_element_back() {
    let e = engine(
        r#"
fn ret(v: &mut Vec<i64>) -> i64 { for x in v.iter_mut() { *x += 1; if *x == 2 { return 5; } } 0 }
fn q(v: &mut Vec<i64>) -> Option<i64> { for x in v.iter_mut() { *x += 1; let y: Option<i64> = None; y?; } Some(0) }
fn q_ok(v: &mut Vec<i64>) -> Option<i64> { for x in v.iter_mut() { *x += 1; let y = Some(1); y?; } Some(0) }
fn le(v: &mut Vec<i64>) -> i64 { for x in v.iter_mut() { *x += 1; let Some(_) = None::<i64> else { return 3; }; } 0 }
fn nested(v: &mut Vec<Vec<i64>>) -> i64 { for row in v.iter_mut() { for x in row.iter_mut() { *x += 1; if *x == 2 { return 1; } } } 0 }
pub fn view(ui: &mut Ui, state: &mut State) -> String {
    let mut end = vec![1, 2]; for x in end.iter_mut() { *x += 1; }
    let mut cont = vec![1, 2]; for x in &mut cont { *x += 1; if *x > 0 { continue; } *x = 100; }
    let mut brk = vec![1, 2]; for x in &mut brk { *x += 1; break; }
    let mut r = vec![1, 2]; let a = ret(&mut r);
    let mut qv = vec![1, 2]; let b = q(&mut qv);
    let mut qo = vec![1, 2]; let c = q_ok(&mut qo);
    let mut lv = vec![1, 2]; let d = le(&mut lv);
    let mut nv = vec![vec![1, 5], vec![7]]; let n = nested(&mut nv);
    let mut cl = vec![1, 2]; for x in cl.iter_mut() { let f = |k: i64| -> i64 { return k * 2; }; *x = f(*x); }
    let mut sub = vec![1, 2, 3, 4]; for (i, x) in sub[1..=2].iter_mut().enumerate() { *x += 10 * (i as i64 + 1); }
    let mut tail = vec![1, 2, 3]; for x in &mut tail[..2] { *x = 0; }
    format!("{end:?} {cont:?} {brk:?} {r:?}{a} {qv:?}{b:?} {qo:?}{c:?} {lv:?}{d} {nv:?}{n} {cl:?} {sub:?} {tail:?}")
}
pub fn out_of_range(ui: &mut Ui, state: &mut State) { let mut v = vec![1, 2]; for x in &mut v[1..3] { *x = 0; } }
"#,
    );
    let (out, _, _) = run(&e, "view");
    assert_eq!(
        out,
        HotVal::str(
            "[2, 3] [2, 3] [2, 2] [2, 2]5 [2, 2]None [2, 3]Some(0) [2, 2]3 [[2, 5], [7]]1 [2, 4] [1, 12, 23, 4] [0, 0, 3]"
        )
    );
    let (out, _, _) = try_run(&e, "out_of_range");
    let d = match out {
        Err(d) => d,
        Ok(v) => panic!("ok {v:?}"),
    };
    assert!(d.message.contains("out of bounds"), "{d}");
}
