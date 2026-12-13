//! The embedder decides which methods of the window and app contexts guest code reaches
//! (`HotEngine::set_context_filter`). A refused method is a diagnostic at the call, whether the
//! engine runs it itself (`cx.notify()`, `cx.spawn(..)`) or the backend answers it; without a
//! filter every method is reached, as before.

#![cfg(feature = "dev")]

mod common;
use common::*;

use hot_ui::{CompileConfig, ContextKind, EvalLimits, HotEngine, RtVal};

const SRC: &str = r#"
pub fn notify(window: &mut FakeWindow, cx: &mut FakeCx) -> i64 { cx.notify(); 1 }
pub fn keyed(window: &mut FakeWindow, cx: &mut FakeCx) -> i64 {
    let n = window.use_keyed_state("n", cx, |_, _| 4_i64);
    *n.read(cx)
}
pub fn spawn(window: &mut FakeWindow, cx: &mut FakeCx) -> i64 { cx.spawn(async move |cx| 1).detach(); 2 }
"#;

fn run(e: &HotEngine, f: &str) -> Result<String, hot_ui::HotDiagnostic> {
    let mut window = FakeWindow::default();
    let mut cx = FakeCx::default();
    e.call(
        &FakeBackend::new(),
        "m",
        f,
        vec![RtVal::Window, RtVal::Cx],
        None,
        Some(&mut window),
        &mut cx,
    )
    .map(|v| format!("{:?}", v.into_hot().unwrap_or(hot_ui::HotVal::Unit)))
}

#[test]
fn without_a_filter_every_context_method_is_reached() {
    let mut e = HotEngine::with_config(EvalLimits::DEFAULT, CompileConfig::sandboxed());
    e.upsert_module("m", SRC).expect("upserts");
    assert_eq!(run(&e, "notify").map_err(|d| d.to_string()), Ok("1".into()));
    assert_eq!(run(&e, "keyed").map_err(|d| d.to_string()), Ok("4".into()));
}

#[test]
fn a_refused_context_method_is_a_diagnostic_at_the_call() {
    let mut e = HotEngine::with_config(EvalLimits::DEFAULT, CompileConfig::sandboxed());
    e.set_context_filter(|kind, method| match kind {
        ContextKind::App => method == "notify",
        ContextKind::Window => false,
        _ => false,
    });
    e.upsert_module("m", SRC).expect("upserts");
    assert_eq!(run(&e, "notify").map_err(|d| d.to_string()), Ok("1".into()));
    for (f, needle, call) in [
        (
            "keyed",
            "window.use_keyed_state(",
            "`window.use_keyed_state()`",
        ),
        ("spawn", "cx.spawn(", "`cx.spawn()`"),
    ] {
        let d = run(&e, f).expect_err(f);
        assert_eq!((d.line, d.col), place_of(SRC, needle), "{f}: {d}");
        assert!(
            d.message.contains(call) && d.message.contains("not allowed"),
            "{d}"
        );
    }
}
