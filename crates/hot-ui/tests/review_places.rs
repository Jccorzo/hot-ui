//! Review: `&mut` places and shared captures (cells), on the immediate-mode test backend.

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

fn field<'a>(v: &'a HotVal, name: &str) -> &'a HotVal {
    v.field(name)
        .unwrap_or_else(|| panic!("no field {name} in {v:?}"))
}

#[test]
#[ignore = "review: a `&mut` variable passed bare to a helper inside a non-move closure gets no cell; the change is lost"]
fn a_mut_state_handed_to_a_helper_inside_a_host_closure_is_written() {
    let e = engine(
        r#"
fn inc(s: &mut State) { s.count += 1; }
pub fn view(ui: &mut Ui, state: &mut State) -> i64 {
    ui.group(|ui| inc(state));
    state.count
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(out, HotVal::Int(1));
    assert_eq!(field(&state, "count"), &HotVal::Int(1));
}

#[test]
#[ignore = "review: a `&mut` variable passed bare to a helper inside a local closure gets no cell; the change is lost"]
fn a_mut_state_handed_to_a_helper_inside_a_local_closure_is_written() {
    let e = engine(
        r#"
fn inc(s: &mut State) { s.count += 1; }
pub fn view(ui: &mut Ui, state: &mut State) -> i64 {
    let mut go = || inc(state);
    go();
    go();
    state.count
}
"#,
    );
    let (out, _, _) = run(&e, "view");
    assert_eq!(out, HotVal::Int(2));
}

#[test]
#[ignore = "review: each host-called closure gets a fresh fuel budget, so a frame runs render_ops x callback_ops"]
fn callback_fuel_bounds_the_whole_run_not_each_host_closure() {
    let mut e = HotEngine::new(
        EvalLimits::DEFAULT
            .with_max_render_ops(2_000)
            .with_max_callback_ops(2_000),
    );
    e.upsert_module(
        "m",
        &format!(
            "{TYPES}\n{}",
            r#"
pub fn view(ui: &mut Ui, state: &mut State) -> i64 {
    let mut total = 0;
    for _ in 0..50 {
        ui.group(|ui| { for _ in 0..300 { total += 1; } });
    }
    total
}
"#
        ),
    )
    .expect("upserts");
    let (out, _, _) = try_run(&e, "view");
    assert!(out.is_err(), "ran {out:?} operations past both limits");
}

#[test]
#[ignore = "review: a place handed to a host value in a callee frame is dropped when that frame returns"]
fn a_widget_built_in_a_helper_writes_its_place_when_the_caller_adds_it() {
    let e = engine(
        r#"
fn knob(s: &mut State) -> Knob { Knob::new(&mut s.v).step(2.0) }
pub fn view(ui: &mut Ui, state: &mut State) -> f64 {
    ui.add(knob(state));
    state.v
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(out, HotVal::Float(3.0));
    assert_eq!(field(&state, "v"), &HotVal::Float(3.0));
}

#[test]
#[ignore = "review: a place handed to a host value inside a host closure is dropped when the closure returns"]
fn a_widget_built_in_a_closure_writes_its_place_when_added_after_it() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) -> f64 {
    let mut v = 1.0;
    let k = ui.group(|ui| Knob::new(&mut v));
    ui.add(k);
    v
}
"#,
    );
    let (out, _, _) = run(&e, "view");
    assert_eq!(out, HotVal::Float(2.0));
}
