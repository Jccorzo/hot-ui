//! `#[hot_ui]` views through the real registry: compiled before any reload, interpreted after
//! a reload of edited source, every return shape, `&mut` state written back, keyed state that
//! survives a reload, and what a frame looks like when a reloaded view fails halfway.

#![cfg(feature = "hot-ui")]

mod common;

use std::num::NonZeroUsize;
use std::sync::{Mutex, MutexGuard};

use common::{frame_text_cheap, input, painted_texts};
use egui::{Context, Event, PointerButton, Ui};
use egui_demo::views::{buttons, form, responses, text};
use egui_demo::{hot_egui, sources};
use hot_ui::HotRegistry;

static LOCK: Mutex<()> = Mutex::new(());

fn setup() -> MutexGuard<'static, ()> {
    let guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    HotRegistry::global().reset_for_test();
    egui_demo::install_hot_ui_backend();
    hot_egui::clear_hot_state();
    guard
}

/// The source of view module `name` (`buttons`).
fn source(name: &str) -> String {
    let module = format!("views::{name}");
    sources::ALL
        .iter()
        .find(|(m, _)| *m == module)
        .map(|(_, s)| s.to_string())
        .expect("a view module")
}

/// `name`'s source with `from` replaced by `to` (which must occur).
fn edited(name: &str, from: &str, to: &str) -> String {
    let src = source(name);
    assert!(src.contains(from), "{from:?} is not in views/{name}.rs");
    src.replace(from, to)
}

/// Reloads `src` as `src/views/<name>.rs`.
fn reload(name: &str, src: &str) {
    HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        &format!("src/views/{name}.rs"),
        src,
    )
    .unwrap_or_else(|d| panic!("views/{name}.rs does not reload: {}", d.one_line()));
}

/// One frame of `ctx` running `view`; returns the painted texts, the view's value and the
/// number of passes egui ran.
fn frame<T>(
    ctx: &Context,
    i: usize,
    events: Vec<Event>,
    mut view: impl FnMut(&mut Ui) -> T,
) -> (Vec<String>, T, usize) {
    let mut value = None;
    // A discarded pass runs the closure again: the value is the last pass's.
    let out = ctx.run_ui(input(i, events), |ui| value = Some(view(ui)));
    let texts = painted_texts(&out.shapes)
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    let passes = out.platform_output.num_completed_passes;
    frame_text_cheap(out);
    (texts, value.expect("the view ran"), passes)
}

/// One frame of `ctx` running `view` on every pass; returns the painted texts, the shapes as
/// text, and the number of passes.
fn frame_each(
    ctx: &Context,
    i: usize,
    events: Vec<Event>,
    mut view: impl FnMut(&mut Ui),
) -> (Vec<String>, String, usize) {
    let out = ctx.run_ui(input(i, events), |ui| view(ui));
    let texts = painted_texts(&out.shapes)
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    let shapes = format!("{:?}", out.shapes);
    let passes = out.platform_output.num_completed_passes;
    frame_text_cheap(out);
    (texts, shapes, passes)
}

fn has(texts: &[String], t: &str) -> bool {
    texts.iter().any(|x| x == t)
}

#[test]
fn compiled_before_any_reload() {
    let _g = setup();
    let ctx = Context::default();
    let (texts, clicked, _) = frame(&ctx, 0, vec![], |ui| buttons::counter(ui, 3));
    assert!(has(&texts, "Count: 3"), "{texts:?}");
    assert!(!clicked);
}

#[test]
fn interpreted_after_a_reload_of_edited_source() {
    let _g = setup();
    reload(
        "buttons",
        &edited("buttons", "Count: {count}", "Clicks: {count}"),
    );
    let ctx = Context::default();
    let (texts, _, _) = frame(&ctx, 0, vec![], |ui| buttons::counter(ui, 3));
    assert!(has(&texts, "Clicks: 3"), "{texts:?}");
    assert!(!has(&texts, "Count: 3"), "{texts:?}");
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
}

#[test]
fn every_return_shape() {
    let _g = setup();
    let ctx = Context::default();
    // Compiled values, before any reload.
    let (_, compiled_text, _) = frame(&ctx, 0, vec![], responses::responses);
    // Each function is edited so that its frame or value tells the interpreted run from the
    // compiled one: a silent fallback to compiled code fails the test.
    let src = edited(
        "buttons",
        "format!(\"[{title}]\")",
        "format!(\"<{title}>\")",
    )
    .replace("ui.button(\"maybe\")", "ui.button(\"perhaps\")")
    .replace(
        "} else { None }",
        "} else {\n        ui.label(\"none here\");\n        None\n    }",
    )
    .replace("let mut clicked = false;", "let mut clicked = true;");
    reload("buttons", &src);
    reload(
        "responses",
        &edited(
            "responses",
            "format!(\"{:.1} {:.1} {}\"",
            "format!(\"edited {:.1} {:.1} {}\"",
        ),
    );
    reload(
        "text",
        &edited("text", "\"A plain label\"", "\"An edited label\""),
    );

    // `()`.
    let (texts, (), _) = frame(&ctx, 1, vec![], text::text);
    assert!(has(&texts, "An edited label"), "{texts:?}");
    // A host value (`egui::Response`), by downcast.
    let (texts, r, _) = frame(&ctx, 2, vec![], |ui| buttons::titled_button(ui, "x"));
    assert!(has(&texts, "<x>"), "{texts:?}");
    assert!(r.rect.width() > 0.0);
    // `Option` of a host value.
    let (texts, r, _) = frame(&ctx, 3, vec![], |ui| buttons::maybe_button(ui, true));
    assert!(has(&texts, "perhaps"), "{texts:?}");
    assert!(r.is_some());
    let (texts, r, _) = frame(&ctx, 4, vec![], |ui| buttons::maybe_button(ui, false));
    assert!(has(&texts, "none here"), "{texts:?}");
    assert!(r.is_none());
    // Data: `bool`, `String`.
    let (_, b, _) = frame(&ctx, 5, vec![], |ui| buttons::buttons(ui, 1));
    assert!(b, "the edited `buttons` returns true");
    let (_, s, _) = frame(&ctx, 6, vec![], responses::responses);
    assert_eq!(s, format!("edited {compiled_text}"));
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
}

#[test]
fn a_view_calling_a_sibling_view() {
    let _g = setup();
    reload(
        "buttons",
        &edited("buttons", "Count: {count}", "Sibling: {count}"),
    );
    let ctx = Context::default();
    let (texts, _, _) = frame(&ctx, 0, vec![], buttons::toolbar);
    assert!(has(&texts, "Sibling: 7"), "{texts:?}");
    assert!(has(&texts, "[tool]"), "{texts:?}");
}

#[test]
fn mut_state_is_written_back() {
    let _g = setup();
    reload(
        "form",
        &edited(
            "form",
            "    let mut changed = 0;\n",
            "    form.level = 42;\n    let mut changed = 0;\n",
        ),
    );
    let ctx = Context::default();
    let mut state = form::Form::default();
    let (texts, _, _) = frame(&ctx, 0, vec![], |ui| form::form(ui, &mut state));
    assert_eq!(state.level, 42);
    assert!(has(&texts, "false  42 fast alpha"), "{texts:?}");
}

#[test]
fn a_view_without_a_ui() {
    let _g = setup();
    reload(
        "form",
        &edited("form", "Shown on the context", "Edited on the context"),
    );
    let ctx = Context::default();
    let mut open = true;
    // A window shows its contents from its second frame.
    for i in 0..2 {
        let (texts, (), _) = frame(&ctx, i, vec![], |ui| {
            form::settings_window(ui.ctx(), &mut open)
        });
        if i == 1 {
            assert!(has(&texts, "Edited on the context"), "{texts:?}");
        }
    }
    assert!(open);
}

fn click(at: egui::Pos2) -> Vec<Vec<Event>> {
    let b = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: Default::default(),
    };
    vec![vec![Event::PointerMoved(at)], vec![b(true)], vec![b(false)]]
}

#[test]
fn keyed_state_survives_a_reload() {
    let _g = setup();
    let ctx = Context::default();
    let mut i = 0;
    let mut step = |events: Vec<Event>| {
        i += 1;
        frame(&ctx, i, events, buttons::kept_counter)
    };
    let (texts, _, _) = step(vec![]);
    assert!(has(&texts, "Kept: 0"));
    let at = common::first_widget_center();
    for _ in 0..2 {
        for events in click(at) {
            step(events);
        }
    }
    let (texts, n, _) = step(vec![]);
    assert_eq!(n, 2, "{texts:?}");

    // Interpreted from here: the count is where the compiled view left it.
    reload(
        "buttons",
        &edited("buttons", "Kept: {count}", "Still kept: {count}"),
    );
    let (texts, n, _) = step(vec![]);
    assert!(has(&texts, "Still kept: 2"), "{texts:?}");
    assert_eq!(n, 2);
    for events in click(at) {
        step(events);
    }
    let (_, n, _) = step(vec![]);
    assert_eq!(n, 3);

    // Compiled again: it reads what the interpreted view stored.
    HotRegistry::global().reset_for_test();
    let (texts, n, _) = step(vec![]);
    assert!(has(&texts, "Kept: 3"), "{texts:?}");
    assert_eq!(n, 3);
}

const COUNT_LINE: &str = "ui.label(format!(\"Count: {count}\"));";

fn failing_counter() -> String {
    edited(
        "buttons",
        COUNT_LINE,
        "ui.label(\"partial\");\n    ui.add_space(\"x\");",
    )
}

#[test]
fn a_failed_frame_shows_the_last_good_version_alone() {
    let _g = setup();
    reload("buttons", &source("buttons"));
    let view = |ui: &mut Ui| {
        buttons::counter(ui, 3);
    };
    // The frames of the good version alone.
    let reference = Context::default();
    let expected: Vec<_> = (0..5)
        .map(|i| frame_each(&reference, i, vec![], view))
        .collect();

    let ctx = Context::default();
    for (i, want) in expected.iter().enumerate().take(3) {
        assert_eq!(&frame_each(&ctx, i, vec![], view), want);
    }
    reload("buttons", &failing_counter());
    // The failed run drew "partial", then asked egui to discard the pass; the second pass ran
    // the last good version only.
    let (texts, shapes, passes) = frame_each(&ctx, 3, vec![], view);
    assert!(!has(&texts, "partial"), "{texts:?}");
    assert_eq!(passes, 2);
    assert_eq!(shapes, expected[3].1);
    assert_eq!(texts, expected[3].0);
    // The failed version is not tried again until a save: one pass, the good version.
    assert_eq!(frame_each(&ctx, 4, vec![], view), expected[4]);
    let diags = hot_ui::all_diagnostics();
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert!(
        diags[0].message.contains("`add_space` expects a number"),
        "{diags:?}"
    );

    // A fixed save renders the new version.
    reload(
        "buttons",
        &edited("buttons", "Count: {count}", "Fixed: {count}"),
    );
    let (texts, _, passes) = frame_each(&ctx, 5, vec![], view);
    assert!(has(&texts, "Fixed: 3"), "{texts:?}");
    assert_eq!(passes, 1);
    assert!(hot_ui::all_diagnostics().is_empty());
}

#[test]
fn a_failed_run_leaves_mut_state_alone() {
    let _g = setup();
    reload(
        "form",
        &edited(
            "form",
            "    let mut changed = 0;\n",
            "    form.level = 99;\n    form.name.push_str(\"!\");\n    ui.label(\"partial form\");\n    ui.add_space(\"x\");\n    let mut changed = 0;\n",
        ),
    );
    let ctx = Context::default();
    let mut state = form::Form::default();
    let (texts, _, passes) = frame_each(&ctx, 0, vec![], |ui| {
        form::form(ui, &mut state);
    });
    assert_eq!(state, form::Form::default());
    assert!(!has(&texts, "partial form"), "{texts:?}");
    assert_eq!(passes, 2);
}

#[test]
fn a_refused_discard_shows_both_in_that_frame() {
    let _g = setup();
    reload("buttons", &source("buttons"));
    let view = |ui: &mut Ui| {
        buttons::counter(ui, 3);
    };
    let ctx = Context::default();
    ctx.options_mut(|o| o.max_passes = NonZeroUsize::new(1).expect("one"));
    let (texts, _, _) = frame_each(&ctx, 0, vec![], view);
    assert!(has(&texts, "Count: 3"), "{texts:?}");
    reload("buttons", &failing_counter());
    // egui has no pass left to rerun: the frame shows the failed run's widgets, then the last
    // good version's.
    let (texts, _, passes) = frame_each(&ctx, 1, vec![], view);
    assert_eq!(passes, 1);
    assert!(has(&texts, "partial"), "{texts:?}");
    assert!(has(&texts, "Count: 3"), "{texts:?}");
    assert_eq!(
        texts.iter().filter(|t| *t == "Increment").count(),
        1,
        "{texts:?}"
    );
    // The next frame skips the failed version.
    let (texts, _, _) = frame_each(&ctx, 2, vec![], view);
    assert!(!has(&texts, "partial"), "{texts:?}");
}

/// `settings_window` failing before it shows its window: `Window::new` given a number.
fn failing_settings_window() -> String {
    edited(
        "form",
        "egui::Window::new(\"Window without ui\")",
        "egui::Window::new(7)",
    )
}

#[test]
fn a_failed_view_without_a_ui_discards_the_pass_of_its_own_context() {
    let _g = setup();
    reload(
        "form",
        &edited("form", "Shown on the context", "Edited on the context"),
    );
    let (a, b) = (Context::default(), Context::default());
    let mut open = true;
    let mut view = |ui: &mut Ui| form::settings_window(ui.ctx(), &mut open);
    // Both contexts showed the window of the reloaded view; `a` ran last.
    for i in 0..2 {
        frame(&b, i, vec![], &mut view);
        frame(&a, i, vec![], &mut view);
    }
    reload("form", &failing_settings_window());
    // The failed run is on `b`: `b` runs a second pass, in which the last good version shows
    // the window alone; `a`, the last context a window was shown on, is left alone.
    let (texts, (), passes) = frame(&b, 2, vec![], &mut view);
    assert_eq!(passes, 2, "{texts:?}");
    assert!(has(&texts, "Edited on the context"), "{texts:?}");
    let (texts, (), passes) = frame(&a, 2, vec![], &mut view);
    assert_eq!(passes, 1, "{texts:?}");
    assert!(has(&texts, "Edited on the context"), "{texts:?}");

    // A context the bridge has not seen: the failed run drew nothing, and asks no context
    // (none other than `c` is in a pass) to discard.
    reload(
        "form",
        &edited("form", "Shown on the context", "Edited on the context"),
    );
    reload("form", &failing_settings_window());
    let c = Context::default();
    let (_, (), passes) = frame(&c, 0, vec![], &mut view);
    assert_eq!(passes, 1);
    let (_, (), passes) = frame(&a, 3, vec![], &mut view);
    assert_eq!(passes, 1);
}

#[test]
fn starting_the_watcher_again_adds_no_second_wake_handler() {
    let _g = setup();
    let ctx = Context::default();
    let repaints = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counted = repaints.clone();
    ctx.set_repaint_observer(move |_| {
        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    for _ in 0..3 {
        egui_demo::start_hot_ui_watcher(&ctx, hot_ui::WatchConfig::default());
    }
    let before = repaints.load(std::sync::atomic::Ordering::SeqCst);
    HotRegistry::global().notify_wake(hot_ui::HotWakeEvent::SourceReloaded {
        generation: 1,
        path: std::path::PathBuf::from("src/views/form.rs"),
        elapsed_ms: 0.0,
    });
    assert_eq!(
        repaints.load(std::sync::atomic::Ordering::SeqCst) - before,
        1
    );
}

/// A failed run leaves nothing in egui's memory: a user scrolled a list, sized a window, opened
/// a header and typed in a field, then an edit fails after drawing something else. Every
/// frame from then on is the one a context that never saw the edit draws.
#[test]
fn a_failed_edit_leaves_no_trace_in_egui_s_memory() {
    let good = "for i in 0..rows {\n                ui.label(format!(\"row {i}\"));";
    // Taller and wider, then an error; and content that would break the host's window for good.
    for bad in [
        "ui.set_min_size(egui::vec2(3000.0, 9000.0)); ui.add_space(f32::NAN);",
        "ui.add_space(f32::NAN);",
        "ui.set_min_width(f32::INFINITY);",
    ] {
        for passes in [2, 1] {
            let _g = setup();
            let user = |edit: bool| {
                HotRegistry::global().reset_for_test();
                hot_egui::clear_hot_state();
                egui_demo::install_hot_ui_backend();
                reload("containers", &source("containers"));
                let ctx = Context::default();
                ctx.options_mut(|o| {
                    o.max_passes = NonZeroUsize::new(passes).expect("not 0");
                });
                let field = egui::Id::unique("field");
                let mut typed = String::from("some text");
                let mut frames = Vec::new();
                for i in 0..40 {
                    let events = match i {
                        2 => vec![Event::PointerMoved(egui::pos2(100.0, 160.0))],
                        3 => vec![Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: egui::vec2(0.0, -300.0),
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Unknown,
                            modifiers: Default::default(),
                        }],
                        36 => vec![Event::Text("!".into())],
                        _ => vec![],
                    };
                    if i == 32 && edit {
                        let src = edited("containers", good, &format!("{bad}\n{good}"));
                        reload("containers", &src);
                    }
                    let (_, shapes, _) = frame_each(&ctx, i, events, |ui| {
                        egui::Window::new("host")
                            .default_width(300.0)
                            .show(ui.ctx(), |ui| {
                                egui::CollapsingHeader::new("header")
                                    .show(ui, |ui| ui.label("body"));
                                egui_demo::views::containers::containers(ui, 100);
                            });
                        egui::TextEdit::singleline(&mut typed).id(field).show(ui);
                        if i == 1 {
                            ui.memory_mut(|m| m.request_focus(field));
                            let id = egui::Id::unique("app");
                            ui.data_mut(|d| d.insert_temp(id, 7));
                        }
                    });
                    frames.push(shapes);
                }
                let failed = !hot_ui::all_diagnostics().is_empty();
                assert_eq!(failed, edit, "{bad}");
                assert!(typed.contains('!'), "the field kept the focus: {typed}");
                frames
            };
            let (want, got) = (user(false), user(true));
            for (i, (w, g)) in want.iter().zip(&got).enumerate() {
                // With one pass a frame, egui cannot show the failed one again: it is there for
                // that frame.
                if passes == 1 && i == 32 {
                    continue;
                }
                assert!(w == g, "{bad} ({passes} passes): frame {i} differs");
            }
        }
    }
}

/// What a failed run wrote with `set_hot_state` is undone before the last good version runs.
#[test]
fn a_failed_run_leaves_kept_values_alone() {
    let _g = setup();
    let ctx = Context::default();
    let (_, n, _) = frame(&ctx, 0, vec![], buttons::kept_counter);
    assert_eq!(n, 0);
    let line = "ui.label(format!(\"Kept: {count}\"));";
    reload(
        "buttons",
        &edited(
            "buttons",
            line,
            &format!("crate::hot_egui::set_hot_state(ui, \"count\", 7); ui.nope(); {line}"),
        ),
    );
    let (texts, n, _) = frame(&ctx, 1, vec![], buttons::kept_counter);
    assert_eq!(hot_ui::all_diagnostics().len(), 1);
    assert_eq!(n, 0, "{texts:?}");
}

/// Where egui may not run the frame again, the last good version still draws on screen after a
/// failed run that left the host's window infinite.
#[test]
fn the_fallback_shows_after_an_infinite_run() {
    let _g = setup();
    let ctx = Context::default();
    ctx.options_mut(|o| o.max_passes = NonZeroUsize::MIN);
    let line = "ui.label(format!(\"Count: {count}\"));";
    reload(
        "buttons",
        &edited(
            "buttons",
            line,
            &format!("ui.set_min_width(f32::INFINITY); {line}"),
        ),
    );
    let mut seen = Vec::new();
    for i in 0..3 {
        let out = ctx.run_ui(input(i, vec![]), |ui| {
            egui::Window::new("host").show(ui.ctx(), |ui| {
                // The failure comes in the window's second frame, when it is placed and shown.
                if i > 0 {
                    ui.vertical_centered(|ui| buttons::counter(ui, 3));
                }
            });
        });
        let finite = painted_texts(&out.shapes)
            .iter()
            .any(|(t, r)| t == "Count: 3" && r.is_finite() && r.max.x < 800.0);
        seen.push(finite);
        frame_text_cheap(out);
    }
    assert_eq!(hot_ui::all_diagnostics().len(), 1);
    assert_eq!(seen, [false, true, true]);
}
