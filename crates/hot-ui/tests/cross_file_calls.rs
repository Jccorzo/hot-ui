//! A call from one watched file to a `#[hot_ui]` function of another reaches the file its path
//! (or the caller's `use`) names, whatever order the files were reloaded in: two files that
//! define a function with the same name are told apart by their module, and a bare name that
//! nothing tells apart is a diagnostic at the call, not a call into whichever file loaded last.

#![cfg(feature = "dev")]

mod common;
use common::*;

use std::path::{Path, PathBuf};

use hot_ui::HotRegistry;

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[hot_ui::hot_ui]
fn pick(_window: &mut FakeWindow, _cx: &mut FakeCx) -> FakeElement {
    div().child("compiled").into_any_element()
}

const A: &str = "#[hot_ui::hot_ui]\npub fn label() -> String { \"A\".to_string() }\n";
const B: &str = "#[hot_ui::hot_ui]\npub fn label() -> String { \"B\".to_string() }\n";

/// `a.rs` and `b.rs`, both defining `label`, in a directory of their own.
fn files() -> (PathBuf, PathBuf) {
    let dir = std::env::temp_dir().join(format!("hot_ui_cross_file_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.rs"), dir.join("b.rs"));
    std::fs::write(&a, A).unwrap();
    std::fs::write(&b, B).unwrap();
    (a, b)
}

/// Loads `a.rs` and `b.rs` in `order`, then the caller, and renders it.
fn render(order: [&Path; 2], a: &Path, caller: &str) -> Result<String, String> {
    reset_registry();
    for p in order {
        let src = if p == a { A } else { B };
        HotRegistry::reload_source_for_test(p, src).expect("reloads");
    }
    HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), caller)
        .expect("caller reloads");
    let el = pick(&mut FakeWindow::default(), &mut FakeCx::default());
    match hot_ui::all_diagnostics().as_slice() {
        [] => Ok(el.summary),
        [d, ..] => Err(d.to_string()),
    }
}

fn caller(prelude: &str, call: &str) -> String {
    format!(
        "{prelude}\n#[hot_ui::hot_ui]\nfn pick(_window: &mut FakeWindow, _cx: &mut FakeCx) -> FakeElement {{\n    div().child({call}).into_any_element()\n}}\n"
    )
}

fn setup() -> std::sync::MutexGuard<'static, ()> {
    let guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::register_backend_runner(FakeBackend::new);
    guard
}

#[test]
fn module_paths_reach_their_own_file_in_any_reload_order() {
    let _guard = setup();
    let (a, b) = files();
    let src = caller("", "format!(\"{}{}\", a::label(), b::label())");
    for order in [[&*a, &*b], [&*b, &*a]] {
        assert_eq!(render(order, &a, &src), Ok("div(AB)".into()), "{order:?}");
    }
    let src = caller(
        "",
        "format!(\"{}{}\", super::b::label(), crate::x::a::label())",
    );
    for order in [[&*a, &*b], [&*b, &*a]] {
        assert_eq!(render(order, &a, &src), Ok("div(BA)".into()), "{order:?}");
    }
    reset_registry();
}

#[test]
fn an_imported_name_reaches_the_file_it_was_imported_from() {
    let _guard = setup();
    let (a, b) = files();
    for (prelude, call) in [
        ("use super::b::label;", "label()"),
        ("use super::b;", "b::label()"),
        ("use super::b::*;", "label()"),
        ("use super::b::label as shout;", "shout()"),
    ] {
        let src = caller(prelude, call);
        for order in [[&*a, &*b], [&*b, &*a]] {
            assert_eq!(
                render(order, &a, &src),
                Ok("div(B)".into()),
                "{prelude} {call} {order:?}"
            );
        }
    }
    reset_registry();
}

#[test]
fn a_bare_name_two_files_define_is_a_diagnostic_at_the_call() {
    let _guard = setup();
    let (a, b) = files();
    let src = caller("", "label()");
    for order in [[&*a, &*b], [&*b, &*a]] {
        let err = render(order, &a, &src).expect_err("ambiguous");
        assert!(
            err.contains(":4:17:")
                && err.contains("`label` is defined in several watched files")
                && err.contains("a.rs")
                && err.contains("b.rs"),
            "{err}"
        );
    }
    // Defined in one file only, a bare name still reaches it.
    reset_registry();
    HotRegistry::reload_source_for_test(&a, A).expect("reloads");
    HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), &src).expect("caller");
    let el = pick(&mut FakeWindow::default(), &mut FakeCx::default());
    assert_eq!(el.summary, "div(A)");
    reset_registry();
}
