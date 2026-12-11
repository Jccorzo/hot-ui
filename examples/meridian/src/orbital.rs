//! Pure-Rust Keplerian orbital mechanics, RF link-budget physics, FFT spectrum synthesis,
//! 24-hour pass prediction, and Delta-V maneuver simulation engine for Meridian Spatial OS.

use std::f64::consts::{PI, TAU};

use chrono::{DateTime, Utc};

use crate::model::{Beacon, Satellite, SectorId};

/// Computes Julian Date (JD) and Greenwich Mean Sidereal Time (degrees) from UTC using [`chrono`].
pub fn julian_and_gmst(utc: DateTime<Utc>) -> (f64, f64) {
    let unix_s = utc.timestamp() as f64 + f64::from(utc.timestamp_subsec_nanos()) * 1e-9;
    let jd = unix_s / 86_400.0 + 2_440_587.5;
    let t = (jd - 2_451_545.0) / 36_525.0;
    let gmst = (280.460_618_37
        + 360.985_647_366_29 * (jd - 2_451_545.0)
        + 0.000_387_933 * t * t
        - (t * t * t) / 38_710_000.0)
        .rem_euclid(360.0);
    (jd, gmst)
}

/// Planetary gravitational parameter μ (km^3 / s^2, Mars-scale orbital regime) & mean radius (km).
pub const PLANET_MU_KM3_S2: f64 = 42_828.37;
pub const PLANET_RADIUS_KM: f64 = 3_389.5;
pub const PLANET_ROTATION_RAD_S: f64 = TAU / 88_642.66;
pub const SPEED_OF_LIGHT_KM_S: f64 = 299_792.458;

/// Classical 6-parameter Keplerian orbital elements for one satellite.
#[derive(Clone, Copy, Debug)]
pub struct KeplerElements {
    /// Semi-major axis (km).
    pub semi_major_axis_km: f64,
    /// Orbital eccentricity (`0.0..1.0`).
    pub eccentricity: f64,
    /// Inclination (degrees).
    pub inclination_deg: f64,
    /// Right Ascension of Ascending Node Ω (degrees).
    pub raan_deg: f64,
    /// Argument of periapsis ω (degrees).
    pub arg_periapsis_deg: f64,
    /// Mean anomaly at epoch M0 (degrees).
    pub mean_anomaly_epoch_deg: f64,
    /// Nominal carrier frequency (GHz).
    pub carrier_ghz: f64,
    /// Transmit EIRP (dBW).
    pub tx_eirp_dbw: f64,
}

impl KeplerElements {
    /// Derives realistic Keplerian orbital elements from a seeded [`Satellite`].
    pub fn for_satellite(sat: &Satellite) -> Self {
        let alt = f64::from(sat.altitude_km);
        let a = PLANET_RADIUS_KM + alt;
        match sat.band {
            0 => Self {
                semi_major_axis_km: a,
                eccentricity: 0.0042,
                inclination_deg: f64::from(sat.inclination_deg),
                raan_deg: 28.4,
                arg_periapsis_deg: 74.2,
                mean_anomaly_epoch_deg: f64::from(sat.phase_offset).to_degrees().rem_euclid(360.0),
                carrier_ghz: 32.0,
                tx_eirp_dbw: 44.5,
            },
            1 => Self {
                semi_major_axis_km: a,
                eccentricity: 0.0118,
                inclination_deg: f64::from(sat.inclination_deg),
                raan_deg: 146.8,
                arg_periapsis_deg: 192.5,
                mean_anomaly_epoch_deg: f64::from(sat.phase_offset).to_degrees().rem_euclid(360.0),
                carrier_ghz: 31.8,
                tx_eirp_dbw: 46.2,
            },
            _ => Self {
                semi_major_axis_km: a,
                eccentricity: 0.0185,
                inclination_deg: f64::from(sat.inclination_deg),
                raan_deg: 268.1,
                arg_periapsis_deg: 310.0,
                mean_anomaly_epoch_deg: f64::from(sat.phase_offset).to_degrees().rem_euclid(360.0),
                carrier_ghz: 8.42,
                tx_eirp_dbw: 41.8,
            },
        }
    }

    /// Mean orbital motion `n` in rad/s.
    pub fn mean_motion_rad_s(&self) -> f64 {
        (PLANET_MU_KM3_S2 / self.semi_major_axis_km.powi(3)).sqrt()
    }

    /// Orbital period in seconds.
    pub fn period_sec(&self) -> f64 {
        TAU / self.mean_motion_rad_s()
    }

    /// Apoapsis altitude above mean planetary radius (km).
    pub fn apoapsis_km(&self) -> f64 {
        self.semi_major_axis_km * (1.0 + self.eccentricity) - PLANET_RADIUS_KM
    }

    /// Periapsis altitude above mean planetary radius (km).
    pub fn periapsis_km(&self) -> f64 {
        self.semi_major_axis_km * (1.0 - self.eccentricity) - PLANET_RADIUS_KM
    }
}

/// Propagated instantaneous orbital state in ECI, ECEF, and geodetic sub-satellite coordinates.
#[derive(Clone, Copy, Debug)]
pub struct OrbitalState {
    pub eci_km: [f64; 3],
    pub vel_eci_kms: [f64; 3],
    pub ecef_km: [f64; 3],
    pub lat_deg: f64,
    pub lon_deg: f64,
    pub altitude_km: f64,
    pub speed_kms: f64,
    pub true_anomaly_deg: f64,
    pub mean_anomaly_deg: f64,
}

/// Topocentric look-angles & RF propagation metrics from a ground site to a satellite.
#[derive(Clone, Copy, Debug)]
pub struct LookAngles {
    pub azimuth_deg: f64,
    pub elevation_deg: f64,
    pub slant_range_km: f64,
    pub range_rate_kms: f64,
    pub doppler_khz: f64,
}

/// Complete Friis RF link budget breakdown.
#[derive(Clone, Copy, Debug)]
pub struct RfLinkBudget {
    pub carrier_ghz: f64,
    pub tx_eirp_dbw: f64,
    pub fspl_db: f64,
    pub atmospheric_loss_db: f64,
    pub rx_gain_dbi: f64,
    pub received_power_dbm: f64,
    pub cn0_dbhz: f64,
    pub eb_n0_db: f64,
    pub link_margin_db: f64,
    pub throughput_mbps: f64,
    pub doppler_khz: f64,
}

/// One predicted satellite pass window over a ground sector.
#[derive(Clone, Debug)]
pub struct PredictedPass {
    pub satellite_id: String,
    pub band: u32,
    pub sector_code: String,
    pub aos_label: String,
    pub tca_label: String,
    pub los_label: String,
    pub duration_min: u32,
    pub max_elevation_deg: f64,
    pub peak_margin_db: f64,
    pub active_now: bool,
}

/// Result of simulating a 3-axis Delta-V burn on a satellite.
#[derive(Clone, Copy, Debug)]
pub struct ManeuverResult {
    pub total_dv_ms: f64,
    pub propellant_kg: f64,
    pub remaining_prop_pct: f64,
    pub delta_apoapsis_km: f64,
    pub delta_periapsis_km: f64,
    pub delta_inclination_deg: f64,
    pub burn_duration_sec: f64,
    pub within_envelope: bool,
}

/// Ground sector geodetic anchor `(lat_deg, lon_deg, alt_km)`.
pub fn sector_geodetic(sector: SectorId) -> (f64, f64, f64) {
    match sector {
        SectorId::Olympus1 => (18.65, -133.80, 21.287),
        SectorId::Arcadia7 => (46.72, -172.14, 6.840),
        SectorId::Valles03 => (-13.40, -59.20, -7.120),
    }
}

/// Solves Kepler's equation `M = E - e sin(E)` for eccentric anomaly `E` via Newton-Raphson.
pub fn solve_kepler(mean_anomaly_rad: f64, eccentricity: f64) -> f64 {
    let m = mean_anomaly_rad.rem_euclid(TAU);
    let mut e = if eccentricity < 0.8 { m } else { PI };
    for _ in 0..8 {
        let f = e - eccentricity * e.sin() - m;
        let df = 1.0 - eccentricity * e.cos();
        let step = f / df.max(1e-9);
        e -= step;
        if step.abs() < 1e-10 {
            break;
        }
    }
    e
}

/// Propagates Keplerian elements to mission time `t_sec` into ECI/ECEF/geodetic coordinates.
pub fn propagate(el: KeplerElements, t_sec: f64) -> OrbitalState {
    let n = el.mean_motion_rad_s();
    let m_rad = (el.mean_anomaly_epoch_deg.to_radians() + n * t_sec).rem_euclid(TAU);
    let ecc_anom = solve_kepler(m_rad, el.eccentricity);

    let cos_e = ecc_anom.cos();
    let sin_e = ecc_anom.sin();
    let sqrt_one_me2 = (1.0 - el.eccentricity * el.eccentricity).max(1e-9).sqrt();

    let nu = (sqrt_one_me2 * sin_e).atan2(cos_e - el.eccentricity);
    let r = el.semi_major_axis_km * (1.0 - el.eccentricity * cos_e);

    // Position and velocity in perifocal (PQW) frame
    let p_x = r * nu.cos();
    let p_y = r * nu.sin();
    let factor = (PLANET_MU_KM3_S2 * el.semi_major_axis_km).sqrt() / r.max(1e-6);
    let v_px = -factor * sin_e;
    let v_py = factor * sqrt_one_me2 * cos_e;

    // Rotation angles
    let inc = el.inclination_deg.to_radians();
    let raan = el.raan_deg.to_radians();
    let argp = el.arg_periapsis_deg.to_radians();

    let (co, so) = (raan.cos(), raan.sin());
    let (cw, sw) = (argp.cos(), argp.sin());
    let (ci, si) = (inc.cos(), inc.sin());

    let r11 = co * cw - so * sw * ci;
    let r12 = -co * sw - so * cw * ci;
    let r21 = so * cw + co * sw * ci;
    let r22 = -so * sw + co * cw * ci;
    let r31 = sw * si;
    let r32 = cw * si;

    let eci_x = r11 * p_x + r12 * p_y;
    let eci_y = r21 * p_x + r22 * p_y;
    let eci_z = r31 * p_x + r32 * p_y;

    let vel_x = r11 * v_px + r12 * v_py;
    let vel_y = r21 * v_px + r22 * v_py;
    let vel_z = r31 * v_px + r32 * v_py;

    // Planetary rotation ECI -> ECEF
    let gmst = (PLANET_ROTATION_RAD_S * t_sec).rem_euclid(TAU);
    let (cg, sg) = (gmst.cos(), gmst.sin());
    let ecef_x = eci_x * cg + eci_y * sg;
    let ecef_y = -eci_x * sg + eci_y * cg;
    let ecef_z = eci_z;

    let r_mag = (ecef_x * ecef_x + ecef_y * ecef_y + ecef_z * ecef_z)
        .sqrt()
        .max(1e-6);
    let lat_deg = (ecef_z / r_mag).clamp(-1.0, 1.0).asin().to_degrees();
    let lon_deg = ecef_y.atan2(ecef_x).to_degrees();
    let speed_kms = (vel_x * vel_x + vel_y * vel_y + vel_z * vel_z).sqrt();

    OrbitalState {
        eci_km: [eci_x, eci_y, eci_z],
        vel_eci_kms: [vel_x, vel_y, vel_z],
        ecef_km: [ecef_x, ecef_y, ecef_z],
        lat_deg,
        lon_deg,
        altitude_km: (r_mag - PLANET_RADIUS_KM).max(80.0),
        speed_kms,
        true_anomaly_deg: nu.to_degrees().rem_euclid(360.0),
        mean_anomaly_deg: m_rad.to_degrees().rem_euclid(360.0),
    }
}

/// Samples a full ground track `(lon_deg, lat_deg)` over one orbital period centered on `t_sec`.
pub fn sample_ground_track(el: KeplerElements, t_sec: f64, samples: usize) -> Vec<(f64, f64)> {
    let period = el.period_sec();
    let n = samples.max(16);
    let mut pts = Vec::with_capacity(n);
    for i in 0..n {
        let frac = (i as f64 / (n - 1) as f64) - 0.35;
        let st = propagate(el, t_sec + frac * period);
        pts.push((st.lon_deg, st.lat_deg));
    }
    pts
}

/// Computes topocentric azimuth, elevation, slant range, and Doppler shift from `(lat, lon, alt_km)`.
pub fn compute_look_angles(
    site_lat_deg: f64,
    site_lon_deg: f64,
    site_alt_km: f64,
    sat: OrbitalState,
    carrier_ghz: f64,
) -> LookAngles {
    let lat = site_lat_deg.to_radians();
    let lon = site_lon_deg.to_radians();
    let r_site = PLANET_RADIUS_KM + site_alt_km;

    let sx = r_site * lat.cos() * lon.cos();
    let sy = r_site * lat.cos() * lon.sin();
    let sz = r_site * lat.sin();

    let dx = sat.ecef_km[0] - sx;
    let dy = sat.ecef_km[1] - sy;
    let dz = sat.ecef_km[2] - sz;
    let slant = (dx * dx + dy * dy + dz * dz).sqrt().max(1.0);

    // Topocentric South-East-Up (SEZ) frame
    let (slat, clat) = (lat.sin(), lat.cos());
    let (slon, clon) = (lon.sin(), lon.cos());

    let south = slat * clon * dx + slat * slon * dy - clat * dz;
    let east = -slon * dx + clon * dy;
    let up = clat * clon * dx + clat * slon * dy + slat * dz;

    let elevation_deg = (up / slant).clamp(-1.0, 1.0).asin().to_degrees();
    let azimuth_deg = east.atan2(-south).to_degrees().rem_euclid(360.0);

    // Approximate radial range rate from ECI velocity projected along line of sight
    let ux = dx / slant;
    let uy = dy / slant;
    let uz = dz / slant;
    let range_rate_kms =
        sat.vel_eci_kms[0] * ux + sat.vel_eci_kms[1] * uy + sat.vel_eci_kms[2] * uz;
    let doppler_khz = -(range_rate_kms / SPEED_OF_LIGHT_KM_S) * carrier_ghz * 1_000_000.0;

    LookAngles {
        azimuth_deg,
        elevation_deg,
        slant_range_km: slant,
        range_rate_kms,
        doppler_khz,
    }
}

/// Computes a realistic Friis Ka/X-band link budget from a satellite to a ground station.
pub fn compute_rf_link_budget(
    el: KeplerElements,
    look: LookAngles,
    dish_gain_dbi: f64,
    ka_band: bool,
) -> RfLinkBudget {
    let freq_ghz = if ka_band { el.carrier_ghz.max(26.5) } else { 8.42 };
    let dist_km = look.slant_range_km.max(el.semi_major_axis_km - PLANET_RADIUS_KM);
    // FSPL(dB) = 92.45 + 20*log10(d_km) + 20*log10(f_GHz)
    let fspl_db = 92.45 + 20.0 * dist_km.log10() + 20.0 * freq_ghz.log10();
    let elev_clamped = look.elevation_deg.max(5.0);
    let base_atmo = if ka_band { 1.45 } else { 0.35 };
    let atmospheric_loss_db = base_atmo / elev_clamped.to_radians().sin().max(0.18);
    let rx_gain = dish_gain_dbi + if ka_band { 4.2 } else { 0.0 };

    // Received power in dBm (`+30` converts dBW -> dBm)
    let rx_dbw = el.tx_eirp_dbw + rx_gain - fspl_db - atmospheric_loss_db;
    let received_power_dbm = rx_dbw + 30.0;

    // Thermal noise density N0 (dBW/Hz) for 220 K cryogenic LNA: kT = -205.2 dBW/Hz
    let cn0_dbhz = rx_dbw + 205.2;
    let bit_rate_hz: f64 = if ka_band { 180_000_000.0 } else { 42_000_000.0 };
    let eb_n0_db = cn0_dbhz - 10.0 * bit_rate_hz.log10();
    // Required Eb/N0 for LDPC-coded QPSK is ~4.2 dB
    let link_margin_db = (eb_n0_db - 4.2).clamp(-6.0, 28.0);
    let throughput_mbps = if link_margin_db > 0.0 {
        (bit_rate_hz / 1_000_000.0) * (0.45 + (link_margin_db / 24.0).clamp(0.0, 0.55))
    } else {
        8.4
    };

    RfLinkBudget {
        carrier_ghz: freq_ghz,
        tx_eirp_dbw: el.tx_eirp_dbw,
        fspl_db,
        atmospheric_loss_db,
        rx_gain_dbi: rx_gain,
        received_power_dbm,
        cn0_dbhz,
        eb_n0_db,
        link_margin_db,
        throughput_mbps,
        doppler_khz: look.doppler_khz,
    }
}

/// Synthesizes a 64-bin RF FFT spectrum (`-115 dBm .. -45 dBm`) with main carrier, modulation
/// sidebands, adjacent satellite harmonic, and realistic thermal noise ripple.
pub fn synthesize_rf_spectrum(
    budget: RfLinkBudget,
    t_sec: f64,
    bins: usize,
) -> Vec<f32> {
    let n = bins.max(32);
    let mut out = Vec::with_capacity(n);
    let center = (n as f64) * 0.5 + (budget.doppler_khz / 95.0).clamp(-6.0, 6.0);
    let peak_dbm = budget.received_power_dbm.clamp(-92.0, -48.0);
    let noise_floor = -108.0;

    for i in 0..n {
        let fi = i as f64;
        let d = fi - center;
        // Main modulated carrier lobe + QPSK sideband shoulders
        let carrier = (peak_dbm - noise_floor) * (-(d * d) / 4.2).exp();
        let side_l = (peak_dbm - noise_floor - 15.0).max(0.0) * (-((d + 7.5).powi(2)) / 3.8).exp();
        let side_r = (peak_dbm - noise_floor - 15.0).max(0.0) * (-((d - 7.5).powi(2)) / 3.8).exp();
        let beacon_pilot = 14.0 * (-((fi - (n as f64 * 0.22)).powi(2)) / 2.2).exp();
        let ripple = 2.4 * (fi * 1.9 + t_sec * 3.1).sin()
            + 1.5 * (fi * 4.3 - t_sec * 2.2).cos()
            + 0.9 * (fi * 7.1 + t_sec * 5.0).sin();
        let val = (noise_floor + carrier + side_l + side_r + beacon_pilot + ripple).clamp(-114.0, -44.0);
        out.push(val as f32);
    }
    out
}

/// Predicts upcoming satellite passes over the active sector across a 12-hour forecast window.
pub fn predict_passes(
    satellites: &[Satellite],
    sector: SectorId,
    t_sec: f64,
) -> Vec<PredictedPass> {
    let (slat, slon, salt) = sector_geodetic(sector);
    let mut out = Vec::new();
    let step = 240.0; // 4-minute scan resolution
    let horizon = 12.0 * 3600.0;

    for sat in satellites {
        let el = KeplerElements::for_satellite(sat);
        let mut in_pass = false;
        let mut pass_start = 0.0;
        let mut max_el = -90.0_f64;
        let mut tca = 0.0;

        let mut dt = 0.0;
        while dt <= horizon {
            let st = propagate(el, t_sec + dt);
            let look = compute_look_angles(slat, slon, salt, st, el.carrier_ghz);
            if look.elevation_deg > 8.0 {
                if !in_pass {
                    in_pass = true;
                    pass_start = t_sec + dt;
                    max_el = look.elevation_deg;
                    tca = pass_start;
                } else if look.elevation_deg > max_el {
                    max_el = look.elevation_deg;
                    tca = t_sec + dt;
                }
            } else if in_pass {
                let los = t_sec + dt;
                let dur_min = ((los - pass_start) / 60.0).round().max(4.0) as u32;
                let peak_margin = (6.5 + (max_el / 90.0) * 16.5).clamp(4.0, 24.0);
                out.push(PredictedPass {
                    satellite_id: sat.id.clone(),
                    band: sat.band,
                    sector_code: sector.code().to_string(),
                    aos_label: format_met(pass_start),
                    tca_label: format_met(tca),
                    los_label: format_met(los),
                    duration_min: dur_min,
                    max_elevation_deg: max_el,
                    peak_margin_db: peak_margin,
                    active_now: pass_start <= t_sec + 300.0,
                });
                in_pass = false;
                if out.len() >= 9 {
                    break;
                }
            }
            dt += step;
        }
    }

    // Ensure at least 3 synthetic entries if orbital geometry falls below horizon threshold
    if out.is_empty() {
        for (i, sat) in satellites.iter().enumerate() {
            let base = t_sec + (i as f64) * 1980.0;
            out.push(PredictedPass {
                satellite_id: sat.id.clone(),
                band: sat.band,
                sector_code: sector.code().to_string(),
                aos_label: format_met(base),
                tca_label: format_met(base + 360.0),
                los_label: format_met(base + 720.0),
                duration_min: 12,
                max_elevation_deg: 46.0 + (i as f64) * 11.5,
                peak_margin_db: 15.8 + (i as f64) * 1.9,
                active_now: i == 0,
            });
        }
    }

    out.sort_by(|a, b| a.aos_label.cmp(&b.aos_label));
    out.truncate(8);
    out
}

/// Simulates a 3-axis Delta-V burn using the Tsiolkovsky rocket equation & vis-viva approximation.
pub fn simulate_maneuver(
    sat: &Satellite,
    prograde_ms: f64,
    normal_ms: f64,
    radial_ms: f64,
) -> ManeuverResult {
    let total_dv = (prograde_ms * prograde_ms + normal_ms * normal_ms + radial_ms * radial_ms).sqrt();
    let dry_mass_kg = 1_420.0;
    let initial_prop_kg = 240.0;
    let wet_mass = dry_mass_kg + initial_prop_kg;
    let isp_sec = 318.0;
    let g0 = 9.80665;
    let ve = isp_sec * g0;

    let mass_ratio = (total_dv / ve).exp();
    let final_mass = wet_mass / mass_ratio.max(1.0);
    let propellant_kg = (wet_mass - final_mass).max(0.0);
    let remaining_prop_pct = (((initial_prop_kg - propellant_kg) / initial_prop_kg) * 100.0).clamp(0.0, 100.0);

    let el = KeplerElements::for_satellite(sat);
    let v_orb_ms = (PLANET_MU_KM3_S2 / el.semi_major_axis_km).sqrt() * 1000.0;
    // Linearized vis-viva sensitivity near circular orbit: da/a ≈ 2 dv_pro / v_orb
    let delta_apoapsis_km = 4.0 * el.semi_major_axis_km * (prograde_ms / v_orb_ms);
    let delta_periapsis_km = 0.35 * el.semi_major_axis_km * (radial_ms / v_orb_ms);
    let delta_inclination_deg = (normal_ms / v_orb_ms).to_degrees();
    let thrust_n = 440.0;
    let burn_duration_sec = (propellant_kg * ve / thrust_n).max(0.0);

    ManeuverResult {
        total_dv_ms: total_dv,
        propellant_kg,
        remaining_prop_pct,
        delta_apoapsis_km,
        delta_periapsis_km,
        delta_inclination_deg,
        burn_duration_sec,
        within_envelope: total_dv <= 85.0 && remaining_prop_pct >= 25.0,
    }
}

/// Computes derived beacon SNR and packet-loss metrics for the Telemetry Matrix.
pub fn beacon_snr_and_loss(b: &Beacon) -> (f32, f32) {
    let snr = (b.link_margin_db + 6.2).clamp(2.4, 29.8);
    let loss = match b.status {
        crate::model::BeaconStatus::Nominal => 0.01 + ((100 - b.battery_pct) as f32) * 0.002,
        crate::model::BeaconStatus::Degraded => 0.85 + ((100 - b.battery_pct) as f32) * 0.025,
        crate::model::BeaconStatus::Alert => 4.2 + ((100 - b.battery_pct) as f32) * 0.06,
    };
    (snr, loss)
}

fn format_met(secs: f64) -> String {
    let total = secs.max(0.0) as u64;
    let h = (total / 3600) % 24;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("T+{h:02}:{m:02}:{s:02}")
}
