//! What compiled egui accepts the bridge accepts, with the same result: for every method
//! whose argument the bridge validates, unusual but legitimate values (negative, zero, small
//! fractions, above 1, 1e6, up to the layout guard's step of 2^26 points, infinities where
//! egui takes them and the guard does not refuse them) run compiled and interpreted, and both
//! succeed and draw the same frames. The other half of `tests/sweep.rs`, which
//! checks that what egui panics on is refused.
//!
//! [`REGISTRY`] names the parity case of each validated method; `every_validated_method_has_a_parity_case`
//! scans the bridge's templates for the validating readers, so a method that starts validating
//! without a case here fails it.

#![cfg(feature = "vm")]
// The guests count with a plain counter: the parity is about the numbers, not iterator
// adapters.
#![allow(clippy::explicit_counter_loop)]

mod common;

use common::{Step, assert_same_frames, drive};
use egui_demo::{EguiBackend, hot_egui};
use hot_ui::HotEngine;

/// Defines `mod $name { .. }` from the items, and `$name::SRC`, their text.
macro_rules! guest {
    ($name:ident { $($item:tt)* }) => {
        mod $name {
            $($item)*
            pub const SRC: &str = stringify!($($item)*);
        }
    };
}

/// Runs `view` compiled and interpreted for a few frames; both must succeed and draw the same.
fn parity(src: &str, mut compiled: impl FnMut(&mut egui::Ui)) {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module("hot_egui", hot_egui::HOT_EGUI_ENGINE_MODULE)
        .expect("the hot_egui module");
    engine.upsert_module("m", src).expect("the view compiles");
    let backend = EguiBackend::current();
    let steps = [Step::Idle, Step::Idle];
    let (a, _) = drive(&steps, |ui| compiled(ui));
    let (b, _) = drive(&steps, |ui| {
        backend
            .run_view(&engine, "m", "view", ui, vec![])
            .unwrap_or_else(|d| panic!("interpreted: {}", d.one_line()))
    });
    assert_same_frames("view", &a, &b);
}

guest!(ui_space {
    pub fn view(ui: &mut egui::Ui) {
        // Up to the layout guard's step, 2^26 points, either way.
        for x in [-3.0, -0.25, 0.0, 0.25, 1.5, 1.0e6, -1.0e6, 6.0e7, -6.0e7] {
            ui.scope(|ui| {
                ui.add_space(x);
                ui.label("after add_space");
            });
        }
        ui.horizontal(|ui| {
            ui.add_space(-3.0);
            ui.label("h");
            ui.add_space(1.0e6);
            ui.label("h2");
        });
        for x in [0.0, 0.25, 1.5, 1.0e6, 6.0e7] {
            ui.add_sized([x, x], egui::Button::new("sized"));
            ui.allocate_space(egui::vec2(x, 0.25));
            ui.allocate_exact_size(egui::vec2(0.25, x), egui::Sense::click());
            ui.allocate_response(egui::vec2(x, x), egui::Sense::hover());
        }
        for x in [-3.0, 0.0, 1.5, 1.0e6, 6.0e7] {
            ui.horizontal(|ui| {
                ui.set_row_height(x);
                ui.label("row");
            });
        }
    }
});

#[test]
fn ui_space_and_allocation() {
    parity(ui_space::SRC, ui_space::view);
}

guest!(ui_sizes {
    pub fn view(ui: &mut egui::Ui) {
        for x in [0.0, 0.25, 1.5, 1.0e6, 6.0e7] {
            ui.scope(|ui| {
                ui.set_min_width(x);
                ui.set_min_height(x);
                ui.label("min");
            });
            ui.scope(|ui| {
                ui.set_width(x);
                ui.set_height(x);
                ui.label("exact");
            });
            ui.scope(|ui| {
                ui.set_min_size(egui::vec2(x, 0.25));
                ui.set_max_size(egui::vec2(x, x));
                ui.label("sizes");
            });
        }
        // ("No limit", `f32::INFINITY` or past 2^26, reaches egui as a large finite maximum,
        // which a text's shape records: `tests/maxima.rs` compares what is on screen.)
        for x in [0.0, 0.25, 1.5, 1.0e6, 6.0e7] {
            ui.scope(|ui| {
                ui.set_max_width(x);
                ui.set_max_height(x);
                ui.label("max");
                let _ = ui.button("b");
            });
        }
        egui::ScrollArea::horizontal().id_salt("aw").show(ui, |ui| {
            let w = ui.available_width();
            ui.set_max_width(w);
            ui.label("as wide as the scroll area lets it");
        });
    }
});

#[test]
fn ui_sizes() {
    parity(ui_sizes::SRC, ui_sizes::view);
}

guest!(frames {
    pub fn view(ui: &mut egui::Ui) {
        for x in [-3.0, -0.25, 0.0, 0.25, 1.5, 1.0e6] {
            egui::Frame::new()
                .stroke(egui::Stroke::new(x, egui::Color32::RED))
                .show(ui, |ui| {
                    ui.label("stroke");
                });
        }
        for x in [0.0, 0.25, 1.0, 1.5, 1.0e6] {
            egui::Frame::group(ui.style())
                .fill(egui::Color32::from_gray(90))
                .multiply_with_opacity(x)
                .show(ui, |ui| {
                    ui.label("opacity");
                });
        }
    }
});

#[test]
fn frame_stroke_and_opacity() {
    parity(frames::SRC, frames::view);
}

guest!(scroll_offsets {
    pub fn view(ui: &mut egui::Ui) {
        let mut i = 0;
        for x in [-3.0, -0.25, 0.0, 0.25, 1.5, 1.0e6, 2.6e8, -2.6e8] {
            egui::ScrollArea::vertical()
                .id_salt(format!("v{i}"))
                .max_height(30.0)
                .vertical_scroll_offset(x)
                .show(ui, |ui| {
                    for r in 0..4 {
                        ui.label(format!("row {r}"));
                    }
                });
            egui::ScrollArea::horizontal()
                .id_salt(format!("h{i}"))
                .max_width(30.0)
                .horizontal_scroll_offset(x)
                .show(ui, |ui| {
                    ui.label("a wide row of text");
                });
            i += 1;
        }
        // On an axis that does not scroll it moves the content: up to the layout guard's range.
        for x in [-1.0e6, -3.0, 0.0, 0.25, 1.0e6, 2.6e8, -2.6e8] {
            egui::ScrollArea::horizontal()
                .id_salt(format!("off{i}"))
                .vertical_scroll_offset(x)
                .show(ui, |ui| {
                    ui.label("off axis");
                });
            egui::ScrollArea::vertical()
                .id_salt(format!("offh{i}"))
                .hscroll(false)
                .horizontal_scroll_offset(x)
                .show(ui, |ui| {
                    ui.label("off axis h");
                });
            i += 1;
        }
    }
});

#[test]
fn scroll_offsets() {
    parity(scroll_offsets::SRC, scroll_offsets::view);
}

guest!(scroll_max {
    pub fn view(ui: &mut egui::Ui) {
        let mut i = 0;
        for x in [-3.0, -0.25, 0.0, 0.25, 1.5, 1.0e6, f32::INFINITY] {
            egui::ScrollArea::neither()
                .id_salt(format!("n{i}"))
                .max_width(x)
                .max_height(x)
                .show(ui, |ui| {
                    ui.label("neither");
                });
            egui::ScrollArea::both()
                .id_salt(format!("b{i}"))
                .max_width(x)
                .max_height(x)
                .show(ui, |ui| {
                    ui.label("both");
                });
            i += 1;
        }
        // -inf: fine on an axis that scrolls, and on the main axis of a forward layout.
        egui::ScrollArea::horizontal()
            .id_salt("hinf")
            .max_width(f32::NEG_INFINITY)
            .show(ui, |ui| {
                ui.label("h -inf");
            });
        egui::ScrollArea::vertical()
            .id_salt("vinf")
            .max_height(f32::NEG_INFINITY)
            .show(ui, |ui| {
                ui.label("v -inf");
            });
        ui.horizontal(|ui| {
            egui::ScrollArea::neither()
                .id_salt("ninf")
                .max_width(f32::NEG_INFINITY)
                .show(ui, |ui| {
                    ui.label("main axis -inf");
                });
        });
    }
});

#[test]
fn scroll_max_sizes() {
    parity(scroll_max::SRC, scroll_max::view);
}

guest!(grids {
    pub fn view(ui: &mut egui::Ui) {
        let mut i = 0;
        for x in [-3.0, -0.25, 0.0, 0.25, 1.5, 1.0e6, -1.0e6, 6.0e7] {
            egui::Grid::new(format!("g{i}"))
                .min_col_width(x)
                .min_row_height(x)
                .spacing([x, -2.0])
                .show(ui, |ui| {
                    ui.label("a");
                    ui.label("b");
                    ui.end_row();
                    ui.label("c");
                });
            i += 1;
        }
        for r in [0, 1, 7, 1000] {
            egui::Grid::new(format!("s{r}")).striped(true).start_row(r).show(ui, |ui| {
                ui.label("row");
                ui.end_row();
                ui.label("next");
            });
        }
        // (A grid in a right-to-left layout is refused: egui stretches it to minus infinity.)
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
            egui::Grid::new("ltr").min_col_width(1.0e6).show(ui, |ui| {
                ui.label("ltr");
            });
        });

    }
});

#[test]
fn grid_sizes() {
    parity(grids::SRC, grids::view);
}

guest!(sliders {
    pub fn view(ui: &mut egui::Ui) {
        let mut a = 0.5;
        ui.add(egui::Slider::new(&mut a, 0.0..=1.0));
        let mut b = 2.0;
        ui.add(egui::Slider::new(&mut b, 10.0..=-5.0));
        let mut c = 3.0;
        ui.add(egui::Slider::new(&mut c, 0.0..=f64::INFINITY).logarithmic(true));
        let mut d = 3.0;
        ui.add(egui::Slider::new(&mut d, f64::NEG_INFINITY..=f64::INFINITY).logarithmic(true));
        let mut e = 3.0;
        ui.add(egui::Slider::new(&mut e, 1.0e-6..=1.0e6).logarithmic(true));
        let mut f = 3.0;
        ui.add(egui::Slider::new(&mut f, -1.0e30..=1.0e30));
        for n in [0, 1, 6, 99] {
            let mut v = 1.0 / 3.0;
            ui.add(egui::Slider::new(&mut v, 0.0..=1.0).min_decimals(n).max_decimals(99));
            let mut w = 1.0 / 3.0;
            ui.add(egui::Slider::new(&mut w, 0.0..=1.0).fixed_decimals(n));
            let mut x = 2.0 / 3.0;
            ui.add(egui::DragValue::new(&mut x).min_decimals(n).max_decimals(99));
            let mut y = 2.0 / 3.0;
            ui.add(egui::DragValue::new(&mut y).fixed_decimals(n));
        }
        let mut g = 5.0;
        ui.add(egui::DragValue::new(&mut g).range(f64::NEG_INFINITY..=f64::INFINITY));
        let mut h = 5.0;
        ui.add(egui::DragValue::new(&mut h).range(10.0..=0.0));
        let mut k = 5.0;
        ui.add(egui::DragValue::new(&mut k).range(-1.0e6..=-3.0));
    }
});

#[test]
fn slider_ranges_and_decimals() {
    parity(sliders::SRC, sliders::view);
}

guest!(text {
    pub fn view(ui: &mut egui::Ui) {
        for s in [0.25, 1.5, 14.0, 100.0, 4096.0] {
            ui.label(egui::RichText::new("sized").size(s));
            ui.label(egui::RichText::new("prop").font(egui::FontId::proportional(s)));
            ui.label(egui::RichText::new("mono").font(egui::FontId::monospace(s)));
            ui.label(
                egui::RichText::new("new").font(egui::FontId::new(s, egui::FontFamily::Proportional)),
            );
        }
        for x in [-3.0, -0.25, 0.0, 0.25, 1.5, 1.0e6, -1.0e6] {
            ui.label(egui::RichText::new("spaced").extra_letter_spacing(x));
        }
    }
});

#[test]
fn text_sizes_and_spacing() {
    parity(text::SRC, text::view);
}

guest!(colours {
    pub fn view(ui: &mut egui::Ui) {
        for x in [0.0, 0.25, 1.0, 1.5, 1.0e6] {
            let c = egui::Color32::from_rgb(100, 50, 25);
            ui.colored_label(c.gamma_multiply(x), "gamma");
            ui.colored_label(c.linear_multiply(x), "linear");
        }
    }
});

#[test]
fn colour_factors() {
    parity(colours::SRC, colours::view);
}

guest!(widgets {
    pub fn view(ui: &mut egui::Ui) {
        for x in [0.0, 0.25, 1.5, 100.0, 1.0e6] {
            ui.add(egui::Separator::default().spacing(x));
            ui.add(egui::ProgressBar::new(0.5).desired_width(x).desired_height(x));
        }
        for x in [0.0, 0.25, 1.5, 100.0] {
            ui.add(egui::Spinner::new().size(x));
        }
        for x in [-3.0, 0.0, 0.25, 1.5, 100.0, 1.0e6, -1.0e6, 6.0e7] {
            ui.add(
                egui::Button::new("b")
                    .right_text("r")
                    .min_size(egui::vec2(x, x))
                    .gap(x)
                    .stroke(egui::Stroke::new(x, egui::Color32::RED)),
            );
        }
        let mut i = 0;
        for x in [-3.0, 0.0, 1.5, 100.0, 1.0e6, 6.0e7] {
            let mut sel = 0;
            egui::ComboBox::from_id_salt(format!("w{i}"))
                .width(x)
                .show_index(ui, &mut sel, 2, |k| format!("item {k}"));
            let mut v = 1.0;
            ui.add(egui::DragValue::new(&mut v).min_size(egui::vec2(x, x)));
            let mut t = String::from("text");
            ui.add(egui::TextEdit::singleline(&mut t).min_size(egui::vec2(x, x)));
            i += 1;
        }
        for n in [0, 1, 5, 1000] {
            let mut t = String::from("rows");
            ui.add(egui::TextEdit::multiline(&mut t).desired_rows(n));
        }
    }
});

#[test]
fn widget_sizes() {
    parity(widgets::SRC, widgets::view);
}

guest!(windows {
    pub fn view(ui: &mut egui::Ui) {
        let mut i = 0;
        for x in [-1.0e6, -3.0, -0.25, 0.0, 0.25, 1.5, 1.0e6] {
            egui::Window::new(format!("dp{i}"))
                .default_pos(egui::pos2(x, x))
                .default_size(egui::vec2(x, x))
                .default_width(x)
                .default_height(x)
                .show(ui.ctx(), |ui| {
                    ui.label("w");
                });
            egui::Window::new(format!("fp{i}")).fixed_pos(egui::pos2(x, -x)).show(ui.ctx(), |ui| {
                ui.label("w");
            });
            egui::Window::new(format!("cp{i}")).current_pos(egui::pos2(-x, x)).show(ui.ctx(), |ui| {
                ui.label("w");
            });
            egui::Window::new(format!("an{i}"))
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(x, -x))
                .show(ui.ctx(), |ui| {
                    ui.label("w");
                });
            i += 1;
        }
        egui::Window::new("inf")
            .default_size(egui::vec2(f32::INFINITY, f32::INFINITY))
            .default_pos(egui::pos2(f32::NEG_INFINITY, -f32::MAX))
            .show(ui.ctx(), |ui| {
                ui.label("w");
            });
        egui::Window::new("edge").fixed_pos(egui::pos2(f32::MAX / 32.0, 0.0)).show(ui.ctx(), |ui| {
            ui.label("w");
        });
    }
});

#[test]
fn window_positions_and_sizes() {
    parity(windows::SRC, windows::view);
}

guest!(areas {
    pub fn view(ui: &mut egui::Ui) {
        let mut i = 0;
        for x in [-1.0e6, -3.0, -0.25, 0.0, 0.25, 1.5, 1.0e6] {
            egui::Area::new(ui.make_persistent_id(format!("ad{i}")))
                .default_pos(egui::pos2(x, x))
                .default_size(egui::vec2(x, x))
                .show(ui.ctx(), |ui| {
                    ui.label("a");
                });
            egui::Area::new(ui.make_persistent_id(format!("af{i}")))
                .fixed_pos(egui::pos2(x, -x))
                .show(ui.ctx(), |ui| {
                    ui.label("a");
                });
            egui::Area::new(ui.make_persistent_id(format!("ac{i}")))
                .current_pos(egui::pos2(-x, x))
                .show(ui.ctx(), |ui| {
                    ui.label("a");
                });
            egui::Area::new(ui.make_persistent_id(format!("aa{i}")))
                .anchor(egui::Align2::LEFT_TOP, egui::vec2(x, x))
                .show(ui.ctx(), |ui| {
                    ui.label("a");
                });
            i += 1;
        }
    }
});

#[test]
fn area_positions_and_sizes() {
    parity(areas::SRC, areas::view);
}

guest!(panels {
    pub fn view(ui: &mut egui::Ui) {
        let mut i = 0;
        for x in [-3.0, -0.25, 0.0, 0.25, 1.5, 1.0e6, -1.0e6, 6.0e7] {
            egui::Panel::left(format!("l{i}"))
                .default_size(x)
                .min_size(x)
                .max_size(x)
                .show(ui, |ui| {
                    ui.label("p");
                });
            egui::Panel::top(format!("t{i}")).exact_size(x).show(ui, |ui| {
                ui.label("p");
            });
            i += 1;
        }
        egui::Panel::right("no max").max_size(f32::INFINITY).show(ui, |ui| {
            ui.label("p");
        });
    }
});

#[test]
fn panel_sizes() {
    parity(panels::SRC, panels::view);
}

guest!(popups {
    pub fn view(ui: &mut egui::Ui) {
        for x in [-3.0, -0.25, 0.0, 0.25, 1.5, 1.0e6, -1.0e6] {
            let r = ui.button("p");
            egui::Popup::from_response(&r)
                .open(true)
                .gap(x)
                .width(x)
                .show(|ui| {
                    ui.label("popup");
                });
        }
        for x in [-1.0e6, -3.0, 0.0, 0.25, 1.0e6] {
            let r = ui.button("q");
            egui::Popup::from_response(&r)
                .open(true)
                .at_position(egui::pos2(x, x))
                .show(|ui| {
                    ui.label("at");
                });
        }
    }
});

#[test]
fn popup_gap_width_position() {
    parity(popups::SRC, popups::view);
}

guest!(combo {
    pub fn view(ui: &mut egui::Ui) {
        for len in [0, 1, 3, 65536] {
            let mut i = 0;
            egui::ComboBox::from_id_salt(format!("c{len}")).show_index(ui, &mut i, len, |k| {
                format!("item {k}")
            });
        }
    }
});

#[test]
fn combo_show_index_lengths() {
    parity(combo::SRC, combo::view);
}

guest!(rows {
    pub fn view(ui: &mut egui::Ui) {
        let mut i = 0;
        for h in [0.0, 0.25, 18.0, 1000.0] {
            for n in [0, 1, 100, 100000] {
                egui::ScrollArea::vertical()
                    .id_salt(format!("r{i}"))
                    .max_height(60.0)
                    .show_rows(ui, h, n, |ui, rows| {
                        for r in rows {
                            ui.label(format!("row {r}"));
                        }
                    });
                i += 1;
            }
        }
    }
});

#[test]
fn scroll_area_rows() {
    parity(rows::SRC, rows::view);
}

/// The parity case of every method whose argument the bridge validates, keyed as
/// `Type.Method` (`Ui` for `Ui` methods, `Fn` for constructors), with the variant names of
/// the bridge's name tables.
const REGISTRY: &[(&str, fn())] = &[
    ("Ui.AddSpace", ui_space_and_allocation),
    ("Ui.AddSized", ui_space_and_allocation),
    ("Ui.AllocateSpace", ui_space_and_allocation),
    ("Ui.AllocateExactSize", ui_space_and_allocation),
    ("Ui.AllocateResponse", ui_space_and_allocation),
    ("Ui.SetMinWidth", ui_sizes),
    ("Ui.SetMaxWidth", ui_sizes),
    ("Ui.SetWidth", ui_sizes),
    ("Ui.SetMinHeight", ui_sizes),
    ("Ui.SetMaxHeight", ui_sizes),
    ("Ui.SetHeight", ui_sizes),
    ("Ui.SetMinSize", ui_sizes),
    ("Ui.SetMaxSize", ui_sizes),
    ("Ui.SetRowHeight", ui_space_and_allocation),
    ("Frame.Stroke", frame_stroke_and_opacity),
    ("Frame.MultiplyWithOpacity", frame_stroke_and_opacity),
    ("ScrollArea.VerticalScrollOffset", scroll_offsets),
    ("ScrollArea.HorizontalScrollOffset", scroll_offsets),
    ("ScrollArea.MaxWidth", scroll_max_sizes),
    ("ScrollArea.MaxHeight", scroll_max_sizes),
    ("ScrollArea.ShowRows", scroll_area_rows),
    ("Grid.MinColWidth", grid_sizes),
    ("Grid.StartRow", grid_sizes),
    ("Grid.MinRowHeight", grid_sizes),
    ("Fn.SliderNew", slider_ranges_and_decimals),
    ("Slider.MinDecimals", slider_ranges_and_decimals),
    ("Slider.MaxDecimals", slider_ranges_and_decimals),
    ("Slider.FixedDecimals", slider_ranges_and_decimals),
    ("DragValue.MinDecimals", slider_ranges_and_decimals),
    ("DragValue.MaxDecimals", slider_ranges_and_decimals),
    ("DragValue.FixedDecimals", slider_ranges_and_decimals),
    ("DragValue.Range", slider_ranges_and_decimals),
    ("Fn.FontIdNew", text_sizes_and_spacing),
    ("Fn.FontIdProportional", text_sizes_and_spacing),
    ("Fn.FontIdMonospace", text_sizes_and_spacing),
    ("RichText.Size", text_sizes_and_spacing),
    ("RichText.ExtraLetterSpacing", text_sizes_and_spacing),
    ("RichText.Font", text_sizes_and_spacing),
    ("Color32.GammaMultiply", colour_factors),
    ("Color32.LinearMultiply", colour_factors),
    ("Separator.Spacing", widget_sizes),
    ("Spinner.Size", widget_sizes),
    ("ProgressBar.DesiredWidth", widget_sizes),
    ("ProgressBar.DesiredHeight", widget_sizes),
    ("Button.MinSize", widget_sizes),
    ("Button.Gap", widget_sizes),
    ("Button.Stroke", widget_sizes),
    ("ComboBox.Width", widget_sizes),
    ("DragValue.MinSize", widget_sizes),
    ("TextEdit.MinSize", widget_sizes),
    ("TextEdit.DesiredRows", widget_sizes),
    ("Window.DefaultPos", window_positions_and_sizes),
    ("Window.FixedPos", window_positions_and_sizes),
    ("Window.CurrentPos", window_positions_and_sizes),
    ("Window.DefaultSize", window_positions_and_sizes),
    ("Window.DefaultWidth", window_positions_and_sizes),
    ("Window.DefaultHeight", window_positions_and_sizes),
    ("Window.Anchor", window_positions_and_sizes),
    ("Area.DefaultPos", area_positions_and_sizes),
    ("Area.FixedPos", area_positions_and_sizes),
    ("Area.CurrentPos", area_positions_and_sizes),
    ("Area.DefaultSize", area_positions_and_sizes),
    ("Area.Anchor", area_positions_and_sizes),
    ("Panel.DefaultSize", panel_sizes),
    ("Panel.MaxSize", panel_sizes),
    ("Panel.ExactSize", panel_sizes),
    ("Panel.MinSize", panel_sizes),
    ("Popup.Gap", popup_gap_width_position),
    ("Popup.Width", popup_gap_width_position),
    ("Popup.AtPosition", popup_gap_width_position),
    ("ComboBox.ShowIndex", combo_show_index_lengths),
];

/// Methods validated at `show` rather than by their reader (the scan below cannot see them).
const VALIDATED_AT_SHOW: &[&str] = &["ScrollArea.MaxWidth", "ScrollArea.MaxHeight"];

/// The bridge's templates, scanned for validating readers.
const TEMPLATES: &[(&str, &str)] = &[
    (
        "containers.rs",
        include_str!("../../../crates/hot-ui-macros/src/bind_egui/template/containers.rs"),
    ),
    (
        "places.rs",
        include_str!("../../../crates/hot-ui-macros/src/bind_egui/template/places.rs"),
    ),
    (
        "ui_methods.rs",
        include_str!("../../../crates/hot-ui-macros/src/bind_egui/template/ui_methods.rs"),
    ),
    (
        "values.rs",
        include_str!("../../../crates/hot-ui-macros/src/bind_egui/template/values.rs"),
    ),
    (
        "widgets.rs",
        include_str!("../../../crates/hot-ui-macros/src/bind_egui/template/widgets.rs"),
    ),
    (
        "windows.rs",
        include_str!("../../../crates/hot-ui-macros/src/bind_egui/template/windows.rs"),
    ),
    (
        "response.rs",
        include_str!("../../../crates/hot-ui-macros/src/bind_egui/template/response.rs"),
    ),
];

/// Whether `line` reads an argument with a reader that refuses some values of its type.
fn validates(line: &str) -> bool {
    let num = line
        .match_indices("HotNum::")
        .any(|(i, _)| !line[i..].starts_with("HotNum::Any"));
    num || [
        "hot_grid_row(",
        "hot_list_len(",
        "hot_text_size(",
        "hot_decimals(",
        "hot_range(",
        "hot_text_rows(",
        "hot_text_extent(",
    ]
    .iter()
    .any(|r| line.contains(r))
}

/// The identifier that follows `prefix` in `line`, if any.
fn ident_after<'a>(line: &'a str, prefix: &str) -> Option<&'a str> {
    let i = line.find(prefix)? + prefix.len();
    let rest = &line[i..];
    let end = rest
        .find(|c: char| !c.is_alphanumeric() && c != '_')
        .unwrap_or(rest.len());
    (end > 0).then(|| &rest[..end])
}

/// `Type.Method` of every line of `src` that uses a validating reader: the method is the
/// nearest name-table arm at or above the line, the type the nearest node arm (`NodeM`), value
/// type (`ValM`), `Ui` (`UiM`) or `Fn` (`FnM`).
fn validated_methods(file: &str, src: &str) -> Vec<String> {
    let lines: Vec<&str> = src.lines().collect();
    let mut out = Vec::new();
    for (n, line) in lines.iter().enumerate() {
        if line.trim_start().starts_with("//") || !validates(line) {
            continue;
        }
        // Readers' own definitions live in `convert.rs`; this skips any helper signature.
        if line.contains("pub fn ") {
            continue;
        }
        let arm = lines[..=n].iter().rev().find_map(|l| {
            ["UiM::", "NodeM::", "ValM::", "FnM::"]
                .iter()
                .find_map(|t| ident_after(l, t).map(|m| (*t, m)))
        });
        let Some((table, method)) = arm else {
            panic!(
                "{file}:{}: a validating reader outside a name-table arm: {line}",
                n + 1
            );
        };
        let ty = match table {
            "UiM::" => "Ui".to_string(),
            "FnM::" => "Fn".to_string(),
            "ValM::" => lines[..=n]
                .iter()
                .rev()
                .find_map(|l| ident_after(l, "downcast_ref::<__egui::"))
                .unwrap_or_else(|| panic!("{file}:{}: no value type above", n + 1))
                .to_string(),
            _ => lines[..=n]
                .iter()
                .rev()
                .find_map(|l| {
                    let t = l.trim_start();
                    let t = t.strip_prefix('(').unwrap_or(t);
                    (t.starts_with("NodeKind::") && t.contains("=>"))
                        .then(|| ident_after(t, "NodeKind::"))
                        .flatten()
                })
                .unwrap_or_else(|| panic!("{file}:{}: no node arm above", n + 1))
                .to_string(),
        };
        out.push(format!("{ty}.{method}"));
    }
    out
}

#[test]
fn every_validated_method_has_a_parity_case() {
    let mut found: Vec<String> = TEMPLATES
        .iter()
        .flat_map(|(file, src)| validated_methods(file, src))
        .collect();
    found.extend(VALIDATED_AT_SHOW.iter().map(|s| s.to_string()));
    found.sort();
    found.dedup();
    let registered: Vec<&str> = REGISTRY.iter().map(|(k, _)| *k).collect();
    let missing: Vec<&String> = found
        .iter()
        .filter(|m| !registered.contains(&m.as_str()))
        .collect();
    assert!(
        missing.is_empty(),
        "validated methods without a parity case in REGISTRY: {missing:?}"
    );
    let stale: Vec<&&str> = registered
        .iter()
        .filter(|k| !found.iter().any(|m| m == *k))
        .collect();
    assert!(
        stale.is_empty(),
        "REGISTRY names methods the bridge no longer validates: {stale:?}"
    );
}
