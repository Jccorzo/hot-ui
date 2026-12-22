//! Review findings (review2): egui asserts guest code still reaches through the bridge.

#![cfg(feature = "vm")]

mod common;

use egui_demo::EguiBackend;
use hot_ui::HotEngine;

/// Runs `body` as `fn v(ui: &mut egui::Ui)` in a headless frame, with `nan`/`inf` (f32) and
/// `nan64`/`inf64` (f64) in scope; `Some(message)` when the host panicked.
fn host_panic(body: &str) -> Option<String> {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    let src = format!(
        "use egui::*;\npub fn v(ui: &mut egui::Ui) {{\nlet nan = 0.0_f32 / 0.0; let inf = 1.0_f32 / 0.0; \
         let nan64 = 0.0_f64 / 0.0; let inf64 = 1.0_f64 / 0.0; let _ = (nan, inf, nan64, inf64);\n{body}\n}}\n"
    );
    engine.upsert_module("m", &src).unwrap();
    let backend = EguiBackend::current();
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let ctx = egui::Context::default();
        let out = ctx.run_ui(common::input(0, vec![]), |ui| {
            let _ = backend.run_view(&engine, "m", "v", ui, vec![]);
        });
        common::frame_text(out);
    }))
    .err()
    .map(|p| {
        p.downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default()
    })
}

/// The bridge's validating readers reject negative sizes and bad text sizes, but a plain
/// number argument (`hot_f32`, `hot_f64`, `hot_vec2`, `hot_pos2`) takes NaN and infinities,
/// and these reach egui `debug_assert!`s: a debug build (the dev loop) panics in the frame.
#[test]
fn review2_non_finite_numbers_reach_egui_asserts() {
    let mut panicked = Vec::new();
    for body in [
        "ui.add_space(nan);",
        "ScrollArea::vertical().vertical_scroll_offset(nan).show(ui, |ui| { ui.label(\"x\"); });",
        "let mut v = 0.5; ui.add(Slider::new(&mut v, 0.0..=inf64));",
        "Frame::new().multiply_with_opacity(-0.5).show(ui, |ui| { ui.label(\"x\"); });",
        "Frame::new().multiply_with_opacity(nan).show(ui, |ui| { ui.label(\"x\"); });",
        "Window::new(\"w\").default_pos(pos2(nan, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
        "Window::new(\"w\").current_pos(pos2(nan, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
        "Window::new(\"w\").anchor(Align2::CENTER_CENTER, vec2(nan, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
        "Area::new(Id::unique(\"a\")).fixed_pos(pos2(nan, nan)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
    ] {
        // The same with the numbers written as constants (`f32::NAN`, `f64::INFINITY`).
        let constants = body
            .replace("inf64", "f64::INFINITY")
            .replace("nan", "f32::NAN");
        for body in [body.to_string(), constants] {
            if let Some(msg) = host_panic(&body) {
                panicked.push(format!(
                    "{body}\n    -> {}",
                    msg.lines().next().unwrap_or("")
                ));
            }
        }
    }
    assert!(panicked.is_empty(), "host panics:\n{}", panicked.join("\n"));
}
