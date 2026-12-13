//! Root `MeridianApp` GPUI entity: owns all 5 workspaces, live 3D & 2D canvases, `DataTable`,
//! `syntect`-highlighted `Editor`, `Diff`, `Command` palette (`Cmd+K`), Delta-V Maneuver modal,
//! Incident Alerts drawer, Settings inputs & checkboxes, and all `#[hot_ui::hot_ui]` views.

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::command::CommandState;
use gpui_kit::component::diff::{Diff, DiffFile, DiffMode, DiffState};
use gpui_kit::component::input::{Editor, EditorState, Input, InputEvent, InputState};
use gpui_kit::component::table::{DataTable, TableState};
use gpui_kit::component::text::TextView;
use gpui_kit::component::calendar::{Calendar, CalendarState};
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement as _,
    IntoElement, KeyBinding, ParentElement as _, Render, Role, StatefulInteractiveElement as _,
    Styled as _, Subscription, TestSupportExt as _, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, px, size,
};

use crate::archive::{self, QueryResultTable, TelemetryArchive};
use crate::ccsds;
use crate::hot_bridge::{self, UiCallback, UiSlots};
use crate::model::{
    AlertFilter, AlertSeverity, AlertsDrawerAction, AlertsDrawerProps, BeaconRowProps,
    BeaconStatus, BusSimAction, BusSimProps, CameraPreset, CommsAction, CommsProps,
    ControlDeckAction, ControlDeckProps,
    FlightPlanAction, FlightPlanProps, InspectorAction, InspectorProps, InterlockItem,
    LaunchControlAction, LaunchControlProps, ManeuverModalAction, ManeuverModalProps, MatrixAction,
    MatrixAnomalyItem, MatrixProps, MissionOpsAction, MissionOpsProps, MissionState,
    PacketSummaryRow, PassRowProps, RfLabAction, RfLabProps, SatPassProps, SectorId,
    SettingsAction, SettingsProps, SidebarAction, SidebarProps, StationSettings,
    SubsystemTelemetry, TimelineAction, TimelineProps, TopBarAction, TopBarProps, WorkspaceTab,
};
use crate::orbital::{self, KeplerElements};
use crate::report_export;
use crate::rf_canvas::{GroundTrackCanvas, RfCanvasSnapshot, SpectrumSkyplotCanvas};
use crate::scene3d::{SceneSnapshot, Viewport3D};
use crate::theme::{self, ThemePreset};
use crate::ui::analytics_deck::{AnalyticsSnapshot, TelemetryAnalyticsDeck};
use crate::ui::bus_simulator::{BusSimulatorView, compute_bus_metrics};
use crate::ui::command_palette::{PaletteCommand, fuzzy_rank_beacons, render_command_palette};
use crate::ui::inspector::InspectorReadinessBench;
use crate::ui::launch_control::DsnTerminalView;
use crate::ui::mission_ops::{ArchiveTableDelegate, runbook_markdown};
use crate::ui::telemetry_matrix::{TelemetryTableDelegate, collect_fleet_rows};
use crate::ui::{
    alerts_drawer, bus_simulator, comms, inspector, launch_control, maneuver_modal, mission_editor,
    mission_ops, rf_lab, settings_view, sidebar, telemetry_matrix, timeline, top_bar,
};

gpui_kit::actions!(
    meridian,
    [
        Quit,
        Sector1,
        Sector2,
        Sector3,
        ToggleOrbit,
        CycleTheme,
        OpenCommandPalette,
        OpenManeuverModal,
        ToggleAlertsDrawer,
        CloseOverlays
    ]
);

/// Initializes GPUI-kit, crisp icons, key bindings, Meridian theme, and `hot-ui` bridges.
pub fn init(cx: &mut App) {
    gpui_kit::init(cx);
    crate::icons::install(cx);
    bind_keys(cx);
    theme::install(cx);
    hot_bridge::init(cx);
}

/// Registers application-level keyboard shortcuts (`1/2/3`, `Space`, `T`, `Cmd+K`, `Cmd+M`, `Esc`, `Cmd+Q`).
pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-k", OpenCommandPalette, None),
        KeyBinding::new("cmd-m", OpenManeuverModal, None),
        KeyBinding::new("cmd-shift-a", ToggleAlertsDrawer, None),
        KeyBinding::new("escape", CloseOverlays, Some("Meridian")),
        KeyBinding::new("1", Sector1, Some("Meridian && !Input")),
        KeyBinding::new("2", Sector2, Some("Meridian && !Input")),
        KeyBinding::new("3", Sector3, Some("Meridian && !Input")),
        KeyBinding::new("space", ToggleOrbit, Some("Meridian && !Input")),
        KeyBinding::new("t", CycleTheme, Some("Meridian && !Input")),
    ]);
    cx.on_action(|_: &Quit, cx| cx.quit());
}

/// Standard 1440x900 centered desktop window options for Meridian.
pub fn window_options(cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(1440.), px(900.)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        titlebar: Some(TitlebarOptions {
            title: Some("MERIDIAN — Spatial OS".into()),
            ..Default::default()
        }),
        ..Default::default()
    }
}

/// Root GPUI view entity for **MERIDIAN Spatial OS**.
pub struct MeridianApp {
    pub state: MissionState,
    // Workspace 1: 3D Spatial
    pub viewport: Entity<Viewport3D>,
    pub search_input: Entity<InputState>,
    pub comms_input: Entity<InputState>,
    // Workspace 2: Telemetry Matrix (`DataTable` + GPU `TelemetryAnalyticsDeck`)
    pub matrix_table: Entity<TableState<TelemetryTableDelegate>>,
    pub analytics_deck: Entity<TelemetryAnalyticsDeck>,
    // Workspace 3: Flight Plan (`Editor` + `Diff`)
    pub flight_editor: Entity<EditorState>,
    pub flight_diff: Entity<DiffState>,
    // Workspace 4: Orbital RF Lab (2 live `canvas()` entities)
    pub ground_track: Entity<GroundTrackCanvas>,
    pub spectrum_skyplot: Entity<SpectrumSkyplotCanvas>,
    // Workspace 6: Mission Ops & SQLite Telemetry Archive
    pub archive: TelemetryArchive,
    pub archive_result: QueryResultTable,
    pub archive_table: Entity<TableState<ArchiveTableDelegate>>,
    pub packet_regex_input: Entity<InputState>,
    pub mission_calendar: Entity<CalendarState>,
    // Workspace 7: Orbital Bus Simulator (drag-resizable multi-pane GPU charts)
    pub bus_simulator: Entity<BusSimulatorView>,
    // Workspace 8: Launch Readiness & Alacritty DSN Terminal
    pub dsn_terminal: Entity<DsnTerminalView>,
    pub dsn_term_input: Entity<InputState>,
    pub readiness_bench: Entity<InspectorReadinessBench>,
    pub svg_export_status: String,
    // Workspace 5: Calibration & Settings (6 live `InputState`s)
    pub setting_lat_input: Entity<InputState>,
    pub setting_lon_input: Entity<InputState>,
    pub setting_gain_input: Entity<InputState>,
    pub setting_freq_input: Entity<InputState>,
    pub setting_rate_input: Entity<InputState>,
    pub setting_endpoint_input: Entity<InputState>,
    pub settings_saved_note: String,
    /// Uplink control deck shown in the Settings workspace.
    pub control_deck: ControlDeckProps,
    // Overlays: `Cmd+K` Command Palette + Delta-V Maneuver Modal inputs
    pub command_state: Entity<CommandState>,
    pub maneuver_prograde_input: Entity<InputState>,
    pub maneuver_normal_input: Entity<InputState>,
    pub maneuver_radial_input: Entity<InputState>,
    root_focus: FocusHandle,
    _subs: Vec<Subscription>,
}

impl MeridianApp {
    /// Constructs a deterministic `MeridianApp` (for headless tests & 30fps frame capture).
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let state = MissionState::seeded();
        let snapshot = build_scene_snapshot(&state);
        let viewport = cx.new(|_| Viewport3D::new(snapshot));

        let search_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Filter beacons (e.g. OLYMPUS)…")
        });
        let comms_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Flight command (e.g. adjust inclination)…")
        });

        // Workspace 2: Real `gpui-kit` DataTable delegate
        let weak_for_table = cx.weak_entity();
        let initial_rows = collect_fleet_rows(&state, state.matrix_filter);
        let table_delegate = TelemetryTableDelegate::new(
            initial_rows,
            state.selected_beacon_id.clone(),
            Rc::new(move |callsign, _window, cx| {
                let _ = weak_for_table.update(cx, |this, cx| {
                    if let Some(sat_ix) = this.state.satellites.iter().position(|s| s.id == callsign) {
                        this.state.selected_sat_idx = sat_ix;
                        this.sync_rf_canvases(cx);
                    } else {
                        this.state.select_beacon(&callsign);
                        this.sync_viewport(cx);
                    }
                    this.sync_matrix_table(cx);
                    cx.notify();
                });
            }),
        );
        let matrix_table = cx.new(|cx| TableState::new(table_delegate, window, cx));

        let weak_deck_sel = cx.weak_entity();
        let weak_deck_ping = cx.weak_entity();
        let weak_deck_burn = cx.weak_entity();
        let init_analytics = AnalyticsSnapshot::from_mission(&state);
        let analytics_deck = cx.new(|cx| {
            TelemetryAnalyticsDeck::new(
                init_analytics,
                Rc::new(move |id, _window, cx| {
                    let _ = weak_deck_sel.update(cx, |this, cx| {
                        if let Some(sat_ix) = this.state.satellites.iter().position(|s| s.id == id) {
                            this.state.selected_sat_idx = sat_ix;
                            this.sync_rf_canvases(cx);
                        } else {
                            this.state.select_beacon(&id);
                            this.sync_viewport(cx);
                        }
                        this.sync_matrix_table(cx);
                        cx.notify();
                    });
                }),
                Rc::new(move |_window, cx| {
                    let _ = weak_deck_ping.update(cx, |this, cx| {
                        this.state.ping_selected();
                        this.sync_viewport(cx);
                        this.sync_matrix_table(cx);
                        cx.notify();
                    });
                }),
                Rc::new(move |_window, cx| {
                    let _ = weak_deck_burn.update(cx, |this, cx| {
                        this.state.maneuver_modal_open = true;
                        cx.notify();
                    });
                }),
                cx,
            )
        });

        // Workspace 3: Real `syntect`-highlighted `Editor` + live `Diff`
        let initial_script = state.build_flight_script_toml();
        let flight_editor = cx.new(|cx| {
            EditorState::new(window, cx)
                .language("toml")
                .default_value(initial_script)
        });
        let initial_patch = state.build_flight_diff_patch();
        let diff_files = DiffFile::parse(&initial_patch).unwrap_or_default();
        let flight_diff = cx.new(|cx| DiffState::new(diff_files, cx));

        // Workspace 4: Two live RF Lab canvases
        let rf_snap = build_rf_snapshot(&state);
        let ground_track = cx.new(|_| GroundTrackCanvas::new(rf_snap.clone()));
        let spectrum_skyplot = cx.new(|_| SpectrumSkyplotCanvas::new(rf_snap));

        // Workspace 6: Real `rusqlite` SQLite Archive + CCSDS Regex Input + Orbital Calendar
        let archive = TelemetryArchive::open_and_seed(&state)
            .expect("SQLite telemetry archive initializes");
        let archive_result = archive
            .run_preset(state.archive_preset)
            .unwrap_or_default();
        let archive_delegate = ArchiveTableDelegate::new(archive_result.clone());
        let archive_table = cx.new(|cx| TableState::new(archive_delegate, window, cx));
        let packet_regex_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("Regex filter (e.g. OLY|TC-BURN|RF-KA)…")
        });
        let mission_calendar = cx.new(|cx| CalendarState::new(window, cx));

        // Workspace 7: Multi-Orbit Resizable Bus Simulator
        let bus_simulator = cx.new(|_| BusSimulatorView::new(&state));

        // Workspace 8: Alacritty VT100 DSN Terminal + Launch Readiness Bench + Plotters SVG
        let dsn_terminal = cx.new(|_| DsnTerminalView::new(&state));
        let dsn_term_input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("DSN command (status, ephemeris, beacons, alerts)…")
        });
        let readiness_bench = cx.new(|_| InspectorReadinessBench::new(&state));

        // Workspace 5: 6 live station calibration inputs
        let s = state.settings.clone();
        let setting_lat_input = make_input(window, cx, &s.station_lat, "18.6500 N");
        let setting_lon_input = make_input(window, cx, &s.station_lon, "133.8000 W");
        let setting_gain_input = make_input(window, cx, &s.dish_gain_dbi, "46.8");
        let setting_freq_input = make_input(window, cx, &s.carrier_freq_ghz, "32.00");
        let setting_rate_input = make_input(window, cx, &s.telemetry_rate_hz, "60");
        let setting_endpoint_input = make_input(window, cx, &s.downlink_endpoint, "wss://...");

        // Overlays: `CommandState` (`Cmd+K`) + 3 Delta-V Maneuver inputs
        let command_state = cx.new(|cx| CommandState::new(window, cx));
        let maneuver_prograde_input = make_input(window, cx, "4.20", "0.00");
        let maneuver_normal_input = make_input(window, cx, "14.80", "0.00");
        let maneuver_radial_input = make_input(window, cx, "-0.60", "0.00");

        let sub_search = cx.subscribe_in(
            &search_input,
            window,
            |_this, _input, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        let sub_comms = cx.subscribe_in(
            &comms_input,
            window,
            |this, _input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_comms_command(window, cx);
                }
            },
        );
        let sub_pro = cx.subscribe_in(
            &maneuver_prograde_input,
            window,
            |_this, _inp, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        let sub_nrm = cx.subscribe_in(
            &maneuver_normal_input,
            window,
            |_this, _inp, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );
        let sub_rad = cx.subscribe_in(
            &maneuver_radial_input,
            window,
            |_this, _inp, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );

        let sub_pkt_re = cx.subscribe_in(
            &packet_regex_input,
            window,
            |_this, _inp, event: &InputEvent, _window, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        );

        let sub_dsn_term = cx.subscribe_in(
            &dsn_term_input,
            window,
            |this, _inp, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.submit_dsn_term_command(window, cx);
                }
            },
        );

        let root_focus = cx.focus_handle();
        Self {
            state,
            viewport,
            search_input,
            comms_input,
            matrix_table,
            analytics_deck,
            flight_editor,
            flight_diff,
            ground_track,
            spectrum_skyplot,
            archive,
            archive_result,
            archive_table,
            packet_regex_input,
            mission_calendar,
            bus_simulator,
            dsn_terminal,
            dsn_term_input,
            readiness_bench,
            svg_export_status: "Ready · 960×420 multi-series Plotters SVG backend".into(),
            setting_lat_input,
            setting_lon_input,
            setting_gain_input,
            setting_freq_input,
            setting_rate_input,
            setting_endpoint_input,
            settings_saved_note: "All ground-station telemetry calibration parameters synchronized.".into(),
            control_deck: ControlDeckProps::default(),
            command_state,
            maneuver_prograde_input,
            maneuver_normal_input,
            maneuver_radial_input,
            root_focus,
            _subs: vec![
                sub_search,
                sub_comms,
                sub_pro,
                sub_nrm,
                sub_rad,
                sub_pkt_re,
                sub_dsn_term,
            ],
        }
    }

    /// Starts the smooth 60fps desktop animation loop (for interactive desktop launches).
    pub fn start_live_loop(&mut self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(16))
                    .await;
                let alive = this.update(cx, |app, cx| {
                    app.step_frame(1.0 / 60.0, None, cx);
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Advances orbital simulation, MET mission clock, 3D viewport, and RF canvases deterministically.
    pub fn step_frame(
        &mut self,
        dt: f32,
        yaw_delta_override: Option<f32>,
        cx: &mut Context<Self>,
    ) {
        self.state.frame_count += 1;
        if self.state.playing {
            self.state.mission_seconds += f64::from(dt);
        }
        if self.state.ping_pulse > 0.0 {
            self.state.ping_pulse = (self.state.ping_pulse - dt * 0.9).max(0.0);
        }
        self.viewport.update(cx, |vp, cx| {
            vp.tick(dt, yaw_delta_override, cx);
        });
        if self.state.active_workspace == WorkspaceTab::RfLab {
            self.sync_rf_canvases(cx);
        }
        cx.notify();
    }

    pub fn set_search_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.search_input.update(cx, |inp, cx| {
            inp.set_value(text.to_string(), window, cx);
        });
        cx.notify();
    }

    pub fn set_comms_text(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.comms_input.update(cx, |inp, cx| {
            inp.set_value(text.to_string(), window, cx);
        });
        cx.notify();
    }

    pub fn apply_theme(&mut self, preset: ThemePreset, window: &mut Window, cx: &mut Context<Self>) {
        self.state.active_theme = preset;
        theme::apply_preset(preset, Some(window), cx);
        cx.notify();
    }

    pub fn select_workspace(&mut self, ws: WorkspaceTab, cx: &mut Context<Self>) {
        self.state.active_workspace = ws;
        if ws == WorkspaceTab::TelemetryMatrix {
            self.sync_matrix_table(cx);
        } else if ws == WorkspaceTab::RfLab {
            self.sync_rf_canvases(cx);
        } else if ws == WorkspaceTab::MissionOps {
            self.refresh_archive(cx);
        } else if ws == WorkspaceTab::BusSim {
            self.bus_simulator.update(cx, |b, cx| b.sync(&self.state, cx));
        } else if ws == WorkspaceTab::LaunchDsn {
            self.readiness_bench.update(cx, |r, cx| r.sync(&self.state, cx));
        }
        cx.notify();
    }

    fn submit_dsn_term_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let cmd = self.dsn_term_input.read(cx).value().to_string();
        if cmd.trim().is_empty() {
            return;
        }
        let snapshot = self.state.clone();
        self.dsn_terminal.update(cx, |term, cx| term.execute(&cmd, &snapshot, cx));
        self.dsn_term_input
            .update(cx, |inp, cx| inp.set_value(String::new(), window, cx));
        cx.notify();
    }

    fn refresh_archive(&mut self, cx: &mut Context<Self>) {
        let _ = self.archive.sync_from_mission(&self.state);
        if let Ok(res) = self.archive.run_preset(self.state.archive_preset) {
            self.archive_result = res.clone();
            self.archive_table.update(cx, |tbl, cx| {
                tbl.delegate_mut().set_result(res);
                cx.notify();
            });
        }
    }

    pub fn sync_viewport(&mut self, cx: &mut Context<Self>) {
        let snap = build_scene_snapshot(&self.state);
        self.viewport.update(cx, |vp, cx| {
            vp.sync_snapshot(snap, cx);
        });
    }

    fn sync_matrix_table(&mut self, cx: &mut Context<Self>) {
        let rows = collect_fleet_rows(&self.state, self.state.matrix_filter);
        let sel = self.state.selected_beacon_id.clone();
        self.matrix_table.update(cx, |table, cx| {
            table.delegate_mut().set_rows(rows, sel);
            cx.notify();
        });
        let snap = AnalyticsSnapshot::from_mission(&self.state);
        self.analytics_deck.update(cx, |deck, cx| deck.sync(snap, cx));
    }

    fn sync_rf_canvases(&mut self, cx: &mut Context<Self>) {
        let snap = build_rf_snapshot(&self.state);
        self.ground_track.update(cx, |g, cx| g.sync(snap.clone(), cx));
        self.spectrum_skyplot.update(cx, |s, cx| s.sync(snap, cx));
    }

    fn sync_flight_plan_views(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let script = self.state.build_flight_script_toml();
        self.flight_editor.update(cx, |ed, cx| {
            ed.replace_all(script, window, cx);
        });
        let patch = self.state.build_flight_diff_patch();
        let files = DiffFile::parse(&patch).unwrap_or_default();
        self.flight_diff.update(cx, |diff, cx| {
            diff.set_files(files, cx);
        });
    }

    fn select_sector(&mut self, sector: SectorId, cx: &mut Context<Self>) {
        self.state.select_sector(sector);
        self.sync_viewport(cx);
        self.sync_matrix_table(cx);
        self.sync_rf_canvases(cx);
        cx.notify();
    }

    fn select_camera(&mut self, preset: CameraPreset, cx: &mut Context<Self>) {
        self.state.active_preset = preset;
        self.viewport.update(cx, |vp, cx| {
            vp.set_preset(preset, cx);
        });
        cx.notify();
    }

    fn toggle_orbit(&mut self, cx: &mut Context<Self>) {
        self.state.playing = !self.state.playing;
        self.sync_viewport(cx);
        cx.notify();
    }

    fn submit_comms_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.comms_input.read(cx).value().to_string();
        if text.trim().is_empty() {
            return;
        }
        self.state.send_command(&text);
        self.comms_input.update(cx, |inp, cx| {
            inp.set_value(String::new(), window, cx);
        });
        cx.notify();
    }

    fn read_maneuver_inputs(&self, cx: &App) -> (f64, f64, f64) {
        let pro = self
            .maneuver_prograde_input
            .read(cx)
            .value()
            .trim()
            .parse::<f64>()
            .unwrap_or(0.0);
        let nrm = self
            .maneuver_normal_input
            .read(cx)
            .value()
            .trim()
            .parse::<f64>()
            .unwrap_or(0.0);
        let rad = self
            .maneuver_radial_input
            .read(cx)
            .value()
            .trim()
            .parse::<f64>()
            .unwrap_or(0.0);
        (pro, nrm, rad)
    }

    fn apply_station_settings_from_inputs(&mut self, cx: &mut Context<Self>) {
        self.state.settings.station_lat = self.setting_lat_input.read(cx).value().to_string();
        self.state.settings.station_lon = self.setting_lon_input.read(cx).value().to_string();
        self.state.settings.dish_gain_dbi = self.setting_gain_input.read(cx).value().to_string();
        self.state.settings.carrier_freq_ghz = self.setting_freq_input.read(cx).value().to_string();
        self.state.settings.telemetry_rate_hz = self.setting_rate_input.read(cx).value().to_string();
        self.state.settings.downlink_endpoint =
            self.setting_endpoint_input.read(cx).value().to_string();
        self.settings_saved_note = format!(
            "Calibration applied at {} · Dish gain {} dBi.",
            self.state.met_string(),
            self.state.settings.dish_gain_dbi
        );
        self.state.record_audit("STATION", self.settings_saved_note.clone());
        self.sync_rf_canvases(cx);
        cx.notify();
    }

    fn reset_station_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.state.settings = StationSettings::default();
        let s = self.state.settings.clone();
        self.setting_lat_input.update(cx, |i, cx| i.set_value(s.station_lat, window, cx));
        self.setting_lon_input.update(cx, |i, cx| i.set_value(s.station_lon, window, cx));
        self.setting_gain_input.update(cx, |i, cx| i.set_value(s.dish_gain_dbi, window, cx));
        self.setting_freq_input.update(cx, |i, cx| i.set_value(s.carrier_freq_ghz, window, cx));
        self.setting_rate_input.update(cx, |i, cx| i.set_value(s.telemetry_rate_hz, window, cx));
        self.setting_endpoint_input
            .update(cx, |i, cx| i.set_value(s.downlink_endpoint, window, cx));
        self.settings_saved_note = "Restored factory aerospace ground-station calibration defaults.".into();
        self.sync_rf_canvases(cx);
        cx.notify();
    }

    fn execute_palette_command(
        &mut self,
        cmd: PaletteCommand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match cmd {
            PaletteCommand::Workspace(ws) => self.select_workspace(ws, cx),
            PaletteCommand::Sector(sec) => self.select_sector(sec, cx),
            PaletteCommand::Beacon(id) => {
                self.state.select_beacon(&id);
                self.sync_viewport(cx);
                self.sync_matrix_table(cx);
                self.state.active_workspace = WorkspaceTab::Spatial3D;
                cx.notify();
            }
            PaletteCommand::Satellite(ix) => {
                self.state.selected_sat_idx = ix;
                self.state.active_workspace = WorkspaceTab::RfLab;
                self.sync_rf_canvases(cx);
                cx.notify();
            }
            PaletteCommand::Camera(preset) => {
                self.state.active_workspace = WorkspaceTab::Spatial3D;
                self.select_camera(preset, cx);
            }
            PaletteCommand::Theme(preset) => self.apply_theme(preset, window, cx),
            PaletteCommand::ToggleOrbit => self.toggle_orbit(cx),
            PaletteCommand::OpenManeuverModal => {
                self.state.maneuver_modal_open = true;
                cx.notify();
            }
            PaletteCommand::ToggleAlertsDrawer => {
                self.state.alerts_drawer_open = !self.state.alerts_drawer_open;
                cx.notify();
            }
            PaletteCommand::PingBeacon => {
                self.state.ping_selected();
                self.sync_viewport(cx);
                cx.notify();
            }
        }
    }

    // -----------------------------------------------------------------------------------
    // ViewModel builders

    fn build_top_bar_props(&self, cx: &App) -> TopBarProps {
        let active_theme = theme::current(cx).preset;
        TopBarProps {
            active_workspace: self.state.active_workspace,
            active_sector: self.state.active_sector,
            active_preset: self.state.active_preset,
            active_theme,
            met_clock: self.state.met_string(),
            fps_label: format!("{:.0} FPS", self.state.fps),
            active_sat_count: self.state.satellites.len(),
            playing: self.state.playing,
            unacked_alerts: self.state.unacked_alert_count(),
        }
    }

    fn build_sidebar_props(&self, cx: &App) -> SidebarProps {
        let query = self.search_input.read(cx).value().trim().to_string();
        let sector_beacons = self.state.sector_beacons();
        let total_beacons = sector_beacons.len();
        let nominal_count = sector_beacons
            .iter()
            .filter(|b| b.status == BeaconStatus::Nominal)
            .count();
        let alert_count = sector_beacons
            .iter()
            .filter(|b| b.status == BeaconStatus::Alert)
            .count();

        let labels: Vec<String> = sector_beacons
            .iter()
            .map(|b| format!("{} {} {}", b.id, b.name, b.sector.code()))
            .collect();
        let ranked = fuzzy_rank_beacons(&query, &labels);
        let filtered: Vec<BeaconRowProps> = ranked
            .into_iter()
            .map(|(ix, _)| sector_beacons[ix])
            .map(|b| {
                let signal_bars = if b.signal_dbm >= -62 {
                    4
                } else if b.signal_dbm >= -70 {
                    3
                } else if b.signal_dbm >= -80 {
                    2
                } else {
                    1
                };
                BeaconRowProps {
                    id: b.id.clone(),
                    name: b.name.clone(),
                    altitude_label: format_altitude(b.altitude_m),
                    signal_dbm: b.signal_dbm,
                    signal_bars,
                    battery_pct: b.battery_pct,
                    status: b.status,
                    selected: b.id == self.state.selected_beacon_id,
                }
            })
            .collect();

        SidebarProps {
            sector_code: self.state.active_sector.code().into(),
            sector_subtitle: self.state.active_sector.subtitle().into(),
            sector_coords: self.state.active_sector.region_coords().into(),
            total_beacons,
            nominal_count,
            alert_count,
            layers: self.state.layers,
            beacons: filtered,
            search_query: query,
        }
    }

    fn build_inspector_props(&self) -> InspectorProps {
        let b = self.state.selected_beacon();
        let (snr, loss) = orbital::beacon_snr_and_loss(b);
        let sat = self.state.selected_satellite();
        let el = KeplerElements::for_satellite(sat);
        let st = orbital::propagate(el, self.state.mission_seconds * 12.0);
        let (slat, slon, salt) = orbital::sector_geodetic(b.sector);
        let look = orbital::compute_look_angles(slat, slon, salt, st, el.carrier_ghz);
        let budget = orbital::compute_rf_link_budget(
            el,
            look,
            self.state.dish_gain_dbi(),
            self.state.rf_ka_band,
        );
        let subsystems = vec![
            SubsystemTelemetry {
                code: "EPS-SOL".into(),
                name: "Solar Photovoltaic Wing".into(),
                reading: format!("{:.1} W", 142.0 * (b.battery_pct as f32 / 100.0)),
                detail: "MPPT bus 28.4 V · Dual string nominal".into(),
                health_pct: b.battery_pct.max(32),
                nominal: b.battery_pct >= 50,
            },
            SubsystemTelemetry {
                code: "EPS-BAT".into(),
                name: "Li-Ion Cell Stack (4S2P)".into(),
                reading: format!("{}% SoC", b.battery_pct),
                detail: format!("Cell delta 11 mV · {:+}°C pack temp", b.thermal_c),
                health_pct: b.battery_pct,
                nominal: b.battery_pct >= 40,
            },
            SubsystemTelemetry {
                code: "THM-LVR".into(),
                name: "Thermal Radiator Louver".into(),
                reading: format!("{:+}°C", b.thermal_c),
                detail: if b.thermal_c > 35 {
                    "Active rejection · Vanes 84% open".into()
                } else {
                    "Heater standby · Passive equilibrium".into()
                },
                health_pct: if b.thermal_c > 35 { 68 } else { 96 },
                nominal: b.thermal_c <= 42,
            },
            SubsystemTelemetry {
                code: "RF-HPA".into(),
                name: "Ka-Band Solid-State HPA".into(),
                reading: format!("{} dBm", b.signal_dbm),
                detail: format!("Margin {:.1} dB · VSWR 1.14:1", b.link_margin_db),
                health_pct: ((b.link_margin_db / 22.0) * 100.0).clamp(18.0, 99.0) as u32,
                nominal: b.link_margin_db >= 8.0,
            },
            SubsystemTelemetry {
                code: "RF-LNA".into(),
                name: "Cryogenic Low-Noise Amp".into(),
                reading: format!("{snr:.1} dB SNR"),
                detail: "Noise temp 218 K · Phase lock stable".into(),
                health_pct: ((snr / 28.0) * 100.0).clamp(22.0, 99.0) as u32,
                nominal: snr >= 10.0,
            },
            SubsystemTelemetry {
                code: "ADCS-ST".into(),
                name: "MEMS Tilt & Azimuth Gimbal".into(),
                reading: format!("{:03}° AZ", b.azimuth_deg),
                detail: "Pointing jitter 0.012° RMS · Locked".into(),
                health_pct: 97,
                nominal: true,
            },
            SubsystemTelemetry {
                code: "CDH-NVM".into(),
                name: "Radiation-Hardened Recorder".into(),
                reading: "61.4% FREE".into(),
                detail: "ECC scrub clean · 0 uncorrectable faults".into(),
                health_pct: 94,
                nominal: true,
            },
            SubsystemTelemetry {
                code: "FEC-DSP".into(),
                name: "LDPC / Reed-Solomon Codec".into(),
                reading: format!("{loss:.2}% LOSS"),
                detail: format!("RTT {} ms · Frame sync locked", b.latency_ms),
                health_pct: (100.0 - loss * 8.0).clamp(24.0, 99.0) as u32,
                nominal: loss < 1.5,
            },
        ];
        let recent_events = vec![
            format!("{} · Carrier lock confirmed ({} dBm)", self.state.met_string(), b.signal_dbm),
            format!("T+04:06:18 · Ephemeris Doppler tracked ({:+.1} kHz)", budget.doppler_khz),
            format!("T+04:05:44 · Thermal louver telemetry {:+}°C", b.thermal_c),
            format!("T+04:04:50 · LDPC frame block CRC verified ({loss:.2}% loss)"),
            "T+04:03:12 · Handover completed from MRD-SAT-09 -> MRD-SAT-01".to_string(),
        ];

        InspectorProps {
            beacon_id: b.id.clone(),
            beacon_name: b.name.clone(),
            coords: b.coords.clone(),
            altitude_label: format_altitude(b.altitude_m),
            signal_dbm: b.signal_dbm,
            battery_pct: b.battery_pct,
            link_margin_label: format!("{:.1} dB", b.link_margin_db),
            latency_label: format!("{} ms", b.latency_ms),
            thermal_label: format!("{:+}°C", b.thermal_c),
            azimuth_label: format!("{:03}°", b.azimuth_deg),
            status: b.status,
            history: b.history.clone(),
            orbit_synced: self.state.orbit_synced,
            last_event_note: self.state.last_event_note.clone(),
            snr_label: format!("{snr:.1} dB"),
            packet_loss_label: format!("{loss:.2}%"),
            fspl_label: format!("-{:.1} dB", budget.fspl_db),
            eirp_label: format!("{:.1} dBW", budget.tx_eirp_dbw),
            doppler_label: format!("{:+.1} kHz", budget.doppler_khz),
            cn0_label: format!("{:.1} dB-Hz", budget.cn0_dbhz),
            eb_n0_label: format!("{:.1} dB", budget.eb_n0_db),
            throughput_label: format!("{:.1} Mbps", budget.throughput_mbps),
            subsystems,
            recent_events,
        }
    }

    fn build_comms_props(&self) -> CommsProps {
        CommsProps {
            sector_code: self.state.active_sector.code().into(),
            messages: self.state.comms.clone(),
            uplink_ready: self.state.orbit_synced,
        }
    }

    fn build_timeline_props(&self, cx: &App) -> TimelineProps {
        let progress = self.state.pass_progress();
        let vp = self.viewport.read(cx);
        let satellites = self
            .state
            .satellites
            .iter()
            .map(|s| SatPassProps {
                id: s.id.clone(),
                role: s.role.clone(),
                altitude_label: format!("{} km", s.altitude_km),
                inclination_label: format!("{:.1}°", s.inclination_deg),
                pass_start: s.pass_start,
                pass_end: s.pass_end,
                band: s.band,
                in_pass: progress >= s.pass_start && progress <= s.pass_end,
            })
            .collect();
        TimelineProps {
            playing: self.state.playing,
            progress,
            met_clock: self.state.met_string(),
            sector_code: self.state.active_sector.code().into(),
            yaw_deg: vp.yaw_deg(),
            pitch_deg: vp.pitch_deg(),
            satellites,
        }
    }

    fn build_matrix_props(&self) -> MatrixProps {
        let total_assets = self.state.beacons.len() + self.state.satellites.len();
        let shown_assets = collect_fleet_rows(&self.state, self.state.matrix_filter).len();
        let nominal_beacons = self
            .state
            .beacons
            .iter()
            .filter(|b| b.status == BeaconStatus::Nominal)
            .count();
        let nominal_pct = ((nominal_beacons + self.state.satellites.len()) * 100 / total_assets.max(1)) as u32;
        let avg_margin: f32 = self.state.beacons.iter().map(|b| b.link_margin_db).sum::<f32>()
            / self.state.beacons.len().max(1) as f32;
        let alert_count = self
            .state
            .beacons
            .iter()
            .filter(|b| b.status == BeaconStatus::Alert)
            .count();
        let degraded_count = self
            .state
            .beacons
            .iter()
            .filter(|b| b.status == BeaconStatus::Degraded)
            .count();

        let anomalies = self
            .state
            .beacons
            .iter()
            .filter(|b| b.status != BeaconStatus::Nominal)
            .take(3)
            .map(|b| MatrixAnomalyItem {
                beacon_id: b.id.clone(),
                sector_code: b.sector.code().into(),
                summary: format!(
                    "{} · {} dBm · {}% PWR · {:+}°C",
                    b.sector.code(),
                    b.signal_dbm,
                    b.battery_pct,
                    b.thermal_c
                ),
                is_alert: b.status == BeaconStatus::Alert,
            })
            .collect();

        let sel = self.state.selected_beacon();
        let (snr, loss) = orbital::beacon_snr_and_loss(sel);

        MatrixProps {
            filter: self.state.matrix_filter,
            total_assets,
            shown_assets,
            nominal_pct,
            avg_margin_label: format!("{avg_margin:.1} dB"),
            alert_count,
            degraded_count,
            throughput_label: if self.state.rf_ka_band {
                "412.6 Mbps".into()
            } else {
                "128.4 Mbps".into()
            },
            selected_beacon_id: sel.id.clone(),
            selected_beacon_name: sel.name.clone(),
            selected_sector: sel.sector.code().into(),
            selected_signal_label: format!("{} dBm", sel.signal_dbm),
            selected_snr_label: format!("{snr:.1} dB"),
            selected_loss_label: format!("{loss:.2}%"),
            selected_margin_label: format!("{:.1} dB", sel.link_margin_db),
            anomalies,
        }
    }

    fn build_flight_plan_props(&self) -> FlightPlanProps {
        let stage = self
            .state
            .burn_stages
            .get(self.state.selected_burn_idx)
            .unwrap_or(&self.state.burn_stages[0]);
        let sat = self
            .state
            .satellites
            .iter()
            .find(|s| s.id == stage.satellite_id)
            .unwrap_or(&self.state.satellites[0]);
        let sim = orbital::simulate_maneuver(sat, stage.prograde_ms, stage.normal_ms, stage.radial_ms);
        let interlocks = vec![
            InterlockItem {
                label: "Attitude Quaternion Lock".into(),
                detail: "3-axis star tracker drift < 0.004°".into(),
                passed: true,
            },
            InterlockItem {
                label: "Thermal Envelope Clear".into(),
                detail: "Thruster chamber 294 K nominal".into(),
                passed: self.state.settings.thermal_guard,
            },
            InterlockItem {
                label: "DSN Telemetry Contact".into(),
                detail: format!("Ka-band lock via {}", self.state.active_sector.code()),
                passed: self.state.orbit_synced,
            },
            InterlockItem {
                label: "Conjunction Screening".into(),
                detail: "72h ephemeris miss distance > 42 km".into(),
                passed: true,
            },
            InterlockItem {
                label: "Propellant Reserve Floor".into(),
                detail: format!("Post-burn {:.1}% >= 25.0% min", sim.remaining_prop_pct),
                passed: sim.within_envelope,
            },
            InterlockItem {
                label: "Signed Command Uplink".into(),
                detail: if self.state.settings.telemetry_encryption {
                    "AES-256-GCM Flight Director token".into()
                } else {
                    "Encryption disabled in Settings".into()
                },
                passed: self.state.settings.telemetry_encryption,
            },
        ];

        FlightPlanProps {
            stages: self.state.burn_stages.clone(),
            selected_stage_idx: self.state.selected_burn_idx,
            diff_split_mode: self.state.diff_split_mode,
            script_validated: self.state.script_validated,
            total_dv_label: format!("{:.2} m/s", sim.total_dv_ms),
            propellant_kg_label: format!("{:.2} kg", sim.propellant_kg),
            remaining_prop_pct: sim.remaining_prop_pct.round() as u32,
            delta_apo_label: format!("{:+.1} km", sim.delta_apoapsis_km),
            delta_inc_label: format!("{:+.2}°", sim.delta_inclination_deg),
            burn_duration_label: format!("{:.1} s", sim.burn_duration_sec),
            within_envelope: sim.within_envelope,
            interlocks,
        }
    }

    fn build_rf_lab_props(&self) -> RfLabProps {
        let sat = self.state.selected_satellite();
        let el = KeplerElements::for_satellite(sat);
        let st = orbital::propagate(el, self.state.mission_seconds * 12.0);
        let (slat, slon, salt) = orbital::sector_geodetic(self.state.active_sector);
        let look = orbital::compute_look_angles(slat, slon, salt, st, el.carrier_ghz);
        let budget = orbital::compute_rf_link_budget(
            el,
            look,
            self.state.dish_gain_dbi(),
            self.state.rf_ka_band,
        );
        let passes = orbital::predict_passes(
            &self.state.satellites,
            self.state.active_sector,
            self.state.mission_seconds,
        )
        .into_iter()
        .map(|p| PassRowProps {
            sat_id: p.satellite_id,
            band: p.band,
            aos: p.aos_label,
            tca: p.tca_label,
            los: p.los_label,
            duration_label: format!("{}m", p.duration_min),
            max_el_label: format!("MAX {:.0}°", p.max_elevation_deg),
            margin_label: format!("{:.1} dB", p.peak_margin_db),
            active_now: p.active_now,
        })
        .collect();

        RfLabProps {
            sector_code: self.state.active_sector.code().into(),
            selected_sat_idx: self.state.selected_sat_idx,
            sat_id: sat.id.clone(),
            sat_role: sat.role.clone(),
            ka_band: self.state.rf_ka_band,
            semi_major_label: format!("{:.1} km", el.semi_major_axis_km),
            eccentricity_label: format!("{:.4}", el.eccentricity),
            inclination_label: format!("{:.2}°", el.inclination_deg),
            raan_label: format!("{:.1}°", el.raan_deg),
            arg_periapsis_label: format!("{:.1}°", el.arg_periapsis_deg),
            mean_anomaly_label: format!("{:.1}°", st.mean_anomaly_deg),
            sub_lat_label: format!("{:+.1}°", st.lat_deg),
            sub_lon_label: format!("{:+.1}°", st.lon_deg),
            speed_label: format!("{:.2} km/s", st.speed_kms),
            carrier_label: format!("{:.2} GHz", budget.carrier_ghz),
            eirp_label: format!("{:.1} dBW", budget.tx_eirp_dbw),
            fspl_label: format!("-{:.1} dB", budget.fspl_db),
            atmo_loss_label: format!("-{:.2} dB", budget.atmospheric_loss_db),
            rx_gain_label: format!("+{:.1} dBi", budget.rx_gain_dbi),
            rx_power_label: format!("{:.1} dBm", budget.received_power_dbm),
            cn0_label: format!("{:.1} dB-Hz", budget.cn0_dbhz),
            eb_n0_label: format!("{:.1} dB", budget.eb_n0_db),
            link_margin_label: format!("{:+.1} dB", budget.link_margin_db),
            throughput_label: format!("{:.1} Mbps", budget.throughput_mbps),
            doppler_label: format!("{:+.1} kHz", budget.doppler_khz),
            look_az_label: format!("{:05.1}°", look.azimuth_deg),
            look_el_label: format!("{:+.1}°", look.elevation_deg),
            slant_range_label: format!("{:.0} km", look.slant_range_km),
            passes,
        }
    }

    fn build_settings_props(&self, cx: &App) -> SettingsProps {
        let active_file = theme::active_file(cx);
        let (hot_generation, last_reload_ms) = hot_bridge::hot_status_summary();
        let preview = serde_json::to_string_pretty(&active_file).unwrap_or_default();
        SettingsProps {
            active_theme: active_file.preset,
            theme_name: active_file.name,
            hot_generation,
            hot_reload_ms_label: format!("{last_reload_ms:.2} ms"),
            settings: self.state.settings.clone(),
            theme_json_preview: preview,
            last_saved_note: self.settings_saved_note.clone(),
        }
    }

    fn build_maneuver_modal_props(&self, cx: &App) -> ManeuverModalProps {
        let sat = self
            .state
            .satellites
            .get(self.state.maneuver_sat_idx)
            .unwrap_or(&self.state.satellites[0]);
        let (pro, nrm, rad) = self.read_maneuver_inputs(cx);
        let sim = orbital::simulate_maneuver(sat, pro, nrm, rad);
        ManeuverModalProps {
            sat_idx: self.state.maneuver_sat_idx,
            sat_id: sat.id.clone(),
            total_dv_label: format!("{:.2} m/s", sim.total_dv_ms),
            propellant_label: format!("{:.2} kg", sim.propellant_kg),
            remaining_pct: sim.remaining_prop_pct.round() as u32,
            delta_apo_label: format!("{:+.1} km", sim.delta_apoapsis_km),
            delta_peri_label: format!("{:+.1} km", sim.delta_periapsis_km),
            delta_inc_label: format!("{:+.2}°", sim.delta_inclination_deg),
            duration_label: format!("{:.1} s", sim.burn_duration_sec),
            within_envelope: sim.within_envelope,
        }
    }

    fn build_alerts_drawer_props(&self) -> AlertsDrawerProps {
        let critical_count = self
            .state
            .alerts
            .iter()
            .filter(|a| a.severity == AlertSeverity::Critical)
            .count();
        let filtered = self
            .state
            .alerts
            .iter()
            .filter(|a| match self.state.alert_filter {
                AlertFilter::All => true,
                AlertFilter::Critical => a.severity == AlertSeverity::Critical,
                AlertFilter::Warning => a.severity == AlertSeverity::Warning,
                AlertFilter::Advisory => a.severity == AlertSeverity::Advisory,
            })
            .cloned()
            .collect();
        AlertsDrawerProps {
            filter: self.state.alert_filter,
            total_count: self.state.alerts.len(),
            unacked_count: self.state.unacked_alert_count(),
            critical_count,
            alerts: filtered,
            audit_log: self.state.audit_log.clone(),
        }
    }

    // -----------------------------------------------------------------------------------
    // Workspace body renderers

    fn render_spatial_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let t = theme::current(cx);
        let weak = cx.weak_entity();

        let side_props = self.build_sidebar_props(cx);
        let mut side_slots = UiSlots::new().with(
            "search_input",
            Input::new(&self.search_input)
                .appearance(false)
                .xsmall()
                .aria_label("Filter ground beacons")
                .into_any_element(),
        );
        let w_side = weak.clone();
        let on_side = UiCallback::new(move |action, _window, cx| {
            let _ = w_side.update(cx, |this, cx| match action {
                SidebarAction::ToggleLayer(idx) => {
                    this.state.toggle_layer(idx);
                    this.sync_viewport(cx);
                    cx.notify();
                }
                SidebarAction::SelectBeacon(id) => {
                    this.state.select_beacon(&id);
                    this.sync_viewport(cx);
                    cx.notify();
                }
            });
        });
        let side_el = sidebar::render_sidebar(&side_props, &mut side_slots, on_side, window, cx);

        let insp_props = self.build_inspector_props();
        let w_insp = weak.clone();
        let on_insp = UiCallback::new(move |action, _window, cx| {
            let _ = w_insp.update(cx, |this, cx| match action {
                InspectorAction::PingBeacon => {
                    this.state.ping_selected();
                    this.sync_viewport(cx);
                    cx.notify();
                }
                InspectorAction::LockCamera => {
                    this.viewport
                        .update(cx, |vp, cx| vp.lock_on_selected_beacon(cx));
                    cx.notify();
                }
                InspectorAction::SyncOrbit => {
                    this.state.orbit_synced = !this.state.orbit_synced;
                    this.state.last_event_note = if this.state.orbit_synced {
                        "Ephemeris lock synchronized across 3 orbital planes".into()
                    } else {
                        "Ephemeris sync paused — local prediction active".into()
                    };
                    cx.notify();
                }
            });
        });
        let insp_el = inspector::render_inspector(&insp_props, on_insp, window, cx);

        let comms_props = self.build_comms_props();
        let mut comms_slots = UiSlots::new().with(
            "comms_input",
            Input::new(&self.comms_input)
                .appearance(false)
                .xsmall()
                .aria_label("Flight operations command input")
                .into_any_element(),
        );
        let w_comms = weak;
        let on_comms = UiCallback::new(move |action, window, cx| {
            let _ = w_comms.update(cx, |this, cx| match action {
                CommsAction::SendCommand => this.submit_comms_command(window, cx),
                CommsAction::QuickOptimize => {
                    this.state.ping_selected();
                    this.sync_viewport(cx);
                    cx.notify();
                }
            });
        });
        let comms_el = comms::render_comms(&comms_props, &mut comms_slots, on_comms, window, cx);

        h_flex()
            .size_full()
            .child(side_el)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(self.viewport.clone()),
            )
            .child(
                v_flex()
                    .w(px(324.))
                    .h_full()
                    .flex_none()
                    .bg(t.panel)
                    .border_l_1()
                    .border_color(t.border)
                    .child(div().flex_1().min_h_0().w_full().child(insp_el))
                    .child(comms_el),
            )
            .into_any_element()
    }

    fn render_matrix_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let props = self.build_matrix_props();
        let mut slots = UiSlots::new()
            .with(
                "matrix_table",
                DataTable::new(&self.matrix_table)
                    .stripe(true)
                    .bordered(false)
                    .into_any_element(),
            )
            .with(
                "analytics_deck",
                self.analytics_deck.clone().into_any_element(),
            );
        let weak = cx.weak_entity();
        let on_action = UiCallback::new(move |action, _window, cx| {
            let _ = weak.update(cx, |this, cx| match action {
                MatrixAction::SetFilter(flt) => {
                    this.state.matrix_filter = flt;
                    this.sync_matrix_table(cx);
                    cx.notify();
                }
                MatrixAction::InspectIn3D(id) => {
                    this.state.select_beacon(&id);
                    this.sync_viewport(cx);
                    this.state.active_workspace = WorkspaceTab::Spatial3D;
                    this.viewport
                        .update(cx, |vp, cx| vp.lock_on_selected_beacon(cx));
                    cx.notify();
                }
                MatrixAction::PingSelected => {
                    this.state.ping_selected();
                    this.sync_matrix_table(cx);
                    cx.notify();
                }
                MatrixAction::OpenAlerts => {
                    this.state.alerts_drawer_open = true;
                    cx.notify();
                }
            });
        });
        telemetry_matrix::render_telemetry_matrix(&props, &mut slots, on_action, window, cx)
    }

    fn render_flight_plan_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let props = self.build_flight_plan_props();
        let mut slots = UiSlots::new()
            .with(
                "flight_editor",
                Editor::new(&self.flight_editor)
                    .size_full()
                    .into_any_element(),
            )
            .with(
                "flight_diff",
                Diff::new(&self.flight_diff)
                    .line_number(true)
                    .syntax_highlight(true)
                    .size_full()
                    .into_any_element(),
            );
        let weak = cx.weak_entity();
        let on_action = UiCallback::new(move |action, window, cx| {
            let _ = weak.update(cx, |this, cx| match action {
                FlightPlanAction::SelectStage(ix) => {
                    this.state.selected_burn_idx = ix.min(this.state.burn_stages.len().saturating_sub(1));
                    this.sync_flight_plan_views(window, cx);
                    cx.notify();
                }
                FlightPlanAction::ToggleDiffMode => {
                    this.state.diff_split_mode = !this.state.diff_split_mode;
                    let mode = if this.state.diff_split_mode {
                        DiffMode::Split
                    } else {
                        DiffMode::Unified
                    };
                    this.flight_diff.update(cx, |d, cx| d.set_mode(mode, cx));
                    cx.notify();
                }
                FlightPlanAction::ValidateScript => {
                    let src = this.flight_editor.read(cx).value().to_string();
                    match MissionState::validate_flight_script_toml(&src) {
                        Ok(msg) => {
                            this.state.script_validated = true;
                            this.state.record_audit("FLIGHT-PLAN", msg);
                        }
                        Err(err) => {
                            this.state.script_validated = false;
                            this.state.record_audit("FLIGHT-PLAN", err);
                        }
                    }
                    cx.notify();
                }
                FlightPlanAction::OpenManeuverModal => {
                    this.state.maneuver_modal_open = true;
                    cx.notify();
                }
                FlightPlanAction::ResetScript => {
                    this.sync_flight_plan_views(window, cx);
                    this.state.script_validated = true;
                    cx.notify();
                }
            });
        });
        mission_editor::render_flight_plan(&props, &mut slots, on_action, window, cx)
    }

    fn render_rf_lab_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let props = self.build_rf_lab_props();
        let mut slots = UiSlots::new()
            .with(
                "ground_track_canvas",
                self.ground_track.clone().into_any_element(),
            )
            .with(
                "spectrum_skyplot_canvas",
                self.spectrum_skyplot.clone().into_any_element(),
            );
        let weak = cx.weak_entity();
        let on_action = UiCallback::new(move |action, _window, cx| {
            let _ = weak.update(cx, |this, cx| match action {
                RfLabAction::SelectSat(ix) => {
                    this.state.selected_sat_idx = ix.min(this.state.satellites.len().saturating_sub(1));
                    this.sync_rf_canvases(cx);
                    cx.notify();
                }
                RfLabAction::SetKaBand(ka) => {
                    this.state.rf_ka_band = ka;
                    this.sync_rf_canvases(cx);
                    cx.notify();
                }
                RfLabAction::ToggleOrbit => this.toggle_orbit(cx),
                RfLabAction::OpenManeuverModal => {
                    this.state.maneuver_sat_idx = this.state.selected_sat_idx;
                    this.state.maneuver_modal_open = true;
                    cx.notify();
                }
            });
        });
        rf_lab::render_rf_lab(&props, &mut slots, on_action, window, cx)
    }

    fn render_settings_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let props = self.build_settings_props(cx);
        let s = self.state.settings.clone();
        let weak = cx.weak_entity();

        let make_chk = |idx: usize, checked: bool, label: &'static str| {
            let w = weak.clone();
            Checkbox::new(("setting-chk", idx))
                .checked(checked)
                .accessibility_label(label)
                .on_click(move |val, _window, cx| {
                    let next = *val;
                    let _ = w.update(cx, |this, cx| {
                        match idx {
                            0 => this.state.settings.auto_track = next,
                            1 => this.state.settings.doppler_comp = next,
                            2 => this.state.settings.thermal_guard = next,
                            3 => this.state.settings.redundant_relay = next,
                            4 => this.state.settings.auto_archive = next,
                            5 => this.state.settings.lkg_safe_mode = next,
                            6 => this.state.settings.telemetry_encryption = next,
                            _ => this.state.settings.high_contrast_reticle = next,
                        }
                        cx.notify();
                    });
                })
                .into_any_element()
        };

        let mut slots = UiSlots::new()
            .with(
                "lat_input",
                Input::new(&self.setting_lat_input)
                    .appearance(false)
                    .xsmall()
                    .aria_label("Ground station latitude")
                    .into_any_element(),
            )
            .with(
                "lon_input",
                Input::new(&self.setting_lon_input)
                    .appearance(false)
                    .xsmall()
                    .aria_label("Ground station longitude")
                    .into_any_element(),
            )
            .with(
                "gain_input",
                Input::new(&self.setting_gain_input)
                    .appearance(false)
                    .xsmall()
                    .aria_label("Dish aperture gain dBi")
                    .into_any_element(),
            )
            .with(
                "freq_input",
                Input::new(&self.setting_freq_input)
                    .appearance(false)
                    .xsmall()
                    .aria_label("Nominal carrier GHz")
                    .into_any_element(),
            )
            .with(
                "rate_input",
                Input::new(&self.setting_rate_input)
                    .appearance(false)
                    .xsmall()
                    .aria_label("Telemetry rate Hz")
                    .into_any_element(),
            )
            .with(
                "endpoint_input",
                Input::new(&self.setting_endpoint_input)
                    .appearance(false)
                    .xsmall()
                    .aria_label("DSN telemetry endpoint")
                    .into_any_element(),
            )
            .with("chk_0", make_chk(0, s.auto_track, "Auto-Track Antenna Servo"))
            .with("chk_1", make_chk(1, s.doppler_comp, "Doppler Compensation"))
            .with("chk_2", make_chk(2, s.thermal_guard, "Thermal Safeguard"))
            .with("chk_3", make_chk(3, s.redundant_relay, "Redundant Relay"))
            .with("chk_4", make_chk(4, s.auto_archive, "Auto-Archive Telemetry"))
            .with("chk_5", make_chk(5, s.lkg_safe_mode, "LKG Safe Mode"))
            .with("chk_6", make_chk(6, s.telemetry_encryption, "Telemetry Encryption"))
            .with("chk_7", make_chk(7, s.high_contrast_reticle, "High-Contrast Reticle"));

        let deck_weak = weak.clone();
        let on_deck = UiCallback::new(move |action: ControlDeckAction, _window, cx| {
            let _ = deck_weak.update(cx, |this, cx| {
                this.control_deck.apply(&action);
                cx.notify();
            });
        });
        let deck = crate::ui::control_deck::render_control_deck(
            &self.control_deck,
            on_deck,
            window,
            cx,
        );
        slots = slots.with("control_deck", deck);

        let on_action = UiCallback::new(move |action, window, cx| {
            let _ = weak.update(cx, |this, cx| match action {
                SettingsAction::SelectTheme(preset) => this.apply_theme(preset, window, cx),
                SettingsAction::ApplyCalibration => this.apply_station_settings_from_inputs(cx),
                SettingsAction::ExportThemeJson => {
                    let path = hot_bridge::default_hot_theme_path();
                    let active = theme::active_file(cx);
                    if let Ok(json) = serde_json::to_string_pretty(&active)
                        && std::fs::write(&path, json).is_ok()
                    {
                        this.settings_saved_note =
                            format!("Exported active theme to {}", path.display());
                    }
                    cx.notify();
                }
                SettingsAction::ResetDefaults => this.reset_station_settings(window, cx),
            });
        });

        settings_view::render_settings_view(&props, &mut slots, on_action, window, cx)
    }

    fn render_mission_ops_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let all_packets = ccsds::generate_packet_stream(&self.state);
        let regex_pat = self.packet_regex_input.read(cx).value().to_string();
        let (filtered, regex_error) = match ccsds::filter_packets(&all_packets, &regex_pat) {
            Ok(list) => (list, String::new()),
            Err(e) => (all_packets.iter().collect(), e.to_string()),
        };
        let sel_ix = self
            .state
            .selected_packet_idx
            .min(filtered.len().saturating_sub(1));
        let (selected_packet_header, selected_packet_hex) = filtered
            .get(sel_ix)
            .map(|p| (p.header_breakdown(), p.hex_dump()))
            .unwrap_or_else(|| ("NO MATCHING PACKET".into(), vec![]));
        let packets: Vec<PacketSummaryRow> = filtered
            .iter()
            .enumerate()
            .map(|(ix, p)| PacketSummaryRow {
                seq_id: u32::from(p.seq_id),
                apid_hex: format!("0x{:03X}", p.apid),
                ptype: if p.is_telecommand { "TC".into() } else { "TM".into() },
                subsystem: p.subsystem.clone(),
                source_node: p.source_node.clone(),
                summary: p.summary.clone(),
                crc_hex: p.crc_hex.clone(),
                selected: ix == sel_ix,
            })
            .collect();

        let utc = archive::mission_utc(self.state.mission_seconds);
        let (jd, gmst) = orbital::julian_and_gmst(utc);

        let props = MissionOpsProps {
            active_preset: self.state.archive_preset,
            sql_text: self.archive_result.sql.clone(),
            row_count: self.archive_result.rows.len(),
            total_archived_rows: self.archive.total_rows(),
            query_exec_us: self.archive_result.exec_us,
            selected_runbook_idx: self.state.selected_runbook_idx,
            utc_clock_label: utc.format("UTC %Y-%m-%d %H:%M:%SZ").to_string(),
            julian_date_label: format!("JD {jd:.3} · GMST {gmst:.1}°"),
            packet_count: packets.len(),
            packet_total: all_packets.len(),
            regex_error,
            packets,
            selected_packet_header,
            selected_packet_hex,
        };

        let rb_idx = self.state.selected_runbook_idx;
        let rb_md = runbook_markdown(rb_idx);
        let mut slots = UiSlots::new()
            .with(
                "archive_table",
                DataTable::new(&self.archive_table)
                    .stripe(true)
                    .bordered(false)
                    .into_any_element(),
            )
            .with(
                "packet_regex_input",
                Input::new(&self.packet_regex_input)
                    .appearance(false)
                    .xsmall()
                    .aria_label("Filter CCSDS telemetry packets by regex")
                    .into_any_element(),
            )
            .with(
                "mission_calendar",
                Calendar::new(&self.mission_calendar)
                    .small()
                    .into_any_element(),
            )
            .with(
                "runbook_markdown",
                TextView::markdown(("runbook-md-view", rb_idx), rb_md).into_any_element(),
            );

        let weak = cx.weak_entity();
        let on_action = UiCallback::new(move |action, _window, cx| {
            let _ = weak.update(cx, |this, cx| match action {
                MissionOpsAction::SelectQuery(preset) => {
                    this.state.archive_preset = preset;
                    this.refresh_archive(cx);
                    cx.notify();
                }
                MissionOpsAction::SelectRunbook(ix) => {
                    this.state.selected_runbook_idx = ix.min(3);
                    cx.notify();
                }
                MissionOpsAction::SelectPacket(ix) => {
                    this.state.selected_packet_idx = ix;
                    cx.notify();
                }
                MissionOpsAction::RefreshArchive => {
                    this.refresh_archive(cx);
                    cx.notify();
                }
            });
        });

        mission_ops::render_mission_ops(&props, &mut slots, on_action, window, cx)
    }

    fn render_bus_sim_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let sat = self.state.selected_satellite();
        let m = compute_bus_metrics(sat, self.state.bus_orbit_count);
        let props = BusSimProps {
            selected_sat_idx: self.state.selected_sat_idx,
            sat_id: sat.id.clone(),
            orbit_count: self.state.bus_orbit_count,
            eclipse_pct_label: format!("{:.1}%", m.eclipse_pct),
            min_soc_label: format!("{:.1}%", m.min_soc_pct),
            peak_wheel_rpm_label: format!("{:.0} RPM", m.peak_wheel_rpm),
            peak_temp_label: format!("{:+.1}°C", m.peak_temp_c),
            dsn_contact_label: format!("{:.0}m", m.dsn_contact_min),
            bus_nominal: m.nominal,
        };
        let mut slots = UiSlots::new().with(
            "bus_simulator_body",
            self.bus_simulator.clone().into_any_element(),
        );
        let weak = cx.weak_entity();
        let on_action = UiCallback::new(move |action, _window, cx| {
            let _ = weak.update(cx, |this, cx| match action {
                BusSimAction::SelectSat(ix) => {
                    this.state.selected_sat_idx = ix.min(this.state.satellites.len().saturating_sub(1));
                    this.bus_simulator.update(cx, |b, cx| b.sync(&this.state, cx));
                    cx.notify();
                }
                BusSimAction::SetOrbitCount(n) => {
                    this.state.bus_orbit_count = n.clamp(1, 24);
                    this.bus_simulator.update(cx, |b, cx| b.sync(&this.state, cx));
                    cx.notify();
                }
                BusSimAction::OpenManeuverModal => {
                    this.state.maneuver_sat_idx = this.state.selected_sat_idx;
                    this.state.maneuver_modal_open = true;
                    cx.notify();
                }
            });
        });
        bus_simulator::render_bus_simulator(&props, &mut slots, on_action, window, cx)
    }

    fn render_launch_dsn_workspace(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui_kit::AnyElement {
        let props = LaunchControlProps {
            sector_code: self.state.active_sector.code().into(),
            command_count: self.dsn_terminal.read(cx).command_count(),
            svg_export_status: self.svg_export_status.clone(),
        };
        let mut slots = UiSlots::new()
            .with("dsn_terminal", self.dsn_terminal.clone().into_any_element())
            .with(
                "dsn_term_input",
                Input::new(&self.dsn_term_input)
                    .appearance(false)
                    .xsmall()
                    .aria_label("DSN telemetry shell command")
                    .into_any_element(),
            )
            .with(
                "readiness_bench",
                self.readiness_bench.clone().into_any_element(),
            );

        let weak = cx.weak_entity();
        let on_action = UiCallback::new(move |action, window, cx| {
            let _ = weak.update(cx, |this, cx| match action {
                LaunchControlAction::SubmitTermCommand => this.submit_dsn_term_command(window, cx),
                LaunchControlAction::QuickTermCommand(cmd) => {
                    let snapshot = this.state.clone();
                    this.dsn_terminal
                        .update(cx, |term, cx| term.execute(&cmd, &snapshot, cx));
                    cx.notify();
                }
                LaunchControlAction::ExportSvgReport => {
                    match report_export::generate_telemetry_svg_report(&this.state) {
                        Ok(rep) => {
                            this.svg_export_status = format!(
                                "Generated {} bytes SVG ({} beacons · {})",
                                rep.bytes, rep.beacon_count, rep.sector_code
                            );
                            this.state.record_audit("REPORT", this.svg_export_status.clone());
                        }
                        Err(e) => {
                            this.svg_export_status = e;
                        }
                    }
                    cx.notify();
                }
            });
        });

        launch_control::render_launch_control(&props, &mut slots, on_action, window, cx)
    }
}

impl Focusable for MeridianApp {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.root_focus.clone()
    }
}

impl Render for MeridianApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::current(cx);
        let weak = cx.weak_entity();

        // 1. Top Command Bar (`#[hot_ui::hot_ui]`)
        let top_props = self.build_top_bar_props(cx);
        let w_top = weak.clone();
        let on_top = UiCallback::new(move |action, window, cx| {
            let _ = w_top.update(cx, |this, cx| match action {
                TopBarAction::SelectWorkspace(ws) => this.select_workspace(ws, cx),
                TopBarAction::SelectSector(sector) => this.select_sector(sector, cx),
                TopBarAction::SelectCamera(preset) => {
                    this.state.active_workspace = WorkspaceTab::Spatial3D;
                    this.select_camera(preset, cx);
                }
                TopBarAction::SelectTheme(preset) => this.apply_theme(preset, window, cx),
                TopBarAction::ToggleOrbit => this.toggle_orbit(cx),
                TopBarAction::OpenCommandPalette => {
                    this.state.command_palette_open = !this.state.command_palette_open;
                    cx.notify();
                }
                TopBarAction::ToggleAlertsDrawer => {
                    this.state.alerts_drawer_open = !this.state.alerts_drawer_open;
                    cx.notify();
                }
                TopBarAction::OpenManeuverModal => {
                    this.state.maneuver_modal_open = true;
                    cx.notify();
                }
            });
        });
        let top_el = top_bar::render_top_bar(&top_props, on_top, window, cx);

        // 2. Active Center Workspace
        let workspace_el = match self.state.active_workspace {
            WorkspaceTab::Spatial3D => self.render_spatial_workspace(window, cx),
            WorkspaceTab::TelemetryMatrix => self.render_matrix_workspace(window, cx),
            WorkspaceTab::FlightPlan => self.render_flight_plan_workspace(window, cx),
            WorkspaceTab::RfLab => self.render_rf_lab_workspace(window, cx),
            WorkspaceTab::MissionOps => self.render_mission_ops_workspace(window, cx),
            WorkspaceTab::BusSim => self.render_bus_sim_workspace(window, cx),
            WorkspaceTab::LaunchDsn => self.render_launch_dsn_workspace(window, cx),
            WorkspaceTab::Settings => self.render_settings_workspace(window, cx),
        };

        // 3. Bottom Orbital Pass Timeline (`#[hot_ui::hot_ui]`)
        let time_props = self.build_timeline_props(cx);
        let w_time = weak.clone();
        let on_time = UiCallback::new(move |action, _window, cx| {
            let _ = w_time.update(cx, |this, cx| match action {
                TimelineAction::TogglePlay => this.toggle_orbit(cx),
                TimelineAction::ResetCamera => {
                    this.state.active_preset = CameraPreset::Orbit;
                    this.viewport.update(cx, |vp, cx| vp.reset_camera(cx));
                    cx.notify();
                }
                TimelineAction::StepForward => this.step_frame(0.25, None, cx),
            });
        });
        let time_el = timeline::render_timeline(&time_props, on_time, window, cx);

        // 4. Optional Overlays (Command Palette, Maneuver Modal, Alerts Drawer)
        let cmd_overlay = if self.state.command_palette_open {
            let w_exec = weak.clone();
            let w_close = weak.clone();
            Some(render_command_palette(
                &self.state,
                &self.command_state,
                move |cmd, window, cx| {
                    let _ = w_exec.update(cx, |this, cx| {
                        this.execute_palette_command(cmd, window, cx);
                    });
                },
                move |_window, cx| {
                    let _ = w_close.update(cx, |this, cx| {
                        this.state.command_palette_open = false;
                        cx.notify();
                    });
                },
                cx,
            ))
        } else {
            None
        };

        let maneuver_overlay = if self.state.maneuver_modal_open {
            let props = self.build_maneuver_modal_props(cx);
            let mut slots = UiSlots::new()
                .with(
                    "prograde_input",
                    Input::new(&self.maneuver_prograde_input)
                        .appearance(false)
                        .xsmall()
                        .aria_label("Prograde delta-v m/s")
                        .into_any_element(),
                )
                .with(
                    "normal_input",
                    Input::new(&self.maneuver_normal_input)
                        .appearance(false)
                        .xsmall()
                        .aria_label("Normal delta-v m/s")
                        .into_any_element(),
                )
                .with(
                    "radial_input",
                    Input::new(&self.maneuver_radial_input)
                        .appearance(false)
                        .xsmall()
                        .aria_label("Radial delta-v m/s")
                        .into_any_element(),
                );
            let w_man = weak.clone();
            let on_man = UiCallback::new(move |action, window, cx| {
                let _ = w_man.update(cx, |this, cx| match action {
                    ManeuverModalAction::SelectSat(ix) => {
                        this.state.maneuver_sat_idx =
                            ix.min(this.state.satellites.len().saturating_sub(1));
                        cx.notify();
                    }
                    ManeuverModalAction::CommitBurn => {
                        let (pro, nrm, rad) = this.read_maneuver_inputs(cx);
                        let sat_idx = this.state.maneuver_sat_idx;
                        this.state.commit_maneuver(sat_idx, pro, nrm, rad);
                        this.sync_flight_plan_views(window, cx);
                        this.state.maneuver_modal_open = false;
                        this.state.active_workspace = WorkspaceTab::FlightPlan;
                        cx.notify();
                    }
                    ManeuverModalAction::Close => {
                        this.state.maneuver_modal_open = false;
                        cx.notify();
                    }
                });
            });
            Some(maneuver_modal::render_maneuver_modal(
                &props, &mut slots, on_man, window, cx,
            ))
        } else {
            None
        };

        let alerts_overlay = if self.state.alerts_drawer_open {
            let props = self.build_alerts_drawer_props();
            let w_al = weak;
            let on_al = UiCallback::new(move |action, _window, cx| {
                let _ = w_al.update(cx, |this, cx| match action {
                    AlertsDrawerAction::SetFilter(flt) => {
                        this.state.alert_filter = flt;
                        cx.notify();
                    }
                    AlertsDrawerAction::Acknowledge(id) => {
                        this.state.acknowledge_alert(id);
                        cx.notify();
                    }
                    AlertsDrawerAction::Escalate(id) => {
                        this.state.escalate_alert(id);
                        cx.notify();
                    }
                    AlertsDrawerAction::FocusBeacon(bid) => {
                        this.state.select_beacon(&bid);
                        this.sync_viewport(cx);
                        this.state.alerts_drawer_open = false;
                        this.state.active_workspace = WorkspaceTab::Spatial3D;
                        this.viewport
                            .update(cx, |vp, cx| vp.lock_on_selected_beacon(cx));
                        cx.notify();
                    }
                    AlertsDrawerAction::AcknowledgeAll => {
                        this.state.acknowledge_all_alerts();
                        cx.notify();
                    }
                    AlertsDrawerAction::Close => {
                        this.state.alerts_drawer_open = false;
                        cx.notify();
                    }
                });
            });
            Some(alerts_drawer::render_alerts_drawer(
                &props, on_al, window, cx,
            ))
        } else {
            None
        };

        let badge = hot_bridge::status_badge(cx);

        v_flex()
            .id("meridian-root")
            .test_support()
            .role(Role::Application)
            .aria_label("Meridian Spatial OS")
            .track_focus(&self.root_focus)
            .key_context("Meridian")
            .relative()
            .size_full()
            .bg(t.canvas)
            .text_color(t.text)
            .on_action(cx.listener(|this, _: &Sector1, _, cx| {
                this.select_sector(SectorId::Olympus1, cx);
            }))
            .on_action(cx.listener(|this, _: &Sector2, _, cx| {
                this.select_sector(SectorId::Arcadia7, cx);
            }))
            .on_action(cx.listener(|this, _: &Sector3, _, cx| {
                this.select_sector(SectorId::Valles03, cx);
            }))
            .on_action(cx.listener(|this, _: &ToggleOrbit, _, cx| {
                this.toggle_orbit(cx);
            }))
            .on_action(cx.listener(|this, _: &CycleTheme, window, cx| {
                let next = theme::current(cx).preset.next();
                this.apply_theme(next, window, cx);
            }))
            .on_action(cx.listener(|this, _: &OpenCommandPalette, _, cx| {
                this.state.command_palette_open = !this.state.command_palette_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &OpenManeuverModal, _, cx| {
                this.state.maneuver_modal_open = !this.state.maneuver_modal_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &ToggleAlertsDrawer, _, cx| {
                this.state.alerts_drawer_open = !this.state.alerts_drawer_open;
                cx.notify();
            }))
            .on_action(cx.listener(|this, _: &CloseOverlays, _, cx| {
                this.state.command_palette_open = false;
                this.state.maneuver_modal_open = false;
                this.state.alerts_drawer_open = false;
                cx.notify();
            }))
            .child(top_el)
            .child(div().flex_1().min_h_0().w_full().child(workspace_el))
            .child(time_el)
            .children(badge)
            .children(alerts_overlay)
            .children(maneuver_overlay)
            .children(cmd_overlay)
    }
}

fn make_input(
    window: &mut Window,
    cx: &mut Context<MeridianApp>,
    initial: &str,
    placeholder: &str,
) -> Entity<InputState> {
    let init_val = initial.to_string();
    let ph = placeholder.to_string();
    cx.new(|cx| {
        let mut inp = InputState::new(window, cx).placeholder(ph);
        inp.set_value(init_val, window, cx);
        inp
    })
}

fn build_scene_snapshot(state: &MissionState) -> SceneSnapshot {
    SceneSnapshot {
        sector: state.active_sector,
        layers: state.layers,
        beacons: state.beacons.clone(),
        selected_beacon_id: state.selected_beacon_id.clone(),
        satellites: state.satellites.clone(),
        playing: state.playing,
        ping_pulse: state.ping_pulse,
    }
}

fn build_rf_snapshot(state: &MissionState) -> RfCanvasSnapshot {
    RfCanvasSnapshot {
        sector: state.active_sector,
        satellites: state.satellites.clone(),
        selected_sat_idx: state.selected_sat_idx,
        ka_band: state.rf_ka_band,
        dish_gain_dbi: state.dish_gain_dbi(),
        mission_seconds: state.mission_seconds,
    }
}

fn format_altitude(alt_m: i32) -> String {
    let sign = if alt_m < 0 { "-" } else { "" };
    let abs = alt_m.unsigned_abs();
    if abs >= 1000 {
        format!("{sign}{},{:03} m", abs / 1000, abs % 1000)
    } else {
        format!("{sign}{abs} m")
    }
}
