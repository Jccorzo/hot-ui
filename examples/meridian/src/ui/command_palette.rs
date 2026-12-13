//! `Cmd+K` Command Palette powered by `gpui_kit::component::command::{Command, CommandState}`.
//! Searches all 5 workspaces, 3 sectors, 19 ground beacons, 3 satellites, 4 camera presets,
//! 3 themes, and mission actions.

use std::rc::Rc;

use gpui_kit::component::command::{Command, CommandGroup, CommandItem, CommandState};
use gpui_kit::component::{IndexPath, Sizable as _};
use gpui_kit::{
    AnyElement, App, Entity, FontWeight, InteractiveElement as _, IntoElement as _,
    MouseButton, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div, px,
};
use nucleo_matcher::pattern::{AtomKind, CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};

use crate::icons::MeridianIcon;
use crate::model::{CameraPreset, MissionState, SectorId, WorkspaceTab};
use crate::theme::{self, ThemePreset};

/// Ranks beacon callsigns against a fuzzy command query using [`nucleo_matcher`].
pub fn fuzzy_rank_beacons(query: &str, labels: &[String]) -> Vec<(usize, u32)> {
    let q = query.trim();
    if q.is_empty() {
        return (0..labels.len()).map(|i| (i, 100)).collect();
    }
    let mut matcher = Matcher::new(Config::DEFAULT);
    let pattern = Pattern::new(q, CaseMatching::Ignore, Normalization::Smart, AtomKind::Fuzzy);
    let mut buf = Vec::new();
    let mut scored: Vec<(usize, u32)> = labels
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            buf.clear();
            pattern
                .score(Utf32Str::new(s, &mut buf), &mut matcher)
                .map(|score| (i, score))
        })
        .collect();
    scored.sort_by_key(|a| std::cmp::Reverse(a.1));
    scored
}

/// Action emitted when a command palette entry is confirmed.
#[derive(Clone, Debug)]
pub enum PaletteCommand {
    Workspace(WorkspaceTab),
    Sector(SectorId),
    Beacon(String),
    Satellite(usize),
    Camera(CameraPreset),
    Theme(ThemePreset),
    ToggleOrbit,
    OpenManeuverModal,
    ToggleAlertsDrawer,
    PingBeacon,
}

/// Renders the centered modal `Cmd+K` Command Palette overlay.
pub fn render_command_palette(
    state: &MissionState,
    cmd_state: &Entity<CommandState>,
    on_execute: impl Fn(PaletteCommand, &mut Window, &mut App) + 'static,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
    cx: &App,
) -> AnyElement {
    let t = theme::current(cx);
    let mono = theme::mono_font();

    // Build flat lookup table matching `(section, row)` of each CommandGroup below
    let mut sections: Vec<Vec<PaletteCommand>> = Vec::new();

    // Group 0: Workspaces (5)
    let mut g_ws = CommandGroup::new().label("Workspaces");
    let mut s_ws = Vec::new();
    for ws in WorkspaceTab::ALL {
        g_ws = g_ws.item(
            CommandItem::new()
                .label(format!("Switch to {} Workspace", ws.label()))
                .icon(MeridianIcon::Columns2.icon().xsmall())
                .checked(state.active_workspace == ws)
                .keywords(["workspace", "tab", ws.label()]),
        );
        s_ws.push(PaletteCommand::Workspace(ws));
    }
    sections.push(s_ws);

    // Group 1: Mission Actions (4)
    let g_act = CommandGroup::new()
        .label("Flight Operations")
        .item(
            CommandItem::new()
                .label("Open Delta-V Maneuver Planner…")
                .icon(MeridianIcon::Sliders.icon().xsmall())
                .keywords(["burn", "delta-v", "maneuver", "orbit"]),
        )
        .item(
            CommandItem::new()
                .label("Toggle Incident & Alert Triage Drawer")
                .icon(MeridianIcon::AlertTriangle.icon().xsmall())
                .keywords(["alerts", "incidents", "triage", "errors"]),
        )
        .item(
            CommandItem::new()
                .label("Ping Selected Ground Beacon")
                .icon(MeridianIcon::Zap.icon().xsmall())
                .keywords(["ping", "uplink", "telemetry", "beacon"]),
        )
        .item(
            CommandItem::new()
                .label(if state.playing {
                    "Pause Orbital Simulation"
                } else {
                    "Resume Orbital Simulation"
                })
                .icon(MeridianIcon::Play.icon().xsmall())
                .keywords(["play", "pause", "orbit", "time"]),
        );
    sections.push(vec![
        PaletteCommand::OpenManeuverModal,
        PaletteCommand::ToggleAlertsDrawer,
        PaletteCommand::PingBeacon,
        PaletteCommand::ToggleOrbit,
    ]);

    // Group 2: Sectors (3)
    let mut g_sec = CommandGroup::new().label("Planetary Sectors");
    let mut s_sec = Vec::new();
    for sec in SectorId::ALL {
        g_sec = g_sec.item(
            CommandItem::new()
                .label(format!("{} — {}", sec.code(), sec.subtitle()))
                .icon(MeridianIcon::Map.icon().xsmall())
                .checked(state.active_sector == sec)
                .keywords(["sector", sec.code(), sec.subtitle()]),
        );
        s_sec.push(PaletteCommand::Sector(sec));
    }
    sections.push(s_sec);

    // Group 3: Satellites (3)
    let mut g_sat = CommandGroup::new().label("Orbiting Satellites");
    let mut s_sat = Vec::new();
    for (ix, sat) in state.satellites.iter().enumerate() {
        g_sat = g_sat.item(
            CommandItem::new()
                .label(format!("{} — {} ({} km)", sat.id, sat.role, sat.altitude_km))
                .icon(MeridianIcon::Globe.icon().xsmall())
                .checked(state.selected_sat_idx == ix)
                .keywords(["satellite", "orbit", "rf", sat.id.as_str()]),
        );
        s_sat.push(PaletteCommand::Satellite(ix));
    }
    sections.push(s_sat);

    // Group 4: Ground Beacons (19)
    let mut g_bcn = CommandGroup::new().label("Ground Telemetry Beacons");
    let mut s_bcn = Vec::new();
    for b in &state.beacons {
        g_bcn = g_bcn.item(
            CommandItem::new()
                .label(format!("{} · {} ({})", b.id, b.name, b.sector.code()))
                .icon(MeridianIcon::Pin.icon().xsmall())
                .checked(b.id == state.selected_beacon_id)
                .keywords(["beacon", b.id.as_str(), b.name.as_str(), b.sector.code()]),
        );
        s_bcn.push(PaletteCommand::Beacon(b.id.clone()));
    }
    sections.push(s_bcn);

    // Group 5: Camera Presets (4)
    let mut g_cam = CommandGroup::new().label("3D Camera Presets");
    let mut s_cam = Vec::new();
    for preset in CameraPreset::ALL {
        g_cam = g_cam.item(
            CommandItem::new()
                .label(format!("Camera: {}", preset.label()))
                .icon(MeridianIcon::Eye.icon().xsmall())
                .checked(state.active_preset == preset)
                .keywords(["camera", "view", preset.label()]),
        );
        s_cam.push(PaletteCommand::Camera(preset));
    }
    sections.push(s_cam);

    // Group 6: Themes (3)
    let mut g_th = CommandGroup::new().label("Themes (hot-theme.json)");
    let mut s_th = Vec::new();
    for preset in [ThemePreset::Obsidian, ThemePreset::Solaris, ThemePreset::Alabaster] {
        g_th = g_th.item(
            CommandItem::new()
                .label(format!("Theme: {}", preset.label()))
                .icon(MeridianIcon::Palette.icon().xsmall())
                .checked(t.preset == preset)
                .keywords(["theme", "palette", preset.label()]),
        );
        s_th.push(PaletteCommand::Theme(preset));
    }
    sections.push(s_th);

    let sections = Rc::new(sections);
    let on_exec = Rc::new(on_execute);
    let on_close_rc = Rc::new(on_close);
    let on_close_bg = on_close_rc.clone();
    let on_close_cancel = on_close_rc.clone();

    let cmd = Command::new(cmd_state)
        .placeholder("Search 41 beacons, satellites, workspaces, themes, burns…")
        .highlight_matches(true)
        .max_h(px(420.))
        .group(g_ws)
        .group(g_act)
        .group(g_sec)
        .group(g_sat)
        .group(g_bcn)
        .group(g_cam)
        .group(g_th)
        .on_confirm({
            let sections = sections.clone();
            let on_exec = on_exec.clone();
            let on_close_exec = on_close_rc.clone();
            move |ix: IndexPath, window, cx| {
                if let Some(action) = sections
                    .get(ix.section)
                    .and_then(|sec| sec.get(ix.row))
                    .cloned()
                {
                    on_exec(action, window, cx);
                }
                on_close_exec(window, cx);
            }
        })
        .on_cancel(move |window, cx| {
            on_close_cancel(window, cx);
        });

    div()
        .id("meridian-command-palette-backdrop")
        .test_support()
        .role(Role::Dialog)
        .aria_label("Meridian Command Palette")
        .absolute()
        .inset_0()
        .flex()
        .items_start()
        .justify_center()
        .pt(px(86.))
        .bg(t.canvas.opacity(0.66))
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            on_close_bg(window, cx);
        })
        .child(
            div()
                .id("meridian-command-palette-card")
                .test_support()
                .occlude()
                .w(px(580.))
                .rounded(t.radius_card)
                .bg(t.panel)
                .border_1()
                .border_color(t.accent_border)
                .shadow_2xl()
                .overflow_hidden()
                .on_mouse_down(MouseButton::Left, |_, _, _| {})
                .child(
                    div()
                        .px_3()
                        .py_2()
                        .bg(t.topbar)
                        .border_b_1()
                        .border_color(t.border_subtle)
                        .font_family(mono)
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.accent_bright)
                        .child("MERIDIAN COMMAND PALETTE · CMD+K · ESC TO CLOSE"),
                )
                .child(cmd),
        )
        .into_any_element()
}
