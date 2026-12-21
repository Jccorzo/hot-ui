//! Mistakes in interpreted views are diagnostics with readable messages and near-miss hints,
//! and never panic: the frame they ran in still finishes.

#![cfg(feature = "vm")]

mod common;

use egui_demo::EguiBackend;
use hot_ui::{HotDiagnostic, HotEngine};

/// Runs `body` as the body of `fn v(ui: &mut egui::Ui)` in a headless frame; returns its
/// diagnostic.
fn diag_of(body: &str) -> HotDiagnostic {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    let src = format!(
        "use egui::{{Button, Color32, Frame, RichText}};\npub fn v(ui: &mut egui::Ui) {{\n{body}\n}}\n"
    );
    engine.upsert_module("m", &src).unwrap();
    let backend = EguiBackend::current();
    let mut result = None;
    let ctx = egui::Context::default();
    let out = ctx.run_ui(common::input(0, vec![]), |ui| {
        result = Some(backend.run_view(&engine, "m", "v", ui, vec![]));
    });
    common::frame_text(out);
    match result.unwrap() {
        Ok(v) => panic!("`{body}` ran (to {v:?}) instead of failing"),
        Err(d) => d,
    }
}

fn assert_diag(body: &str, message: &str, hint: Option<&str>) {
    let d = diag_of(body);
    assert!(
        d.message.contains(message),
        "`{body}`: message {:?} lacks {message:?}",
        d.message
    );
    if let Some(h) = hint {
        let got = d.hint.clone().unwrap_or_default();
        assert!(
            got.contains(h),
            "`{body}`: hint {got:?} lacks {h:?} (message {:?})",
            d.message
        );
    }
    assert_eq!(d.line, 3, "`{body}`: at line {} ({})", d.line, d.message);
}

#[test]
fn unknown_ui_method() {
    assert_diag(
        "ui.lable(\"x\");",
        "unknown method `.lable()`",
        Some("label"),
    );
}

#[test]
fn unknown_builder_method() {
    assert_diag(
        "ui.add(Button::new(\"x\").fil(Color32::RED));",
        "unknown method `.fil()` on Button",
        Some("fill"),
    );
}

#[test]
fn method_of_another_builder() {
    assert_diag(
        "ui.add(Button::new(\"x\").striped(true));",
        "unknown method `.striped()` on Button",
        None,
    );
}

#[test]
fn unknown_response_method() {
    assert_diag(
        "let _ = ui.button(\"x\").clickd();",
        "unknown method `.clickd()`",
        Some("clicked"),
    );
}

#[test]
fn unknown_value_method() {
    assert_diag(
        "ui.label(RichText::new(\"x\").strog());",
        "unknown method `.strog()`",
        Some("strong"),
    );
}

#[test]
fn unknown_function() {
    assert_diag(
        "ui.add(egui::Buton::new(\"x\"));",
        "unknown function `egui::Buton::new`",
        Some("Button::new"),
    );
}

#[test]
fn wrong_argument_type() {
    assert_diag(
        "ui.add_space(\"wide\");",
        "`add_space` expects a number as argument 1, got str",
        None,
    );
    assert_diag(
        "ui.add(Button::new(\"x\").fill(3));",
        "`fill` expects a Color32 as argument 1, got int",
        None,
    );
    assert_diag(
        "ui.colored_label(\"red\", \"text\");",
        "`colored_label` expects a Color32 as argument 1, got str",
        None,
    );
    assert_diag(
        "ui.add(42);",
        "`add` expects a widget (`Button::new(..)`, `Label::new(..)`, ...) as argument 1, got int",
        None,
    );
}

#[test]
fn wrong_argument_count() {
    assert_diag(
        "ui.label(\"a\", \"b\");",
        "`label` takes 1 argument(s), got 2",
        None,
    );
    assert_diag(
        "ui.add(Button::new(\"x\").small(true));",
        "`.small()` takes 0 argument(s), got 1",
        None,
    );
}

#[test]
fn container_given_to_add() {
    assert_diag(
        "ui.add(Frame::new());",
        "`add` takes a widget; Frame is a container, shown with `.show(ui, |ui| ..)`",
        None,
    );
}

#[test]
fn error_inside_a_nested_closure() {
    let d = diag_of("ui.horizontal(|ui| {\n ui.lable(\"x\");\n });");
    assert!(
        d.message.contains("unknown method `.lable()`"),
        "{}",
        d.message
    );
}

#[test]
fn error_in_a_frame_body() {
    let d = diag_of("Frame::new().show(ui, |ui| {\n ui.add_space(\"x\");\n });");
    assert!(
        d.message.contains("`add_space` expects a number"),
        "{}",
        d.message
    );
}

#[test]
fn unbounded_nesting_is_a_diagnostic_not_a_stack_overflow() {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    let src = "pub fn v(ui: &mut egui::Ui, d: i64) {\n if d > 0 { ui.scope(|ui| { v(ui, d - 1); }); } else { ui.label(\"leaf\"); }\n}\n";
    engine.upsert_module("m", src).unwrap();
    let backend = EguiBackend::current();
    let ctx = egui::Context::default();
    let mut results = Vec::new();
    let out = ctx.run_ui(common::input(0, vec![]), |ui| {
        for depth in [3, 1000] {
            results.push(backend.run_view(&engine, "m", "v", ui, vec![hot_ui::HotVal::Int(depth)]));
        }
    });
    common::frame_text(out);
    assert!(results[0].is_ok(), "{:?}", results[0]);
    let d = results[1].as_ref().unwrap_err();
    // A `|ui|` closure the host runs goes on from its run's call depth, so the engine's depth
    // limit is reached first; the bridge's own stack bound stays for closures run outside it.
    assert!(
        d.message.contains("call depth") || d.message.contains("closures nest too deep"),
        "{}",
        d.message
    );
    assert_eq!(d.message.matches("m.rs:").count(), 1, "{}", d.message);
}
