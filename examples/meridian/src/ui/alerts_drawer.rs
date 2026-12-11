//! Incident & Alert Triage Slide-Over Drawer (`#[hot_ui::hot_ui]`): severity filters,
//! live telemetry incident cards with Acknowledge / Escalate / Focus 3D actions, and a
//! timestamped Flight-Ops audit trail.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, MouseButton, Role, TestSupportExt as _, Window, div, prelude::*,
    px,
};

use crate::hot_bridge::UiCallback;
use crate::icons::MeridianIcon;
use crate::model::{AlertFilter, AlertSeverity, AlertsDrawerAction, AlertsDrawerProps};
use crate::theme;

#[hot_ui::hot_ui]
pub fn render_alerts_drawer(
    props: &AlertsDrawerProps,
    on_action: UiCallback<AlertsDrawerAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let close_bg = on_action.clone();
    let close_x = on_action.clone();
    let ack_all = on_action.clone();

    let filter_items = [
        (AlertFilter::All, "All"),
        (AlertFilter::Critical, "Critical"),
        (AlertFilter::Warning, "Warning"),
        (AlertFilter::Advisory, "Advisory"),
    ];
    let mut filter_row = h_flex().gap_1p5();
    for (ix, (flt, label)) in filter_items.into_iter().enumerate() {
        let active = props.filter == flt;
        let cb = on_action.clone();
        filter_row = filter_row.child(
            div()
                .id(("alert-filter", ix))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Filter alerts: {label}"))
                .px_2()
                .py(px(4.))
                .rounded(px(5.))
                .cursor_pointer()
                .font_family(mono_font.clone())
                .text_size(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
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
                    cb.emit(AlertsDrawerAction::SetFilter(flt), window, cx);
                })
                .child(label),
        );
    }

    let mut cards = v_flex().gap_2();
    for (ix, alert) in props.alerts.iter().enumerate() {
        let (sev_label, sev_fg, sev_bg) = match alert.severity {
            AlertSeverity::Critical => ("CRITICAL", t.anomaly, t.anomaly_wash),
            AlertSeverity::Warning => ("WARNING", t.caution, t.caution_wash),
            AlertSeverity::Advisory => ("ADVISORY", t.accent_bright, t.accent_wash),
        };
        let aid = alert.id;
        let bid = alert.beacon_id.clone();
        let cb_ack = on_action.clone();
        let cb_esc = on_action.clone();
        let cb_focus = on_action.clone();

        cards = cards.child(
            v_flex()
                .id(("alert-card", ix))
                .test_support()
                .p_3()
                .gap_2()
                .rounded(t.radius_control)
                .bg(if alert.acknowledged {
                    t.card
                } else {
                    t.card_elevated
                })
                .border_1()
                .border_color(if alert.acknowledged {
                    t.border_subtle
                } else {
                    sev_fg.opacity(0.55)
                })
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .child(
                                    div()
                                        .px_1p5()
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .bg(sev_bg)
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(sev_fg)
                                        .child(sev_label),
                                )
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text)
                                        .child(format!("{} · {}", alert.code, alert.beacon_id)),
                                ),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child(alert.timestamp.clone()),
                        ),
                )
                .child(
                    v_flex()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text)
                                .child(alert.title.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(t.text_dim)
                                .child(alert.detail.clone()),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .pt_1()
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.))
                                .text_color(if alert.acknowledged {
                                    t.nominal
                                } else if alert.escalated {
                                    t.anomaly
                                } else {
                                    t.text_dim
                                })
                                .child(if alert.acknowledged {
                                    "ACKNOWLEDGED"
                                } else if alert.escalated {
                                    "ESCALATED · P0"
                                } else {
                                    "UNACKNOWLEDGED"
                                }),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .when(!alert.acknowledged, |el| {
                                    el.child(
                                        div()
                                            .id(("alert-ack", ix))
                                            .test_support()
                                            .role(Role::Button)
                                            .aria_label(format!("Acknowledge {}", alert.code))
                                            .px_2()
                                            .py(px(3.))
                                            .rounded(px(4.))
                                            .cursor_pointer()
                                            .bg(t.nominal_wash)
                                            .font_family(mono_font.clone())
                                            .text_size(px(9.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(t.nominal)
                                            .on_click(move |_, window, cx| {
                                                cb_ack.emit(
                                                    AlertsDrawerAction::Acknowledge(aid),
                                                    window,
                                                    cx,
                                                );
                                            })
                                            .child("ACK"),
                                    )
                                })
                                .when(!alert.escalated, |el| {
                                    el.child(
                                        div()
                                            .id(("alert-esc", ix))
                                            .test_support()
                                            .role(Role::Button)
                                            .aria_label(format!("Escalate {}", alert.code))
                                            .px_2()
                                            .py(px(3.))
                                            .rounded(px(4.))
                                            .cursor_pointer()
                                            .bg(t.anomaly_wash)
                                            .font_family(mono_font.clone())
                                            .text_size(px(9.5))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(t.anomaly)
                                            .on_click(move |_, window, cx| {
                                                cb_esc.emit(
                                                    AlertsDrawerAction::Escalate(aid),
                                                    window,
                                                    cx,
                                                );
                                            })
                                            .child("ESCALATE"),
                                    )
                                })
                                .child(
                                    div()
                                        .id(("alert-focus", ix))
                                        .test_support()
                                        .role(Role::Button)
                                        .aria_label(format!("Focus {} in 3D", alert.beacon_id))
                                        .px_2()
                                        .py(px(3.))
                                        .rounded(px(4.))
                                        .cursor_pointer()
                                        .bg(t.accent_wash)
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.accent_bright)
                                        .on_click(move |_, window, cx| {
                                            cb_focus.emit(
                                                AlertsDrawerAction::FocusBeacon(bid.clone()),
                                                window,
                                                cx,
                                            );
                                        })
                                        .child("3D LOCK"),
                                ),
                        ),
                ),
        );
    }

    let mut audit_rows = v_flex().gap_1();
    for entry in &props.audit_log {
        audit_rows = audit_rows.child(
            h_flex()
                .gap_2()
                .items_baseline()
                .child(
                    div()
                        .flex_none()
                        .font_family(mono_font.clone())
                        .text_size(px(9.))
                        .text_color(t.text_dim)
                        .child(entry.timestamp.clone()),
                )
                .child(
                    div()
                        .flex_none()
                        .font_family(mono_font.clone())
                        .text_size(px(9.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.accent)
                        .child(entry.actor.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(10.))
                        .text_color(t.text_secondary)
                        .child(entry.summary.clone()),
                ),
        );
    }

    div()
        .id("meridian-alerts-drawer")
        .test_support()
        .role(Role::Dialog)
        .aria_label("Incident and Alert Triage Drawer")
        .absolute()
        .inset_0()
        .flex()
        .justify_end()
        .bg(t.canvas.opacity(0.55))
        .font_family(ui_font)
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            close_bg.emit(AlertsDrawerAction::Close, window, cx);
        })
        .child(
            v_flex()
                .id("alerts-drawer-panel")
                .test_support()
                .occlude()
                .w(px(456.))
                .h_full()
                .bg(t.panel)
                .border_l_1()
                .border_color(t.border_strong)
                .shadow_2xl()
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
                                .child(
                                    MeridianIcon::AlertTriangle
                                        .icon()
                                        .small()
                                        .text_color(t.anomaly),
                                )
                                .child(
                                    v_flex()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text)
                                                .child("Incident & Alert Triage"),
                                        )
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .text_color(t.text_dim)
                                                .child(format!(
                                                    "{} OPEN · {} CRITICAL · {} TOTAL",
                                                    props.unacked_count,
                                                    props.critical_count,
                                                    props.total_count
                                                )),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .id("alerts-ack-all-btn")
                                        .test_support()
                                        .role(Role::Button)
                                        .aria_label("Acknowledge all alerts")
                                        .px_2()
                                        .py(px(4.))
                                        .rounded(px(5.))
                                        .cursor_pointer()
                                        .bg(t.card)
                                        .border_1()
                                        .border_color(t.border)
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.text_secondary)
                                        .on_click(move |_, window, cx| {
                                            ack_all.emit(
                                                AlertsDrawerAction::AcknowledgeAll,
                                                window,
                                                cx,
                                            );
                                        })
                                        .child("ACK ALL"),
                                )
                                .child(
                                    div()
                                        .id("alerts-close-x")
                                        .test_support()
                                        .role(Role::Button)
                                        .aria_label("Close alerts drawer")
                                        .p_1()
                                        .rounded(px(5.))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(t.card_hover))
                                        .on_click(move |_, window, cx| {
                                            close_x.emit(AlertsDrawerAction::Close, window, cx);
                                        })
                                        .child(
                                            MeridianIcon::Close
                                                .icon()
                                                .xsmall()
                                                .text_color(t.text_dim),
                                        ),
                                ),
                        ),
                )
                // Severity Filter Strip
                .child(
                    h_flex()
                        .px_4()
                        .py_2()
                        .border_b_1()
                        .border_color(t.border_subtle)
                        .child(filter_row),
                )
                // Scrollable Incident List
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scrollbar()
                        .child(div().p_4().child(cards)),
                )
                // Bottom Timestamped Audit Trail
                .child(
                    v_flex()
                        .h(px(148.))
                        .flex_none()
                        .p_3()
                        .gap_1p5()
                        .bg(t.topbar)
                        .border_t_1()
                        .border_color(t.border)
                        .child(
                            div()
                                .font_family(mono_font)
                                .text_size(px(9.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_dim)
                                .child("FLIGHT-OPS AUDIT LOG"),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .overflow_y_scrollbar()
                                .child(audit_rows),
                        ),
                ),
        )
        .into_any_element()
}
