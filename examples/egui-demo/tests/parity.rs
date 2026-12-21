//! Each view run compiled and interpreted in the same headless frames: what egui painted, its
//! platform output, and the view's value must be equal.

#![cfg(feature = "vm")]

mod common;

use common::{assert_same_frames, interpreted, run};
use egui_demo::views;
use egui_demo::{EguiBackend, engine};
use hot_ui::HotVal;

fn frames(n: usize) -> Vec<Vec<egui::Event>> {
    vec![vec![]; n]
}

/// Runs `compiled` and `module::function` over `events`; asserts equal frames, and returns the
/// values (compiled, interpreted).
fn parity<T>(
    events: &[Vec<egui::Event>],
    compiled: impl FnMut(&mut egui::Ui) -> T,
    module: &str,
    function: &str,
    args: Vec<HotVal>,
) -> (Vec<T>, Vec<HotVal>) {
    let engine = engine();
    let backend = EguiBackend::current();
    let (a, va) = run(events, compiled);
    let (b, vb) = run(
        events,
        interpreted(&engine, &backend, module, function, args),
    );
    assert_same_frames(&format!("{module}::{function}"), &a, &b);
    assert!(engine.take_callback_errors().is_empty());
    (va, vb)
}

#[test]
fn text() {
    parity(&frames(2), views::text::text, "views::text", "text", vec![]);
}

#[test]
fn buttons() {
    let (a, b) = parity(
        &frames(2),
        |ui| views::buttons::buttons(ui, 1),
        "views::buttons",
        "buttons",
        vec![HotVal::Int(1)],
    );
    assert_eq!(a.iter().map(|v| HotVal::Bool(*v)).collect::<Vec<_>>(), b);
}

#[test]
fn layout() {
    parity(
        &frames(3),
        |ui| views::layout::layout(ui, 4),
        "views::layout",
        "layout",
        vec![HotVal::Int(4)],
    );
}

#[test]
fn inner_ui_is_the_child() {
    let (a, b) = parity(
        &frames(1),
        views::layout::row_is_horizontal,
        "views::layout",
        "row_is_horizontal",
        vec![],
    );
    assert_eq!(a, vec![true]);
    assert_eq!(b, vec![HotVal::Bool(true)]);
}

#[test]
fn containers() {
    parity(
        &frames(3),
        |ui| views::containers::containers(ui, 12),
        "views::containers",
        "containers",
        vec![HotVal::Int(12)],
    );
}

#[test]
fn container_values() {
    let (a, b) = parity(
        &frames(2),
        views::containers::container_values,
        "views::containers",
        "container_values",
        vec![],
    );
    for (x, y) in a.iter().zip(&b) {
        assert_eq!(HotVal::Float(f64::from(*x)), *y);
    }
}

#[test]
fn misc() {
    let names = vec!["ann".to_string(), "bo".to_string()];
    let hot = HotVal::list(names.iter().map(HotVal::str).collect());
    parity(
        &frames(3),
        |ui| views::misc::misc(ui, names.clone()),
        "views::misc",
        "misc",
        vec![hot],
    );
}

#[test]
fn widgets() {
    parity(
        &frames(2),
        |ui| views::widgets::widgets(ui, 0.4),
        "views::widgets",
        "widgets",
        vec![HotVal::Float(0.4)],
    );
}

#[test]
fn responses() {
    let (a, b) = parity(
        &frames(2),
        views::responses::responses,
        "views::responses",
        "responses",
        vec![],
    );
    assert_eq!(a.iter().map(HotVal::str).collect::<Vec<_>>(), b);
}

#[test]
fn values_print_as_compiled() {
    let (a, b) = parity(
        &frames(1),
        views::responses::formatted,
        "views::responses",
        "formatted",
        vec![],
    );
    assert_eq!(a.iter().map(HotVal::str).collect::<Vec<_>>(), b);
    // Printed by the values' own `Debug` and `Display`, not as `<type name>`.
    assert!(!a[0].contains('<'), "{}", a[0]);
    assert!(a[0].contains("[1.5 -2.0]"), "{}", a[0]);
}

#[test]
fn bench_rows_view() {
    let (a, b) = parity(
        &frames(2),
        |ui| views::bench::bench_rows(ui, 25),
        "views::bench",
        "bench_rows",
        vec![HotVal::Int(25)],
    );
    assert_eq!(
        a.iter().map(|n| HotVal::Int(*n as i64)).collect::<Vec<_>>(),
        b
    );
}

#[test]
fn bench_view() {
    let (a, b) = parity(
        &frames(2),
        |ui| views::bench::bench(ui, 25),
        "views::bench",
        "bench",
        vec![HotVal::Int(25)],
    );
    assert_eq!(
        a.iter().map(|n| HotVal::Int(*n as i64)).collect::<Vec<_>>(),
        b
    );
}

/// The comparison bites: a view whose interpreted text differs by one label does not match.
#[test]
fn a_changed_view_differs() {
    let mut engine = engine();
    let src = egui_demo::sources::ALL
        .iter()
        .find(|(name, _)| *name == "views::text")
        .unwrap()
        .1
        .replace("A plain label", "A plain label!");
    engine.upsert_module("views::text", &src).unwrap();
    let backend = EguiBackend::current();
    let (a, _) = run(&frames(1), views::text::text);
    let (b, _) = run(
        &frames(1),
        interpreted(&engine, &backend, "views::text", "text", vec![]),
    );
    assert_ne!(a, b);
}

/// Where the counter's button is (the same layout as `views::buttons::counter`).
fn counter_button_center() -> egui::Pos2 {
    let mut at = egui::Pos2::ZERO;
    run(&frames(1), |ui| {
        ui.label("Count: 0");
        at = ui.button("Increment").rect.center();
    });
    at
}

#[test]
fn clicking_a_button() {
    let events = common::click_at(counter_button_center());
    let (a, b) = parity(
        &events,
        |ui| views::buttons::counter(ui, 0),
        "views::buttons",
        "counter",
        vec![HotVal::Int(0)],
    );
    let a: Vec<HotVal> = a.into_iter().map(HotVal::Bool).collect();
    assert_eq!(a, b);
    assert!(
        a.contains(&HotVal::Bool(true)),
        "the click registered: {a:?}"
    );
}

#[test]
fn clicking_in_the_buttons_view() {
    let mut at = egui::Pos2::ZERO;
    run(&frames(1), |ui| at = ui.button("Plain").rect.center());
    let (a, b) = parity(
        &common::click_at(at),
        |ui| views::buttons::buttons(ui, 0),
        "views::buttons",
        "buttons",
        vec![HotVal::Int(0)],
    );
    let a: Vec<HotVal> = a.into_iter().map(HotVal::Bool).collect();
    assert_eq!(a, b);
    assert!(a.contains(&HotVal::Bool(true)));
}

/// Hovering the tooltip button of the responses view over a few frames shows the tooltip the
/// same way.
#[test]
fn hover_tooltip() {
    let mut at = egui::Pos2::ZERO;
    run(&frames(1), |ui| at = ui.button("hover me").rect.center());
    let mut events = vec![vec![], vec![egui::Event::PointerMoved(at)]];
    events.extend(vec![vec![]; 40]);
    let (a, b) = parity(
        &events,
        views::responses::responses,
        "views::responses",
        "responses",
        vec![],
    );
    assert_eq!(a.iter().map(HotVal::str).collect::<Vec<_>>(), b);
    let (shown, _) = run(&events, views::responses::responses);
    assert!(
        shown.iter().any(|f| f.contains("more in the tooltip")),
        "the tooltip showed"
    );
}

#[test]
fn closures_change_the_variables_they_capture() {
    let (a, b) = parity(
        &frames(1),
        views::layout::counted_rows,
        "views::layout",
        "counted_rows",
        vec![],
    );
    assert_eq!(a, vec![13]);
    assert_eq!(b, vec![HotVal::Int(13)]);
}
