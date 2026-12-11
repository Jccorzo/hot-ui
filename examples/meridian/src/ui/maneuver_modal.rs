//! Delta-V Maneuver Planner modal dialog (`#[hot_ui::hot_ui]`) with 3 live `InputState` slots
//! (`prograde_input`, `normal_input`, `radial_input`), live Tsiolkovsky propellant & orbit impact
//! calculation, and one-click commit into the Flight Plan editor & diff.

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, MouseButton, Role, TestSupportExt as _, Window, div, prelude::*,
    px, relative,
};

use crate::hot_bridge::{UiCallback, UiSlots};
use crate::icons::MeridianIcon;
use crate::model::{ManeuverModalAction, ManeuverModalProps};
use crate::theme;

#[hot_ui::hot_ui]
pub fn render_maneuver_modal(
    props: &ManeuverModalProps,
    slots: &mut UiSlots,
    on_action: UiCallback<ManeuverModalAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let close_bg = on_action.clone();
    let close_btn = on_action.clone();
    let cancel_btn = on_action.clone();
    let commit_btn = on_action.clone();

    let sat_names = ["MRD-SAT-01", "MRD-SAT-04", "MRD-SAT-09"];
    let mut sat_row = h_flex().gap_1p5();
    for (ix, label) in sat_names.into_iter().enumerate() {
        let active = ix == props.sat_idx;
        let cb = on_action.clone();
        sat_row = sat_row.child(
            div()
                .id(("maneuver-sat", ix))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Target satellite {label}"))
                .flex_1()
                .py_1p5()
                .text_center()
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
                .on_click(move |_, window, cx| {
                    cb.emit(ManeuverModalAction::SelectSat(ix), window, cx);
                })
                .child(label),
        );
    }

    let rem_frac = (props.remaining_pct as f32) / 100.0;
    let env_col = if props.within_envelope {
        t.nominal
    } else {
        t.anomaly
    };

    div()
        .id("meridian-maneuver-modal")
        .test_support()
        .role(Role::Dialog)
        .aria_label("Delta-V Maneuver Planner")
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .bg(t.canvas.opacity(0.68))
        .font_family(ui_font)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            close_bg.emit(ManeuverModalAction::Close, window, cx);
        })
        .child(
            v_flex()
                .id("maneuver-modal-card")
                .test_support()
                .occlude()
                .w(px(520.))
                .rounded(t.radius_card)
                .bg(t.panel)
                .border_1()
                .border_color(t.accent_border)
                .shadow_2xl()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, _| {})
                // Header
                .child(
                    h_flex()
                        .px_4()
                        .py_3()
                        .items_center()
                        .justify_between()
                        .bg(t.topbar)
                        .border_b_1()
                        .border_color(t.border)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(MeridianIcon::Sliders.icon().small().text_color(t.accent))
                                .child(
                                    v_flex()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text)
                                                .child("Delta-V Orbital Maneuver Planner"),
                                        )
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .text_color(t.text_dim)
                                                .child(format!(
                                                    "VEHICLE {} · TSIOLKOVSKY ISP 318s",
                                                    props.sat_id
                                                )),
                                        ),
                                ),
                        )
                        .child(
                            div()
                                .id("maneuver-close-x")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Close maneuver modal")
                                .p_1()
                                .rounded(px(5.))
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(move |_, window, cx| {
                                    close_btn.emit(ManeuverModalAction::Close, window, cx);
                                })
                                .child(MeridianIcon::Close.icon().xsmall().text_color(t.text_dim)),
                        ),
                )
                // Body
                .child(
                    v_flex()
                        .p_4()
                        .gap_3()
                        .child(
                            v_flex()
                                .gap_1p5()
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_dim)
                                        .child("TARGET SPACECRAFT"),
                                )
                                .child(sat_row),
                        )
                        // 3-Axis Burn Vector Inputs (UiSlots)
                        .child(
                            h_flex()
                                .gap_2p5()
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .gap_1()
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent_bright)
                                                .child("PROGRADE (m/s)"),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py(px(4.))
                                                .rounded(t.radius_control)
                                                .bg(t.input_bg)
                                                .border_1()
                                                .border_color(t.border)
                                                .when_some(
                                                    slots.try_take("prograde_input"),
                                                    |d, el| d.child(el),
                                                ),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .gap_1()
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.nominal)
                                                .child("NORMAL (m/s)"),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py(px(4.))
                                                .rounded(t.radius_control)
                                                .bg(t.input_bg)
                                                .border_1()
                                                .border_color(t.border)
                                                .when_some(
                                                    slots.try_take("normal_input"),
                                                    |d, el| d.child(el),
                                                ),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .gap_1()
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.caution)
                                                .child("RADIAL (m/s)"),
                                        )
                                        .child(
                                            div()
                                                .px_2()
                                                .py(px(4.))
                                                .rounded(t.radius_control)
                                                .bg(t.input_bg)
                                                .border_1()
                                                .border_color(t.border)
                                                .when_some(
                                                    slots.try_take("radial_input"),
                                                    |d, el| d.child(el),
                                                ),
                                        ),
                                ),
                        )
                        // Predicted Orbit Delta Impact Preview
                        .child(
                            v_flex()
                                .p_3()
                                .gap_2()
                                .rounded(t.radius_card)
                                .bg(t.card)
                                .border_1()
                                .border_color(if props.within_envelope {
                                    t.border
                                } else {
                                    t.anomaly
                                })
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text_dim)
                                                .child("PREDICTED ORBIT SOLUTION"),
                                        )
                                        .child(
                                            div()
                                                .px_1p5()
                                                .py(px(1.))
                                                .rounded(px(4.))
                                                .bg(if props.within_envelope {
                                                    t.nominal_wash
                                                } else {
                                                    t.anomaly_wash
                                                })
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(env_col)
                                                .child(if props.within_envelope {
                                                    "WITHIN ENVELOPE"
                                                } else {
                                                    "EXCEEDS BUDGET"
                                                }),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_2()
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("TOTAL Δv"))
                                                .child(div().font_family(mono_font.clone()).text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(t.accent_bright).child(props.total_dv_label.clone())),
                                        )
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("PROPELLANT"))
                                                .child(div().font_family(mono_font.clone()).text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(t.text).child(props.propellant_label.clone())),
                                        )
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("Δ APOAPSIS"))
                                                .child(div().font_family(mono_font.clone()).text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(t.nominal).child(props.delta_apo_label.clone())),
                                        )
                                        .child(
                                            v_flex()
                                                .flex_1()
                                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("Δ INCLINATION"))
                                                .child(div().font_family(mono_font.clone()).text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(t.caution).child(props.delta_inc_label.clone())),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .gap_1()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .justify_between()
                                                .child(
                                                    div()
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(9.5))
                                                        .text_color(t.text_dim)
                                                        .child(format!(
                                                            "BURN TIME {} · Δ PERI {}",
                                                            props.duration_label,
                                                            props.delta_peri_label
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(9.5))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(env_col)
                                                        .child(format!(
                                                            "{}% RESERVE",
                                                            props.remaining_pct
                                                        )),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .w_full()
                                                .h(px(6.))
                                                .rounded_full()
                                                .bg(t.input_bg)
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(relative(rem_frac))
                                                        .rounded_full()
                                                        .bg(env_col),
                                                ),
                                        ),
                                ),
                        ),
                )
                // Footer Actions
                .child(
                    h_flex()
                        .px_4()
                        .py_3()
                        .items_center()
                        .justify_end()
                        .gap_2()
                        .bg(t.topbar)
                        .border_t_1()
                        .border_color(t.border)
                        .child(
                            div()
                                .id("maneuver-cancel-btn")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Cancel burn planning")
                                .px_3()
                                .py_1p5()
                                .rounded(t.radius_control)
                                .cursor_pointer()
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border)
                                .text_xs()
                                .text_color(t.text_secondary)
                                .on_click(move |_, window, cx| {
                                    cancel_btn.emit(ManeuverModalAction::Close, window, cx);
                                })
                                .child("Cancel"),
                        )
                        .child(
                            h_flex()
                                .id("maneuver-commit-btn")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Commit burn to Flight Plan")
                                .px_3p5()
                                .py_1p5()
                                .gap_1p5()
                                .items_center()
                                .rounded(t.radius_control)
                                .cursor_pointer()
                                .bg(t.accent_wash)
                                .border_1()
                                .border_color(t.accent)
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(move |_, window, cx| {
                                    commit_btn.emit(ManeuverModalAction::CommitBurn, window, cx);
                                })
                                .child(MeridianIcon::Zap.icon().xsmall().text_color(t.accent_bright))
                                .child(
                                    div()
                                        .font_family(mono_font)
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.accent_bright)
                                        .child("COMMIT BURN TO FLIGHT PLAN"),
                                ),
                        ),
                ),
        )
        .into_any_element()
}
