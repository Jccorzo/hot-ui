//! In dev mode, a host item one watched file re-exports (`pub use kit::Badge;` in `a.rs`) and
//! another imports from it (`use crate::a::Badge;` in `b.rs`) stands for its external path
//! (`kit::Badge`), as it does between the modules of an embedded engine.

#![cfg(feature = "dev")]

mod common;
use common::*;

use hot_ui::{HotRegistry, HotVal, RtVal};

#[hot_ui::hot_ui]
fn pick(_window: &mut FakeWindow, _cx: &mut FakeCx) -> FakeElement {
    div().child("compiled").into_any_element()
}

/// A watched file with a view of its own (a file without any `#[hot_ui]` function is not read
/// in dev mode) that re-exports a host item.
const A: &str = "pub use kit::Badge;\npub use kit::Badge as Tag;\n\
                 #[hot_ui::hot_ui]\npub fn own() -> String { \"own\".to_string() }\n";

fn caller(prelude: &str, call: &str) -> String {
    format!(
        "{prelude}\n#[hot_ui::hot_ui]\nfn pick(_window: &mut FakeWindow, _cx: &mut FakeCx) -> FakeElement {{\n    div().child({call}).into_any_element()\n}}\n"
    )
}

fn render(caller: &str) -> Result<String, String> {
    reset_registry();
    let dir = std::env::temp_dir().join(format!("hot_ui_dev_reexports_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let a = dir.join("a.rs");
    std::fs::write(&a, A).unwrap();
    HotRegistry::reload_source_for_test(&a, A).expect("a.rs reloads");
    HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), caller)
        .expect("caller reloads");
    let el = pick(&mut FakeWindow::default(), &mut FakeCx::default());
    let out = match hot_ui::all_diagnostics().as_slice() {
        [] => Ok(el.summary),
        [d, ..] => Err(d.to_string()),
    };
    reset_registry();
    out
}

#[test]
fn a_host_item_a_watched_file_reexports_stands_for_its_external_path() {
    // The host answers only `kit::Badge::new`, exactly.
    hot_ui::register_backend_runner(|| {
        FakeBackend::with_host(|t| {
            t.register_fn_exact("kit::Badge::new", |_: Vec<RtVal<FakeBackend>>, _| {
                Ok(RtVal::Data(HotVal::str("badge")))
            });
        })
    });
    for (prelude, call) in [
        ("use crate::a::Badge;", "Badge::new()"),
        ("use crate::a::Tag;", "Tag::new()"),
        ("use crate::a::Badge as B;", "B::new()"),
        ("", "crate::a::Badge::new()"),
        ("use crate::a::*;", "Tag::new()"),
    ] {
        assert_eq!(
            render(&caller(prelude, call)),
            Ok("div(badge)".to_string()),
            "{prelude} {call}"
        );
    }
}
