//! Workspace 2 — **Telemetry Matrix**: real `gpui_kit::component::table::DataTable` across
//! all 22 mission assets (19 ground beacons + 3 satellites) with 11 sortable columns, wrapped in
//! a `#[hot_ui::hot_ui]` KPI ribbon, sector/status filters, anomaly alerts, and RF breakdown.

use std::cmp::Ordering;
use std::rc::Rc;

use gpui_kit::component::table::{Column, ColumnSort, TableDelegate, TableState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Div, FontWeight, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, Stateful, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div, prelude::*, px,
};

use crate::hot_bridge::{UiCallback, UiSlots};
use crate::icons::MeridianIcon;
use crate::model::{
    Beacon, BeaconStatus, MatrixAction, MatrixFilter, MatrixProps, MissionState, Satellite,
    SectorId,
};
use crate::orbital;
use crate::theme;

/// Callback invoked when an operator clicks a beacon row in the Telemetry Matrix table.
pub type MatrixRowSelectCb = Rc<dyn Fn(String, &mut Window, &mut App) + 'static>;

/// One unified fleet telemetry row in [`TelemetryTableDelegate`] (ground beacon or satellite).
#[derive(Clone, Debug, PartialEq)]
pub struct FleetAssetRow {
    pub callsign: String,
    pub sector: String,
    pub is_satellite: bool,
    pub altitude_sort: i64,
    pub altitude_label: String,
    pub signal_dbm: i32,
    pub snr_db: f32,
    pub link_margin_db: f32,
    pub thermal_c: i32,
    pub battery_pct: u32,
    pub packet_loss_pct: f32,
    pub next_aos: String,
    pub status: BeaconStatus,
}

impl FleetAssetRow {
    fn from_beacon(b: &Beacon, next_aos: String) -> Self {
        let (snr_db, packet_loss_pct) = orbital::beacon_snr_and_loss(b);
        let alt_abs = b.altitude_m.unsigned_abs();
        let sign = if b.altitude_m < 0 { "-" } else { "" };
        let altitude_label = if alt_abs >= 1000 {
            format!("{sign}{},{:03} m", alt_abs / 1000, alt_abs % 1000)
        } else {
            format!("{sign}{alt_abs} m")
        };
        Self {
            callsign: b.id.clone(),
            sector: b.sector.code().to_string(),
            is_satellite: false,
            altitude_sort: i64::from(b.altitude_m),
            altitude_label,
            signal_dbm: b.signal_dbm,
            snr_db,
            link_margin_db: b.link_margin_db,
            thermal_c: b.thermal_c,
            battery_pct: b.battery_pct,
            packet_loss_pct,
            next_aos,
            status: b.status,
        }
    }

    fn from_satellite(s: &Satellite, idx: usize) -> Self {
        Self {
            callsign: s.id.clone(),
            sector: format!("ORBIT · {:.1}°", s.inclination_deg),
            is_satellite: true,
            altitude_sort: i64::from(s.altitude_km) * 1000,
            altitude_label: format!("{} km", s.altitude_km),
            signal_dbm: -54 - (idx as i32) * 2,
            snr_db: 24.6 - (idx as f32) * 1.4,
            link_margin_db: 21.4 - (idx as f32) * 1.6,
            thermal_c: -12 + (idx as i32) * 7,
            battery_pct: 99 - (idx as u32) * 2,
            packet_loss_pct: 0.01,
            next_aos: "AOS LOCK".to_string(),
            status: BeaconStatus::Nominal,
        }
    }

    fn cell_text(&self, col: usize) -> String {
        match col {
            0 => self.callsign.clone(),
            1 => self.sector.clone(),
            2 => self.altitude_label.clone(),
            3 => format!("{} dBm", self.signal_dbm),
            4 => format!("{:.1} dB", self.snr_db),
            5 => format!("{:.1} dB", self.link_margin_db),
            6 => format!("{:+}°C", self.thermal_c),
            7 => format!("{}%", self.battery_pct),
            8 => format!("{:.2}%", self.packet_loss_pct),
            9 => self.next_aos.clone(),
            _ => self.status.label().to_string(),
        }
    }
}

/// Builds the filtered list of fleet rows from [`MissionState`].
pub fn collect_fleet_rows(state: &MissionState, filter: MatrixFilter) -> Vec<FleetAssetRow> {
    let mut rows = Vec::with_capacity(state.beacons.len() + state.satellites.len());
    for (ix, b) in state.beacons.iter().enumerate() {
        let keep = match filter {
            MatrixFilter::All => true,
            MatrixFilter::Olympus1 => b.sector == SectorId::Olympus1,
            MatrixFilter::Arcadia7 => b.sector == SectorId::Arcadia7,
            MatrixFilter::Valles03 => b.sector == SectorId::Valles03,
            MatrixFilter::NominalOnly => b.status == BeaconStatus::Nominal,
            MatrixFilter::DegradedOrAlert => b.status != BeaconStatus::Nominal,
        };
        if keep {
            let mins = 4 + ((ix * 7) % 38);
            rows.push(FleetAssetRow::from_beacon(b, format!("T+00:{mins:02}")));
        }
    }
    if matches!(filter, MatrixFilter::All | MatrixFilter::NominalOnly) {
        for (ix, sat) in state.satellites.iter().enumerate() {
            rows.push(FleetAssetRow::from_satellite(sat, ix));
        }
    }
    rows
}

/// Real `gpui-kit` [`TableDelegate`] powering the 11-column sortable Telemetry Matrix.
pub struct TelemetryTableDelegate {
    rows: Vec<FleetAssetRow>,
    order: Vec<usize>,
    sort: Option<(usize, ColumnSort)>,
    selected_callsign: String,
    on_select: MatrixRowSelectCb,
}

impl TelemetryTableDelegate {
    pub fn new(rows: Vec<FleetAssetRow>, selected_callsign: String, on_select: MatrixRowSelectCb) -> Self {
        let order = (0..rows.len()).collect();
        Self {
            rows,
            order,
            sort: None,
            selected_callsign,
            on_select,
        }
    }

    pub fn set_rows(&mut self, rows: Vec<FleetAssetRow>, selected_callsign: String) {
        let changed = self.rows != rows || self.selected_callsign != selected_callsign;
        if !changed {
            return;
        }
        self.rows = rows;
        self.selected_callsign = selected_callsign;
        self.apply_sort();
    }

    fn apply_sort(&mut self) {
        let mut order: Vec<usize> = (0..self.rows.len()).collect();
        if let Some((col, sort)) = self.sort {
            let cmp_rows = |a: &usize, b: &usize| -> Ordering {
                let ra = &self.rows[*a];
                let rb = &self.rows[*b];
                match col {
                    0 => ra.callsign.cmp(&rb.callsign),
                    1 => ra.sector.cmp(&rb.sector),
                    2 => ra.altitude_sort.cmp(&rb.altitude_sort),
                    3 => ra.signal_dbm.cmp(&rb.signal_dbm),
                    4 => ra.snr_db.total_cmp(&rb.snr_db),
                    5 => ra.link_margin_db.total_cmp(&rb.link_margin_db),
                    6 => ra.thermal_c.cmp(&rb.thermal_c),
                    7 => ra.battery_pct.cmp(&rb.battery_pct),
                    8 => ra.packet_loss_pct.total_cmp(&rb.packet_loss_pct),
                    9 => ra.next_aos.cmp(&rb.next_aos),
                    _ => ra.status.label().cmp(rb.status.label()),
                }
            };
            match sort {
                ColumnSort::Ascending => order.sort_by(cmp_rows),
                ColumnSort::Descending => order.sort_by(|a, b| cmp_rows(b, a)),
                ColumnSort::Default => {}
            }
        }
        self.order = order;
    }

    fn row(&self, ix: usize) -> Option<&FleetAssetRow> {
        self.order.get(ix).and_then(|&i| self.rows.get(i))
    }
}

impl TableDelegate for TelemetryTableDelegate {
    fn columns_count(&self, _: &App) -> usize {
        11
    }

    fn rows_count(&self, _: &App) -> usize {
        self.order.len()
    }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        match col_ix {
            0 => Column::new("callsign", "CALLSIGN").width(px(148.)).sortable(),
            1 => Column::new("sector", "SECTOR / PLANE").width(px(136.)).sortable(),
            2 => Column::new("elevation", "ELEV / ALT").width(px(104.)).sortable(),
            3 => Column::new("signal", "SIGNAL").width(px(92.)).sortable(),
            4 => Column::new("snr", "SNR").width(px(82.)).sortable(),
            5 => Column::new("margin", "MARGIN").width(px(88.)).sortable(),
            6 => Column::new("thermal", "THERMAL").width(px(86.)).sortable(),
            7 => Column::new("battery", "POWER").width(px(80.)).sortable(),
            8 => Column::new("loss", "PKT LOSS").width(px(88.)).sortable(),
            9 => Column::new("aos", "NEXT AOS").width(px(94.)).sortable(),
            _ => Column::new("status", "STATUS").width(px(108.)).sortable(),
        }
    }

    fn perform_sort(
        &mut self,
        col_ix: usize,
        sort: ColumnSort,
        _: &mut Window,
        _: &mut Context<TableState<Self>>,
    ) {
        self.sort = Some((col_ix, sort));
        self.apply_sort();
    }

    fn render_tr(
        &mut self,
        row_ix: usize,
        _: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> Stateful<Div> {
        let t = theme::current(cx);
        let tr = div().id(("matrix-row", row_ix));
        if let Some(row) = self.row(row_ix).cloned() {
            let is_sel = row.callsign == self.selected_callsign;
            let cb = self.on_select.clone();
            let callsign = row.callsign.clone();
            let tr = if is_sel { tr.bg(t.accent_wash) } else { tr };
            tr.cursor_pointer().on_click(move |_, window, cx| {
                cb(callsign.clone(), window, cx);
            })
        } else {
            tr
        }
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
        let Some(row) = self.row(row_ix) else {
            return div().into_any_element();
        };
        let text = row.cell_text(col_ix);
        if col_ix == 10 {
            let (fg, bg) = match row.status {
                BeaconStatus::Nominal => (t.nominal, t.nominal_wash),
                BeaconStatus::Degraded => (t.caution, t.caution_wash),
                BeaconStatus::Alert => (t.anomaly, t.anomaly_wash),
            };
            return h_flex()
                .items_center()
                .child(
                    div()
                        .px_1p5()
                        .py(px(1.))
                        .rounded(px(4.))
                        .bg(bg)
                        .font_family(mono)
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(fg)
                        .child(text),
                )
                .into_any_element();
        }
        let fg = match col_ix {
            0 => {
                if row.is_satellite {
                    t.orbit_arc
                } else if row.callsign == self.selected_callsign {
                    t.accent_bright
                } else {
                    t.text
                }
            }
            5 => {
                if row.link_margin_db < 6.0 {
                    t.anomaly
                } else if row.link_margin_db < 12.0 {
                    t.caution
                } else {
                    t.nominal
                }
            }
            7 => {
                if row.battery_pct < 35 {
                    t.anomaly
                } else if row.battery_pct < 70 {
                    t.caution
                } else {
                    t.nominal
                }
            }
            8 if row.packet_loss_pct > 1.0 => t.anomaly,
            _ => t.text_secondary,
        };
        div()
            .font_family(mono)
            .text_size(px(11.))
            .font_weight(if col_ix == 0 {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .text_color(fg)
            .child(text)
            .into_any_element()
    }

    fn cell_label(&self, row_ix: usize, col_ix: usize, _: &App) -> Option<SharedString> {
        self.row(row_ix).map(|r| r.cell_text(col_ix).into())
    }
}

/// Hot-reloadable Telemetry Matrix workspace chrome surrounding the live `DataTable` slot.
#[hot_ui::hot_ui]
pub fn render_telemetry_matrix(
    props: &MatrixProps,
    slots: &mut UiSlots,
    on_action: UiCallback<MatrixAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let layout_state = window.use_keyed_state("matrix-layout", cx, |_, _| 0_i64);
    let layout_mode = *layout_state.read(cx);
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let layout_modes = [
        (0_i64, "matrix-mode-split", "Split View"),
        (1_i64, "matrix-mode-table", "Table"),
        (2_i64, "matrix-mode-analytics", "GPU Charts"),
    ];
    let mut layout_switcher = h_flex()
        .id("matrix-layout-switcher")
        .test_support()
        .p(px(2.))
        .gap_0p5()
        .rounded(t.radius_control)
        .bg(t.input_bg)
        .border_1()
        .border_color(t.border_subtle);
    for (m_idx, m_id, m_label) in layout_modes {
        let active = layout_mode == m_idx;
        let st = layout_state.clone();
        layout_switcher = layout_switcher.child(
            div()
                .id(m_id)
                .test_support()
                .role(Role::Tab)
                .aria_label(format!("Matrix layout {m_label}"))
                .px_2()
                .py(px(4.))
                .rounded(px(5.))
                .cursor_pointer()
                .font_family(mono_font.clone())
                .text_size(px(10.))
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
                .text_color(if active {
                    t.accent_bright
                } else {
                    t.text_dim
                })
                .hover(move |s| s.bg(t.card_hover))
                .on_click(move |_, _, cx| {
                    st.update(cx, |v, cx| {
                        *v = m_idx;
                        cx.notify();
                    });
                })
                .child(m_label),
        );
    }

    let filters = [
        (MatrixFilter::All, "All Fleet"),
        (MatrixFilter::Olympus1, "OLYMPUS-1"),
        (MatrixFilter::Arcadia7, "ARCADIA-7"),
        (MatrixFilter::Valles03, "VALLES-03"),
        (MatrixFilter::NominalOnly, "Nominal"),
        (MatrixFilter::DegradedOrAlert, "Degraded / Alert"),
    ];

    let mut filter_bar = h_flex().items_center().gap_1p5();
    for (ix, (flt, label)) in filters.into_iter().enumerate() {
        let active = props.filter == flt;
        let cb = on_action.clone();
        filter_bar = filter_bar.child(
            div()
                .id(("matrix-filter", ix))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Filter matrix: {label}"))
                .px_2p5()
                .py(px(5.))
                .rounded(t.radius_control)
                .cursor_pointer()
                .font_family(mono_font.clone())
                .text_size(px(10.5))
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
                    cb.emit(MatrixAction::SetFilter(flt), window, cx);
                })
                .child(label),
        );
    }

    let mut anomaly_strip = h_flex().gap_2().items_center();
    for (ix, anom) in props.anomalies.iter().enumerate() {
        let cb = on_action.clone();
        let bid = anom.beacon_id.clone();
        let fg = if anom.is_alert { t.anomaly } else { t.caution };
        let bg = if anom.is_alert {
            t.anomaly_wash
        } else {
            t.caution_wash
        };
        anomaly_strip = anomaly_strip.child(
            h_flex()
                .id(("matrix-anomaly", ix))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Inspect anomaly on {}", anom.beacon_id))
                .flex_1()
                .min_w_0()
                .px_2p5()
                .py_1p5()
                .gap_2()
                .items_center()
                .justify_between()
                .rounded(t.radius_control)
                .cursor_pointer()
                .bg(bg)
                .border_1()
                .border_color(fg.opacity(0.45))
                .hover(move |s| s.bg(t.card_hover))
                .on_click(move |_, window, cx| {
                    cb.emit(MatrixAction::InspectIn3D(bid.clone()), window, cx);
                })
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .min_w_0()
                        .child(MeridianIcon::AlertTriangle.icon().xsmall().text_color(fg))
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(fg)
                                .child(anom.beacon_id.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_xs()
                                .text_color(t.text_secondary)
                                .child(anom.summary.clone()),
                        ),
                )
                .child(
                    div()
                        .flex_none()
                        .font_family(mono_font.clone())
                        .text_size(px(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text)
                        .child("3D ->"),
                ),
        );
    }

    let inspect_cb = on_action.clone();
    let inspect_id = props.selected_beacon_id.clone();
    let ping_cb = on_action.clone();
    let alerts_cb = on_action.clone();

    v_flex()
        .id("meridian-telemetry-matrix")
        .test_support()
        .role(Role::Region)
        .aria_label("Telemetry Matrix Workspace")
        .size_full()
        .p_4()
        .gap_3()
        .bg(t.canvas)
        .font_family(ui_font)
        // Top KPI Ribbon (6 live telemetry summary cards)
        .child(
            h_flex()
                .w_full()
                .gap_2p5()
                .child(
                    v_flex()
                        .flex_1()
                        .p_3()
                        .gap_1()
                        .rounded(t.radius_card)
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border)
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child("TRACKED ASSETS"),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text)
                                .child(format!("{}/{}", props.shown_assets, props.total_assets)),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .p_3()
                        .gap_1()
                        .rounded(t.radius_card)
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border)
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child("FLEET HEALTH"),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.nominal)
                                .child(format!("{}% NOMINAL", props.nominal_pct)),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .p_3()
                        .gap_1()
                        .rounded(t.radius_card)
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border)
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child("AVG LINK MARGIN"),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.accent_bright)
                                .child(props.avg_margin_label.clone()),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .p_3()
                        .gap_1()
                        .rounded(t.radius_card)
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border)
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child("AGGREGATE DOWNLINK"),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.orbit_arc)
                                .child(props.throughput_label.clone()),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .p_3()
                        .gap_1()
                        .rounded(t.radius_card)
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border)
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child("DEGRADED LINKS"),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.caution)
                                .child(format!("{}", props.degraded_count)),
                        ),
                )
                .child(
                    v_flex()
                        .id("matrix-alert-kpi")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Open incident alerts drawer")
                        .flex_1()
                        .p_3()
                        .gap_1()
                        .rounded(t.radius_card)
                        .cursor_pointer()
                        .bg(t.anomaly_wash)
                        .border_1()
                        .border_color(t.anomaly.opacity(0.55))
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            alerts_cb.emit(MatrixAction::OpenAlerts, window, cx);
                        })
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.anomaly)
                                .child("ACTIVE ALERTS"),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(18.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.anomaly)
                                .child(format!("{} P0", props.alert_count)),
                        ),
                ),
        )
        // Filter bar + Anomaly strip
        .child(
            h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_3()
                .child(filter_bar)
                .child(
                    h_flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .text_color(t.text_dim)
                                .child("Sort columns · Click row to inspect"),
                        )
                        .child(layout_switcher),
                ),
        )
        .when(!props.anomalies.is_empty(), |el| el.child(anomaly_strip))
        // Main Live `gpui-kit` DataTable + GPU Telemetry Analytics Deck (UiSlots)
        .child(
            h_flex()
                .flex_1()
                .min_h_0()
                .w_full()
                .gap_3()
                .when(layout_mode != 2, |row| {
                    row.child(
                        div()
                            .id("matrix-table-shell")
                            .test_support()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .rounded(t.radius_card)
                            .bg(t.panel)
                            .border_1()
                            .border_color(t.border)
                            .overflow_hidden()
                            .when_some(slots.try_take("matrix_table"), |d, el| d.child(el)),
                    )
                })
                .when(layout_mode != 1, |row| {
                    let deck_shell = div()
                        .id("matrix-analytics-shell")
                        .test_support()
                        .h_full()
                        .rounded(t.radius_card)
                        .bg(t.panel)
                        .border_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .when_some(slots.try_take("analytics_deck"), |d, el| d.child(el));
                    if layout_mode == 2 {
                        row.child(deck_shell.flex_1().min_w_0())
                    } else {
                        row.child(deck_shell.w(px(472.)).flex_none())
                    }
                }),
        )
        // Selected Asset RF Link Breakdown Footer
        .child(
            h_flex()
                .w_full()
                .p_3()
                .gap_4()
                .items_center()
                .justify_between()
                .rounded(t.radius_card)
                .bg(t.card)
                .border_1()
                .border_color(t.border)
                .child(
                    h_flex()
                        .items_center()
                        .gap_3()
                        .child(
                            v_flex()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.text_dim)
                                        .child("SELECTED TELEMETRY NODE"),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .font_family(mono_font.clone())
                                                .text_size(px(13.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent_bright)
                                                .child(props.selected_beacon_id.clone()),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(t.text_secondary)
                                                .child(format!(
                                                    "{} · {}",
                                                    props.selected_beacon_name,
                                                    props.selected_sector
                                                )),
                                        ),
                                ),
                        )
                        .child(div().w(px(1.)).h(px(28.)).bg(t.border))
                        .child(
                            h_flex()
                                .items_center()
                                .gap_4()
                                .child(
                                    v_flex()
                                        .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child("CARRIER"))
                                        .child(div().font_family(mono_font.clone()).text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(t.text).child(props.selected_signal_label.clone())),
                                )
                                .child(
                                    v_flex()
                                        .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child("SNR"))
                                        .child(div().font_family(mono_font.clone()).text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(t.accent).child(props.selected_snr_label.clone())),
                                )
                                .child(
                                    v_flex()
                                        .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child("LINK MARGIN"))
                                        .child(div().font_family(mono_font.clone()).text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(t.nominal).child(props.selected_margin_label.clone())),
                                )
                                .child(
                                    v_flex()
                                        .child(div().font_family(mono_font.clone()).text_size(px(9.)).text_color(t.text_dim).child("PACKET LOSS"))
                                        .child(div().font_family(mono_font.clone()).text_size(px(12.)).font_weight(FontWeight::BOLD).text_color(t.text_secondary).child(props.selected_loss_label.clone())),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            h_flex()
                                .id("matrix-ping-btn")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Ping selected beacon")
                                .px_3()
                                .py_1p5()
                                .gap_1p5()
                                .items_center()
                                .rounded(t.radius_control)
                                .cursor_pointer()
                                .bg(t.card_elevated)
                                .border_1()
                                .border_color(t.border)
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(move |_, window, cx| {
                                    ping_cb.emit(MatrixAction::PingSelected, window, cx);
                                })
                                .child(MeridianIcon::Zap.icon().xsmall().text_color(t.accent))
                                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(t.text).child("Ping Node")),
                        )
                        .child(
                            h_flex()
                                .id("matrix-inspect-3d-btn")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Inspect node in 3D Spatial viewport")
                                .px_3()
                                .py_1p5()
                                .gap_1p5()
                                .items_center()
                                .rounded(t.radius_control)
                                .cursor_pointer()
                                .bg(t.accent_wash)
                                .border_1()
                                .border_color(t.accent_border)
                                .hover(move |s| s.bg(t.card_hover))
                                .on_click(move |_, window, cx| {
                                    inspect_cb.emit(
                                        MatrixAction::InspectIn3D(inspect_id.clone()),
                                        window,
                                        cx,
                                    );
                                })
                                .child(MeridianIcon::Globe.icon().xsmall().text_color(t.accent_bright))
                                .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(t.accent_bright).child("Inspect in 3D")),
                        ),
                ),
        )
        .into_any_element()
}
