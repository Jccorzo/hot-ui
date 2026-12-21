//! `#[hot_ui]` functions in the shapes of an immediate-mode toolkit (egui's): a `&mut Ui`
//! without an app context, any return type (unit, data, a host value, an `Option` of one, the
//! element type), or no `Ui` at all; and what a backend learns of a failed run
//! (`UiBackend::run_failed`) and whether it tries a failed version again
//! (`UiBackend::retry_failed_version`).

#![cfg(feature = "dev")]

use hot_ui::{HotRegistry, HotValue};

mod common;
use common::*;

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug, PartialEq, HotValue)]
struct Summary {
    count: i64,
    name: String,
}

#[hot_ui::hot_ui]
fn settings(ui: &mut Ui, title: &str) {
    ui.label(&format!("compiled {title}"));
}

#[hot_ui::hot_ui]
fn toolbar(ui: &mut Ui, title: &str) -> ImmResponse {
    ui.button(&format!("compiled {title}"))
}

#[hot_ui::hot_ui]
fn confirm(ui: &mut Ui) -> bool {
    ui.label("compiled");
    false
}

#[hot_ui::hot_ui]
fn summary(_ui: &mut Ui) -> Summary {
    Summary {
        count: 0,
        name: "compiled".to_string(),
    }
}

#[hot_ui::hot_ui]
fn maybe(ui: &mut Ui, on: bool) -> Option<ImmResponse> {
    on.then(|| ui.button("compiled"))
}

#[hot_ui::hot_ui]
fn frame(_ui: &mut Ui) -> ImmFrame {
    ImmFrame("compiled".to_string())
}

#[hot_ui::hot_ui]
fn panel(ctx: &ImmContext, open: &mut bool) {
    ctx.log(&format!("compiled {open}"));
}

#[hot_ui::hot_ui]
fn caption(count: i64) -> String {
    format!("compiled {count}")
}

const PRELUDE: &str = "struct Summary { count: i64, name: String }\n";

/// Reloads this file as `views` and registers the immediate-mode backend.
fn reload(views: &str, retry: bool) {
    hot_ui::register_backend_runner(move || ImmBackend::new(retry));
    HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        file!(),
        &format!("{PRELUDE}{views}"),
    )
    .expect("the views reload");
}

fn setup() -> std::sync::MutexGuard<'static, ()> {
    let guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    reset_registry();
    guard
}

fn diagnostics() -> Vec<String> {
    hot_ui::all_diagnostics()
        .iter()
        .map(|d| d.message.clone())
        .collect()
}

#[test]
fn each_return_shape_round_trips() {
    let _g = setup();
    reload(
        r#"
#[hot_ui::hot_ui]
fn settings(ui: &mut Ui, title: &str) {
    ui.label(&format!("hot {title}"));
}
#[hot_ui::hot_ui]
fn toolbar(ui: &mut Ui, title: &str) -> ImmResponse {
    ui.button(&format!("hot {title}"))
}
#[hot_ui::hot_ui]
fn confirm(ui: &mut Ui) -> bool {
    ui.label("hot");
    true
}
#[hot_ui::hot_ui]
fn summary(_ui: &mut Ui) -> Summary {
    Summary { count: 3, name: "hot".to_string() }
}
#[hot_ui::hot_ui]
fn maybe(ui: &mut Ui, on: bool) -> Option<ImmResponse> {
    if on { Some(ui.button("hot")) } else { None }
}
#[hot_ui::hot_ui]
fn frame(_ui: &mut Ui) -> ImmFrame {
    "hot frame"
}
"#,
        true,
    );
    let mut ui = Ui::default();

    settings(&mut ui, "a");
    assert_eq!(ui.log, ["label:hot a"]);

    let resp = toolbar(&mut ui, "b");
    assert_eq!(
        resp,
        ImmResponse {
            text: "hot b".to_string()
        }
    );

    assert!(confirm(&mut ui));
    assert_eq!(
        summary(&mut ui),
        Summary {
            count: 3,
            name: "hot".to_string()
        }
    );
    assert_eq!(
        maybe(&mut ui, true),
        Some(ImmResponse {
            text: "hot".to_string()
        })
    );
    assert_eq!(maybe(&mut ui, false), None);
    // The element type goes through `into_element`, as for GPUI.
    assert_eq!(frame(&mut ui), ImmFrame("hot frame".to_string()));

    assert_eq!(
        ui.log,
        ["label:hot a", "button:hot b", "label:hot", "button:hot"]
    );
    assert_eq!(diagnostics(), Vec::<String>::new());
}

#[test]
fn a_function_without_ui_or_context_runs_on_a_backend_with_a_window() {
    let _g = setup();
    reload(
        r#"
#[hot_ui::hot_ui]
fn panel(ctx: &ImmContext, open: &mut bool) {
    ctx.log(&format!("hot {}", *open));
}
#[hot_ui::hot_ui]
fn caption(count: i64) -> String {
    format!("hot {count}")
}
"#,
        true,
    );
    let ctx = ImmContext::default();
    let mut open = true;
    panel(&ctx, &mut open);
    assert_eq!(ctx.lines(), ["hot true"]);
    assert_eq!(caption(7), "hot 7");
    assert_eq!(diagnostics(), Vec::<String>::new());
}

#[test]
fn before_any_reload_the_compiled_functions_run() {
    let _g = setup();
    hot_ui::register_backend_runner(|| ImmBackend::new(true));
    let mut ui = Ui::default();
    settings(&mut ui, "a");
    assert!(!confirm(&mut ui));
    assert_eq!(caption(1), "compiled 1");
    assert_eq!(ui.log, ["label:compiled a", "label:compiled"]);
}

#[test]
fn a_value_that_does_not_convert_falls_back_with_a_diagnostic() {
    let _g = setup();
    reload(
        r#"
#[hot_ui::hot_ui]
fn confirm(ui: &mut Ui) -> bool {
    ui.label("hot");
    "yes"
}
#[hot_ui::hot_ui]
fn toolbar(ui: &mut Ui, title: &str) -> ImmResponse {
    ui.label(title);
    7
}
"#,
        true,
    );
    let mut ui = Ui::default();
    assert!(!confirm(&mut ui));
    let resp = toolbar(&mut ui, "t");
    assert_eq!(resp.text, "compiled t");

    assert_eq!(ui.log[0], "label:hot");
    assert!(
        ui.log[1].starts_with("run_failed:`confirm` returned a value of type `string`"),
        "{:?}",
        ui.log
    );
    assert_eq!(ui.log[2], "label:compiled");
    assert_eq!(ui.log[3], "label:t");
    assert!(
        ui.log[4].starts_with("run_failed:`toolbar` returned"),
        "{:?}",
        ui.log
    );
    assert!(ui.log[4].contains("ImmResponse"), "{:?}", ui.log);
    assert_eq!(ui.log[5], "button:compiled t");
    assert_eq!(ui.log.len(), 6);

    let diags = diagnostics();
    assert_eq!(diags.len(), 2, "{diags:?}");
    assert!(diags.iter().any(|d| d.contains("`bool`")), "{diags:?}");
}

const GOOD: &str = r#"
#[hot_ui::hot_ui]
fn confirm(ui: &mut Ui) -> bool {
    ui.label("v1");
    true
}
"#;

const FAILING: &str = r#"
#[hot_ui::hot_ui]
fn confirm(ui: &mut Ui) -> bool {
    ui.label("v2");
    ui.fail();
    true
}
"#;

const GOOD_AGAIN: &str = r#"
#[hot_ui::hot_ui]
fn confirm(ui: &mut Ui) -> bool {
    ui.label("v3");
    true
}
"#;

/// Renders `confirm` and returns what it drew.
fn draw() -> (bool, Vec<String>) {
    let mut ui = Ui::default();
    let out = confirm(&mut ui);
    (out, ui.log)
}

#[test]
fn run_failed_comes_once_per_failed_run_before_the_fallback() {
    let _g = setup();
    // No version ran cleanly yet: the compiled body runs after the hook.
    reload(FAILING, true);
    assert_eq!(
        draw(),
        (
            false,
            vec![
                "label:v2".to_string(),
                "run_failed:the widget failed".to_string(),
                "label:compiled".to_string()
            ]
        )
    );

    // With a last-known-good version, that version runs after the hook.
    reload(GOOD, true);
    assert_eq!(draw(), (true, vec!["label:v1".to_string()]));
    reload(FAILING, true);
    let failing_then_good = (
        true,
        vec![
            "label:v2".to_string(),
            "run_failed:the widget failed".to_string(),
            "label:v1".to_string(),
        ],
    );
    assert_eq!(draw(), failing_then_good);
    // The default backend tries the failing version on every run.
    assert_eq!(draw(), failing_then_good);
}

#[test]
fn a_backend_that_does_not_retry_skips_a_failed_version_until_a_reload() {
    let _g = setup();
    reload(GOOD, false);
    assert_eq!(draw(), (true, vec!["label:v1".to_string()]));

    reload(FAILING, false);
    assert_eq!(
        draw(),
        (
            true,
            vec![
                "label:v2".to_string(),
                "run_failed:the widget failed".to_string(),
                "label:v1".to_string(),
            ]
        )
    );
    // The second run goes straight to the last version that ran cleanly.
    assert_eq!(draw(), (true, vec!["label:v1".to_string()]));
    assert_eq!(draw(), (true, vec!["label:v1".to_string()]));
    // The failure stays on record while the version is skipped.
    assert_eq!(diagnostics().len(), 1);

    // Saving the same failing text again tries it again, once.
    reload(FAILING, false);
    assert_eq!(draw().1[..2], ["label:v2", "run_failed:the widget failed"]);
    assert_eq!(draw(), (true, vec!["label:v1".to_string()]));

    // A new version runs.
    reload(GOOD_AGAIN, false);
    assert_eq!(draw(), (true, vec!["label:v3".to_string()]));
    assert_eq!(diagnostics(), Vec::<String>::new());
}

#[test]
fn a_failed_version_without_a_fallback_goes_to_the_compiled_body_when_not_retried() {
    let _g = setup();
    reload(FAILING, false);
    assert_eq!(
        draw(),
        (
            false,
            vec![
                "label:v2".to_string(),
                "run_failed:the widget failed".to_string(),
                "label:compiled".to_string()
            ]
        )
    );
    assert_eq!(draw(), (false, vec!["label:compiled".to_string()]));
}

/// A function returning `impl Trait` keeps the element-only dispatch: the compiled function's
/// type is the element type here, so it runs on the backend.
#[hot_ui::hot_ui]
fn legacy(_window: &mut FakeWindow, _cx: &mut FakeCx) -> impl std::any::Any {
    div().child("compiled").into_any_element()
}

#[test]
fn an_impl_trait_return_still_dispatches_by_element_type() {
    let _g = setup();
    hot_ui::register_backend_runner(FakeBackend::new);
    HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        file!(),
        "#[hot_ui::hot_ui]\nfn legacy(_window: &mut FakeWindow, _cx: &mut FakeCx) -> impl std::any::Any {\n    div().child(\"hot\").into_any_element()\n}\n",
    )
    .expect("reloads");
    let el = legacy(&mut FakeWindow::default(), &mut FakeCx::default());
    let el = (&el as &dyn std::any::Any)
        .downcast_ref::<FakeElement>()
        .expect("the element");
    assert_eq!(el.summary, "div(hot)");
}
