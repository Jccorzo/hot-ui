//! `ui.set_max_width(f32::INFINITY)` (and every other maximum) is taken as in compiled egui, in
//! every layout direction, and so is what follows it: after each maximum, every kind of widget
//! that takes the available space runs compiled and interpreted, and both show the same on
//! screen. And the host can draw anything after such a view, in the same `ui` or beside it.

#![cfg(feature = "vm")]

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use egui_demo::EguiBackend;
use hot_ui::HotEngine;

use common::{Body, bodies};

/// The maxima: each lifts a limit to infinity.
const MAXIMA: &[Body] = bodies![
    "no maximum" => |ui| { let _ = &ui; },
    "set_max_width(inf)" => |ui| { ui.set_max_width(f32::INFINITY); },
    "set_max_height(inf)" => |ui| { ui.set_max_height(f32::INFINITY); },
    "set_max_size(inf, inf)" => |ui| { ui.set_max_size(egui::vec2(f32::INFINITY, f32::INFINITY)); },
    "set_max_width(1e30)" => |ui| { ui.set_max_width(1.0e30); },
];

/// What follows a maximum: widgets and layouts that take the available space.
const FOLLOWERS: &[Body] = bodies![
    "label" => |ui| { ui.label("plain"); },
    "button" => |ui| { let _ = ui.button("b"); },
    "separator" => |ui| { ui.separator(); },
    "wrapped label" => |ui| {
        ui.add(egui::Label::new("a long line of words ".repeat(40)).wrap());
    },
    "text edit, infinite desired width" => |ui| {
        let mut t = String::from("text");
        ui.add(egui::TextEdit::singleline(&mut t).desired_width(f32::INFINITY));
    },
    "text edit, multiline" => |ui| {
        let mut t = String::from("text\nmore");
        ui.add(egui::TextEdit::multiline(&mut t));
    },
    "progress bar" => |ui| { ui.add(egui::ProgressBar::new(0.5)); },
    "slider" => |ui| { let mut v = 0.5; ui.add(egui::Slider::new(&mut v, 0.0..=1.0)); },
    "add_sized(available_size)" => |ui| {
        let size = ui.available_size();
        ui.add_sized(size, egui::Button::new("sized"));
    },
    "allocate_space(available_size)" => |ui| {
        let size = ui.available_size();
        ui.allocate_space(size);
        ui.label("after");
    },
    "justified layout" => |ui| {
        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Center), |ui| {
            ui.label("justified");
            let _ = ui.button("b");
        });
    },
    "centered and justified" => |ui| {
        ui.with_layout(egui::Layout::centered_and_justified(egui::Direction::TopDown), |ui| {
            ui.label("centered");
        });
    },
    "vertical_centered" => |ui| { ui.vertical_centered(|ui| { ui.label("c"); }); },
    "horizontal_wrapped" => |ui| {
        ui.horizontal_wrapped(|ui| {
            for i in 0..30 {
                ui.label(format!("word {i}"));
            }
        });
    },
    "grid" => |ui| {
        egui::Grid::new("g").striped(true).show(ui, |ui| {
            ui.label("a");
            ui.label("b");
            ui.end_row();
            ui.label("c");
        });
    },
    "scroll area" => |ui| {
        egui::ScrollArea::both().max_height(80.0).show(ui, |ui| {
            ui.label("in a scroll area");
        });
    },
    "frame" => |ui| {
        egui::Frame::group(ui.style()).show(ui, |ui| { ui.label("framed"); });
    },
    "collapsing" => |ui| { ui.collapsing("h", |ui| { ui.label("body"); }); },
    "right-to-left child" => |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| { ui.label("rtl"); });
    },
    "bottom-up child" => |ui| {
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| { ui.label("bu"); });
    },
    "set_max_width(available_width) in a horizontal scroll area" => |ui| {
        egui::ScrollArea::horizontal().id_salt("hs").show(ui, |ui| {
            let w = ui.available_width();
            ui.set_max_width(w);
            ui.label("inside");
        });
    },
];

/// Makes a layout.
type MakeLayout = fn() -> egui::Layout;

/// The layouts, as guest source and compiled.
const LAYOUTS: &[(&str, MakeLayout)] = &[
    ("egui::Layout::top_down(egui::Align::Min)", || {
        egui::Layout::top_down(egui::Align::Min)
    }),
    ("egui::Layout::bottom_up(egui::Align::Min)", || {
        egui::Layout::bottom_up(egui::Align::Min)
    }),
    ("egui::Layout::left_to_right(egui::Align::Min)", || {
        egui::Layout::left_to_right(egui::Align::Min)
    }),
    ("egui::Layout::right_to_left(egui::Align::Min)", || {
        egui::Layout::right_to_left(egui::Align::Min)
    }),
    (
        "egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true)",
        || egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true),
    ),
    ("egui::Layout::top_down(egui::Align::Center)", || {
        egui::Layout::top_down(egui::Align::Center)
    }),
    ("egui::Layout::left_to_right(egui::Align::Center)", || {
        egui::Layout::left_to_right(egui::Align::Center)
    }),
];

/// The followers a host draws after the view.
const AFTER: &[&str] = &[
    "label",
    "slider",
    "add_sized(available_size)",
    "allocate_space(available_size)",
    "horizontal_wrapped",
    "grid",
    "scroll area",
];

const SCREEN: egui::Rect = egui::Rect {
    min: egui::Pos2::ZERO,
    max: egui::pos2(800.0, 600.0),
};

/// What is visible of a frame: each shape's text or kind, and the part of it on screen.
fn visible(out: &egui::FullOutput) -> Vec<String> {
    out.shapes
        .iter()
        .filter_map(|c| {
            let on_screen = c
                .shape
                .visual_bounding_rect()
                .intersect(c.clip_rect)
                .intersect(SCREEN);
            if on_screen.any_nan() || !on_screen.is_positive() {
                return None;
            }
            let what = match &c.shape {
                egui::Shape::Text(t) => format!("text {:?}", t.galley.text()),
                egui::Shape::Rect(_) => "rect".to_string(),
                egui::Shape::LineSegment { .. } => "line".to_string(),
                _ => "shape".to_string(),
            };
            Some(format!("{what} {on_screen:.1?}"))
        })
        .collect()
}

/// Draws three frames; what is visible of each, or the panic.
fn frames(mut view: impl FnMut(&mut egui::Ui)) -> Result<Vec<Vec<String>>, String> {
    catch_unwind(AssertUnwindSafe(|| {
        let ctx = egui::Context::default();
        (0..3)
            .map(|i| {
                let out = ctx.run_ui(common::input(i, vec![]), &mut view);
                let seen = visible(&out);
                common::frame_text_cheap(out);
                seen
            })
            .collect()
    }))
    .map_err(|p| {
        p.downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default()
    })
}

/// An engine whose view `m::view` is `body`.
fn engine_of(body: &str) -> HotEngine {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module("m", &format!("pub fn view(ui: &mut egui::Ui) {{ {body} }}"))
        .unwrap_or_else(|d| panic!("{body}: {d:?}"));
    engine
}

/// Runs the view; its diagnostic, if any, goes to `refused`.
fn run_view(engine: &HotEngine, ui: &mut egui::Ui, refused: &mut Option<String>) {
    if let Err(d) = EguiBackend::current().run_view(engine, "m", "view", ui, vec![]) {
        refused.get_or_insert(d.one_line());
    }
}

fn report(failures: Vec<String>) {
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
#[cfg_attr(
    feature = "hot-ui",
    ignore = "slow, and the same without the `hot-ui` feature, where it runs"
)]
fn what_follows_a_maximum_matches_compiled() {
    let mut failures = Vec::new();
    for (mname, msrc, max) in MAXIMA {
        for (fname, fsrc, follow) in FOLLOWERS {
            for (lsrc, layout) in LAYOUTS {
                let at = format!("{mname} | {fname} | {lsrc}");
                let compiled = frames(|ui| {
                    ui.with_layout(layout(), |ui| {
                        max(ui);
                        follow(ui);
                    });
                });
                let engine = engine_of(&format!(
                    "ui.with_layout({lsrc}, |ui| {{ {msrc} {fsrc} }});"
                ));
                let mut refused = None;
                let interpreted = frames(|ui| run_view(&engine, ui, &mut refused));
                if let Some(e) = refused {
                    // `available_width()` of an infinite `ui` can be NaN; egui draws nothing
                    // with one.
                    let nothing = compiled.iter().flatten().all(Vec::is_empty);
                    if e.contains("(not NaN)") && nothing {
                        continue;
                    }
                    failures.push(format!("{at}: refused: {e}; compiled shows {compiled:?}"));
                } else if interpreted != compiled || compiled.is_err() {
                    failures.push(format!(
                        "{at}: shows\n  {interpreted:?}\ninstead of\n  {compiled:?}"
                    ));
                }
            }
        }
    }
    report(failures);
}

/// Whatever a view does with a maximum, the host can go on: in the view's own `ui`, and
/// beside it in a row (`host after`), it draws each of [`AFTER`] without a panic.
#[test]
#[cfg_attr(
    feature = "hot-ui",
    ignore = "slow, and the same without the `hot-ui` feature, where it runs"
)]
fn the_host_goes_on_after_a_maximum() {
    let mut failures = Vec::new();
    // Both axes at once: the other maxima are parts of it (all of them passed when run).
    for (mname, msrc, _) in MAXIMA.iter().filter(|m| m.0 == "set_max_size(inf, inf)") {
        for (fname, fsrc, _) in FOLLOWERS {
            let engine = engine_of(&format!("{msrc} {fsrc}"));
            for (lsrc, layout) in &LAYOUTS[2..5] {
                for (aname, _, after) in FOLLOWERS.iter().filter(|f| AFTER.contains(&f.0)) {
                    let mut refused = None;
                    let run = frames(|ui| {
                        ui.with_layout(layout(), |ui| {
                            run_view(&engine, ui, &mut refused);
                            ui.push_id("own", after);
                            after(ui);
                        });
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| run_view(&engine, ui, &mut refused));
                            after(ui);
                        });
                    });
                    if let Err(p) = run {
                        failures.push(format!(
                            "{mname} | {fname} | {lsrc} | host {aname}: PANIC: {p}"
                        ));
                    }
                }
            }
        }
    }
    report(failures);
}
