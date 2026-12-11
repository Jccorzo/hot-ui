//! Workspace 3 — **Flight Plan & Diff**: live `syntect`-highlighted `Editor` for orbital
//! maneuver manifests side-by-side with a real `gpui_kit::component::diff::Diff` showing
//! Baseline vs Staged Delta-V Burn changes, wrapped in a `#[hot_ui::hot_ui]` mission planner.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, Role, TestSupportExt as _, Window, div, prelude::*, px, relative,
};

use crate::hot_bridge::{UiCallback, UiSlots};
use crate::icons::MeridianIcon;
use crate::model::{FlightPlanAction, FlightPlanProps};
use crate::theme;

#[hot_ui::hot_ui]
pub fn render_flight_plan(
    props: &FlightPlanProps,
    slots: &mut UiSlots,
    on_action: UiCallback<FlightPlanAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let mut stage_cards = v_flex().gap_2();
    for (ix, stage) in props.stages.iter().enumerate() {
        let active = ix == props.selected_stage_idx;
        let cb = on_action.clone();
        stage_cards = stage_cards.child(
            v_flex()
                .id(("burn-stage", ix))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Select burn stage {}", stage.id))
                .p_2p5()
                .gap_1()
                .rounded(t.radius_control)
                .cursor_pointer()
                .bg(if active { t.card_elevated } else { t.card })
                .border_1()
                .border_color(if active {
                    t.accent_border
                } else {
                    t.border_subtle
                })
                .hover(move |s| s.bg(t.card_hover))
                .on_click(move |_, window, cx| {
                    cb.emit(FlightPlanAction::SelectStage(ix), window, cx);
                })
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(11.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if active { t.accent_bright } else { t.text })
                                .child(format!("{} · {}", stage.id, stage.satellite_id)),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py(px(1.))
                                .rounded(px(4.))
                                .bg(if stage.verified {
                                    t.nominal_wash
                                } else {
                                    t.caution_wash
                                })
                                .font_family(mono_font.clone())
                                .text_size(px(9.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if stage.verified {
                                    t.nominal
                                } else {
                                    t.caution
                                })
                                .child(if stage.verified { "VERIFIED" } else { "REVIEW" }),
                        ),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(t.text_secondary)
                        .child(stage.label.clone()),
                )
                .child(
                    div()
                        .font_family(mono_font.clone())
                        .text_size(px(9.5))
                        .text_color(t.text_dim)
                        .child(format!(
                            "IGN {} · PRO {:.1} · NRM {:.1} m/s",
                            stage.epoch_met, stage.prograde_ms, stage.normal_ms
                        )),
                ),
        );
    }

    let mut interlock_list = v_flex().gap_1p5();
    for (ix, item) in props.interlocks.iter().enumerate() {
        let icon = if item.passed {
            MeridianIcon::CircleCheck
        } else {
            MeridianIcon::AlertTriangle
        };
        let col = if item.passed { t.nominal } else { t.caution };
        interlock_list = interlock_list.child(
            h_flex()
                .id(("interlock-row", ix))
                .test_support()
                .p_2()
                .gap_2()
                .items_center()
                .rounded(px(6.))
                .bg(t.card)
                .border_1()
                .border_color(t.border_subtle)
                .child(icon.icon().xsmall().text_color(col))
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text)
                                .child(item.label.clone()),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child(item.detail.clone()),
                        ),
                ),
        );
    }

    let diff_toggle_cb = on_action.clone();
    let validate_cb = on_action.clone();
    let modal_cb = on_action.clone();
    let reset_cb = on_action.clone();
    let prop_frac = (props.remaining_prop_pct as f32) / 100.0;

    h_flex()
        .id("meridian-flight-plan")
        .test_support()
        .role(Role::Region)
        .aria_label("Flight Plan and Diff Workspace")
        .size_full()
        .bg(t.canvas)
        .font_family(ui_font)
        // Left Mission Planner Sidebar: Burn Stages + Interlocks
        .child(
            v_flex()
                .w(px(286.))
                .h_full()
                .flex_none()
                .bg(t.panel)
                .border_r_1()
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
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .child(MeridianIcon::Code.icon().xsmall().text_color(t.accent))
                                                .child(
                                                    div()
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(10.5))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(t.text)
                                                        .child("STAGED BURNS"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("flight-new-burn-btn")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Open Delta-V Maneuver Planner")
                                                .px_2()
                                                .py(px(3.))
                                                .rounded(px(5.))
                                                .cursor_pointer()
                                                .bg(t.accent_wash)
                                                .border_1()
                                                .border_color(t.accent_border)
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent_bright)
                                                .on_click(move |_, window, cx| {
                                                    modal_cb.emit(
                                                        FlightPlanAction::OpenManeuverModal,
                                                        window,
                                                        cx,
                                                    );
                                                })
                                                .child("+ PLAN BURN"),
                                        ),
                                )
                                .child(stage_cards)
                                .child(div().w_full().h(px(1.)).bg(t.border_subtle))
                                .child(
                                    v_flex()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(10.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text_dim)
                                                .child("SAFETY INTERLOCKS (6/6)"),
                                        )
                                        .child(interlock_list),
                                ),
                        ),
                ),
        )
        // Right Main Stage: Delta-V Budget Cards + Side-by-Side Editor & Diff
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .p_3()
                .gap_3()
                // Delta-V Budget KPI Strip
                .child(
                    h_flex()
                        .w_full()
                        .gap_2p5()
                        .child(
                            v_flex()
                                .flex_1()
                                .p_2p5()
                                .gap_1()
                                .rounded(t.radius_card)
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border)
                                .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child("TOTAL DELTA-V"))
                                .child(div().font_family(mono_font.clone()).text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(t.accent_bright).child(props.total_dv_label.clone())),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_2p5()
                                .gap_1()
                                .rounded(t.radius_card)
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border)
                                .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child("PROPELLANT MASS"))
                                .child(div().font_family(mono_font.clone()).text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(t.text).child(props.propellant_kg_label.clone())),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_2p5()
                                .gap_1()
                                .rounded(t.radius_card)
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border)
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child("PROP RESERVE"))
                                        .child(div().font_family(mono_font.clone()).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(if props.within_envelope { t.nominal } else { t.anomaly }).child(format!("{}%", props.remaining_prop_pct))),
                                )
                                .child(
                                    div()
                                        .w_full()
                                        .h(px(6.))
                                        .rounded_full()
                                        .bg(t.input_bg)
                                        .overflow_hidden()
                                        .child(div().h_full().w(relative(prop_frac)).rounded_full().bg(if props.within_envelope { t.nominal } else { t.anomaly })),
                                ),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_2p5()
                                .gap_1()
                                .rounded(t.radius_card)
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border)
                                .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child("APOAPSIS / INC"))
                                .child(div().font_family(mono_font.clone()).text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(t.nominal).child(format!("{} · {}", props.delta_apo_label, props.delta_inc_label))),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_2p5()
                                .gap_1()
                                .rounded(t.radius_card)
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border)
                                .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child("BURN DURATION"))
                                .child(div().font_family(mono_font.clone()).text_size(px(16.)).font_weight(FontWeight::BOLD).text_color(t.caution).child(props.burn_duration_label.clone())),
                        ),
                )
                // Side-by-Side Live `Editor` (syntect) + Live `Diff` (Unified/Split)
                .child(
                    h_flex()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .gap_3()
                        // Left Pane: Syntax-highlighted Flight Manifest Editor
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .rounded(t.radius_card)
                                .bg(t.panel)
                                .border_1()
                                .border_color(t.border)
                                .overflow_hidden()
                                .child(
                                    h_flex()
                                        .px_3()
                                        .py_2()
                                        .items_center()
                                        .justify_between()
                                        .bg(t.topbar)
                                        .border_b_1()
                                        .border_color(t.border_subtle)
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .child(MeridianIcon::FileText.icon().xsmall().text_color(t.accent))
                                                .child(
                                                    div()
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(11.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(t.text)
                                                        .child("flight_plan.toml"),
                                                )
                                                .child(
                                                    div()
                                                        .px_1p5()
                                                        .py(px(1.))
                                                        .rounded(px(4.))
                                                        .bg(if props.script_validated {
                                                            t.nominal_wash
                                                        } else {
                                                            t.caution_wash
                                                        })
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(9.))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(if props.script_validated {
                                                            t.nominal
                                                        } else {
                                                            t.caution
                                                        })
                                                        .child(if props.script_validated {
                                                            "VALIDATED"
                                                        } else {
                                                            "MODIFIED"
                                                        }),
                                                ),
                                        )
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .child(
                                                    div()
                                                        .id("flight-reset-btn")
                                                        .test_support()
                                                        .role(Role::Button)
                                                        .aria_label("Reset flight script")
                                                        .px_2()
                                                        .py(px(3.))
                                                        .rounded(px(5.))
                                                        .cursor_pointer()
                                                        .bg(t.card)
                                                        .border_1()
                                                        .border_color(t.border_subtle)
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(9.5))
                                                        .text_color(t.text_dim)
                                                        .on_click(move |_, window, cx| {
                                                            reset_cb.emit(
                                                                FlightPlanAction::ResetScript,
                                                                window,
                                                                cx,
                                                            );
                                                        })
                                                        .child("RESET"),
                                                )
                                                .child(
                                                    div()
                                                        .id("flight-validate-btn")
                                                        .test_support()
                                                        .role(Role::Button)
                                                        .aria_label("Validate flight script")
                                                        .px_2()
                                                        .py(px(3.))
                                                        .rounded(px(5.))
                                                        .cursor_pointer()
                                                        .bg(t.nominal_wash)
                                                        .border_1()
                                                        .border_color(t.nominal.opacity(0.45))
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(9.5))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(t.nominal)
                                                        .on_click(move |_, window, cx| {
                                                            validate_cb.emit(
                                                                FlightPlanAction::ValidateScript,
                                                                window,
                                                                cx,
                                                            );
                                                        })
                                                        .child("VALIDATE"),
                                                ),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .w_full()
                                        .when_some(slots.try_take("flight_editor"), |d, el| {
                                            d.child(el)
                                        }),
                                ),
                        )
                        // Right Pane: Live `gpui-kit` Diff (Baseline vs Proposed Delta-V Burn)
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .h_full()
                                .rounded(t.radius_card)
                                .bg(t.panel)
                                .border_1()
                                .border_color(t.border)
                                .overflow_hidden()
                                .child(
                                    h_flex()
                                        .px_3()
                                        .py_2()
                                        .items_center()
                                        .justify_between()
                                        .bg(t.topbar)
                                        .border_b_1()
                                        .border_color(t.border_subtle)
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .child(MeridianIcon::Columns2.icon().xsmall().text_color(t.orbit_arc))
                                                .child(
                                                    div()
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(11.))
                                                        .font_weight(FontWeight::SEMIBOLD)
                                                        .text_color(t.text)
                                                        .child("DELTA-V REVISION DIFF"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("flight-diff-mode-btn")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Toggle split or unified diff view")
                                                .px_2()
                                                .py(px(3.))
                                                .rounded(px(5.))
                                                .cursor_pointer()
                                                .bg(t.card_elevated)
                                                .border_1()
                                                .border_color(t.border)
                                                .font_family(mono_font)
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.accent_bright)
                                                .on_click(move |_, window, cx| {
                                                    diff_toggle_cb.emit(
                                                        FlightPlanAction::ToggleDiffMode,
                                                        window,
                                                        cx,
                                                    );
                                                })
                                                .child(if props.diff_split_mode {
                                                    "MODE: SPLIT"
                                                } else {
                                                    "MODE: UNIFIED"
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_h_0()
                                        .w_full()
                                        .when_some(slots.try_take("flight_diff"), |d, el| {
                                            d.child(el)
                                        }),
                                ),
                        ),
                ),
        )
        .into_any_element()
}
