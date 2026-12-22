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
        "unknown method `.lable()` on Ui",
        Some("label"),
    );
    // The hint offers `Ui` methods only, not those of responses or builders.
    let d = diag_of("ui.clickd();");
    let hint = d.hint.unwrap_or_default();
    assert!(!hint.contains("clicked"), "{hint}");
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
        "`add_space` expects a number between -1e9 and 1e9 as argument 1, got str",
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
    // A `|ui|` closure runs as part of its view's run, from its call depth: the engine's
    // depth limit stops the recursion, with one diagnostic at the recursive call.
    assert!(d.message.contains("call depth"), "{}", d.message);
    assert!(!d.message.contains("m.rs:"), "{}", d.message);
    assert_eq!(d.line, 2, "{d:?}");
}

#[test]
fn painting_says_it_is_not_bound() {
    for (body, what) in [
        ("let p = ui.painter();", "`ui.painter()`"),
        (
            "ui.painter().circle_filled(egui::pos2(1.0, 1.0), 2.0, Color32::RED);",
            "`ui.painter()`",
        ),
        (
            "let (r, p) = ui.allocate_painter(egui::vec2(10.0, 10.0), egui::Sense::hover());",
            "`ui.allocate_painter()`",
        ),
        ("let p = ui.ctx().debug_painter();", "`ctx.debug_painter()`"),
        (
            "let s = egui::Shape::circle_filled(egui::pos2(1.0, 1.0), 2.0, Color32::RED);",
            "`egui::Shape::circle_filled`",
        ),
    ] {
        assert_diag(
            body,
            &format!("{what} is not available in interpreted views"),
            None,
        );
        let d = diag_of(body);
        assert!(
            d.message.contains("does not bind painting"),
            "{}",
            d.message
        );
        assert!(!d.message.contains("unknown"), "{}", d.message);
    }
}

/// Values egui asserts on (in debug builds) or cannot draw: each is a diagnostic in an
/// interpreted view, not a panic of the app.
#[test]
fn values_egui_asserts_on_are_diagnostics() {
    for (body, message) in [
        (
            "ui.set_width(-1.0);",
            "`set_width` expects a size (a number from 0 to 1e9)",
        ),
        (
            "ui.set_min_height(-1.0);",
            "`set_min_height` expects a size",
        ),
        (
            "ui.set_max_height(-1.0);",
            "`set_max_height` expects a size",
        ),
        (
            "ui.allocate_space(egui::vec2(-10.0, 1.0));",
            "`allocate_space` expects a size (a Vec2 with both parts from 0 to 1e9)",
        ),
        (
            "ui.add_sized([-1.0, 1.0], Button::new(\"x\"));",
            "`add_sized` expects a size",
        ),
        (
            "ui.add(egui::Spinner::new().size(-4.0));",
            "`size` expects a size",
        ),
        (
            "ui.add(egui::Separator::default().spacing(-5.0));",
            "`spacing` expects a size",
        ),
        (
            "ui.add(egui::ProgressBar::new(0.5).desired_width(-5.0));",
            "`desired_width` expects a size",
        ),
        (
            "egui::Grid::new(\"g\").min_col_width(-1.0).show(ui, |ui| { ui.label(\"x\"); });",
            "`min_col_width` expects a size",
        ),
        (
            "egui::Grid::new(\"g\").start_row(100000000000).show(ui, |ui| { ui.label(\"x\"); });",
            "`start_row` expects a row or column number (0 to 65536)",
        ),
        (
            "let mut f = 0.0; ui.add(egui::DragValue::new(&mut f).max_decimals(1000));",
            "`max_decimals` expects a number of decimals (0 to 99)",
        ),
        (
            "let mut n = 0; ui.add(egui::Slider::new(&mut n, 0..=3).fixed_decimals(100));",
            "`fixed_decimals` expects a number of decimals",
        ),
        (
            "let mut n = 0; ui.add(egui::Slider::new(&mut n, 0..10));",
            "`Slider::new` expects an inclusive range with finite ends (`0..=10`, `0.0..=1.0`) as argument 2",
        ),
        (
            "ui.label(RichText::new(\"x\").size(-1.0));",
            "`size` expects a text size (above 0, at most 2048)",
        ),
        (
            "ui.label(RichText::new(\"x\").size(0));",
            "`size` expects a text size",
        ),
        (
            "ui.label(RichText::new(\"x\").size(100000.0));",
            "`size` expects a text size",
        ),
        (
            "ui.label(RichText::new(\"x\").font(egui::FontId::proportional(-3.0)));",
            "`FontId::proportional` expects a text size",
        ),
    ] {
        assert_diag(body, message, None);
    }
}

/// The guest's NaN, infinity (`1.0 / 0.0`) and numbers past `f32`'s useful range are
/// diagnostics wherever egui would assert on them, compute NaN from them, or loop over them.
#[test]
fn numbers_out_of_domain_are_diagnostics() {
    let nan = "let nan = 0.0_f32 / 0.0; let inf = 1.0_f32 / 0.0;";
    for (body, message) in [
        (
            "ui.add_space(nan);",
            "`add_space` expects a number between -1e9 and 1e9",
        ),
        (
            "ui.add_space(inf);",
            "`add_space` expects a number between -1e9 and 1e9",
        ),
        (
            "ui.add_space(1e30);",
            "`add_space` expects a number between -1e9 and 1e9",
        ),
        (
            "ui.set_width(inf);",
            "`set_width` expects a size (a number from 0 to 1e9)",
        ),
        (
            "ui.set_max_width(nan);",
            "`set_max_width` expects a size (a number from 0 to 1e9, or `f32::INFINITY`)",
        ),
        ("ui.set_max_width(-inf);", "`set_max_width` expects a size"),
        (
            "ui.set_opacity(nan);",
            "`set_opacity` expects a number from 0.0 to 1.0",
        ),
        (
            "ui.set_opacity(1.5);",
            "`set_opacity` expects a number from 0.0 to 1.0",
        ),
        (
            "ui.multiply_opacity(-0.5);",
            "`multiply_opacity` expects a number from 0.0 to 1.0",
        ),
        (
            "Frame::new().multiply_with_opacity(-0.5).show(ui, |ui| { ui.label(\"x\"); });",
            "`multiply_with_opacity` expects a number from 0.0 to 1.0",
        ),
        (
            "ui.label(RichText::new(\"x\").color(Color32::RED.gamma_multiply(2.0)));",
            "`gamma_multiply` expects a number from 0.0 to 1.0",
        ),
        (
            "egui::ScrollArea::vertical().vertical_scroll_offset(nan).show(ui, |ui| { ui.label(\"x\"); });",
            "`vertical_scroll_offset` expects a number between -1e9 and 1e9",
        ),
        (
            "egui::ScrollArea::vertical().vertical_scroll_offset(3.0e38).show(ui, |ui| { ui.label(\"x\"); });",
            "`vertical_scroll_offset` expects a number between -1e9 and 1e9",
        ),
        (
            "let mut v = 0.0; ui.add(egui::Slider::new(&mut v, 0.0..=(inf as f64)));",
            "`Slider::new` expects an inclusive range with finite ends",
        ),
        (
            "let mut v = 0.0; ui.add(egui::DragValue::new(&mut v).range((nan as f64)..=1.0));",
            "`range` expects an inclusive range (`0..=10`, `0.0..=f64::INFINITY`)",
        ),
        (
            "egui::Window::new(\"w\").default_pos(egui::pos2(nan, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`default_pos` expects a Pos2 (both parts between -1e9 and 1e9)",
        ),
        (
            "egui::Area::new(egui::Id::new(\"a\")).fixed_pos(egui::pos2(3.0e38, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`fixed_pos` expects a Pos2",
        ),
        (
            "egui::Window::new(\"w\").anchor(egui::Align2::CENTER_CENTER, egui::vec2(nan, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`anchor` expects a Vec2 (both parts between -1e9 and 1e9)",
        ),
        (
            "egui::Window::new(\"w\").max_size(egui::vec2(nan, inf)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`max_size` expects a size (a Vec2 with both parts from 0 to 1e9, or `f32::INFINITY`)",
        ),
        (
            "ui.label(RichText::new(\"x\").color(Color32::RED)); egui::Frame::new().stroke(egui::Stroke::new(nan, Color32::RED)).show(ui, |ui| { ui.label(\"x\"); });",
            "`stroke` expects",
        ),
        (
            "let mut i = 0; egui::ComboBox::from_id_salt(\"c\").show_index(ui, &mut i, 100000000, |i| format!(\"{i}\"));",
            "`show_index` expects a length (0 to 65536)",
        ),
    ] {
        assert_diag(&format!("{nan} {body}"), message, None);
    }
}

/// `f32::INFINITY` means "no limit" to egui for a maximum size and a desired width: those
/// accept it (here as `1.0 / 0.0`), and the frame runs.
#[test]
fn infinity_is_accepted_where_egui_means_no_limit() {
    run_ok(
        "let inf = 1.0_f32 / 0.0;\n\
         ui.set_max_width(inf);\n\
         ui.set_max_height(inf);\n\
         ui.set_max_size(egui::vec2(inf, inf));\n\
         ui.add(egui::TextEdit::singleline(&mut String::new()).desired_width(inf));\n\
         egui::ScrollArea::vertical().max_height(inf).max_width(inf).show(ui, |ui| { ui.label(\"x\"); });\n\
         egui::Grid::new(\"g\").max_col_width(inf).show(ui, |ui| { ui.label(\"x\"); });\n\
         egui::Window::new(\"w\").max_width(inf).max_height(inf).max_size(egui::vec2(inf, inf)).show(ui.ctx(), |ui| { ui.label(\"x\"); });\n\
         egui::Panel::left(\"p\").max_size(inf).show_inside(ui, |ui| { ui.label(\"x\"); });\n\
         let mut v = 1.0; ui.add(egui::DragValue::new(&mut v).range(0.0..=(1.0_f64 / 0.0)));\n\
         let mut w = 1.0; ui.add(egui::DragValue::new(&mut w).range((-1.0_f64 / 0.0)..=0.0));",
    );
}

/// The same with the constants written as in compiled code (`f32::INFINITY`, `f32::NAN`,
/// `f32::MAX`).
#[test]
fn number_constants_reach_the_same_checks() {
    run_ok(
        "ui.set_max_width(f32::INFINITY);\n\
         ui.add(egui::TextEdit::singleline(&mut String::new()).desired_width(f32::INFINITY));\n\
         egui::ScrollArea::vertical().max_height(f32::INFINITY).show(ui, |ui| { ui.label(\"x\"); });\n\
         let mut v = 1.0; ui.add(egui::DragValue::new(&mut v).range(0.0..=f64::INFINITY));",
    );
    for (body, message) in [
        (
            "ui.add_space(f32::NAN);",
            "`add_space` expects a number between -1e9 and 1e9",
        ),
        (
            "ui.add_space(f32::INFINITY);",
            "`add_space` expects a number between -1e9 and 1e9",
        ),
        (
            "ui.add_space(f32::MAX);",
            "`add_space` expects a number between -1e9 and 1e9",
        ),
        ("ui.set_width(f32::INFINITY);", "`set_width` expects a size"),
        (
            "ui.set_max_width(f32::NAN);",
            "`set_max_width` expects a size",
        ),
        (
            "ui.set_max_width(f32::NEG_INFINITY);",
            "`set_max_width` expects a size",
        ),
        (
            "let mut v = 0.0; ui.add(egui::Slider::new(&mut v, 0.0..=f64::INFINITY));",
            "`Slider::new` expects an inclusive range with finite ends",
        ),
        (
            "let mut v = 0.0; ui.add(egui::DragValue::new(&mut v).range(f64::NAN..=1.0));",
            "`range` expects an inclusive range",
        ),
        (
            "egui::Area::new(egui::Id::new(\"a\")).fixed_pos(egui::pos2(f32::MAX, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`fixed_pos` expects a Pos2",
        ),
        (
            "ui.set_opacity(f32::NAN);",
            "`set_opacity` expects a number from 0.0 to 1.0",
        ),
    ] {
        assert_diag(body, message, None);
    }
}

/// Runs `body` as the body of `fn v(ui: &mut egui::Ui)` over two frames; it must not fail.
fn run_ok(body: &str) {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    let src = format!(
        "use egui::{{Button, Color32, Frame, RichText}};\npub fn v(ui: &mut egui::Ui) {{\n{body}\n}}\n"
    );
    engine.upsert_module("m", &src).unwrap();
    let backend = EguiBackend::current();
    let ctx = egui::Context::default();
    for frame in 0..2 {
        let mut result = None;
        let out = ctx.run_ui(common::input(frame, vec![]), |ui| {
            result = Some(backend.run_view(&engine, "m", "v", ui, vec![]));
        });
        common::frame_text(out);
        if let Err(d) = result.unwrap() {
            panic!("frame {frame}: {}", d.one_line());
        }
    }
}

/// A host setup that asks for the backend while the backend is built gets one (without the
/// setups) instead of a `RefCell` panic or an endless recursion.
#[test]
fn a_host_setup_may_ask_for_the_backend() {
    egui_demo::register_host_setup(|_table| {
        let _ = EguiBackend::current();
    });
    let _ = EguiBackend::current();
    let d = diag_of("ui.lable(\"x\");");
    assert!(d.message.contains("unknown method"), "{}", d.message);
}
