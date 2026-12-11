//! Top aerospace command bar (`#[hot_ui::hot_ui]`): brand emblem, 5-workspace tab switcher,
//! sector switcher, camera preset segmented control, Cmd+K / Alerts / Burn triggers, MET clock,
//! and theme palette selector.

use gpui_kit::component::{Sizable as _, h_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, Role, TestSupportExt as _, Window, div, prelude::*, px,
};

use crate::hot_bridge::UiCallback;
use crate::icons::MeridianIcon;
use crate::model::{CameraPreset, SectorId, TopBarAction, TopBarProps, WorkspaceTab};
use crate::theme::{self, ThemePreset};

#[hot_ui::hot_ui]
pub fn render_top_bar(
    props: &TopBarProps,
    on_action: UiCallback<TopBarAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let workspaces = [
        (WorkspaceTab::Spatial3D, "ws-spatial", "3D"),
        (WorkspaceTab::TelemetryMatrix, "ws-matrix", "Matrix"),
        (WorkspaceTab::FlightPlan, "ws-flight-plan", "Plan"),
        (WorkspaceTab::RfLab, "ws-rf-lab", "RF"),
        (WorkspaceTab::MissionOps, "ws-mission-ops", "Ops"),
        (WorkspaceTab::BusSim, "ws-bus-sim", "Bus"),
        (WorkspaceTab::LaunchDsn, "ws-launch-dsn", "DSN"),
        (WorkspaceTab::Settings, "ws-settings", "Cfg"),
    ];

    let mut ws_tabs = h_flex()
        .id("workspace-tabs")
        .test_support()
        .items_center()
        .gap_0p5()
        .p(px(2.))
        .rounded(t.radius_control)
        .bg(t.input_bg)
        .border_1()
        .border_color(t.border_subtle);

    for (tab, id, label) in workspaces {
        let active = props.active_workspace == tab;
        let cb = on_action.clone();
        ws_tabs = ws_tabs.child(
            div()
                .id(id)
                .test_support()
                .role(Role::Tab)
                .aria_label(format!("Switch to {label} workspace"))
                .px_2()
                .py(px(4.))
                .rounded(px(5.))
                .cursor_pointer()
                .text_size(px(10.5))
                .font_weight(if active {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
                .bg(if active {
                    t.accent_wash
                } else {
                    theme::no_fill()
                })
                .border_1()
                .border_color(if active {
                    t.accent_border
                } else {
                    theme::no_fill()
                })
                .text_color(if active {
                    t.accent_bright
                } else {
                    t.text_dim
                })
                .hover(move |s| s.bg(t.card_hover))
                .on_click(move |_, window, cx| {
                    cb.emit(TopBarAction::SelectWorkspace(tab), window, cx);
                })
                .child(label),
        );
    }

    let sec_olympus = on_action.clone();
    let sec_arcadia = on_action.clone();
    let sec_valles = on_action.clone();

    let cam_orbit = on_action.clone();
    let cam_iso = on_action.clone();
    let cam_top = on_action.clone();
    let cam_polar = on_action.clone();

    let th_obsidian = on_action.clone();
    let th_solaris = on_action.clone();
    let th_alabaster = on_action.clone();

    let cmd_cb = on_action.clone();
    let alerts_cb = on_action.clone();
    let burn_cb = on_action.clone();

    let is_olympus = props.active_sector == SectorId::Olympus1;
    let is_arcadia = props.active_sector == SectorId::Arcadia7;
    let is_valles = props.active_sector == SectorId::Valles03;

    let is_orbit = props.active_preset == CameraPreset::Orbit;
    let is_iso = props.active_preset == CameraPreset::Isometric;
    let is_top = props.active_preset == CameraPreset::TopDown;
    let is_polar = props.active_preset == CameraPreset::Polar;

    let is_obsidian = props.active_theme == ThemePreset::Obsidian;
    let is_solaris = props.active_theme == ThemePreset::Solaris;
    let is_alabaster = props.active_theme == ThemePreset::Alabaster;

    h_flex()
        .id("meridian-top-bar")
        .test_support()
        .role(Role::Banner)
        .aria_label("Meridian Command Bar")
        .w_full()
        .h(px(46.))
        .px_2p5()
        .gap_2()
        .items_center()
        .justify_between()
        .bg(t.topbar)
        .border_b_1()
        .border_color(t.border)
        .font_family(ui_font)
        // Left: Brand emblem + 5-Workspace Switcher + Sector Switcher
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_center()
                                .size(px(22.))
                                .rounded(px(6.))
                                .bg(t.accent_wash)
                                .border_1()
                                .border_color(t.accent_border)
                                .child(
                                    MeridianIcon::Globe
                                        .icon()
                                        .xsmall()
                                        .text_color(t.accent_bright),
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(12.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text)
                                .child("MERIDIAN"),
                        ),
                )
                .child(div().w(px(1.)).h(px(18.)).bg(t.border))
                .child(ws_tabs)
                .child(
                    h_flex()
                        .id("sector-switcher")
                        .test_support()
                        .items_center()
                        .gap_0p5()
                        .p(px(2.))
                        .rounded(t.radius_control)
                        .bg(t.input_bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .child(
                            div()
                                .id("sector-olympus")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Select sector OLYMPUS-1")
                                .px_2()
                                .py(px(4.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .bg(if is_olympus {
                                    t.card_elevated
                                } else {
                                    theme::no_fill()
                                })
                                .text_color(if is_olympus { t.text } else { t.text_dim })
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(move |_, window, cx| {
                                    sec_olympus.emit(
                                        TopBarAction::SelectSector(SectorId::Olympus1),
                                        window,
                                        cx,
                                    );
                                })
                                .child("OLYMPUS-1"),
                        )
                        .child(
                            div()
                                .id("sector-arcadia")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Select sector ARCADIA-7")
                                .px_2()
                                .py(px(4.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .bg(if is_arcadia {
                                    t.card_elevated
                                } else {
                                    theme::no_fill()
                                })
                                .text_color(if is_arcadia { t.text } else { t.text_dim })
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(move |_, window, cx| {
                                    sec_arcadia.emit(
                                        TopBarAction::SelectSector(SectorId::Arcadia7),
                                        window,
                                        cx,
                                    );
                                })
                                .child("ARCADIA-7"),
                        )
                        .child(
                            div()
                                .id("sector-valles")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Select sector VALLES-03")
                                .px_2()
                                .py(px(4.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .bg(if is_valles {
                                    t.card_elevated
                                } else {
                                    theme::no_fill()
                                })
                                .text_color(if is_valles { t.text } else { t.text_dim })
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(move |_, window, cx| {
                                    sec_valles.emit(
                                        TopBarAction::SelectSector(SectorId::Valles03),
                                        window,
                                        cx,
                                    );
                                })
                                .child("VALLES-03"),
                        ),
                ),
        )
        // Center: Compact Camera Presets
        .child(
            h_flex()
                .id("camera-presets")
                .test_support()
                .items_center()
                .gap_0p5()
                .p(px(2.))
                .rounded(t.radius_control)
                .bg(t.input_bg)
                .border_1()
                .border_color(t.border_subtle)
                .child(
                    div()
                        .id("cam-orbit")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Orbit camera preset")
                        .px_1p5()
                        .py(px(4.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .bg(if is_orbit {
                            t.card_elevated
                        } else {
                            theme::no_fill()
                        })
                        .text_color(if is_orbit { t.text } else { t.text_dim })
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            cam_orbit.emit(
                                TopBarAction::SelectCamera(CameraPreset::Orbit),
                                window,
                                cx,
                            );
                        })
                        .child("Orbit"),
                )
                .child(
                    div()
                        .id("cam-iso")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Isometric camera preset")
                        .px_1p5()
                        .py(px(4.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .bg(if is_iso {
                            t.card_elevated
                        } else {
                            theme::no_fill()
                        })
                        .text_color(if is_iso { t.text } else { t.text_dim })
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            cam_iso.emit(
                                TopBarAction::SelectCamera(CameraPreset::Isometric),
                                window,
                                cx,
                            );
                        })
                        .child("Iso"),
                )
                .child(
                    div()
                        .id("cam-top")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("TopDown camera preset")
                        .px_1p5()
                        .py(px(4.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .bg(if is_top {
                            t.card_elevated
                        } else {
                            theme::no_fill()
                        })
                        .text_color(if is_top { t.text } else { t.text_dim })
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            cam_top.emit(
                                TopBarAction::SelectCamera(CameraPreset::TopDown),
                                window,
                                cx,
                            );
                        })
                        .child("Top"),
                )
                .child(
                    div()
                        .id("cam-polar")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Polar camera preset")
                        .px_1p5()
                        .py(px(4.))
                        .rounded(px(5.))
                        .cursor_pointer()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .bg(if is_polar {
                            t.card_elevated
                        } else {
                            theme::no_fill()
                        })
                        .text_color(if is_polar { t.text } else { t.text_dim })
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            cam_polar.emit(
                                TopBarAction::SelectCamera(CameraPreset::Polar),
                                window,
                                cx,
                            );
                        })
                        .child("Polar"),
                ),
        )
        // Right: Cmd+K, Burn, Alerts badge + MET Clock + Theme Switcher
        .child(
            h_flex()
                .items_center()
                .gap_1p5()
                .child(
                    h_flex()
                        .id("topbar-cmd-palette-btn")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Open Command Palette")
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py(px(4.))
                        .rounded(t.radius_control)
                        .cursor_pointer()
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border_subtle)
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            cmd_cb.emit(TopBarAction::OpenCommandPalette, window, cx);
                        })
                        .child(MeridianIcon::Search.icon().xsmall().text_color(t.text_dim))
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child("⌘K"),
                        ),
                )
                .child(
                    h_flex()
                        .id("topbar-maneuver-btn")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Open Delta-V Maneuver Planner")
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py(px(4.))
                        .rounded(t.radius_control)
                        .cursor_pointer()
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border_subtle)
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            burn_cb.emit(TopBarAction::OpenManeuverModal, window, cx);
                        })
                        .child(MeridianIcon::Sliders.icon().xsmall().text_color(t.accent))
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text_secondary)
                                .child("Δv"),
                        ),
                )
                .child(
                    h_flex()
                        .id("topbar-alerts-btn")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Toggle Incident Alerts Drawer")
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py(px(4.))
                        .rounded(t.radius_control)
                        .cursor_pointer()
                        .bg(if props.unacked_alerts > 0 {
                            t.anomaly_wash
                        } else {
                            t.card
                        })
                        .border_1()
                        .border_color(if props.unacked_alerts > 0 {
                            t.anomaly.opacity(0.55)
                        } else {
                            t.border_subtle
                        })
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            alerts_cb.emit(TopBarAction::ToggleAlertsDrawer, window, cx);
                        })
                        .child(MeridianIcon::AlertTriangle.icon().xsmall().text_color(
                            if props.unacked_alerts > 0 {
                                t.anomaly
                            } else {
                                t.text_dim
                            },
                        ))
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(if props.unacked_alerts > 0 {
                                    t.anomaly
                                } else {
                                    t.text_dim
                                })
                                .child(format!("{}", props.unacked_alerts)),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_1()
                        .px_2()
                        .py(px(4.))
                        .rounded(t.radius_control)
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border_subtle)
                        .child(
                            div()
                                .size(px(6.))
                                .rounded_full()
                                .bg(if props.playing { t.nominal } else { t.caution }),
                        )
                        .child(
                            div()
                                .font_family(mono_font)
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text)
                                .child(props.met_clock.clone()),
                        ),
                )
                .child(
                    h_flex()
                        .id("theme-switcher")
                        .test_support()
                        .items_center()
                        .gap_0p5()
                        .p(px(2.))
                        .rounded(t.radius_control)
                        .bg(t.input_bg)
                        .border_1()
                        .border_color(t.border_subtle)
                        .child(
                            div()
                                .id("theme-obsidian")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Obsidian Cyan theme")
                                .px_1p5()
                                .py(px(4.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .text_size(px(10.))
                                .font_weight(FontWeight::MEDIUM)
                                .bg(if is_obsidian {
                                    t.accent_wash
                                } else {
                                    theme::no_fill()
                                })
                                .text_color(if is_obsidian {
                                    t.accent_bright
                                } else {
                                    t.text_dim
                                })
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(move |_, window, cx| {
                                    th_obsidian.emit(
                                        TopBarAction::SelectTheme(ThemePreset::Obsidian),
                                        window,
                                        cx,
                                    );
                                })
                                .child("Obsidian"),
                        )
                        .child(
                            div()
                                .id("theme-solaris")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Solaris Amber theme")
                                .px_1p5()
                                .py(px(4.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .text_size(px(10.))
                                .font_weight(FontWeight::MEDIUM)
                                .bg(if is_solaris {
                                    t.accent_wash
                                } else {
                                    theme::no_fill()
                                })
                                .text_color(if is_solaris {
                                    t.accent_bright
                                } else {
                                    t.text_dim
                                })
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(move |_, window, cx| {
                                    th_solaris.emit(
                                        TopBarAction::SelectTheme(ThemePreset::Solaris),
                                        window,
                                        cx,
                                    );
                                })
                                .child("Solaris"),
                        )
                        .child(
                            div()
                                .id("theme-alabaster")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Alabaster Lab light theme")
                                .px_1p5()
                                .py(px(4.))
                                .rounded(px(5.))
                                .cursor_pointer()
                                .text_size(px(10.))
                                .font_weight(FontWeight::MEDIUM)
                                .bg(if is_alabaster {
                                    t.accent_wash
                                } else {
                                    theme::no_fill()
                                })
                                .text_color(if is_alabaster {
                                    t.accent_bright
                                } else {
                                    t.text_dim
                                })
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(move |_, window, cx| {
                                    th_alabaster.emit(
                                        TopBarAction::SelectTheme(ThemePreset::Alabaster),
                                        window,
                                        cx,
                                    );
                                })
                                .child("Alabaster"),
                        ),
                ),
        )
        .into_any_element()
}
