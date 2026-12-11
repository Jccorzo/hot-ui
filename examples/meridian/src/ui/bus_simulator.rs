//! Workspace 7 — **Orbital Bus & Eclipse Simulator**:
//! Multi-orbit spacecraft power, battery eclipse discharge, reaction-wheel momentum saturation,
//! thermal deck cycling, and DSN handover simulator rendered inside real drag-resizable GPUI
//! panes (`h_resizable` / `v_resizable` / `resizable_panel`) with GPU-accelerated charts.

use gpui_kit::component::chart::{
    AreaChart, BarChart, CandlestickChart, LineChart, PieChart, RadarChart, SankeyChart,
};
use gpui_kit::component::description_list::{DescriptionItem, DescriptionList};
use gpui_kit::component::plot::shape::SankeyLink;
use gpui_kit::component::progress::{Progress, ProgressCircle};
use gpui_kit::component::resizable::{h_resizable, resizable_panel, v_resizable};
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Context, FontWeight, Hsla, IntoElement, ParentElement as _, Render, Role,
    SharedString, Styled as _, TestSupportExt as _, Window, div, linear_color_stop, prelude::*, px,
};

use crate::hot_bridge::{UiCallback, UiSlots};
use crate::icons::MeridianIcon;
use crate::model::{BusSimAction, BusSimProps, MissionState, Satellite};
use crate::orbital::KeplerElements;
use crate::theme;

/// Summary KPIs computed from a multi-orbit spacecraft bus simulation.
#[derive(Clone, Debug)]
pub struct BusSimMetrics {
    pub eclipse_pct: f64,
    pub min_soc_pct: f64,
    pub peak_wheel_rpm: f64,
    pub peak_temp_c: f64,
    pub dsn_contact_min: f64,
    pub nominal: bool,
}

#[derive(Clone)]
struct EclipsePowerSample {
    orbit_tick: SharedString,
    soc_pct: f64,
    solar_w: f64,
}

#[derive(Clone)]
struct MomentumSample {
    epoch: SharedString,
    wheel_rpm: f64,
}

#[derive(Clone)]
struct ThermalCandle {
    orbit: SharedString,
    open: f64,
    high: f64,
    low: f64,
    close: f64,
}

#[derive(Clone)]
struct DsnWindowBar {
    station: SharedString,
    minutes: f64,
    color: Hsla,
}

#[derive(Clone)]
struct MarginRadarAxis {
    axis: SharedString,
    projected: f64,
    limit: f64,
}

#[derive(Clone)]
struct MassBudgetSlice {
    part: SharedString,
    kg: f32,
    color: Hsla,
}

#[derive(Clone)]
struct EnergyFlowNode {
    name: SharedString,
    color: Hsla,
}

/// Computes physics-based eclipse, battery SoC, reaction-wheel, and thermal curves for `sat`.
pub fn compute_bus_metrics(sat: &Satellite, orbits: u32) -> BusSimMetrics {
    let el = KeplerElements::for_satellite(sat);
    let period_min = el.period_sec() / 60.0;
    let eclipse_frac = (3389.5 / el.semi_major_axis_km).asin() / std::f64::consts::PI;
    let eclipse_pct = (eclipse_frac * 100.0).clamp(12.0, 42.0);
    let min_soc_pct = (92.0 - eclipse_pct * 0.68 - f64::from(orbits) * 0.45).clamp(48.0, 88.0);
    let peak_wheel_rpm = 2150.0 + f64::from(orbits) * 185.0 + f64::from(sat.band) * 210.0;
    let peak_temp_c = 28.0 + (1.0 - eclipse_frac) * 14.5 + f64::from(sat.band) * 2.2;
    let dsn_contact_min = period_min * f64::from(orbits) * 0.19;
    BusSimMetrics {
        eclipse_pct,
        min_soc_pct,
        peak_wheel_rpm,
        peak_temp_c,
        dsn_contact_min,
        nominal: min_soc_pct >= 55.0 && peak_wheel_rpm < 4800.0,
    }
}

/// Compiled GPUI multi-pane resizable spacecraft bus simulator view.
pub struct BusSimulatorView {
    satellite: Satellite,
    orbit_count: u32,
    ka_band: bool,
}

impl BusSimulatorView {
    pub fn new(state: &MissionState) -> Self {
        Self {
            satellite: state.selected_satellite().clone(),
            orbit_count: state.bus_orbit_count,
            ka_band: state.rf_ka_band,
        }
    }

    pub fn sync(&mut self, state: &MissionState, cx: &mut Context<Self>) {
        self.satellite = state.selected_satellite().clone();
        self.orbit_count = state.bus_orbit_count;
        self.ka_band = state.rf_ka_band;
        cx.notify();
    }
}

impl Render for BusSimulatorView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::current(cx);
        let mono = theme::mono_font();
        let metrics = compute_bus_metrics(&self.satellite, self.orbit_count);
        let el = KeplerElements::for_satellite(&self.satellite);
        let orbits = self.orbit_count.max(1);

        // 1. Dual-Series AreaChart: Eclipse Battery SoC (%) & Solar Array Generation (W)
        let mut eps_samples = Vec::with_capacity(24);
        for i in 0..24usize {
            let phase = (i as f64 / 24.0) * f64::from(orbits) * std::f64::consts::TAU;
            let sunlit = phase.sin() > -0.25;
            let solar_w = if sunlit {
                (148.0 + phase.cos() * 14.0).clamp(110.0, 165.0)
            } else {
                0.0
            };
            let soc = if sunlit {
                (metrics.min_soc_pct + 18.0 + (phase.sin() + 0.25) * 10.0).clamp(50.0, 99.0)
            } else {
                (metrics.min_soc_pct + (phase.cos() + 1.0) * 4.5).clamp(48.0, 82.0)
            };
            eps_samples.push(EclipsePowerSample {
                orbit_tick: format!("O{:.1}", (i as f64 / 24.0) * f64::from(orbits)).into(),
                soc_pct: (soc * 10.0).round() / 10.0,
                solar_w: (solar_w * 0.6).round(), // scaled to 0..100% nominal bus
            });
        }
        let eps_chart = AreaChart::new(eps_samples)
            .id("bussim-eps-eclipse-area")
            .appear(false)
            .x(|d| d.orbit_tick.clone())
            .y(|d| d.soc_pct)
            .stroke(t.nominal)
            .fill(t.nominal.opacity(0.24))
            .natural()
            .name("Battery SoC (%)")
            .y(|d| d.solar_w)
            .stroke(t.caution)
            .fill(t.caution.opacity(0.16))
            .step_after()
            .name("Solar Bus (% Peak)")
            .y_axis(true)
            .y_tick_count(4)
            .tick_margin(4)
            .tooltip_value(|_, _, v| format!("{v:.1}%").into());

        // 2. LineChart: Reaction-Wheel Momentum Buildup & Desaturation
        let mut wheel_pts = Vec::with_capacity(18);
        for i in 0..18usize {
            let cycle = i % 6;
            let rpm = 1150.0 + (cycle as f64) * ((metrics.peak_wheel_rpm - 1150.0) / 5.0);
            wheel_pts.push(MomentumSample {
                epoch: format!("T+{:02}h", i).into(),
                wheel_rpm: rpm.round(),
            });
        }
        let wheel_chart = LineChart::new(wheel_pts)
            .id("bussim-wheel-line")
            .appear(false)
            .x(|d| d.epoch.clone())
            .y(|d| d.wheel_rpm)
            .stroke(t.accent_bright)
            .linear()
            .dot()
            .y_axis(true)
            .tick_margin(3)
            .name("RW-X/Y/Z Speed")
            .tooltip_value(|_, v| format!("{v:.0} RPM").into());

        // 3. CandlestickChart: Per-Orbit Thermal Deck Swing (Sunlit High / Eclipse Low)
        let mut therm_candles = Vec::with_capacity(orbits as usize);
        for o in 0..orbits.clamp(4, 12) {
            let drift = (o as f64) * 0.4;
            let low = -18.0 + drift;
            let high = metrics.peak_temp_c + (o % 3) as f64 * 1.1;
            let open = 8.0 + drift;
            let close = 16.0 + drift + if o % 2 == 0 { 4.0 } else { -3.0 };
            therm_candles.push(ThermalCandle {
                orbit: format!("ORB{:02}", o + 1).into(),
                open,
                high,
                low,
                close,
            });
        }
        let therm_chart = CandlestickChart::new(therm_candles)
            .id("bussim-thermal-candle")
            .appear(false)
            .x(|d| d.orbit.clone())
            .open(|d| d.open)
            .high(|d| d.high)
            .low(|d| d.low)
            .close(|d| d.close)
            .bullish(t.caution)
            .bearish(t.orbit_arc)
            .tooltip_value(|_, _, v| format!("{v:+.1} °C").into());

        // 4. BarChart: Ground-Station DSN Contact Minutes
        let dsn_bars = vec![
            DsnWindowBar { station: "OLYMPUS".into(), minutes: metrics.dsn_contact_min * 0.42, color: t.accent_bright },
            DsnWindowBar { station: "ARCADIA".into(), minutes: metrics.dsn_contact_min * 0.34, color: t.nominal },
            DsnWindowBar { station: "VALLES".into(), minutes: metrics.dsn_contact_min * 0.24, color: t.caution },
            DsnWindowBar { station: "DSN-GOLD".into(), minutes: metrics.dsn_contact_min * 0.51, color: t.orbit_arc },
        ];
        let dsn_chart = BarChart::new(dsn_bars)
            .id("bussim-dsn-bars")
            .appear(false)
            .band(|d| d.station.clone())
            .value(|d| d.minutes)
            .fill_gradient(|d, _, _| {
                [
                    linear_color_stop(d.color.opacity(0.30), 0.0),
                    linear_color_stop(d.color, 1.0),
                ]
            })
            .value_axis(true)
            .value_tick_count(4)
            .tooltip_value(|_, v| format!("{v:.1} min").into());

        // 5. RadarChart: Spacecraft Margin Envelope vs Qualification Limit
        let radar_data = vec![
            MarginRadarAxis { axis: "EPS SoC".into(), projected: metrics.min_soc_pct, limit: 55.0 },
            MarginRadarAxis { axis: "RW Headroom".into(), projected: (100.0 - metrics.peak_wheel_rpm / 60.0).clamp(20.0, 95.0), limit: 35.0 },
            MarginRadarAxis { axis: "Thermal".into(), projected: (100.0 - metrics.peak_temp_c).clamp(30.0, 92.0), limit: 40.0 },
            MarginRadarAxis { axis: "Propellant".into(), projected: 78.0, limit: 25.0 },
            MarginRadarAxis { axis: "Ka Margin".into(), projected: if self.ka_band { 86.0 } else { 74.0 }, limit: 45.0 },
        ];
        let margin_radar = RadarChart::new(radar_data)
            .id("bussim-margin-radar")
            .appear(false)
            .max_value(100.0)
            .label(|d| d.axis.clone())
            .label_color(t.text_dim)
            .value(|d| d.projected)
            .stroke(t.nominal)
            .fill(t.nominal.opacity(0.26))
            .name("Projected")
            .value(|d| d.limit)
            .stroke(t.anomaly)
            .fill(t.anomaly.opacity(0.14))
            .name("Abort Floor");

        // 6. PieChart: Spacecraft Dry & Wet Mass Budget (kg)
        let mass_slices = vec![
            MassBudgetSlice { part: "Propellant".into(), kg: 142.0, color: t.caution },
            MassBudgetSlice { part: "Bus Struct".into(), kg: 118.0, color: t.text_dim },
            MassBudgetSlice { part: "SAR Payload".into(), kg: 84.0, color: t.accent_bright },
            MassBudgetSlice { part: "EPS / Solar".into(), kg: 68.0, color: t.nominal },
            MassBudgetSlice { part: "RF / GNC".into(), kg: 48.0, color: t.orbit_arc },
        ];
        let mass_pie = PieChart::new(mass_slices)
            .id("bussim-mass-pie")
            .appear(false)
            .inner_radius_ratio(0.56)
            .pad_angle(0.03)
            .value(|d| d.kg)
            .color(|d| d.color)
            .label(|d| format!("{} {:.0}kg", d.part, d.kg).into())
            .label_color(t.text_secondary);

        // 7. SankeyChart: Orbital Power Generation -> Distribution -> Subsystems (W)
        let p_nodes = vec![
            EnergyFlowNode { name: "Solar Wing A".into(), color: t.caution },
            EnergyFlowNode { name: "Solar Wing B".into(), color: t.caution },
            EnergyFlowNode { name: "28V MPPT Bus".into(), color: t.nominal },
            EnergyFlowNode { name: "Li-Ion Pack".into(), color: t.accent_bright },
            EnergyFlowNode { name: "Ka-Band HPA".into(), color: t.orbit_arc },
            EnergyFlowNode { name: "SAR Radar".into(), color: t.accent },
            EnergyFlowNode { name: "ADCS + Thm".into(), color: t.text_secondary },
        ];
        let p_links = vec![
            SankeyLink::new(0, 2, 82.0),
            SankeyLink::new(1, 2, 78.0),
            SankeyLink::new(2, 3, 44.0),
            SankeyLink::new(2, 4, 48.0),
            SankeyLink::new(2, 5, 38.0),
            SankeyLink::new(2, 6, 30.0),
            SankeyLink::new(3, 4, 18.0),
            SankeyLink::new(3, 6, 14.0),
        ];
        let power_sankey = SankeyChart::new(p_nodes, p_links)
            .id("bussim-power-sankey")
            .appear(false)
            .node_width(10.0)
            .node_padding(10.0)
            .node_color(|n| n.color)
            .node_label(|n| n.name.clone())
            .value_label(|_, v| format!("{v:.0}W").into());

        let bus_spec = DescriptionList::horizontal()
            .columns(2)
            .small()
            .label_width(px(108.))
            .child(DescriptionItem::new("Vehicle").value(self.satellite.id.clone()))
            .child(DescriptionItem::new("Period").value(format!("{:.1} min", el.period_sec() / 60.0)))
            .child(DescriptionItem::new("Eclipse Frac").value(format!("{:.1}%", metrics.eclipse_pct)))
            .child(DescriptionItem::new("Min Bus SoC").value(format!("{:.1}%", metrics.min_soc_pct)))
            .child(DescriptionItem::new("Peak Wheel").value(format!("{:.0} RPM", metrics.peak_wheel_rpm)))
            .child(DescriptionItem::new("Peak Deck").value(format!("{:+.1} °C", metrics.peak_temp_c)));

        let left_top = v_flex()
            .size_full()
            .p_3()
            .gap_3()
            .overflow_y_scrollbar()
            .child(sim_card(
                "MULTI-ORBIT ECLIPSE & BATTERY SOC PROFILE",
                format!("{orbits} ORBITS · MIN {:.1}%", metrics.min_soc_pct),
                t.nominal,
                px(180.),
                eps_chart.into_any_element(),
                &t,
                &mono,
            ))
            .child(sim_card(
                "REACTION-WHEEL MOMENTUM & DESATURATION CYCLES",
                format!("PEAK {:.0} RPM", metrics.peak_wheel_rpm),
                t.accent_bright,
                px(164.),
                wheel_chart.into_any_element(),
                &t,
                &mono,
            ));

        let left_bottom = v_flex()
            .size_full()
            .p_3()
            .gap_3()
            .overflow_y_scrollbar()
            .child(
                h_flex()
                    .w_full()
                    .gap_3()
                    .child(div().flex_1().min_w_0().child(sim_card(
                        "PER-ORBIT THERMAL SWING (OHLC)",
                        format!("MAX {:+.1}°C", metrics.peak_temp_c),
                        t.caution,
                        px(164.),
                        therm_chart.into_any_element(),
                        &t,
                        &mono,
                    )))
                    .child(div().flex_1().min_w_0().child(sim_card(
                        "DSN GROUND CONTACT BUDGET",
                        format!("{:.0} MIN TOTAL", metrics.dsn_contact_min),
                        t.orbit_arc,
                        px(164.),
                        dsn_chart.into_any_element(),
                        &t,
                        &mono,
                    ))),
            )
            .child(sim_card(
                "28V SOLAR-TO-PAYLOAD ENERGY FLOW (SANKEY)",
                "160 W PEAK".into(),
                t.caution,
                px(184.),
                power_sankey.into_any_element(),
                &t,
                &mono,
            ));

        let right_pane = v_flex()
            .size_full()
            .p_3()
            .gap_3()
            .overflow_y_scrollbar()
            .child(
                h_flex()
                    .gap_2()
                    .child(sim_gauge("MIN SOC", metrics.min_soc_pct as f32, t.nominal, "bussim-g-soc", &t, &mono))
                    .child(sim_gauge("SUNLIT", (100.0 - metrics.eclipse_pct) as f32, t.caution, "bussim-g-sun", &t, &mono))
                    .child(sim_gauge("PROP", 78.4, t.accent_bright, "bussim-g-prop", &t, &mono)),
            )
            .child(sim_card(
                "SAFETY MARGIN VS ABORT FLOOR",
                "5-AXIS ENVELOPE".into(),
                t.nominal,
                px(184.),
                margin_radar.into_any_element(),
                &t,
                &mono,
            ))
            .child(sim_card(
                "SPACECRAFT WET MASS BUDGET (460 KG)",
                "BOL MASS".into(),
                t.accent,
                px(164.),
                mass_pie.into_any_element(),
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
                        div()
                            .font_family(mono.clone())
                            .text_size(px(9.5))
                            .font_weight(FontWeight::BOLD)
                            .text_color(t.text_dim)
                            .child("BUS QUALIFICATION CHECKS"),
                    )
                    .child(Progress::new("bussim-p-soc").value(metrics.min_soc_pct as f32).color(t.nominal).xsmall())
                    .child(Progress::new("bussim-p-rw").value((metrics.peak_wheel_rpm / 60.0) as f32).color(t.accent).xsmall()),
            )
            .child(bus_spec);

        h_resizable("bussim-h-split")
            .child(
                resizable_panel().child(
                    v_resizable("bussim-v-split")
                        .child(resizable_panel().child(left_top))
                        .child(resizable_panel().child(left_bottom)),
                ),
            )
            .child(resizable_panel().size(px(420.)).child(right_pane))
    }
}

fn sim_card(
    title: &'static str,
    badge: String,
    badge_color: Hsla,
    h: gpui_kit::Pixels,
    chart: AnyElement,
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
                        .child(title),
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
        .child(div().w_full().h(h).child(chart))
        .into_any_element()
}

fn sim_gauge(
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
            div()
                .size(px(46.))
                .relative()
                .child(ProgressCircle::new(id).value(pct).color(color))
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
                        .child(format!("{pct:.0}%")),
                ),
        )
        .child(
            div()
                .font_family(mono.clone())
                .text_size(px(8.5))
                .text_color(t.text_dim)
                .child(label),
        )
        .into_any_element()
}

/// Hot-reloadable chrome header wrapping Workspace 7 (**Orbital Bus Simulator**).
#[hot_ui::hot_ui]
pub fn render_bus_simulator(
    props: &BusSimProps,
    slots: &mut UiSlots,
    on_action: UiCallback<BusSimAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono = theme::mono_font();

    let sats = ["MRD-SAT-01", "MRD-SAT-04", "MRD-SAT-09"];
    let mut sat_bar = h_flex().items_center().gap_1p5();
    for (ix, name) in sats.into_iter().enumerate() {
        let active = props.selected_sat_idx == ix;
        let cb = on_action.clone();
        sat_bar = sat_bar.child(
            div()
                .id(("bussim-sat", ix))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Simulate satellite {name}"))
                .px_2p5()
                .py(px(4.))
                .rounded(t.radius_control)
                .cursor_pointer()
                .font_family(mono.clone())
                .text_size(px(10.))
                .font_weight(FontWeight::BOLD)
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
                    cb.emit(BusSimAction::SelectSat(ix), window, cx);
                })
                .child(name),
        );
    }

    let orbit_opts = [3_u32, 6, 12];
    let mut orbit_bar = h_flex().items_center().gap_1();
    for count in orbit_opts {
        let active = props.orbit_count == count;
        let cb = on_action.clone();
        orbit_bar = orbit_bar.child(
            div()
                .id(("bussim-orbits", count as usize))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Simulate {count} orbits"))
                .px_2()
                .py(px(4.))
                .rounded(px(5.))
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
                .on_click(move |_, window, cx| {
                    cb.emit(BusSimAction::SetOrbitCount(count), window, cx);
                })
                .child(format!("{count} ORB")),
        );
    }

    let burn_cb = on_action;

    v_flex()
        .id("meridian-bus-simulator")
        .test_support()
        .role(Role::Region)
        .aria_label("Orbital Bus Simulator Workspace")
        .size_full()
        .bg(t.canvas)
        .font_family(ui_font)
        .child(
            h_flex()
                .w_full()
                .px_4()
                .py_2p5()
                .items_center()
                .justify_between()
                .gap_3()
                .bg(t.panel)
                .border_b_1()
                .border_color(t.border)
                .child(
                    h_flex()
                        .items_center()
                        .gap_3()
                        .child(sat_bar)
                        .child(orbit_bar),
                )
                .child(
                    h_flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .font_family(mono.clone())
                                .text_size(px(10.))
                                .text_color(t.text_secondary)
                                .child(format!(
                                    "ECLIPSE {} · MIN SOC {} · RW {} · DECK {} · DSN {}",
                                    props.eclipse_pct_label,
                                    props.min_soc_label,
                                    props.peak_wheel_rpm_label,
                                    props.peak_temp_label,
                                    props.dsn_contact_label
                                )),
                        )
                        .child(
                            h_flex()
                                .id("bussim-plan-burn")
                                .test_support()
                                .role(Role::Button)
                                .aria_label("Open Delta-V Maneuver Planner")
                                .px_2p5()
                                .py(px(4.))
                                .gap_1()
                                .items_center()
                                .rounded(t.radius_control)
                                .cursor_pointer()
                                .bg(t.accent_wash)
                                .border_1()
                                .border_color(t.accent_border)
                                .on_click(move |_, window, cx| {
                                    burn_cb.emit(BusSimAction::OpenManeuverModal, window, cx);
                                })
                                .child(MeridianIcon::Sliders.icon().xsmall().text_color(t.accent_bright))
                                .child(
                                    div()
                                        .font_family(mono)
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.accent_bright)
                                        .child("STAGE BURN"),
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .when_some(slots.try_take("bus_simulator_body"), |d, el| d.child(el)),
        )
        .into_any_element()
}
