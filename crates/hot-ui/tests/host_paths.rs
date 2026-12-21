//! Backend paths reached through `use`: a name imported from a host crate reaches the backend's
//! own paths (`UiBackend::path_value`, `UiBackend::call_fn`), as it reaches `HostTable` items.

#![cfg(feature = "vm")]

mod imm;
use imm::*;

use hot_ui::{EvalLimits, HotDiagnostic, HotEngine, HotVal, RtVal};

fn run(src: &str) -> Result<HotVal, HotDiagnostic> {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("m", src).expect("upserts");
    let mut ui = Ui::default();
    e.call(
        &Imm::new(),
        "m",
        "f",
        vec![RtVal::Window],
        None,
        Some(&mut ui),
        &mut (),
    )
    .map(|v| v.into_hot().unwrap_or(HotVal::Unit))
}

#[test]
fn imported_backend_consts_and_functions() {
    let out = run(r#"
use kit::Color;
use kit::Color as C;
use kit::scale;
use kit::scale as twice;
use kit::Knob as K;
pub fn f(ui: &mut Ui) -> String {
    let mut v = 1.0;
    ui.add(K::new(&mut v).step(0.5));
    format!("{} {} {} {} {} {}", Color::RED, C::RED, kit::Color::RED, scale(2.0), twice(3.0), v)
}
"#)
    .expect("runs");
    assert_eq!(out, HotVal::str("red red red 4 6 1.5"));
}

#[test]
fn an_unknown_imported_name_gets_a_near_miss_not_an_upsert_hint() {
    let d = run(r#"
use kit::scal;
pub fn f(ui: &mut Ui) -> f64 { scal(2.0) }
"#)
    .unwrap_err();
    let hint = d.hint.clone().unwrap_or_default();
    assert!(!hint.contains("upsert"), "{d:?}");
    assert!(hint.contains("kit::scale"), "{d:?}");

    let d = run(r#"pub fn f(ui: &mut Ui) -> f64 { kit::scal(2.0) }"#).unwrap_err();
    let hint = d.hint.clone().unwrap_or_default();
    assert!(hint.contains("kit::scale"), "{d:?}");

    // A near miss is found whether or not the crate is written.
    let d = run(r#"pub fn f(ui: &mut Ui) { let _ = Knob::neww(); }"#).unwrap_err();
    assert!(
        d.hint.unwrap_or_default().contains("Knob::new"),
        "{}",
        d.message
    );
    let d = run(r#"pub fn f(ui: &mut Ui) -> f64 { other::kit::scal(2.0) }"#).unwrap_err();
    assert!(
        d.hint.unwrap_or_default().contains("kit::scale"),
        "{}",
        d.message
    );
}

#[test]
fn a_module_that_is_not_loaded_still_says_so() {
    let d = run(r#"
use orders::make;
pub fn f(ui: &mut Ui) -> i64 { make() }
"#)
    .unwrap_err();
    assert!(
        d.hint.unwrap_or_default().contains("upsert"),
        "{}",
        d.message
    );
}

#[test]
fn an_unknown_window_method_names_the_window_type_and_its_own_methods() {
    let d = run(r#"pub fn f(ui: &mut Ui) { ui.columns(2); }"#).unwrap_err();
    assert_eq!(d.message, "unknown method `.columns()` on Ui");
    assert_eq!(d.hint, None);
    let d = run(r#"pub fn f(ui: &mut Ui) { ui.labl("x"); }"#).unwrap_err();
    assert_eq!(d.hint.as_deref(), Some("Did you mean '.label()'?"));
}

#[test]
fn opaque_values_print_with_their_own_debug_and_display() {
    let out = run(r#"
pub fn f(ui: &mut Ui) -> String {
    let v = vec2(1.0, 2.5);
    let s = size(3.0, 4.0);
    format!("{:?} {} {:?} {:?} {} {:?}", v, v, vec![v, v], s, s, blob())
}
"#)
    .expect("runs");
    let out = out.as_str().unwrap_or_default().to_string();
    assert!(
        out.starts_with("[1.0 2.5] [1.0 2.5] [[1.0 2.5], [1.0 2.5]] Size(3.0, 4.0) 3x4 <"),
        "{out}"
    );
    assert!(out.ends_with("::imm::V2>"), "{out}");
}
