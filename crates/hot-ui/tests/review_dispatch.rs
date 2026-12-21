//! Review: `#[hot_ui]` dispatch (return and copy-out conversions, failed versions).

#![cfg(feature = "dev")]

mod imm;
use imm::*;

use hot_ui::{HotRegistry, HotValue};

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug, Default, PartialEq, HotValue)]
pub struct Tint {
    pub rgb: [f32; 3],
    pub n: i64,
}

#[hot_ui::hot_ui]
fn tint(ui: &mut Ui, t: &mut Tint) -> i64 {
    ui.log.push("compiled".to_string());
    t.n += 1000;
    t.n
}

#[hot_ui::hot_ui]
fn pair(ui: &mut Ui) -> [i64; 2] {
    ui.log.push("compiled".to_string());
    [0, 0]
}

const TYPES: &str = r#"
#[derive(Clone, Debug, Default)]
pub struct Tint { pub rgb: [f32; 3], pub n: i64 }
"#;

fn setup() -> std::sync::MutexGuard<'static, ()> {
    let guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    HotRegistry::global().reset_for_test();
    hot_ui::register_backend_runner(Imm::new);
    guard
}

fn reload(views: &str) {
    HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        file!(),
        &format!("{TYPES}{views}"),
    )
    .expect("the views reload");
}

fn diagnostics() -> Vec<String> {
    hot_ui::all_diagnostics()
        .iter()
        .map(|d| d.message.clone())
        .collect()
}

#[test]
#[ignore = "review: `&mut T` copy-out needs from_hot, which arrays lack: views whose state has an array field never run interpreted"]
fn mut_state_with_an_array_field_is_copied_out() {
    let _g = setup();
    reload(
        r#"
#[hot_ui::hot_ui]
fn tint(ui: &mut Ui, t: &mut Tint) -> i64 {
    ui.label("hot");
    t.n += 1;
    t.n
}
"#,
    );
    let mut ui = Ui::default();
    let mut t = Tint::default();
    let out = tint(&mut ui, &mut t);
    assert_eq!(diagnostics(), Vec::<String>::new());
    assert_eq!((out, t.n), (1, 1));
    assert_eq!(ui.log, ["hot"]);
}

#[test]
#[ignore = "review: an array return type has no from_hot, so the interpreted version is always refused"]
fn an_array_return_converts_back() {
    let _g = setup();
    reload(
        r#"
#[hot_ui::hot_ui]
fn pair(ui: &mut Ui) -> [i64; 2] {
    ui.label("hot");
    [1, 2]
}
"#,
    );
    let mut ui = Ui::default();
    let out = pair(&mut ui);
    assert_eq!(diagnostics(), Vec::<String>::new());
    assert_eq!(out, [1, 2]);
}
