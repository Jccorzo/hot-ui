//! Workspace 4 live GPUI `canvas()` instruments:
//! 1. [`GroundTrackCanvas`] — 2D Mercator orbital ground-track map with lat/lon graticule,
//!    solar daylight terminator curve, sinusoidal Keplerian orbits, ground-station visibility
//!    footprints, and moving sub-satellite markers.
//! 2. [`SpectrumSkyplotCanvas`] — real-time 64-bin Ka/X-band FFT RF spectrum analyzer with
//!    carrier & modulation sideband peaks alongside a polar azimuth/elevation skyplot.

use std::f32::consts::{PI, TAU};

use gpui_kit::{
    App, BorderStyle, Bounds, ContentMask, Context, Corners, Edges, Hsla, InteractiveElement as _,
    IntoElement, ParentElement as _, PathBuilder, Pixels, Point, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, TextAlign, TextRun, Window,
    canvas, div, fill, point, px, quad, size,
};

use crate::model::{Satellite, SectorId};
use crate::orbital::{self, KeplerElements, RfLinkBudget};
use crate::theme::{self, MeridianTheme};

/// Synced snapshot driving both RF Lab canvas views.
#[derive(Clone, Debug)]
pub struct RfCanvasSnapshot {
    pub sector: SectorId,
    pub satellites: Vec<Satellite>,
    pub selected_sat_idx: usize,
    pub ka_band: bool,
    pub dish_gain_dbi: f64,
    pub mission_seconds: f64,
}

/// Live 2D Mercator ground-track & visibility-footprint canvas entity.
pub struct GroundTrackCanvas {
    snapshot: RfCanvasSnapshot,
}

impl GroundTrackCanvas {
    pub fn new(snapshot: RfCanvasSnapshot) -> Self {
        Self { snapshot }
    }

    pub fn sync(&mut self, snapshot: RfCanvasSnapshot, cx: &mut Context<Self>) {
        self.snapshot = snapshot;
        cx.notify();
    }
}

impl Render for GroundTrackCanvas {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::current(cx);
        let snap = self.snapshot.clone();
        div()
            .id("rf-ground-track-canvas")
            .test_support()
            .role(Role::Canvas)
            .aria_label("2D Mercator Orbital Ground Track Map")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(t.scene_bg)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        paint_ground_track(bounds, &snap, &t, window, cx);
                    },
                )
                .size_full(),
            )
    }
}

/// Live Ka/X-Band FFT Spectrum Analyzer + Polar Azimuth/Elevation Skyplot canvas entity.
pub struct SpectrumSkyplotCanvas {
    snapshot: RfCanvasSnapshot,
}

impl SpectrumSkyplotCanvas {
    pub fn new(snapshot: RfCanvasSnapshot) -> Self {
        Self { snapshot }
    }

    pub fn sync(&mut self, snapshot: RfCanvasSnapshot, cx: &mut Context<Self>) {
        self.snapshot = snapshot;
        cx.notify();
    }
}

impl Render for SpectrumSkyplotCanvas {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::current(cx);
        let snap = self.snapshot.clone();
        div()
            .id("rf-spectrum-skyplot-canvas")
            .test_support()
            .role(Role::Canvas)
            .aria_label("Ka/X-Band RF Spectrum Analyzer and Polar Skyplot")
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(t.scene_bg)
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        paint_spectrum_and_skyplot(bounds, &snap, &t, window, cx);
                    },
                )
                .size_full(),
            )
    }
}

fn sat_band_color(band: u32, t: &MeridianTheme) -> Hsla {
    match band {
        1 => t.nominal,
        2 => t.caution,
        _ => t.orbit_arc,
    }
}

fn stroke_seg(window: &mut Window, a: Point<Pixels>, b: Point<Pixels>, width: f32, color: Hsla) {
    let mut p = PathBuilder::stroke(px(width));
    p.move_to(a);
    p.line_to(b);
    if let Ok(path) = p.build() {
        window.paint_path(path, color);
    }
}

fn paint_dot(window: &mut Window, cx: f32, cy: f32, r: f32, color: Hsla) {
    window.paint_quad(quad(
        Bounds {
            origin: point(px(cx - r), px(cy - r)),
            size: size(px(r * 2.0), px(r * 2.0)),
        },
        Corners::all(px(r)),
        color,
        Edges::all(px(0.)),
        Hsla::transparent_black(),
        BorderStyle::Solid,
    ));
}

fn paint_label(
    window: &mut Window,
    cx: &mut App,
    pos: Point<Pixels>,
    text: impl Into<SharedString>,
    size_px: f32,
    color: Hsla,
) {
    let text: SharedString = text.into();
    let mut font = window.text_style().font();
    font.family = theme::mono_font();
    let run = TextRun {
        len: text.len(),
        font,
        color,
        background_color: None,
        underline: None,
        strikethrough: None,
    };
    let line = window
        .text_system()
        .shape_line(text, px(size_px), &[run], None);
    let _ = line.paint(pos, px(size_px * 1.25), TextAlign::Left, None, window, cx);
}

fn paint_ground_track(
    bounds: Bounds<Pixels>,
    snap: &RfCanvasSnapshot,
    t: &MeridianTheme,
    window: &mut Window,
    cx: &mut App,
) {
    let mask = ContentMask { bounds };
    window.with_content_mask(Some(mask), |window| {
        window.paint_layer(bounds, |window| {
            let ox = bounds.origin.x.as_f32();
            let oy = bounds.origin.y.as_f32();
            let bw = bounds.size.width.as_f32().max(1.0);
            let bh = bounds.size.height.as_f32().max(1.0);
            let pad_l = 36.0;
            let pad_r = 16.0;
            let pad_t = 28.0;
            let pad_b = 24.0;
            let map_w = (bw - pad_l - pad_r).max(10.0);
            let map_h = (bh - pad_t - pad_b).max(10.0);

            let to_screen = |lon_deg: f64, lat_deg: f64| -> (f32, f32) {
                let nx = ((lon_deg + 180.0) / 360.0).clamp(0.0, 1.0) as f32;
                let ny = ((90.0 - lat_deg) / 180.0).clamp(0.0, 1.0) as f32;
                (ox + pad_l + nx * map_w, oy + pad_t + ny * map_h)
            };

            window.paint_quad(fill(bounds, t.scene_bg));

            // 1. Graticule lat/lon grid (30 deg steps)
            let grid_col = t.scene_grid.opacity(if t.is_dark { 0.55 } else { 0.65 });
            for lon in (-180..=180).step_by(30) {
                let (x, y0) = to_screen(f64::from(lon), 90.0);
                let (_, y1) = to_screen(f64::from(lon), -90.0);
                stroke_seg(
                    window,
                    point(px(x), px(y0)),
                    point(px(x), px(y1)),
                    if lon == 0 { 1.1 } else { 0.7 },
                    grid_col,
                );
                if lon % 60 == 0 && lon > -180 && lon < 180 {
                    paint_label(
                        window,
                        cx,
                        point(px(x - 14.0), px(y1 + 4.0)),
                        format!("{lon:+}°"),
                        9.0,
                        t.text_dim,
                    );
                }
            }
            for lat in (-60..=60).step_by(30) {
                let (x0, y) = to_screen(-180.0, f64::from(lat));
                let (x1, _) = to_screen(180.0, f64::from(lat));
                stroke_seg(
                    window,
                    point(px(x0), px(y)),
                    point(px(x1), px(y)),
                    if lat == 0 { 1.2 } else { 0.7 },
                    if lat == 0 {
                        t.accent.opacity(0.30)
                    } else {
                        grid_col
                    },
                );
                paint_label(
                    window,
                    cx,
                    point(px(ox + 6.0), px(y - 5.0)),
                    format!("{lat:+}°"),
                    9.0,
                    t.text_dim,
                );
            }

            // 2. Solar daylight/night terminator curve (realistic seasonal tilt)
            let subsolar_lon = -((snap.mission_seconds * 0.00416).rem_euclid(360.0) - 180.0);
            let decl_rad = 19.5_f64.to_radians();
            let mut term_fill = PathBuilder::fill();
            let steps = 72usize;
            for i in 0..=steps {
                let lon = -180.0 + (i as f64 / steps as f64) * 360.0;
                let h_angle = (lon - subsolar_lon).to_radians();
                let lat = (-h_angle.cos() / decl_rad.tan()).atan().to_degrees();
                let (sx, sy) = to_screen(lon, lat);
                if i == 0 {
                    term_fill.move_to(point(px(sx), px(sy)));
                } else {
                    term_fill.line_to(point(px(sx), px(sy)));
                }
            }
            let (rx, by) = to_screen(180.0, -90.0);
            let (lx, _) = to_screen(-180.0, -90.0);
            term_fill.line_to(point(px(rx), px(by)));
            term_fill.line_to(point(px(lx), px(by)));
            term_fill.close();
            if let Ok(path) = term_fill.build() {
                window.paint_path(
                    path,
                    t.canvas.opacity(if t.is_dark { 0.34 } else { 0.14 }),
                );
            }
            // Terminator luminous horizon line
            let mut prev_term: Option<(f32, f32)> = None;
            for i in 0..=steps {
                let lon = -180.0 + (i as f64 / steps as f64) * 360.0;
                let h_angle = (lon - subsolar_lon).to_radians();
                let lat = (-h_angle.cos() / decl_rad.tan()).atan().to_degrees();
                let cur = to_screen(lon, lat);
                if let Some(p) = prev_term {
                    stroke_seg(
                        window,
                        point(px(p.0), px(p.1)),
                        point(px(cur.0), px(cur.1)),
                        1.1,
                        t.caution.opacity(0.45),
                    );
                }
                prev_term = Some(cur);
            }

            // 3. Ground sector visibility footprints
            for sector in SectorId::ALL {
                let (slat, slon, _) = orbital::sector_geodetic(sector);
                let (sx, sy) = to_screen(slon, slat);
                let is_active = sector == snap.sector;
                let col = if is_active { t.accent } else { t.text_dim };
                let rx = map_w * 0.085;
                let ry = map_h * 0.145;
                let mut ring = PathBuilder::stroke(px(if is_active { 1.4 } else { 0.9 }));
                for k in 0..=32 {
                    let a = (k as f32 / 32.0) * TAU;
                    let pt = point(px(sx + rx * a.cos()), px(sy + ry * a.sin()));
                    if k == 0 {
                        ring.move_to(pt);
                    } else {
                        ring.line_to(pt);
                    }
                }
                if let Ok(path) = ring.build() {
                    window.paint_path(path, col.opacity(if is_active { 0.72 } else { 0.35 }));
                }
                paint_dot(window, sx, sy, if is_active { 4.0 } else { 2.8 }, col);
                paint_label(
                    window,
                    cx,
                    point(px(sx + 7.0), px(sy - 6.0)),
                    sector.code(),
                    9.5,
                    if is_active { t.accent_bright } else { t.text_dim },
                );
            }

            // 4. Sinusoidal Keplerian ground tracks & live sub-satellite markers
            for (idx, sat) in snap.satellites.iter().enumerate() {
                let el = KeplerElements::for_satellite(sat);
                let col = sat_band_color(sat.band, t);
                let is_sel = idx == snap.selected_sat_idx;
                let track = orbital::sample_ground_track(el, snap.mission_seconds * 12.0, 96);
                let mut prev: Option<(f64, f32, f32)> = None;
                for (lon, lat) in track {
                    let (sx, sy) = to_screen(lon, lat);
                    if let Some((plon, px0, py0)) = prev
                        && (lon - plon).abs() < 90.0
                    {
                        stroke_seg(
                            window,
                            point(px(px0), px(py0)),
                            point(px(sx), px(sy)),
                            if is_sel { 2.0 } else { 1.2 },
                            col.opacity(if is_sel { 0.88 } else { 0.45 }),
                        );
                    }
                    prev = Some((lon, sx, sy));
                }

                // Current sub-satellite point
                let now_st = orbital::propagate(el, snap.mission_seconds * 12.0);
                let (mx, my) = to_screen(now_st.lon_deg, now_st.lat_deg);
                paint_dot(window, mx, my, if is_sel { 9.0 } else { 6.0 }, col.opacity(0.24));
                paint_dot(window, mx, my, if is_sel { 4.4 } else { 3.2 }, col);
                paint_dot(window, mx, my, 1.6, t.text);

                let tag_x = (mx + 9.0).min(ox + bw - 108.0);
                let tag_y = (my - 10.0).max(oy + 28.0);
                window.paint_quad(quad(
                    Bounds {
                        origin: point(px(tag_x - 3.0), px(tag_y - 2.0)),
                        size: size(px(94.0), px(16.0)),
                    },
                    Corners::all(px(4.0)),
                    t.card_elevated.opacity(0.90),
                    Edges::all(px(1.0)),
                    col.opacity(if is_sel { 0.85 } else { 0.42 }),
                    BorderStyle::Solid,
                ));
                paint_label(
                    window,
                    cx,
                    point(px(tag_x + 1.0), px(tag_y)),
                    format!("{} · {}k", sat.id, sat.altitude_km),
                    9.0,
                    t.text,
                );
            }

            // Top-left header label
            paint_label(
                window,
                cx,
                point(px(ox + pad_l), px(oy + 9.0)),
                "2D MERCATOR GROUND TRACK · SOLAR TERMINATOR · KEPLERIAN PROPAGATOR",
                10.0,
                t.text_secondary,
            );
        });
    });
}

fn paint_spectrum_and_skyplot(
    bounds: Bounds<Pixels>,
    snap: &RfCanvasSnapshot,
    t: &MeridianTheme,
    window: &mut Window,
    cx: &mut App,
) {
    let mask = ContentMask { bounds };
    window.with_content_mask(Some(mask), |window| {
        window.paint_layer(bounds, |window| {
            let ox = bounds.origin.x.as_f32();
            let oy = bounds.origin.y.as_f32();
            let bw = bounds.size.width.as_f32().max(1.0);
            let bh = bounds.size.height.as_f32().max(1.0);

            window.paint_quad(fill(bounds, t.scene_bg));

            let split_x = ox + bw * 0.63;
            stroke_seg(
                window,
                point(px(split_x), px(oy + 10.0)),
                point(px(split_x), px(oy + bh - 10.0)),
                1.0,
                t.border,
            );

            let sat = snap
                .satellites
                .get(snap.selected_sat_idx)
                .unwrap_or(&snap.satellites[0]);
            let el = KeplerElements::for_satellite(sat);
            let st = orbital::propagate(el, snap.mission_seconds * 12.0);
            let (slat, slon, salt) = orbital::sector_geodetic(snap.sector);
            let look = orbital::compute_look_angles(slat, slon, salt, st, el.carrier_ghz);
            let budget: RfLinkBudget =
                orbital::compute_rf_link_budget(el, look, snap.dish_gain_dbi, snap.ka_band);
            let bins = orbital::synthesize_rf_spectrum(budget, snap.mission_seconds, 64);

            // --- Left 63%: Live Ka/X-Band FFT Spectrum Analyzer ---
            let sp_l = ox + 42.0;
            let sp_r = split_x - 16.0;
            let sp_t = oy + 32.0;
            let sp_b = oy + bh - 26.0;
            let sp_w = (sp_r - sp_l).max(20.0);
            let sp_h = (sp_b - sp_t).max(20.0);

            paint_label(
                window,
                cx,
                point(px(sp_l), px(oy + 10.0)),
                format!(
                    "RF FFT SPECTRUM · {:.2} GHz · RX {:.1} dBm · DOPPLER {:+.1} kHz",
                    budget.carrier_ghz, budget.received_power_dbm, budget.doppler_khz
                ),
                10.0,
                t.accent_bright,
            );

            // dBm horizontal gridlines (-45 to -115 dBm)
            for dbm in [-50_i32, -65, -80, -95, -110] {
                let ny = ((-44.0 - dbm as f32) / 70.0).clamp(0.0, 1.0);
                let y = sp_t + ny * sp_h;
                stroke_seg(
                    window,
                    point(px(sp_l), px(y)),
                    point(px(sp_r), px(y)),
                    0.75,
                    t.scene_grid.opacity(0.65),
                );
                paint_label(
                    window,
                    cx,
                    point(px(ox + 6.0), px(y - 5.0)),
                    format!("{dbm}"),
                    9.0,
                    t.text_dim,
                );
            }

            // Filled translucent FFT spectrum polygon + bright neon top trace
            let mut fill_path = PathBuilder::fill();
            let mut trace = PathBuilder::stroke(px(1.8));
            let mut peak_pt = (sp_l, sp_b);
            let mut peak_val = -200.0_f32;
            for (i, &val) in bins.iter().enumerate() {
                let nx = i as f32 / (bins.len() - 1) as f32;
                let ny = ((-44.0 - val) / 70.0).clamp(0.0, 1.0);
                let sx = sp_l + nx * sp_w;
                let sy = sp_t + ny * sp_h;
                if val > peak_val {
                    peak_val = val;
                    peak_pt = (sx, sy);
                }
                if i == 0 {
                    fill_path.move_to(point(px(sx), px(sp_b)));
                    fill_path.line_to(point(px(sx), px(sy)));
                    trace.move_to(point(px(sx), px(sy)));
                } else {
                    fill_path.line_to(point(px(sx), px(sy)));
                    trace.line_to(point(px(sx), px(sy)));
                }
            }
            fill_path.line_to(point(px(sp_r), px(sp_b)));
            fill_path.close();
            if let Ok(path) = fill_path.build() {
                window.paint_path(path, t.accent.opacity(if t.is_dark { 0.18 } else { 0.14 }));
            }
            if let Ok(path) = trace.build() {
                window.paint_path(path, t.accent_bright);
            }

            // Peak carrier marker
            paint_dot(window, peak_pt.0, peak_pt.1, 6.0, t.nominal.opacity(0.28));
            paint_dot(window, peak_pt.0, peak_pt.1, 3.0, t.nominal);
            paint_label(
                window,
                cx,
                point(px((peak_pt.0 + 8.0).min(sp_r - 92.0)), px(peak_pt.1 - 6.0)),
                format!("PEAK {peak_val:.1} dBm"),
                9.0,
                t.nominal,
            );

            // --- Right 37%: Polar Azimuth / Elevation Skyplot ---
            let sky_cx = split_x + (ox + bw - split_x) * 0.5;
            let sky_cy = oy + bh * 0.54;
            let sky_r = ((ox + bw - split_x) * 0.40).min(bh * 0.37).max(28.0);

            paint_label(
                window,
                cx,
                point(px(split_x + 14.0), px(oy + 10.0)),
                "POLAR SKYPLOT (AZ / EL)",
                10.0,
                t.text_secondary,
            );

            // Elevation concentric rings (0°, 30°, 60°)
            for frac in [1.0_f32, 0.667, 0.333] {
                let r = sky_r * frac;
                let mut ring = PathBuilder::stroke(px(1.0));
                for k in 0..=48 {
                    let a = (k as f32 / 48.0) * TAU;
                    let pt = point(px(sky_cx + r * a.cos()), px(sky_cy + r * a.sin()));
                    if k == 0 {
                        ring.move_to(pt);
                    } else {
                        ring.line_to(pt);
                    }
                }
                if let Ok(path) = ring.build() {
                    window.paint_path(path, t.scene_grid.opacity(0.75));
                }
            }

            // N/E/S/W crosshairs
            stroke_seg(
                window,
                point(px(sky_cx - sky_r), px(sky_cy)),
                point(px(sky_cx + sky_r), px(sky_cy)),
                0.8,
                t.scene_grid.opacity(0.65),
            );
            stroke_seg(
                window,
                point(px(sky_cx), px(sky_cy - sky_r)),
                point(px(sky_cx), px(sky_cy + sky_r)),
                0.8,
                t.scene_grid.opacity(0.65),
            );
            paint_label(window, cx, point(px(sky_cx - 3.0), px(sky_cy - sky_r - 13.0)), "N", 9.5, t.accent);
            paint_label(window, cx, point(px(sky_cx + sky_r + 4.0), px(sky_cy - 5.0)), "E", 9.5, t.text_dim);
            paint_label(window, cx, point(px(sky_cx - 3.0), px(sky_cy + sky_r + 3.0)), "S", 9.5, t.text_dim);
            paint_label(window, cx, point(px(sky_cx - sky_r - 12.0), px(sky_cy - 5.0)), "W", 9.5, t.text_dim);

            // Plot all 3 satellites on the polar skyplot with projected pass arcs
            for (idx, s) in snap.satellites.iter().enumerate() {
                let col = sat_band_color(s.band, t);
                let is_sel = idx == snap.selected_sat_idx;
                let base_az = (s.phase_offset + (snap.mission_seconds as f32) * 0.04 * s.speed_mult) % TAU;
                // Curved pass arc across sky dome
                let mut prev_pt: Option<Point<Pixels>> = None;
                for step_i in 0..=24 {
                    let u = (step_i as f32 / 24.0) * 2.0 - 1.0; // -1..1
                    let az = base_az + u * 1.15;
                    let el_deg = (78.0 - (idx as f32) * 14.0) * (1.0 - u * u * 0.85);
                    let rr = sky_r * (1.0 - el_deg / 90.0).clamp(0.08, 0.96);
                    let pt = point(px(sky_cx + rr * az.sin()), px(sky_cy - rr * az.cos()));
                    if let Some(p0) = prev_pt {
                        stroke_seg(
                            window,
                            p0,
                            pt,
                            if is_sel { 1.6 } else { 1.0 },
                            col.opacity(if is_sel { 0.78 } else { 0.36 }),
                        );
                    }
                    prev_pt = Some(pt);
                }

                // Instantaneous blip along the arc
                let u_now = ((snap.mission_seconds as f32 * 0.11 * s.speed_mult + idx as f32).sin()) * 0.72;
                let az_now = base_az + u_now * 1.15;
                let el_now = (78.0 - (idx as f32) * 14.0) * (1.0 - u_now * u_now * 0.85);
                let rr = sky_r * (1.0 - el_now / 90.0).clamp(0.08, 0.96);
                let bx = sky_cx + rr * az_now.sin();
                let by = sky_cy - rr * az_now.cos();
                paint_dot(window, bx, by, if is_sel { 8.0 } else { 5.0 }, col.opacity(0.26));
                paint_dot(window, bx, by, if is_sel { 3.8 } else { 2.8 }, col);
                if is_sel {
                    paint_label(
                        window,
                        cx,
                        point(px((bx + 7.0).min(ox + bw - 68.0)), px(by - 6.0)),
                        format!("{} {:.0}°", s.id, el_now.max(PI)),
                        9.0,
                        t.text,
                    );
                }
            }
        });
    });
}
