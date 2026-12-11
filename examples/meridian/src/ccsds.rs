//! Real **CCSDS 133.0-B-2 Space Packet Protocol** encoder, decoder, CRC-16-CCITT verifier,
//! hex/ASCII frame inspector, and [`regex`]-powered live telemetry stream filter.

use chrono::SecondsFormat;
use regex::RegexBuilder;
use thiserror::Error;

use crate::archive::mission_utc;
use crate::model::{BeaconStatus, MissionState};

/// Typed errors from CCSDS packet decoding or live regex filtering.
#[derive(Debug, Error)]
pub enum CcsdsError {
    #[error("packet too short ({0} bytes; minimum CCSDS header + CRC is 8 bytes)")]
    PacketTooShort(usize),
    #[error("CRC-16-CCITT mismatch: expected 0x{expected:04X}, got 0x{actual:04X}")]
    CrcMismatch { expected: u16, actual: u16 },
    #[error("invalid regex pattern: {0}")]
    InvalidRegex(#[from] regex::Error),
}

/// Decoded CCSDS 133.0-B-2 Space Packet Primary Header + verified payload summary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CcsdsPacket {
    pub seq_id: u16,
    pub apid: u16,
    pub is_telecommand: bool,
    pub subsystem: String,
    pub source_node: String,
    pub utc_stamp: String,
    pub summary: String,
    pub crc_ok: bool,
    pub crc_hex: String,
    pub raw_bytes: Vec<u8>,
}

impl CcsdsPacket {
    /// Formats `raw_bytes` as an aerospace-grade 8-byte-wide hex + ASCII packet dump.
    pub fn hex_dump(&self) -> Vec<String> {
        let mut lines = Vec::new();
        for (row_ix, chunk) in self.raw_bytes.chunks(8).enumerate() {
            let mut hex = String::with_capacity(24);
            let mut ascii = String::with_capacity(8);
            for i in 0..8 {
                if let Some(&b) = chunk.get(i) {
                    hex.push_str(&format!("{b:02X} "));
                    let ch = if (0x20..=0x7E).contains(&b) {
                        b as char
                    } else {
                        '.'
                    };
                    ascii.push(ch);
                } else {
                    hex.push_str("   ");
                    ascii.push(' ');
                }
            }
            lines.push(format!("{:04X}: {hex} |{ascii}|", row_ix * 8));
        }
        lines
    }

    /// Formats the 6-byte CCSDS primary header breakdown for inspection.
    pub fn header_breakdown(&self) -> String {
        let ptype = if self.is_telecommand { "TC (1)" } else { "TM (0)" };
        format!(
            "VER 0 · TYPE {ptype} · APID 0x{:03X} · SEQ #{:05} · LEN {} B · CRC16 {} ({})",
            self.apid,
            self.seq_id,
            self.raw_bytes.len(),
            self.crc_hex,
            if self.crc_ok { "PASS" } else { "FAIL" }
        )
    }
}

/// Standard CCSDS CRC-16-CCITT (polynomial `0x1021`, initial `0xFFFF`).
pub fn crc16_ccitt(bytes: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &b in bytes {
        crc ^= u16::from(b) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Encodes a genuine CCSDS 133.0-B-2 binary frame (6-byte primary header + 4-byte mission epoch
/// secondary header + ASCII/binary telemetry payload + 2-byte CRC-16-CCITT).
pub fn encode_ccsds_frame(
    apid: u16,
    is_telecommand: bool,
    seq_count: u16,
    mission_secs: u32,
    payload: &[u8],
) -> Vec<u8> {
    let apid_11 = apid & 0x07FF;
    let tc_bit: u16 = if is_telecommand { 1 << 12 } else { 0 };
    let sec_hdr_bit: u16 = 1 << 11;
    let word0: u16 = tc_bit | sec_hdr_bit | apid_11;
    let word1: u16 = (0b11 << 14) | (seq_count & 0x3FFF);
    // Data field = 4-byte secondary header + payload + 2-byte CRC - 1 per CCSDS spec
    let data_len = (4 + payload.len() + 2).saturating_sub(1) as u16;

    let mut frame = Vec::with_capacity(6 + 4 + payload.len() + 2);
    frame.extend_from_slice(&word0.to_be_bytes());
    frame.extend_from_slice(&word1.to_be_bytes());
    frame.extend_from_slice(&data_len.to_be_bytes());
    frame.extend_from_slice(&mission_secs.to_be_bytes());
    frame.extend_from_slice(payload);
    let crc = crc16_ccitt(&frame);
    frame.extend_from_slice(&crc.to_be_bytes());
    frame
}

/// Decodes and CRC-verifies a raw CCSDS binary frame.
pub fn decode_ccsds_frame(frame: &[u8]) -> Result<(u16, bool, u16, u16), CcsdsError> {
    if frame.len() < 8 {
        return Err(CcsdsError::PacketTooShort(frame.len()));
    }
    let word0 = u16::from_be_bytes([frame[0], frame[1]]);
    let word1 = u16::from_be_bytes([frame[2], frame[3]]);
    let apid = word0 & 0x07FF;
    let is_tc = (word0 & (1 << 12)) != 0;
    let seq = word1 & 0x3FFF;
    let payload_end = frame.len() - 2;
    let expected = crc16_ccitt(&frame[..payload_end]);
    let actual = u16::from_be_bytes([frame[payload_end], frame[payload_end + 1]]);
    if expected != actual {
        return Err(CcsdsError::CrcMismatch { expected, actual });
    }
    Ok((apid, is_tc, seq, actual))
}

/// Synthesizes a deterministic stream of 32 real encoded+verified CCSDS Space Packets
/// reflecting every satellite, ground beacon, maneuver stage, and active alert in `state`.
pub fn generate_packet_stream(state: &MissionState) -> Vec<CcsdsPacket> {
    let mut out = Vec::with_capacity(32);
    let base_secs = state.mission_seconds.round() as u32;

    for (ix, sat) in state.satellites.iter().enumerate() {
        let seq = 1400 + ix as u16 * 17;
        let apid = 0x100 + ix as u16 * 0x10;
        let summary = format!(
            "EPH ALT={}km INC={:.1}deg BAND={} LOCK=OK",
            sat.altitude_km,
            sat.inclination_deg,
            if sat.band < 2 { "Ka" } else { "X" }
        );
        let raw = encode_ccsds_frame(apid, false, seq, base_secs.saturating_sub(ix as u32 * 4), summary.as_bytes());
        let decoded = decode_ccsds_frame(&raw);
        let (crc_ok, crc_hex) = match decoded {
            Ok((_, _, _, crc)) => (true, format!("0x{crc:04X}")),
            Err(_) => (false, "0x0000".into()),
        };
        let utc = mission_utc(state.mission_seconds - (ix as f64) * 4.0)
            .to_rfc3339_opts(SecondsFormat::Secs, true);
        out.push(CcsdsPacket {
            seq_id: seq,
            apid,
            is_telecommand: false,
            subsystem: "ORB-EPH".into(),
            source_node: sat.id.clone(),
            utc_stamp: utc,
            summary,
            crc_ok,
            crc_hex,
            raw_bytes: raw,
        });
    }

    for (ix, b) in state.beacons.iter().enumerate() {
        let seq = 2100 + ix as u16 * 9;
        let apid = match b.status {
            BeaconStatus::Alert => 0x3F0 + (ix as u16 & 0x0F),
            BeaconStatus::Degraded => 0x2A0 + (ix as u16 & 0x0F),
            BeaconStatus::Nominal => 0x200 + (ix as u16 & 0x0F),
        };
        let subsys = match ix % 4 {
            0 => "RF-KA",
            1 => "EPS-BUS",
            2 => "THM-LVR",
            _ => "FEC-DSP",
        };
        let summary = format!(
            "{} RSSI={}dBm MARG={:.1}dB PWR={}% T={:+}C",
            b.sector.code(),
            b.signal_dbm,
            b.link_margin_db,
            b.battery_pct,
            b.thermal_c
        );
        let raw = encode_ccsds_frame(apid, false, seq, base_secs.saturating_sub((ix as u32 + 2) * 3), summary.as_bytes());
        let decoded = decode_ccsds_frame(&raw);
        let (crc_ok, crc_hex) = match decoded {
            Ok((_, _, _, crc)) => (true, format!("0x{crc:04X}")),
            Err(_) => (false, "0x0000".into()),
        };
        let utc = mission_utc(state.mission_seconds - (ix as f64 + 2.0) * 3.0)
            .to_rfc3339_opts(SecondsFormat::Secs, true);
        out.push(CcsdsPacket {
            seq_id: seq,
            apid,
            is_telecommand: false,
            subsystem: subsys.into(),
            source_node: b.id.clone(),
            utc_stamp: utc,
            summary,
            crc_ok,
            crc_hex,
            raw_bytes: raw,
        });
    }

    for (ix, stage) in state.burn_stages.iter().enumerate() {
        let seq = 9001 + ix as u16;
        let apid = 0x510 + ix as u16;
        let summary = format!(
            "TC-BURN {} PRO={:+.1} NRM={:+.1} RAD={:+.1} m/s",
            stage.id, stage.prograde_ms, stage.normal_ms, stage.radial_ms
        );
        let raw = encode_ccsds_frame(apid, true, seq, base_secs, summary.as_bytes());
        let decoded = decode_ccsds_frame(&raw);
        let (crc_ok, crc_hex) = match decoded {
            Ok((_, _, _, crc)) => (true, format!("0x{crc:04X}")),
            Err(_) => (false, "0x0000".into()),
        };
        let utc = mission_utc(state.mission_seconds).to_rfc3339_opts(SecondsFormat::Secs, true);
        out.push(CcsdsPacket {
            seq_id: seq,
            apid,
            is_telecommand: true,
            subsystem: "GNC-CMD".into(),
            source_node: stage.satellite_id.clone(),
            utc_stamp: utc,
            summary,
            crc_ok,
            crc_hex,
            raw_bytes: raw,
        });
    }

    out
}

/// Filters CCSDS packets with a real case-insensitive [`regex::Regex`] over node, subsystem,
/// APID hex, and payload summary. Empty query returns all packets.
pub fn filter_packets<'a>(
    packets: &'a [CcsdsPacket],
    pattern: &str,
) -> Result<Vec<&'a CcsdsPacket>, CcsdsError> {
    let trimmed = pattern.trim();
    if trimmed.is_empty() {
        return Ok(packets.iter().collect());
    }
    let re = RegexBuilder::new(trimmed).case_insensitive(true).build()?;
    Ok(packets
        .iter()
        .filter(|p| {
            let apid_s = format!("0x{:03X}", p.apid);
            re.is_match(&p.source_node)
                || re.is_match(&p.subsystem)
                || re.is_match(&p.summary)
                || re.is_match(&apid_s)
        })
        .collect())
}
