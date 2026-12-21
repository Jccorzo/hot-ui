//! `&mut T` parameters of `#[hot_ui]` functions: the reloaded version's final value of the
//! parameter is copied back to the Rust value when the run counts, on the immediate-mode test
//! backend (see `imm`). A failed run writes nothing back; the last-known-good version that runs
//! in its place writes its own values; a value that does not convert back fails the run.

#![cfg(feature = "dev")]

mod imm;
use imm::*;

use hot_ui::{HotRegistry, HotValue};

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Clone, Debug, Default, PartialEq, HotValue)]
pub struct Item {
    pub on: bool,
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq, HotValue)]
pub struct State {
    pub on: bool,
    pub name: String,
    pub count: i64,
    pub items: Vec<Item>,
}

/// A handle passed by `&` (`egui::Context`).
#[derive(Clone, Default)]
pub struct Shared(pub std::sync::Arc<std::sync::Mutex<Vec<String>>>);

#[hot_ui::hot_ui]
fn form(ui: &mut Ui, state: &mut State) {
    ui.log.push("compiled".to_string());
    state.count += 1000;
}

#[hot_ui::hot_ui]
fn panel(_ctx: &Shared, open: &mut bool) {
    *open = false;
}

#[hot_ui::hot_ui]
fn counter(n: &mut i64, text: &mut String) -> i64 {
    *n += 1000;
    text.push_str(" compiled");
    *n
}

const TYPES: &str = r#"
#[derive(Clone, Debug, Default)]
pub struct Item { pub on: bool, pub name: String }
#[derive(Clone, Debug, Default)]
pub struct State { pub on: bool, pub name: String, pub count: i64, pub items: Vec<Item> }
"#;

const FORM: &str = r#"
#[hot_ui::hot_ui]
fn form(ui: &mut Ui, state: &mut State) {
    state.count += 1;
    state.items.push(Item { on: true, name: "z".to_string() });
    ui.checkbox(&mut state.on, "on");
    ui.group(|ui| {
        ui.text(&mut state.name);
    });
}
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

fn state() -> State {
    State {
        on: false,
        name: "a".to_string(),
        count: 0,
        items: vec![Item {
            on: false,
            name: "x".to_string(),
        }],
    }
}

fn diagnostics() -> Vec<String> {
    hot_ui::all_diagnostics()
        .iter()
        .map(|d| d.message.clone())
        .collect()
}

#[test]
fn a_mut_parameter_gets_the_final_value_of_the_run() {
    let _g = setup();
    reload(FORM);
    let mut ui = Ui::default();
    let mut s = state();
    form(&mut ui, &mut s);
    assert_eq!(
        s,
        State {
            on: true,
            name: "a+".to_string(),
            count: 1,
            items: vec![
                Item {
                    on: false,
                    name: "x".to_string()
                },
                Item {
                    on: true,
                    name: "z".to_string()
                }
            ],
        }
    );
    assert_eq!(ui.log, ["checkbox on"]);
    // Each run starts from the Rust value as it is now.
    form(&mut ui, &mut s);
    assert_eq!(
        (s.on, s.name.as_str(), s.count, s.items.len()),
        (false, "a++", 2, 3)
    );
    assert_eq!(diagnostics(), Vec::<String>::new());
}

#[test]
fn a_mut_bool_beside_a_shared_handle_and_mut_primitives_are_copied_out() {
    let _g = setup();
    reload(
        r#"
#[hot_ui::hot_ui]
fn panel(_ctx: &Shared, open: &mut bool) {
    *open = !*open;
}
#[hot_ui::hot_ui]
fn counter(n: &mut i64, text: &mut String) -> i64 {
    bump(&mut *n);
    *n += 1;
    text.push_str(" hot");
    *n * 10
}
"#,
    );
    let ctx = Shared::default();
    let mut open = false;
    panel(&ctx, &mut open);
    assert!(open);
    panel(&ctx, &mut open);
    assert!(!open);

    let mut n = 5;
    let mut text = "hi".to_string();
    assert_eq!(counter(&mut n, &mut text), 70);
    assert_eq!((n, text.as_str()), (7, "hi hot"));
    assert_eq!(diagnostics(), Vec::<String>::new());
}

#[test]
fn a_failed_run_writes_nothing_back_and_the_fallback_writes_its_own() {
    let _g = setup();
    let failing = r#"
#[hot_ui::hot_ui]
fn form(ui: &mut Ui, state: &mut State) {
    state.count += 100;
    ui.checkbox(&mut state.on, "on");
    let none: Vec<i64> = Vec::new();
    state.count += none[3];
}
"#;
    // No version ran cleanly: the compiled body runs on the untouched value.
    reload(failing);
    let mut ui = Ui::default();
    let mut s = state();
    form(&mut ui, &mut s);
    assert_eq!(
        s,
        State {
            count: 1000,
            ..state()
        }
    );
    assert_eq!(ui.log, ["checkbox on", "compiled"]);
    assert_eq!(diagnostics().len(), 1);

    // A version that ran cleanly runs in place of the failing one, from the untouched value.
    reload(FORM);
    let mut s = state();
    form(&mut ui, &mut s);
    assert_eq!(s.count, 1);
    reload(failing);
    let mut s = state();
    form(&mut ui, &mut s);
    assert_eq!(
        (s.count, s.on, s.name.as_str(), s.items.len()),
        (1, true, "a+", 2)
    );
}

#[test]
fn a_value_that_does_not_convert_back_falls_back_with_a_diagnostic() {
    let _g = setup();
    reload(
        r#"
#[hot_ui::hot_ui]
fn form(ui: &mut Ui, state: &mut State) {
    ui.label("hot");
    state.items = vec![1, 2];
}
#[hot_ui::hot_ui]
fn counter(n: &mut i64, text: &mut String) -> i64 {
    *n += 1;
    *text = 3;
    0
}
"#,
    );
    let mut ui = Ui::default();
    let mut s = state();
    form(&mut ui, &mut s);
    assert_eq!(
        s,
        State {
            count: 1000,
            ..state()
        }
    );
    assert_eq!(ui.log, ["hot", "compiled"]);

    let (mut n, mut text) = (1, "t".to_string());
    assert_eq!(counter(&mut n, &mut text), 1001);
    assert_eq!((n, text.as_str()), (1001, "t compiled"));

    let diags = diagnostics();
    assert_eq!(diags.len(), 2, "{diags:?}");
    assert!(
        diags.iter().any(|d| {
            d.starts_with(
            "`form` left a value in `state` that does not convert back to `param_copy_out::State`: \
             `state.items[0]` is a value of type `integer` where it was a value of struct `Item`"
        )
        }),
        "{diags:?}"
    );
    assert!(
        diags.iter().any(|d| d
            .contains("`text` is a value of type `integer` where it was a value of type `string`")),
        "{diags:?}"
    );
}

mod common;

/// A function returning `impl Trait` keeps the element-only dispatch, and copies out too.
#[hot_ui::hot_ui]
fn tally(n: &mut i64) -> impl std::any::Any {
    *n += 1000;
    String::from("compiled")
}

#[test]
fn the_impl_trait_path_copies_out_too() {
    let _g = setup();
    hot_ui::register_pure_runner(common::Data::new);
    reload("#[hot_ui::hot_ui]\nfn tally(n: &mut i64) -> impl std::any::Any {\n    *n += 1;\n    \"hot\"\n}\n");
    let mut n = 1;
    let out = tally(&mut n);
    assert_eq!(
        (&out as &dyn std::any::Any)
            .downcast_ref::<String>()
            .map(String::as_str),
        Some("Some(\"hot\")")
    );
    assert_eq!(n, 2);
}

/// A type with `HotValue` but no conversion back (`from_hot` left at its default).
#[derive(Clone, Debug, PartialEq)]
pub struct Locked {
    pub n: i64,
}

impl HotValue for Locked {
    fn to_hot(&self) -> hot_ui::HotVal {
        hot_ui::HotVal::new_struct("Locked", vec![("n".into(), hot_ui::HotVal::Int(self.n))])
    }
}

#[hot_ui::hot_ui]
fn locked(ui: &mut Ui, state: &mut Locked) {
    ui.log.push("compiled".to_string());
    state.n += 1000;
}

#[test]
fn a_type_that_never_converts_back_falls_back_with_one_diagnostic_per_version() {
    let _g = setup();
    reload(
        "pub struct Locked { pub n: i64 }\n#[hot_ui::hot_ui]\nfn locked(ui: &mut Ui, state: &mut Locked) {\n    ui.label(\"hot\");\n    state.n += 1;\n}\n",
    );
    let mut ui = Ui::default();
    let mut s = Locked { n: 0 };
    for _ in 0..3 {
        locked(&mut ui, &mut s);
    }
    assert_eq!(s.n, 3000);
    assert_eq!(
        ui.log,
        ["hot", "compiled", "hot", "compiled", "hot", "compiled"]
    );
    let diags = diagnostics();
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert!(
        diags[0].contains("has no conversion back from an interpreted value")
            && diags[0].contains("Locked"),
        "{diags:?}"
    );
}
