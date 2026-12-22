//! Review 3: values compiled egui accepts and handles that the bridge refuses, so a view that
//! works compiled fails interpreted.

#![cfg(feature = "vm")]

mod common;

use common::{Step, assert_same_frames, drive};
use egui_demo::{EguiBackend, hot_egui};
use hot_ui::{HotEngine, HotPlace, HotVal, RtVal};

/// Defines `mod $name { .. }` from the items, and `$name::SRC`, their text.
macro_rules! guest {
    ($name:ident { $($item:tt)* }) => {
        mod $name {
            $($item)*
            pub const SRC: &str = stringify!($($item)*);
        }
    };
}

/// Runs `view` compiled and interpreted over an `i64` place for a few frames and asserts
/// equal frames (an interpreted run that fails is a panic with its diagnostic).
fn parity(src: &str, compiled: impl FnMut(&mut egui::Ui, &mut i64)) {
    parity_over(src, 0_i64, HotVal::Int(0), compiled);
}

/// [`parity`] over a place of any type: `rust` compiled, `place` interpreted.
fn parity_over<S>(
    src: &str,
    mut rust: S,
    place: HotVal,
    mut compiled: impl FnMut(&mut egui::Ui, &mut S),
) {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module("hot_egui", hot_egui::HOT_EGUI_ENGINE_MODULE)
        .expect("the hot_egui module");
    engine.upsert_module("m", src).expect("the view compiles");
    let backend = EguiBackend::current();
    let steps = [Step::Idle, Step::Idle];
    let (a, _) = drive(&steps, |ui| compiled(ui, &mut rust));
    let place = HotPlace::new(place);
    let (b, _) = drive(&steps, |ui| {
        backend
            .run_view_with(&engine, "m", "view", ui, vec![RtVal::MutRef(place.clone())])
            .unwrap_or_else(|d| panic!("interpreted: {}", d.one_line()))
    });
    assert_same_frames("view", &a, &b);
}

guest!(opacity {
    pub fn view(ui: &mut egui::Ui, n: &mut i64) {
        // egui clamps an opacity to 0..=1 (and ignores a non-finite one).
        ui.set_opacity(1.5);
        ui.label(format!("n {n}"));
        ui.scope(|ui| {
            ui.multiply_opacity(2.0);
            ui.label("inner");
        });
    }
});

#[test]
#[ignore = "review3: set_opacity/multiply_opacity above 1.0 are refused; egui clamps them"]
fn review3_opacity_above_one_is_clamped_by_egui_not_refused() {
    parity(opacity::SRC, opacity::view);
}

guest!(brighten {
    pub fn view(ui: &mut egui::Ui, n: &mut i64) {
        // egui asserts only `0.0 <= factor` and finite: a factor above 1 brightens.
        let c = egui::Color32::from_gray(100).gamma_multiply(1.5);
        let d = egui::Color32::from_gray(100).linear_multiply(2.0);
        ui.colored_label(c, format!("n {n}"));
        ui.colored_label(d, "d");
    }
});

#[test]
#[ignore = "review3: gamma_multiply/linear_multiply above 1.0 are refused; egui accepts any finite factor >= 0"]
fn review3_colour_multiply_above_one_is_accepted_by_egui() {
    parity(brighten::SRC, brighten::view);
}

guest!(frame_opacity {
    pub fn view(ui: &mut egui::Ui, n: &mut i64) {
        egui::Frame::new()
            .fill(egui::Color32::from_gray(100))
            .multiply_with_opacity(1.5)
            .show(ui, |ui| {
                ui.label(format!("n {n}"));
            });
    }
});

#[test]
#[ignore = "review3: Frame::multiply_with_opacity above 1.0 is refused; egui accepts it (gamma_multiply)"]
fn review3_frame_opacity_above_one_is_accepted_by_egui() {
    parity(frame_opacity::SRC, frame_opacity::view);
}

guest!(grid_negative {
    pub fn view(ui: &mut egui::Ui, n: &mut i64) {
        egui::Grid::new("g").spacing([4.0, -2.0]).show(ui, |ui| {
            ui.label(format!("n {n}"));
            ui.end_row();
            ui.label("b");
        });
    }
});

#[test]
#[ignore = "review3: a negative Grid spacing is refused; egui turns it into a negative cell margin"]
fn review3_grid_negative_spacing_is_accepted_by_egui() {
    parity(grid_negative::SRC, grid_negative::view);
}

guest!(lerp_out {
    pub fn view(ui: &mut egui::Ui, n: &mut i64) {
        let c = egui::Color32::from_gray(100).lerp_to_gamma(egui::Color32::WHITE, 1.25);
        ui.colored_label(c, format!("n {n}"));
    }
});

#[test]
#[ignore = "review3: lerp_to_gamma with t outside 0..=1 is refused; egui extrapolates and saturates"]
fn review3_lerp_to_gamma_past_one_is_accepted_by_egui() {
    parity(lerp_out::SRC, lerp_out::view);
}

guest!(log_slider {
    pub fn view(ui: &mut egui::Ui, v: &mut f64) {
        // egui's logarithmic slider maps an infinite upper end (see `largest_finite`).
        ui.add(egui::Slider::new(v, 0.0..=f64::INFINITY).logarithmic(true));
    }
});

#[test]
#[ignore = "review3: Slider::new with an infinite end is refused; egui's logarithmic slider supports it"]
fn review3_logarithmic_slider_to_infinity_is_accepted_by_egui() {
    parity_over(
        log_slider::SRC,
        10.0_f64,
        HotVal::Float(10.0),
        log_slider::view,
    );
}
