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
        "`add_space` expects a number from -67108864 to 67108864 (not NaN) as argument 1, got str",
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
            "`set_width` expects a size (a number from 0 to 67108864)",
        ),
        (
            "ui.set_min_height(-1.0);",
            "`set_min_height` expects a size",
        ),
        (
            "ui.set_max_height(-1.0);",
            "`set_max_height` expects a maximum",
        ),
        (
            "ui.allocate_space(egui::vec2(-10.0, 1.0));",
            "`allocate_space` expects a Vec2, each part a size (a number from 0 to 67108864)",
        ),
        (
            "ui.add_sized([-1.0, 1.0], Button::new(\"x\"));",
            "`add_sized` expects a Vec2, each part a size",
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
            "egui::Grid::new(\"g\").start_row(100000000000).show(ui, |ui| { ui.label(\"x\"); });",
            "`start_row` expects a row number (0 to 4194304)",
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
            "`Slider::new` expects an inclusive range (`0..=10`, `0.0..=1.0`) as argument 2",
        ),
        (
            "ui.label(RichText::new(\"x\").size(-1.0));",
            "`size` expects a text size (above 0, at most 4096)",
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

/// The numbers compiled egui panics on (in a debug build) are diagnostics: NaN where egui
/// asserts on it, negative sizes, positions past `f32::MAX / 32`, negative or non-finite
/// colour factors, a linear slider with an infinite end; and, checked at `show`, what depends
/// on the scroll axes or the parent layout.
#[test]
fn numbers_egui_panics_on_are_diagnostics() {
    let nan = "let nan = 0.0_f32 / 0.0; let inf = 1.0_f32 / 0.0;";
    for (body, message) in [
        (
            "ui.add_space(nan);",
            "`add_space` expects a number from -67108864 to 67108864 (not NaN)",
        ),
        (
            "ui.allocate_space(egui::vec2(-1.0, 1.0));",
            "`allocate_space` expects a Vec2, each part a size (a number from 0 to 67108864)",
        ),
        (
            "ui.label(RichText::new(\"x\").extra_letter_spacing(3.0e9));",
            "`extra_letter_spacing` expects a spacing between -2^31 and 2^31",
        ),
        (
            "ui.set_width(nan);",
            "`set_width` expects a size (a number from 0 to 67108864)",
        ),
        (
            "ui.set_max_width(-inf);",
            "`set_max_width` expects a maximum (a number >= 0, or `f32::INFINITY` for no limit)",
        ),
        (
            "Frame::new().multiply_with_opacity(-0.5).show(ui, |ui| { ui.label(\"x\"); });",
            "`multiply_with_opacity` expects a factor (a finite number >= 0)",
        ),
        (
            "Frame::new().multiply_with_opacity(inf).show(ui, |ui| { ui.label(\"x\"); });",
            "`multiply_with_opacity` expects a factor",
        ),
        (
            "ui.label(RichText::new(\"x\").color(Color32::RED.gamma_multiply(-1.0)));",
            "`gamma_multiply` expects a factor (a finite number >= 0)",
        ),
        (
            "ui.label(RichText::new(\"x\").color(Color32::RED.linear_multiply(nan)));",
            "`linear_multiply` expects a factor",
        ),
        (
            "egui::ScrollArea::vertical().vertical_scroll_offset(nan).show(ui, |ui| { ui.label(\"x\"); });",
            "`vertical_scroll_offset` expects an offset from -268435456 to 268435456",
        ),
        (
            "egui::ScrollArea::horizontal().vertical_scroll_offset(3.0e38).show(ui, |ui| { ui.label(\"x\"); });",
            "`vertical_scroll_offset` expects an offset from -268435456 to 268435456",
        ),
        (
            "egui::ScrollArea::vertical().hscroll(false).horizontal_scroll_offset(-inf).show(ui, |ui| { ui.label(\"x\"); });",
            "`horizontal_scroll_offset` expects an offset",
        ),
        (
            "egui::ScrollArea::vertical().max_width(-inf).show(ui, |ui| { ui.label(\"x\"); });",
            "`max_width(-inf)` on an axis that does not scroll must be at least `-f32::MAX / 32` here",
        ),
        (
            "ui.horizontal(|ui| { egui::ScrollArea::neither().max_height(-f32::MAX).show(ui, |ui| { ui.label(\"x\"); }); });",
            "`max_height(-340282350000000000000000000000000000000)` on an axis that does not scroll",
        ),
        (
            "let mut v = 0.0; ui.add(egui::Slider::new(&mut v, 0.0..=(inf as f64)));",
            "`Slider::new` with an infinite end (`0.0..=f64::INFINITY`) needs `.logarithmic(true)`",
        ),
        (
            "egui::Window::new(\"w\").default_pos(egui::pos2(nan, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`default_pos` expects a Pos2, each part a coordinate (a number up to `f32::MAX / 32`, not NaN)",
        ),
        (
            "egui::Area::new(egui::Id::new(\"a\")).fixed_pos(egui::pos2(3.0e38, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`fixed_pos` expects a Pos2",
        ),
        (
            "egui::Window::new(\"w\").anchor(egui::Align2::CENTER_CENTER, egui::vec2(inf, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`anchor` expects a Vec2, each part a coordinate (a number up to `f32::MAX / 32`, not NaN)",
        ),
        (
            "egui::Window::new(\"w\").default_width(-inf).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`default_width` expects a number from `-f32::MAX / 32` up",
        ),
        (
            "egui::Window::new(\"w\").default_size(egui::vec2(-inf, 1.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`default_size` expects a Vec2, each part a number from `-f32::MAX / 32` up",
        ),
        (
            "egui::Panel::left(\"p\").exact_size(-inf).show_inside(ui, |ui| { ui.label(\"x\"); });",
            "`exact_size` expects a number from -67108864 to 67108864",
        ),
        (
            "Frame::new().stroke(egui::Stroke::new(nan, Color32::RED)).show(ui, |ui| { ui.label(\"x\"); });",
            "`stroke` expects a Stroke or (width, Color32), the width a number from -67108864 to 67108864 (not NaN)",
        ),
        (
            "egui::Grid::new(\"g\").min_col_width(nan).show(ui, |ui| { ui.label(\"x\"); });",
            "`min_col_width` expects a number from -67108864 to 67108864 (not NaN)",
        ),
        (
            "ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| { egui::Grid::new(\"g\").show(ui, |ui| { ui.label(\"x\"); }); });",
            "`Grid::show` in a right-to-left layout: egui does not lay grids out right to left",
        ),
        (
            "for _ in 0..40 { ui.add_space(1.0e7); } ui.label(\"x\");",
            "`add_space` moved the `ui` out of the layout range: the next widget goes at y = 27",
        ),
        (
            "ui.horizontal(|ui| { for _ in 0..5 { ui.add(Button::new(\"b\").min_size(egui::vec2(6.0e7, 1.0))); } });",
            "`add` moved the `ui` out of the layout range: the next widget goes at x = 3",
        ),
        (
            "ui.add(Button::new(\"b\").stroke(egui::Stroke::new(inf, Color32::RED)));",
            "`stroke` expects a Stroke or (width, Color32), the width a number from -67108864 to 67108864",
        ),
        (
            "ui.add(Button::new(\"b\").right_text(\"r\").gap(1.07e9));",
            "`gap` expects a number from -67108864 to 67108864",
        ),
        (
            "ui.label(RichText::new(\"abcdefghij\".repeat(30)).extra_letter_spacing(7.2e6));",
            "`extra_letter_spacing` would make a text of 300 characters about",
        ),
        (
            "egui::ScrollArea::vertical().show_rows(ui, 20.0, 1000000000, |ui, rows| { ui.label(\"x\"); });",
            "`show_rows`: 1000000000 rows of 20 points make the content",
        ),
        (
            "egui::Grid::new(\"g\").show(ui, |ui| { ui.add_space(4.0); });",
            "`add_space` in a `Grid`'s own `ui`: egui asserts against it",
        ),
        (
            "ui.horizontal(|ui| { ui.indent(\"i\", |ui| { ui.label(\"x\"); }); });",
            "`indent` in a horizontal layout: egui asserts that only a vertical layout is indented",
        ),
        (
            "let a = ui.label(\"a\"); let w = egui::Area::new(egui::Id::new(\"a\")).show(ui.ctx(), |ui| { ui.label(\"in\"); }); let _ = a.union(w.response);",
            "`union` of two responses on different layers",
        ),
        (
            "ui.label(RichText::new(\"x\").size(nan));",
            "`size` expects a text size",
        ),
        (
            "let mut i = 0; egui::ComboBox::from_id_salt(\"c\").show_index(ui, &mut i, 100000000, |i| format!(\"{i}\"));",
            "`show_index` expects a length (0 to 65536)",
        ),
    ] {
        assert_diag(&format!("{nan} {body}"), message, None);
    }
}

/// What compiled egui accepts the bridge accepts: `f32::INFINITY` as "no limit", sizes and
/// spacings that are negative where egui takes them, opacities and colour factors above 1,
/// a logarithmic slider to infinity, NaN where egui ignores it (`set_opacity`).
#[test]
fn numbers_egui_accepts_are_accepted() {
    for body in [
        "ui.set_max_width(inf); ui.label(\"x\"); ui.add(egui::Label::new(\"long text \".repeat(50)).wrap());",
        "ui.set_max_height(inf); ui.label(\"x\");",
        "ui.set_max_size(egui::vec2(inf, 1.0e30)); let _ = ui.button(\"x\");",
        "egui::ScrollArea::horizontal().show(ui, |ui| { let w = ui.available_width(); ui.set_max_width(w); ui.label(\"x\"); });",
        "ui.add_space(-4.0);",
        "ui.add_space(-6.0e7);",
        "ui.add_space(6.0e7);",
        "ui.allocate_space(egui::vec2(6.0e7, 0.0));",
        "for _ in 0..4 { ui.add_space(6.0e7); } ui.label(\"far but in range\");",
        "egui::Grid::new(\"m\").min_col_width(6.0e7).min_row_height(-6.0e7).show(ui, |ui| { ui.label(\"x\"); });",
        "egui::Panel::left(\"q\").exact_size(-6.0e7).show_inside(ui, |ui| { ui.label(\"x\"); });",
        "egui::Grid::new(\"g2\").show(ui, |ui| { ui.vertical(|ui| { ui.add_space(4.0); }); ui.label(\"x\"); });",
        "ui.vertical(|ui| { ui.indent(\"i\", |ui| { ui.label(\"x\"); }); });",
        "let a = ui.label(\"a\"); let b = ui.label(\"b\"); let _ = a.union(b);",
        "ui.set_opacity(1.5);",
        "ui.multiply_opacity(nan);",
        "ui.set_row_height(-3.0);",
        "ui.add(egui::TextEdit::singleline(&mut String::new()).desired_width(inf));",
        "egui::ScrollArea::vertical().max_height(inf).max_width(-1.0).vertical_scroll_offset(-2.6e8).show(ui, |ui| { ui.label(\"x\"); });",
        "egui::Grid::new(\"g\").max_col_width(inf).spacing([4.0, -2.0]).min_row_height(-1.0).show(ui, |ui| { ui.label(\"x\"); });",
        "egui::Window::new(\"w\").min_width(-5.0).max_width(inf).max_size(egui::vec2(inf, inf)).default_pos(egui::pos2(-1.0e30, -inf)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
        "egui::Panel::left(\"p\").min_size(-1.0).max_size(inf).show_inside(ui, |ui| { ui.label(\"x\"); });",
        "ui.label(RichText::new(\"x\").color(Color32::RED.gamma_multiply(1.5).linear_multiply(2.0).lerp_to_gamma(Color32::BLUE, 1.25)));",
        "Frame::new().multiply_with_opacity(1.5).inner_margin(-3.0).stroke(egui::Stroke::new(-1.0, Color32::RED)).show(ui, |ui| { ui.label(\"x\"); });",
        "ui.add(Button::new(\"b\").min_size(egui::vec2(-5.0, nan)).gap(-2.0).stroke(egui::Stroke::new(-1.0, Color32::RED)));",
        "ui.add(egui::ProgressBar::new(nan));",
        "ui.label(RichText::new(\"big\").size(4000.0));",
        "let mut v = 1.0; ui.add(egui::Slider::new(&mut v, 0.0..=(1.0_f64 / 0.0)).logarithmic(true));",
        "let mut d = 1.0; ui.add(egui::DragValue::new(&mut d).range((-1.0_f64 / 0.0)..=(0.0_f64 / 0.0)).speed(-1.0));",
        "ui.horizontal(|ui| { egui::ScrollArea::neither().max_width(-inf).show(ui, |ui| { ui.label(\"x\"); }); });",
        "egui::ScrollArea::horizontal().max_width(-inf).max_height(inf).show(ui, |ui| { ui.label(\"x\"); });",
        "egui::Grid::new(\"h\").num_columns(1000000000).show(ui, |ui| { ui.label(\"x\"); });",
    ] {
        let full = format!("let inf = 1.0_f32 / 0.0; let nan = 0.0_f32 / 0.0; {body}");
        let r = std::panic::catch_unwind(|| run_ok(&full));
        assert!(r.is_ok(), "{body}");
    }
}

/// The same with the constants written as in compiled code (`f32::INFINITY`, `f32::NAN`,
/// `f32::MAX`).
#[test]
fn number_constants_reach_the_same_checks() {
    run_ok(
        "ui.add(egui::TextEdit::singleline(&mut String::new()).desired_width(f32::INFINITY));\n\
         ui.scope(|ui| { ui.set_max_width(f32::INFINITY); ui.set_max_size(egui::vec2(f32::INFINITY, f32::INFINITY)); ui.label(\"x\"); });\n\
         egui::ScrollArea::vertical().max_height(f32::INFINITY).show(ui, |ui| { ui.label(\"x\"); });\n\
         let mut v = 1.0; ui.add(egui::DragValue::new(&mut v).range(0.0..=f64::INFINITY));\n\
         let mut w = 1.0; ui.add(egui::Slider::new(&mut w, 0.0..=f64::INFINITY).logarithmic(true));\n\
         egui::Area::new(egui::Id::new(\"a\")).fixed_pos(egui::pos2(f32::MAX / 32.0, -f32::MAX)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
    );
    for (body, message) in [
        (
            "ui.add_space(f32::NAN);",
            "`add_space` expects a number from -67108864 to 67108864 (not NaN)",
        ),
        ("ui.set_width(f32::NAN);", "`set_width` expects a size"),
        (
            "ui.set_max_width(f32::NEG_INFINITY);",
            "`set_max_width` expects a maximum",
        ),
        (
            "let mut v = 0.0; ui.add(egui::Slider::new(&mut v, 0.0..=f64::INFINITY));",
            "`Slider::new` with an infinite end (`0.0..=f64::INFINITY`) needs `.logarithmic(true)`",
        ),
        (
            "egui::Area::new(egui::Id::new(\"a\")).fixed_pos(egui::pos2(f32::MAX, 0.0)).show(ui.ctx(), |ui| { ui.label(\"x\"); });",
            "`fixed_pos` expects a Pos2",
        ),
        (
            "ui.label(RichText::new(\"x\").color(Color32::RED.gamma_multiply(f32::INFINITY)));",
            "`gamma_multiply` expects a factor",
        ),
    ] {
        assert_diag(body, message, None);
    }
}

/// The one place the bridge is stricter than compiled egui: the layout guard. Each of these
/// runs in compiled egui (in a debug build, in a top-down `ui`), but a sum of them, or the
/// next widget, would not; the bridge keeps a `Ui` within 2^28 points (268435456) and takes a
/// space, size or spacing of at most 2^26 points (67108864) at a time. No maximum is refused:
/// it moves nothing (`tests/maxima.rs`).
#[test]
fn stricter_than_compiled_egui() {
    type View = fn(&mut egui::Ui);
    let compiled: &[(&str, View)] = &[
        ("ui.add_space(1.0e30);", |ui| ui.add_space(1.0e30)),
        ("ui.add_space(f32::INFINITY);", |ui| {
            ui.add_space(f32::INFINITY)
        }),
        ("ui.allocate_space(egui::vec2(1.0e30, 0.0));", |ui| {
            ui.allocate_space(egui::vec2(1.0e30, 0.0));
        }),
        (
            "egui::Grid::new(\"m\").min_col_width(f32::INFINITY).show(ui, |ui| { ui.label(\"x\"); });",
            |ui| {
                egui::Grid::new("m")
                    .min_col_width(f32::INFINITY)
                    .show(ui, |ui| {
                        ui.label("x");
                    });
            },
        ),
        (
            "egui::Panel::left(\"q\").exact_size(-f32::MAX).show_inside(ui, |ui| { ui.label(\"x\"); });",
            |ui| {
                egui::Panel::left("q").exact_size(-f32::MAX).show(ui, |ui| {
                    ui.label("x");
                });
            },
        ),
        (
            "egui::ScrollArea::vertical().vertical_scroll_offset(f32::MAX).show(ui, |ui| { ui.label(\"x\"); });",
            |ui| {
                egui::ScrollArea::vertical()
                    .vertical_scroll_offset(f32::MAX)
                    .show(ui, |ui| {
                        ui.label("x");
                    });
            },
        ),
        (
            "ui.add(egui::ProgressBar::new(0.5).desired_width(f32::INFINITY));",
            |ui| {
                ui.add(egui::ProgressBar::new(0.5).desired_width(f32::INFINITY));
            },
        ),
        (
            "for _ in 0..40 { ui.add_space(1.0e7); } ui.label(\"x\");",
            |ui| {
                for _ in 0..40 {
                    ui.add_space(1.0e7);
                }
                ui.label("x");
            },
        ),
    ];
    for (body, view) in compiled {
        let ctx = egui::Context::default();
        for frame in 0..2 {
            let out = ctx.run_ui(common::input(frame, vec![]), view);
            common::frame_text(out);
        }
        let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
        let src = format!("pub fn v(ui: &mut egui::Ui) {{\n{body}\n}}\n");
        engine.upsert_module("m", &src).unwrap();
        let backend = EguiBackend::current();
        let ctx = egui::Context::default();
        let out = ctx.run_ui(common::input(0, vec![]), |ui| {
            let r = backend.run_view(&engine, "m", "v", ui, vec![]);
            let e = r.expect_err(body).one_line();
            assert!(
                e.contains("67108864") || e.contains("268435456"),
                "{body}: {e}"
            );
            // A size of infinity says where it would lead.
            if body.contains("(f32::INFINITY)") {
                assert!(
                    e.contains("would place the next widget at infinity"),
                    "{body}: {e}"
                );
            }
        });
        common::frame_text(out);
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
