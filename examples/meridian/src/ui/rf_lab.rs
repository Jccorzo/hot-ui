//! Workspace 4 — **Orbital RF Lab** (`#[hot_ui::hot_ui]`): wraps live `GroundTrackCanvas` and
//! `SpectrumSkyplotCanvas` slots alongside Keplerian orbital element cards, complete Friis RF
//! link budget breakdown, and 24-hour predicted satellite pass windows.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, Role, TestSupportExt as _, Window, div, prelude::*, px,
};

use crate::hot_bridge::{UiCallback, UiSlots};
use crate::icons::MeridianIcon;
use crate::model::{RfLabAction, RfLabProps};
use crate::theme;

#[hot_ui::hot_ui]
pub fn render_rf_lab(
    props: &RfLabProps,
    slots: &mut UiSlots,
    on_action: UiCallback<RfLabAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let sat_names = ["MRD-SAT-01", "MRD-SAT-04", "MRD-SAT-09"];
    let mut sat_tabs = h_flex().items_center().gap_1p5();
    for (ix, name) in sat_names.into_iter().enumerate() {
        let active = ix == props.selected_sat_idx;
        let cb = on_action.clone();
        sat_tabs = sat_tabs.child(
            div()
                .id(("rf-sat-tab", ix))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Inspect satellite {name}"))
                .px_2p5()
                .py(px(5.))
                .rounded(t.radius_control)
                .cursor_pointer()
                .font_family(mono_font.clone())
                .text_size(px(10.5))
                .font_weight(FontWeight::BOLD)
                .bg(if active { t.accent_wash } else { t.card })
                .border_1()
                .border_color(if active {
                    t.accent_border
                } else {
                    t.border_subtle
                })
                .text_color(if active {
                    t.accent_bright
                } else {
                    t.text_dim
                })
                .hover(move |s| s.bg(t.card_hover))
                .on_click(move |_, window, cx| {
                    cb.emit(RfLabAction::SelectSat(ix), window, cx);
                })
                .child(name),
        );
    }

    let ka_cb = on_action.clone();
    let x_cb = on_action.clone();
    let burn_cb = on_action.clone();

    let kepler_cards = [
        ("SEMI-MAJOR (a)", props.semi_major_label.clone()),
        ("ECCENTRICITY (e)", props.eccentricity_label.clone()),
        ("INCLINATION (i)", props.inclination_label.clone()),
        ("RAAN (Ω)", props.raan_label.clone()),
        ("ARG PERIAPSIS (ω)", props.arg_periapsis_label.clone()),
        ("MEAN ANOMALY (M)", props.mean_anomaly_label.clone()),
    ];

    let mut kepler_grid = v_flex().gap_1p5();
    for pair in 0..3usize {
        let left = &kepler_cards[pair * 2];
        let right = &kepler_cards[pair * 2 + 1];
        kepler_grid = kepler_grid.child(
            h_flex()
                .gap_1p5()
                .child(
                    v_flex()
                        .flex_1()
                        .p_2()
                        .gap(px(2.))
                        .rounded(px(6.))
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border_subtle)
                        .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child(left.0))
                        .child(div().font_family(mono_font.clone()).text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(t.text).child(left.1.clone())),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .p_2()
                        .gap(px(2.))
                        .rounded(px(6.))
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border_subtle)
                        .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child(right.0))
                        .child(div().font_family(mono_font.clone()).text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(t.text).child(right.1.clone())),
                ),
        );
    }

    let budget_rows = [
        ("Carrier Frequency", props.carrier_label.clone(), false),
        ("Satellite EIRP", props.eirp_label.clone(), false),
        ("Free-Space Path Loss", props.fspl_label.clone(), false),
        ("Atmospheric Atten.", props.atmo_loss_label.clone(), false),
        ("Ground Dish Gain", props.rx_gain_label.clone(), false),
        ("Received Power", props.rx_power_label.clone(), false),
        ("Carrier-to-Noise C/N0", props.cn0_label.clone(), false),
        ("Demod Eb/N0", props.eb_n0_label.clone(), false),
        ("Doppler Shift", props.doppler_label.clone(), false),
        ("Effective Link Margin", props.link_margin_label.clone(), true),
    ];

    let mut budget_list = v_flex().gap_1();
    for (label, val, highlight) in budget_rows {
        budget_list = budget_list.child(
            h_flex()
                .items_center()
                .justify_between()
                .py(px(2.))
                .border_b_1()
                .border_color(t.border_subtle)
                .child(
                    div()
                        .text_size(px(10.5))
                        .text_color(if highlight { t.text } else { t.text_dim })
                        .child(label),
                )
                .child(
                    div()
                        .font_family(mono_font.clone())
                        .text_size(px(10.5))
                        .font_weight(if highlight {
                            FontWeight::BOLD
                        } else {
                            FontWeight::MEDIUM
                        })
                        .text_color(if highlight {
                            t.nominal
                        } else {
                            t.text_secondary
                        })
                        .child(val),
                ),
        );
    }

    let mut pass_list = v_flex().gap_1p5();
    for (ix, pass) in props.passes.iter().enumerate() {
        let col = match pass.band {
            1 => t.nominal,
            2 => t.caution,
            _ => t.orbit_arc,
        };
        pass_list = pass_list.child(
            h_flex()
                .id(("rf-pass-row", ix))
                .test_support()
                .p_2()
                .items_center()
                .justify_between()
                .rounded(px(6.))
                .bg(if pass.active_now {
                    t.card_elevated
                } else {
                    t.card
                })
                .border_1()
                .border_color(if pass.active_now {
                    t.accent_border
                } else {
                    t.border_subtle
                })
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(div().size(px(6.)).rounded_full().bg(col))
                        .child(
                            v_flex()
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text)
                                        .child(pass.sat_id.clone()),
                                )
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.))
                                        .text_color(t.text_dim)
                                        .child(format!("AOS {} -> {}", pass.aos, pass.los)),
                                ),
                        ),
                )
                .child(
                    v_flex()
                        .items_end()
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.nominal)
                                .child(pass.max_el_label.clone()),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.))
                                .text_color(t.text_dim)
                                .child(format!("{} · {}", pass.duration_label, pass.margin_label)),
                        ),
                ),
        );
    }

    h_flex()
        .id("meridian-rf-lab")
        .test_support()
        .role(Role::Region)
        .aria_label("Orbital RF Lab Workspace")
        .size_full()
        .bg(t.canvas)
        .font_family(ui_font)
        // Left & Center Canvas Stack (Mercator Ground Track + FFT Spectrum/Skyplot)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .p_3()
                .gap_3()
                // Satellite + Band Toolbar
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(sat_tabs)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .p(px(2.))
                                        .gap_1()
                                        .rounded(t.radius_control)
                                        .bg(t.input_bg)
                                        .border_1()
                                        .border_color(t.border_subtle)
                                        .child(
                                            div()
                                                .id("rf-band-ka")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Select Ka-Band 32 GHz")
                                                .px_2p5()
                                                .py(px(4.))
                                                .rounded(px(5.))
                                                .cursor_pointer()
                                                .font_family(mono_font.clone())
                                                .text_size(px(10.))
                                                .font_weight(FontWeight::BOLD)
                                                .bg(if props.ka_band {
                                                    t.accent_wash
                                                } else {
                                                    theme::no_fill()
                                                })
                                                .text_color(if props.ka_band {
                                                    t.accent_bright
                                                } else {
                                                    t.text_dim
                                                })
                                                .on_click(move |_, window, cx| {
                                                    ka_cb.emit(RfLabAction::SetKaBand(true), window, cx);
                                                })
                                                .child("Ka-BAND 32GHz"),
                                        )
                                        .child(
                                            div()
                                                .id("rf-band-x")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Select X-Band 8.4 GHz")
                                                .px_2p5()
                                                .py(px(4.))
                                                .rounded(px(5.))
                                                .cursor_pointer()
                                                .font_family(mono_font.clone())
                                                .text_size(px(10.))
                                                .font_weight(FontWeight::BOLD)
                                                .bg(if !props.ka_band {
                                                    t.accent_wash
                                                } else {
                                                    theme::no_fill()
                                                })
                                                .text_color(if !props.ka_band {
                                                    t.accent_bright
                                                } else {
                                                    t.text_dim
                                                })
                                                .on_click(move |_, window, cx| {
                                                    x_cb.emit(RfLabAction::SetKaBand(false), window, cx);
                                                })
                                                .child("X-BAND 8.4GHz"),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .id("rf-plan-burn-btn")
                                        .test_support()
                                        .role(Role::Button)
                                        .aria_label("Plan maneuver burn")
                                        .px_2p5()
                                        .py(px(5.))
                                        .gap_1()
                                        .items_center()
                                        .rounded(t.radius_control)
                                        .cursor_pointer()
                                        .bg(t.card_elevated)
                                        .border_1()
                                        .border_color(t.border)
                                        .hover(move |s| s.bg(t.card_hover))
                                        .on_click(move |_, window, cx| {
                                            burn_cb.emit(RfLabAction::OpenManeuverModal, window, cx);
                                        })
                                        .child(MeridianIcon::Sliders.icon().xsmall().text_color(t.accent))
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(10.))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.text)
                                                .child("DELTA-V BURN"),
                                        ),
                                ),
                        ),
                )
                // Top Live Canvas: 2D Mercator Ground Track
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .rounded(t.radius_card)
                        .border_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .when_some(slots.try_take("ground_track_canvas"), |d, el| d.child(el)),
                )
                // Bottom Live Canvas: FFT RF Spectrum + Polar Skyplot
                .child(
                    div()
                        .h(px(270.))
                        .flex_none()
                        .w_full()
                        .rounded(t.radius_card)
                        .border_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .when_some(slots.try_take("spectrum_skyplot_canvas"), |d, el| {
                            d.child(el)
                        }),
                ),
        )
        // Right Telemetry Column: Keplerian Elements + Link Budget + Pass Schedule
        .child(
            v_flex()
                .w(px(348.))
                .h_full()
                .flex_none()
                .bg(t.panel)
                .border_l_1()
                .border_color(t.border)
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scrollbar()
                        .child(
                            v_flex()
                                .p_3()
                                .gap_3()
                                // Active Satellite Summary Header
                                .child(
                                    v_flex()
                                        .p_2p5()
                                        .gap_1()
                                        .rounded(t.radius_card)
                                        .bg(t.card_elevated)
                                        .border_1()
                                        .border_color(t.accent_border)
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(13.))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(t.accent_bright)
                                                        .child(props.sat_id.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .px_1p5()
                                                        .py(px(1.))
                                                        .rounded(px(4.))
                                                        .bg(t.nominal_wash)
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(9.5))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(t.nominal)
                                                        .child(props.throughput_label.clone()),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(10.))
                                                .text_color(t.text_secondary)
                                                .child(format!(
                                                    "{} · SUB {} {} · {}",
                                                    props.sat_role,
                                                    props.sub_lat_label,
                                                    props.sub_lon_label,
                                                    props.speed_label
                                                )),
                                        )
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .text_color(t.text_dim)
                                                .child(format!(
                                                    "LOOK AZ {} · EL {} · RANGE {}",
                                                    props.look_az_label,
                                                    props.look_el_label,
                                                    props.slant_range_label
                                                )),
                                        ),
                                )
                                // 6 Keplerian Orbital Elements
                                .child(
                                    v_flex()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text_dim)
                                                .child("KEPLERIAN ELEMENTS"),
                                        )
                                        .child(kepler_grid),
                                )
                                // Complete Friis Link Budget
                                .child(
                                    v_flex()
                                        .p_2p5()
                                        .gap_1p5()
                                        .rounded(t.radius_card)
                                        .bg(t.card)
                                        .border_1()
                                        .border_color(t.border_subtle)
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent)
                                                .child("FRIIS RF LINK BUDGET"),
                                        )
                                        .child(budget_list),
                                )
                                // Predicted Satellite Pass Schedule
                                .child(
                                    v_flex()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .font_family(mono_font)
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text_dim)
                                                .child(format!(
                                                    "12H PASS SCHEDULE · {}",
                                                    props.sector_code
                                                )),
                                        )
                                        .child(pass_list),
                                ),
                        ),
                ),
        )
        .into_any_element()
}
