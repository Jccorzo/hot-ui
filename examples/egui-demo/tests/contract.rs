//! What the egui bridge promises, in the configuration it recommends (`Cargo.toml`: egui's own
//! debug assertions off): nothing a view does panics, aborts or stalls the host, or breaks it
//! for the frames after; and the bridge refuses exactly what would. So:
//!
//! - every refusal is needed: compiled egui, given the same, panics, stalls, or loses the
//!   container for good (`each_refusal_is_needed`), but for two kept for the message
//!   (`refusals_kept_for_the_message`);
//! - infinite content is refused exactly where compiled egui loses the container
//!   (`infinite_content_is_refused_exactly_where_egui_loses_the_container`);
//! - what only trips an assertion of egui's runs as compiled (`debug_assertions_are_not_refused`).
//!
//! A new refusal needs an entry here, and a compiled view that shows the harm. A call that only
//! trips a `debug_assert!` of egui's does not qualify: `tests/egui_assertions.rs` documents
//! those.

#![cfg(feature = "vm")]
// The guest writes `Id::new`, and its source is compiled here too.
#![allow(deprecated)]

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};

use egui::{Context, Ui};
use egui_demo::EguiBackend;
use hot_ui::HotEngine;

use common::{Body, bodies};

fn engine_of(body: &str) -> HotEngine {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module("m", &format!("pub fn view(ui: &mut egui::Ui) {{ {body} }}"))
        .unwrap_or_else(|d| panic!("{body}: {d:?}"));
    engine
}

fn run(engine: &HotEngine, ui: &mut Ui) -> Result<(), String> {
    EguiBackend::current()
        .run_view(engine, "m", "view", ui, vec![])
        .map(|_| ())
        .map_err(|d| d.one_line())
}

/// Frames `from..to` of `ctx` with `view`; the texts painted in the last one that are on screen.
fn show(ctx: &Context, from: usize, to: usize, mut view: impl FnMut(&mut Ui)) -> Vec<String> {
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
    let mut last = Vec::new();
    for i in from..to {
        let out = ctx.run_ui(common::input(i, vec![]), &mut view);
        last = common::painted_texts(&out.shapes)
            .into_iter()
            .filter(|(_, r)| !r.any_nan() && r.intersect(screen).is_positive())
            .map(|(t, _)| t)
            .collect();
        common::frame_text_cheap(out);
    }
    last
}

/// What egui does with a compiled view.
#[derive(Debug, PartialEq)]
enum Harm {
    None,
    Panics,
    /// `GOOD`, in the container the view showed, is still missing ten good frames later.
    Lost,
}

/// Runs `bad` for four frames, then `good` for ten in the same context.
fn harm(bad: impl FnMut(&mut Ui), good: impl FnMut(&mut Ui)) -> Harm {
    let ctx = Context::default();
    let shown = catch_unwind(AssertUnwindSafe(|| {
        show(&ctx, 0, 4, bad);
        show(&ctx, 4, 14, good)
    }));
    match shown {
        Err(_) => {
            // A context whose pass panicked holds texture deltas, and panics when dropped.
            std::mem::forget(ctx);
            Harm::Panics
        }
        Ok(texts) if texts.iter().any(|t| t == "GOOD") => Harm::None,
        Ok(_) => Harm::Lost,
    }
}

/// The refusals: the domain or reader that refuses, the view, and a good version of it that
/// shows `GOOD`.
#[allow(clippy::type_complexity)]
const NEEDED: &[(&str, Harm, &[Body], fn(&mut Ui))] = &[
    (
        "`indent` in a horizontal layout",
        Harm::Panics,
        bodies!["indent" => |ui| {
            ui.horizontal(|ui| { ui.indent("i", |ui| { ui.label("a"); }); });
        }],
        |ui| {
            ui.label("GOOD");
        },
    ),
    (
        "expects a text size",
        Harm::Panics,
        bodies![
            "size" => |ui| { ui.label(egui::RichText::new("a").size(f32::INFINITY)); },
            "size, finite" => |ui| { ui.label(egui::RichText::new("a").size(1.0e9)); },
            "size, negative" => |ui| { ui.label(egui::RichText::new("a").size(-1.0e9)); },
            "font" => |ui| {
                ui.label(egui::RichText::new("a").font(egui::FontId::proportional(1.0e9)));
            },
        ],
        |ui| {
            ui.label("GOOD");
        },
    ),
    (
        "expects a row number",
        Harm::Panics,
        bodies!["start_row" => |ui| {
            egui::Grid::new("g").start_row(9223372036854775807).show(ui, |ui| { ui.label("a"); });
        }],
        |ui| {
            egui::Grid::new("g").show(ui, |ui| ui.label("GOOD"));
        },
    ),
    // HotNum::Place
    (
        "a finite position",
        Harm::Lost,
        bodies![
            "window default_pos" => |ui| {
                egui::Window::new("w").default_pos(egui::pos2(f32::INFINITY, 0.0))
                    .show(ui.ctx(), |ui| { ui.label("w"); });
            },
            "window fixed_pos" => |ui| {
                egui::Window::new("w").fixed_pos(egui::pos2(0.0, f32::MAX))
                    .show(ui.ctx(), |ui| { ui.label("w"); });
            },
            "window current_pos" => |ui| {
                egui::Window::new("w").constrain(false).current_pos(egui::pos2(f32::NAN, 0.0))
                    .show(ui.ctx(), |ui| { ui.label("w"); });
            },
            "window current_pos, -inf" => |ui| {
                egui::Window::new("w").constrain(false).current_pos(egui::pos2(f32::NEG_INFINITY, 0.0))
                    .show(ui.ctx(), |ui| { ui.label("w"); });
            },
            "window anchor" => |ui| {
                egui::Window::new("w").anchor(egui::Align2::CENTER_CENTER, egui::vec2(f32::INFINITY, 0.0))
                    .show(ui.ctx(), |ui| { ui.label("w"); });
            },
        ],
        good_window,
    ),
    (
        "a finite position",
        Harm::Lost,
        bodies![
            "area default_pos" => |ui| {
                egui::Area::new(egui::Id::new("a")).default_pos(egui::pos2(f32::INFINITY, 0.0))
                    .show(ui.ctx(), |ui| { ui.label("a"); });
            },
            "area fixed_pos" => |ui| {
                egui::Area::new(egui::Id::new("a")).constrain(false).fixed_pos(egui::pos2(0.0, f32::NAN))
                    .show(ui.ctx(), |ui| { ui.label("a"); });
            },
            "area current_pos" => |ui| {
                egui::Area::new(egui::Id::new("a")).constrain(false).current_pos(egui::pos2(-3.0e38, 0.0))
                    .show(ui.ctx(), |ui| { ui.label("a"); });
            },
            "area anchor" => |ui| {
                egui::Area::new(egui::Id::new("a")).anchor(egui::Align2::RIGHT_TOP, egui::vec2(f32::MAX, 0.0))
                    .show(ui.ctx(), |ui| { ui.label("a"); });
            },
        ],
        good_area,
    ),
    (
        "a finite position",
        Harm::Lost,
        bodies![
            "popup gap" => |ui| {
                let r = ui.label("p");
                egui::Popup::from_response(&r).open(true).gap(f32::INFINITY).show(|ui| { ui.label("a"); });
            },
            "popup at_position" => |ui| {
                let r = ui.label("p");
                egui::Popup::from_response(&r).open(true).at_position(egui::pos2(f32::INFINITY, 0.0))
                    .show(|ui| { ui.label("a"); });
            },
        ],
        good_popup,
    ),
    // HotNum::AreaSize
    (
        "a size (not minus infinity",
        Harm::Lost,
        bodies![
            "window default_size" => |ui| {
                egui::Window::new("w").default_size(egui::vec2(f32::NEG_INFINITY, 10.0))
                    .show(ui.ctx(), |ui| { ui.label("w"); });
            },
            "window default_width" => |ui| {
                egui::Window::new("w").default_width(-3.0e38).show(ui.ctx(), |ui| { ui.label("w"); });
            },
            "window default_height" => |ui| {
                egui::Window::new("w").default_height(f32::NEG_INFINITY)
                    .show(ui.ctx(), |ui| { ui.label("w"); });
            },
        ],
        good_window,
    ),
    (
        "a size (not minus infinity",
        Harm::Lost,
        bodies!["area default_size" => |ui| {
            egui::Area::new(egui::Id::new("a")).default_size(egui::vec2(f32::NEG_INFINITY, 10.0))
                .show(ui.ctx(), |ui| { ui.label("a"); });
        }],
        good_area,
    ),
    (
        "a size (not minus infinity",
        Harm::Lost,
        bodies!["popup width" => |ui| {
            let r = ui.label("p");
            egui::Popup::from_response(&r).open(true).width(f32::NEG_INFINITY).show(|ui| { ui.label("a"); });
        }],
        good_popup,
    ),
    // HotNum::NotNan, where egui keeps the number.
    (
        "a number (not NaN)",
        Harm::Lost,
        bodies!["scroll offset" => |ui| {
            egui::ScrollArea::vertical().vertical_scroll_offset(f32::NAN)
                .show(ui, |ui| { ui.label("a"); });
        }],
        |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| ui.label("GOOD"));
        },
    ),
    // hot_guarded
    (
        "makes the content infinitely",
        Harm::Lost,
        bodies![
            "space" => |ui| {
                egui::Window::new("w").show(ui.ctx(), |ui| { ui.add_space(f32::INFINITY); });
            },
            "size" => |ui| {
                egui::Window::new("w").show(ui.ctx(), |ui| {
                    ui.add(egui::ProgressBar::new(0.5).desired_width(f32::INFINITY));
                });
            },
            "line height" => |ui| {
                egui::Window::new("w").show(ui.ctx(), |ui| {
                    ui.label(egui::RichText::new("a").line_height(Some(f32::INFINITY)));
                });
            },
            "a grid right to left" => |ui| {
                egui::Window::new("w").show(ui.ctx(), |ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        egui::Grid::new("g").show(ui, |ui| { ui.label("a"); });
                    });
                });
            },
        ],
        good_window,
    ),
];

fn good_window(ui: &mut Ui) {
    egui::Window::new("w").show(ui.ctx(), |ui| ui.label("GOOD"));
}

fn good_area(ui: &mut Ui) {
    egui::Area::new(egui::Id::new("a")).show(ui.ctx(), |ui| ui.label("GOOD"));
}

fn good_popup(ui: &mut Ui) {
    let r = ui.label("p");
    egui::Popup::from_response(&r)
        .open(true)
        .show(|ui| ui.label("GOOD"));
}

#[test]
fn each_refusal_is_needed() {
    let failures = {
        let mut failures = Vec::new();
        for (message, want, views, good) in NEEDED {
            for (name, src, compiled) in *views {
                let got = harm(compiled, good);
                if got != *want {
                    failures.push(format!(
                        "{name}: compiled egui: {got:?}, not {want:?}: the refusal is not needed"
                    ));
                }
                let engine = engine_of(src);
                let mut refused = None;
                let after = harm(|ui| refused = run(&engine, ui).err(), good);
                match refused {
                    Some(e) if e.contains(message) => {}
                    other => failures.push(format!("{name}: expected {message:?}, got {other:?}")),
                }
                if after != Harm::None {
                    failures.push(format!("{name}: interpreted: {after:?}"));
                }
            }
        }
        failures
    };
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The refusals against a stall: the work compiled egui would do, counted.
#[test]
fn stalls_are_refused_by_their_work() {
    // An open combo box asks for the text of every index on every frame.
    let asked = std::cell::Cell::new(0);
    let combo = |ui: &mut Ui| {
        ui.memory_mut(|m| m.data.insert_temp(egui::Id::new("x"), 0));
        let mut i = 0;
        let r = egui::ComboBox::from_id_salt("c").show_index(ui, &mut i, 1000, |i| {
            asked.set(asked.get() + 1);
            format!("{i}")
        });
        egui::Popup::open_id(ui.ctx(), r.id.with("popup"));
    };
    let ctx = Context::default();
    show(&ctx, 0, 3, combo);
    assert!(asked.get() > 1000, "asked for {} texts", asked.get());
    // A text's glyphs are drawn at their size in pixels: the font atlas grows with its square.
    let atlas = |size: f32| {
        let ctx = Context::default();
        show(&ctx, 0, 1, |ui| {
            ui.label(egui::RichText::new("abcdefghij").size(size));
        });
        let [w, h] = ctx.fonts(|f| f.font_image_resolution());
        w * h
    };
    assert!(atlas(800.0) >= 4 * atlas(100.0));
    for (src, message) in [
        (
            "let mut i = 0; egui::ComboBox::from_id_salt(\"c\").show_index(ui, &mut i, 100000000, |i| format!(\"{i}\"));",
            "expects a length (0 to 65536)",
        ),
        (
            "ui.label(egui::RichText::new(\"abcdefghij\").size(1000.0));",
            "a text of 10 different characters at 1000 points",
        ),
        (
            "for i in 0..200 { ui.label(egui::RichText::new(\"a\").size(10.0 + i as f32 * 0.1)); }",
            "more than 128 different text sizes",
        ),
        (
            "egui::Grid::new(\"g\").start_row(100000000).show(ui, |ui| { ui.label(\"a\"); });",
            "expects a row number (0 to 4194304)",
        ),
    ] {
        let engine = engine_of(src);
        let mut result = Ok(());
        show(&Context::default(), 0, 1, |ui| result = run(&engine, ui));
        let e = result.expect_err(src);
        assert!(e.contains(message), "{e}");
    }
}

/// Refused although egui, its assertions off, survives them: they mean nothing (egui draws
/// nothing useful for them), and with the assertions on they panic. Nothing else is kept on
/// these grounds.
#[test]
fn refusals_kept_for_the_message() {
    let views: &[Body] = bodies![
        "NaN" => |ui| { ui.add_space(f32::NAN); },
        "an infinite linear slider" => |ui| {
            let mut v = 0.5;
            ui.add(egui::Slider::new(&mut v, 0.0..=f64::INFINITY));
        },
    ];
    for (name, src, _) in views {
        let engine = engine_of(src);
        let mut result = Ok(());
        show(&Context::default(), 0, 1, |ui| result = run(&engine, ui));
        let e = result.expect_err(name);
        assert!(
            e.contains("a number (not NaN)") || e.contains("needs `.logarithmic(true)`"),
            "{e}"
        );
    }
}

/// Every domain the readers know is one of those shown to be needed above.
#[test]
fn no_other_domain_is_checked() {
    let src = include_str!("../../../crates/hot-ui-macros/src/bind_egui/template/convert.rs");
    let body = src.split("pub enum HotNum {").nth(1).expect("the domains");
    let body = body.split('}').next().expect("its end");
    let domains: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|l| l.ends_with(',') && !l.starts_with("//"))
        .collect();
    assert_eq!(
        domains,
        ["Any,", "NotNan,", "Place,", "AreaSize,"],
        "a new domain needs an entry in NEEDED, with the harm it prevents"
    );
}

/// What trips a `debug_assert!` of egui's and nothing more: runs, and shows what it shows
/// compiled (`tests/egui_assertions.rs` runs the same with the assertions on).
#[test]
fn debug_assertions_are_not_refused() {
    let mut failures = Vec::new();
    for (name, src, compiled) in common::DEBUG_ONLY {
        let want = show(&Context::default(), 0, 3, compiled);
        let engine = engine_of(src);
        let mut result = Ok(());
        let got = show(&Context::default(), 0, 3, |ui| {
            if let Err(e) = run(&engine, ui) {
                result = Err(e);
            }
        });
        if let Err(e) = result {
            failures.push(format!("{name}: refused: {e}"));
        } else if got != want {
            failures.push(format!("{name}: shows {got:?}, compiled {want:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Infinite content, in every shape.
const INFINITE: &[Body] = bodies![
    "nothing infinite" => |ui| { ui.label("plain"); },
    "add_space" => |ui| { ui.add_space(f32::INFINITY); ui.label("after"); },
    "add_space(1e30)" => |ui| { ui.add_space(1.0e30); ui.label("after"); },
    "fill the width: progress bar" => |ui| {
        ui.add(egui::ProgressBar::new(0.5).desired_width(f32::INFINITY));
    },
    "fill the width: button" => |ui| {
        let _ = ui.add(egui::Button::new("b").min_size(egui::vec2(f32::INFINITY, 0.0)));
    },
    "fill the width: text edit" => |ui| {
        let mut t = String::from("text");
        ui.add(egui::TextEdit::singleline(&mut t).desired_width(f32::INFINITY));
    },
    "no maximum, then a label" => |ui| {
        ui.set_max_width(f32::INFINITY);
        ui.label("wide");
    },
    "no maximum, then a separator" => |ui| {
        ui.set_max_width(f32::INFINITY);
        ui.separator();
    },
    "no maximum, then centered" => |ui| {
        ui.set_max_width(f32::INFINITY);
        ui.vertical_centered(|ui| { ui.label("c"); });
    },
    "no maximum, then right to left" => |ui| {
        ui.set_max_width(f32::INFINITY);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| { ui.label("rtl"); });
    },
    "in a horizontal scroll area" => |ui| {
        egui::ScrollArea::horizontal().show(ui, |ui| {
            ui.add(egui::ProgressBar::new(0.5).desired_width(f32::INFINITY));
        });
    },
    "tall, in a vertical scroll area" => |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| { ui.add_space(f32::INFINITY); });
    },
    "wide, in a vertical scroll area" => |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add(egui::ProgressBar::new(0.5).desired_width(f32::INFINITY));
        });
    },
    "in a grid" => |ui| {
        egui::Grid::new("g").min_col_width(f32::INFINITY).show(ui, |ui| { ui.label("a"); });
    },
    "a right-aligned grid" => |ui| {
        ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| {
            egui::Grid::new("g").show(ui, |ui| { ui.label("a"); ui.end_row(); });
        });
    },
    "wrapping and justified" => |ui| {
        let l = egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true);
        ui.with_layout(l.with_main_justify(true), |ui| { ui.label("a"); });
    },
    "deep" => |ui| {
        ui.horizontal(|ui| { ui.vertical(|ui| { ui.group(|ui| { ui.set_min_width(f32::MAX); }); }); });
    },
];

/// A container, and what it shows in it.
type Container = (&'static str, fn(&mut Ui, &mut dyn FnMut(&mut Ui)));

/// The containers, the guest's (`BODY` is the view inside) and as compiled.
const CONTAINERS: &[Container] = &[
    ("BODY", |ui, f| f(ui)),
    (
        "egui::Window::new(\"w\").show(ui.ctx(), |ui| { BODY });",
        |ui, f| {
            egui::Window::new("w").show(ui.ctx(), |ui| f(ui));
        },
    ),
    (
        "egui::Window::new(\"w\").show(ui.ctx(), |ui| { egui::ScrollArea::vertical().show(ui, |ui| { BODY }); });",
        |ui, f| {
            egui::Window::new("w").show(ui.ctx(), |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| f(ui));
            });
        },
    ),
    (
        "egui::Area::new(egui::Id::new(\"w\")).show(ui.ctx(), |ui| { BODY });",
        |ui, f| {
            egui::Area::new(egui::Id::new("w")).show(ui.ctx(), |ui| f(ui));
        },
    ),
    (
        "egui::Modal::new(egui::Id::new(\"w\")).show(ui.ctx(), |ui| { BODY });",
        |ui, f| {
            egui::Modal::new(egui::Id::new("w")).show(ui.ctx(), |ui| f(ui));
        },
    ),
    (
        "let r = ui.label(\"p\"); egui::Popup::from_response(&r).open(true).show(|ui| { BODY });",
        |ui, f| {
            let r = ui.label("p");
            egui::Popup::from_response(&r).open(true).show(|ui| f(ui));
        },
    ),
    (
        "egui::Panel::left(\"w\").show(ui, |ui| { BODY });",
        |ui, f| {
            egui::Panel::left("w").show(ui, |ui| f(ui));
        },
    ),
];

#[test]
fn infinite_content_is_refused_exactly_where_egui_loses_the_container() {
    let mut failures = Vec::new();
    let (mut lost, mut drawn) = (0, 0);
    for (csrc, container) in CONTAINERS {
        for (name, src, compiled) in INFINITE {
            let at = format!("{name} | {csrc}");
            let good = |ui: &mut Ui| {
                container(ui, &mut |ui| {
                    ui.label("GOOD");
                })
            };
            let harmed = harm(|ui| container(ui, &mut |ui| compiled(ui)), good);
            let engine = engine_of(&csrc.replace("BODY", src));
            let mut refused = None;
            let after = harm(
                |ui| {
                    if let Err(e) = run(&engine, ui) {
                        refused.get_or_insert(e);
                    }
                },
                good,
            );
            // The host's own container around the same view.
            let inner = engine_of(src);
            let host = harm(
                |ui| {
                    container(ui, &mut |ui| {
                        let _ = run(&inner, ui);
                    })
                },
                good,
            );
            match harmed {
                Harm::None => drawn += 1,
                _ => lost += 1,
            }
            if refused.is_some() != (harmed != Harm::None) {
                failures.push(format!(
                    "{at}: compiled {harmed:?}, interpreted {refused:?}"
                ));
            }
            if after != Harm::None || host != Harm::None {
                failures.push(format!(
                    "{at}: after it: {after:?}, in the host's: {host:?}"
                ));
            }
        }
    }
    println!("{drawn} drawn, {lost} refused");
    assert!(lost > 10 && drawn > 30, "{drawn} drawn, {lost} refused");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
