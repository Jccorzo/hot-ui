//! The parameter shapes `#[hot_ui]` must compile for (a test that fails to build here is a
//! regression of the macro), and what a reloaded run copies back for each `&mut` shape: sized
//! types that convert back are copied out; unsized ones (`[T]`, `str`, `dyn Trait`, a `?Sized`
//! generic) are copied in only.

#![cfg(feature = "dev")]

use hot_ui::{HotRegistry, HotValue};

mod common;
use common::*;

static REG_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[hot_ui::hot_ui]
fn fill(ui: &mut Ui, buf: &mut [i64]) -> i64 {
    ui.label("compiled");
    buf.iter().sum()
}

#[hot_ui::hot_ui]
fn shout(ui: &mut Ui, text: &mut str) -> String {
    ui.label("compiled");
    text.to_string()
}

#[hot_ui::hot_ui]
fn show_any(_ui: &mut Ui, value: &mut dyn HotValue) -> String {
    format!("compiled {:?}", value.to_hot())
}

#[hot_ui::hot_ui]
fn show_unsized<T: HotValue + ?Sized>(_ui: &mut Ui, value: &mut T) -> String {
    format!("compiled {:?}", value.to_hot())
}

#[hot_ui::hot_ui]
fn bump_generic<T: HotValue + 'static>(_ui: &mut Ui, value: &mut T) {
    let _ = value;
}

#[hot_ui::hot_ui]
fn containers(
    _ui: &mut Ui,
    list: &mut Vec<i64>,
    maybe: &mut Option<String>,
    pair: &mut (i64, String),
    boxed: &mut Box<i64>,
) {
    list.push(1000);
    *maybe = None;
    pair.0 = 1000;
    **boxed = 1000;
}

/// The GPUI shape: `&mut Window` and `&mut App` (here the fakes), with the same parameters.
#[hot_ui::hot_ui]
fn gpui_shapes(
    buf: &mut [i64],
    text: &mut str,
    list: &mut Vec<i64>,
    pair: &mut (i64, String),
    _window: &mut FakeWindow,
    _cx: &mut FakeCx,
) -> FakeElement {
    list.push(buf.len() as i64);
    pair.0 += 1;
    FakeElement::from(text.to_string())
}

fn setup() -> std::sync::MutexGuard<'static, ()> {
    let guard = REG_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    HotRegistry::global().reset_for_test();
    hot_ui::register_backend_runner(|| ImmBackend::new(true));
    hot_ui::register_backend_runner(FakeBackend::new);
    guard
}

fn reload(views: &str) {
    HotRegistry::reload_file_for_test(env!("CARGO_MANIFEST_DIR"), file!(), views)
        .expect("the views reload");
}

fn diagnostics() -> Vec<String> {
    hot_ui::all_diagnostics()
        .iter()
        .map(|d| d.message.clone())
        .collect()
}

#[test]
fn unsized_mut_parameters_are_copied_in_only() {
    let _g = setup();
    reload(
        r#"
#[hot_ui::hot_ui]
fn fill(ui: &mut Ui, buf: &mut [i64]) -> i64 {
    ui.label("hot");
    buf[0] + buf[1] + 99
}
#[hot_ui::hot_ui]
fn shout(ui: &mut Ui, text: &mut str) -> String {
    ui.label("hot");
    format!("{text}!")
}
#[hot_ui::hot_ui]
fn show_any(_ui: &mut Ui, value: &mut dyn HotValue) -> String {
    format!("hot {value}")
}
#[hot_ui::hot_ui]
fn show_unsized<T: HotValue + ?Sized>(_ui: &mut Ui, value: &mut T) -> String {
    format!("hot {value}")
}
"#,
    );
    let mut ui = Ui::default();
    let mut buf = [1, 2];
    assert_eq!(fill(&mut ui, &mut buf), 102);
    assert_eq!(buf, [1, 2]);

    let mut text = String::from("hey");
    assert_eq!(shout(&mut ui, text.as_mut_str()), "hey!");
    assert_eq!(ui.log, ["label:hot", "label:hot"]);

    let mut n = 3_i64;
    assert_eq!(show_any(&mut ui, &mut n), "hot 3");
    let mut s = String::from("x");
    assert_eq!(show_unsized::<str>(&mut ui, s.as_mut_str()), "hot x");
    assert_eq!(show_unsized::<i64>(&mut ui, &mut n), "hot 3");
    assert_eq!(diagnostics(), Vec::<String>::new());
}

#[test]
fn sized_container_and_generic_mut_parameters_are_copied_out() {
    let _g = setup();
    reload(
        r#"
#[hot_ui::hot_ui]
fn containers(
    _ui: &mut Ui,
    list: &mut Vec<i64>,
    maybe: &mut Option<String>,
    pair: &mut (i64, String),
    boxed: &mut Box<i64>,
) {
    list.push(4);
    *maybe = Some("set".to_string());
    pair.0 += 1;
    pair.1.push_str("!");
    **boxed += 10;
}
#[hot_ui::hot_ui]
fn bump_generic<T: HotValue + 'static>(_ui: &mut Ui, value: &mut T) {
    *value = *value + 1;
}
"#,
    );
    let mut ui = Ui::default();
    let (mut list, mut maybe, mut pair, mut boxed) =
        (vec![1, 2], None, (1, "a".to_string()), Box::new(5));
    containers(&mut ui, &mut list, &mut maybe, &mut pair, &mut boxed);
    assert_eq!(list, [1, 2, 4]);
    assert_eq!(maybe.as_deref(), Some("set"));
    assert_eq!(pair, (2, "a!".to_string()));
    assert_eq!(*boxed, 15);

    let mut n = 41_i64;
    bump_generic(&mut ui, &mut n);
    assert_eq!(n, 42);
    assert_eq!(diagnostics(), Vec::<String>::new());
}

#[test]
fn the_gpui_shape_takes_the_same_parameters() {
    let _g = setup();
    reload(
        r#"
#[hot_ui::hot_ui]
fn gpui_shapes(
    buf: &mut [i64],
    text: &mut str,
    list: &mut Vec<i64>,
    pair: &mut (i64, String),
    _window: &mut FakeWindow,
    _cx: &mut FakeCx,
) -> FakeElement {
    list.push(buf[0] * 10);
    pair.0 += 100;
    div().child(format!("hot {text}")).into_any_element()
}
"#,
    );
    let mut buf = [7, 8];
    let mut text = String::from("t");
    let (mut list, mut pair) = (vec![], (0, String::new()));
    let el = gpui_shapes(
        &mut buf,
        text.as_mut_str(),
        &mut list,
        &mut pair,
        &mut FakeWindow::default(),
        &mut FakeCx::default(),
    );
    assert_eq!(el.summary, "div(hot t)");
    assert_eq!((list, pair.0), (vec![70], 100));
    assert_eq!(diagnostics(), Vec::<String>::new());
}
