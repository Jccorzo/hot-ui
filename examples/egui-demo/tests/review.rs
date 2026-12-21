//! Review: `#[hot_ui]` egui views through the real registry.

#![cfg(feature = "hot-ui")]

mod common;

use std::sync::{Mutex, MutexGuard};

use common::{frame_text_cheap, input, painted_texts};
use egui::{Context, Ui};
use egui_demo::views::panels;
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

fn source(name: &str) -> String {
    let module = format!("views::{name}");
    sources::ALL
        .iter()
        .find(|(m, _)| *m == module)
        .map(|(_, s)| s.to_string())
        .expect("a view module")
}

fn edited(name: &str, from: &str, to: &str) -> String {
    let src = source(name);
    assert!(src.contains(from), "{from:?} is not in views/{name}.rs");
    src.replace(from, to)
}

fn reload(name: &str, src: &str) {
    HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        &format!("src/views/{name}.rs"),
        src,
    )
    .unwrap_or_else(|d| panic!("views/{name}.rs does not reload: {}", d.one_line()));
}

fn frame(ctx: &Context, i: usize, mut view: impl FnMut(&mut Ui)) -> (Vec<String>, usize) {
    let out = ctx.run_ui(input(i, vec![]), |ui| view(ui));
    let texts = painted_texts(&out.shapes)
        .into_iter()
        .map(|(t, _)| t)
        .collect();
    let passes = out.platform_output.num_completed_passes;
    frame_text_cheap(out);
    (texts, passes)
}

#[test]
#[ignore = "review: `colors` state has array fields without from_hot, so its interpreted run never copies out"]
fn the_colors_view_runs_interpreted_after_a_reload() {
    let _g = setup();
    reload(
        "panels",
        &edited("panels", "\"the color\"", "\"the colour\""),
    );
    let ctx = Context::default();
    let mut colors = panels::Colors::default();
    let (texts, _) = frame(&ctx, 0, |ui| panels::colors(ui, &mut colors));
    let diags: Vec<String> = hot_ui::all_diagnostics()
        .iter()
        .map(|d| d.message.clone())
        .collect();
    assert!(diags.is_empty(), "{diags:?}");
    assert!(texts.iter().any(|t| t == "the colour"), "{texts:?}");
}

#[test]
#[ignore = "review: state handed bare to a helper inside `ui.horizontal(|ui| ..)` gets no cell; the change is lost"]
fn a_helper_called_inside_a_container_closure_writes_the_state() {
    let _g = setup();
    // The view changes its state only through helpers, called from `|ui| ..` closures.
    let head = "pub fn form(ui: &mut egui::Ui, form: &mut Form) -> i64 {";
    let src = edited(
        "form",
        head,
        &format!(
            "{head}\n    ui.horizontal(|ui| raise(form));\n    0\n}}\nfn form_before(ui: &mut egui::Ui, form: &mut Form) -> i64 {{"
        ),
    ) + "\nfn raise(form: &mut Form) {\n    form.level = 42;\n}\n";
    reload("form", &src);
    let ctx = Context::default();
    let mut state = egui_demo::views::form::Form::default();
    frame(&ctx, 0, |ui| {
        egui_demo::views::form::form(ui, &mut state);
    });
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
    assert_eq!(state.level, 42);
}
