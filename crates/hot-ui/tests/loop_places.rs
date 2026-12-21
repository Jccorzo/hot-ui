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
    for row in &mut state.items { row.name.push('-'); break; }
    first_off(&mut state.items)
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(out, HotVal::Bool(true));
    assert_eq!(field(&state, "items.0.on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "items.0.name"), &HotVal::str("found"));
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
