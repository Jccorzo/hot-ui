//! Real in-memory SQLite Mission Telemetry Archive powered by [`rusqlite`] (bundled SQLite).
//! Stores beacon telemetry snapshots, orbital satellite ephemeris, incident alerts, and operator
//! audit records, and serves 5 live analytical SQL presets into Workspace 6 (`Mission Ops`).

use std::time::Instant;

use chrono::{DateTime, Duration, TimeZone, Utc};
use rusqlite::{Connection, params};
use thiserror::Error;

use crate::model::{AlertSeverity, BeaconStatus, MissionState};
use crate::orbital;

/// Typed errors emitted by the SQLite Mission Telemetry Archive.
#[derive(Debug, Error)]
pub enum ArchiveError {
    #[error("SQLite database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
}

/// Five live analytical SQL query presets for the Mission Ops Archive Studio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, hot_ui::HotValue)]
pub enum ArchiveQueryPreset {
    DegradedAlerts,
    SectorRollup,
    ThermalHotspots,
    OrbitalFleet,
    IncidentAudit,
}

impl ArchiveQueryPreset {
    pub const ALL: [ArchiveQueryPreset; 5] = [
        ArchiveQueryPreset::DegradedAlerts,
        ArchiveQueryPreset::SectorRollup,
        ArchiveQueryPreset::ThermalHotspots,
        ArchiveQueryPreset::OrbitalFleet,
        ArchiveQueryPreset::IncidentAudit,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ArchiveQueryPreset::DegradedAlerts => "Degraded & Alert",
            ArchiveQueryPreset::SectorRollup => "Sector Rollup",
            ArchiveQueryPreset::ThermalHotspots => "Thermal Hotspots",
            ArchiveQueryPreset::OrbitalFleet => "Orbital Fleet",
            ArchiveQueryPreset::IncidentAudit => "Audit Timeline",
        }
    }

    pub fn sql(self) -> &'static str {
        match self {
            ArchiveQueryPreset::DegradedAlerts => {
                "SELECT callsign, sector, signal_dbm || ' dBm' AS carrier, \
                 printf('%.1f dB', link_margin_db) AS margin, battery_pct || '%' AS power, \
                 printf('%+d C', thermal_c) AS thermal, status \
                 FROM beacons WHERE status != 'NOMINAL' ORDER BY link_margin_db ASC"
            }
            ArchiveQueryPreset::SectorRollup => {
                "SELECT sector, COUNT(*) AS nodes, \
                 printf('%.1f dBm', AVG(signal_dbm)) AS avg_rssi, \
                 printf('%.1f dB', AVG(link_margin_db)) AS avg_margin, \
                 MIN(battery_pct) || '%' AS min_pwr, \
                 MAX(thermal_c) || ' C' AS peak_temp, \
                 SUM(CASE WHEN status = 'NOMINAL' THEN 1 ELSE 0 END) || '/' || COUNT(*) AS nominal \
                 FROM beacons GROUP BY sector ORDER BY avg_margin DESC"
            }
            ArchiveQueryPreset::ThermalHotspots => {
                "SELECT callsign, sector, printf('%+d C', thermal_c) AS deck_temp, \
                 altitude_m || ' m' AS elevation, signal_dbm || ' dBm' AS carrier, \
                 printf('%.2f%%', packet_loss_pct) AS pkt_loss, status \
                 FROM beacons ORDER BY thermal_c DESC LIMIT 12"
            }
            ArchiveQueryPreset::OrbitalFleet => {
                "SELECT sat_id, role, altitude_km || ' km' AS altitude, \
                 printf('%.1f deg', inclination_deg) AS inclination, band_label, \
                 pass_window, epoch_utc \
                 FROM satellites ORDER BY altitude_km ASC"
            }
            ArchiveQueryPreset::IncidentAudit => {
                "SELECT met_clock, actor, severity, target, summary \
                 FROM audit_timeline ORDER BY seq DESC LIMIT 16"
            }
        }
    }
}

/// Tabular SQL query output rendered in the Mission Ops Archive `DataTable`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct QueryResultTable {
    pub preset_label: String,
    pub sql: String,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub exec_us: u64,
    pub total_archived_rows: usize,
}

/// Live SQLite telemetry archive connection owned by `MeridianApp`.
pub struct TelemetryArchive {
    conn: Connection,
    total_rows: usize,
}

impl TelemetryArchive {
    /// Opens a fresh in-memory SQLite database, creates the schema, and ingests `state`.
    pub fn open_and_seed(state: &MissionState) -> Result<Self, ArchiveError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "CREATE TABLE beacons (
                callsign        TEXT PRIMARY KEY,
                name            TEXT NOT NULL,
                sector          TEXT NOT NULL,
                coords          TEXT NOT NULL,
                altitude_m      INTEGER NOT NULL,
                signal_dbm      INTEGER NOT NULL,
                snr_db          REAL NOT NULL,
                link_margin_db  REAL NOT NULL,
                latency_ms      INTEGER NOT NULL,
                battery_pct     INTEGER NOT NULL,
                thermal_c       INTEGER NOT NULL,
                packet_loss_pct REAL NOT NULL,
                status          TEXT NOT NULL
            );
            CREATE TABLE satellites (
                sat_id          TEXT PRIMARY KEY,
                role            TEXT NOT NULL,
                altitude_km     INTEGER NOT NULL,
                inclination_deg REAL NOT NULL,
                band_label      TEXT NOT NULL,
                pass_window     TEXT NOT NULL,
                epoch_utc       TEXT NOT NULL
            );
            CREATE TABLE audit_timeline (
                seq             INTEGER PRIMARY KEY AUTOINCREMENT,
                met_clock       TEXT NOT NULL,
                actor           TEXT NOT NULL,
                severity        TEXT NOT NULL,
                target          TEXT NOT NULL,
                summary         TEXT NOT NULL
            );",
        )?;
        let mut archive = Self {
            conn,
            total_rows: 0,
        };
        archive.sync_from_mission(state)?;
        Ok(archive)
    }

    /// Re-synchronizes SQLite tables from the live [`MissionState`].
    pub fn sync_from_mission(&mut self, state: &MissionState) -> Result<(), ArchiveError> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM beacons", [])?;
        tx.execute("DELETE FROM satellites", [])?;
        tx.execute("DELETE FROM audit_timeline", [])?;

        let mut count = 0usize;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO beacons (
                    callsign, name, sector, coords, altitude_m, signal_dbm,
                    snr_db, link_margin_db, latency_ms, battery_pct, thermal_c,
                    packet_loss_pct, status
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            )?;
            for b in &state.beacons {
                let (snr, loss) = orbital::beacon_snr_and_loss(b);
                let status = match b.status {
                    BeaconStatus::Nominal => "NOMINAL",
                    BeaconStatus::Degraded => "DEGRADED",
                    BeaconStatus::Alert => "ALERT",
                };
                stmt.execute(params![
                    b.id,
                    b.name,
                    b.sector.code(),
                    b.coords,
                    b.altitude_m,
                    b.signal_dbm,
                    f64::from(snr),
                    f64::from(b.link_margin_db),
                    b.latency_ms,
                    b.battery_pct,
                    b.thermal_c,
                    f64::from(loss),
                    status,
                ])?;
                count += 1;
            }
        }

        let epoch = mission_utc(state.mission_seconds);
        let epoch_label = epoch.format("%Y-%m-%d %H:%M:%SZ").to_string();
        {
            let mut stmt = tx.prepare(
                "INSERT INTO satellites (
                    sat_id, role, altitude_km, inclination_deg, band_label, pass_window, epoch_utc
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for sat in &state.satellites {
                let band_label = match sat.band {
                    0 => "Ka 32.0 GHz",
                    1 => "Ka 31.8 GHz",
                    _ => "X 8.42 GHz",
                };
                let pass_window = format!(
                    "{:02}%..{:02}%",
                    (sat.pass_start * 100.0).round() as u32,
                    (sat.pass_end * 100.0).round() as u32
                );
                stmt.execute(params![
                    sat.id,
                    sat.role,
                    sat.altitude_km,
                    f64::from(sat.inclination_deg),
                    band_label,
                    pass_window,
                    epoch_label,
                ])?;
                count += 1;
            }
        }

        {
            let mut stmt = tx.prepare(
                "INSERT INTO audit_timeline (met_clock, actor, severity, target, summary)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
            )?;
            for alert in &state.alerts {
                let sev = match alert.severity {
                    AlertSeverity::Critical => "CRITICAL",
                    AlertSeverity::Warning => "WARNING",
                    AlertSeverity::Advisory => "ADVISORY",
                };
                stmt.execute(params![
                    alert.timestamp,
                    "TELEM-MON",
                    sev,
                    alert.beacon_id,
                    format!("{}: {}", alert.code, alert.title),
                ])?;
                count += 1;
            }
            for entry in &state.audit_log {
                stmt.execute(params![
                    entry.timestamp,
                    entry.actor,
                    "AUDIT",
                    state.active_sector.code(),
                    entry.summary,
                ])?;
                count += 1;
            }
        }

        tx.commit()?;
        self.total_rows = count;
        Ok(())
    }

    /// Executes one of the 5 live aerospace SQL query presets and returns formatted columns/rows.
    pub fn run_preset(&self, preset: ArchiveQueryPreset) -> Result<QueryResultTable, ArchiveError> {
        let t0 = Instant::now();
        let sql = preset.sql();
        let mut stmt = self.conn.prepare(sql)?;
        let col_count = stmt.column_count();
        let columns: Vec<String> = (0..col_count)
            .map(|i| stmt.column_name(i).unwrap_or("COL").to_uppercase())
            .collect();

        let mut rows_out = Vec::new();
        let mut qrows = stmt.query([])?;
        while let Some(row) = qrows.next()? {
            let mut cells = Vec::with_capacity(col_count);
            for i in 0..col_count {
                let val = match row.get_ref(i)? {
                    rusqlite::types::ValueRef::Null => "NULL".to_string(),
                    rusqlite::types::ValueRef::Integer(n) => n.to_string(),
                    rusqlite::types::ValueRef::Real(f) => format!("{f:.2}"),
                    rusqlite::types::ValueRef::Text(bytes) => {
                        String::from_utf8_lossy(bytes).into_owned()
                    }
                    rusqlite::types::ValueRef::Blob(b) => format!("<{} bytes>", b.len()),
                };
                cells.push(val);
            }
            rows_out.push(cells);
        }

        Ok(QueryResultTable {
            preset_label: preset.label().to_string(),
            sql: sql.to_string(),
            columns,
            rows: rows_out,
            exec_us: t0.elapsed().as_micros() as u64,
            total_archived_rows: self.total_rows,
        })
    }

    pub fn total_rows(&self) -> usize {
        self.total_rows
    }
}

/// Converts mission elapsed seconds into a deterministic UTC mission timestamp via [`chrono`].
pub fn mission_utc(mission_seconds: f64) -> DateTime<Utc> {
    let base = Utc
        .with_ymd_and_hms(2026, 12, 10, 14, 0, 0)
        .single()
        .unwrap_or_else(Utc::now);
    base + Duration::seconds(mission_seconds.round() as i64)
}
