//! Review: versions marked failed on a backend that does not retry them.

#![cfg(feature = "dev")]

use hot_ui::HotRegistry;

mod common;
use common::*;

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[hot_ui::hot_ui]
fn outer(ui: &mut Ui) -> i64 {
    ui.label("compiled outer");
    0
}

fn setup() -> std::sync::MutexGuard<'static, ()> {
    let guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    HotRegistry::global().reset_for_test();
    hot_ui::register_backend_runner(|| ImmBackend::new(false));
    guard
}

fn reload_at(file: &str, src: &str) {
    HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file, src)
        .unwrap_or_else(|d| panic!("{file} does not reload: {}", d.one_line()));
}

#[test]
#[ignore = "review: a caller marked failed by its callee stays compiled after the callee's file is fixed"]
fn fixing_the_callee_file_retries_the_caller() {
    let _g = setup();
    reload_at(
        file!(),
        "#[hot_ui::hot_ui]\nfn outer(ui: &mut Ui) -> i64 {\n    ui.label(\"hot outer\");\n    inner(ui)\n}\n",
    );
    reload_at(
        "tests/review_failed_inner.rs",
        "#[hot_ui::hot_ui]\npub fn inner(ui: &mut Ui) -> i64 {\n    ui.fail();\n    1\n}\n",
    );
    let mut ui = Ui::default();
    assert_eq!(outer(&mut ui), 0, "{:?}", ui.log);
    // The callee is fixed and its file saved: the caller's version should run again.
    reload_at(
        "tests/review_failed_inner.rs",
        "#[hot_ui::hot_ui]\npub fn inner(ui: &mut Ui) -> i64 {\n    ui.label(\"hot inner\");\n    7\n}\n",
    );
    let mut ui = Ui::default();
    let out = outer(&mut ui);
    assert_eq!(
        (out, ui.log.clone()),
        (
            7,
            vec!["label:hot outer".to_string(), "label:hot inner".to_string()]
        )
    );
}
