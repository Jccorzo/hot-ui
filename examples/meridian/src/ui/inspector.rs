//! Right Telemetry Inspector (`#[hot_ui::hot_ui]`) + Compiled Launch & Telemetry Readiness Bench
//! (`InspectorReadinessBench`, mounted in Workspace 8: Launch Readiness & DSN Terminal).
//!
//! `render_inspector` exposes 4 interactive sub-tabs (`Overview` | `RF Link` | `Health` | `Log`)
//! via `window.use_keyed_state("inspector-tab")` while lazily constructing only the visible tab.

use gpui_kit::component::accordion::Accordion;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::chart::{
    AreaChart, BarChart, CandlestickChart, LineChart, PieChart, RadarChart, SankeyChart,
};
use gpui_kit::component::description_list::{DescriptionItem, DescriptionList};
use gpui_kit::component::group_box::{GroupBox, GroupBoxVariants as _};
use gpui_kit::component::plot::shape::SankeyLink;
use gpui_kit::component::progress::{Progress, ProgressCircle};
use gpui_kit::component::radio::Radio;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, FontWeight, Hsla, IntoElement, ParentElement as _, Render, Role,
    SharedString, Styled as _, TestSupportExt as _, Window, div, linear_color_stop, prelude::*, px,
    relative,
};

use crate::hot_bridge::UiCallback;
use crate::icons::MeridianIcon;
use crate::model::{BeaconStatus, InspectorAction, InspectorProps, MissionState, SectorId};
use crate::orbital::{self, KeplerElements};
use crate::theme;

#[hot_ui::hot_ui]
pub fn render_inspector(
    props: &InspectorProps,
    on_action: UiCallback<InspectorAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let active_tab_state = window.use_keyed_state("inspector-tab", cx, |_, _| 0_i64);
    let active_tab = *active_tab_state.read(cx);

    let diag_open = window.use_keyed_state("diag-expanded", cx, |_, _| false);
    let is_diag_open = *diag_open.read(cx);

    let (status_label, status_color, status_wash) = match props.status {
        BeaconStatus::Nominal => ("NOMINAL", t.nominal, t.nominal_wash),
        BeaconStatus::Degraded => ("DEGRADED", t.caution, t.caution_wash),
        BeaconStatus::Alert => ("ALERT", t.anomaly, t.anomaly_wash),
    };

    let tab_defs = [
        (0_i64, "insp-tab-overview", "Overview"),
        (1_i64, "insp-tab-rf", "RF Link"),
        (2_i64, "insp-tab-health", "Health"),
        (3_i64, "insp-tab-log", "Log"),
    ];
    let mut tab_bar = h_flex()
        .id("inspector-subtabs")
        .test_support()
        .w_full()
        .p(px(2.))
        .gap_0p5()
        .rounded(t.radius_control)
        .bg(t.input_bg)
        .border_1()
        .border_color(t.border_subtle);
    for (idx, id, label) in tab_defs {
        let selected = active_tab == idx;
        let st = active_tab_state.clone();
        tab_bar = tab_bar.child(
            div()
                .id(id)
                .test_support()
                .role(Role::Tab)
                .aria_label(format!("Inspector tab {label}"))
                .flex_1()
                .py(px(3.))
                .text_center()
                .rounded(px(5.))
                .cursor_pointer()
                .font_family(mono_font.clone())
                .text_size(px(9.5))
                .font_weight(if selected { FontWeight::BOLD } else { FontWeight::MEDIUM })
                .bg(if selected { t.card_elevated } else { theme::no_fill() })
                .text_color(if selected { t.accent_bright } else { t.text_dim })
                .hover(move |s| s.bg(t.card_hover))
                .on_click(move |_, _, cx| {
                    st.update(cx, |v, cx| {
                        *v = idx;
                        cx.notify();
                    });
                })
                .child(label),
        );
    }

    let active_body = if active_tab == 1 {
        let rf_rows = [
            ("Satellite Tx EIRP", props.eirp_label.clone(), false),
            ("Free-Space Path Loss", props.fspl_label.clone(), false),
            ("Carrier-to-Noise C/N0", props.cn0_label.clone(), false),
            ("Demodulated Eb/N0", props.eb_n0_label.clone(), false),
            ("Measured SNR", props.snr_label.clone(), false),
            ("Doppler Offset", props.doppler_label.clone(), false),
            ("Packet Loss Rate", props.packet_loss_label.clone(), false),
            ("Effective Throughput", props.throughput_label.clone(), true),
            ("Link Margin Headroom", props.link_margin_label.clone(), true),
        ];
        let mut rf_table = v_flex().gap_1();
        for (lbl, val, hi) in rf_rows {
            rf_table = rf_table.child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .py(px(3.))
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .child(div().text_size(px(10.5)).text_color(if hi { t.text } else { t.text_dim }).child(lbl))
                    .child(
                        div()
                            .font_family(mono_font.clone())
                            .text_size(px(10.5))
                            .font_weight(if hi { FontWeight::BOLD } else { FontWeight::MEDIUM })
                            .text_color(if hi { t.nominal } else { t.text_secondary })
                            .child(val),
                    ),
            );
        }

        v_flex()
            .id("inspector-panel-rf")
            .test_support()
            .w_full()
            .gap_2p5()
            .child(
                v_flex()
                    .p_3()
                    .gap_2()
                    .rounded(t.radius_card)
                    .bg(t.card_elevated)
                    .border_1()
                    .border_color(t.accent_border)
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(div().font_family(mono_font.clone()).text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(t.accent_bright).child("CARRIER MODULATION · LDPC QPSK"))
                            .child(div().px_1p5().py(px(1.)).rounded(px(4.)).bg(t.nominal_wash).font_family(mono_font.clone()).text_size(px(9.)).font_weight(FontWeight::BOLD).text_color(t.nominal).child("PHASE LOCK")),
                    )
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                v_flex().flex_1().p_2().rounded(px(6.)).bg(t.card).border_1().border_color(t.border_subtle)
                                    .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("SNR"))
                                    .child(div().font_family(mono_font.clone()).text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(t.accent_bright).child(props.snr_label.clone())),
                            )
                            .child(
                                v_flex().flex_1().p_2().rounded(px(6.)).bg(t.card).border_1().border_color(t.border_subtle)
                                    .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("THROUGHPUT"))
                                    .child(div().font_family(mono_font.clone()).text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(t.nominal).child(props.throughput_label.clone())),
                            ),
                    ),
            )
            .child(
                v_flex()
                    .p_3()
                    .gap_1p5()
                    .rounded(t.radius_card)
                    .bg(t.card)
                    .border_1()
                    .border_color(t.border_subtle)
                    .child(div().font_family(mono_font.clone()).text_size(px(9.5)).font_weight(FontWeight::BOLD).text_color(t.text_dim).child("FRIIS PROPAGATION BUDGET"))
                    .child(rf_table),
            )
            .into_any_element()
    } else if active_tab == 2 {
        let mut sub_cards = v_flex().id("inspector-panel-health").test_support().w_full().gap_1p5();
        for (ix, sub) in props.subsystems.iter().enumerate() {
            let col = if sub.nominal { t.nominal } else { t.caution };
            let pct = (sub.health_pct as f32) / 100.0;
            sub_cards = sub_cards.child(
                v_flex()
                    .id(("insp-subsys", ix))
                    .test_support()
                    .p_2()
                    .gap_1()
                    .rounded(t.radius_control)
                    .bg(t.card)
                    .border_1()
                    .border_color(if sub.nominal { t.border_subtle } else { t.caution.opacity(0.50) })
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(div().size(px(6.)).rounded_full().bg(col))
                                    .child(div().font_family(mono_font.clone()).text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(t.text).child(sub.code.clone()))
                                    .child(div().text_size(px(10.)).text_color(t.text_dim).child(sub.name.clone())),
                            )
                            .child(div().font_family(mono_font.clone()).text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(col).child(sub.reading.clone())),
                    )
                    .child(div().w_full().h(px(4.)).rounded_full().bg(t.input_bg).overflow_hidden().child(div().h_full().w(relative(pct)).rounded_full().bg(col)))
                    .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child(sub.detail.clone())),
            );
        }
        sub_cards.into_any_element()
    } else if active_tab == 3 {
        let mut log_items = v_flex().gap_1p5();
        for (ix, ev) in props.recent_events.iter().enumerate() {
            log_items = log_items.child(
                v_flex()
                    .id(("insp-log-ev", ix))
                    .test_support()
                    .p_2()
                    .rounded(px(6.))
                    .bg(t.card)
                    .border_1()
                    .border_color(t.border_subtle)
                    .child(div().font_family(mono_font.clone()).text_size(px(10.)).text_color(t.text_secondary).child(ev.clone())),
            );
        }
        let counters = [
            ("RX FRAMES", "48,912".to_string(), t.text),
            ("CORRECTED", "142".to_string(), t.nominal),
            ("PKT LOSS", props.packet_loss_label.clone(), t.accent_bright),
        ];
        let mut ctr_row = h_flex().gap_1p5();
        for (lbl, val, col) in counters {
            ctr_row = ctr_row.child(
                v_flex().flex_1().p_2().rounded(px(6.)).bg(t.card_elevated)
                    .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child(lbl))
                    .child(div().font_family(mono_font.clone()).text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(col).child(val)),
            );
        }
        v_flex()
            .id("inspector-panel-log")
            .test_support()
            .w_full()
            .gap_2p5()
            .child(
                v_flex()
                    .p_2p5()
                    .gap_1p5()
                    .rounded(t.radius_card)
                    .bg(t.card)
                    .border_1()
                    .border_color(t.border_subtle)
                    .child(div().font_family(mono_font.clone()).text_size(px(9.5)).font_weight(FontWeight::BOLD).text_color(t.accent).child("FEC & FRAME INTEGRITY COUNTERS"))
                    .child(ctr_row),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(div().font_family(mono_font.clone()).text_size(px(9.5)).font_weight(FontWeight::BOLD).text_color(t.text_dim).child(format!("TELEMETRY STREAM · {}", props.beacon_id)))
                    .child(log_items),
            )
            .into_any_element()
    } else {
        let diag_cb = diag_open.clone();
        let ping_cb = on_action.clone();
        let lock_cb = on_action.clone();
        let sync_cb = on_action.clone();

        let battery_frac = (props.battery_pct as f32) / 100.0;
        let battery_color = if props.battery_pct >= 70 {
            t.nominal
        } else if props.battery_pct >= 40 {
            t.caution
        } else {
            t.anomaly
        };

        let mut bars = h_flex().w_full().h(px(46.)).items_end().gap(px(4.));
        for (ix, sample) in props.history.iter().enumerate() {
            let val = *sample as f32;
            let h_px = if val < 12.0 { 6.0 } else { (val / 100.0) * 42.0 };
            let is_latest = ix + 1 == props.history.len();
            let bar_col = if is_latest {
                t.accent_bright
            } else if *sample >= 78 {
                t.accent
            } else if *sample >= 55 {
                t.nominal.opacity(0.75)
            } else {
                t.caution.opacity(0.8)
            };
            bars = bars.child(div().flex_1().h(px(h_px)).rounded_t(px(3.)).bg(bar_col));
        }

        let stat_rows = [
            ("LINK MARGIN", props.link_margin_label.clone(), "LATENCY", props.latency_label.clone()),
            ("THERMAL", props.thermal_label.clone(), "AZIMUTH", props.azimuth_label.clone()),
        ];
        let mut stats_grid = v_flex().gap_1p5();
        for (l0, v0, l1, v1) in stat_rows {
            stats_grid = stats_grid.child(
                h_flex()
                    .gap_1p5()
                    .child(
                        v_flex().flex_1().p_2().gap(px(2.)).rounded(t.radius_control).bg(t.card).border_1().border_color(t.border_subtle)
                            .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child(l0))
                            .child(div().font_family(mono_font.clone()).text_size(px(12.5)).font_weight(FontWeight::BOLD).text_color(t.text).child(v0)),
                    )
                    .child(
                        v_flex().flex_1().p_2().gap(px(2.)).rounded(t.radius_control).bg(t.card).border_1().border_color(t.border_subtle)
                            .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child(l1))
                            .child(div().font_family(mono_font.clone()).text_size(px(12.5)).font_weight(FontWeight::BOLD).text_color(t.text).child(v1)),
                    ),
            );
        }

        let diag_chevron = if is_diag_open { MeridianIcon::ChevronDown } else { MeridianIcon::ChevronRight };

        v_flex()
            .id("inspector-panel-overview")
            .test_support()
            .w_full()
            .gap_2p5()
            .child(
                v_flex()
                    .id("inspector-hero-card")
                    .test_support()
                    .p_3()
                    .gap_2()
                    .rounded(t.radius_card)
                    .bg(t.card)
                    .border_1()
                    .border_color(t.border)
                    .child(
                        v_flex()
                            .gap(px(2.))
                            .child(
                                h_flex().items_center().justify_between()
                                    .child(div().font_family(mono_font.clone()).text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(t.text).child(props.beacon_id.clone()))
                                    .child(div().font_family(mono_font.clone()).text_size(px(11.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.accent).child(props.altitude_label.clone())),
                            )
                            .child(
                                h_flex().items_center().justify_between()
                                    .child(div().text_xs().text_color(t.text_secondary).child(props.beacon_name.clone()))
                                    .child(div().font_family(mono_font.clone()).text_size(px(10.)).text_color(t.text_dim).child(props.coords.clone())),
                            ),
                    )
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                h_flex().items_center().justify_between()
                                    .child(div().font_family(mono_font.clone()).text_size(px(10.)).text_color(t.text_dim).child(format!("CARRIER {} dBm", props.signal_dbm)))
                                    .child(div().font_family(mono_font.clone()).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(battery_color).child(format!("PWR {}%", props.battery_pct))),
                            )
                            .child(div().w_full().h(px(5.)).rounded_full().bg(t.input_bg).overflow_hidden().child(div().h_full().w(relative(battery_frac)).rounded_full().bg(battery_color))),
                    ),
            )
            .child(
                v_flex()
                    .p_2p5()
                    .gap_2()
                    .rounded(t.radius_card)
                    .bg(t.card)
                    .border_1()
                    .border_color(t.border_subtle)
                    .child(
                        h_flex().items_center().justify_between()
                            .child(div().font_family(mono_font.clone()).text_size(px(9.5)).font_weight(FontWeight::SEMIBOLD).text_color(t.text_dim).child("KA-BAND SIGNAL HISTORY (120S)"))
                            .child(div().font_family(mono_font.clone()).text_size(px(10.)).text_color(t.accent).child(format!("{} dBm", props.signal_dbm))),
                    )
                    .child(bars),
            )
            .child(stats_grid)
            .child(
                v_flex()
                    .rounded(t.radius_control)
                    .bg(t.card)
                    .border_1()
                    .border_color(t.border_subtle)
                    .child(
                        h_flex()
                            .id("diag-drawer-toggle")
                            .test_support()
                            .role(Role::Button)
                            .aria_label(if is_diag_open { "Collapse diagnostics" } else { "Expand diagnostics" })
                            .px_2p5()
                            .py_1p5()
                            .items_center()
                            .justify_between()
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.card_hover))
                            .on_click(move |_, _, cx| {
                                diag_cb.update(cx, |open, cx| {
                                    *open = !*open;
                                    cx.notify();
                                });
                            })
                            .child(
                                h_flex().items_center().gap_1p5()
                                    .child(diag_chevron.icon().xsmall().text_color(t.text_dim))
                                    .child(div().font_family(mono_font.clone()).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD).text_color(t.text_secondary).child("DIAGNOSTICS")),
                            )
                            .child(div().font_family(mono_font.clone()).text_size(px(9.5)).text_color(t.text_dim).child(if is_diag_open { "OPEN" } else { "CLOSED" })),
                    )
                    .when(is_diag_open, |el| {
                        el.child(
                            v_flex()
                                .id("diag-drawer-body")
                                .test_support()
                                .px_2p5()
                                .pb_2()
                                .pt_1()
                                .gap_1()
                                .border_t_1()
                                .border_color(t.border_subtle)
                                .child(div().font_family(mono_font.clone()).text_size(px(10.)).text_color(t.text_secondary).child(props.last_event_note.clone()))
                                .child(div().font_family(mono_font.clone()).text_size(px(9.5)).text_color(t.text_dim).child("FEC Reed-Solomon · Packet Loss 0.02% · Sync OK")),
                        )
                    }),
            )
            .child(
                h_flex()
                    .gap_1p5()
                    .child(
                        h_flex()
                            .id("inspector-ping-btn")
                            .test_support()
                            .role(Role::Button)
                            .aria_label("Ping selected beacon")
                            .flex_1()
                            .justify_center()
                            .items_center()
                            .gap_1()
                            .py_1p5()
                            .rounded(t.radius_control)
                            .cursor_pointer()
                            .bg(t.accent_wash)
                            .border_1()
                            .border_color(t.accent_border)
                            .hover(move |s| s.bg(t.card_hover))
                            .on_click(move |_, window, cx| ping_cb.emit(InspectorAction::PingBeacon, window, cx))
                            .child(MeridianIcon::Zap.icon().xsmall().text_color(t.accent_bright))
                            .child(div().text_size(px(11.)).font_weight(FontWeight::SEMIBOLD).text_color(t.accent_bright).child("Ping")),
                    )
                    .child(
                        h_flex()
                            .id("inspector-lock-btn")
                            .test_support()
                            .role(Role::Button)
                            .aria_label("Lock camera on beacon")
                            .flex_1()
                            .justify_center()
                            .items_center()
                            .gap_1()
                            .py_1p5()
                            .rounded(t.radius_control)
                            .cursor_pointer()
                            .bg(t.card_elevated)
                            .border_1()
                            .border_color(t.border)
                            .hover(move |s| s.bg(t.card_hover))
                            .on_click(move |_, window, cx| lock_cb.emit(InspectorAction::LockCamera, window, cx))
                            .child(MeridianIcon::Pin.icon().xsmall().text_color(t.text_secondary))
                            .child(div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t.text).child("Lock Cam")),
                    )
                    .child(
                        h_flex()
                            .id("inspector-sync-btn")
                            .test_support()
                            .role(Role::Button)
                            .aria_label("Sync orbital ephemeris")
                            .flex_1()
                            .justify_center()
                            .items_center()
                            .gap_1()
                            .py_1p5()
                            .rounded(t.radius_control)
                            .cursor_pointer()
                            .bg(if props.orbit_synced { t.nominal_wash } else { t.card_elevated })
                            .border_1()
                            .border_color(if props.orbit_synced { t.nominal.opacity(0.45) } else { t.border })
                            .hover(move |s| s.bg(t.card_hover))
                            .on_click(move |_, window, cx| sync_cb.emit(InspectorAction::SyncOrbit, window, cx))
                            .child(MeridianIcon::Refresh.icon().xsmall().text_color(if props.orbit_synced { t.nominal } else { t.text_dim }))
                            .child(div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(if props.orbit_synced { t.nominal } else { t.text }).child("Sync Orbit")),
                    ),
            )
            .into_any_element()
    };

    v_flex()
        .id("meridian-inspector-v1")
        .test_support()
        .role(Role::Region)
        .aria_label("Telemetry Inspector")
        .size_full()
        .overflow_hidden()
        .font_family(ui_font)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                .child(
                    v_flex()
                        .w_full()
                        .p_3()
                        .gap_2p5()
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    h_flex().items_center().gap_1p5()
                                        .child(MeridianIcon::Cpu.icon().xsmall().text_color(t.accent))
                                        .child(div().font_family(mono_font.clone()).text_size(px(10.)).font_weight(FontWeight::BOLD).text_color(t.text_dim).child("TELEMETRY INSPECTOR")),
                                )
                                .child(div().px_1p5().py(px(2.)).rounded(px(4.)).bg(status_wash).font_family(mono_font).text_size(px(9.5)).font_weight(FontWeight::BOLD).text_color(status_color).child(status_label)),
                        )
                        .child(tab_bar)
                        .child(active_body),
                ),
        )
        .into_any_element()
}

// =========================================================================================
// Compiled GPUI Launch & Telemetry Readiness Bench (3 Interactive Tabs · 17 Real GPU Charts)
// Mounted live in Workspace 8 (`Launch Readiness & DSN Terminal`).
// =========================================================================================

#[derive(Clone)] struct AscentPoint { t: SharedString, alt: f64, vel: f64 }
#[derive(Clone)] struct MaxQPoint { t: SharedString, q: f64 }
#[derive(Clone)] struct StagePropBar { s: SharedString, m: f64, c: Hsla }
#[derive(Clone)] struct ChamberCandle { t: SharedString, o: f64, h: f64, l: f64, c: f64 }
#[derive(Clone)] struct ReadinessSpoke { g: SharedString, v: f64, f: f64 }
#[derive(Clone)] struct FairingSlice { n: SharedString, kg: f32, c: Hsla }
#[derive(Clone)] struct PropFlowNode { l: SharedString, c: Hsla }
#[derive(Clone)] struct CrossRangePoint { t: SharedString, d: f64, x: f64 }
#[derive(Clone)] struct GimbalBar { e: SharedString, d: f64, c: Hsla }
#[derive(Clone)] struct AttitudeErrPoint { t: SharedString, e: f64 }
#[derive(Clone)] struct UllageCandle { t: SharedString, o: f64, h: f64, l: f64, c: f64 }
#[derive(Clone)] struct StarLockSpoke { a: SharedString, v: f64, m: f64 }
#[derive(Clone)] struct BusLoadSlice { r: SharedString, a: f32, c: Hsla }
#[derive(Clone)] struct CryoBoilPoint { h: SharedString, lox: f64, ch4: f64 }
#[derive(Clone)] struct BurnMarginBar { b: SharedString, dv: f64, c: Hsla }

/// Three interactive analytical tabs inside [`InspectorReadinessBench`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BenchTab {
    AscentPropulsion,
    GuidanceRf,
    CryoAvionics,
}

impl BenchTab {
    pub const ALL: [BenchTab; 3] = [
        BenchTab::AscentPropulsion,
        BenchTab::GuidanceRf,
        BenchTab::CryoAvionics,
    ];
    fn id(self) -> &'static str {
        match self {
            BenchTab::AscentPropulsion => "bench-tab-ascent",
            BenchTab::GuidanceRf => "bench-tab-guidance",
            BenchTab::CryoAvionics => "bench-tab-cryo",
        }
    }
    fn label(self) -> &'static str {
        match self {
            BenchTab::AscentPropulsion => "Ascent & Prop",
            BenchTab::GuidanceRf => "Guidance & RF",
            BenchTab::CryoAvionics => "Cryo & Avionics",
        }
    }
}

/// Real compiled GPUI Launch & Telemetry Readiness Bench co-located in `inspector.rs` and
/// mounted live in Workspace 8 (`Launch Readiness & DSN Terminal`).
pub struct InspectorReadinessBench {
    sector: SectorId,
    sat_id: String,
    beacon_id: String,
    beacon_margin_db: f32,
    beacon_battery_pct: u32,
    beacon_thermal_c: i32,
    orbit_synced: bool,
    active_tab: BenchTab,
    flight_mode: usize,
    open_gates: Vec<usize>,
    nominal_count: usize,
    total_beacons: usize,
    semi_major_km: f64,
    inclination_deg: f64,
}

impl InspectorReadinessBench {
    pub fn new(state: &MissionState) -> Self {
        let mut this = Self {
            sector: state.active_sector,
            sat_id: String::new(),
            beacon_id: String::new(),
            beacon_margin_db: 14.0,
            beacon_battery_pct: 90,
            beacon_thermal_c: 20,
            orbit_synced: state.orbit_synced,
            active_tab: BenchTab::AscentPropulsion,
            flight_mode: 0,
            open_gates: vec![0, 1],
            nominal_count: 0,
            total_beacons: 1,
            semi_major_km: 3800.0,
            inclination_deg: 51.6,
        };
        this.apply_state(state);
        this
    }

    pub fn sync(&mut self, state: &MissionState, cx: &mut Context<Self>) {
        self.apply_state(state);
        cx.notify();
    }

    pub fn set_tab(&mut self, tab: BenchTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        cx.notify();
    }

    fn apply_state(&mut self, state: &MissionState) {
        let b = state.selected_beacon();
        let sat = state.selected_satellite();
        let el = KeplerElements::for_satellite(sat);
        self.sector = state.active_sector;
        self.sat_id = sat.id.clone();
        self.beacon_id = b.id.clone();
        self.beacon_margin_db = b.link_margin_db;
        self.beacon_battery_pct = b.battery_pct;
        self.beacon_thermal_c = b.thermal_c;
        self.orbit_synced = state.orbit_synced;
        self.nominal_count = state.beacons.iter().filter(|x| x.status == BeaconStatus::Nominal).count();
        self.total_beacons = state.beacons.len().max(1);
        self.semi_major_km = el.semi_major_axis_km;
        self.inclination_deg = el.inclination_deg;
    }

    fn render_ascent_tab(&self, mode_scale: f64, fleet_pct: f32, t: &theme::MeridianTheme, mono: &SharedString) -> AnyElement {
        let ascent: Vec<_> = (0..12).map(|i| {
            let f = i as f64 / 11.0;
            AscentPoint { t: format!("T+{}s", i * 50).into(), alt: (f * f * 420.0 * mode_scale).round(), vel: (f.powf(1.35) * 345.0).round() }
        }).collect();
        let ascent_chart = AreaChart::new(ascent).id("rb-ascent-area").appear(false)
            .x(|d| d.t.clone()).y(|d| d.alt).stroke(t.accent_bright).fill(t.accent.opacity(0.24)).natural()
            .y(|d| d.vel).stroke(t.nominal).fill(t.nominal.opacity(0.16)).natural().y_axis(true).tick_margin(3);

        let max_q: Vec<_> = (0..12).map(|i| {
            let x = (i as f64 - 4.0) / 2.4;
            MaxQPoint { t: format!("T+{}s", i * 25).into(), q: ((34.8 * mode_scale * (-0.5 * x * x).exp()).max(0.4) * 10.0).round() / 10.0 }
        }).collect();
        let maxq_chart = LineChart::new(max_q).id("rb-maxq-line").appear(false)
            .x(|d| d.t.clone()).y(|d| d.q).stroke(t.caution).natural().dot().y_axis(true).tick_margin(3);

        let stages = vec![
            StagePropBar { s: "S1 LOX".into(), m: 286.0 * mode_scale, c: t.accent_bright },
            StagePropBar { s: "S1 CH4".into(), m: 112.0 * mode_scale, c: t.orbit_arc },
            StagePropBar { s: "S2 LOX".into(), m: 74.0, c: t.nominal },
            StagePropBar { s: "S2 CH4".into(), m: 29.0, c: t.caution },
        ];
        let stage_bar = BarChart::new(stages).id("rb-stage-bar").appear(false)
            .band(|d| d.s.clone()).value(|d| d.m)
            .fill_gradient(|d, _, _| [linear_color_stop(d.c.opacity(0.32), 0.0), linear_color_stop(d.c, 1.0)])
            .value_axis(true);

        let chamber: Vec<_> = (0..8).map(|i| {
            let b = 295.0 + (i as f64) * 1.6;
            let o = b - 2.0;
            let c = b + if i % 2 == 0 { 2.6 } else { -1.4 };
            ChamberCandle { t: format!("B{i:02}").into(), o, h: o.max(c) + 3.0, l: o.min(c) - 2.6, c }
        }).collect();
        let chamber_chart = CandlestickChart::new(chamber).id("rb-chamber-candle").appear(false)
            .x(|d| d.t.clone()).open(|d| d.o).high(|d| d.h).low(|d| d.l).close(|d| d.c)
            .bullish(t.nominal).bearish(t.anomaly);

        let gates = vec![
            ReadinessSpoke { g: "RF".into(), v: (f64::from(self.beacon_margin_db) * 5.0).clamp(40.0, 99.0), f: 65.0 },
            ReadinessSpoke { g: "Fleet".into(), v: f64::from(fleet_pct), f: 70.0 },
            ReadinessSpoke { g: "Batt".into(), v: f64::from(self.beacon_battery_pct), f: 60.0 },
            ReadinessSpoke { g: "Thm".into(), v: (100.0 - f64::from(self.beacon_thermal_c)).clamp(45.0, 96.0), f: 55.0 },
            ReadinessSpoke { g: "GNC".into(), v: if self.orbit_synced { 98.0 } else { 62.0 }, f: 75.0 },
        ];
        let gate_radar = RadarChart::new(gates).id("rb-gates-radar").appear(false).max_value(100.0)
            .label(|d| d.g.clone()).label_color(t.text_dim)
            .value(|d| d.v).stroke(t.accent_bright).fill(t.accent.opacity(0.26))
            .value(|d| d.f).stroke(t.caution).fill(t.caution.opacity(0.14));

        let fairing = vec![
            FairingSlice { n: "Relay".into(), kg: 410.0, c: t.accent_bright },
            FairingSlice { n: "SAR".into(), kg: 185.0, c: t.orbit_arc },
            FairingSlice { n: "Nodes".into(), kg: 120.0, c: t.nominal },
            FairingSlice { n: "Adapt".into(), kg: 65.0, c: t.caution },
        ];
        let fairing_pie = PieChart::new(fairing).id("rb-fairing-pie").appear(false)
            .inner_radius_ratio(0.55).pad_angle(0.03).value(|d| d.kg).color(|d| d.c)
            .label(|d| d.n.clone()).label_color(t.text_secondary);

        let pnodes = vec![
            PropFlowNode { l: "LOX".into(), c: t.orbit_arc },
            PropFlowNode { l: "CH4".into(), c: t.caution },
            PropFlowNode { l: "Pump".into(), c: t.accent_bright },
            PropFlowNode { l: "Main".into(), c: t.nominal },
            PropFlowNode { l: "GG".into(), c: t.text_secondary },
        ];
        let prop_sankey = SankeyChart::new(pnodes, vec![SankeyLink::new(0, 2, 240.0), SankeyLink::new(1, 2, 95.0), SankeyLink::new(2, 3, 298.0), SankeyLink::new(2, 4, 37.0)])
            .id("rb-prop-sankey").appear(false).node_width(10.0).node_padding(12.0).node_color(|n| n.c).node_label(|n| n.l.clone());

        v_flex().id("bench-panel-ascent").test_support().w_full().gap_2p5()
            .child(h_flex().w_full().gap_2p5()
                .child(div().flex_1().min_w_0().child(bench_card("ASCENT ALTITUDE & VELOCITY", "MECO +585S", t.accent_bright, px(150.), ascent_chart.into_any_element(), t, mono)))
                .child(div().flex_1().min_w_0().child(bench_card("MAX-Q DYNAMIC PRESSURE", "PEAK 34.8 kPa", t.caution, px(150.), maxq_chart.into_any_element(), t, mono))))
            .child(h_flex().w_full().gap_2p5()
                .child(div().flex_1().min_w_0().child(bench_card("STAGE PROPELLANT MASS (T)", "510 T WET", t.orbit_arc, px(146.), stage_bar.into_any_element(), t, mono)))
                .child(div().flex_1().min_w_0().child(bench_card("CHAMBER PRESSURE (BAR)", "OHLC JITTER", t.nominal, px(146.), chamber_chart.into_any_element(), t, mono))))
            .child(h_flex().w_full().gap_2p5()
                .child(div().flex_1().min_w_0().child(bench_card("LAUNCH READINESS GATES", "GO / NO-GO", t.accent_bright, px(164.), gate_radar.into_any_element(), t, mono)))
                .child(div().flex_1().min_w_0().child(bench_card("FAIRING PAYLOAD MASS", "780 KG", t.nominal, px(164.), fairing_pie.into_any_element(), t, mono))))
            .child(bench_card("PROPULSION FEED FLOW (SANKEY)", "335 KG/S", t.caution, px(148.), prop_sankey.into_any_element(), t, mono))
            .into_any_element()
    }

    fn render_guidance_tab(&self, mode_scale: f64, t: &theme::MeridianTheme, mono: &SharedString) -> AnyElement {
        let cr: Vec<_> = (0..12).map(|i| {
            let f = i as f64 / 11.0;
            CrossRangePoint { t: format!("T+{}s", i * 45).into(), d: (f * f * 1420.0 * mode_scale).round(), x: (f * 185.0).round() }
        }).collect();
        let cr_chart = AreaChart::new(cr).id("rb-crossrange-area").appear(false)
            .x(|d| d.t.clone()).y(|d| d.d).stroke(t.orbit_arc).fill(t.orbit_arc.opacity(0.24)).natural()
            .y(|d| d.x).stroke(t.caution).fill(t.caution.opacity(0.16)).natural().y_axis(true).tick_margin(3);

        let att: Vec<_> = (0..12).map(|i| AttitudeErrPoint { t: format!("G{i:02}").into(), e: (((i as f64 * 0.7).sin().abs() * 0.14 + 0.02) * 100.0).round() / 100.0 }).collect();
        let att_chart = LineChart::new(att).id("rb-attitude-line").appear(false)
            .x(|d| d.t.clone()).y(|d| d.e).stroke(t.nominal).natural().dot().y_axis(true).tick_margin(3);

        let gimbals = vec![
            GimbalBar { e: "E1".into(), d: 2.4 * mode_scale, c: t.accent_bright },
            GimbalBar { e: "E2".into(), d: 1.9, c: t.orbit_arc },
            GimbalBar { e: "E3".into(), d: 2.1, c: t.nominal },
            GimbalBar { e: "E4".into(), d: 2.8, c: t.caution },
        ];
        let gimbal_bar = BarChart::new(gimbals).id("rb-gimbal-bar").appear(false)
            .band(|d| d.e.clone()).value(|d| d.d)
            .fill_gradient(|d, _, _| [linear_color_stop(d.c.opacity(0.32), 0.0), linear_color_stop(d.c, 1.0)])
            .value_axis(true);

        let star = vec![
            StarLockSpoke { a: "Pitch".into(), v: 98.0, m: 80.0 },
            StarLockSpoke { a: "Yaw".into(), v: 96.0, m: 80.0 },
            StarLockSpoke { a: "Roll".into(), v: 94.0, m: 80.0 },
            StarLockSpoke { a: "IMU-A".into(), v: 99.0, m: 85.0 },
            StarLockSpoke { a: "IMU-B".into(), v: 97.0, m: 85.0 },
        ];
        let star_radar = RadarChart::new(star).id("rb-star-radar").appear(false).max_value(100.0)
            .label(|d| d.a.clone()).label_color(t.text_dim)
            .value(|d| d.v).stroke(t.nominal).fill(t.nominal.opacity(0.24))
            .value(|d| d.m).stroke(t.caution).fill(t.caution.opacity(0.12));

        v_flex().id("bench-panel-guidance").test_support().w_full().gap_2p5()
            .child(h_flex().w_full().gap_2p5()
                .child(div().flex_1().min_w_0().child(bench_card("DOWNRANGE & CROSSRANGE", "GUIDANCE", t.orbit_arc, px(150.), cr_chart.into_any_element(), t, mono)))
                .child(div().flex_1().min_w_0().child(bench_card("GNC ATTITUDE ERROR", "< 0.20°", t.nominal, px(150.), att_chart.into_any_element(), t, mono))))
            .child(h_flex().w_full().gap_2p5()
                .child(div().flex_1().min_w_0().child(bench_card("TVC GIMBAL DEFLECTION", "4 THRUSTERS", t.accent_bright, px(154.), gimbal_bar.into_any_element(), t, mono)))
                .child(div().flex_1().min_w_0().child(bench_card("STAR TRACKER & IMU LOCK", "QUATERNION", t.nominal, px(154.), star_radar.into_any_element(), t, mono))))
            .into_any_element()
    }

    fn render_cryo_tab(&self, t: &theme::MeridianTheme, mono: &SharedString) -> AnyElement {
        let boil: Vec<_> = (0..10).map(|i| CryoBoilPoint { h: format!("T-{}h", 10 - i).into(), lox: 66.2 + (i as f64) * 0.08, ch4: 93.8 + (i as f64) * 0.06 }).collect();
        let boil_chart = AreaChart::new(boil).id("rb-cryo-area").appear(false)
            .x(|d| d.h.clone()).y(|d| d.ch4).stroke(t.caution).fill(t.caution.opacity(0.20)).natural()
            .y(|d| d.lox).stroke(t.orbit_arc).fill(t.orbit_arc.opacity(0.22)).natural().y_axis(true).tick_margin(2);

        let ullage: Vec<_> = (0..8).map(|i| {
            let b = 4.2 + (i as f64) * 0.05;
            UllageCandle { t: format!("U{i:02}").into(), o: b - 0.12, h: b + 0.25, l: b - 0.22, c: b + 0.14 }
        }).collect();
        let ullage_chart = CandlestickChart::new(ullage).id("rb-ullage-candle").appear(false)
            .x(|d| d.t.clone()).open(|d| d.o).high(|d| d.h).low(|d| d.l).close(|d| d.c)
            .bullish(t.accent_bright).bearish(t.caution);

        let burns = vec![
            BurnMarginBar { b: "S1".into(), dv: 2180.0, c: t.accent_bright },
            BurnMarginBar { b: "S2".into(), dv: 4820.0, c: t.orbit_arc },
            BurnMarginBar { b: "CIRC".into(), dv: 610.0, c: t.nominal },
            BurnMarginBar { b: "DEORB".into(), dv: 145.0, c: t.caution },
        ];
        let burn_bar = BarChart::new(burns).id("rb-burn-bar").appear(false)
            .band(|d| d.b.clone()).value(|d| d.dv)
            .fill_gradient(|d, _, _| [linear_color_stop(d.c.opacity(0.30), 0.0), linear_color_stop(d.c, 1.0)])
            .value_axis(true);

        let bus_load = vec![
            BusLoadSlice { r: "GNC".into(), a: 18.0, c: t.accent_bright },
            BusLoadSlice { r: "Ka RF".into(), a: 24.0, c: t.orbit_arc },
            BusLoadSlice { r: "TVC".into(), a: 31.0, c: t.caution },
            BusLoadSlice { r: "FTS".into(), a: 9.0, c: t.nominal },
        ];
        let bus_pie = PieChart::new(bus_load).id("rb-busload-pie").appear(false)
            .inner_radius_ratio(0.55).pad_angle(0.03).value(|d| d.a).color(|d| d.c)
            .label(|d| d.r.clone()).label_color(t.text_secondary);

        v_flex().id("bench-panel-cryo").test_support().w_full().gap_2p5()
            .child(h_flex().w_full().gap_2p5()
                .child(div().flex_1().min_w_0().child(bench_card("CRYO SUB-COOLING (K)", "LOX / CH4", t.orbit_arc, px(150.), boil_chart.into_any_element(), t, mono)))
                .child(div().flex_1().min_w_0().child(bench_card("ULLAGE PRESSURE (BAR)", "OHLC BAND", t.accent_bright, px(150.), ullage_chart.into_any_element(), t, mono))))
            .child(h_flex().w_full().gap_2p5()
                .child(div().flex_1().min_w_0().child(bench_card("STAGE DELTA-V (M/S)", "7,755 M/S", t.nominal, px(156.), burn_bar.into_any_element(), t, mono)))
                .child(div().flex_1().min_w_0().child(bench_card("AVIONICS 28V LOAD", "82 A PEAK", t.caution, px(156.), bus_pie.into_any_element(), t, mono))))
            .into_any_element()
    }
}

impl Render for InspectorReadinessBench {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::current(cx);
        let mono = theme::mono_font();
        let mode_scale = match self.flight_mode {
            1 => 0.88,
            2 => 1.12,
            _ => 1.0,
        };
        let fleet_pct = (self.nominal_count as f32 / self.total_beacons as f32) * 100.0;

        let mut tab_strip = h_flex()
            .id("readiness-bench-tabs")
            .test_support()
            .w_full()
            .p(px(2.))
            .gap_1()
            .rounded(t.radius_control)
            .bg(t.input_bg)
            .border_1()
            .border_color(t.border_subtle);
        for tab in BenchTab::ALL {
            let active = self.active_tab == tab;
            tab_strip = tab_strip.child(
                div()
                    .id(tab.id())
                    .test_support()
                    .role(Role::Tab)
                    .flex_1()
                    .py(px(4.))
                    .text_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .font_family(mono.clone())
                    .text_size(px(10.))
                    .font_weight(if active { FontWeight::BOLD } else { FontWeight::MEDIUM })
                    .bg(if active { t.accent_wash } else { theme::no_fill() })
                    .text_color(if active { t.accent_bright } else { t.text_dim })
                    .on_click(cx.listener(move |this, _, _, cx| this.set_tab(tab, cx)))
                    .child(tab.label()),
            );
        }

        let fm = self.flight_mode;
        let (w0, w1, w2) = (cx.weak_entity(), cx.weak_entity(), cx.weak_entity());
        let mode_radios = h_flex()
            .gap_3()
            .child(Radio::new("launch-mode-nom").checked(fm == 0).label("Nominal Direct").small().on_click(move |_, _, cx| {
                let _ = w0.update(cx, |this, cx| { this.flight_mode = 0; cx.notify(); });
            }))
            .child(Radio::new("launch-mode-cons").checked(fm == 1).label("Low-Q Bucket").small().on_click(move |_, _, cx| {
                let _ = w1.update(cx, |this, cx| { this.flight_mode = 1; cx.notify(); });
            }))
            .child(Radio::new("launch-mode-high").checked(fm == 2).label("Polar Transfer").small().on_click(move |_, _, cx| {
                let _ = w2.update(cx, |this, cx| { this.flight_mode = 2; cx.notify(); });
            }));

        let open_g = self.open_gates.clone();
        let w_acc = cx.weak_entity();
        let readiness_accordion = Accordion::new("readiness-checklist-acc")
            .multiple(true)
            .small()
            .on_toggle_click(move |idxs, _, cx| {
                let next = idxs.to_vec();
                let _ = w_acc.update(cx, |this, cx| { this.open_gates = next; cx.notify(); });
            })
            .item(|it| it.open(open_g.contains(&0)).title("GATE-01 · Range Safety & FTS").child(format!("Sector {} range corridor clear. FTS battery 99.4%.", self.sector.code())))
            .item(|it| it.open(open_g.contains(&1)).title("GATE-02 · DSN Telemetry Handover").child(format!("{} locked to {} ({:.1} dB margin).", self.sat_id, self.beacon_id, self.beacon_margin_db)))
            .item(|it| it.open(open_g.contains(&2)).title("GATE-03 · Cryo Sub-Cooling & Pressurization").child("LOX 66.8 K / CH4 94.2 K subcooled nominal. COPV 312 bar."));

        let launch_spec = DescriptionList::horizontal()
            .columns(2)
            .small()
            .label_width(px(104.))
            .child(DescriptionItem::new("Target Sector").value(self.sector.code()))
            .child(DescriptionItem::new("Relay Vehicle").value(self.sat_id.clone()))
            .child(DescriptionItem::new("Semi-Major").value(format!("{:.1} km", self.semi_major_km)))
            .child(DescriptionItem::new("Inclination").value(format!("{:.2}°", self.inclination_deg)))
            .child(DescriptionItem::new("Active Node").value(self.beacon_id.clone()))
            .child(DescriptionItem::new("Fleet Ready").value(format!("{}/{} NOMINAL", self.nominal_count, self.total_beacons)));

        let alert_banner = Alert::new(
            "readiness-go-banner",
            format!("GO FOR ORBITAL INSERTION · {} synchronized ({}/{} ground nodes nominal).", self.sat_id, self.nominal_count, self.total_beacons),
        )
        .small();

        let (slat, slon, _) = orbital::sector_geodetic(self.sector);
        let tab_body = match self.active_tab {
            BenchTab::AscentPropulsion => self.render_ascent_tab(mode_scale, fleet_pct, &t, &mono),
            BenchTab::GuidanceRf => self.render_guidance_tab(mode_scale, &t, &mono),
            BenchTab::CryoAvionics => self.render_cryo_tab(&t, &mono),
        };

        v_flex()
            .id("inspector-readiness-bench")
            .test_support()
            .size_full()
            .overflow_hidden()
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex()
                            .w_full()
                            .p_3()
                            .gap_2p5()
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .child(
                                        h_flex().items_center().gap_2()
                                            .child(Spinner::new().xsmall().color(t.accent_bright))
                                            .child(div().font_family(mono.clone()).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(t.text).child("LAUNCH READINESS & ASCENT TELEMETRY BENCH")),
                                    )
                                    .child(div().font_family(mono.clone()).text_size(px(9.5)).text_color(t.nominal).child(format!("PAD {slat:+.2}° / {slon:+.2}° · T-00:14:22"))),
                            )
                            .child(alert_banner)
                            .child(tab_strip)
                            .child(GroupBox::new().outline().title("Ascent Trajectory Profile").child(mode_radios))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(bench_gauge("FLEET", fleet_pct, t.nominal, "rb-g-flt", &t, &mono))
                                    .child(bench_gauge("BATTERY", self.beacon_battery_pct as f32, t.accent_bright, "rb-g-bat", &t, &mono))
                                    .child(bench_gauge("RF LOCK", (self.beacon_margin_db * 5.0).clamp(30.0, 99.0), t.orbit_arc, "rb-g-rf", &t, &mono)),
                            )
                            .child(tab_body)
                            .child(
                                v_flex().gap_1()
                                    .child(Progress::new("rb-p-tank").value(96.0).color(t.accent_bright).xsmall())
                                    .child(Progress::new("rb-p-rf").value(fleet_pct).color(t.nominal).xsmall()),
                            )
                            .child(launch_spec)
                            .child(readiness_accordion),
                    ),
            )
    }
}

fn bench_card(
    title: &'static str,
    badge: &'static str,
    badge_color: Hsla,
    h: gpui_kit::Pixels,
    chart: AnyElement,
    t: &theme::MeridianTheme,
    mono: &SharedString,
) -> AnyElement {
    v_flex()
        .w_full()
        .p_2p5()
        .gap_1p5()
        .rounded(t.radius_card)
        .bg(t.card)
        .border_1()
        .border_color(t.border_subtle)
        .child(
            h_flex().items_center().justify_between()
                .child(div().font_family(mono.clone()).text_size(px(9.5)).font_weight(FontWeight::BOLD).text_color(t.text_dim).child(title))
                .child(div().font_family(mono.clone()).text_size(px(9.)).font_weight(FontWeight::SEMIBOLD).text_color(badge_color).child(badge)),
        )
        .child(div().w_full().h(h).child(chart))
        .into_any_element()
}

fn bench_gauge(
    label: &'static str,
    pct: f32,
    color: Hsla,
    id: &'static str,
    t: &theme::MeridianTheme,
    mono: &SharedString,
) -> AnyElement {
    v_flex()
        .flex_1()
        .p_2()
        .gap_1()
        .items_center()
        .rounded(t.radius_control)
        .bg(t.card)
        .border_1()
        .border_color(t.border_subtle)
        .child(
            div().size(px(44.)).relative()
                .child(ProgressCircle::new(id).value(pct).color(color))
                .child(div().size_full().flex().items_center().justify_center().font_family(mono.clone()).text_size(px(9.5)).font_weight(FontWeight::BOLD).text_color(t.text).child(format!("{pct:.0}%"))),
        )
        .child(div().font_family(mono.clone()).text_size(px(8.5)).text_color(t.text_dim).child(label))
        .into_any_element()
}
