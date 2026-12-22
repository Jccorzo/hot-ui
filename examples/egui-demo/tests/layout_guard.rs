//! The layout guard: guest code that would carry a `Ui` far enough out for egui to panic (its
//! text layout overflows past 2^31 pixels; sums near `f32::MAX` overflow to infinity) gets a
//! diagnostic instead, in every layout direction and inside nested layouts, a `ScrollArea`, a
//! `Grid` and a `Window`; and the host can go on drawing in the same `Ui` afterwards, in the
//! same frame and the next. Real layouts near the guard's range still work and match compiled
//! code: a virtual list of ten million rows through `show_rows`.

#![cfg(feature = "vm")]

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use common::{Step, assert_same_frames, drive};
use egui_demo::{EguiBackend, hot_egui};
use hot_ui::HotEngine;

/// The layouts the cases run in.
const LAYOUTS: &[&str] = &[
    "egui::Layout::top_down(egui::Align::Min)",
    "egui::Layout::bottom_up(egui::Align::Min)",
    "egui::Layout::left_to_right(egui::Align::Min)",
    "egui::Layout::right_to_left(egui::Align::Min)",
    "egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true)",
];

/// The containers the cases run in (`BODY` is the case).
const CONTEXTS: &[&str] = &[
    "BODY",
    "ui.horizontal(|ui| { BODY });",
    "ui.vertical(|ui| { ui.horizontal_wrapped(|ui| { BODY }); });",
    "egui::ScrollArea::both().show(ui, |ui| { BODY });",
    "egui::Grid::new(\"ctx\").show(ui, |ui| { BODY });",
    "egui::Window::new(\"ctx\").show(ui.ctx(), |ui| { BODY });",
];

/// Guest code that would take egui past its limits: each must be a diagnostic.
const CASES: &[(&str, &str)] = &[
    (
        "a space past 2^31 points, then text",
        "ui.add_space(2.15e9); ui.label(\"after\");",
    ),
    (
        "an infinite space, then minus infinity",
        "ui.add_space(f32::INFINITY); ui.add_space(f32::NEG_INFINITY); ui.label(\"after\");",
    ),
    (
        "moderate spaces adding up",
        "for _ in 0..40 { ui.add_space(1.0e7); } ui.label(\"after\");",
    ),
    (
        "a button gap past 2^30",
        "ui.add(egui::Button::new(\"b\").right_text(\"r\").gap(1.07e9)); ui.label(\"after\");",
    ),
    (
        "button gaps adding up",
        "ui.horizontal(|ui| { for _ in 0..10 { ui.add(egui::Button::new(\"b\").right_text(\"r\").gap(6.0e7)); } ui.label(\"after\"); });",
    ),
    (
        "a huge min_size, then text",
        "ui.add(egui::Button::new(\"b\").min_size(egui::vec2(1.0e9, 1.0e9))); ui.label(\"after\");",
    ),
    (
        "min sizes adding up",
        "for _ in 0..10 { ui.add(egui::Button::new(\"b\").min_size(egui::vec2(6.0e7, 6.0e7))); } ui.label(\"after\");",
    ),
    (
        "a huge allocation, then text",
        "ui.allocate_space(egui::vec2(1.0e9, 1.0e9)); ui.label(\"after\");",
    ),
    (
        "allocations adding up",
        "for _ in 0..10 { ui.allocate_space(egui::vec2(6.0e7, 6.0e7)); } ui.label(\"after\");",
    ),
    (
        "min widths adding up",
        "ui.horizontal(|ui| { for _ in 0..10 { ui.scope(|ui| { ui.set_min_width(6.0e7); }); } ui.label(\"after\"); });",
    ),
    (
        "grid columns adding up",
        "egui::Grid::new(\"gs\").min_col_width(6.0e7).min_row_height(6.0e7).show(ui, |ui| { for _ in 0..6 { ui.label(\"c\"); ui.end_row(); } for _ in 0..6 { ui.label(\"c\"); } });",
    ),
    (
        "letter spacing over a long text",
        "ui.label(egui::RichText::new(\"abcdefghij\".repeat(30)).extra_letter_spacing(7.2e6));",
    ),
    (
        "a virtual list too tall for the range",
        "egui::ScrollArea::vertical().id_salt(\"rows\").show_rows(ui, 20.0, 1000000000, |ui, rows| { for r in rows { ui.label(format!(\"{r}\")); } });",
    ),
];

/// What the diagnostic of a refused case says.
const REFUSALS: &[&str] = &[
    "out of the layout range",
    " expects ",
    "would make a text",
    "`show_rows`:",
    "in a `Grid`'s own `ui`",
    "`Grid::show` in a right-to-left layout",
];

/// Runs the view `body` (in layout `layout`) interpreted over two frames; after each run the
/// host draws in the same `ui`, wrapping text included. The run's result on each frame.
fn run_then_host_draws(layout: &str, body: &str) -> Vec<Result<(), String>> {
    let src = format!(
        "pub fn view(ui: &mut egui::Ui) {{ ui.with_layout({layout}, |ui| {{ {body} }}); }}"
    );
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module("hot_egui", hot_egui::HOT_EGUI_ENGINE_MODULE)
        .expect("the hot_egui module");
    engine
        .upsert_module("m", &src)
        .unwrap_or_else(|d| panic!("{src}: {d:?}"));
    let backend = EguiBackend::current();
    let ctx = egui::Context::default();
    let mut results = Vec::new();
    for frame in 0..2 {
        let out = ctx.run_ui(common::input(frame, vec![]), |ui| {
            let r = backend.run_view(&engine, "m", "view", ui, vec![]);
            results.push(r.map(|_| ()).map_err(|d| d.one_line()));
            ui.label("host after");
            ui.horizontal_wrapped(|ui| {
                ui.label("host wrapped");
                let _ = ui.button("host button");
            });
            ui.with_layout(
                egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
                |ui| {
                    ui.label("host in a wrapping layout");
                },
            );
        });
        common::frame_text_cheap(out);
    }
    results
}

#[test]
fn layouts_out_of_range_are_diagnostics_and_the_host_goes_on() {
    std::panic::set_hook(Box::new(|_| {}));
    let mut failures = Vec::new();
    let mut runs = 0;
    for (name, case) in CASES {
        for context in CONTEXTS {
            let body = context.replace("BODY", case);
            for layout in LAYOUTS {
                runs += 1;
                let where_ = format!("{name} | {context} | {layout}");
                if std::env::var("GUARD_TRACE").is_ok() {
                    eprintln!("RUN {where_}");
                }
                let outcome = catch_unwind(AssertUnwindSafe(|| run_then_host_draws(layout, &body)));

                match outcome {
                    Err(p) => {
                        let msg = p
                            .downcast_ref::<String>()
                            .cloned()
                            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                            .unwrap_or_default();
                        failures.push(format!("{where_}: PANIC {msg}"));
                    }
                    Ok(results) => {
                        if std::env::var("GUARD_TRACE").is_ok() {
                            eprintln!("  -> {results:?}");
                        }
                        // A grid places a cell by the widths of the frame before, so its first
                        // pass can stay in range; the last pass must be refused.
                        if results.last().is_none_or(|r| r.is_ok()) {
                            failures.push(format!("{where_}: ran without a diagnostic"));
                        }
                        for e in results.iter().filter_map(|r| r.as_ref().err()) {
                            if !REFUSALS.iter().any(|s| e.contains(s)) {
                                failures.push(format!("{where_}: unexpected diagnostic: {e}"));
                            }
                        }
                    }
                }
            }
        }
    }
    let _ = std::panic::take_hook();
    assert!(
        failures.is_empty(),
        "{} of {runs} runs failed:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

/// The diagnostic of the accumulating case names the call that crossed the range.
#[test]
fn the_diagnostic_names_the_call_and_the_position() {
    let results = run_then_host_draws(
        LAYOUTS[0],
        "for _ in 0..40 { ui.add_space(1.0e7); } ui.label(\"after\");",
    );
    let e = results[0].as_ref().expect_err("a diagnostic");
    assert!(
        e.contains(
            "`add_space` moved the `ui` out of the layout range: the next widget goes at y = 27"
        ) && e.contains("268435456 points"),
        "{e}"
    );
}

/// Defines `mod $name { .. }` from the items, and `$name::SRC`, their text.
macro_rules! guest {
    ($name:ident { $($item:tt)* }) => {
        mod $name {
            $($item)*
            pub const SRC: &str = stringify!($($item)*);
        }
    };
}

/// Runs `view` compiled and interpreted; both must succeed and draw the same.
fn parity(src: &str, mut compiled: impl FnMut(&mut egui::Ui)) {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module("hot_egui", hot_egui::HOT_EGUI_ENGINE_MODULE)
        .expect("the hot_egui module");
    engine.upsert_module("m", src).expect("the view compiles");
    let backend = EguiBackend::current();
    let steps = [Step::Idle, Step::Idle];
    let (a, _) = drive(&steps, |ui| compiled(ui));
    let (b, _) = drive(&steps, |ui| {
        backend
            .run_view(&engine, "m", "view", ui, vec![])
            .unwrap_or_else(|d| panic!("interpreted: {}", d.one_line()))
    });
    assert_same_frames("view", &a, &b);
}

guest!(near_the_range {
    pub fn view(ui: &mut egui::Ui) {
        // 2.4e8 points: inside the guard's range in every direction.
        for _ in 0..4 {
            ui.add_space(6.0e7);
        }
        ui.label("far but fine");
        ui.horizontal(|ui| {
            for _ in 0..4 {
                ui.add_space(6.0e7);
            }
            ui.label("far across");
        });
    }
});

#[test]
fn layouts_near_the_range_still_work() {
    parity(near_the_range::SRC, near_the_range::view);
}

guest!(virtual_list {
    pub fn view(ui: &mut egui::Ui) {
        // Ten million rows of 18 points (21 with spacing): 2.1e8 points tall.
        for offset in [0.0, 1.0e8, 2.1e8] {
            egui::ScrollArea::vertical()
                .id_salt(format!("list {offset}"))
                .max_height(120.0)
                .vertical_scroll_offset(offset)
                .show_rows(ui, 18.0, 10000000, |ui, rows| {
                    for row in rows {
                        ui.label(format!("row {row}"));
                    }
                });
        }
        ui.label("after the lists");
    }
});

#[test]
fn a_virtual_list_of_ten_million_rows_matches_compiled() {
    parity(virtual_list::SRC, virtual_list::view);
}

/// Guest code that trips an assertion of egui's (not a layout range): each is refused by a
/// narrow check of its own, in every layout direction, and the host goes on.
const ASSERTS: &[(&str, &str)] = &[
    (
        "add_space in a grid's own ui",
        "egui::Grid::new(\"g\").show(ui, |ui| { ui.label(\"a\"); ui.add_space(4.0); ui.label(\"b\"); });",
    ),
    (
        "indent in a horizontal layout",
        "ui.horizontal(|ui| { ui.indent(\"i\", |ui| { ui.label(\"a\"); }); });",
    ),
    (
        "a grid in a right-to-left layout",
        "ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| { egui::Grid::new(\"o\").show(ui, |ui| { egui::Grid::new(\"i\").show(ui, |ui| { ui.label(\"c\"); }); }); });",
    ),
    (
        "union of responses on two layers",
        "let a = ui.label(\"a\"); if let Some(w) = egui::Window::new(\"w\").show(ui.ctx(), |ui| { ui.label(\"in\"); }) { let _ = a.union(w.response); } else { let _ = a.union(egui::Area::new(egui::Id::new(\"area\")).show(ui.ctx(), |ui| { ui.label(\"in\"); }).response); }",
    ),
];

#[test]
fn egui_assertions_are_diagnostics() {
    std::panic::set_hook(Box::new(|_| {}));
    let mut failures = Vec::new();
    for (name, case) in ASSERTS {
        for layout in LAYOUTS {
            let outcome = catch_unwind(AssertUnwindSafe(|| run_then_host_draws(layout, case)));
            match outcome {
                Err(_) => failures.push(format!("{name} | {layout}: PANIC")),
                Ok(results) => {
                    if results.iter().all(|r| r.is_ok()) {
                        failures.push(format!("{name} | {layout}: no diagnostic"));
                    }
                }
            }
        }
    }
    let _ = std::panic::take_hook();
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
