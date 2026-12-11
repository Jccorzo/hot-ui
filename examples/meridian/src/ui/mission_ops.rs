//! Workspace 6 — **Mission Ops & Telemetry Archive**:
//! Combines a live `rusqlite` SQLite Query Studio (`DataTable`), a real CCSDS 133.0-B-2 Space
//! Packet Dissector with `regex` filtering & hex/ASCII dump, a Markdown Flight Rules & Runbooks
//! viewer (`gpui_kit::component::text::TextView::markdown`), and an Orbital Schedule `Calendar`.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::table::{Column, TableDelegate, TableState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Div, FontWeight, IntoElement, ParentElement as _, Role, SharedString,
    Stateful, Styled as _, TestSupportExt as _, Window, div, prelude::*, px,
};

use crate::archive::{ArchiveQueryPreset, QueryResultTable};
use crate::hot_bridge::{UiCallback, UiSlots};
use crate::icons::MeridianIcon;
use crate::model::{MissionOpsAction, MissionOpsProps};
use crate::theme;

/// Four aerospace SOP flight runbooks rendered through real `TextView::markdown`.
pub const RUNBOOK_TITLES: [&str; 4] = [
    "SOP-01 · Ka-Band Rain-Fade Failover",
    "SOP-02 · Thermal Louver Runaway",
    "SOP-03 · Delta-V Conjunction Burn",
    "SOP-04 · CCSDS Frame Sync Recovery",
];

pub fn runbook_markdown(idx: usize) -> &'static str {
    match idx {
        1 => "# SOP-02 · Active Thermal Louver Runaway\n\n\
              **Applies to:** `OLYMPUS-1` volcanic caldera & `VALLES-03` rift beacons when deck temperature exceeds `+42°C`.\n\n\
              ## Immediate Telemetry Checks\n\
              1. Verify `THM-LVR` vane angle >= `80%` open in Inspector **Health** tab.\n\
              2. Confirm **Thermal Safeguard** interlock is enabled in **Settings** (`Cfg`).\n\
              3. Run SQL preset **Thermal Hotspots** to isolate adjacent heat-soaked nodes.\n\n\
              ## Mitigation Command\n\
              ```toml\n\
              [thermal.override]\n\
              radiator_louvers = \"FULL_OPEN\"\n\
              hpa_duty_cycle_cap = 0.65\n\
              ```\n\n\
              > **Flight Rule 4.2:** Do not exceed `+58°C` Li-Ion pack temperature for more than 180 seconds.",
        2 => "# SOP-03 · Delta-V Conjunction Avoidance Burn\n\n\
              **Trigger:** 72-hour orbital ephemeris screening predicts miss distance `< 15 km`.\n\n\
              ## Execution Sequence\n\
              1. Open **Δv Maneuver Planner** (`Cmd+M`) and target affected relay (`MRD-SAT-01/04/09`).\n\
              2. Stage prograde `>= +1.8 m/s` or radial avoidance impulse; verify propellant reserve `>= 25%`.\n\
              3. Review the `similar` unified patch in **Flight Plan** (`Plan`) and validate TOML schema.\n\
              4. Confirm `GNC-CMD` CCSDS Telecommand `CRC-16-CCITT` passes before uplink.\n\n\
              | Parameter | Nominal Limit | Abort Floor |\n\
              |---|---:|---:|\n\
              | Propellant Reserve | >= 35.0% | 25.0% |\n\
              | Attitude Drift | < 0.005 deg | 0.020 deg |\n\
              | Burn Duration | <= 45.0 s | 90.0 s |",
        3 => "# SOP-04 · CCSDS 133.0-B-2 Frame Sync Recovery\n\n\
              **Applies to:** Ground telemetry stream when `FEC-DSP` packet loss exceeds `1.5%`.\n\n\
              ## Diagnostic Steps\n\
              - Filter packet stream by `RF-KA|FEC-DSP` regex in the CCSDS Dissector.\n\
              - Inspect 6-byte Primary Header (`VER 0`, `APID`, `SEQ`, `LEN`) and trailing `CRC-16-CCITT` (`0x1021`).\n\
              - Confirm Reed-Solomon + Rate-3/4 LDPC decoder lock across **RF Lab**.\n\n\
              ```text\n\
              HDR[0..2] = VER(3) | TYPE(1) | SEC(1) | APID(11)\n\
              HDR[2..4] = SEQ_FLAGS(2) | SEQ_COUNT(14)\n\
              HDR[4..6] = DATA_LENGTH - 1\n\
              ```",
        _ => "# SOP-01 · Ka-Band 32 GHz Rain-Fade & Handover Failover\n\n\
              **Objective:** Maintain continuous telemetry lock during atmospheric dust/storm attenuation.\n\n\
              ## Pre-Handover Checklist\n\
              - Verify **Link Margin** >= `6.0 dB` in **RF Lab** Friis Propagation Budget.\n\
              - Confirm `X-Band 8.42 GHz` hot standby carrier is warmed on `MRD-SAT-09`.\n\
              - Check SQLite **Sector Rollup** for cluster-wide RSSI drop (`< -78 dBm`).\n\n\
              ## Automated Fallback Profile\n\
              ```toml\n\
              [rf.handover]\n\
              primary = \"Ka-32.0GHz\"\n\
              standby = \"X-8.42GHz\"\n\
              switchover_margin_db = 4.0\n\
              ```\n\n\
              > **Nominal Margin:** Clear-sky Ka-band delivers `180+ Mbps` with `0.02%` packet loss.",
    }
}

/// Dynamic [`TableDelegate`] rendering arbitrary SQLite query output in Workspace 6.
pub struct ArchiveTableDelegate {
    result: QueryResultTable,
}

impl ArchiveTableDelegate {
    pub fn new(result: QueryResultTable) -> Self {
        Self { result }
    }

    pub fn set_result(&mut self, result: QueryResultTable) {
        self.result = result;
    }
}

impl TableDelegate for ArchiveTableDelegate {
    fn columns_count(&self, _: &App) -> usize {
        self.result.columns.len().max(1)
    }

    fn rows_count(&self, _: &App) -> usize {
        self.result.rows.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        let name = self
            .result
            .columns
            .get(col_ix)
            .cloned()
            .unwrap_or_else(|| "COL".into());
        let width = match col_ix {
            0 => px(136.),
            1 => px(112.),
            _ if name.contains("SUMMARY") => px(260.),
            _ => px(96.),
        };
        Column::new(format!("sql-col-{col_ix}"), name).width(width)
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        div().id(("archive-sql-row", row_ix))
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let t = theme::current(cx);
        let mono = theme::mono_font();
        let text = self
            .result
            .rows
            .get(row_ix)
            .and_then(|r| r.get(col_ix))
            .cloned()
            .unwrap_or_default();
        let fg = if text == "ALERT" || text == "CRITICAL" {
            t.anomaly
        } else if text == "DEGRADED" || text == "WARNING" {
            t.caution
        } else if text == "NOMINAL" {
            t.nominal
        } else if col_ix == 0 {
            t.accent_bright
        } else {
            t.text_secondary
        };
        div()
            .font_family(mono)
            .text_size(px(10.5))
            .font_weight(if col_ix == 0 {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(fg)
            .child(text)
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        self.result
            .rows
            .get(row_ix)
            .and_then(|r| r.get(col_ix))
            .cloned()
            .map(Into::into)
    }
}

/// Hot-reloadable chrome for Workspace 6 (**Mission Ops & SQLite Telemetry Archive**).
#[hot_ui::hot_ui]
pub fn render_mission_ops(
    props: &MissionOpsProps,
    slots: &mut UiSlots,
    on_action: UiCallback<MissionOpsAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono = theme::mono_font();

    let presets = [
        (ArchiveQueryPreset::SectorRollup, "ops-sql-rollup", "Sector Rollup"),
        (ArchiveQueryPreset::DegradedAlerts, "ops-sql-alerts", "Degraded / Alert"),
        (ArchiveQueryPreset::ThermalHotspots, "ops-sql-thermal", "Thermal Hotspots"),
        (ArchiveQueryPreset::OrbitalFleet, "ops-sql-fleet", "Orbital Fleet"),
        (ArchiveQueryPreset::IncidentAudit, "ops-sql-audit", "Audit Timeline"),
    ];
    let mut preset_bar = h_flex().items_center().gap_1p5();
    for (preset, id, label) in presets {
        let active = props.active_preset == preset;
        let cb = on_action.clone();
        preset_bar = preset_bar.child(
            div()
                .id(id)
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Run SQL query {label}"))
                .px_2p5()
                .py(px(4.))
                .rounded(t.radius_control)
                .cursor_pointer()
                .font_family(mono.clone())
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
                .hover(move |s| s.bg(t.card_hover))
                .on_click(move |_, window, cx| {
                    cb.emit(MissionOpsAction::SelectQuery(preset), window, cx);
                })
                .child(label),
        );
    }

    let refresh_cb = on_action.clone();

    let mut pkt_list = v_flex().gap_1();
    for (ix, pkt) in props.packets.iter().enumerate() {
        let cb = on_action.clone();
        let is_tc = pkt.ptype == "TC";
        let badge_col = if is_tc { t.caution } else { t.accent_bright };
        pkt_list = pkt_list.child(
            h_flex()
                .id(("ccsds-pkt-row", ix))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Inspect CCSDS packet {}", pkt.seq_id))
                .px_2()
                .py(px(4.))
                .gap_2()
                .items_center()
                .justify_between()
                .rounded(px(5.))
                .cursor_pointer()
                .bg(if pkt.selected {
                    t.accent_wash
                } else {
                    t.card
                })
                .border_1()
                .border_color(if pkt.selected {
                    t.accent_border
                } else {
                    t.border_subtle
                })
                .hover(move |s| s.bg(t.card_hover))
                .on_click(move |_, window, cx| {
                    cb.emit(MissionOpsAction::SelectPacket(ix), window, cx);
                })
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .min_w_0()
                        .flex_1()
                        .child(
                            div()
                                .px_1()
                                .rounded(px(3.))
                                .bg(t.card_elevated)
                                .font_family(mono.clone())
                                .text_size(px(8.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(badge_col)
                                .child(pkt.ptype.clone()),
                        )
                        .child(
                            div()
                                .font_family(mono.clone())
                                .text_size(px(9.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text)
                                .child(pkt.source_node.clone()),
                        )
                        .child(
                            div()
                                .font_family(mono.clone())
                                .text_size(px(9.))
                                .text_color(t.accent)
                                .child(pkt.apid_hex.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(mono.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_secondary)
                                .child(pkt.summary.clone()),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .font_family(mono.clone())
                        .text_size(px(9.))
                        .text_color(t.nominal)
                        .child(pkt.crc_hex.clone()),
                ),
        );
    }

    let mut hex_lines = v_flex().gap(px(2.));
    for line in &props.selected_packet_hex {
        hex_lines = hex_lines.child(
            div()
                .font_family(mono.clone())
                .text_size(px(9.5))
                .text_color(t.text_secondary)
                .child(line.clone()),
        );
    }

    let runbook_btns = [
        (0usize, "runbook-0", "SOP-01 Ka-Fade"),
        (1usize, "runbook-1", "SOP-02 Thermal"),
        (2usize, "runbook-2", "SOP-03 Burn"),
        (3usize, "runbook-3", "SOP-04 CCSDS"),
    ];
    let mut runbook_tabs = h_flex().gap_1().w_full();
    for (ix, id, lbl) in runbook_btns {
        let active = props.selected_runbook_idx == ix;
        let cb = on_action.clone();
        runbook_tabs = runbook_tabs.child(
            div()
                .id(id)
                .test_support()
                .role(Role::Tab)
                .aria_label(format!("Open runbook {lbl}"))
                .flex_1()
                .py(px(4.))
                .text_center()
                .rounded(px(5.))
                .cursor_pointer()
                .font_family(mono.clone())
                .text_size(px(9.))
                .font_weight(if active {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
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
                    cb.emit(MissionOpsAction::SelectRunbook(ix), window, cx);
                })
                .child(lbl),
        );
    }

    h_flex()
        .id("meridian-mission-ops")
        .test_support()
        .role(Role::Region)
        .aria_label("Mission Ops and SQLite Telemetry Archive Workspace")
        .size_full()
        .p_3()
        .gap_3()
        .bg(t.canvas)
        .font_family(ui_font)
        // Left Column: SQLite Telemetry Query Studio + CCSDS 133.0-B-2 Space Packet Dissector
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .h_full()
                .gap_3()
                // Top Half: Live SQLite Query Studio
                .child(
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .p_3()
                        .gap_2()
                        .rounded(t.radius_card)
                        .bg(t.panel)
                        .border_1()
                        .border_color(t.border)
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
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
                                                .child("SQLITE TELEMETRY ARCHIVE STUDIO"),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .font_family(mono.clone())
                                                .text_size(px(9.5))
                                                .text_color(t.nominal)
                                                .child(format!(
                                                    "{} rows · {} µs · {} archived",
                                                    props.row_count,
                                                    props.query_exec_us,
                                                    props.total_archived_rows
                                                )),
                                        )
                                        .child(
                                            h_flex()
                                                .id("ops-refresh-archive")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Refresh SQLite archive")
                                                .px_2()
                                                .py(px(3.))
                                                .gap_1()
                                                .items_center()
                                                .rounded(px(5.))
                                                .cursor_pointer()
                                                .bg(t.card_elevated)
                                                .border_1()
                                                .border_color(t.border)
                                                .hover(move |s| s.bg(t.card_hover))
                                                .on_click(move |_, window, cx| {
                                                    refresh_cb.emit(
                                                        MissionOpsAction::RefreshArchive,
                                                        window,
                                                        cx,
                                                    );
                                                })
                                                .child(MeridianIcon::Refresh.icon().xsmall().text_color(t.accent))
                                                .child(
                                                    div()
                                                        .font_family(mono.clone())
                                                        .text_size(px(9.5))
                                                        .text_color(t.text)
                                                        .child("Sync DB"),
                                                ),
                                        ),
                                ),
                        )
                        .child(preset_bar)
                        .child(
                            div()
                                .w_full()
                                .px_2p5()
                                .py_1p5()
                                .rounded(px(5.))
                                .bg(t.input_bg)
                                .border_1()
                                .border_color(t.border_subtle)
                                .font_family(mono.clone())
                                .text_size(px(9.5))
                                .text_color(t.accent)
                                .child(props.sql_text.clone()),
                        )
                        .child(
                            div()
                                .id("ops-sqlite-table-slot")
                                .test_support()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .rounded(px(6.))
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border_subtle)
                                .overflow_hidden()
                                .when_some(slots.try_take("archive_table"), |d, el| d.child(el)),
                        ),
                )
                // Bottom Half: CCSDS 133.0-B-2 Space Packet Dissector
                .child(
                    v_flex()
                        .h(px(310.))
                        .flex_none()
                        .p_3()
                        .gap_2()
                        .rounded(t.radius_card)
                        .bg(t.panel)
                        .border_1()
                        .border_color(t.border)
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .gap_2()
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(MeridianIcon::Code.icon().xsmall().text_color(t.orbit_arc))
                                        .child(
                                            div()
                                                .font_family(mono.clone())
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.text)
                                                .child("CCSDS 133.0-B-2 SPACE PACKET DISSECTOR"),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .w(px(210.))
                                                .px_2()
                                                .py(px(2.))
                                                .rounded(px(5.))
                                                .bg(t.input_bg)
                                                .border_1()
                                                .border_color(if props.regex_error.is_empty() {
                                                    t.border_subtle
                                                } else {
                                                    t.anomaly
                                                })
                                                .when_some(
                                                    slots.try_take("packet_regex_input"),
                                                    |d, el| d.child(el),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .font_family(mono.clone())
                                                .text_size(px(9.5))
                                                .text_color(t.text_dim)
                                                .child(format!(
                                                    "{}/{} frames",
                                                    props.packet_count, props.packet_total
                                                )),
                                        ),
                                ),
                        )
                        .child(
                            h_flex()
                                .flex_1()
                                .min_h_0()
                                .gap_2p5()
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .h_full()
                                        .overflow_y_scrollbar()
                                        .child(pkt_list),
                                )
                                .child(
                                    v_flex()
                                        .w(px(330.))
                                        .flex_none()
                                        .h_full()
                                        .p_2p5()
                                        .gap_1p5()
                                        .rounded(px(6.))
                                        .bg(t.input_bg)
                                        .border_1()
                                        .border_color(t.border_subtle)
                                        .child(
                                            div()
                                                .font_family(mono.clone())
                                                .text_size(px(9.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent_bright)
                                                .child(props.selected_packet_header.clone()),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_h_0()
                                                .overflow_y_scrollbar()
                                                .child(hex_lines),
                                        ),
                                ),
                        ),
                ),
        )
        // Right Column: Mission Epoch + Orbital Calendar + Markdown Flight Runbooks
        .child(
            v_flex()
                .w(px(430.))
                .flex_none()
                .h_full()
                .gap_3()
                .child(
                    v_flex()
                        .p_3()
                        .gap_2()
                        .rounded(t.radius_card)
                        .bg(t.panel)
                        .border_1()
                        .border_color(t.border)
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.accent_bright)
                                        .child(props.utc_clock_label.clone()),
                                )
                                .child(
                                    div()
                                        .font_family(mono.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.text_dim)
                                        .child(props.julian_date_label.clone()),
                                ),
                        )
                        .child(
                            div()
                                .id("ops-calendar-slot")
                                .test_support()
                                .w_full()
                                .when_some(slots.try_take("mission_calendar"), |d, el| d.child(el)),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .p_3()
                        .gap_2()
                        .rounded(t.radius_card)
                        .bg(t.panel)
                        .border_1()
                        .border_color(t.border)
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .child(MeridianIcon::FileText.icon().xsmall().text_color(t.accent))
                                .child(
                                    div()
                                        .font_family(mono)
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text)
                                        .child("FLIGHT RULES & EMERGENCY RUNBOOKS"),
                                ),
                        )
                        .child(runbook_tabs)
                        .child(
                            div()
                                .id("ops-runbook-markdown")
                                .test_support()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .p_2p5()
                                .rounded(px(6.))
                                .bg(t.card)
                                .border_1()
                                .border_color(t.border_subtle)
                                .overflow_y_scrollbar()
                                .when_some(slots.try_take("runbook_markdown"), |d, el| d.child(el)),
                        ),
                ),
        )
        .into_any_element()
}
