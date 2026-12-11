//! Embedded Ground-Station DSN Telemetry Terminal powered by [`alacritty_terminal::Term`].
//! Feeds real ANSI-colored telemetry diagnostics through Alacritty's VT100/VTE state machine
//! and extracts styled cell lines for GPU rendering in Workspace 8 (`Launch & DSN Terminal`).

use alacritty_terminal::event::VoidListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::Config as TermConfig;
use alacritty_terminal::vte::ansi::{Color as AnsiColor, NamedColor, Processor};
use alacritty_terminal::Term;

use crate::archive::mission_utc;
use crate::model::{BeaconStatus, MissionState};
use crate::orbital::{self, KeplerElements};

#[derive(Clone, Copy)]
struct TermDims {
    cols: usize,
    lines: usize,
}

impl Dimensions for TermDims {
    fn total_lines(&self) -> usize {
        self.lines
    }
    fn screen_lines(&self) -> usize {
        self.lines
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

/// Semantic ANSI color tag extracted from `alacritty_terminal`'s cell grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TermTone {
    Default,
    Cyan,
    Green,
    Amber,
    Coral,
    Dim,
}

/// One rendered line extracted from the live `alacritty_terminal::Term` buffer.
#[derive(Clone, Debug)]
pub struct RenderedTermLine {
    pub text: String,
    pub tone: TermTone,
}

/// Pure-Rust VT100/ANSI telemetry terminal emulator backed by `alacritty_terminal::Term`.
pub struct DsnTerminal {
    term: Term<VoidListener>,
    processor: Processor,
    history: Vec<String>,
}

impl DsnTerminal {
    pub fn new(state: &MissionState) -> Self {
        let dims = TermDims {
            cols: 96,
            lines: 22,
        };
        let term = Term::new(TermConfig::default(), &dims, VoidListener);
        let mut this = Self {
            term,
            processor: Processor::new(),
            history: Vec::new(),
        };
        this.boot_banner(state);
        this
    }

    fn write_ansi(&mut self, s: &str) {
        self.processor.advance(&mut self.term, s.as_bytes());
    }

    fn boot_banner(&mut self, state: &MissionState) {
        let utc = mission_utc(state.mission_seconds).format("%Y-%m-%d %H:%M:%SZ");
        self.write_ansi("\x1b[36mMERIDIAN-DSN v4.2 // DEEP SPACE NETWORK TELEMETRY SHELL\x1b[0m\r\n");
        self.write_ansi(&format!(
            "\x1b[90mEpoch: {utc} · Active Sector: {} · Active Relay: {}\x1b[0m\r\n",
            state.active_sector.code(),
            state.selected_satellite().id
        ));
        self.write_ansi("\x1b[32m[OK]\x1b[0m Ka-Band 32.00 GHz carrier locked · AES-256-GCM authenticated\r\n");
        self.write_ansi("\x1b[32m[OK]\x1b[0m SQLite archive mounted · CCSDS 133.0-B-2 CRC-16 verifier online\r\n");
        self.write_ansi("\x1b[90mType 'help', 'status', 'ephemeris', 'beacons', 'alerts', or 'clear'.\x1b[0m\r\n");
    }

    /// Executes an aerospace operator shell command through the real VT100 emulator.
    pub fn execute(&mut self, raw_cmd: &str, state: &MissionState) {
        let cmd = raw_cmd.trim();
        if cmd.is_empty() {
            return;
        }
        self.history.push(cmd.to_string());
        self.write_ansi(&format!("\x1b[36mdsn@{}>\x1b[0m {cmd}\r\n", state.active_sector.code().to_lowercase()));

        let lower = cmd.to_lowercase();
        let mut parts = lower.split_whitespace();
        match parts.next().unwrap_or("") {
            "help" => {
                self.write_ansi("  status      - Constellation health & active beacon summary\r\n");
                self.write_ansi("  ephemeris   - Live Keplerian elements & look angles for 3 sats\r\n");
                self.write_ansi("  beacons     - Dump active sector RF margin & power telemetry\r\n");
                self.write_ansi("  alerts      - Show active unacknowledged mission incidents\r\n");
                self.write_ansi("  clear       - Clear terminal screen buffer\r\n");
            }
            "clear" => {
                self.write_ansi("\x1b[2J\x1b[H");
                self.boot_banner(state);
            }
            "status" => {
                let nom = state
                    .beacons
                    .iter()
                    .filter(|b| b.status == BeaconStatus::Nominal)
                    .count();
                let b = state.selected_beacon();
                self.write_ansi(&format!(
                    "\x1b[32mCONSTELLATION\x1b[0m {nom}/{} beacons nominal · {} sats · MET {}\r\n",
                    state.beacons.len(),
                    state.satellites.len(),
                    state.met_string()
                ));
                self.write_ansi(&format!(
                    "ACTIVE NODE   {} ({}) · {} dBm · {:.1} dB margin · {}% PWR · {:+}C\r\n",
                    b.id, b.name, b.signal_dbm, b.link_margin_db, b.battery_pct, b.thermal_c
                ));
            }
            "ephemeris" => {
                for sat in &state.satellites {
                    let el = KeplerElements::for_satellite(sat);
                    let st = orbital::propagate(el, state.mission_seconds * 12.0);
                    self.write_ansi(&format!(
                        "\x1b[36m{}\x1b[0m a={:.0}km i={:.1}deg lat={:+.1} lon={:+.1} v={:.2}km/s\r\n",
                        sat.id, el.semi_major_axis_km, el.inclination_deg, st.lat_deg, st.lon_deg, st.speed_kms
                    ));
                }
            }
            "beacons" => {
                for b in state.sector_beacons() {
                    let color = match b.status {
                        BeaconStatus::Nominal => "\x1b[32m",
                        BeaconStatus::Degraded => "\x1b[33m",
                        BeaconStatus::Alert => "\x1b[31m",
                    };
                    self.write_ansi(&format!(
                        "{color}{:<14}\x1b[0m {:>4} dBm | {:>4.1} dB | {:>3}% PWR | {:>+3}C | {}\r\n",
                        b.id,
                        b.signal_dbm,
                        b.link_margin_db,
                        b.battery_pct,
                        b.thermal_c,
                        b.status.label()
                    ));
                }
            }
            "alerts" => {
                for a in state.alerts.iter().take(5) {
                    let col = if a.acknowledged { "\x1b[90m" } else { "\x1b[31m" };
                    self.write_ansi(&format!(
                        "{col}[{}] {} ({}) - {}\x1b[0m\r\n",
                        a.code, a.beacon_id, a.timestamp, a.title
                    ));
                }
            }
            other => {
                self.write_ansi(&format!(
                    "\x1b[33m[QUEUED]\x1b[0m Forwarded uplink directive '{other}' to {}\r\n",
                    state.selected_satellite().id
                ));
            }
        }
    }

    /// Reads the live 22-row VT100 screen grid from `alacritty_terminal::Term`.
    pub fn snapshot_lines(&self) -> Vec<RenderedTermLine> {
        let grid = self.term.grid();
        let mut out = Vec::with_capacity(22);
        for row in 0..22i32 {
            let line = &grid[Line(row)];
            let mut text = String::with_capacity(96);
            let mut tone = TermTone::Default;
            for col in 0..96usize {
                let cell = &line[Column(col)];
                if tone == TermTone::Default && cell.c != ' ' {
                    tone = map_ansi_color(cell.fg);
                }
                text.push(cell.c);
            }
            let trimmed = text.trim_end().to_string();
            if !trimmed.is_empty() {
                out.push(RenderedTermLine {
                    text: trimmed,
                    tone,
                });
            }
        }
        out
    }

    pub fn command_count(&self) -> usize {
        self.history.len()
    }
}

fn map_ansi_color(c: AnsiColor) -> TermTone {
    match c {
        AnsiColor::Named(NamedColor::Cyan | NamedColor::BrightCyan) => TermTone::Cyan,
        AnsiColor::Named(NamedColor::Green | NamedColor::BrightGreen) => TermTone::Green,
        AnsiColor::Named(NamedColor::Yellow | NamedColor::BrightYellow) => TermTone::Amber,
        AnsiColor::Named(NamedColor::Red | NamedColor::BrightRed) => TermTone::Coral,
        AnsiColor::Named(NamedColor::BrightBlack) => TermTone::Dim,
        _ => TermTone::Default,
    }
}
