//! Review 5 of the egui bridge: views that panicked, stalled or broke the host, and ordinary
//! code the bridge refused. Run with egui's debug assertions off, as this example's profile
//! sets (see `tests/contract.rs` for what the bridge promises there).

#![cfg(feature = "vm")]

mod common;

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

use egui::{Context, Ui};
use egui_demo::EguiBackend;
use hot_ui::{HotEngine, HotVal};

use common::{Body, bodies};

fn engine_of(params: &str, body: &str) -> HotEngine {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module(
            "m",
            &format!("pub fn view(ui: &mut egui::Ui{params}) {{ {body} }}"),
        )
        .unwrap_or_else(|d| panic!("{body}: {d:?}"));
    engine
}

fn run(engine: &HotEngine, ui: &mut Ui, args: Vec<HotVal>) -> Result<(), String> {
    EguiBackend::current()
        .run_view(engine, "m", "view", ui, args)
        .map(|_| ())
        .map_err(|d| d.one_line())
}

/// Three frames of `view` in one context at `zoom`: every text and filled shape on screen in
/// the last one, or the panic.
fn frames(zoom: f32, mut view: impl FnMut(&mut Ui)) -> Result<Vec<String>, String> {
    let ctx = Context::default();
    ctx.set_zoom_factor(zoom);
    let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(800.0, 600.0));
    let shown = catch_unwind(AssertUnwindSafe(|| {
        let mut last = Vec::new();
        for i in 0..3 {
            let out = ctx.run_ui(common::input(i, vec![]), &mut view);
            last = out
                .shapes
                .iter()
                .filter_map(|c| {
                    let r = c.shape.visual_bounding_rect().intersect(c.clip_rect);
                    let r = r.intersect(screen);
                    let kind = match &c.shape {
                        egui::Shape::Text(t) => {
                            t.galley.text().chars().take(20).collect::<String>()
                        }
                        egui::Shape::Rect(_) => "rect".to_string(),
                        _ => "shape".to_string(),
                    };
                    (!r.any_nan() && r.is_positive()).then(|| format!("{kind:?} {r:.0?}"))
                })
                .collect();
            common::frame_text_cheap(out);
        }
        last
    }));
    shown.map_err(|p| {
        // A context whose pass panicked still holds texture deltas, and panics when dropped.
        std::mem::forget(ctx.clone());
        p.downcast_ref::<String>()
            .cloned()
            .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
            .unwrap_or_default()
    })
}

/// Host code that runs a view (its second argument) somewhere in the `ui`.
type Host = fn(&mut Ui, &mut dyn FnMut(&mut Ui));

/// Asserts no view of `sources` panics the host, shown by `host` (which gets the `ui` and a
/// function that runs the view in one).
fn no_host_panic(sources: &[&str], host: Host) {
    let mut failures = Vec::new();
    for src in sources {
        let engine = engine_of("", src);
        let r = frames(1.0, |ui| {
            // A diagnostic is fine: only a panic is not.
            host(ui, &mut |ui| {
                let _ = run(&engine, ui, vec![]);
            });
        });
        if let Err(p) = r {
            failures.push(format!("{src}\n    PANIC {p}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

fn direct(ui: &mut Ui, view: &mut dyn FnMut(&mut Ui)) {
    view(ui);
}

fn in_host_window(ui: &mut Ui, view: &mut dyn FnMut(&mut Ui)) {
    egui::Window::new("host").show(ui.ctx(), |ui| view(ui));
}

/// Asserts each body runs interpreted and shows on screen what it shows compiled.
fn shows_the_same(bodies: &[Body]) {
    let mut failures = Vec::new();
    for (name, src, compiled) in bodies {
        let want = frames(1.0, compiled).unwrap_or_else(|p| panic!("{name}: compiled: {p}"));
        let engine = engine_of("", src);
        let mut refused = None;
        let got = frames(1.0, |ui| {
            if let Err(e) = run(&engine, ui, vec![]) {
                refused.get_or_insert(e);
            }
        });
        if let Some(e) = refused {
            failures.push(format!("{name}: refused: {e}\n  compiled shows {want:?}"));
        } else if got.as_ref() != Ok(&want) {
            failures.push(format!("{name}: shows {got:?}\n  compiled shows {want:?}"));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_grid_in_a_right_aligned_layout_does_not_panic_the_host() {
    let grid = "egui::Grid::new(\"g\").show(ui, |ui| { ui.label(\"a\"); ui.end_row(); });";
    let right = |dir: &str| {
        format!("ui.with_layout(egui::Layout::{dir}(egui::Align::Max), |ui| {{ {grid} }});")
    };
    let window =
        |body: &str| format!("egui::Window::new(\"w\").show(ui.ctx(), |ui| {{ {body} }});");
    let sources = [
        window(&right("top_down")),
        window(&right("bottom_up")),
        window(&right("top_down_justified")),
        // No window at all.
        "ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| { egui::Grid::new(\"g\").show(ui, |ui| { egui::MenuBar::new().ui(ui, |ui| {}); }); });".to_string(),
    ];
    let sources: Vec<&str> = sources.iter().map(String::as_str).collect();
    no_host_panic(&sources, direct);
}

#[test]
fn a_host_window_survives_a_refused_view() {
    no_host_panic(
        &[
            "ui.with_layout(egui::Layout::top_down(egui::Align::Max), |ui| { egui::Grid::new(\"g\").show(ui, |ui| { ui.label(\"a\"); }); });",
            "ui.label(egui::RichText::new(\"a\").line_height(Some(f32::INFINITY)));",
            "egui::Grid::new(\"g\").max_col_width(f32::MAX).show(ui, |ui| { ui.take_available_width(); });",
        ],
        in_host_window,
    );
}

#[test]
fn one_id_on_two_layers_does_not_panic_the_host() {
    no_host_panic(
        &[
            "egui::Window::new(\"w\").show(ui.ctx(), |ui| { ui.label(\"a\"); }); egui::Window::new(\"w\").order(egui::Order::Foreground).show(ui.ctx(), |ui| { ui.label(\"b\"); });",
            "egui::Area::new(egui::Id::unique(\"x\")).show(ui.ctx(), |ui| { ui.label(\"a\"); }); egui::Modal::new(egui::Id::unique(\"x\")).show(ui.ctx(), |ui| { ui.label(\"b\"); });",
        ],
        direct,
    );
}

/// Views whose id is that of something in the `ui` itself: egui panics again while it unwinds
/// (a `Ui` registers itself when dropped), so the process aborts and nothing can catch it.
const ABORTS: &[&str] = &[
    "egui::Area::new(ui.id()).show(ui.ctx(), |ui| { ui.label(\"a\"); });",
    "let r = ui.button(\"b\"); egui::Area::new(r.id).show(ui.ctx(), |ui| { ui.label(\"a\"); });",
    "let r = ui.button(\"b\"); egui::Popup::from_response(&r).id(r.id).open(true).show(|ui| { ui.label(\"a\"); });",
    "egui::Window::new(\"w\").id(ui.id()).show(ui.ctx(), |ui| { ui.label(\"a\"); });",
];

#[test]
fn a_floating_container_with_an_id_of_the_ui_does_not_abort_the_host() {
    const CHILD: &str = "REVIEW5_CHILD";
    const NAME: &str = "a_floating_container_with_an_id_of_the_ui_does_not_abort_the_host";
    if let Ok(i) = std::env::var(CHILD) {
        let i: usize = i.parse().expect("an index of ABORTS");
        return no_host_panic(&ABORTS[i..=i], direct);
    }
    let mut failures = Vec::new();
    for (i, src) in ABORTS.iter().enumerate() {
        let out = std::process::Command::new(std::env::current_exe().expect("this test"))
            .args(["--exact", NAME])
            .env(CHILD, i.to_string())
            .output()
            .expect("the test runs itself");
        if !out.status.success() {
            failures.push(format!("{src}\n    {}", out.status));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn add_space_in_a_grid_of_the_host_does_not_panic() {
    no_host_panic(
        &["ui.label(\"cell\"); ui.add_space(4.0); ui.label(\"next\");"],
        |ui, view| {
            egui::Grid::new("host").show(ui, |ui| view(ui));
        },
    );
}

#[test]
fn a_wrapping_justified_layout_does_not_panic_the_host() {
    no_host_panic(
        &[
            "egui::Window::new(\"w\").show(ui.ctx(), |ui| { ui.with_layout(egui::Layout::left_to_right(egui::Align::Min).with_main_wrap(true).with_main_justify(true), |ui| { ui.label(\"a\"); }); });",
            "egui::Modal::new(egui::Id::unique(\"m\")).show(ui.ctx(), |ui| { ui.with_layout(egui::Layout::centered_and_justified(egui::Direction::TopDown).with_main_wrap(true), |ui| { ui.label(\"a\"); }); });",
        ],
        direct,
    );
}

#[test]
fn unchecked_numbers_in_a_floating_container_do_not_panic_the_host() {
    no_host_panic(
        &[
            "egui::Modal::new(egui::Id::unique(\"m\")).show(ui.ctx(), |ui| { ui.label(egui::RichText::new(\"a\").line_height(Some(f32::INFINITY))); });",
            "egui::Area::new(egui::Id::unique(\"a\")).show(ui.ctx(), |ui| { egui::ScrollArea::vertical().auto_shrink(false).min_scrolled_height(f32::INFINITY).show(ui, |ui| { ui.label(\"a\"); }); });",
            "egui::Area::new(egui::Id::unique(\"a\")).fixed_pos([0.0, f32::NEG_INFINITY]).constrain(false).show(ui.ctx(), |ui| { ui.label(\"a\"); });",
            "egui::Area::new(egui::Id::unique(\"a\")).default_size([8.0, f32::MAX]).pivot(egui::Align2::RIGHT_BOTTOM).constrain(false).show(ui.ctx(), |ui| {});",
        ],
        direct,
    );
}

#[test]
fn the_largest_text_size_does_not_stall_the_host() {
    const ABC: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
    let shown = |zoom: f32, size: f32| {
        let engine = engine_of(
            "",
            &format!("ui.label(egui::RichText::new(\"{ABC}\").size({size:.1}));"),
        );
        let mut result = Ok(());
        frames(zoom, |ui| result = run(&engine, ui, vec![])).expect("no panic");
        result
    };
    // The bound is on the glyphs' pixels: a quarter the area, twice the size.
    let start = Instant::now();
    shown(1.0, 400.0).expect("runs");
    for (zoom, refused) in [(1.0, 410.0), (2.0, 205.0), (1.0, 4096.0)] {
        let e = shown(zoom, refused).expect_err("too large for its 52 glyphs");
        assert!(e.contains("52 different characters"), "{e}");
    }
    // Three frames of the largest: about 0.5 s each in a debug build.
    let took = start.elapsed();
    assert!(took < Duration::from_secs(30), "took {took:?}");
}

/// Many texts of moderate sizes add up to the same stall.
#[test]
fn many_text_sizes_in_a_frame_do_not_stall_the_host() {
    for (src, message) in [
        (
            "for i in 0..400 { ui.label(egui::RichText::new(\"ab\").size(14.0 + i as f32 * 0.01)); }",
            "more than 128 different text sizes",
        ),
        (
            "for i in 0..100 { ui.label(egui::RichText::new(\"abcdefghijklmnop\").size(150.0 + i as f32)); }",
            "more glyphs than egui's font atlas holds",
        ),
    ] {
        let engine = engine_of("", src);
        let mut result = Ok(());
        frames(1.0, |ui| result = run(&engine, ui, vec![])).expect("no panic");
        let e = result.expect_err(src);
        assert!(e.contains(message), "{e}");
    }
    // The same text at the same size costs once, and each frame starts anew.
    let engine = engine_of(
        "",
        "for i in 0..400 { ui.label(egui::RichText::new(\"12:45\").size(200.0)); }",
    );
    let mut result = Ok(());
    frames(1.0, |ui| result = run(&engine, ui, vec![])).expect("no panic");
    assert_eq!(result, Ok(()));
}

#[test]
fn infinity_as_a_size_fills_the_width_as_compiled() {
    shows_the_same(bodies![
        "progress bar" => |ui| {
            ui.add(egui::ProgressBar::new(1.0).desired_width(f32::INFINITY));
            ui.label("after");
        },
        "button min_size" => |ui| {
            let _ = ui.add(egui::Button::new("b").min_size(egui::vec2(f32::INFINITY, 0.0)));
            ui.label("after");
        },
        "add_sized" => |ui| {
            ui.add_sized([f32::INFINITY, 20.0], egui::Button::new("b"));
            ui.label("after");
        },
        "combo box" => |ui| {
            let mut i = 0;
            egui::ComboBox::from_id_salt("c")
                .width(f32::INFINITY)
                .show_index(ui, &mut i, 2, |i| format!("item {i}"));
            ui.label("after");
        },
    ]);
}

#[test]
fn no_maximum_width_is_no_limit() {
    shows_the_same(bodies![
        "is_infinite" => |ui| {
            ui.set_max_width(f32::INFINITY);
            if ui.available_width().is_infinite() {
                ui.label("no limit");
            } else {
                ui.label("limited");
            }
        },
        "a long line in a horizontal scroll area" => |ui| {
            egui::ScrollArea::horizontal().show(ui, |ui| {
                ui.set_max_width(f32::INFINITY);
                ui.label("word ".repeat(12000));
                ui.label("next");
            });
        },
    ]);
}

#[test]
fn a_large_log_of_short_lines_takes_a_text_size() {
    let log = "0123456789 abcdefghij 0123456789 abcdefg\n".repeat(38_000);
    let compiled = frames(1.0, |ui| {
        ui.label(egui::RichText::new(&log).size(12.0));
    });
    let engine = engine_of(
        ", log: &str",
        "ui.label(egui::RichText::new(log).size(12.0));",
    );
    let arg = HotVal::str(&log);
    let mut refused = None;
    let interpreted = frames(1.0, |ui| {
        refused = run(&engine, ui, vec![arg.clone()]).err();
    });
    assert_eq!(refused, None);
    assert_eq!(interpreted, compiled);
}

/// A save that fails at run time, inside a scroll area the user has scrolled. (The reviewer's
/// was `add_space(1.0e8)`, which now runs as compiled.)
#[cfg(feature = "hot-ui")]
#[test]
fn a_refused_edit_keeps_the_scroll_position() {
    use egui_demo::{sources, views::containers};
    use hot_ui::HotRegistry;

    egui_demo::install_hot_ui_backend();
    let source = sources::ALL
        .iter()
        .find(|(m, _)| *m == "views::containers")
        .map(|(_, s)| s.to_string())
        .expect("the view's source");
    let reload = |src: &str| {
        HotRegistry::reload_file_for_test(
            env!("CARGO_MANIFEST_DIR"),
            "src/views/containers.rs",
            src,
        )
        .unwrap_or_else(|d| panic!("{}", d.one_line()));
    };
    let ctx = Context::default();
    let frame = |i: usize, events: Vec<egui::Event>| {
        let out = ctx.run_ui(common::input(i, events), |ui| {
            containers::containers(ui, 100)
        });
        let texts = common::painted_texts(&out.shapes);
        common::frame_text_cheap(out);
        let first = texts.into_iter().find(|(t, _)| t.starts_with("row "));
        first.map(|(t, _)| t)
    };
    reload(&source);
    frame(0, vec![]);
    frame(1, vec![egui::Event::PointerMoved(egui::pos2(20.0, 100.0))]);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -600.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Unknown,
        modifiers: Default::default(),
    };
    frame(2, vec![wheel]);
    let mut before = None;
    for i in 3..40 {
        before = frame(i, vec![]);
    }
    assert_ne!(
        before.as_deref(),
        Some("row 0"),
        "the wheel scrolled the area"
    );

    let good = "for i in 0..rows {\n                ui.label(format!(\"row {i}\"));";
    assert!(source.contains(good));
    reload(&source.replace(
        good,
        &format!("ui.add_space(f32::NAN);\n            {good}"),
    ));
    frame(40, vec![]);
    assert_eq!(hot_ui::all_diagnostics().len(), 1, "the edit is refused");
    let after = frame(41, vec![]);
    assert_eq!(after, before, "the last good version, where the user was");
}
