//! Workspace 8 — **Launch Readiness & DSN Terminal**:
//! Combines a live [`alacritty_terminal::Term`] ANSI/VT100 Ground-Station Telemetry Console,
//! a [`plotters`] SVG Telemetry Report exporter, and the GPU-accelerated Launch Readiness Bench
//! (`InspectorReadinessBench`).

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, FontWeight, IntoElement, ParentElement as _, Render, Role,
    Styled as _, TestSupportExt as _, Window, div, prelude::*, px,
};

use crate::hot_bridge::{UiCallback, UiSlots};
use crate::icons::MeridianIcon;
use crate::model::{LaunchControlAction, LaunchControlProps, MissionState};
use crate::terminal_sim::{DsnTerminal, RenderedTermLine, TermTone};
use crate::theme;

/// Live GPUI view rendering the [`alacritty_terminal::Term`] ANSI screen buffer.
pub struct DsnTerminalView {
    terminal: DsnTerminal,
    lines: Vec<RenderedTermLine>,
}

impl DsnTerminalView {
    pub fn new(state: &MissionState) -> Self {
        let terminal = DsnTerminal::new(state);
        let lines = terminal.snapshot_lines();
        Self { terminal, lines }
    }

    pub fn execute(&mut self, cmd: &str, state: &MissionState, cx: &mut Context<Self>) {
        self.terminal.execute(cmd, state);
        self.lines = self.terminal.snapshot_lines();
        cx.notify();
    }

    pub fn command_count(&self) -> usize {
        self.terminal.command_count()
    }
}

impl Render for DsnTerminalView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::current(cx);
        let mono = theme::mono_font();

        let mut rows = v_flex().w_full().gap(px(3.));
        for (ix, line) in self.lines.iter().enumerate() {
            let fg = match line.tone {
                TermTone::Cyan => t.accent_bright,
                TermTone::Green => t.nominal,
                TermTone::Amber => t.caution,
                TermTone::Coral => t.anomaly,
                TermTone::Dim => t.text_dim,
                TermTone::Default => t.text_secondary,
            };
            rows = rows.child(
                div()
                    .id(("dsn-term-line", ix))
                    .font_family(mono.clone())
                    .text_size(px(10.5))
                    .text_color(fg)
                    .child(line.text.clone()),
            );
        }

        div()
            .id("dsn-terminal-buffer")
            .test_support()
            .size_full()
            .p_3()
            .bg(t.scene_bg)
            .overflow_y_scrollbar()
            .child(rows)
    }
}

/// Hot-reloadable chrome for Workspace 8 (**Launch Readiness & DSN Terminal**).
#[hot_ui::hot_ui]
pub fn render_launch_control(
    props: &LaunchControlProps,
    slots: &mut UiSlots,
    on_action: UiCallback<LaunchControlAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono = theme::mono_font();

    let run_cb = on_action.clone();
    let export_cb = on_action.clone();
    let status_cb = on_action.clone();
    let eph_cb = on_action.clone();
    let beacons_cb = on_action.clone();
    let alerts_cb = on_action;

    h_flex()
        .id("meridian-launch-control")
        .test_support()
        .role(Role::Region)
        .aria_label("Launch Readiness and DSN Terminal Workspace")
        .size_full()
        .p_3()
        .gap_3()
        .bg(t.canvas)
        .font_family(ui_font)
        // Left: Live Alacritty VT100 DSN Terminal + Quick Commands + Plotters SVG Exporter
        .child(
            v_flex()
                .w(px(560.))
                .flex_none()
                .h_full()
                .gap_3()
                // Live DSN Terminal Card
                .child(
                    v_flex()
                        .flex_1()
                        .min_h_0()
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
                                .border_b_1()
                                .border_color(t.border_subtle)
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(MeridianIcon::Terminal.icon().xsmall().text_color(t.accent_bright))
                                        .child(
                                            div()
                                                .font_family(mono.clone())
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text)
                                                .child("DSN TELEMETRY SHELL (ALACRITTY VT100)"),
                                        ),
                                )
                                .child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.nominal)
                                        .child(format!("{} cmds · {}", props.command_count, props.sector_code)),
                                ),
                        )
                        // Quick shell preset buttons
                        .child(
                            h_flex()
                                .px_3()
                                .py_1p5()
                                .gap_1p5()
                                .border_b_1()
                                .border_color(t.border_subtle)
                                .bg(t.card)
                                .child(
                                    div()
                                        .id("dsn-quick-status")
                                        .test_support()
                                        .role(Role::Button)
                                        .px_2()
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .cursor_pointer()
                                        .bg(t.card_elevated)
                                        .border_1()
                                        .border_color(t.border)
                                        .font_family(mono.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.accent_bright)
                                        .on_click(move |_, window, cx| {
                                            status_cb.emit(
                                                LaunchControlAction::QuickTermCommand("status".into()),
                                                window,
                                                cx,
                                            );
                                        })
                                        .child("status"),
                                )
                                .child(
                                    div()
                                        .id("dsn-quick-ephemeris")
                                        .test_support()
                                        .role(Role::Button)
                                        .px_2()
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .cursor_pointer()
                                        .bg(t.card_elevated)
                                        .border_1()
                                        .border_color(t.border)
                                        .font_family(mono.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.text)
                                        .on_click(move |_, window, cx| {
                                            eph_cb.emit(
                                                LaunchControlAction::QuickTermCommand("ephemeris".into()),
                                                window,
                                                cx,
                                            );
                                        })
                                        .child("ephemeris"),
                                )
                                .child(
                                    div()
                                        .id("dsn-quick-beacons")
                                        .test_support()
                                        .role(Role::Button)
                                        .px_2()
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .cursor_pointer()
                                        .bg(t.card_elevated)
                                        .border_1()
                                        .border_color(t.border)
                                        .font_family(mono.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.text)
                                        .on_click(move |_, window, cx| {
                                            beacons_cb.emit(
                                                LaunchControlAction::QuickTermCommand("beacons".into()),
                                                window,
                                                cx,
                                            );
                                        })
                                        .child("beacons"),
                                )
                                .child(
                                    div()
                                        .id("dsn-quick-alerts")
                                        .test_support()
                                        .role(Role::Button)
                                        .px_2()
                                        .py(px(2.))
                                        .rounded(px(4.))
                                        .cursor_pointer()
                                        .bg(t.card_elevated)
                                        .border_1()
                                        .border_color(t.border)
                                        .font_family(mono.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.caution)
                                        .on_click(move |_, window, cx| {
                                            alerts_cb.emit(
                                                LaunchControlAction::QuickTermCommand("alerts".into()),
                                                window,
                                                cx,
                                            );
                                        })
                                        .child("alerts"),
                                ),
                        )
                        // Live VT100 Cell Grid Slot
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .when_some(slots.try_take("dsn_terminal"), |d, el| d.child(el)),
                        )
                        // Terminal Command Input Bar
                        .child(
                            h_flex()
                                .p_2()
                                .gap_2()
                                .items_center()
                                .bg(t.card)
                                .border_t_1()
                                .border_color(t.border_subtle)
                                .child(
                                    div()
                                        .flex_1()
                                        .px_2()
                                        .py(px(3.))
                                        .rounded(px(5.))
                                        .bg(t.input_bg)
                                        .border_1()
                                        .border_color(t.border_subtle)
                                        .when_some(slots.try_take("dsn_term_input"), |d, el| {
                                            d.child(el)
                                        }),
                                )
                                .child(
                                    h_flex()
                                        .id("dsn-run-cmd-btn")
                                        .test_support()
                                        .role(Role::Button)
                                        .aria_label("Execute DSN shell command")
                                        .px_2p5()
                                        .py(px(5.))
                                        .gap_1()
                                        .items_center()
                                        .rounded(px(5.))
                                        .cursor_pointer()
                                        .bg(t.accent_wash)
                                        .border_1()
                                        .border_color(t.accent_border)
                                        .on_click(move |_, window, cx| {
                                            run_cb.emit(LaunchControlAction::SubmitTermCommand, window, cx);
                                        })
                                        .child(MeridianIcon::Send.icon().xsmall().text_color(t.accent_bright))
                                        .child(
                                            div()
                                                .font_family(mono.clone())
                                                .text_size(px(10.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent_bright)
                                                .child("RUN"),
                                        ),
                                ),
                        ),
                )
                // Plotters SVG Telemetry Export Card
                .child(
                    h_flex()
                        .p_3()
                        .gap_3()
                        .items_center()
                        .justify_between()
                        .rounded(t.radius_card)
                        .bg(t.panel)
                        .border_1()
                        .border_color(t.border)
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text)
                                        .child("PLOTTERS VECTOR SVG TELEMETRY EXPORTER"),
                                )
                                .child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.text_dim)
                                        .child(props.svg_export_status.clone()),
                                ),
                        )
                        .child(
                            h_flex()
                                .id("dsn-export-svg-btn")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Generate Plotters SVG telemetry report")
                                .px_3()
                                .py_1p5()
                                .gap_1p5()
                                .items_center()
                                .rounded(t.radius_control)
                                .cursor_pointer()
                                .bg(t.accent_wash)
                                .border_1()
                                .border_color(t.accent_border)
                                .on_click(move |_, window, cx| {
                                    export_cb.emit(LaunchControlAction::ExportSvgReport, window, cx);
                                })
                                .child(MeridianIcon::FileText.icon().xsmall().text_color(t.accent_bright))
                                .child(
                                    div()
                                        .font_family(mono)
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.accent_bright)
                                        .child("Export SVG"),
                                ),
                        ),
                ),
        )
        // Right: Compiled GPU-Accelerated Launch & Telemetry Readiness Bench (from inspector.rs)
        .child(
            div()
                .id("launch-readiness-bench-slot")
                .test_support()
                .flex_1()
                .min_w_0()
                .h_full()
                .rounded(t.radius_card)
                .bg(t.panel)
                .border_1()
                .border_color(t.border)
                .overflow_hidden()
                .when_some(slots.try_take("readiness_bench"), |d, el| d.child(el)),
        )
        .into_any_element()
}
