//! GPU-Accelerated Telemetry Analytics Deck (`TelemetryAnalyticsDeck`).
//! Combines all 7 `gpui_kit::component::chart` plot types (`AreaChart`, `BarChart`,
//! `LineChart`, `RadarChart`, `PieChart`, `CandlestickChart`, `SankeyChart`) with
//! virtualized `Tree`, `Accordion`, `DescriptionList`, `ProgressCircle`, `Progress`,
//! `Switch`, `Slider`, `Tag`, `Badge`, and `Button` controls.

use std::rc::Rc;

use gpui_kit::component::accordion::Accordion;
use gpui_kit::component::badge::Badge;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::chart::{
    AreaChart, BarChart, CandlestickChart, LineChart, PieChart, RadarChart, SankeyChart,
};
use gpui_kit::component::description_list::{DescriptionItem, DescriptionList};
use gpui_kit::component::list::ListItem;
use gpui_kit::component::plot::shape::SankeyLink;
use gpui_kit::component::progress::{Progress, ProgressCircle};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::slider::{Slider, SliderState};
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::tree::{Tree, TreeItem, TreeState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Render, Role, SharedString, StatefulInteractiveElement as _, Styled as _,
    TestSupportExt as _, Window, div, linear_color_stop, prelude::*, px,
};

use crate::icons::MeridianIcon;
use crate::model::{Beacon, BeaconStatus, MissionState, Satellite, SectorId, StationSettings};
use crate::orbital::{self, KeplerElements};
use crate::theme;

#[derive(Clone, Debug)]
pub struct AnalyticsSnapshot {
    pub active_sector: SectorId,
    pub selected_beacon_id: String,
    pub beacons: Vec<Beacon>,
    pub satellites: Vec<Satellite>,
    pub selected_sat_idx: usize,
    pub ka_band: bool,
    pub dish_gain_dbi: f64,
    pub mission_seconds: f64,
    pub settings: StationSettings,
    pub orbit_synced: bool,
}

impl AnalyticsSnapshot {
    pub fn from_mission(state: &MissionState) -> Self {
        Self {
            active_sector: state.active_sector,
            selected_beacon_id: state.selected_beacon_id.clone(),
            beacons: state.beacons.clone(),
            satellites: state.satellites.clone(),
            selected_sat_idx: state.selected_sat_idx,
            ka_band: state.rf_ka_band,
            dish_gain_dbi: state.dish_gain_dbi(),
            mission_seconds: state.mission_seconds,
            settings: state.settings.clone(),
            orbit_synced: state.orbit_synced,
        }
    }

    fn selected_beacon(&self) -> &Beacon {
        self.beacons
            .iter()
            .find(|b| b.id == self.selected_beacon_id)
            .unwrap_or(&self.beacons[0])
    }

    fn selected_satellite(&self) -> &Satellite {
        self.satellites
            .get(self.selected_sat_idx)
            .unwrap_or(&self.satellites[0])
    }
}

/// Active analytical sub-view inside [`TelemetryAnalyticsDeck`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnalyticsTab {
    Signals,
    FleetFlow,
    HealthTree,
    Playbooks,
}

impl AnalyticsTab {
    pub const ALL: [AnalyticsTab; 4] = [
        AnalyticsTab::Signals,
        AnalyticsTab::FleetFlow,
        AnalyticsTab::HealthTree,
        AnalyticsTab::Playbooks,
    ];

    pub fn id(self) -> &'static str {
        match self {
            AnalyticsTab::Signals => "analytics-tab-signals",
            AnalyticsTab::FleetFlow => "analytics-tab-flow",
            AnalyticsTab::HealthTree => "analytics-tab-health",
            AnalyticsTab::Playbooks => "analytics-tab-playbooks",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            AnalyticsTab::Signals => "RF Charts",
            AnalyticsTab::FleetFlow => "Flow & Fleet",
            AnalyticsTab::HealthTree => "Radar & Tree",
            AnalyticsTab::Playbooks => "Playbooks",
        }
    }
}

// --- Typed chart datum records (each monomorphizes real GPU plot pipelines) ---

#[derive(Clone)]
struct SignalEnvelopePoint {
    epoch: SharedString,
    margin_db: f64,
    snr_db: f64,
}

#[derive(Clone)]
struct PassJitterCandle {
    pass: SharedString,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
}

#[derive(Clone)]
struct BeaconMarginPoint {
    code: SharedString,
    margin_db: f64,
    status: BeaconStatus,
}

#[derive(Clone)]
struct DopplerPoint {
    minute: SharedString,
    doppler_khz: f64,
}

#[derive(Clone)]
struct TelemetryFlowNode {
    label: SharedString,
    color: Hsla,
}

#[derive(Clone)]
struct FleetStatusSlice {
    label: SharedString,
    count: f32,
    color: Hsla,
}

#[derive(Clone)]
struct PowerBudgetSlice {
    rail: SharedString,
    watts: f32,
    color: Hsla,
}

#[derive(Clone)]
struct ThroughputPoint {
    hour: SharedString,
    ka_mbps: f64,
    x_mbps: f64,
}

#[derive(Clone)]
struct SectorHealthPoint {
    sector: SharedString,
    score: f64,
    color: Hsla,
}

#[derive(Clone)]
struct SubsystemRadarPoint {
    axis: SharedString,
    active_score: f64,
    baseline_score: f64,
}

#[derive(Clone)]
struct OrbitalQualityPoint {
    metric: SharedString,
    ka_band: f64,
    x_band: f64,
}

#[derive(Clone)]
struct ThermalBusPoint {
    step: SharedString,
    temp_c: f64,
}

pub type BeaconSelectFn = Rc<dyn Fn(String, &mut Window, &mut App) + 'static>;
pub type DeckActionFn = Rc<dyn Fn(&mut Window, &mut App) + 'static>;

/// Rich GPU-accelerated GPUI telemetry analytics deck mounted inside the Telemetry Matrix
/// workspace. Combines all 7 `gpui_kit::component::chart` plot types (`AreaChart`, `BarChart`,
/// `LineChart`, `RadarChart`, `PieChart`, `CandlestickChart`, `SankeyChart`) with virtualized
/// `Tree`, `Accordion`, `DescriptionList`, `ProgressCircle`, `Progress`, `Switch`, `Slider`,
/// `Tag`, `Badge`, and `Button` controls.
pub struct TelemetryAnalyticsDeck {
    snapshot: AnalyticsSnapshot,
    active_tab: AnalyticsTab,
    constellation_tree: Entity<TreeState>,
    gain_trim_slider: Entity<SliderState>,
    time_warp_slider: Entity<SliderState>,
    sw_auto_track: bool,
    sw_ka_boost: bool,
    sw_thermal_guard: bool,
    sw_redundant_relay: bool,
    open_playbooks: Vec<usize>,
    on_select_beacon: BeaconSelectFn,
    on_ping_beacon: DeckActionFn,
    on_open_maneuver: DeckActionFn,
}

impl TelemetryAnalyticsDeck {
    pub fn new(
        snapshot: AnalyticsSnapshot,
        on_select_beacon: BeaconSelectFn,
        on_ping_beacon: DeckActionFn,
        on_open_maneuver: DeckActionFn,
        cx: &mut Context<Self>,
    ) -> Self {
        let tree_items = build_constellation_tree_items(&snapshot);
        let constellation_tree = cx.new(|cx| TreeState::new(cx).items(tree_items));
        let gain_trim_slider = cx.new(|_| {
            SliderState::new()
                .min(-6.0)
                .max(12.0)
                .step(0.5)
                .default_value(2.5_f32)
        });
        let time_warp_slider = cx.new(|_| {
            SliderState::new()
                .min(1.0)
                .max(60.0)
                .step(1.0)
                .default_value(12.0_f32)
        });
        let sw_auto_track = snapshot.settings.auto_track;
        let sw_ka_boost = snapshot.ka_band;
        let sw_thermal_guard = snapshot.settings.thermal_guard;
        let sw_redundant_relay = snapshot.settings.redundant_relay;
        Self {
            snapshot,
            active_tab: AnalyticsTab::Signals,
            constellation_tree,
            gain_trim_slider,
            time_warp_slider,
            sw_auto_track,
            sw_ka_boost,
            sw_thermal_guard,
            sw_redundant_relay,
            open_playbooks: vec![0, 1],
            on_select_beacon,
            on_ping_beacon,
            on_open_maneuver,
        }
    }

    pub fn sync(&mut self, snapshot: AnalyticsSnapshot, cx: &mut Context<Self>) {
        self.snapshot = snapshot;
        let items = build_constellation_tree_items(&self.snapshot);
        self.constellation_tree.update(cx, |tree, cx| {
            tree.set_items(items, cx);
        });
        cx.notify();
    }

    pub fn set_tab(&mut self, tab: AnalyticsTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        cx.notify();
    }

    pub fn active_tab(&self) -> AnalyticsTab {
        self.active_tab
    }

    fn render_signals_tab(&self, cx: &App) -> AnyElement {
        let t = theme::current(cx);
        let mono = theme::mono_font();
        let b = self.snapshot.selected_beacon();
        let (base_snr, _) = orbital::beacon_snr_and_loss(b);
        let gain_trim = f64::from(self.gain_trim_slider.read(cx).value().start());

        // 1. Dual-Series AreaChart: Ka-Band Signal Margin & Demod SNR Envelope (24 epochs)
        let mut envelope_data = Vec::with_capacity(24);
        for i in 0..24usize {
            let h = b.history[i % b.history.len()] as f64;
            let wave = ((i as f64) * 0.42 + self.snapshot.mission_seconds * 0.05).sin() * 1.4;
            let margin = ((b.link_margin_db as f64) * (0.76 + (h / 100.0) * 0.34)
                + wave
                + gain_trim * 0.35)
                .clamp(2.0, 28.0);
            let snr = (f64::from(base_snr) * (0.82 + (h / 100.0) * 0.24) + wave * 0.8)
                .clamp(4.0, 32.0);
            let label = if i == 23 {
                "NOW".to_string()
            } else {
                format!("-{}m", 23 - i)
            };
            envelope_data.push(SignalEnvelopePoint {
                epoch: label.into(),
                margin_db: (margin * 10.0).round() / 10.0,
                snr_db: (snr * 10.0).round() / 10.0,
            });
        }

        let area_chart = AreaChart::new(envelope_data)
            .id("analytics-signal-area")
            .appear(false)
            .x(|d| d.epoch.clone())
            .y(|d| d.snr_db)
            .stroke(t.accent_bright)
            .fill(t.accent.opacity(0.24))
            .natural()
            .name("Demod SNR (dB)")
            .y(|d| d.margin_db)
            .stroke(t.nominal)
            .fill(t.nominal.opacity(0.18))
            .natural()
            .name("Link Margin (dB)")
            .y_axis(true)
            .y_tick_count(4)
            .y_tick_format(|v| format!("{v:.0} dB"))
            .tick_margin(4)
            .tooltip_title(|d| format!("Epoch {}", d.epoch).into())
            .tooltip_value(|_, _, v| format!("{v:.1} dB").into());

        // 2. CandlestickChart: 12-Pass RF Carrier Jitter OHLC Envelope
        let mut candles = Vec::with_capacity(12);
        for i in 0..12usize {
            let sample = b.history[i % b.history.len()] as f64;
            let prev = b.history[(i + 11) % b.history.len()] as f64;
            let open = 6.0 + (prev / 100.0) * 14.0;
            let close = 6.0 + (sample / 100.0) * 14.0;
            let high = open.max(close) + 1.4 + ((i % 3) as f64) * 0.45;
            let low = (open.min(close) - 1.2 - (((i + 1) % 3) as f64) * 0.35).max(1.5);
            candles.push(PassJitterCandle {
                pass: format!("P{:02}", i + 1).into(),
                open: (open * 10.0).round() / 10.0,
                high: (high * 10.0).round() / 10.0,
                low: (low * 10.0).round() / 10.0,
                close: (close * 10.0).round() / 10.0,
            });
        }

        let candle_chart = CandlestickChart::new(candles)
            .id("analytics-pass-candlestick")
            .appear(false)
            .x(|d| d.pass.clone())
            .open(|d| d.open)
            .high(|d| d.high)
            .low(|d| d.low)
            .close(|d| d.close)
            .bullish(t.nominal)
            .bearish(t.anomaly)
            .tick_margin(2)
            .tooltip_title(|d| format!("Pass Window {}", d.pass).into())
            .tooltip_value(|_, _, v| format!("{v:.1} dB").into());

        // 3. BarChart: Active Sector Beacons Link Margin Comparison with Gradient Fill
        let sector_beacons: Vec<BeaconMarginPoint> = self
            .snapshot
            .beacons
            .iter()
            .filter(|x| x.sector == self.snapshot.active_sector)
            .map(|x| {
                let short = x.id.split('-').next_back().unwrap_or(&x.id).to_string();
                BeaconMarginPoint {
                    code: short.into(),
                    margin_db: f64::from(x.link_margin_db),
                    status: x.status,
                }
            })
            .collect();
        let c_nom = t.nominal;
        let c_cau = t.caution;
        let c_ano = t.anomaly;
        let bar_chart = BarChart::new(sector_beacons)
            .id("analytics-beacon-margins")
            .appear(false)
            .band(|d| d.code.clone())
            .value(|d| d.margin_db)
            .fill_gradient(move |d, _, _| {
                let c = match d.status {
                    BeaconStatus::Nominal => c_nom,
                    BeaconStatus::Degraded => c_cau,
                    BeaconStatus::Alert => c_ano,
                };
                [linear_color_stop(c.opacity(0.32), 0.0), linear_color_stop(c, 1.0)]
            })
            .value_axis(true)
            .value_tick_count(4)
            .value_tick_format(|v| format!("{v:.0}"))
            .name("Link Margin")
            .tooltip_value(|_, v| format!("{v:.1} dB").into());

        // 4. LineChart: Orbital Doppler Trajectory Across Active Pass
        let sat = self.snapshot.selected_satellite();
        let el = KeplerElements::for_satellite(sat);
        let (slat, slon, salt) = orbital::sector_geodetic(self.snapshot.active_sector);
        let mut doppler_points = Vec::with_capacity(15);
        for i in 0..15usize {
            let offset_s = (i as f64 - 7.0) * 55.0;
            let st = orbital::propagate(el, self.snapshot.mission_seconds * 12.0 + offset_s);
            let look = orbital::compute_look_angles(slat, slon, salt, st, el.carrier_ghz);
            doppler_points.push(DopplerPoint {
                minute: format!("T{:+}", i as i32 - 7).into(),
                doppler_khz: (look.doppler_khz * 10.0).round() / 10.0,
            });
        }
        let doppler_chart = LineChart::new(doppler_points)
            .id("analytics-doppler-line")
            .appear(false)
            .x(|d| d.minute.clone())
            .y(|d| d.doppler_khz)
            .stroke(t.orbit_arc)
            .natural()
            .dot()
            .y_axis(true)
            .tick_margin(3)
            .name("Doppler Offset")
            .tooltip_value(|_, v| format!("{v:+.1} kHz").into());

        v_flex()
            .id("analytics-panel-signals")
            .test_support()
            .w_full()
            .gap_3()
            .child(chart_card(
                "KA-BAND SNR & LINK MARGIN ENVELOPE (24 EPOCHS)",
                format!("{} · {:.1} dB MARGIN", b.id, b.link_margin_db),
                t.accent_bright,
                px(164.),
                area_chart.into_any_element(),
                &t,
                &mono,
            ))
            .child(chart_card(
                "ORBITAL PASS RSSI JITTER (OHLC CANDLESTICK)",
                "12-WINDOW VARIANCE".into(),
                t.nominal,
                px(152.),
                candle_chart.into_any_element(),
                &t,
                &mono,
            ))
            .child(chart_card(
                format!("SECTOR LINK MARGIN · {}", self.snapshot.active_sector.code()),
                "GRADIENT BAR".into(),
                t.accent,
                px(150.),
                bar_chart.into_any_element(),
                &t,
                &mono,
            ))
            .child(chart_card(
                format!("DOPPLER SHIFT CURVE · {}", sat.id),
                format!("{:.1} GHz CARRIER", el.carrier_ghz),
                t.orbit_arc,
                px(148.),
                doppler_chart.into_any_element(),
                &t,
                &mono,
            ))
            .into_any_element()
    }

    fn render_fleet_flow_tab(&self, cx: &App) -> AnyElement {
        let t = theme::current(cx);
        let mono = theme::mono_font();

        // 5. SankeyChart: Orbital Constellation -> RF Relays -> Sectors -> Downlink Endpoints
        let nodes = vec![
            TelemetryFlowNode { label: "MRD-SAT-01".into(), color: t.orbit_arc },
            TelemetryFlowNode { label: "MRD-SAT-04".into(), color: t.nominal },
            TelemetryFlowNode { label: "MRD-SAT-09".into(), color: t.caution },
            TelemetryFlowNode { label: "Ka 32GHz".into(), color: t.accent_bright },
            TelemetryFlowNode { label: "X 8.4GHz".into(), color: t.accent },
            TelemetryFlowNode { label: "OLYMPUS-1".into(), color: t.nominal },
            TelemetryFlowNode { label: "ARCADIA-7".into(), color: t.orbit_arc },
            TelemetryFlowNode { label: "VALLES-03".into(), color: t.caution },
            TelemetryFlowNode { label: "DSN Primary".into(), color: t.accent_bright },
            TelemetryFlowNode { label: "Vault Archive".into(), color: t.text_secondary },
        ];
        let links = vec![
            SankeyLink::new(0, 3, 168.0),
            SankeyLink::new(0, 4, 24.0),
            SankeyLink::new(1, 3, 122.0),
            SankeyLink::new(1, 4, 38.0),
            SankeyLink::new(2, 3, 64.0),
            SankeyLink::new(2, 4, 48.0),
            SankeyLink::new(3, 5, 148.0),
            SankeyLink::new(3, 6, 126.0),
            SankeyLink::new(3, 7, 80.0),
            SankeyLink::new(4, 5, 36.0),
            SankeyLink::new(4, 6, 40.0),
            SankeyLink::new(4, 7, 34.0),
            SankeyLink::new(5, 8, 134.0),
            SankeyLink::new(5, 9, 50.0),
            SankeyLink::new(6, 8, 118.0),
            SankeyLink::new(6, 9, 48.0),
            SankeyLink::new(7, 8, 72.0),
            SankeyLink::new(7, 9, 42.0),
        ];
        let sankey = SankeyChart::new(nodes, links)
            .id("analytics-telemetry-sankey")
            .appear(false)
            .node_width(10.0)
            .node_padding(10.0)
            .node_corner_radius(px(3.))
            .node_color(|n| n.color)
            .node_label(|n| n.label.clone())
            .value_label(|_, v| format!("{v:.0} Mbps").into())
            .tooltip_name(|n| n.label.clone())
            .tooltip_value(|_, v| format!("{v:.1} Mbps").into());

        // 6. PieChart #1: Constellation Operational Status Donut
        let nom = self
            .snapshot
            .beacons
            .iter()
            .filter(|b| b.status == BeaconStatus::Nominal)
            .count() as f32;
        let deg = self
            .snapshot
            .beacons
            .iter()
            .filter(|b| b.status == BeaconStatus::Degraded)
            .count() as f32;
        let alrt = self
            .snapshot
            .beacons
            .iter()
            .filter(|b| b.status == BeaconStatus::Alert)
            .count() as f32;
        let sats = self.snapshot.satellites.len() as f32;
        let status_slices = vec![
            FleetStatusSlice { label: "Nominal".into(), count: nom, color: t.nominal },
            FleetStatusSlice { label: "Orbital".into(), count: sats, color: t.orbit_arc },
            FleetStatusSlice { label: "Degraded".into(), count: deg.max(1.0), color: t.caution },
            FleetStatusSlice { label: "Alert".into(), count: alrt.max(1.0), color: t.anomaly },
        ];
        let status_pie = PieChart::new(status_slices)
            .id("analytics-status-pie")
            .appear(false)
            .inner_radius_ratio(0.56)
            .pad_angle(0.03)
            .value(|d| d.count)
            .color(|d| d.color)
            .label(|d| format!("{} ({:.0})", d.label, d.count).into())
            .label_color(t.text_secondary)
            .tooltip_name(|d| d.label.clone())
            .tooltip_value(|_, v, pct| format!("{v:.0} assets ({pct:.0}%)").into());

        // 7. PieChart #2: Spacecraft 28V Power Rail Allocation Donut
        let power_slices = vec![
            PowerBudgetSlice { rail: "Ka HPA".into(), watts: 54.0, color: t.accent_bright },
            PowerBudgetSlice { rail: "SAR Radar".into(), watts: 38.0, color: t.orbit_arc },
            PowerBudgetSlice { rail: "ADCS".into(), watts: 19.0, color: t.nominal },
            PowerBudgetSlice { rail: "Thermal".into(), watts: 17.0, color: t.caution },
            PowerBudgetSlice { rail: "CDH/FEC".into(), watts: 14.0, color: t.text_dim },
        ];
        let power_pie = PieChart::new(power_slices)
            .id("analytics-power-pie")
            .appear(false)
            .inner_radius_ratio(0.56)
            .pad_angle(0.025)
            .value(|d| d.watts)
            .color(|d| d.color)
            .label(|d| format!("{} {:.0}W", d.rail, d.watts).into())
            .label_color(t.text_secondary)
            .tooltip_name(|d| d.rail.clone())
            .tooltip_value(|_, v, pct| format!("{v:.0} W ({pct:.0}%)").into());

        // 8. AreaChart #2: Aggregate Downlink Bandwidth (Ka vs X Band over 12h)
        let mut bw_data = Vec::with_capacity(12);
        for h in 0..12usize {
            let phase = (h as f64) * 0.55;
            let ka = 340.0 + phase.sin() * 68.0 + (phase * 0.5).cos() * 22.0;
            let x = 96.0 + (phase * 0.8 + 1.0).cos() * 24.0;
            bw_data.push(ThroughputPoint {
                hour: format!("T+{h:02}h").into(),
                ka_mbps: (ka * 10.0).round() / 10.0,
                x_mbps: (x * 10.0).round() / 10.0,
            });
        }
        let bw_area = AreaChart::new(bw_data)
            .id("analytics-bandwidth-area")
            .appear(false)
            .x(|d| d.hour.clone())
            .y(|d| d.ka_mbps)
            .stroke(t.accent_bright)
            .fill(t.accent.opacity(0.22))
            .natural()
            .name("Ka-Band 32GHz")
            .y(|d| d.x_mbps)
            .stroke(t.caution)
            .fill(t.caution.opacity(0.18))
            .natural()
            .name("X-Band 8.4GHz")
            .y_axis(true)
            .y_tick_count(4)
            .y_tick_format(|v| format!("{v:.0}"))
            .tick_margin(2)
            .tooltip_value(|_, _, v| format!("{v:.1} Mbps").into());

        // 9. BarChart #2: Cross-Sector Health Index
        let sector_score = |sec: SectorId| -> f64 {
            let list: Vec<&Beacon> = self.snapshot.beacons.iter().filter(|b| b.sector == sec).collect();
            if list.is_empty() {
                return 0.0;
            }
            let sum: f64 = list
                .iter()
                .map(|b| f64::from(b.battery_pct) * 0.5 + f64::from(b.link_margin_db) * 2.5)
                .sum();
            (sum / list.len() as f64).clamp(20.0, 100.0)
        };
        let sector_bars = vec![
            SectorHealthPoint {
                sector: "OLYMPUS-1".into(),
                score: sector_score(SectorId::Olympus1),
                color: t.nominal,
            },
            SectorHealthPoint {
                sector: "ARCADIA-7".into(),
                score: sector_score(SectorId::Arcadia7),
                color: t.orbit_arc,
            },
            SectorHealthPoint {
                sector: "VALLES-03".into(),
                score: sector_score(SectorId::Valles03),
                color: t.caution,
            },
            SectorHealthPoint {
                sector: "ORBIT-BUS".into(),
                score: 96.4,
                color: t.accent_bright,
            },
        ];
        let sector_bar_chart = BarChart::new(sector_bars)
            .id("analytics-sector-health-bar")
            .appear(false)
            .band(|d| d.sector.clone())
            .value(|d| d.score)
            .fill_gradient(|d, _, _| {
                [
                    linear_color_stop(d.color.opacity(0.35), 0.0),
                    linear_color_stop(d.color, 1.0),
                ]
            })
            .value_axis(true)
            .value_tick_count(4)
            .name("Health Score")
            .tooltip_value(|_, v| format!("{v:.1}%").into());

        v_flex()
            .id("analytics-panel-flow")
            .test_support()
            .w_full()
            .gap_3()
            .child(chart_card(
                "ORBITAL TELEMETRY BANDWIDTH FLOW (SANKEY)",
                "464 Mbps TOTAL".into(),
                t.accent_bright,
                px(196.),
                sankey.into_any_element(),
                &t,
                &mono,
            ))
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(chart_card(
                            "FLEET STATUS",
                            "22 ASSETS".into(),
                            t.nominal,
                            px(154.),
                            status_pie.into_any_element(),
                            &t,
                            &mono,
                        )),
                    )
                    .child(
                        div().flex_1().min_w_0().child(chart_card(
                            "28V BUS POWER",
                            "142 W NOM".into(),
                            t.caution,
                            px(154.),
                            power_pie.into_any_element(),
                            &t,
                            &mono,
                        )),
                    ),
            )
            .child(chart_card(
                "AGGREGATE DOWNLINK THROUGHPUT (Ka vs X BAND)",
                "12H PROFILE".into(),
                t.accent,
                px(146.),
                bw_area.into_any_element(),
                &t,
                &mono,
            ))
            .child(chart_card(
                "CROSS-SECTOR COMPOSITE HEALTH INDEX",
                "WEIGHTED %".into(),
                t.nominal,
                px(142.),
                sector_bar_chart.into_any_element(),
                &t,
                &mono,
            ))
            .into_any_element()
    }

    fn render_health_tree_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::current(cx);
        let mono = theme::mono_font();
        let b = self.snapshot.selected_beacon();
        let (snr, loss) = orbital::beacon_snr_and_loss(b);

        // 10. RadarChart #1: 6-Axis Subsystem Health Spider Chart
        let sub_radar_data = vec![
            SubsystemRadarPoint {
                axis: "Solar EPS".into(),
                active_score: f64::from(b.battery_pct.max(40)),
                baseline_score: 88.0,
            },
            SubsystemRadarPoint {
                axis: "Battery".into(),
                active_score: f64::from(b.battery_pct),
                baseline_score: 84.0,
            },
            SubsystemRadarPoint {
                axis: "Thermal".into(),
                active_score: (100.0 - (f64::from(b.thermal_c) - 18.0).abs() * 1.4).clamp(35.0, 98.0),
                baseline_score: 90.0,
            },
            SubsystemRadarPoint {
                axis: "Ka HPA".into(),
                active_score: (f64::from(b.link_margin_db) * 4.4).clamp(25.0, 99.0),
                baseline_score: 82.0,
            },
            SubsystemRadarPoint {
                axis: "Cryo LNA".into(),
                active_score: (f64::from(snr) * 3.8).clamp(28.0, 99.0),
                baseline_score: 86.0,
            },
            SubsystemRadarPoint {
                axis: "LDPC FEC".into(),
                active_score: (100.0 - f64::from(loss) * 9.0).clamp(30.0, 99.0),
                baseline_score: 95.0,
            },
        ];
        let sub_radar = RadarChart::new(sub_radar_data)
            .id("analytics-subsystem-radar")
            .appear(false)
            .max_value(100.0)
            .label(|d| d.axis.clone())
            .label_color(t.text_dim)
            .value(|d| d.active_score)
            .stroke(t.accent_bright)
            .fill(t.accent.opacity(0.28))
            .name(b.id.clone())
            .value(|d| d.baseline_score)
            .stroke(t.nominal)
            .fill(t.nominal.opacity(0.14))
            .name("Fleet Baseline")
            .tooltip_value(|_, _, v| format!("{v:.0}%").into());

        // 11. RadarChart #2: 5-Axis Ka vs X RF Quality Spider
        let rf_radar_data = vec![
            OrbitalQualityPoint { metric: "Throughput".into(), ka_band: 96.0, x_band: 48.0 },
            OrbitalQualityPoint { metric: "Rain Fade".into(), ka_band: 72.0, x_band: 94.0 },
            OrbitalQualityPoint { metric: "Beam Focus".into(), ka_band: 94.0, x_band: 76.0 },
            OrbitalQualityPoint { metric: "Doppler Tol.".into(), ka_band: 79.0, x_band: 91.0 },
            OrbitalQualityPoint { metric: "Link Margin".into(), ka_band: 84.0, x_band: 89.0 },
        ];
        let rf_radar = RadarChart::new(rf_radar_data)
            .id("analytics-rf-quality-radar")
            .appear(false)
            .max_value(100.0)
            .label(|d| d.metric.clone())
            .label_color(t.text_dim)
            .value(|d| d.ka_band)
            .stroke(t.orbit_arc)
            .fill(t.orbit_arc.opacity(0.24))
            .name("Ka 32GHz")
            .value(|d| d.x_band)
            .stroke(t.caution)
            .fill(t.caution.opacity(0.18))
            .name("X 8.4GHz")
            .tooltip_value(|_, _, v| format!("{v:.0} pts").into());

        // 12. LineChart #2: Thermal Radiator Bus Trajectory (16 epochs)
        let mut thermal_pts = Vec::with_capacity(16);
        for i in 0..16usize {
            let cyc = ((i as f64) * 0.45).sin() * 4.5;
            let temp = f64::from(b.thermal_c) + cyc;
            thermal_pts.push(ThermalBusPoint {
                step: format!("E{i:02}").into(),
                temp_c: (temp * 10.0).round() / 10.0,
            });
        }
        let thermal_line = LineChart::new(thermal_pts)
            .id("analytics-thermal-line")
            .appear(false)
            .x(|d| d.step.clone())
            .y(|d| d.temp_c)
            .stroke(t.caution)
            .natural()
            .dot()
            .y_axis(true)
            .tick_margin(3)
            .name("Radiator Temp")
            .tooltip_value(|_, v| format!("{v:+.1} °C").into());

        // 13. Circular Gauges (`ProgressCircle`) & Linear Bars (`Progress`)
        let fleet_nom_pct = (self
            .snapshot
            .beacons
            .iter()
            .filter(|x| x.status == BeaconStatus::Nominal)
            .count() as f32
            / self.snapshot.beacons.len().max(1) as f32)
            * 100.0;
        let link_lock_pct = (b.link_margin_db / 22.0 * 100.0).clamp(15.0, 99.0);
        let thermal_margin_pct = (100.0 - (b.thermal_c as f32 - 15.0).abs() * 1.3).clamp(30.0, 99.0);

        let gauges = h_flex()
            .w_full()
            .gap_2()
            .child(gauge_tile("FLEET", fleet_nom_pct, t.nominal, "gauge-fleet", &t, &mono))
            .child(gauge_tile("BATTERY", b.battery_pct as f32, t.accent_bright, "gauge-batt", &t, &mono))
            .child(gauge_tile("RF LOCK", link_lock_pct, t.orbit_arc, "gauge-rf", &t, &mono))
            .child(gauge_tile("THERMAL", thermal_margin_pct, t.caution, "gauge-thm", &t, &mono));

        let bars_card = v_flex()
            .p_2p5()
            .gap_2()
            .rounded(t.radius_card)
            .bg(t.card)
            .border_1()
            .border_color(t.border_subtle)
            .child(
                div()
                    .font_family(mono.clone())
                    .text_size(px(9.5))
                    .font_weight(FontWeight::BOLD)
                    .text_color(t.text_dim)
                    .child("SUBSYSTEM TELEMETRY BARS"),
            )
            .child(progress_row("EPS Solar Array", b.battery_pct.max(48) as f32, t.nominal, "prog-eps", &t, &mono))
            .child(progress_row("Ka-Band HPA Headroom", link_lock_pct, t.accent_bright, "prog-hpa", &t, &mono))
            .child(progress_row("LDPC Frame Integrity", (100.0 - loss * 8.0).clamp(40.0, 99.5), t.orbit_arc, "prog-fec", &t, &mono))
            .child(progress_row("Propellant Reserve", 78.4, t.caution, "prog-prop", &t, &mono));

        // 14. Virtualized `Tree` Explorer for Constellation Hierarchy
        let on_sel = self.on_select_beacon.clone();
        let selected_id = self.snapshot.selected_beacon_id.clone();
        let mono_tree = mono.clone();
        let t_tree = t;
        let tree_el = Tree::new(&self.constellation_tree, move |ix, entry, selected, _window, _cx| {
            let id = entry.item().id.clone();
            let label = entry.item().label.clone();
            let depth = entry.depth();
            let is_folder = entry.is_folder();
            let is_expanded = entry.is_expanded();
            let is_active_beacon = id.as_ref() == selected_id.as_str();
            let cb = on_sel.clone();
            let icon = if is_folder {
                if is_expanded {
                    MeridianIcon::ChevronDown
                } else {
                    MeridianIcon::ChevronRight
                }
            } else if id.starts_with("MRD-SAT") {
                MeridianIcon::Globe
            } else {
                MeridianIcon::Pin
            };
            let fg = if is_active_beacon || selected {
                t_tree.accent_bright
            } else if is_folder {
                t_tree.text
            } else {
                t_tree.text_secondary
            };

            ListItem::new(("constellation-tree-row", ix))
                .accessibility_label(label.clone())
                .pl(px(8. + (depth as f32) * 14.))
                .py(px(3.))
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(icon.icon().xsmall().text_color(fg))
                        .child(
                            div()
                                .font_family(mono_tree.clone())
                                .text_size(px(10.5))
                                .font_weight(if is_folder || is_active_beacon {
                                    FontWeight::SEMIBOLD
                                } else {
                                    FontWeight::NORMAL
                                })
                                .text_color(fg)
                                .child(label),
                        ),
                )
                .on_click(move |_, window, cx| {
                    if !is_folder {
                        cb(id.to_string(), window, cx);
                    }
                })
        });

        v_flex()
            .id("analytics-panel-health")
            .test_support()
            .w_full()
            .gap_3()
            .child(gauges)
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(chart_card(
                            "SUBSYSTEM HEALTH RADAR",
                            b.id.clone(),
                            t.accent_bright,
                            px(184.),
                            sub_radar.into_any_element(),
                            &t,
                            &mono,
                        )),
                    )
                    .child(
                        div().flex_1().min_w_0().child(chart_card(
                            "Ka vs X BAND QUALITY",
                            "5-AXIS RF".into(),
                            t.orbit_arc,
                            px(184.),
                            rf_radar.into_any_element(),
                            &t,
                            &mono,
                        )),
                    ),
            )
            .child(bars_card)
            .child(chart_card(
                "THERMAL RADIATOR BUS CURVE",
                format!("{:+}°C LIVE", b.thermal_c),
                t.caution,
                px(138.),
                thermal_line.into_any_element(),
                &t,
                &mono,
            ))
            .child(
                v_flex()
                    .p_2p5()
                    .gap_1p5()
                    .rounded(t.radius_card)
                    .bg(t.card)
                    .border_1()
                    .border_color(t.border_subtle)
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_size(px(9.5))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.accent)
                                    .child("CONSTELLATION HIERARCHY TREE"),
                            )
                            .child(
                                div()
                                    .font_family(mono)
                                    .text_size(px(9.))
                                    .text_color(t.text_dim)
                                    .child("Click leaf to focus"),
                            ),
                    )
                    .child(div().w_full().h(px(196.)).child(tree_el)),
            )
            .into_any_element()
    }

    fn render_playbooks_tab(&self, cx: &mut Context<Self>) -> AnyElement {
        let t = theme::current(cx);
        let mono = theme::mono_font();
        let b = self.snapshot.selected_beacon();
        let sat = self.snapshot.selected_satellite();
        let el = KeplerElements::for_satellite(sat);
        let (snr, loss) = orbital::beacon_snr_and_loss(b);
        let gain_trim = self.gain_trim_slider.read(cx).value().start();
        let warp = self.time_warp_slider.read(cx).value().start();

        // 15. Accordion: 6 Interactive Spacecraft Subsystem Diagnostic Playbooks
        let open_set = self.open_playbooks.clone();
        let weak_acc = cx.weak_entity();
        let accordion = Accordion::new("meridian-diagnostics-accordion")
            .multiple(true)
            .small()
            .on_toggle_click(move |indices, _, cx| {
                let next = indices.to_vec();
                let _ = weak_acc.update(cx, |this, cx| {
                    this.open_playbooks = next;
                    cx.notify();
                });
            })
            .item(|item| {
                item.open(open_set.contains(&0))
                    .title("01 · EPS Solar Photovoltaic & 4S2P Li-Ion Bus")
                    .child(playbook_body(
                        &format!(
                            "State of Charge: {}% · Bus Voltage: 28.4 V · Cell delta: 11 mV. \
                             Verify MPPT string balance prior to eclipse entry.",
                            b.battery_pct
                        ),
                        &t,
                        &mono,
                    ))
            })
            .item(|item| {
                item.open(open_set.contains(&1))
                    .title("02 · Ka-Band 32 GHz Solid-State HPA & Cryo-LNA")
                    .child(playbook_body(
                        &format!(
                            "Carrier: {} dBm · SNR: {snr:.1} dB · Link Margin: {:.1} dB. \
                             Switch to X-band 8.42 GHz hot standby if rain-fade drops margin < 4.0 dB.",
                            b.signal_dbm, b.link_margin_db
                        ),
                        &t,
                        &mono,
                    ))
            })
            .item(|item| {
                item.open(open_set.contains(&2))
                    .title("03 · Active Thermal Louver & Cryocooler Loop")
                    .child(playbook_body(
                        &format!(
                            "Deck Temperature: {:+}°C · Radiator vanes modulated at 84% open. \
                             Engage thermal guard automatically above +42°C.",
                            b.thermal_c
                        ),
                        &t,
                        &mono,
                    ))
            })
            .item(|item| {
                item.open(open_set.contains(&3))
                    .title("04 · ADCS Dual Star Tracker & Azimuth Gimbal")
                    .child(playbook_body(
                        &format!(
                            "Pointing Azimuth: {:03}° · Jitter: 0.012° RMS · Quaternion lock nominal. \
                             Momentum wheel desaturation scheduled at next apogee.",
                            b.azimuth_deg
                        ),
                        &t,
                        &mono,
                    ))
            })
            .item(|item| {
                item.open(open_set.contains(&4))
                    .title("05 · CDH Radiation-Hardened NVMe & ECC Scrub")
                    .child(playbook_body(
                        "61.4% non-volatile buffer free · 0 uncorrectable SEU events in last 72h. \
                         Downlink ring buffer synchronized with DSN Primary.",
                        &t,
                        &mono,
                    ))
            })
            .item(|item| {
                item.open(open_set.contains(&5))
                    .title("06 · LDPC / Reed-Solomon Forward Error Correction")
                    .child(playbook_body(
                        &format!(
                            "Measured Packet Loss: {loss:.2}% · RTT: {} ms · Frame sync locked. \
                             Rate-3/4 LDPC coding delivers 6.2 dB coding gain.",
                            b.latency_ms
                        ),
                        &t,
                        &mono,
                    ))
            });

        // 16. DescriptionList #1 & #2: Precision Ephemeris & Hardware Spec Tables
        let ephemeris_spec = DescriptionList::horizontal()
            .columns(2)
            .small()
            .label_width(px(92.))
            .child(DescriptionItem::new("Satellite").value(sat.id.clone()))
            .child(DescriptionItem::new("Inclination").value(format!("{:.2}°", el.inclination_deg)))
            .child(DescriptionItem::new("Semi-Major").value(format!("{:.1} km", el.semi_major_axis_km)))
            .child(DescriptionItem::new("Eccentricity").value(format!("{:.4}", el.eccentricity)))
            .child(DescriptionItem::new("Carrier").value(format!("{:.2} GHz", el.carrier_ghz)))
            .child(DescriptionItem::new("Dish Gain").value(format!("{:.1} dBi", self.snapshot.dish_gain_dbi)));

        let beacon_spec = DescriptionList::horizontal()
            .columns(2)
            .small()
            .label_width(px(92.))
            .child(DescriptionItem::new("Beacon ID").value(b.id.clone()))
            .child(DescriptionItem::new("Sector").value(b.sector.code()))
            .child(DescriptionItem::new("Coordinates").value(b.coords.clone()))
            .child(DescriptionItem::new("Altitude").value(format!("{} m", b.altitude_m)))
            .child(DescriptionItem::new("Status").value(b.status.label()))
            .child(DescriptionItem::new("Encryption").value(if self.snapshot.settings.telemetry_encryption {
                "AES-256-GCM"
            } else {
                "BYPASS"
            }));

        // 17. Interactive Switches, Sliders, Tags, Badges, and Action Buttons
        let w0 = cx.weak_entity();
        let w1 = cx.weak_entity();
        let w2 = cx.weak_entity();
        let w3 = cx.weak_entity();
        let ping_fn = self.on_ping_beacon.clone();
        let burn_fn = self.on_open_maneuver.clone();

        let controls_card = v_flex()
            .p_3()
            .gap_2p5()
            .rounded(t.radius_card)
            .bg(t.card)
            .border_1()
            .border_color(t.border_subtle)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .font_family(mono.clone())
                            .text_size(px(9.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.accent_bright)
                            .child("LIVE RF & SERVO HARDWARE CONTROLS"),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .gap_1p5()
                            .child(Tag::success().small().child("DSN LOCK"))
                            .child(
                                Badge::new()
                                    .count(self.snapshot.satellites.len())
                                    .child(Tag::info().small().child("SATS")),
                            ),
                    ),
            )
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_2()
                            .child(
                                Switch::new("deck-sw-autotrack")
                                    .checked(self.sw_auto_track)
                                    .label("Auto-Track Servo")
                                    .small()
                                    .on_click(move |v, _, cx| {
                                        let next = *v;
                                        let _ = w0.update(cx, |this, cx| {
                                            this.sw_auto_track = next;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Switch::new("deck-sw-kaboost")
                                    .checked(self.sw_ka_boost)
                                    .label("Ka High-Gain Boost")
                                    .small()
                                    .on_click(move |v, _, cx| {
                                        let next = *v;
                                        let _ = w1.update(cx, |this, cx| {
                                            this.sw_ka_boost = next;
                                            cx.notify();
                                        });
                                    }),
                            ),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .gap_2()
                            .child(
                                Switch::new("deck-sw-thermal")
                                    .checked(self.sw_thermal_guard)
                                    .label("Thermal Safeguard")
                                    .small()
                                    .on_click(move |v, _, cx| {
                                        let next = *v;
                                        let _ = w2.update(cx, |this, cx| {
                                            this.sw_thermal_guard = next;
                                            cx.notify();
                                        });
                                    }),
                            )
                            .child(
                                Switch::new("deck-sw-relay")
                                    .checked(self.sw_redundant_relay)
                                    .label("Redundant X-Relay")
                                    .small()
                                    .on_click(move |v, _, cx| {
                                        let next = *v;
                                        let _ = w3.update(cx, |this, cx| {
                                            this.sw_redundant_relay = next;
                                            cx.notify();
                                        });
                                    }),
                            ),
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
                                    .font_family(mono.clone())
                                    .text_size(px(9.5))
                                    .text_color(t.text_dim)
                                    .child("RF GAIN ATTENUATION TRIM"),
                            )
                            .child(
                                div()
                                    .font_family(mono.clone())
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.accent_bright)
                                    .child(format!("{gain_trim:+.1} dB")),
                            ),
                    )
                    .child(
                        Slider::new(&self.gain_trim_slider)
                            .accessibility_label("RF gain trim dB"),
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
                                    .font_family(mono.clone())
                                    .text_size(px(9.5))
                                    .text_color(t.text_dim)
                                    .child("ORBITAL PROPAGATOR TIME WARP"),
                            )
                            .child(
                                div()
                                    .font_family(mono)
                                    .text_size(px(10.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(t.nominal)
                                    .child(format!("{warp:.0}x REALTIME")),
                            ),
                    )
                    .child(
                        Slider::new(&self.time_warp_slider)
                            .accessibility_label("Orbital propagator time warp"),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .child(
                        Button::new("deck-ping-beacon-btn")
                            .primary()
                            .small()
                            .label("Ping Active Beacon")
                            .on_click(move |_, window, cx| ping_fn(window, cx)),
                    )
                    .child(
                        Button::new("deck-open-maneuver-btn")
                            .outline()
                            .small()
                            .label("Plan Delta-V Burn")
                            .on_click(move |_, window, cx| burn_fn(window, cx)),
                    ),
            );

        v_flex()
            .id("analytics-panel-playbooks")
            .test_support()
            .w_full()
            .gap_3()
            .child(controls_card)
            .child(
                v_flex()
                    .gap_1p5()
                    .child(
                        div()
                            .font_family(theme::mono_font())
                            .text_size(px(9.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_dim)
                            .child("ORBITAL EPHEMERIS SPECIFICATION"),
                    )
                    .child(ephemeris_spec),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(
                        div()
                            .font_family(theme::mono_font())
                            .text_size(px(9.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_dim)
                            .child("BEACON CALIBRATION SPECIFICATION"),
                    )
                    .child(beacon_spec),
            )
            .child(
                v_flex()
                    .gap_1p5()
                    .child(
                        div()
                            .font_family(theme::mono_font())
                            .text_size(px(9.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_dim)
                            .child("SUBSYSTEM DIAGNOSTIC PLAYBOOKS"),
                    )
                    .child(accordion),
            )
            .into_any_element()
    }
}

impl Render for TelemetryAnalyticsDeck {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::current(cx);
        let mono = theme::mono_font();
        let ui_font = theme::ui_font();

        let mut tabs = h_flex()
            .id("analytics-deck-tabs")
            .test_support()
            .w_full()
            .p(px(2.))
            .gap_1()
            .rounded(t.radius_control)
            .bg(t.input_bg)
            .border_1()
            .border_color(t.border_subtle);

        for tab in AnalyticsTab::ALL {
            let selected = self.active_tab == tab;
            tabs = tabs.child(
                div()
                    .id(tab.id())
                    .test_support()
                    .role(Role::Tab)
                    .aria_label(format!("Analytics view {}", tab.label()))
                    .flex_1()
                    .py(px(4.))
                    .text_center()
                    .rounded(px(5.))
                    .cursor_pointer()
                    .font_family(mono.clone())
                    .text_size(px(10.))
                    .font_weight(if selected {
                        FontWeight::BOLD
                    } else {
                        FontWeight::MEDIUM
                    })
                    .bg(if selected {
                        t.card_elevated
                    } else {
                        theme::no_fill()
                    })
                    .text_color(if selected {
                        t.accent_bright
                    } else {
                        t.text_dim
                    })
                    .hover(move |s| s.bg(t.card_hover))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_tab(tab, cx);
                    }))
                    .child(tab.label()),
            );
        }

        let body = match self.active_tab {
            AnalyticsTab::Signals => self.render_signals_tab(cx),
            AnalyticsTab::FleetFlow => self.render_fleet_flow_tab(cx),
            AnalyticsTab::HealthTree => self.render_health_tree_tab(cx),
            AnalyticsTab::Playbooks => self.render_playbooks_tab(cx),
        };

        v_flex()
            .id("meridian-analytics-deck")
            .test_support()
            .role(Role::Region)
            .aria_label("GPU Telemetry Analytics Deck")
            .size_full()
            .bg(t.panel)
            .font_family(ui_font)
            .child(
                v_flex()
                    .w_full()
                    .p_3()
                    .gap_2()
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(MeridianIcon::Cpu.icon().xsmall().text_color(t.accent))
                                    .child(
                                        div()
                                            .font_family(mono.clone())
                                            .text_size(px(10.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(t.text)
                                            .child("TELEMETRY ANALYTICS DECK"),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(mono)
                                    .text_size(px(9.5))
                                    .text_color(t.accent_bright)
                                    .child(format!("{} · LIVE GPU PLOTS", self.snapshot.selected_beacon_id)),
                            ),
                    )
                    .child(tabs),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .overflow_y_scrollbar()
                    .child(v_flex().w_full().p_3().child(body)),
            )
    }
}

fn chart_card(
    title: impl Into<SharedString>,
    badge: String,
    badge_color: Hsla,
    chart_h: gpui_kit::Pixels,
    chart_el: AnyElement,
    t: &theme::MeridianTheme,
    mono: &SharedString,
) -> AnyElement {
    v_flex()
        .w_full()
        .p_2p5()
        .gap_2()
        .rounded(t.radius_card)
        .bg(t.card)
        .border_1()
        .border_color(t.border_subtle)
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(9.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text_dim)
                        .child(title.into()),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(9.5))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(badge_color)
                        .child(badge),
                ),
        )
        .child(div().w_full().h(chart_h).child(chart_el))
        .into_any_element()
}

fn gauge_tile(
    label: &'static str,
    value_pct: f32,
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
            div()
                .size(px(48.))
                .relative()
                .child(
                    ProgressCircle::new(id)
                        .value(value_pct)
                        .color(color)
                        .accessibility_label(label),
                )
                .child(
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .font_family(mono.clone())
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(t.text)
                        .child(format!("{value_pct:.0}%")),
                ),
        )
        .child(
            div()
                .font_family(mono.clone())
                .text_size(px(8.5))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text_dim)
                .child(label),
        )
        .into_any_element()
}

fn progress_row(
    label: &'static str,
    value_pct: f32,
    color: Hsla,
    id: &'static str,
    t: &theme::MeridianTheme,
    mono: &SharedString,
) -> AnyElement {
    v_flex()
        .w_full()
        .gap_1()
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(t.text_secondary)
                        .child(label),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(9.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(color)
                        .child(format!("{value_pct:.1}%")),
                ),
        )
        .child(
            Progress::new(id)
                .value(value_pct)
                .color(color)
                .xsmall()
                .accessibility_label(label),
        )
        .into_any_element()
}

fn playbook_body(text: &str, t: &theme::MeridianTheme, mono: &SharedString) -> AnyElement {
    div()
        .font_family(mono.clone())
        .text_size(px(10.))
        .text_color(t.text_secondary)
        .child(text.to_string())
        .into_any_element()
}

fn build_constellation_tree_items(snapshot: &AnalyticsSnapshot) -> Vec<TreeItem> {
    let sat_children: Vec<TreeItem> = snapshot
        .satellites
        .iter()
        .map(|s| TreeItem::new(s.id.clone(), format!("{} · {} km · {:.1}°", s.id, s.altitude_km, s.inclination_deg)))
        .collect();

    let sector_node = |sec: SectorId| -> TreeItem {
        let children: Vec<TreeItem> = snapshot
            .beacons
            .iter()
            .filter(|b| b.sector == sec)
            .map(|b| {
                TreeItem::new(
                    b.id.clone(),
                    format!("{} · {} dBm · {}%", b.id, b.signal_dbm, b.battery_pct),
                )
            })
            .collect();
        TreeItem::new(
            format!("sector-{}", sec.code()),
            format!("{} ({})", sec.code(), sec.subtitle()),
        )
        .expanded(sec == snapshot.active_sector)
        .children(children)
    };

    vec![
        TreeItem::new("root-orbital", "ORBITAL RELAY CONSTELLATION (3 SATS)")
            .expanded(true)
            .children(sat_children),
        TreeItem::new("root-sectors", "SURFACE BEACON NETWORK (19 NODES)")
            .expanded(true)
            .child(sector_node(SectorId::Olympus1))
            .child(sector_node(SectorId::Arcadia7))
            .child(sector_node(SectorId::Valles03)),
    ]
}
