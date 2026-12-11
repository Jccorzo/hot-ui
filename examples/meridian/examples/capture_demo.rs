//! Real Apple Metal 30fps offscreen frame capture for the **MERIDIAN Spatial OS** `hot-ui` launch demo.
//!
//! Renders at `1440 x 900` using GPUI's real text system + Metal headless renderer:
//! - `captures/after_hot_ui/frame_0000.png` .. `frame_0359.png` (360 frames = 12.0 s @ 30 fps)
//! - `captures/before_cargo/*.png` (5 comparison stills including traditional relaunch camera/input reset)
//! - `captures/storyboard.json` (complete shot list, measured timings, and caption beats)
//!
//! Run with:
//! `cargo +stable run --example capture_demo --features capture,hot-ui`

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Entity, HeadlessAppContext, Point, TestAppContext,
    WindowBounds, WindowOptions, px, size,
};
use meridian_showcase::theme::ThemeFile;
use meridian_showcase::{MeridianApp, MeridianAssets, hot_bridge, init};
use serde::Serialize;

const WIDTH: f32 = 1440.0;
const HEIGHT: f32 = 900.0;
const FPS: u32 = 30;
const TOTAL_FRAMES: usize = 360;
const DT: f32 = 1.0 / 30.0;
const YAW_PER_FRAME: f32 = 0.025;

/// Live Hot-Reload #1 (`src/ui/inspector.rs`): unmistakable visual upgrade — glowing cyan hero
/// card, prominent `"SIGNAL LOCK · LIVE"` banner pill, taller 66 px gradient sparkline bars, and
/// streamlined 4-chip horizontal telemetry strip.
const INSPECTOR_V2_SRC: &str = r#"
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

    let diag_open = window.use_keyed_state("diag-expanded", cx, |_, _| false);
    let is_diag_open = *diag_open.read(cx);
    let diag_cb = diag_open.clone();

    let ping_cb = on_action.clone();
    let lock_cb = on_action.clone();
    let sync_cb = on_action.clone();

    let (status_label, status_color, status_wash) = match props.status {
        BeaconStatus::Nominal => ("NOMINAL", t.nominal, t.nominal_wash),
        BeaconStatus::Degraded => ("DEGRADED", t.caution, t.caution_wash),
        BeaconStatus::Alert => ("ALERT", t.anomaly, t.anomaly_wash),
    };

    let battery_frac = (props.battery_pct as f32) / 100.0;
    let battery_color = if props.battery_pct >= 70 {
        t.nominal
    } else if props.battery_pct >= 40 {
        t.caution
    } else {
        t.anomaly
    };

    // Taller 68 px glowing emerald/cyan sparkline bars!
    let mut bars = h_flex().w_full().h(px(68.)).items_end().gap(px(4.));
    for (ix, sample) in props.history.iter().enumerate() {
        let val = *sample as f32;
        let h_px = if val < 12.0 { 8.0 } else { (val / 100.0) * 64.0 };
        let is_latest = ix + 1 == props.history.len();
        let bar_col = if is_latest {
            t.accent_bright
        } else if *sample >= 85 {
            t.nominal
        } else if *sample >= 65 {
            t.accent
        } else {
            t.caution
        };
        bars = bars.child(
            div()
                .flex_1()
                .h(px(h_px))
                .rounded_t(px(4.))
                .bg(bar_col),
        );
    }

    let diag_chevron = if is_diag_open {
        MeridianIcon::ChevronDown
    } else {
        MeridianIcon::ChevronRight
    };

    v_flex()
        .id("meridian-inspector-v2")
        .test_support()
        .role(Role::Region)
        .aria_label("Telemetry Inspector v2")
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
        // Prominent SIGNAL LOCK LIVE banner
        .child(
            h_flex()
                .id("signal-lock-banner")
                .test_support()
                .px_2p5()
                .py_1p5()
                .items_center()
                .justify_between()
                .rounded(t.radius_control)
                .bg(t.accent_wash)
                .border_1()
                .border_color(t.accent)
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(MeridianIcon::Zap.icon().xsmall().text_color(t.nominal))
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.accent_bright)
                                .child("SIGNAL LOCK · LIVE"),
                        ),
                )
                .child(
                    div()
                        .px_1p5()
                        .py(px(1.))
                        .rounded(px(4.))
                        .bg(status_wash)
                        .font_family(mono_font.clone())
                        .text_size(px(9.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(status_color)
                        .child(status_label),
                ),
        )
        // Elevated glowing cyan hero card
        .child(
            v_flex()
                .id("inspector-hero-card-v2")
                .test_support()
                .p_3()
                .gap_2()
                .rounded(t.radius_card)
                .bg(t.card_elevated)
                .border_2()
                .border_color(t.accent_border)
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.accent_bright)
                                        .child(props.beacon_id.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_secondary)
                                        .child(props.beacon_name.clone()),
                                ),
                        )
                        .child(
                            v_flex()
                                .items_end()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text)
                                        .child(props.altitude_label.clone()),
                                )
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.text_dim)
                                        .child(props.coords.clone()),
                                ),
                        ),
                )
                // Horizontal 4-chip telemetry strip
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            v_flex()
                                .flex_1()
                                .p_1p5()
                                .rounded(px(5.))
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border_subtle)
                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("MARGIN"))
                                .child(div().font_family(mono_font.clone()).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(t.nominal).child(props.link_margin_label.clone())),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_1p5()
                                .rounded(px(5.))
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border_subtle)
                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("RTT"))
                                .child(div().font_family(mono_font.clone()).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(t.accent_bright).child(props.latency_label.clone())),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_1p5()
                                .rounded(px(5.))
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border_subtle)
                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("TEMP"))
                                .child(div().font_family(mono_font.clone()).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(t.text).child(props.thermal_label.clone())),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_1p5()
                                .rounded(px(5.))
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border_subtle)
                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("AZ"))
                                .child(div().font_family(mono_font.clone()).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(t.text).child(props.azimuth_label.clone())),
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
                                .w(relative(battery_frac))
                                .rounded_full()
                                .bg(battery_color),
                        ),
                ),
        )
        // Elevated taller sparkline card
        .child(
            v_flex()
                .p_3()
                .gap_2()
                .rounded(t.radius_card)
                .bg(t.card)
                .border_1()
                .border_color(t.accent_border)
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.accent)
                                .child("KA-BAND SPECTRUM · PEAK"),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py(px(1.))
                                .rounded(px(4.))
                                .bg(t.nominal_wash)
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.nominal)
                                .child(format!("{} dBm", props.signal_dbm)),
                        ),
                )
                .child(bars),
        )
        // Collapsible Diagnostics Drawer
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
                        .on_click(move |_, _, cx| {
                            diag_cb.update(cx, |open, cx| {
                                *open = !*open;
                                cx.notify();
                            });
                        })
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .child(diag_chevron.icon().xsmall().text_color(t.accent))
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.text_secondary)
                                        .child("DIAGNOSTICS"),
                                ),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child(if is_diag_open { "OPEN" } else { "CLOSED" }),
                        ),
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
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(px(10.))
                                    .text_color(t.text_secondary)
                                    .child(props.last_event_note.clone()),
                            ),
                    )
                }),
        )
        // Quick Action Buttons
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
                        .border_color(t.accent)
                        .on_click(move |_, window, cx| {
                            ping_cb.emit(InspectorAction::PingBeacon, window, cx);
                        })
                        .child(MeridianIcon::Zap.icon().xsmall().text_color(t.accent_bright))
                        .child(div().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(t.accent_bright).child("Ping")),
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
                        .on_click(move |_, window, cx| {
                            lock_cb.emit(InspectorAction::LockCamera, window, cx);
                        })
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
                        .bg(t.nominal_wash)
                        .border_1()
                        .border_color(t.nominal.opacity(0.45))
                        .on_click(move |_, window, cx| {
                            sync_cb.emit(InspectorAction::SyncOrbit, window, cx);
                        })
                        .child(MeridianIcon::Refresh.icon().xsmall().text_color(t.nominal))
                        .child(div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t.nominal).child("Synced")),
                ),
        ),
                ),
        )
        .into_any_element()
}
"#;

/// Live Hot-Reload #2 (`src/ui/inspector.rs`): adds a brand-new `window.use_keyed_state("boost-mode", ...)`
/// interactive `"HIGH-GAIN BOOST"` toggle pill without recompiling!
const INSPECTOR_V3_SRC: &str = r#"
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

    let diag_open = window.use_keyed_state("diag-expanded", cx, |_, _| false);
    let is_diag_open = *diag_open.read(cx);
    let diag_cb = diag_open.clone();

    let boost_state = window.use_keyed_state("boost-mode", cx, |_, _| false);
    let boost_on = *boost_state.read(cx);
    let boost_cb = boost_state.clone();

    let ping_cb = on_action.clone();
    let lock_cb = on_action.clone();
    let sync_cb = on_action.clone();

    let (status_label, status_color, status_wash) = match props.status {
        BeaconStatus::Nominal => ("NOMINAL", t.nominal, t.nominal_wash),
        BeaconStatus::Degraded => ("DEGRADED", t.caution, t.caution_wash),
        BeaconStatus::Alert => ("ALERT", t.anomaly, t.anomaly_wash),
    };

    let battery_frac = (props.battery_pct as f32) / 100.0;
    let battery_color = if props.battery_pct >= 70 {
        t.nominal
    } else if props.battery_pct >= 40 {
        t.caution
    } else {
        t.anomaly
    };

    let mut bars = h_flex().w_full().h(px(64.)).items_end().gap(px(4.));
    for (ix, sample) in props.history.iter().enumerate() {
        let boosted = if boost_on { (*sample as f32) * 1.08 } else { *sample as f32 };
        let clamped = if boosted > 100.0 { 100.0 } else if boosted < 12.0 { 12.0 } else { boosted };
        let h_px = (clamped / 100.0) * 60.0;
        let is_latest = ix + 1 == props.history.len();
        let bar_col = if boost_on {
            if is_latest { t.nominal } else { t.accent_bright }
        } else if is_latest {
            t.accent_bright
        } else if *sample >= 85 {
            t.nominal
        } else {
            t.accent
        };
        bars = bars.child(div().flex_1().h(px(h_px)).rounded_t(px(4.)).bg(bar_col));
    }

    let diag_chevron = if is_diag_open {
        MeridianIcon::ChevronDown
    } else {
        MeridianIcon::ChevronRight
    };

    v_flex()
        .id("meridian-inspector-v3")
        .test_support()
        .role(Role::Region)
        .aria_label("Telemetry Inspector v3")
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
                        .gap_2()
        // SIGNAL LOCK banner
        .child(
            h_flex()
                .id("signal-lock-banner")
                .test_support()
                .px_2p5()
                .py_1p5()
                .items_center()
                .justify_between()
                .rounded(t.radius_control)
                .bg(t.accent_wash)
                .border_1()
                .border_color(t.accent)
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(MeridianIcon::Zap.icon().xsmall().text_color(t.nominal))
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.accent_bright)
                                .child("SIGNAL LOCK · LIVE"),
                        ),
                )
                .child(
                    div()
                        .px_1p5()
                        .py(px(1.))
                        .rounded(px(4.))
                        .bg(status_wash)
                        .font_family(mono_font.clone())
                        .text_size(px(9.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(status_color)
                        .child(status_label),
                ),
        )
        // BRAND-NEW hot-reloaded `use_keyed_state("boost-mode")` interactive toggle pill!
        .child(
            h_flex()
                .id("boost-mode-toggle")
                .test_support()
                .role(Role::Button)
                .aria_label(if boost_on {
                    "HIGH-GAIN BOOST: ON"
                } else {
                    "HIGH-GAIN BOOST: OFF"
                })
                .px_2p5()
                .py_2()
                .items_center()
                .justify_between()
                .rounded(t.radius_control)
                .cursor_pointer()
                .bg(if boost_on { t.nominal_wash } else { t.card_elevated })
                .border_2()
                .border_color(if boost_on { t.nominal } else { t.border_strong })
                .on_click(move |_, _, cx| {
                    boost_cb.update(cx, |v, cx| {
                        *v = !*v;
                        cx.notify();
                    });
                })
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            MeridianIcon::Sparkles
                                .icon()
                                .xsmall()
                                .text_color(if boost_on { t.nominal } else { t.accent }),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if boost_on { t.nominal } else { t.text })
                                .child("HIGH-GAIN BOOST"),
                        ),
                )
                .child(
                    div()
                        .px_2()
                        .py(px(2.))
                        .rounded_full()
                        .bg(if boost_on { t.nominal } else { t.input_bg })
                        .font_family(mono_font.clone())
                        .text_size(px(9.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(if boost_on { t.canvas } else { t.text_dim })
                        .child(if boost_on { "ACTIVE +6 dB" } else { "STANDBY" }),
                ),
        )
        // Elevated glowing hero card
        .child(
            v_flex()
                .id("inspector-hero-card-v3")
                .test_support()
                .p_3()
                .gap_2()
                .rounded(t.radius_card)
                .bg(t.card_elevated)
                .border_2()
                .border_color(if boost_on { t.nominal } else { t.accent_border })
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.accent_bright)
                                        .child(props.beacon_id.clone()),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_secondary)
                                        .child(props.beacon_name.clone()),
                                ),
                        )
                        .child(
                            v_flex()
                                .items_end()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(12.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text)
                                        .child(props.altitude_label.clone()),
                                )
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.text_dim)
                                        .child(props.coords.clone()),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .gap_1()
                        .child(
                            v_flex()
                                .flex_1()
                                .p_1p5()
                                .rounded(px(5.))
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border_subtle)
                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("MARGIN"))
                                .child(div().font_family(mono_font.clone()).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(t.nominal).child(if boost_on { "25.4 dB".to_string() } else { props.link_margin_label.clone() })),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_1p5()
                                .rounded(px(5.))
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border_subtle)
                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("RTT"))
                                .child(div().font_family(mono_font.clone()).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(t.accent_bright).child(props.latency_label.clone())),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_1p5()
                                .rounded(px(5.))
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border_subtle)
                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("TEMP"))
                                .child(div().font_family(mono_font.clone()).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(t.text).child(props.thermal_label.clone())),
                        )
                        .child(
                            v_flex()
                                .flex_1()
                                .p_1p5()
                                .rounded(px(5.))
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border_subtle)
                                .child(div().font_family(mono_font.clone()).text_size(px(8.5)).text_color(t.text_dim).child("AZ"))
                                .child(div().font_family(mono_font.clone()).text_size(px(10.5)).font_weight(FontWeight::BOLD).text_color(t.text).child(props.azimuth_label.clone())),
                        ),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(6.))
                        .rounded_full()
                        .bg(t.input_bg)
                        .overflow_hidden()
                        .child(div().h_full().w(relative(battery_frac)).rounded_full().bg(battery_color)),
                ),
        )
        // Sparkline
        .child(
            v_flex()
                .p_2p5()
                .gap_2()
                .rounded(t.radius_card)
                .bg(t.card)
                .border_1()
                .border_color(if boost_on { t.nominal.opacity(0.55) } else { t.accent_border })
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if boost_on { t.nominal } else { t.accent })
                                .child(if boost_on { "HIGH-GAIN ARRAY · +6 dB" } else { "KA-BAND SPECTRUM · PEAK" }),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.nominal)
                                .child(format!("{} dBm", if boost_on { props.signal_dbm + 6 } else { props.signal_dbm })),
                        ),
                )
                .child(bars),
        )
        // Diagnostics Drawer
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
                        .on_click(move |_, _, cx| {
                            diag_cb.update(cx, |open, cx| {
                                *open = !*open;
                                cx.notify();
                            });
                        })
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .child(diag_chevron.icon().xsmall().text_color(t.accent))
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.text_secondary)
                                        .child("DIAGNOSTICS"),
                                ),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child(if is_diag_open { "OPEN" } else { "CLOSED" }),
                        ),
                )
                .when(is_diag_open, |el| {
                    el.child(
                        v_flex()
                            .id("diag-drawer-body")
                            .test_support()
                            .px_2p5()
                            .pb_2()
                            .pt_1()
                            .border_t_1()
                            .border_color(t.border_subtle)
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(px(10.))
                                    .text_color(t.text_secondary)
                                    .child(props.last_event_note.clone()),
                            ),
                    )
                }),
        )
        // Quick Action Buttons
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
                        .border_color(t.accent)
                        .on_click(move |_, window, cx| {
                            ping_cb.emit(InspectorAction::PingBeacon, window, cx);
                        })
                        .child(MeridianIcon::Zap.icon().xsmall().text_color(t.accent_bright))
                        .child(div().text_size(px(11.)).font_weight(FontWeight::BOLD).text_color(t.accent_bright).child("Ping")),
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
                        .on_click(move |_, window, cx| {
                            lock_cb.emit(InspectorAction::LockCamera, window, cx);
                        })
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
                        .bg(t.nominal_wash)
                        .border_1()
                        .border_color(t.nominal.opacity(0.45))
                        .on_click(move |_, window, cx| {
                            sync_cb.emit(InspectorAction::SyncOrbit, window, cx);
                        })
                        .child(MeridianIcon::Refresh.icon().xsmall().text_color(t.nominal))
                        .child(div().text_size(px(11.)).font_weight(FontWeight::MEDIUM).text_color(t.nominal).child("Synced")),
                ),
        ),
                ),
        )
        .into_any_element()
}
"#;

/// Live Hot-Reload #2 (`src/ui/comms.rs`): restyles Flight Comms with a luminous cyan priority
/// command frame while keeping `"adjust inclination +1.4deg"` intact inside `slots.take("comms_input")`.
const COMMS_V2_SRC: &str = r#"
#[hot_ui::hot_ui]
pub fn render_comms(
    props: &CommsProps,
    slots: &mut UiSlots,
    on_action: UiCallback<CommsAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let send_cb = on_action.clone();

    let mut feed = v_flex().id("comms-feed-v2").test_support().gap_1p5();
    for (ix, msg) in props.messages.iter().enumerate() {
        let (role_label, role_color, role_bg) = match msg.role {
            CommsRole::FlightAi => ("FLIGHT-AI", t.accent_bright, t.accent_wash),
            CommsRole::OrbitalNav => ("ORBITAL-NAV", t.nominal, t.nominal_wash),
            CommsRole::Commander => ("CMDR", t.caution, t.caution_wash),
        };
        feed = feed.child(
            v_flex()
                .id(("comms-msg", ix))
                .test_support()
                .p_2()
                .gap_1()
                .rounded(t.radius_control)
                .bg(t.card)
                .border_1()
                .border_color(t.border_subtle)
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .px_1p5()
                                .py(px(1.))
                                .rounded(px(4.))
                                .bg(role_bg)
                                .font_family(mono_font.clone())
                                .text_size(px(9.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(role_color)
                                .child(role_label),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child(msg.timestamp.clone()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(t.text_secondary)
                        .child(msg.body.clone()),
                ),
        );
    }

    v_flex()
        .id("meridian-comms-v2")
        .test_support()
        .role(Role::Region)
        .aria_label("Flight Operations Comms v2")
        .w_full()
        .h(px(286.))
        .flex_none()
        .border_t_2()
        .border_color(t.accent_border)
        .bg(t.panel)
        .p_3()
        .gap_2()
        .font_family(ui_font)
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(MeridianIcon::Sparkles.icon().xsmall().text_color(t.accent_bright))
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.accent_bright)
                                .child(format!("PRIORITY UPLINK · {}", props.sector_code)),
                        ),
                )
                .child(
                    div()
                        .px_1p5()
                        .py(px(2.))
                        .rounded(px(4.))
                        .bg(t.nominal_wash)
                        .font_family(mono_font.clone())
                        .text_size(px(9.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.nominal)
                        .child("ENCRYPTED"),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                .child(feed),
        )
        // Luminous cyan command frame preserving live `comms_input` slot!
        .child(
            h_flex()
                .id("comms-composer-frame-v2")
                .test_support()
                .items_center()
                .gap_1p5()
                .p(px(5.))
                .rounded(t.radius_card)
                .bg(t.accent_wash)
                .border_2()
                .border_color(t.accent)
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px_1()
                        .rounded(px(4.))
                        .bg(t.input_bg)
                        .when_some(slots.try_take("comms_input"), |d, el| d.child(el)),
                )
                .child(
                    h_flex()
                        .id("comms-send-btn")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Transmit mission command")
                        .px_2p5()
                        .py(px(6.))
                        .gap_1()
                        .items_center()
                        .rounded(px(6.))
                        .cursor_pointer()
                        .bg(t.accent)
                        .on_click(move |_, window, cx| {
                            send_cb.emit(CommsAction::SendCommand, window, cx);
                        })
                        .child(MeridianIcon::Send.icon().xsmall().text_color(t.canvas))
                        .child(
                            div()
                                .font_family(mono_font)
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.canvas)
                                .child("SEND"),
                        ),
                ),
        )
        .into_any_element()
}
"#;

/// Live Hot-Reload #3: deliberate incomplete syntax mid-save (`div().gap_2(`) to prove LKG recovery.
const INSPECTOR_BROKEN_SRC: &str =
    "#[hot_ui::hot_ui]\npub fn render_inspector() -> AnyElement {\n    div().gap_2(\n}\n";

#[derive(Serialize)]
struct StoryboardBeat {
    id: String,
    title: String,
    start_frame: usize,
    end_frame: usize,
    start_sec: f64,
    end_sec: f64,
    hot_ui_generation: u64,
    measured_ms: f64,
    caption: String,
    narration: String,
}

#[derive(Serialize)]
struct BeforeStill {
    file: String,
    title: String,
    notes: String,
}

#[derive(Serialize)]
struct Storyboard {
    app: String,
    resolution: String,
    fps: u32,
    total_frames: usize,
    duration_sec: f64,
    after_hot_ui_dir: String,
    before_cargo_dir: String,
    beats: Vec<StoryboardBeat>,
    before_stills: Vec<BeforeStill>,
}

fn context() -> HeadlessAppContext {
    let cx = HeadlessAppContext::with_platform(
        gpui_kit::platform::current_platform(true).text_system(),
        Arc::new(MeridianAssets),
        gpui_kit::platform::current_headless_renderer,
    );
    cx.allow_parking();
    cx
}

fn open_meridian(cx: &mut HeadlessAppContext) -> (AnyWindowHandle, Entity<MeridianApp>) {
    cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(WIDTH), px(HEIGHT)),
            })),
            focus: false,
            show: false,
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| MeridianApp::new(window, cx))
        })
        .expect("Meridian window opens headless")
    })
}

fn capture_frame(cx: &mut HeadlessAppContext, window: AnyWindowHandle, path: &Path) {
    cx.advance_clock(Duration::from_millis(33));
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
    })
    .unwrap();
    let img = cx
        .capture_screenshot(window)
        .expect("Apple Metal offscreen screenshot must succeed");
    img.save(path).expect("PNG frame saves cleanly");
}

fn verify_headless() {
    hot_ui::HotRegistry::global().reset_for_test();
    let mut cx = TestAppContext::single();
    cx.executor().allow_parking();
    cx.update(init);

    let (window, app) = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(WIDTH), px(HEIGHT)),
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| MeridianApp::new(window, cx))
        })
        .expect("Meridian verify window opens")
    });

    let tmp_theme_path = std::env::temp_dir().join("meridian-verify-hot-theme.json");
    cx.update_window(window, |_, window, cx| {
        app.update(cx, |m, cx| {
            m.set_search_text("OLYMPUS", window, cx);
            m.set_comms_text("adjust inclination +1.4deg", window, cx);
            m.step_frame(DT, Some(YAW_PER_FRAME), cx);
        });
        window.render_frame(cx);
    })
    .unwrap();

    // Reload #1: INSPECTOR_V2_SRC
    hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/inspector.rs",
        INSPECTOR_V2_SRC,
    )
    .expect("INSPECTOR_V2_SRC must reload cleanly");
    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
        assert!(
            hot_ui::latest_diagnostic().is_none(),
            "INSPECTOR_V2_SRC runtime error: {:?}",
            hot_ui::latest_diagnostic()
        );
        assert!(window.try_find("meridian-inspector-v2").is_some());
        assert!(window.try_find("signal-lock-banner").is_some());
    })
    .unwrap();

    // Reload #2: INSPECTOR_V3_SRC + COMMS_V2_SRC + click boost-mode-toggle
    hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/inspector.rs",
        INSPECTOR_V3_SRC,
    )
    .expect("INSPECTOR_V3_SRC must reload cleanly");
    hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/comms.rs",
        COMMS_V2_SRC,
    )
    .expect("COMMS_V2_SRC must reload cleanly");
    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
        assert!(
            hot_ui::latest_diagnostic().is_none(),
            "INSPECTOR_V3_SRC / COMMS_V2_SRC runtime error: {:?}",
            hot_ui::latest_diagnostic()
        );
        assert!(window.try_find("meridian-inspector-v3").is_some());
        assert!(window.try_find("meridian-comms-v2").is_some());
        window.click("boost-mode-toggle", cx);
        window.render_frame(cx);
        assert_eq!(
            window
                .try_find("boost-mode-toggle")
                .and_then(|e| e.label().map(str::to_string)),
            Some("HIGH-GAIN BOOST: ON".to_string())
        );
        assert_eq!(
            app.read(cx).comms_input.read(cx).value().as_ref(),
            "adjust inclination +1.4deg"
        );
    })
    .unwrap();

    // Reload #3: LKG fault recovery
    let err = hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/inspector.rs",
        INSPECTOR_BROKEN_SRC,
    )
    .expect_err("INSPECTOR_BROKEN_SRC must fail reload");
    assert!(err.line >= 3);
    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
        assert!(window.try_find("meridian-inspector-v3").is_some());
    })
    .unwrap();

    // Reload #4: Recovery + Solaris + Alabaster
    hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/inspector.rs",
        INSPECTOR_V3_SRC,
    )
    .expect("recovery reloads cleanly");
    for tf in [ThemeFile::solaris_amber(), ThemeFile::alabaster_lab()] {
        std::fs::write(&tmp_theme_path, serde_json::to_string_pretty(&tf).unwrap()).unwrap();
        cx.update(|cx| {
            hot_bridge::reload_hot_theme_path(&tmp_theme_path, cx).expect("theme applies");
        });
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.render_frame(cx);
        })
        .unwrap();
    }
    let _ = std::fs::remove_file(&tmp_theme_path);
    println!("capture_demo --verify-headless: ALL 4 hot-reload stages + 3 themes verified cleanly!");
}

fn main() {
    if std::env::args().any(|a| a == "--verify-headless") {
        verify_headless();
        return;
    }
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let captures_root = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest.join("captures"));
    let after_dir = captures_root.join("after_hot_ui");
    let before_dir = captures_root.join("before_cargo");
    std::fs::create_dir_all(&after_dir).unwrap();
    std::fs::create_dir_all(&before_dir).unwrap();

    // Scratch JSON path for live theme swaps (leaves workspace `hot-theme.json` untouched).
    let tmp_theme_path = std::env::temp_dir().join("meridian-capture-hot-theme.json");

    hot_ui::HotRegistry::global().reset_for_test();
    let mut cx = context();
    cx.update(init);

    let (window, app) = open_meridian(&mut cx);

    // Pre-populate BOTH live inputs so viewers see typed text survive every hot-reload!
    cx.update_window(window, |_, window, cx| {
        app.update(cx, |m, cx| {
            m.set_search_text("OLYMPUS", window, cx);
            m.set_comms_text("adjust inclination +1.4deg", window, cx);
        });
        window.render_frame(cx);
    })
    .unwrap();

    let mut reload1_ms = 0.0;
    let mut reload1_gen = 0u64;
    let mut reload2_ms = 0.0;
    let mut reload2_gen = 0u64;
    let mut reload3_err_loc = String::new();
    let mut reload4_ms = 0.0;
    let mut reload4_gen = 0u64;
    let mut solaris_ms = 0.0;
    let mut alabaster_ms = 0.0;

    println!(
        "Capturing {TOTAL_FRAMES} frames ({WIDTH:.0}x{HEIGHT:.0} @ {FPS}fps) to {} ...",
        after_dir.display()
    );

    for frame in 0..TOTAL_FRAMES {
        // Trigger scripted live hot-reloads at exact storyboard frame boundaries!
        match frame {
            60 => {
                // Reload #1: upgrade `src/ui/inspector.rs` live
                let t0 = Instant::now();
                let generation = hot_ui::HotRegistry::reload_file_for_test(
                    env!("CARGO_MANIFEST_DIR"),
                    "src/ui/inspector.rs",
                    INSPECTOR_V2_SRC,
                )
                .expect("inspector v2 reloads cleanly");
                reload1_ms = t0.elapsed().as_secs_f64() * 1000.0;
                reload1_gen = generation;
                println!("  [frame {frame:04}] Hot-Reload #1 (inspector.rs v2): gen #{generation} in {reload1_ms:.2}ms");
            }
            135 => {
                // Reload #2: add brand-new `use_keyed_state("boost-mode")` + restyle `comms.rs`
                let t0 = Instant::now();
                let _ = hot_ui::HotRegistry::reload_file_for_test(
                    env!("CARGO_MANIFEST_DIR"),
                    "src/ui/inspector.rs",
                    INSPECTOR_V3_SRC,
                )
                .expect("inspector v3 reloads cleanly");
                let generation = hot_ui::HotRegistry::reload_file_for_test(
                    env!("CARGO_MANIFEST_DIR"),
                    "src/ui/comms.rs",
                    COMMS_V2_SRC,
                )
                .expect("comms v2 reloads cleanly");
                reload2_ms = t0.elapsed().as_secs_f64() * 1000.0;
                reload2_gen = generation;
                println!("  [frame {frame:04}] Hot-Reload #2 (inspector v3 + comms v2): gen #{generation} in {reload2_ms:.2}ms");
            }
            165 => {
                // Click the brand-new hot-reloaded `"HIGH-GAIN BOOST"` toggle pill mid-orbit!
                cx.update_window(window, |_, window, cx| {
                    window.render_frame(cx);
                    window.click("boost-mode-toggle", cx);
                    window.render_frame(cx);
                })
                .unwrap();
                println!("  [frame {frame:04}] Clicked newly hot-reloaded `boost-mode-toggle` -> ACTIVE +6 dB");
            }
            210 => {
                // Reload #3: LKG fault recovery on broken syntax
                let err = hot_ui::HotRegistry::reload_file_for_test(
                    env!("CARGO_MANIFEST_DIR"),
                    "src/ui/inspector.rs",
                    INSPECTOR_BROKEN_SRC,
                )
                .expect_err("broken syntax must fail reload cleanly");
                reload3_err_loc = err.short_location();
                println!("  [frame {frame:04}] Hot-Reload #3 (LKG fault): {reload3_err_loc} — UI stays intact!");
            }
            270 => {
                // Reload #4a: restore clean inspector v3 (clears LKG error)
                let t0 = Instant::now();
                let generation = hot_ui::HotRegistry::reload_file_for_test(
                    env!("CARGO_MANIFEST_DIR"),
                    "src/ui/inspector.rs",
                    INSPECTOR_V3_SRC,
                )
                .expect("inspector v3 recovers cleanly");
                reload4_ms = t0.elapsed().as_secs_f64() * 1000.0;
                reload4_gen = generation;
                println!("  [frame {frame:04}] Hot-Reload #4a (LKG recovery): gen #{generation} in {reload4_ms:.2}ms");
            }
            290 => {
                // Reload #4b: live JSON theme swap -> Solaris Amber
                let json = serde_json::to_string_pretty(&ThemeFile::solaris_amber()).unwrap();
                std::fs::write(&tmp_theme_path, json).unwrap();
                let t0 = Instant::now();
                cx.update(|cx| {
                    hot_bridge::reload_hot_theme_path(&tmp_theme_path, cx)
                        .expect("Solaris Amber JSON applies cleanly");
                });
                solaris_ms = t0.elapsed().as_secs_f64() * 1000.0;
                println!("  [frame {frame:04}] Live hot-theme.json -> Solaris Amber in {solaris_ms:.2}ms");
            }
            325 => {
                // Reload #4c: live JSON theme swap -> Alabaster Lab light mode
                let json = serde_json::to_string_pretty(&ThemeFile::alabaster_lab()).unwrap();
                std::fs::write(&tmp_theme_path, json).unwrap();
                let t0 = Instant::now();
                cx.update(|cx| {
                    hot_bridge::reload_hot_theme_path(&tmp_theme_path, cx)
                        .expect("Alabaster Lab JSON applies cleanly");
                });
                alabaster_ms = t0.elapsed().as_secs_f64() * 1000.0;
                println!("  [frame {frame:04}] Live hot-theme.json -> Alabaster Lab in {alabaster_ms:.2}ms");
            }
            _ => {}
        }

        // Advance 3D orbit smoothly on every single frame (no jump, no pause!)
        cx.update(|cx| {
            app.update(cx, |m, cx| m.step_frame(DT, Some(YAW_PER_FRAME), cx));
        });

        let out_path = after_dir.join(format!("frame_{frame:04}.png"));
        capture_frame(&mut cx, window, &out_path);

        // Also mirror key hero stills into `before_cargo/` for side-by-side comparison.
        match frame {
            59 => {
                let _ = std::fs::copy(&out_path, before_dir.join("01_initial_obsidian.png"));
            }
            180 => {
                let _ = std::fs::copy(&out_path, before_dir.join("03_after_edit2.png"));
            }
            305 => {
                let _ = std::fs::copy(&out_path, before_dir.join("04_solaris_amber.png"));
            }
            345 => {
                let _ = std::fs::copy(&out_path, before_dir.join("05_alabaster_light.png"));
            }
            _ => {}
        }

        if frame % 60 == 59 {
            println!("  ... captured {}/{TOTAL_FRAMES} frames", frame + 1);
        }
    }

    // Close the live hot-reload window, then open a brand-new window to capture
    // `02_after_edit1_relaunch_reset.png` (showing camera reset + empty inputs after traditional cargo relaunch).
    cx.update_window(window, |_, window, _| window.remove_window())
        .unwrap();

    let obsidian_json = serde_json::to_string_pretty(&ThemeFile::obsidian_cyan()).unwrap();
    std::fs::write(&tmp_theme_path, obsidian_json).unwrap();
    cx.update(|cx| {
        hot_bridge::reload_hot_theme_path(&tmp_theme_path, cx).unwrap();
    });
    hot_ui::HotRegistry::global().reset_for_test();
    let _ = hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/inspector.rs",
        INSPECTOR_V2_SRC,
    )
    .unwrap();
    let (fresh_window, _fresh_app) = open_meridian(&mut cx);
    capture_frame(
        &mut cx,
        fresh_window,
        &before_dir.join("02_after_edit1_relaunch_reset.png"),
    );
    cx.update_window(fresh_window, |_, window, _| window.remove_window())
        .unwrap();
    let _ = std::fs::remove_file(&tmp_theme_path);

    let storyboard = Storyboard {
        app: "MERIDIAN Spatial OS — GPUI + hot-ui Flagship Showcase".into(),
        resolution: format!("{WIDTH:.0}x{HEIGHT:.0}"),
        fps: FPS,
        total_frames: TOTAL_FRAMES,
        duration_sec: TOTAL_FRAMES as f64 / f64::from(FPS),
        after_hot_ui_dir: after_dir.display().to_string(),
        before_cargo_dir: before_dir.display().to_string(),
        beats: vec![
            StoryboardBeat {
                id: "01-baseline".into(),
                title: "Obsidian Cyan Baseline + Live 3D Orbit".into(),
                start_frame: 0,
                end_frame: 59,
                start_sec: 0.0,
                end_sec: 2.0,
                hot_ui_generation: 0,
                measured_ms: 0.0,
                caption: "Pure Rust + GPUI — 3D Orbital Terrain + Live Inputs (gen #0)".into(),
                narration: "Meet Meridian: a native Rust GPUI 3D telemetry studio with live search and flight command inputs.".into(),
            },
            StoryboardBeat {
                id: "02-reload-inspector".into(),
                title: "Live Hot-Reload #1: Inspector Hero Card Upgrade".into(),
                start_frame: 60,
                end_frame: 134,
                start_sec: 2.0,
                end_sec: 4.5,
                hot_ui_generation: reload1_gen,
                measured_ms: reload1_ms,
                caption: format!("Save inspector.rs → repainted in {reload1_ms:.1}ms · 3D camera & inputs untouched"),
                narration: "Edit Rust UI code and hit Save. The inspector upgrades in milliseconds while the 3D terrain keeps orbiting and both typed inputs stay intact.".into(),
            },
            StoryboardBeat {
                id: "03-reload-keyed-state".into(),
                title: "Live Hot-Reload #2: New Keyed State Toggle + Comms Restyle".into(),
                start_frame: 135,
                end_frame: 209,
                start_sec: 4.5,
                end_sec: 7.0,
                hot_ui_generation: reload2_gen,
                measured_ms: reload2_ms,
                caption: format!("Add new use_keyed_state toggle + restyle Comms ({reload2_ms:.1}ms) · Click HIGH-GAIN BOOST ON"),
                narration: "Add brand-new local state (`HIGH-GAIN BOOST`) and restyle the command box without recompiling — half-typed commands survive every move.".into(),
            },
            StoryboardBeat {
                id: "04-lkg-fault-recovery".into(),
                title: "Live Hot-Reload #3: Mid-Save Syntax Error LKG Recovery".into(),
                start_frame: 210,
                end_frame: 269,
                start_sec: 7.0,
                end_sec: 9.0,
                hot_ui_generation: reload2_gen,
                measured_ms: 0.0,
                caption: format!("Broken Rust syntax ({reload3_err_loc}) → Zero crash · Last-Known-Good stays live"),
                narration: "Save half-typed broken syntax? hot-ui never crashes or flashes blank — Last-Known-Good keeps rendering while the HUD pinpoints line and column.".into(),
            },
            StoryboardBeat {
                id: "05-recovery-and-themes".into(),
                title: "Live Hot-Reload #4: Instant Recovery + Live JSON Theme Swaps".into(),
                start_frame: 270,
                end_frame: 359,
                start_sec: 9.0,
                end_sec: 12.0,
                hot_ui_generation: reload4_gen,
                measured_ms: solaris_ms.max(alabaster_ms),
                caption: format!(
                    "Recovered ({reload4_ms:.1}ms) · hot-theme.json → Solaris ({solaris_ms:.2}ms) → Alabaster ({alabaster_ms:.2}ms)"
                ),
                narration: "Fix the typo to recover instantly, then live-swap hot-theme.json across Obsidian Cyan, Solaris Amber, and Alabaster Lab mid-orbit.".into(),
            },
        ],
        before_stills: vec![
            BeforeStill {
                file: "01_initial_obsidian.png".into(),
                title: "Initial Obsidian Cyan (mid-orbit, both inputs typed)".into(),
                notes: "Frame 59 right before edit #1.".into(),
            },
            BeforeStill {
                file: "02_after_edit1_relaunch_reset.png".into(),
                title: "Traditional Cargo Rebuild + Relaunch (state lost!)".into(),
                notes: "Camera yaw reset to default and both typed inputs wiped empty on relaunch.".into(),
            },
            BeforeStill {
                file: "03_after_edit2.png".into(),
                title: "After Edit #2 (HIGH-GAIN BOOST active + luminous comms)".into(),
                notes: "All state preserved across hot-reloads.".into(),
            },
            BeforeStill {
                file: "04_solaris_amber.png".into(),
                title: "Solaris Amber Theme (live JSON reload)".into(),
                notes: "Full desktop chrome + 3D terrain palette swapped mid-orbit.".into(),
            },
            BeforeStill {
                file: "05_alabaster_light.png".into(),
                title: "Alabaster Lab Light Theme (live JSON reload)".into(),
                notes: "Daylight aerospace light theme swapped mid-orbit.".into(),
            },
        ],
    };

    let sb_path = captures_root.join("storyboard.json");
    std::fs::write(&sb_path, serde_json::to_string_pretty(&storyboard).unwrap()).unwrap();
    println!("Done! Storyboard written to {}", sb_path.display());
}
