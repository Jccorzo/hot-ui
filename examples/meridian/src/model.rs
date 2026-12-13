//! GPUI-free domain data, multi-workspace telemetry simulation state, and `hot-ui` Props/Action ViewModels.

use crate::archive::ArchiveQueryPreset;
use crate::theme::ThemePreset;

/// Eight flagship interactive workspaces in Meridian Spatial OS.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, hot_ui::HotValue)]
pub enum WorkspaceTab {
    Spatial3D,
    TelemetryMatrix,
    FlightPlan,
    RfLab,
    MissionOps,
    BusSim,
    LaunchDsn,
    Settings,
}

impl WorkspaceTab {
    pub const ALL: [WorkspaceTab; 8] = [
        WorkspaceTab::Spatial3D,
        WorkspaceTab::TelemetryMatrix,
        WorkspaceTab::FlightPlan,
        WorkspaceTab::RfLab,
        WorkspaceTab::MissionOps,
        WorkspaceTab::BusSim,
        WorkspaceTab::LaunchDsn,
        WorkspaceTab::Settings,
    ];

    pub fn label(self) -> &'static str {
        match self {
            WorkspaceTab::Spatial3D => "3D Spatial",
            WorkspaceTab::TelemetryMatrix => "Matrix",
            WorkspaceTab::FlightPlan => "Flight Plan",
            WorkspaceTab::RfLab => "RF Lab",
            WorkspaceTab::MissionOps => "Ops Archive",
            WorkspaceTab::BusSim => "Bus Sim",
            WorkspaceTab::LaunchDsn => "DSN Shell",
            WorkspaceTab::Settings => "Settings",
        }
    }
}

/// Three distinct planetary/terrestrial survey sectors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, hot_ui::HotValue)]
pub enum SectorId {
    Olympus1,
    Arcadia7,
    Valles03,
}

impl SectorId {
    pub const ALL: [SectorId; 3] = [SectorId::Olympus1, SectorId::Arcadia7, SectorId::Valles03];

    pub fn code(self) -> &'static str {
        match self {
            SectorId::Olympus1 => "OLYMPUS-1",
            SectorId::Arcadia7 => "ARCADIA-7",
            SectorId::Valles03 => "VALLES-03",
        }
    }

    pub fn subtitle(self) -> &'static str {
        match self {
            SectorId::Olympus1 => "Volcanic Caldera",
            SectorId::Arcadia7 => "Alpine Canyon",
            SectorId::Valles03 => "Deep Rift Trench",
        }
    }

    pub fn region_coords(self) -> &'static str {
        match self {
            SectorId::Olympus1 => "18.65°N · 133.80°W",
            SectorId::Arcadia7 => "46.72°N · 172.14°W",
            SectorId::Valles03 => "13.40°S · 59.20°W",
        }
    }

    pub fn peak_elevation_label(self) -> &'static str {
        match self {
            SectorId::Olympus1 => "+21,287 m",
            SectorId::Arcadia7 => "+6,840 m",
            SectorId::Valles03 => "-7,120 m",
        }
    }

    pub fn index(self) -> usize {
        match self {
            SectorId::Olympus1 => 0,
            SectorId::Arcadia7 => 1,
            SectorId::Valles03 => 2,
        }
    }

    pub fn from_index(ix: usize) -> Self {
        match ix {
            1 => SectorId::Arcadia7,
            2 => SectorId::Valles03,
            _ => SectorId::Olympus1,
        }
    }
}

/// 3D viewport camera angle presets.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, hot_ui::HotValue)]
pub enum CameraPreset {
    Orbit,
    Isometric,
    TopDown,
    Polar,
}

impl CameraPreset {
    pub const ALL: [CameraPreset; 4] = [
        CameraPreset::Orbit,
        CameraPreset::Isometric,
        CameraPreset::TopDown,
        CameraPreset::Polar,
    ];

    pub fn label(self) -> &'static str {
        match self {
            CameraPreset::Orbit => "Orbit",
            CameraPreset::Isometric => "Iso",
            CameraPreset::TopDown => "Top",
            CameraPreset::Polar => "Polar",
        }
    }

    pub fn target_angles(self) -> (f32, f32, f32) {
        match self {
            CameraPreset::Orbit => (0.68, 0.52, 2.72),
            CameraPreset::Isometric => (0.785, 0.62, 2.55),
            CameraPreset::TopDown => (0.0, 1.38, 2.48),
            CameraPreset::Polar => (2.35, 0.34, 2.86),
        }
    }
}

/// Operational status of a ground telemetry beacon.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, hot_ui::HotValue)]
pub enum BeaconStatus {
    Nominal,
    Degraded,
    Alert,
}

impl BeaconStatus {
    pub fn label(self) -> &'static str {
        match self {
            BeaconStatus::Nominal => "NOMINAL",
            BeaconStatus::Degraded => "DEGRADED",
            BeaconStatus::Alert => "ALERT",
        }
    }
}

/// Named ground telemetry beacon mounted on the 3D terrain mesh.
#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct Beacon {
    pub id: String,
    pub name: String,
    pub sector: SectorId,
    pub world_x: f32,
    pub world_z: f32,
    pub coords: String,
    pub altitude_m: i32,
    pub signal_dbm: i32,
    pub battery_pct: u32,
    pub link_margin_db: f32,
    pub latency_ms: u32,
    pub thermal_c: i32,
    pub azimuth_deg: u32,
    pub status: BeaconStatus,
    pub history: Vec<u32>,
}

/// Active orbiting reconnaissance / relay satellite.
#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct Satellite {
    pub id: String,
    pub role: String,
    pub inclination_deg: f32,
    pub altitude_km: u32,
    pub phase_offset: f32,
    pub speed_mult: f32,
    pub pass_start: f32,
    pub pass_end: f32,
    pub band: u32,
}

/// Visibility flags for 3D viewport visual layers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, hot_ui::HotValue)]
pub struct LayerFlags {
    pub terrain_mesh: bool,
    pub elevation_contours: bool,
    pub orbital_arcs: bool,
    pub beacons: bool,
    pub thermal_glow: bool,
}

impl Default for LayerFlags {
    fn default() -> Self {
        Self {
            terrain_mesh: true,
            elevation_contours: true,
            orbital_arcs: true,
            beacons: true,
            thermal_glow: true,
        }
    }
}

/// Structured Flight-Ops Comms sender role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, hot_ui::HotValue)]
pub enum CommsRole {
    FlightAi,
    OrbitalNav,
    Commander,
}

impl CommsRole {
    pub fn label(self) -> &'static str {
        match self {
            CommsRole::FlightAi => "FLIGHT-AI",
            CommsRole::OrbitalNav => "ORBITAL-NAV",
            CommsRole::Commander => "CMDR",
        }
    }
}

/// One structured entry in the live Flight-Ops Comms feed.
#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct CommsMessage {
    pub id: u32,
    pub role: CommsRole,
    pub timestamp: String,
    pub body: String,
}

/// Telemetry Matrix filter scope.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, hot_ui::HotValue)]
pub enum MatrixFilter {
    All,
    Olympus1,
    Arcadia7,
    Valles03,
    NominalOnly,
    DegradedOrAlert,
}

/// Severity level for the Incident & Alert Triage Drawer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, hot_ui::HotValue)]
pub enum AlertSeverity {
    Critical,
    Warning,
    Advisory,
}

/// Filter for the Incident & Alert Triage Drawer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, hot_ui::HotValue)]
pub enum AlertFilter {
    All,
    Critical,
    Warning,
    Advisory,
}

/// One structured mission anomaly or operational incident.
#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct IncidentAlert {
    pub id: u32,
    pub code: String,
    pub beacon_id: String,
    pub sector_code: String,
    pub severity: AlertSeverity,
    pub timestamp: String,
    pub title: String,
    pub detail: String,
    pub acknowledged: bool,
    pub escalated: bool,
}

/// Timestamped operator audit event recorded in the Alerts Drawer.
#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct AuditLogEntry {
    pub timestamp: String,
    pub actor: String,
    pub summary: String,
}

/// One staged Delta-V orbital burn in the Flight Plan workspace.
#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct BurnStage {
    pub id: String,
    pub label: String,
    pub satellite_id: String,
    pub epoch_met: String,
    pub prograde_ms: f64,
    pub normal_ms: f64,
    pub radial_ms: f64,
    pub verified: bool,
}

/// Persistent ground-station configuration & 8 subsystem safety switches.
#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct StationSettings {
    pub station_lat: String,
    pub station_lon: String,
    pub dish_gain_dbi: String,
    pub carrier_freq_ghz: String,
    pub telemetry_rate_hz: String,
    pub downlink_endpoint: String,
    pub auto_track: bool,
    pub doppler_comp: bool,
    pub thermal_guard: bool,
    pub redundant_relay: bool,
    pub auto_archive: bool,
    pub lkg_safe_mode: bool,
    pub telemetry_encryption: bool,
    pub high_contrast_reticle: bool,
}

impl Default for StationSettings {
    fn default() -> Self {
        Self {
            station_lat: "18.6500 N".into(),
            station_lon: "133.8000 W".into(),
            dish_gain_dbi: "46.8".into(),
            carrier_freq_ghz: "32.00".into(),
            telemetry_rate_hz: "60".into(),
            downlink_endpoint: "wss://dsn-olympus.meridian.aero/v4/stream".into(),
            auto_track: true,
            doppler_comp: true,
            thermal_guard: true,
            redundant_relay: true,
            auto_archive: true,
            lkg_safe_mode: true,
            telemetry_encryption: true,
            high_contrast_reticle: false,
        }
    }
}

/// Complete domain state for **MERIDIAN Spatial OS**.
#[derive(Clone, Debug)]
pub struct MissionState {
    pub active_workspace: WorkspaceTab,
    pub active_sector: SectorId,
    pub active_preset: CameraPreset,
    pub active_theme: ThemePreset,
    pub layers: LayerFlags,
    pub beacons: Vec<Beacon>,
    pub selected_beacon_id: String,
    pub satellites: Vec<Satellite>,
    pub selected_sat_idx: usize,
    pub rf_ka_band: bool,
    pub comms: Vec<CommsMessage>,
    pub matrix_filter: MatrixFilter,
    pub burn_stages: Vec<BurnStage>,
    pub selected_burn_idx: usize,
    pub diff_split_mode: bool,
    pub script_validated: bool,
    pub alerts: Vec<IncidentAlert>,
    pub alert_filter: AlertFilter,
    pub audit_log: Vec<AuditLogEntry>,
    pub settings: StationSettings,
    pub command_palette_open: bool,
    pub maneuver_modal_open: bool,
    pub alerts_drawer_open: bool,
    pub maneuver_sat_idx: usize,
    pub playing: bool,
    pub mission_seconds: f64,
    pub frame_count: u64,
    pub fps: f32,
    pub orbit_synced: bool,
    pub ping_pulse: f32,
    pub archive_preset: ArchiveQueryPreset,
    pub selected_runbook_idx: usize,
    pub selected_packet_idx: usize,
    pub bus_orbit_count: u32,
    pub last_event_note: String,
}

impl MissionState {
    /// Seeds all 3 sectors, 19 beacons, 3 satellites, 3 burn stages, 6 alerts, and comms.
    pub fn seeded() -> Self {
        let beacons = seed_beacons();
        let selected_beacon_id = beacons[0].id.clone();
        Self {
            active_workspace: WorkspaceTab::Spatial3D,
            active_sector: SectorId::Olympus1,
            active_preset: CameraPreset::Orbit,
            active_theme: ThemePreset::Obsidian,
            layers: LayerFlags::default(),
            beacons,
            selected_beacon_id,
            satellites: seed_satellites(),
            selected_sat_idx: 0,
            rf_ka_band: true,
            comms: seed_comms(),
            matrix_filter: MatrixFilter::All,
            burn_stages: seed_burn_stages(),
            selected_burn_idx: 0,
            diff_split_mode: false,
            script_validated: true,
            alerts: seed_alerts(),
            alert_filter: AlertFilter::All,
            audit_log: seed_audit_log(),
            settings: StationSettings::default(),
            command_palette_open: false,
            maneuver_modal_open: false,
            alerts_drawer_open: false,
            maneuver_sat_idx: 0,
            playing: true,
            mission_seconds: 14_822.0, // T+04:07:02
            frame_count: 0,
            fps: 60.0,
            orbit_synced: true,
            ping_pulse: 0.0,
            archive_preset: ArchiveQueryPreset::SectorRollup,
            selected_runbook_idx: 0,
            selected_packet_idx: 0,
            bus_orbit_count: 6,
            last_event_note: "Ka-band lock nominal on MRD-SAT-01".into(),
        }
    }

    pub fn sector_beacons(&self) -> Vec<&Beacon> {
        self.beacons
            .iter()
            .filter(|b| b.sector == self.active_sector)
            .collect()
    }

    pub fn selected_beacon(&self) -> &Beacon {
        self.beacons
            .iter()
            .find(|b| b.id == self.selected_beacon_id && b.sector == self.active_sector)
            .or_else(|| self.beacons.iter().find(|b| b.sector == self.active_sector))
            .unwrap_or(&self.beacons[0])
    }

    pub fn selected_satellite(&self) -> &Satellite {
        self.satellites
            .get(self.selected_sat_idx)
            .unwrap_or(&self.satellites[0])
    }

    pub fn unacked_alert_count(&self) -> usize {
        self.alerts.iter().filter(|a| !a.acknowledged).count()
    }

    pub fn dish_gain_dbi(&self) -> f64 {
        self.settings
            .dish_gain_dbi
            .trim()
            .parse::<f64>()
            .unwrap_or(46.8)
            .clamp(24.0, 68.0)
    }

    pub fn select_sector(&mut self, sector: SectorId) {
        self.active_sector = sector;
        if let Some(first) = self.beacons.iter().find(|b| b.sector == sector) {
            self.selected_beacon_id = first.id.clone();
        }
        self.last_event_note = format!("Acquired sector {} ({})", sector.code(), sector.subtitle());
    }

    pub fn select_beacon(&mut self, id: &str) {
        if let Some(b) = self.beacons.iter().find(|b| b.id == id) {
            self.active_sector = b.sector;
            self.selected_beacon_id = b.id.clone();
            self.last_event_note = format!("Locked telemetry on {}", b.id);
        }
    }

    pub fn toggle_layer(&mut self, idx: usize) {
        match idx {
            0 => self.layers.terrain_mesh = !self.layers.terrain_mesh,
            1 => self.layers.elevation_contours = !self.layers.elevation_contours,
            2 => self.layers.orbital_arcs = !self.layers.orbital_arcs,
            3 => self.layers.beacons = !self.layers.beacons,
            4 => self.layers.thermal_glow = !self.layers.thermal_glow,
            _ => {}
        }
    }

    pub fn ping_selected(&mut self) {
        self.ping_pulse = 1.0;
        let id = self.selected_beacon_id.clone();
        let met = self.met_string();
        if let Some(b) = self.beacons.iter_mut().find(|b| b.id == id) {
            b.signal_dbm = (b.signal_dbm + 2).min(-52);
            b.latency_ms = b.latency_ms.saturating_sub(3).max(24);
            let next_sample = ((100 + b.signal_dbm) * 2).clamp(24, 98) as u32;
            if b.history.len() >= 12 {
                b.history.remove(0);
            }
            b.history.push(next_sample);
        }
        self.last_event_note = format!("Uplink ping ACK from {id} (38 ms RTT)");
        self.push_comms(
            CommsRole::OrbitalNav,
            met,
            format!("Ping ACK from {id} — Ka-band carrier locked, SNR +1.4 dB."),
        );
    }

    pub fn send_command(&mut self, text: &str) {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return;
        }
        let met = self.met_string();
        self.push_comms(CommsRole::Commander, met.clone(), trimmed.to_string());
        let reply = format!(
            "Queued `{trimmed}` on {} · delta-v budget nominal.",
            self.active_sector.code()
        );
        self.push_comms(CommsRole::FlightAi, met.clone(), reply);
        self.record_audit("CMDR", format!("Dispatched uplink command: {trimmed}"));
        self.last_event_note = format!("Dispatched command: {trimmed}");
    }

    pub fn acknowledge_alert(&mut self, alert_id: u32) {
        if let Some(a) = self.alerts.iter_mut().find(|a| a.id == alert_id) {
            a.acknowledged = true;
            let code = a.code.clone();
            let beacon = a.beacon_id.clone();
            self.record_audit("FLIGHT-OPS", format!("Acknowledged {code} on {beacon}"));
        }
    }

    pub fn escalate_alert(&mut self, alert_id: u32) {
        if let Some(a) = self.alerts.iter_mut().find(|a| a.id == alert_id) {
            a.escalated = true;
            a.severity = AlertSeverity::Critical;
            let code = a.code.clone();
            let beacon = a.beacon_id.clone();
            self.record_audit("FLIGHT-DIR", format!("Escalated {code} ({beacon}) to P0"));
        }
    }

    pub fn acknowledge_all_alerts(&mut self) {
        for a in &mut self.alerts {
            a.acknowledged = true;
        }
        self.record_audit("FLIGHT-OPS", "Acknowledged all active telemetry incidents".into());
    }

    pub fn record_audit(&mut self, actor: &str, summary: String) {
        let timestamp = self.met_string();
        self.audit_log.insert(
            0,
            AuditLogEntry {
                timestamp,
                actor: actor.to_string(),
                summary,
            },
        );
        self.audit_log.truncate(16);
    }

    /// Commits a proposed Delta-V burn into the active burn stage and updates the flight log.
    pub fn commit_maneuver(&mut self, sat_idx: usize, prograde: f64, normal: f64, radial: f64) {
        let sat_id = self
            .satellites
            .get(sat_idx)
            .map(|s| s.id.clone())
            .unwrap_or_else(|| "MRD-SAT-01".into());
        let met = self.met_string();
        if let Some(stage) = self.burn_stages.get_mut(self.selected_burn_idx) {
            stage.satellite_id = sat_id.clone();
            stage.prograde_ms = prograde;
            stage.normal_ms = normal;
            stage.radial_ms = radial;
            stage.verified = true;
        }
        self.script_validated = true;
        self.push_comms(
            CommsRole::OrbitalNav,
            met.clone(),
            format!(
                "Staged Delta-V burn on {sat_id}: PRO {prograde:+.2} / NRM {normal:+.2} / RAD {radial:+.2} m/s."
            ),
        );
        self.record_audit(
            "NAV-ENG",
            format!("Committed burn on {sat_id} (dV PRO {prograde:+.1}, NRM {normal:+.1}, RAD {radial:+.1} m/s)"),
        );
        self.last_event_note = format!("Burn committed to Flight Plan for {sat_id}");
    }

    /// Builds the live TOML flight plan script shown in the syntax-highlighted `Editor`.
    pub fn build_flight_script_toml(&self) -> String {
        let stage = self
            .burn_stages
            .get(self.selected_burn_idx)
            .unwrap_or(&self.burn_stages[0]);
        let sat = self
            .satellites
            .iter()
            .find(|s| s.id == stage.satellite_id)
            .unwrap_or(&self.satellites[0]);
        format!(
            "# MERIDIAN SPATIAL OS — ORBITAL MANEUVER & DOWNLINK FLIGHT PLAN\n\
             # Sector: {} ({}) | Epoch: {}\n\n\
             [mission]\n\
             vehicle_id = \"{}\"\n\
             sector = \"{}\"\n\
             target_beacon = \"{}\"\n\
             carrier_band = \"{}\"\n\
             encryption = \"{}\"\n\n\
             [orbit.current]\n\
             altitude_km = {}\n\
             inclination_deg = {:.2}\n\
             doppler_compensation = {}\n\
             auto_track = {}\n\n\
             [maneuver.staged]\n\
             stage_id = \"{}\"\n\
             name = \"{}\"\n\
             ignition_met = \"{}\"\n\
             delta_v_prograde_ms = {:.2}\n\
             delta_v_normal_ms = {:.2}\n\
             delta_v_radial_ms = {:.2}\n\
             thruster_nominal_n = 440.0\n\
             isp_seconds = 318.0\n\n\
             [safety.interlocks]\n\
             thermal_guard = {}\n\
             redundant_relay = {}\n\
             lkg_safe_mode = {}\n\
             min_propellant_reserve_pct = 25.0\n\
             collision_screening = \"CONJUNCTION_CLEAR\"\n",
            self.active_sector.code(),
            self.active_sector.subtitle(),
            self.met_string(),
            sat.id,
            self.active_sector.code(),
            self.selected_beacon_id,
            if self.rf_ka_band { "Ka-Band 32.0 GHz" } else { "X-Band 8.42 GHz" },
            if self.settings.telemetry_encryption { "AES-256-GCM" } else { "PLAINTEXT" },
            sat.altitude_km,
            sat.inclination_deg,
            self.settings.doppler_comp,
            self.settings.auto_track,
            stage.id,
            stage.label,
            stage.epoch_met,
            stage.prograde_ms,
            stage.normal_ms,
            stage.radial_ms,
            self.settings.thermal_guard,
            self.settings.redundant_relay,
            self.settings.lkg_safe_mode,
        )
    }

    /// Validates TOML flight-plan syntax & schema using the real `toml` crate.
    pub fn validate_flight_script_toml(source: &str) -> Result<String, String> {
        let parsed: toml::Value = toml::from_str(source).map_err(|e| format!("TOML error: {e}"))?;
        let vehicle = parsed
            .get("mission")
            .and_then(|m| m.get("vehicle_id"))
            .and_then(|v| v.as_str())
            .ok_or_else(|| "Missing [mission].vehicle_id".to_string())?;
        let pro = parsed
            .get("maneuver")
            .and_then(|m| m.get("staged"))
            .and_then(|s| s.get("delta_v_prograde_ms"))
            .and_then(|v| v.as_float())
            .unwrap_or(0.0);
        let nrm = parsed
            .get("maneuver")
            .and_then(|m| m.get("staged"))
            .and_then(|s| s.get("delta_v_normal_ms"))
            .and_then(|v| v.as_float())
            .unwrap_or(0.0);
        let rad = parsed
            .get("maneuver")
            .and_then(|m| m.get("staged"))
            .and_then(|s| s.get("delta_v_radial_ms"))
            .and_then(|v| v.as_float())
            .unwrap_or(0.0);
        let mag = (pro * pro + nrm * nrm + rad * rad).sqrt();
        Ok(format!(
            "TOML schema valid for {vehicle} · |Δv| = {mag:.2} m/s"
        ))
    }

    /// Generates a genuine unified Git diff comparing baseline coast vs the staged Delta-V burn
    /// using [`similar::TextDiff`].
    pub fn build_flight_diff_patch(&self) -> String {
        let stage = self
            .burn_stages
            .get(self.selected_burn_idx)
            .unwrap_or(&self.burn_stages[0]);
        let sat = self
            .satellites
            .iter()
            .find(|s| s.id == stage.satellite_id)
            .unwrap_or(&self.satellites[0]);
        let new_inc = f64::from(sat.inclination_deg) + (stage.normal_ms / 3400.0).to_degrees();
        let new_alt = f64::from(sat.altitude_km) + stage.prograde_ms * 1.45;
        let band = if self.rf_ka_band {
            "Ka-Band 32.0 GHz"
        } else {
            "X-Band 8.42 GHz"
        };

        let baseline = format!(
            "[mission]\n\
             vehicle_id = \"{sat_id}\"\n\
             sector = \"{sector}\"\n\
             target_beacon = \"OLY-NORTH-RIM\"\n\
             carrier_band = \"{band}\"\n\n\
             [orbit.ephemeris]\n\
             altitude_km = {old_alt:.1}\n\
             inclination_deg = {old_inc:.2}\n\
             doppler_compensation = true\n\n\
             [maneuver.burn]\n\
             stage = \"{stage_id}\"\n\
             delta_v_prograde_ms = 0.00\n\
             delta_v_normal_ms = 0.00\n\
             delta_v_radial_ms = 0.00\n\n\
             [safety]\n\
             status = \"BASELINE_COAST\"\n\
             min_propellant_reserve_pct = 25.0\n",
            sat_id = sat.id,
            sector = self.active_sector.code(),
            old_alt = f64::from(sat.altitude_km),
            old_inc = sat.inclination_deg,
            stage_id = stage.id,
        );
        let proposed = format!(
            "[mission]\n\
             vehicle_id = \"{sat_id}\"\n\
             sector = \"{sector}\"\n\
             target_beacon = \"{beacon}\"\n\
             carrier_band = \"{band}\"\n\n\
             [orbit.ephemeris]\n\
             altitude_km = {new_alt:.1}\n\
             inclination_deg = {new_inc:.2}\n\
             doppler_compensation = true\n\n\
             [maneuver.burn]\n\
             stage = \"{stage_id}\"\n\
             delta_v_prograde_ms = {pro:.2}\n\
             delta_v_normal_ms = {nrm:.2}\n\
             delta_v_radial_ms = {rad:.2}\n\
             ignition_met = \"{epoch}\"\n\
             verified_interlocks = true\n\n\
             [safety]\n\
             status = \"STAGED_FOR_UPLINK\"\n\
             min_propellant_reserve_pct = 25.0\n",
            sat_id = sat.id,
            sector = self.active_sector.code(),
            beacon = self.selected_beacon_id,
            stage_id = stage.id,
            pro = stage.prograde_ms,
            nrm = stage.normal_ms,
            rad = stage.radial_ms,
            epoch = stage.epoch_met,
        );

        let id = stage.id.to_lowercase();
        let diff = similar::TextDiff::from_lines(&baseline, &proposed);
        let unified = diff
            .unified_diff()
            .context_radius(4)
            .header(
                &format!("a/flight/maneuver_{id}.toml"),
                &format!("b/flight/maneuver_{id}.toml"),
            )
            .to_string();
        format!("diff --git a/flight/maneuver_{id}.toml b/flight/maneuver_{id}.toml\n{unified}")
    }

    fn push_comms(&mut self, role: CommsRole, timestamp: String, body: String) {
        let next_id = self.comms.last().map_or(1, |m| m.id + 1);
        self.comms.push(CommsMessage {
            id: next_id,
            role,
            timestamp,
            body,
        });
        if self.comms.len() > 16 {
            self.comms.remove(0);
        }
    }

    pub fn met_string(&self) -> String {
        let secs = self.mission_seconds.max(0.0) as u64;
        let h = secs / 3600;
        let m = (secs % 3600) / 60;
        let s = secs % 60;
        format!("T+{h:02}:{m:02}:{s:02}")
    }

    pub fn pass_progress(&self) -> f32 {
        ((self.mission_seconds as f32) * 0.032) % 1.0
    }
}

fn seed_beacons() -> Vec<Beacon> {
    vec![
        // OLYMPUS-1 — Volcanic Caldera (7 beacons)
        Beacon {
            id: "OLY-SUMMIT-01".into(),
            name: "Olympus Summit Relay".into(),
            sector: SectorId::Olympus1,
            world_x: 0.06,
            world_z: -0.04,
            coords: "18.65°N 133.80°W".into(),
            altitude_m: 21_287,
            signal_dbm: -58,
            battery_pct: 96,
            link_margin_db: 19.4,
            latency_ms: 34,
            thermal_c: -22,
            azimuth_deg: 342,
            status: BeaconStatus::Nominal,
            history: vec![76, 80, 84, 82, 88, 91, 89, 93, 95, 92, 96, 94],
        },
        Beacon {
            id: "OLY-NORTH-RIM".into(),
            name: "Olympus North Rim".into(),
            sector: SectorId::Olympus1,
            world_x: -0.18,
            world_z: -0.34,
            coords: "18.88°N 133.74°W".into(),
            altitude_m: 20_410,
            signal_dbm: -62,
            battery_pct: 91,
            link_margin_db: 16.8,
            latency_ms: 39,
            thermal_c: -29,
            azimuth_deg: 14,
            status: BeaconStatus::Nominal,
            history: vec![68, 72, 74, 79, 82, 80, 85, 84, 86, 88, 87, 90],
        },
        Beacon {
            id: "OLY-EAST-VENT".into(),
            name: "Olympus East Thermal".into(),
            sector: SectorId::Olympus1,
            world_x: 0.42,
            world_z: 0.14,
            coords: "18.59°N 133.38°W".into(),
            altitude_m: 15_840,
            signal_dbm: -74,
            battery_pct: 64,
            link_margin_db: 9.2,
            latency_ms: 61,
            thermal_c: 48,
            azimuth_deg: 98,
            status: BeaconStatus::Degraded,
            history: vec![78, 74, 69, 64, 66, 61, 58, 62, 57, 54, 59, 56],
        },
        Beacon {
            id: "OLY-WEST-SCARP".into(),
            name: "Olympus Basal Scarp".into(),
            sector: SectorId::Olympus1,
            world_x: -0.58,
            world_z: 0.22,
            coords: "18.54°N 134.26°W".into(),
            altitude_m: 8_420,
            signal_dbm: -86,
            battery_pct: 29,
            link_margin_db: 3.6,
            latency_ms: 112,
            thermal_c: -44,
            azimuth_deg: 256,
            status: BeaconStatus::Alert,
            history: vec![62, 55, 49, 44, 41, 38, 35, 39, 32, 29, 31, 28],
        },
        Beacon {
            id: "OLY-SOUTH-TUBE".into(),
            name: "Olympus Lava Tube".into(),
            sector: SectorId::Olympus1,
            world_x: 0.12,
            world_z: 0.54,
            coords: "18.29°N 133.84°W".into(),
            altitude_m: 13_910,
            signal_dbm: -65,
            battery_pct: 87,
            link_margin_db: 14.5,
            latency_ms: 44,
            thermal_c: -11,
            azimuth_deg: 184,
            status: BeaconStatus::Nominal,
            history: vec![70, 72, 75, 73, 76, 79, 81, 80, 82, 83, 81, 84],
        },
        Beacon {
            id: "OLY-CALDERA-B".into(),
            name: "Olympus Seismometer".into(),
            sector: SectorId::Olympus1,
            world_x: -0.14,
            world_z: 0.14,
            coords: "18.67°N 133.92°W".into(),
            altitude_m: 17_920,
            signal_dbm: -68,
            battery_pct: 82,
            link_margin_db: 13.1,
            latency_ms: 48,
            thermal_c: -16,
            azimuth_deg: 215,
            status: BeaconStatus::Nominal,
            history: vec![66, 69, 71, 74, 72, 75, 77, 74, 78, 80, 79, 81],
        },
        Beacon {
            id: "OLY-UPLINK-09".into(),
            name: "Olympus Ka-Band Mast".into(),
            sector: SectorId::Olympus1,
            world_x: 0.34,
            world_z: -0.44,
            coords: "18.94°N 133.51°W".into(),
            altitude_m: 19_450,
            signal_dbm: -60,
            battery_pct: 93,
            link_margin_db: 18.1,
            latency_ms: 36,
            thermal_c: -24,
            azimuth_deg: 46,
            status: BeaconStatus::Nominal,
            history: vec![82, 84, 86, 85, 89, 88, 90, 91, 89, 92, 93, 92],
        },
        // ARCADIA-7 — Alpine Twin Canyon (6 beacons)
        Beacon {
            id: "ARC-RIDGE-A".into(),
            name: "Arcadia North Crest".into(),
            sector: SectorId::Arcadia7,
            world_x: -0.32,
            world_z: -0.26,
            coords: "46.84°N 172.30°W".into(),
            altitude_m: 6_840,
            signal_dbm: -59,
            battery_pct: 95,
            link_margin_db: 18.9,
            latency_ms: 35,
            thermal_c: -38,
            azimuth_deg: 318,
            status: BeaconStatus::Nominal,
            history: vec![79, 83, 85, 88, 86, 90, 92, 91, 93, 94, 92, 95],
        },
        Beacon {
            id: "ARC-GLACIER-02".into(),
            name: "Arcadia Ice Shelf".into(),
            sector: SectorId::Arcadia7,
            world_x: 0.38,
            world_z: -0.18,
            coords: "46.79°N 171.92°W".into(),
            altitude_m: 5_490,
            signal_dbm: -64,
            battery_pct: 84,
            link_margin_db: 15.2,
            latency_ms: 42,
            thermal_c: -46,
            azimuth_deg: 64,
            status: BeaconStatus::Nominal,
            history: vec![72, 74, 76, 75, 79, 82, 80, 83, 81, 84, 85, 86],
        },
        Beacon {
            id: "ARC-GORGE-LOW".into(),
            name: "Arcadia Canyon Floor".into(),
            sector: SectorId::Arcadia7,
            world_x: 0.02,
            world_z: 0.12,
            coords: "46.68°N 172.12°W".into(),
            altitude_m: 1_920,
            signal_dbm: -79,
            battery_pct: 58,
            link_margin_db: 7.4,
            latency_ms: 74,
            thermal_c: -31,
            azimuth_deg: 172,
            status: BeaconStatus::Degraded,
            history: vec![64, 60, 58, 55, 57, 52, 50, 54, 49, 47, 51, 48],
        },
        Beacon {
            id: "ARC-PEAK-EAST".into(),
            name: "Arcadia East Spire".into(),
            sector: SectorId::Arcadia7,
            world_x: 0.46,
            world_z: 0.36,
            coords: "46.51°N 171.81°W".into(),
            altitude_m: 6_210,
            signal_dbm: -61,
            battery_pct: 90,
            link_margin_db: 17.3,
            latency_ms: 38,
            thermal_c: -41,
            azimuth_deg: 128,
            status: BeaconStatus::Nominal,
            history: vec![80, 81, 83, 82, 86, 87, 85, 88, 90, 89, 91, 90],
        },
        Beacon {
            id: "ARC-CORE-05".into(),
            name: "Arcadia Sub-Glacial".into(),
            sector: SectorId::Arcadia7,
            world_x: -0.44,
            world_z: 0.32,
            coords: "46.55°N 172.41°W".into(),
            altitude_m: 4_810,
            signal_dbm: -88,
            battery_pct: 24,
            link_margin_db: 2.9,
            latency_ms: 124,
            thermal_c: -52,
            azimuth_deg: 234,
            status: BeaconStatus::Alert,
            history: vec![54, 48, 45, 42, 39, 36, 33, 30, 32, 27, 26, 25],
        },
        Beacon {
            id: "ARC-BASE-07".into(),
            name: "Arcadia Relay Hub".into(),
            sector: SectorId::Arcadia7,
            world_x: -0.06,
            world_z: -0.52,
            coords: "46.96°N 172.18°W".into(),
            altitude_m: 5_980,
            signal_dbm: -57,
            battery_pct: 97,
            link_margin_db: 20.1,
            latency_ms: 31,
            thermal_c: -34,
            azimuth_deg: 4,
            status: BeaconStatus::Nominal,
            history: vec![86, 88, 90, 91, 90, 93, 94, 93, 95, 96, 95, 97],
        },
        // VALLES-03 — Deep Rift Trench (6 beacons)
        Beacon {
            id: "VAL-MESA-TOP".into(),
            name: "Valles North Plateau".into(),
            sector: SectorId::Valles03,
            world_x: -0.26,
            world_z: -0.46,
            coords: "13.12°S 59.36°W".into(),
            altitude_m: 2_480,
            signal_dbm: -60,
            battery_pct: 94,
            link_margin_db: 18.2,
            latency_ms: 37,
            thermal_c: -14,
            azimuth_deg: 332,
            status: BeaconStatus::Nominal,
            history: vec![80, 82, 85, 84, 87, 89, 88, 90, 92, 91, 93, 92],
        },
        Beacon {
            id: "VAL-CHASM-04".into(),
            name: "Valles Rift Floor".into(),
            sector: SectorId::Valles03,
            world_x: 0.04,
            world_z: 0.02,
            coords: "13.40°S 59.20°W".into(),
            altitude_m: -7_120,
            signal_dbm: -84,
            battery_pct: 36,
            link_margin_db: 4.1,
            latency_ms: 108,
            thermal_c: 12,
            azimuth_deg: 190,
            status: BeaconStatus::Alert,
            history: vec![58, 52, 47, 45, 40, 38, 36, 39, 34, 31, 33, 30],
        },
        Beacon {
            id: "VAL-SOUTH-WALL".into(),
            name: "Valles Escarpment".into(),
            sector: SectorId::Valles03,
            world_x: 0.28,
            world_z: 0.44,
            coords: "13.68°S 59.01°W".into(),
            altitude_m: 1_840,
            signal_dbm: -63,
            battery_pct: 89,
            link_margin_db: 15.9,
            latency_ms: 41,
            thermal_c: -9,
            azimuth_deg: 148,
            status: BeaconStatus::Nominal,
            history: vec![75, 77, 79, 80, 82, 81, 84, 85, 83, 86, 87, 88],
        },
        Beacon {
            id: "VAL-TERRACE-W".into(),
            name: "Valles West Terrace".into(),
            sector: SectorId::Valles03,
            world_x: -0.52,
            world_z: 0.16,
            coords: "13.44°S 59.58°W".into(),
            altitude_m: -2_340,
            signal_dbm: -73,
            battery_pct: 68,
            link_margin_db: 9.8,
            latency_ms: 59,
            thermal_c: -4,
            azimuth_deg: 262,
            status: BeaconStatus::Degraded,
            history: vec![71, 68, 66, 63, 65, 61, 60, 62, 58, 57, 60, 59],
        },
        Beacon {
            id: "VAL-DUST-ARRAY".into(),
            name: "Valles Atmo Lidar".into(),
            sector: SectorId::Valles03,
            world_x: 0.48,
            world_z: -0.22,
            coords: "13.26°S 58.88°W".into(),
            altitude_m: 1_920,
            signal_dbm: -64,
            battery_pct: 86,
            link_margin_db: 14.9,
            latency_ms: 43,
            thermal_c: -12,
            azimuth_deg: 72,
            status: BeaconStatus::Nominal,
            history: vec![74, 76, 78, 77, 80, 82, 81, 83, 84, 82, 85, 86],
        },
        Beacon {
            id: "VAL-DEEP-LINK".into(),
            name: "Valles East Rim".into(),
            sector: SectorId::Valles03,
            world_x: -0.10,
            world_z: 0.54,
            coords: "13.74°S 59.26°W".into(),
            altitude_m: 2_190,
            signal_dbm: -61,
            battery_pct: 91,
            link_margin_db: 17.0,
            latency_ms: 38,
            thermal_c: -15,
            azimuth_deg: 198,
            status: BeaconStatus::Nominal,
            history: vec![79, 81, 83, 84, 85, 87, 86, 88, 89, 88, 90, 91],
        },
    ]
}

fn seed_satellites() -> Vec<Satellite> {
    vec![
        Satellite {
            id: "MRD-SAT-01".into(),
            role: "Ka-Band Relay".into(),
            inclination_deg: 51.6,
            altitude_km: 412,
            phase_offset: 0.45,
            speed_mult: 1.0,
            pass_start: 0.06,
            pass_end: 0.34,
            band: 0,
        },
        Satellite {
            id: "MRD-SAT-04".into(),
            role: "SAR Terrain Scan".into(),
            inclination_deg: 74.2,
            altitude_km: 538,
            phase_offset: 2.65,
            speed_mult: 0.78,
            pass_start: 0.38,
            pass_end: 0.68,
            band: 1,
        },
        Satellite {
            id: "MRD-SAT-09".into(),
            role: "Polar Telemetry".into(),
            inclination_deg: 97.4,
            altitude_km: 680,
            phase_offset: 4.55,
            speed_mult: 0.58,
            pass_start: 0.72,
            pass_end: 0.95,
            band: 2,
        },
    ]
}

fn seed_comms() -> Vec<CommsMessage> {
    vec![
        CommsMessage {
            id: 1,
            role: CommsRole::OrbitalNav,
            timestamp: "04:05:18".into(),
            body: "MRD-SAT-01 acquired AOS over OLYMPUS-1 · elevation 48.2°.".into(),
        },
        CommsMessage {
            id: 2,
            role: CommsRole::FlightAi,
            timestamp: "04:06:04".into(),
            body: "Thermal plume detected near OLY-EAST-VENT (+48°C). OLY-WEST-SCARP battery at 29%."
                .into(),
        },
        CommsMessage {
            id: 3,
            role: CommsRole::Commander,
            timestamp: "04:06:41".into(),
            body: "Hold high-gain lock on OLY-SUMMIT-01 for caldera sweep.".into(),
        },
    ]
}

fn seed_burn_stages() -> Vec<BurnStage> {
    vec![
        BurnStage {
            id: "BURN-01".into(),
            label: "Inclination Trim (+1.4°)".into(),
            satellite_id: "MRD-SAT-01".into(),
            epoch_met: "T+04:22:00".into(),
            prograde_ms: 4.20,
            normal_ms: 14.80,
            radial_ms: -0.60,
            verified: true,
        },
        BurnStage {
            id: "BURN-02".into(),
            label: "Apoapsis Raise (+28 km)".into(),
            satellite_id: "MRD-SAT-04".into(),
            epoch_met: "T+05:08:30".into(),
            prograde_ms: 18.40,
            normal_ms: 1.20,
            radial_ms: 0.45,
            verified: true,
        },
        BurnStage {
            id: "BURN-03".into(),
            label: "Polar Phasing Sync".into(),
            satellite_id: "MRD-SAT-09".into(),
            epoch_met: "T+06:14:15".into(),
            prograde_ms: -6.50,
            normal_ms: 8.90,
            radial_ms: 2.10,
            verified: false,
        },
    ]
}

fn seed_alerts() -> Vec<IncidentAlert> {
    vec![
        IncidentAlert {
            id: 101,
            code: "PWR-LOW-01".into(),
            beacon_id: "OLY-WEST-SCARP".into(),
            sector_code: "OLYMPUS-1".into(),
            severity: AlertSeverity::Critical,
            timestamp: "04:04:12".into(),
            title: "Battery reserve dropped below 30%".into(),
            detail: "Solar array occlusion along western basal scarp; switching beacon to 0.2 Hz low-duty pulse.".into(),
            acknowledged: false,
            escalated: true,
        },
        IncidentAlert {
            id: 102,
            code: "RF-FADE-04".into(),
            beacon_id: "ARC-CORE-05".into(),
            sector_code: "ARCADIA-7".into(),
            severity: AlertSeverity::Critical,
            timestamp: "04:05:01".into(),
            title: "Ka-band link margin degraded to 2.9 dB".into(),
            detail: "Sub-glacial ice attenuation spiking; recommend X-band fallback via MRD-SAT-09.".into(),
            acknowledged: false,
            escalated: false,
        },
        IncidentAlert {
            id: 103,
            code: "THM-VENT-02".into(),
            beacon_id: "OLY-EAST-VENT".into(),
            sector_code: "OLYMPUS-1".into(),
            severity: AlertSeverity::Warning,
            timestamp: "04:05:49".into(),
            title: "Thermal sensor excursion (+48°C)".into(),
            detail: "Fumarole outgassing elevated chassis temperature +14°C above baseline; thermal louver open.".into(),
            acknowledged: false,
            escalated: false,
        },
        IncidentAlert {
            id: 104,
            code: "NAV-RIFT-07".into(),
            beacon_id: "VAL-CHASM-04".into(),
            sector_code: "VALLES-03".into(),
            severity: AlertSeverity::Critical,
            timestamp: "04:06:15".into(),
            title: "Multipath canyon echo on rift floor".into(),
            detail: "Packet loss at 6.8% inside Coprates deep trench; awaiting zenith pass from MRD-SAT-04.".into(),
            acknowledged: false,
            escalated: false,
        },
        IncidentAlert {
            id: 105,
            code: "RF-SNR-09".into(),
            beacon_id: "ARC-GORGE-LOW".into(),
            sector_code: "ARCADIA-7".into(),
            severity: AlertSeverity::Warning,
            timestamp: "04:06:33".into(),
            title: "Elevated RTT latency (74 ms)".into(),
            detail: "Relay bounce through ARC-BASE-07 active while MRD-SAT-01 exits local horizon.".into(),
            acknowledged: true,
            escalated: false,
        },
        IncidentAlert {
            id: 106,
            code: "ORB-TRIM-11".into(),
            beacon_id: "OLY-SUMMIT-01".into(),
            sector_code: "OLYMPUS-1".into(),
            severity: AlertSeverity::Advisory,
            timestamp: "04:06:55".into(),
            title: "Scheduled BURN-01 window opens in 15 min".into(),
            detail: "All 6 flight interlocks nominal; awaiting final Flight Director confirmation.".into(),
            acknowledged: true,
            escalated: false,
        },
    ]
}

fn seed_audit_log() -> Vec<AuditLogEntry> {
    vec![
        AuditLogEntry {
            timestamp: "T+04:06:41".into(),
            actor: "CMDR".into(),
            summary: "Locked high-gain tracking on OLY-SUMMIT-01".into(),
        },
        AuditLogEntry {
            timestamp: "T+04:05:18".into(),
            actor: "ORBITAL-NAV".into(),
            summary: "MRD-SAT-01 AOS confirmed · Ka-band 32.0 GHz carrier locked".into(),
        },
        AuditLogEntry {
            timestamp: "T+04:04:12".into(),
            actor: "THERMAL-AI".into(),
            summary: "Opened radiator louvers on OLY-EAST-VENT (+48°C)".into(),
        },
    ]
}

// ---------------------------------------------------------------------------------------
// ViewModel Props & Action enums for ALL `#[hot_ui::hot_ui]` views & overlays.

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct TopBarProps {
    pub active_workspace: WorkspaceTab,
    pub active_sector: SectorId,
    pub active_preset: CameraPreset,
    pub active_theme: ThemePreset,
    pub met_clock: String,
    pub fps_label: String,
    pub active_sat_count: usize,
    pub playing: bool,
    pub unacked_alerts: usize,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum TopBarAction {
    SelectWorkspace(WorkspaceTab),
    SelectSector(SectorId),
    SelectCamera(CameraPreset),
    SelectTheme(ThemePreset),
    ToggleOrbit,
    OpenCommandPalette,
    ToggleAlertsDrawer,
    OpenManeuverModal,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct BeaconRowProps {
    pub id: String,
    pub name: String,
    pub altitude_label: String,
    pub signal_dbm: i32,
    pub signal_bars: u32,
    pub battery_pct: u32,
    pub status: BeaconStatus,
    pub selected: bool,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct SidebarProps {
    pub sector_code: String,
    pub sector_subtitle: String,
    pub sector_coords: String,
    pub total_beacons: usize,
    pub nominal_count: usize,
    pub alert_count: usize,
    pub layers: LayerFlags,
    pub beacons: Vec<BeaconRowProps>,
    pub search_query: String,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum SidebarAction {
    ToggleLayer(usize),
    SelectBeacon(String),
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct SubsystemTelemetry {
    pub code: String,
    pub name: String,
    pub reading: String,
    pub detail: String,
    pub health_pct: u32,
    pub nominal: bool,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct InspectorProps {
    pub beacon_id: String,
    pub beacon_name: String,
    pub coords: String,
    pub altitude_label: String,
    pub signal_dbm: i32,
    pub battery_pct: u32,
    pub link_margin_label: String,
    pub latency_label: String,
    pub thermal_label: String,
    pub azimuth_label: String,
    pub status: BeaconStatus,
    pub history: Vec<u32>,
    pub orbit_synced: bool,
    pub last_event_note: String,
    pub snr_label: String,
    pub packet_loss_label: String,
    pub fspl_label: String,
    pub eirp_label: String,
    pub doppler_label: String,
    pub cn0_label: String,
    pub eb_n0_label: String,
    pub throughput_label: String,
    pub subsystems: Vec<SubsystemTelemetry>,
    pub recent_events: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum InspectorAction {
    PingBeacon,
    LockCamera,
    SyncOrbit,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct CommsProps {
    pub sector_code: String,
    pub messages: Vec<CommsMessage>,
    pub uplink_ready: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum CommsAction {
    SendCommand,
    QuickOptimize,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct SatPassProps {
    pub id: String,
    pub role: String,
    pub altitude_label: String,
    pub inclination_label: String,
    pub pass_start: f32,
    pub pass_end: f32,
    pub band: u32,
    pub in_pass: bool,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct TimelineProps {
    pub playing: bool,
    pub progress: f32,
    pub met_clock: String,
    pub sector_code: String,
    pub yaw_deg: i32,
    pub pitch_deg: i32,
    pub satellites: Vec<SatPassProps>,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum TimelineAction {
    TogglePlay,
    ResetCamera,
    StepForward,
}

// --- Workspace 2: Telemetry Matrix ---

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct MatrixAnomalyItem {
    pub beacon_id: String,
    pub sector_code: String,
    pub summary: String,
    pub is_alert: bool,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct MatrixProps {
    pub filter: MatrixFilter,
    pub total_assets: usize,
    pub shown_assets: usize,
    pub nominal_pct: u32,
    pub avg_margin_label: String,
    pub alert_count: usize,
    pub degraded_count: usize,
    pub throughput_label: String,
    pub selected_beacon_id: String,
    pub selected_beacon_name: String,
    pub selected_sector: String,
    pub selected_signal_label: String,
    pub selected_snr_label: String,
    pub selected_loss_label: String,
    pub selected_margin_label: String,
    pub anomalies: Vec<MatrixAnomalyItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum MatrixAction {
    SetFilter(MatrixFilter),
    InspectIn3D(String),
    PingSelected,
    OpenAlerts,
}

// --- Workspace 3: Flight Plan & Diff ---

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct InterlockItem {
    pub label: String,
    pub detail: String,
    pub passed: bool,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct FlightPlanProps {
    pub stages: Vec<BurnStage>,
    pub selected_stage_idx: usize,
    pub diff_split_mode: bool,
    pub script_validated: bool,
    pub total_dv_label: String,
    pub propellant_kg_label: String,
    pub remaining_prop_pct: u32,
    pub delta_apo_label: String,
    pub delta_inc_label: String,
    pub burn_duration_label: String,
    pub within_envelope: bool,
    pub interlocks: Vec<InterlockItem>,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum FlightPlanAction {
    SelectStage(usize),
    ToggleDiffMode,
    ValidateScript,
    OpenManeuverModal,
    ResetScript,
}

// --- Workspace 4: Orbital RF Lab ---

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct PassRowProps {
    pub sat_id: String,
    pub band: u32,
    pub aos: String,
    pub tca: String,
    pub los: String,
    pub duration_label: String,
    pub max_el_label: String,
    pub margin_label: String,
    pub active_now: bool,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct RfLabProps {
    pub sector_code: String,
    pub selected_sat_idx: usize,
    pub sat_id: String,
    pub sat_role: String,
    pub ka_band: bool,
    pub semi_major_label: String,
    pub eccentricity_label: String,
    pub inclination_label: String,
    pub raan_label: String,
    pub arg_periapsis_label: String,
    pub mean_anomaly_label: String,
    pub sub_lat_label: String,
    pub sub_lon_label: String,
    pub speed_label: String,
    pub carrier_label: String,
    pub eirp_label: String,
    pub fspl_label: String,
    pub atmo_loss_label: String,
    pub rx_gain_label: String,
    pub rx_power_label: String,
    pub cn0_label: String,
    pub eb_n0_label: String,
    pub link_margin_label: String,
    pub throughput_label: String,
    pub doppler_label: String,
    pub look_az_label: String,
    pub look_el_label: String,
    pub slant_range_label: String,
    pub passes: Vec<PassRowProps>,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum RfLabAction {
    SelectSat(usize),
    SetKaBand(bool),
    ToggleOrbit,
    OpenManeuverModal,
}

// --- Workspace 5: Calibration & Settings ---

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct SettingsProps {
    pub active_theme: ThemePreset,
    pub theme_name: String,
    pub hot_generation: u64,
    pub hot_reload_ms_label: String,
    pub settings: StationSettings,
    pub theme_json_preview: String,
    pub last_saved_note: String,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum SettingsAction {
    SelectTheme(ThemePreset),
    ApplyCalibration,
    ExportThemeJson,
    ResetDefaults,
}

/// Uplink control deck (Settings workspace): one value per `gpui-kit` control on it.
#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotValue)]
pub struct ControlDeckProps {
    /// `Switch`
    pub uplink_armed: bool,
    /// Standalone `Radio`
    pub circular_polarization: bool,
    /// `RadioGroup` selection
    pub antenna_ix: usize,
    /// `Toggle`
    pub carrier_lock: bool,
    /// `ToggleGroup`, one flag per channel
    pub channels: Vec<bool>,
    /// `ButtonGroup` (multiple) selection
    pub bands: Vec<usize>,
    /// `TabBar` selection
    pub tab_ix: usize,
    /// Link margin shown by `Progress` / `ProgressCircle`, 0..=100
    pub link_margin_pct: u32,
}

impl Default for ControlDeckProps {
    fn default() -> Self {
        Self {
            uplink_armed: false,
            circular_polarization: false,
            antenna_ix: 0,
            carrier_lock: false,
            channels: vec![true, false, false],
            bands: vec![0],
            tab_ix: 0,
            link_margin_pct: 62,
        }
    }
}

/// What the control deck reports; each carries the payload its control hands its callback.
#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum ControlDeckAction {
    ArmUplink(bool),
    SetCircular(bool),
    SelectAntenna(usize),
    LockCarrier(bool),
    SetChannels(Vec<bool>),
    SetBands(Vec<usize>),
    SelectTab(usize),
    /// A downlink pass came in (its number in this window); the deck counts the passes itself.
    DownlinkReceived(usize),
}

impl ControlDeckProps {
    /// The one place the deck's state moves.
    pub fn apply(&mut self, action: &ControlDeckAction) {
        match action {
            ControlDeckAction::ArmUplink(on) => self.uplink_armed = *on,
            ControlDeckAction::SetCircular(on) => self.circular_polarization = *on,
            ControlDeckAction::SelectAntenna(ix) => self.antenna_ix = *ix,
            ControlDeckAction::LockCarrier(on) => self.carrier_lock = *on,
            ControlDeckAction::SetChannels(flags) => self.channels = flags.clone(),
            ControlDeckAction::SetBands(ixs) => self.bands = ixs.clone(),
            ControlDeckAction::SelectTab(ix) => self.tab_ix = *ix,
            ControlDeckAction::DownlinkReceived(_) => {}
        }
    }
}

// --- Overlays: Maneuver Modal & Alerts Drawer ---

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct ManeuverModalProps {
    pub sat_idx: usize,
    pub sat_id: String,
    pub total_dv_label: String,
    pub propellant_label: String,
    pub remaining_pct: u32,
    pub delta_apo_label: String,
    pub delta_peri_label: String,
    pub delta_inc_label: String,
    pub duration_label: String,
    pub within_envelope: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum ManeuverModalAction {
    SelectSat(usize),
    CommitBurn,
    Close,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct AlertsDrawerProps {
    pub filter: AlertFilter,
    pub total_count: usize,
    pub unacked_count: usize,
    pub critical_count: usize,
    pub alerts: Vec<IncidentAlert>,
    pub audit_log: Vec<AuditLogEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum AlertsDrawerAction {
    SetFilter(AlertFilter),
    Acknowledge(u32),
    Escalate(u32),
    FocusBeacon(String),
    AcknowledgeAll,
    Close,
}

// --- Workspace 6: Mission Ops & SQLite Telemetry Archive ---

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct PacketSummaryRow {
    pub seq_id: u32,
    pub apid_hex: String,
    pub ptype: String,
    pub subsystem: String,
    pub source_node: String,
    pub summary: String,
    pub crc_hex: String,
    pub selected: bool,
}

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct MissionOpsProps {
    pub active_preset: ArchiveQueryPreset,
    pub sql_text: String,
    pub row_count: usize,
    pub total_archived_rows: usize,
    pub query_exec_us: u64,
    pub selected_runbook_idx: usize,
    pub utc_clock_label: String,
    pub julian_date_label: String,
    pub packet_count: usize,
    pub packet_total: usize,
    pub regex_error: String,
    pub packets: Vec<PacketSummaryRow>,
    pub selected_packet_header: String,
    pub selected_packet_hex: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum MissionOpsAction {
    SelectQuery(ArchiveQueryPreset),
    SelectRunbook(usize),
    SelectPacket(usize),
    RefreshArchive,
}

// --- Workspace 7: Orbital Bus Simulator ---

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct BusSimProps {
    pub selected_sat_idx: usize,
    pub sat_id: String,
    pub orbit_count: u32,
    pub eclipse_pct_label: String,
    pub min_soc_label: String,
    pub peak_wheel_rpm_label: String,
    pub peak_temp_label: String,
    pub dsn_contact_label: String,
    pub bus_nominal: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum BusSimAction {
    SelectSat(usize),
    SetOrbitCount(u32),
    OpenManeuverModal,
}

// --- Workspace 8: Launch Readiness & DSN Terminal ---

#[derive(Clone, Debug, hot_ui::HotValue)]
pub struct LaunchControlProps {
    pub sector_code: String,
    pub command_count: usize,
    pub svg_export_status: String,
}

#[derive(Clone, Debug, PartialEq, Eq, hot_ui::HotAction)]
pub enum LaunchControlAction {
    SubmitTermCommand,
    QuickTermCommand(String),
    ExportSvgReport,
}
