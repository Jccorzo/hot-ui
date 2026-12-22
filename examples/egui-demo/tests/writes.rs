//! A writing widget writes the guest's place exactly when egui changed the value: never for
//! a disabled widget, an invisible one, one clipped out of a scroll area, or one in the body
//! of a collapsed header that did not run, and never for a click that changes nothing.
//! Compiled and interpreted run the same frames.
//!
//! A write is seen even when it would store the same number: the places hold numbers whose
//! trip through the widget's type is not exact (`0.1` as an `f64` place, edited as `f32`), so a
//! write the bridge should not have made changes the place.

#![cfg(feature = "vm")]

mod common;

use common::{Step, assert_same_frames, drive};
use egui::{pos2, vec2};
use egui_demo::{EguiBackend, hot_egui};
use hot_ui::{HotEngine, HotPlace, HotVal, HotValue, RtVal};

/// What the place must hold after a colour edit: untouched while egui left the colour as it
/// was, else what egui wrote (egui's colour button writes the colour back through HSVA on a
/// click, changing its last bits, even disabled; compiled code sees the same).
fn expected_rgb(rust: [f32; 3]) -> HotVal {
    if rust == RGB {
        inexact_rgb()
    } else {
        rust.to_hot()
    }
}

/// Defines `mod $name { .. }` from the items, and `$name::SRC`, their text.
macro_rules! guest {
    ($name:ident { $($item:tt)* }) => {
        mod $name {
            $($item)*
            pub const SRC: &str = stringify!($($item)*);
        }
    };
}

/// Runs `view` compiled over `state` and interpreted over a place holding `place` through
/// `steps`; asserts equal frames; returns the compiled state and the place's final value.
fn parity<S>(
    src: &str,
    steps: &[Step],
    state: S,
    place: HotVal,
    mut compiled: impl FnMut(&mut egui::Ui, &mut S),
) -> (S, HotVal) {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module("hot_egui", hot_egui::HOT_EGUI_ENGINE_MODULE)
        .expect("the hot_egui module");
    engine.upsert_module("m", src).expect("the view compiles");
    let backend = EguiBackend::current();
    let mut rust = state;
    let (a, _) = drive(steps, |ui| compiled(ui, &mut rust));
    let place = HotPlace::new(place);
    let (b, _) = drive(steps, |ui| {
        backend
            .run_view_with(&engine, "m", "view", ui, vec![RtVal::MutRef(place.clone())])
            .unwrap_or_else(|d| panic!("{}", d.one_line()))
    });
    assert_same_frames("view", &a, &b);
    assert!(engine.take_callback_errors().is_empty());
    (rust, place.get())
}

/// `[0.1, 0.2, 0.3]` as `f64`s: not `f32` numbers, so a write through `[f32; 3]` changes them.
fn inexact_rgb() -> HotVal {
    HotVal::list(vec![
        HotVal::Float(0.1),
        HotVal::Float(0.2),
        HotVal::Float(0.3),
    ])
}

const RGB: [f32; 3] = [0.1, 0.2, 0.3];

/// Clicks the colour button right of the label `c`.
fn click_colour_button() -> Vec<Step> {
    vec![Step::Idle, Step::ClickRightOf("c", "c", 20.0), Step::Idle]
}

guest!(colour {
    pub fn view(ui: &mut egui::Ui, rgb: &mut [f32; 3]) {
        ui.horizontal(|ui| {
            ui.label("c");
            ui.color_edit_button_rgb(&mut *rgb);
        });
    }
});

/// Opening the colour popup: the place is written exactly when the compiled colour changed.
#[test]
fn a_click_that_changes_nothing_writes_nothing() {
    let (rust, place) = parity(
        colour::SRC,
        &click_colour_button(),
        RGB,
        inexact_rgb(),
        colour::view,
    );
    assert_eq!(place, expected_rgb(rust), "compiled {rust:?}");
}

guest!(colour_disabled {
    pub fn view(ui: &mut egui::Ui, rgb: &mut [f32; 3]) {
        ui.add_enabled_ui(false, |ui| {
            ui.horizontal(|ui| {
                ui.label("c");
                ui.color_edit_button_rgb(&mut *rgb);
            });
        });
    }
});

#[test]
fn a_widget_inside_a_disabled_ui_writes_nothing() {
    let (rust, place) = parity(
        colour_disabled::SRC,
        &click_colour_button(),
        RGB,
        inexact_rgb(),
        colour_disabled::view,
    );
    assert_eq!(place, expected_rgb(rust), "compiled {rust:?}");
}

guest!(drag_disabled {
    pub fn view(ui: &mut egui::Ui, v: &mut f64) {
        ui.add_enabled(false, egui::DragValue::new(v));
        ui.add_enabled(false, egui::Slider::new(v, 0.0..=1.0));
    }
});

/// A disabled `DragValue` and `Slider` dragged: the value stays, bit for bit.
#[test]
fn disabled_widgets_dragged_write_nothing() {
    let steps = [
        Step::Idle,
        Step::DragFromText("0.1", vec2(5.0, 0.0), vec2(60.0, 0.0)),
        Step::Idle,
    ];
    let (rust, place) = parity(
        drag_disabled::SRC,
        &steps,
        0.1_f64,
        HotVal::Float(0.1),
        drag_disabled::view,
    );
    assert_eq!(rust, 0.1);
    assert_eq!(place, HotVal::Float(0.1));
}

guest!(drag_enabled {
    pub fn view(ui: &mut egui::Ui, v: &mut f64) {
        ui.add(egui::DragValue::new(v));
    }
});

/// The same drag on an enabled `DragValue` does change it: the steps reach the widget.
#[test]
fn the_same_drag_on_an_enabled_widget_writes() {
    let steps = [
        Step::Idle,
        Step::DragFromText("0.1", vec2(5.0, 0.0), vec2(60.0, 0.0)),
        Step::Idle,
    ];
    let (rust, place) = parity(
        drag_enabled::SRC,
        &steps,
        0.1_f64,
        HotVal::Float(0.1),
        drag_enabled::view,
    );
    assert!(rust > 0.1, "{rust}");
    assert_eq!(place, HotVal::Float(rust));
}

guest!(slider_out_of_range {
    pub fn view(ui: &mut egui::Ui, n: &mut i64) {
        ui.add_enabled(false, egui::Slider::new(n, 0..=10));
    }
});

/// An integer place beyond the slider's range: the place holds what the compiled value holds
/// (egui clamps it to the range whether or not the slider is enabled, or leaves it).
#[test]
fn an_integer_beyond_the_range_of_a_disabled_slider() {
    let (rust, place) = parity(
        slider_out_of_range::SRC,
        &[Step::Idle, Step::Idle],
        50_i64,
        HotVal::Int(50),
        slider_out_of_range::view,
    );
    assert_eq!(place, HotVal::Int(rust));
}

guest!(checkbox_visibility {
    pub fn view(ui: &mut egui::Ui, on: &mut bool) {
        ui.label("top");
        ui.add_visible(false, egui::Checkbox::new(on, "hidden"));
    }
});

guest!(checkbox_visible {
    pub fn view(ui: &mut egui::Ui, on: &mut bool) {
        ui.label("top");
        ui.add_visible(true, egui::Checkbox::new(on, "hidden"));
    }
});

/// Where the checkbox below the label `top` sits.
fn click_below_top() -> Vec<Step> {
    vec![Step::Idle, Step::ClickAt(pos2(16.0, 34.0)), Step::Idle]
}

/// The visible checkbox is where the click lands (so the invisible test means something).
#[test]
fn a_visible_checkbox_is_where_the_click_lands() {
    let (rust, place) = parity(
        checkbox_visible::SRC,
        &click_below_top(),
        false,
        HotVal::Bool(false),
        checkbox_visible::view,
    );
    assert!(rust, "the click missed the checkbox");
    assert_eq!(place, HotVal::Bool(true));
}

#[test]
fn an_invisible_checkbox_clicked_writes_nothing() {
    let (rust, place) = parity(
        checkbox_visibility::SRC,
        &click_below_top(),
        false,
        HotVal::Bool(false),
        checkbox_visibility::view,
    );
    assert!(!rust);
    assert_eq!(place, HotVal::Bool(false));
}

guest!(clipped {
    pub fn view(ui: &mut egui::Ui, rgb: &mut [f32; 3]) {
        egui::ScrollArea::vertical().max_height(40.0).show(ui, |ui| {
            for i in 0..30 {
                ui.label(format!("row {i}"));
            }
            ui.horizontal(|ui| {
                ui.label("c");
                ui.color_edit_button_rgb(&mut *rgb);
            });
        });
        ui.label("below");
    }
});

/// A widget clipped out of a scroll area (it is laid out, below the visible rows) and a click
/// where it would be: nothing is written.
///
/// The views capture the `&mut` parameter in a closure and hand it on as `&mut *rgb`; handed
/// on bare inside the closure it is a copy (see `a_mut_parameter_captured_and_handed_on_bare`).
#[test]
fn a_widget_clipped_out_of_a_scroll_area_writes_nothing() {
    let steps = [Step::Idle, Step::ClickAt(pos2(30.0, 560.0)), Step::Idle];
    let (rust, place) = parity(clipped::SRC, &steps, RGB, inexact_rgb(), clipped::view);
    assert_eq!(place, expected_rgb(rust), "compiled {rust:?}");
}

guest!(collapsed {
    pub fn view(ui: &mut egui::Ui, text: &mut String) {
        ui.collapsing("more", |ui| {
            ui.text_edit_singleline(&mut *text);
        });
    }
});

/// The body of a collapsed header does not run: typing goes nowhere, the place is not read
/// or written.
#[test]
fn a_collapsed_header_body_does_not_write() {
    let steps = [Step::Idle, Step::Type("abc"), Step::Idle];
    let (rust, place) = parity(
        collapsed::SRC,
        &steps,
        "x".to_string(),
        HotVal::str("x"),
        collapsed::view,
    );
    assert_eq!(rust, "x");
    assert_eq!(place, HotVal::str("x"));
}

/// Opened, the same header's text edit takes the typing (the steps reach it).
#[test]
fn an_open_header_body_writes() {
    let steps = [
        Step::Idle,
        Step::ClickText("more"),
        Step::ClickText("x"),
        Step::Type("abc"),
        Step::Idle,
    ];
    let (rust, place) = parity(
        collapsed::SRC,
        &steps,
        "x".to_string(),
        HotVal::str("x"),
        collapsed::view,
    );
    assert_eq!(rust, "xabc");
    assert_eq!(place, HotVal::str("xabc"));
}

guest!(nan_drag {
    pub fn view(ui: &mut egui::Ui, v: &mut f32) {
        ui.add(egui::DragValue::new(v));
        ui.add(egui::Slider::new(v, 0.0..=1.0));
        ui.drag_angle(v);
    }
});

/// A float place already holding NaN or an infinity, shown in a `DragValue`, a `Slider` and
/// `drag_angle`: frames as compiled, no panic, and the place holds what the compiled value
/// holds.
#[test]
fn a_non_finite_float_place_in_editing_widgets() {
    for v in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, f32::MAX] {
        let steps = [Step::Idle, Step::Idle];
        let (rust, place) = parity(
            nan_drag::SRC,
            &steps,
            v,
            HotVal::Float(f64::from(v)),
            nan_drag::view,
        );
        match place {
            HotVal::Float(p) => assert!(
                p == f64::from(rust) || p.is_nan() && rust.is_nan(),
                "{v}: place {p}, compiled {rust}"
            ),
            other => panic!("{v}: place holds {other:?}"),
        }
    }
}

guest!(captured_bare {
    pub fn view(ui: &mut egui::Ui, text: &mut String) {
        ui.horizontal(|ui| {
            ui.text_edit_singleline(text);
        });
    }
});

/// A `&mut` parameter captured by a closure and handed on bare (Rust reborrows it): the
/// interpreted closure sees a copy of the value, not the place.
#[test]
#[ignore = "engine: a `&mut` parameter captured by a closure loses its place when handed on bare"]
fn a_mut_parameter_captured_and_handed_on_bare() {
    let steps = [
        Step::Idle,
        Step::ClickText("x"),
        Step::Type("abc"),
        Step::Idle,
    ];
    let (rust, place) = parity(
        captured_bare::SRC,
        &steps,
        "x".to_string(),
        HotVal::str("x"),
        captured_bare::view,
    );
    assert_eq!(rust, "xabc");
    assert_eq!(place, HotVal::str("xabc"));
}
