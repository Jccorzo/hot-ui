//! Layouts far out of any screen: they run as in compiled egui, in every kind of container and
//! layout direction, and the host can go on drawing in the same `Ui` afterwards, in the same
//! frame and the next. The exception is a floating container whose content becomes infinite,
//! which egui would lose for good: the call that makes it so gets a diagnostic
//! (`tests/contract.rs` checks where). And a virtual list of a billion rows through `show_rows`.

#![cfg(feature = "vm")]

mod common;

use common::{Step, assert_same_frames, drive};
use egui_demo::{EguiBackend, hot_egui};
use hot_ui::HotEngine;

/// The layouts the cases run in.
const LAYOUTS: &[&str] = &[
    "egui::Layout::top_down(egui::Align::Min)",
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

/// Guest code that takes egui past any screen.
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
fn layouts_out_of_range_run_and_the_host_goes_on() {
    let mut failures = Vec::new();
    for (name, case) in CASES {
        for context in CONTEXTS {
            let body = context.replace("BODY", case);
            for layout in LAYOUTS {
                for e in run_then_host_draws(layout, &body)
                    .into_iter()
                    .filter_map(Result::err)
                {
                    let lost = context.contains("Window") && e.contains("inside a window");
                    if !lost && !e.contains("(not NaN)") {
                        failures.push(format!("{name} | {context} | {layout}: {e}"));
                    }
                }
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The diagnostic names the call that made the content infinite, and what is lost.
#[test]
fn the_diagnostic_names_the_call_and_the_container() {
    let results = run_then_host_draws(
        LAYOUTS[0],
        "egui::Window::new(\"w\").show(ui.ctx(), |ui| { ui.label(\"a\"); ui.add_space(f32::INFINITY); ui.label(\"b\"); });",
    );
    let e = results[0].as_ref().expect_err("a diagnostic");
    assert!(
        e.contains("`add_space` makes the content infinitely tall (from ")
            && e.contains(
                "inside a window: egui keeps a window's place by the size of its content and would lose it for good"
            ),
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

guest!(virtual_list {
    pub fn view(ui: &mut egui::Ui) {
        // A billion rows of 18 points.
        for offset in [0.0, 1.0e8, 2.0e10] {
            egui::ScrollArea::vertical()
                .id_salt(format!("list {offset}"))
                .max_height(120.0)
                .vertical_scroll_offset(offset)
                .show_rows(ui, 18.0, 1000000000, |ui, rows| {
                    for row in rows {
                        ui.label(format!("row {row}"));
                    }
                });
        }
        ui.label("after the lists");
    }
});

#[test]
fn a_virtual_list_of_a_billion_rows_matches_compiled() {
    parity(virtual_list::SRC, virtual_list::view);
}
