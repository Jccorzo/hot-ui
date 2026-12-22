//! A maximum moves nothing: `ui.set_max_width(f32::INFINITY)` (and every other maximum) is
//! taken as in compiled egui, in every layout direction, and so is what follows it. After each
//! maximum, every kind of widget that takes the available space runs compiled and interpreted:
//! where compiled egui draws, the interpreted view shows the same on screen (but for [`ODD`]);
//! where compiled egui panics (a centered or right-to-left layout around an infinite `ui`), the interpreted
//! view does not. And the host can draw anything after such a view, in the same `ui` or beside
//! it: compiled egui panics there once a widget has filled an infinite `ui`.

#![cfg(feature = "vm")]

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use egui_demo::EguiBackend;
use hot_ui::HotEngine;

/// A view body, as guest source and compiled.
type Body = (&'static str, &'static str, fn(&mut egui::Ui));

/// `name => |ui| { .. }` items: the name, the body's source and the body compiled.
macro_rules! bodies {
    ($( $name:literal => |$ui:ident| { $($body:tt)* } ),* $(,)?) => {
        &[ $( ($name, stringify!($($body)*), |$ui: &mut egui::Ui| { $($body)* }) ),* ]
    };
}

/// The maxima: each lifts a limit to infinity.
const MAXIMA: &[Body] = bodies![
    "no maximum" => |ui| { let _ = &ui; },
    "set_max_width(inf)" => |ui| { ui.set_max_width(f32::INFINITY); },
    "set_max_height(inf)" => |ui| { ui.set_max_height(f32::INFINITY); },
    "set_max_size(inf, inf)" => |ui| { ui.set_max_size(egui::vec2(f32::INFINITY, f32::INFINITY)); },
    "set_max_width(1e30)" => |ui| { ui.set_max_width(1.0e30); },
];

/// The same maxima, large and finite: what the bridge gives egui for "no limit".
const LARGE: &[fn(&mut egui::Ui)] = &[
    |_| {},
    |ui| ui.set_max_width(262_144.0),
    |ui| ui.set_max_height(262_144.0),
    |ui| ui.set_max_size(egui::vec2(262_144.0, 262_144.0)),
    |ui| ui.set_max_width(262_144.0),
];

/// Where compiled egui draws something else for an infinite (or a 1e30) maximum than for any
/// large finite one, by its arithmetic on it; the interpreted view shows the finite one. Parts
/// of the maximum, the follower and the layout, and why.
const ODD: &[(&str, &str, &str, &str)] = &[
    (
        "(",
        "horizontal_wrapped",
        "",
        "`Label` places text in a wrapping row another way when the width is not finite: up to half a point off",
    ),
    (
        "(inf",
        "label",
        "with_main_wrap",
        "the same `Label` branch: the text is at the top of the row, not its middle",
    ),
    ("(inf", "frame", "with_main_wrap", "a label in it"),
    ("(inf", "scroll area", "with_main_wrap", "a label in it"),
    (
        "(",
        "progress bar",
        "right_to_left",
        "half of infinity is infinity: the bar looks full",
    ),
    (
        "(",
        "progress bar",
        "Align::Center",
        "half of infinity is infinity: the bar looks full",
    ),
    (
        "1e30",
        "",
        "right_to_left",
        "1e30 swallows every size added to it in an `f32`",
    ),
    (
        "1e30",
        "",
        "Align::Center",
        "1e30 swallows every size added to it in an `f32`",
    ),
    (
        "1e30",
        "grid",
        "left_to_right",
        "1e30 swallows every size added to it in an `f32`",
    ),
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

/// The followers a host (or a second guest call) draws after the first: the ones compiled egui
/// panics in when the `ui` stands at infinity, and a label.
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
    let _ = std::panic::take_hook();
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn what_follows_a_maximum_matches_compiled() {
    std::panic::set_hook(Box::new(|_| {}));
    let mut failures = Vec::new();
    let (mut same, mut odd, mut better) = (0, 0, 0);
    let mut odd_used = vec![false; ODD.len()];
    for ((mname, msrc, max), large) in MAXIMA.iter().zip(LARGE) {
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
                if let Err(p) = &interpreted {
                    failures.push(format!("{at}: interpreted PANIC: {p}"));
                    continue;
                }
                if let Some(e) = refused {
                    // The one refusal: egui does not lay grids out right to left.
                    if !e.contains("`Grid::show` in a right-to-left layout") {
                        failures.push(format!("{at}: refused: {e}"));
                    }
                    continue;
                }
                let finite = frames(|ui| {
                    ui.with_layout(layout(), |ui| {
                        large(ui);
                        follow(ui);
                    });
                });
                if interpreted != finite {
                    failures.push(format!("{at}: not as with a large finite maximum"));
                }
                if compiled.is_err() {
                    better += 1;
                } else if compiled == interpreted {
                    same += 1;
                } else {
                    odd += 1;
                    let known = ODD.iter().position(|(m, f, l, _)| {
                        mname.contains(m) && fname.contains(f) && lsrc.contains(l)
                    });
                    match known {
                        Some(k) => odd_used[k] = true,
                        None => failures.push(format!(
                            "{at}: shows\n  {interpreted:?}\ninstead of\n  {compiled:?}"
                        )),
                    }
                }
            }
        }
    }
    for (k, _) in odd_used.iter().enumerate().filter(|(_, used)| !**used) {
        failures.push(format!("stale entry of ODD: {:?}", ODD[k]));
    }
    println!(
        "{same} show the same; {odd} show what a large finite maximum does; {better} draw where compiled egui panics"
    );
    report(failures);
}

/// Whatever a view does with a maximum, the host can go on: in the view's own `ui`, and
/// beside it in a row (`host after`), it draws each of [`AFTER`] without a panic.
#[test]
fn the_host_goes_on_after_a_maximum() {
    std::panic::set_hook(Box::new(|_| {}));
    let mut failures = Vec::new();
    // Both axes at once: the other maxima are parts of it (all of them passed when run).
    for (mname, msrc, _) in MAXIMA.iter().filter(|m| m.0 == "set_max_size(inf, inf)") {
        for (fname, fsrc, _) in FOLLOWERS {
            let engine = engine_of(&format!("{msrc} {fsrc}"));
            for (lsrc, layout) in LAYOUTS {
                for (aname, _, after) in FOLLOWERS.iter().filter(|f| AFTER.contains(&f.0)) {
                    // (egui itself panics on the host's own grid right to left.)
                    if *aname == "grid" && lsrc.contains("right_to_left") {
                        continue;
                    }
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

/// Two followers after a maximum, in the view itself: drawn, or a diagnostic, never a panic.
#[test]
fn pairs_after_a_maximum_never_panic() {
    std::panic::set_hook(Box::new(|_| {}));
    let (_, msrc, _) = MAXIMA
        .iter()
        .find(|m| m.0 == "set_max_size(inf, inf)")
        .expect("listed");
    let mut failures = Vec::new();
    for (aname, a, _) in FOLLOWERS {
        for (bname, b, _) in FOLLOWERS.iter().filter(|f| AFTER.contains(&f.0)) {
            for (lsrc, _) in LAYOUTS {
                let engine = engine_of(&format!(
                    "ui.with_layout({lsrc}, |ui| {{ {msrc} {a} ui.push_id(\"b\", |ui| {{ {b} }}); }});"
                ));
                let mut refused = None;
                if let Err(p) = frames(|ui| run_view(&engine, ui, &mut refused)) {
                    failures.push(format!("{aname} then {bname} | {lsrc}: PANIC: {p}"));
                }
            }
        }
    }
    report(failures);
}
