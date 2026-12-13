//! Hero 3D orbital & terrain telemetry viewport rendered in pure Rust + GPUI `canvas()`.
//!
//! Owns camera state (`yaw`, `pitch`, `distance`, smooth preset easing, mouse drag-to-orbit,
//! orbital phase) inside a GPUI `Entity<Viewport3D>` passed via `UiSlots` so live `hot-ui`
//! reloads of surrounding chrome never reset the camera angle or pause the 3D orbit.

use std::f32::consts::{PI, TAU};

use gpui_kit::{
    BorderStyle, Bounds, ContentMask, Context, Corners, Edges, Hsla, InteractiveElement as _,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _,
    PathBuilder, Pixels, Point, Render, Rgba, Role, ScrollEvent, SharedString,
    StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, TextAlign, TextRun, Window,
    canvas, div, fill, point, px, quad, size,
};

use crate::model::{Beacon, BeaconStatus, CameraPreset, LayerFlags, Satellite, SectorId};
use crate::theme::{self, MeridianTheme};

/// Heightfield grid resolution (`GRID x GRID` vertices = `(GRID-1)^2` depth-sorted quads).
const GRID: usize = 28;

/// Snapshot of domain telemetry synced from `MeridianApp` into `Viewport3D`.
#[derive(Clone, Debug)]
pub struct SceneSnapshot {
    pub sector: SectorId,
    pub layers: LayerFlags,
    pub beacons: Vec<Beacon>,
    pub selected_beacon_id: String,
    pub satellites: Vec<Satellite>,
    pub playing: bool,
    pub ping_pulse: f32,
}

/// Interactive 3D orbital & terrain telemetry viewport GPUI entity.
pub struct Viewport3D {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    target_yaw: f32,
    target_pitch: f32,
    target_distance: f32,
    easing_preset: bool,
    pub orbit_phase: f32,
    pub radar_phase: f32,
    dragging: bool,
    last_mouse: Option<Point<Pixels>>,
    snapshot: SceneSnapshot,
}

impl Viewport3D {
    /// Creates a new 3D viewport positioned on the default `Orbit` camera angle.
    pub fn new(snapshot: SceneSnapshot) -> Self {
        let (yaw, pitch, distance) = CameraPreset::Orbit.target_angles();
        Self {
            yaw,
            pitch,
            distance,
            target_yaw: yaw,
            target_pitch: pitch,
            target_distance: distance,
            easing_preset: false,
            orbit_phase: 0.35,
            radar_phase: 0.0,
            dragging: false,
            last_mouse: None,
            snapshot,
        }
    }

    /// Replaces the scene telemetry snapshot without disturbing camera orientation or orbit phase.
    pub fn sync_snapshot(&mut self, snapshot: SceneSnapshot, cx: &mut Context<Self>) {
        self.snapshot = snapshot;
        cx.notify();
    }

    /// Smoothly animates camera toward a named preset.
    pub fn set_preset(&mut self, preset: CameraPreset, cx: &mut Context<Self>) {
        let (ty, tp, td) = preset.target_angles();
        self.target_yaw = ty;
        self.target_pitch = tp;
        self.target_distance = td;
        self.easing_preset = true;
        cx.notify();
    }

    /// Smoothly swings the camera toward the currently selected beacon's azimuth.
    pub fn lock_on_selected_beacon(&mut self, cx: &mut Context<Self>) {
        if let Some(b) = self
            .snapshot
            .beacons
            .iter()
            .find(|b| b.id == self.snapshot.selected_beacon_id)
        {
            self.target_yaw = (-b.world_x).atan2(b.world_z) + 0.55;
            self.target_pitch = 0.56;
            self.target_distance = 2.38;
            self.easing_preset = true;
            cx.notify();
        }
    }

    /// Resets the camera directly to the default orbital framing.
    pub fn reset_camera(&mut self, cx: &mut Context<Self>) {
        self.set_preset(CameraPreset::Orbit, cx);
    }

    /// Advances orbital motion, radar pulses, and preset camera easing by `dt` seconds.
    pub fn tick(&mut self, dt: f32, yaw_delta_override: Option<f32>, cx: &mut Context<Self>) {
        self.radar_phase = (self.radar_phase + dt * 1.45) % 1.0;
        if self.snapshot.ping_pulse > 0.0 {
            self.snapshot.ping_pulse = (self.snapshot.ping_pulse - dt * 0.9).max(0.0);
        }

        if self.easing_preset && !self.dragging {
            let k = (dt * 7.5).clamp(0.08, 0.45);
            let dy = shortest_angle_diff(self.yaw, self.target_yaw);
            self.yaw += dy * k;
            self.pitch += (self.target_pitch - self.pitch) * k;
            self.distance += (self.target_distance - self.distance) * k;
            if dy.abs() < 0.004
                && (self.pitch - self.target_pitch).abs() < 0.004
                && (self.distance - self.target_distance).abs() < 0.004
            {
                self.yaw = self.target_yaw;
                self.pitch = self.target_pitch;
                self.distance = self.target_distance;
                self.easing_preset = false;
            }
        } else if self.snapshot.playing && !self.dragging {
            let dyaw = yaw_delta_override.unwrap_or(dt * 0.42);
            self.yaw = (self.yaw + dyaw) % TAU;
        }

        if self.snapshot.playing {
            self.orbit_phase = (self.orbit_phase + dt * 0.65) % TAU;
        }
        cx.notify();
    }

    /// Current camera yaw in whole degrees `[0, 360)`.
    pub fn yaw_deg(&self) -> i32 {
        let d = self.yaw.to_degrees().rem_euclid(360.0);
        d.round() as i32
    }

    /// Current camera pitch in whole degrees.
    pub fn pitch_deg(&self) -> i32 {
        self.pitch.to_degrees().round() as i32
    }
}

impl Render for Viewport3D {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = theme::current(cx);
        let snap = self.snapshot.clone();
        let yaw = self.yaw;
        let pitch = self.pitch;
        let distance = self.distance;
        let orbit_phase = self.orbit_phase;
        let radar_phase = self.radar_phase;

        div()
            .id("meridian-viewport-3d")
            .test_support()
            .role(Role::Canvas)
            .aria_label(format!(
                "3D Orbital Terrain Viewport — {} (yaw {} deg, pitch {} deg)",
                snap.sector.code(),
                self.yaw_deg(),
                self.pitch_deg()
            ))
            .size_full()
            .relative()
            .overflow_hidden()
            .bg(t.scene_bg)
            .cursor_grab()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, ev: &MouseDownEvent, _window, cx| {
                    this.dragging = true;
                    this.easing_preset = false;
                    this.last_mouse = Some(ev.position);
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _window, cx| {
                if !this.dragging {
                    return;
                }
                if let Some(prev) = this.last_mouse {
                    let dx = ev.position.x.as_f32() - prev.x.as_f32();
                    let dy = ev.position.y.as_f32() - prev.y.as_f32();
                    this.yaw = (this.yaw + dx * 0.0075).rem_euclid(TAU);
                    this.pitch = (this.pitch + dy * 0.0065).clamp(0.18, 1.44);
                }
                this.last_mouse = Some(ev.position);
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _ev: &MouseUpEvent, _window, cx| {
                    this.dragging = false;
                    this.last_mouse = None;
                    cx.notify();
                }),
            )
            .on_scroll(cx.listener(|this, ev: &ScrollEvent, _window, cx| {
                let dy = ev.delta.pixel_delta(px(24.)).y.as_f32();
                this.easing_preset = false;
                this.distance = (this.distance - dy * 0.0035).clamp(1.75, 4.2);
                cx.notify();
            }))
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, (), window, cx| {
                        paint_scene(
                            bounds,
                            &snap,
                            &t,
                            CameraState {
                                yaw,
                                pitch,
                                distance,
                            },
                            orbit_phase,
                            radar_phase,
                            window,
                            cx,
                        );
                    },
                )
                .size_full(),
            )
    }
}

// ---------------------------------------------------------------------------------------
// 3D math, procedural heightfields & layered canvas painter

#[derive(Clone, Copy)]
struct Vec3 {
    x: f32,
    y: f32,
    z: f32,
}

impl Vec3 {
    const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    fn sub(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    fn normalize(self) -> Self {
        let len = (self.x * self.x + self.y * self.y + self.z * self.z).sqrt();
        if len < 1e-6 {
            Self::new(0.0, 1.0, 0.0)
        } else {
            Self::new(self.x / len, self.y / len, self.z / len)
        }
    }
}

#[derive(Clone, Copy)]
struct CameraState {
    yaw: f32,
    pitch: f32,
    distance: f32,
}

#[derive(Clone, Copy)]
struct Projected {
    sx: f32,
    sy: f32,
    depth: f32,
}

struct Projector {
    cx: f32,
    cy: f32,
    focal: f32,
    cos_y: f32,
    sin_y: f32,
    cos_p: f32,
    sin_p: f32,
    distance: f32,
}

impl Projector {
    fn new(bounds: Bounds<Pixels>, cam: CameraState) -> Self {
        let bw = bounds.size.width.as_f32().max(1.0);
        let bh = bounds.size.height.as_f32().max(1.0);
        let ox = bounds.origin.x.as_f32();
        let oy = bounds.origin.y.as_f32();
        let focal = bw.min(bh) * 0.96;
        Self {
            cx: ox + bw * 0.5,
            cy: oy + bh * 0.54,
            focal,
            cos_y: cam.yaw.cos(),
            sin_y: cam.yaw.sin(),
            cos_p: cam.pitch.cos(),
            sin_p: cam.pitch.sin(),
            distance: cam.distance,
        }
    }

    fn project(&self, p: Vec3) -> Option<Projected> {
        // Vertical lift centers terrain peak neatly in the viewport.
        let py = p.y - 0.16;
        // Rotate around Y (yaw)
        let rx = p.x * self.cos_y - p.z * self.sin_y;
        let rz = p.x * self.sin_y + p.z * self.cos_y;
        // Rotate around X (pitch)
        let ry = py * self.cos_p - rz * self.sin_p;
        let cz = py * self.sin_p + rz * self.cos_p + self.distance;
        if cz < 0.25 {
            return None;
        }
        let inv = self.focal / cz;
        Some(Projected {
            sx: self.cx + rx * inv,
            sy: self.cy - ry * inv,
            depth: cz,
        })
    }

    fn pt(&self, p: Vec3) -> Option<Point<Pixels>> {
        self.project(p).map(|pr| point(px(pr.sx), px(pr.sy)))
    }
}

/// Multi-octave procedural 3D terrain elevation in `[0.0, 0.72]` for each sector.
pub fn terrain_height(sector: SectorId, x: f32, z: f32) -> f32 {
    let r2 = x * x + z * z;
    let r = r2.sqrt();
    let theta = z.atan2(x);
    let edge_fade = (1.0 - (r / 1.18).powf(4.0)).clamp(0.0, 1.0);

    let raw = match sector {
        SectorId::Olympus1 => {
            // Iconic shield volcano rising to a crisp caldera rim with sunken floor & central cone.
            let shield = 0.56 * (-r2 * 1.65).exp();
            let rim = 0.25 * (-((r - 0.31) / 0.115).powi(2)).exp();
            let bowl = -0.24 * (-(r / 0.23).powi(2)).exp();
            let inner_cone = 0.17 * (-(r / 0.095).powi(2)).exp();
            let radial_flanks = 0.042 * (theta * 7.0 + r * 4.2).cos() * (r * 1.4).min(1.0);
            let parasitic_peak = 0.14 * (-((x - 0.42).powi(2) + (z - 0.14).powi(2)) * 16.0).exp();
            let ridge_detail = 0.025 * (x * 7.5 + z * 5.0).sin() * (z * 6.5 - x * 4.0).cos();
            (shield + rim + bowl + inner_cone + radial_flanks + parasitic_peak + ridge_detail + 0.05)
                * edge_fade
        }
        SectorId::Arcadia7 => {
            // Towering twin glacial massifs split by a winding deep alpine canyon.
            let river_x = 0.16 * (z * 3.1).sin();
            let canyon_dist = (x - river_x).abs();
            let gorge_cut = (canyon_dist / 0.28).clamp(0.0, 1.0).powf(1.45);
            let west_massif = 0.62 * (-((x + 0.36).powi(2) * 3.8 + (z + 0.14).powi(2) * 2.1)).exp();
            let east_massif = 0.58 * (-((x - 0.40).powi(2) * 3.5 + (z - 0.18).powi(2) * 2.2)).exp();
            let north_ridge = 0.38 * (-((x + 0.05).powi(2) * 2.6 + (z + 0.54).powi(2) * 6.0)).exp();
            let serration = 0.055 * (x * 9.0 + z * 6.0).sin() * (z * 8.0 - x * 5.0).cos()
                + 0.03 * (x * 14.0 - z * 11.0).cos();
            let h = (west_massif + east_massif + north_ridge + 0.14 + serration) * (0.14 + 0.86 * gorge_cut);
            h * edge_fade
        }
        SectorId::Valles03 => {
            // High Martian plateau sliced by a jagged deep chasm with stepped terraces.
            let trench_axis = z * 0.84 - x * 0.46 + 0.11 * (x * 4.2).sin();
            let d = trench_axis.abs();
            let wall = ((d - 0.10) / 0.28).clamp(0.0, 1.0);
            // Stepped canyon terraces
            let terraced = (wall * 4.0).floor() / 4.0 * 0.28 + wall * 0.72;
            let plateau = 0.46 + 0.12 * (-((x + 0.32).powi(2) + (z + 0.48).powi(2)) * 3.2).exp()
                + 0.10 * (-((x - 0.38).powi(2) + (z - 0.40).powi(2)) * 3.4).exp();
            let fine = 0.028 * (x * 8.0 + z * 7.0).sin() + 0.02 * (x * 13.0 - z * 9.0).cos();
            (0.04 + plateau * terraced + fine) * edge_fade
        }
    };

    raw.clamp(0.02, 0.72)
}

/// Evaluates whether a terrain point sits near a thermal hotspot (volcanic vent / geothermal rift).
fn thermal_intensity(sector: SectorId, x: f32, z: f32) -> f32 {
    match sector {
        SectorId::Olympus1 => {
            let caldera = (-((x * x + z * z) * 14.0)).exp() * 0.85;
            let vent = (-((x - 0.42).powi(2) + (z - 0.14).powi(2)) * 22.0).exp();
            (caldera + vent).clamp(0.0, 1.0)
        }
        SectorId::Arcadia7 => {
            let gorge = (-((x - 0.02).powi(2) + (z - 0.12).powi(2)) * 14.0).exp() * 0.65;
            gorge.clamp(0.0, 1.0)
        }
        SectorId::Valles03 => {
            let rift = (-((x - 0.04).powi(2) + (z - 0.02).powi(2)) * 12.0).exp() * 0.9;
            rift.clamp(0.0, 1.0)
        }
    }
}

fn lerp_color(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let ca = Rgba::from(a);
    let cb = Rgba::from(b);
    let u = t.clamp(0.0, 1.0);
    Rgba {
        r: ca.r + (cb.r - ca.r) * u,
        g: ca.g + (cb.g - ca.g) * u,
        b: ca.b + (cb.b - ca.b) * u,
        a: ca.a + (cb.a - ca.a) * u,
    }
    .into()
}

fn shortest_angle_diff(from: f32, to: f32) -> f32 {
    let mut d = (to - from) % TAU;
    if d > PI {
        d -= TAU;
    } else if d < -PI {
        d += TAU;
    }
    d
}

fn stroke_segment(window: &mut Window, a: Point<Pixels>, b: Point<Pixels>, width: f32, color: Hsla) {
    let mut p = PathBuilder::stroke(px(width));
    p.move_to(a);
    p.line_to(b);
    if let Ok(path) = p.build() {
        window.paint_path(path, color);
    }
}

fn stroke_polyline(window: &mut Window, pts: &[Point<Pixels>], width: f32, color: Hsla) {
    if pts.len() < 2 {
        return;
    }
    let mut p = PathBuilder::stroke(px(width));
    p.move_to(pts[0]);
    for pt in &pts[1..] {
        p.line_to(*pt);
    }
    if let Ok(path) = p.build() {
        window.paint_path(path, color);
    }
}

fn stroke_circle_2d(
    window: &mut Window,
    cx: f32,
    cy: f32,
    r: f32,
    segments: usize,
    width: f32,
    color: Hsla,
) {
    let mut p = PathBuilder::stroke(px(width));
    for i in 0..=segments {
        let ang = (i as f32 / segments as f32) * TAU;
        let pt = point(px(cx + r * ang.cos()), px(cy + r * ang.sin()));
        if i == 0 {
            p.move_to(pt);
        } else {
            p.line_to(pt);
        }
    }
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

fn paint_text(
    window: &mut Window,
    cx: &mut gpui_kit::App,
    pos: Point<Pixels>,
    text: impl Into<SharedString>,
    font_size: f32,
    color: Hsla,
    mono: bool,
) {
    let text: SharedString = text.into();
    let mut font = window.text_style().font();
    font.family = if mono {
        theme::mono_font()
    } else {
        theme::ui_font()
    };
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
        .shape_line(text, px(font_size), &[run], None);
    let _ = line.paint(pos, px(font_size * 1.25), TextAlign::Left, None, window, cx);
}

#[allow(clippy::too_many_arguments)]
fn paint_scene(
    bounds: Bounds<Pixels>,
    snap: &SceneSnapshot,
    t: &MeridianTheme,
    cam: CameraState,
    orbit_phase: f32,
    radar_phase: f32,
    window: &mut Window,
    cx: &mut gpui_kit::App,
) {
    let mask = ContentMask { bounds };
    window.with_content_mask(Some(mask), |window| {
        window.paint_layer(bounds, |window| {
            let ox = bounds.origin.x.as_f32();
            let oy = bounds.origin.y.as_f32();
            let bw = bounds.size.width.as_f32().max(1.0);
            let bh = bounds.size.height.as_f32().max(1.0);
            let center_x = ox + bw * 0.5;
            let center_y = oy + bh * 0.51;
            let proj = Projector::new(bounds, cam);

            // 1. Deep space backdrop + subtle atmospheric radial rings & starfield
            window.paint_quad(fill(bounds, t.scene_bg));
            paint_backdrop(window, ox, oy, bw, bh, center_x, center_y, t);

            // 2. 3D base reference grid & cardinal compass ring
            paint_base_grid(window, cx, &proj, t);

            // 3. Precompute 28x28 terrain mesh vertices & heights
            let mut heights = [[0.0_f32; GRID]; GRID];
            let mut world = [[Vec3::new(0.0, 0.0, 0.0); GRID]; GRID];
            let mut screen: [[Option<Projected>; GRID]; GRID] = [[None; GRID]; GRID];
            let span = 2.0_f32;
            let step = span / (GRID - 1) as f32;
            for iz in 0..GRID {
                let wz = -1.0 + iz as f32 * step;
                for ix in 0..GRID {
                    let wx = -1.0 + ix as f32 * step;
                    let h = terrain_height(snap.sector, wx, wz);
                    heights[iz][ix] = h;
                    let v = Vec3::new(wx, h, wz);
                    world[iz][ix] = v;
                    screen[iz][ix] = proj.project(v);
                }
            }

            // 4. Depth-sorted 3D terrain facets + directional shading + wireframe
            if snap.layers.terrain_mesh {
                paint_terrain_mesh(
                    window,
                    snap.sector,
                    snap.layers.thermal_glow,
                    &heights,
                    &world,
                    &screen,
                    t,
                );
            }

            // 5. Marching-squares glowing elevation contour rings
            if snap.layers.elevation_contours {
                paint_contours(window, &heights, &proj, t);
            }

            // 6. 3D tilted elliptical orbital arcs + satellites + nadir scan cones
            if snap.layers.orbital_arcs {
                paint_orbits(window, cx, bounds, snap, &proj, orbit_phase, t);
            }

            // 7. 3D ground beacon pins + animated radar rings + selected callout (layered cleanly above paths)
            if snap.layers.beacons {
                paint_beacons(window, cx, bounds, snap, &proj, radar_phase, t);
            }

            // 8. Precision corner HUD brackets & crisp monospace telemetry overlays
            window.paint_layer(bounds, |window| {
                paint_hud_overlay(window, cx, bounds, snap, cam, t);
            });
        });
    });
}

#[allow(clippy::too_many_arguments)]
fn paint_backdrop(
    window: &mut Window,
    ox: f32,
    oy: f32,
    bw: f32,
    bh: f32,
    cx: f32,
    cy: f32,
    t: &MeridianTheme,
) {
    // Subtle translucent atmospheric glow behind the 3D landmass
    let glow_radii: &[(f32, f32)] = &[
        (bh * 0.48, if t.is_dark { 0.035 } else { 0.04 }),
        (bh * 0.34, if t.is_dark { 0.055 } else { 0.05 }),
        (bh * 0.21, if t.is_dark { 0.065 } else { 0.04 }),
    ];
    for &(r, alpha) in glow_radii {
        paint_dot(window, cx, cy, r, t.accent.opacity(alpha));
    }

    // Concentric subtle aerospace radar azimuth rings
    for (idx, frac) in [0.22_f32, 0.36, 0.50, 0.65].iter().enumerate() {
        let r = bw.min(bh) * *frac;
        let alpha = if idx == 2 {
            if t.is_dark { 0.14 } else { 0.18 }
        } else if t.is_dark {
            0.075
        } else {
            0.11
        };
        stroke_circle_2d(window, cx, cy, r, 72, 1.0, t.scene_grid.opacity(alpha * 4.0).min_alpha_clamp(alpha));
    }

    // Subtle deterministic celestial starfield / telemetry dust
    if t.is_dark {
        for i in 0..42_u32 {
            let fx = ((i.wrapping_mul(73_856_093) ^ 0x5A17) % 1000) as f32 / 1000.0;
            let fy = ((i.wrapping_mul(19_349_663) ^ 0x9E37) % 1000) as f32 / 1000.0;
            let sx = ox + fx * bw;
            let sy = oy + fy * bh;
            let dist = ((sx - cx).powi(2) + (sy - cy).powi(2)).sqrt();
            if dist < bw.min(bh) * 0.25 {
                continue;
            }
            let r = if i % 7 == 0 { 1.3 } else { 0.85 };
            let a = if i % 5 == 0 { 0.28 } else { 0.14 };
            paint_dot(window, sx, sy, r, t.text.opacity(a));
        }
    }
}

trait AlphaClamp {
    fn min_alpha_clamp(self, a: f32) -> Self;
}

impl AlphaClamp for Hsla {
    fn min_alpha_clamp(self, a: f32) -> Self {
        self.alpha(a.clamp(0.0, 1.0))
    }
}

fn paint_base_grid(
    window: &mut Window,
    cx: &mut gpui_kit::App,
    proj: &Projector,
    t: &MeridianTheme,
) {
    let grid_col = t.scene_grid.opacity(if t.is_dark { 0.45 } else { 0.55 });
    let half = 1.08_f32;
    let lines = 9;
    for i in 0..=lines {
        let u = -half + (i as f32 / lines as f32) * (half * 2.0);
        if let (Some(a), Some(b)) = (
            proj.pt(Vec3::new(u, 0.0, -half)),
            proj.pt(Vec3::new(u, 0.0, half)),
        ) {
            stroke_segment(window, a, b, 0.8, grid_col);
        }
        if let (Some(a), Some(b)) = (
            proj.pt(Vec3::new(-half, 0.0, u)),
            proj.pt(Vec3::new(half, 0.0, u)),
        ) {
            stroke_segment(window, a, b, 0.8, grid_col);
        }
    }

    // Projected 3D circular azimuth compass ring around the terrain base
    let ring_r = 1.24_f32;
    let ring_col = t.accent.opacity(if t.is_dark { 0.24 } else { 0.30 });
    let mut ring_pts = Vec::with_capacity(65);
    for i in 0..=64 {
        let a = (i as f32 / 64.0) * TAU;
        if let Some(pt) = proj.pt(Vec3::new(ring_r * a.cos(), 0.0, ring_r * a.sin())) {
            ring_pts.push(pt);
        }
    }
    stroke_polyline(window, &ring_pts, 1.0, ring_col);

    // Compass tick marks + cardinal letters (`N`, `E`, `S`, `W`)
    let cardinals = [
        (0.0_f32, -1.0_f32, "N"),
        (1.0_f32, 0.0_f32, "E"),
        (0.0_f32, 1.0_f32, "S"),
        (-1.0_f32, 0.0_f32, "W"),
    ];
    for &(dx, dz, lbl) in &cardinals {
        if let (Some(a), Some(b)) = (
            proj.pt(Vec3::new(dx * 1.18, 0.0, dz * 1.18)),
            proj.pt(Vec3::new(dx * 1.29, 0.0, dz * 1.29)),
        ) {
            stroke_segment(window, a, b, 1.4, t.accent.opacity(0.65));
        }
        if let Some(p) = proj.project(Vec3::new(dx * 1.37, 0.02, dz * 1.37)) {
            paint_text(
                window,
                cx,
                point(px(p.sx - 4.0), px(p.sy - 6.0)),
                lbl,
                10.0,
                t.accent.opacity(0.75),
                true,
            );
        }
    }
}

fn paint_terrain_mesh(
    window: &mut Window,
    sector: SectorId,
    thermal_glow: bool,
    heights: &[[f32; GRID]; GRID],
    world: &[[Vec3; GRID]; GRID],
    screen: &[[Option<Projected>; GRID]; GRID],
    t: &MeridianTheme,
) {
    struct QuadCell {
        iz: usize,
        ix: usize,
        depth: f32,
        p00: Projected,
        p10: Projected,
        p11: Projected,
        p01: Projected,
    }

    let mut cells = Vec::with_capacity((GRID - 1) * (GRID - 1));
    for iz in 0..(GRID - 1) {
        for ix in 0..(GRID - 1) {
            if let (Some(p00), Some(p10), Some(p11), Some(p01)) = (
                screen[iz][ix],
                screen[iz][ix + 1],
                screen[iz + 1][ix + 1],
                screen[iz + 1][ix],
            ) {
                let depth = (p00.depth + p10.depth + p11.depth + p01.depth) * 0.25;
                cells.push(QuadCell {
                    iz,
                    ix,
                    depth,
                    p00,
                    p10,
                    p11,
                    p01,
                });
            }
        }
    }
    // Painter's algorithm: far -> near
    cells.sort_by(|a, b| b.depth.total_cmp(&a.depth));

    let light_dir = Vec3::new(0.55, 0.78, -0.35).normalize();

    for cell in &cells {
        let iz = cell.iz;
        let ix = cell.ix;
        let avg_h = (heights[iz][ix]
            + heights[iz][ix + 1]
            + heights[iz + 1][ix + 1]
            + heights[iz + 1][ix])
            * 0.25;
        let h_norm = ((avg_h - 0.03) / 0.62).clamp(0.0, 1.0);

        // Compute directional normal shading
        let v0 = world[iz][ix];
        let v1 = world[iz][ix + 1];
        let v2 = world[iz + 1][ix];
        let normal = v2.sub(v0).cross(v1.sub(v0)).normalize();
        let ndotl = normal.dot(light_dir).abs().clamp(0.0, 1.0);
        let shade = 0.52 + 0.48 * ndotl;

        // Filled translucent terrain facet
        let mut fill_col = lerp_color(t.terrain_fill_low, t.terrain_fill_high, h_norm);
        if thermal_glow {
            let cx_w = (v0.x + world[iz + 1][ix + 1].x) * 0.5;
            let cz_w = (v0.z + world[iz + 1][ix + 1].z) * 0.5;
            let heat = thermal_intensity(sector, cx_w, cz_w);
            if heat > 0.12 {
                fill_col = lerp_color(fill_col, t.caution.opacity(0.42), heat * 0.72);
            }
        }
        let fill_alpha = (if t.is_dark { 0.18 + h_norm * 0.28 } else { 0.14 + h_norm * 0.22 }) * shade;
        let mut poly = PathBuilder::fill();
        poly.move_to(point(px(cell.p00.sx), px(cell.p00.sy)));
        poly.line_to(point(px(cell.p10.sx), px(cell.p10.sy)));
        poly.line_to(point(px(cell.p11.sx), px(cell.p11.sy)));
        poly.line_to(point(px(cell.p01.sx), px(cell.p01.sy)));
        poly.close();
        if let Ok(path) = poly.build() {
            window.paint_path(path, fill_col.alpha(fill_alpha));
        }

        // Elevation-graded wireframe edges
        let wire_base = if h_norm < 0.5 {
            lerp_color(t.terrain_low, t.terrain_mid, h_norm * 2.0)
        } else {
            lerp_color(t.terrain_mid, t.terrain_high, (h_norm - 0.5) * 2.0)
        };
        let wire_col = if thermal_glow {
            let cx_w = (v0.x + world[iz + 1][ix + 1].x) * 0.5;
            let cz_w = (v0.z + world[iz + 1][ix + 1].z) * 0.5;
            let heat = thermal_intensity(sector, cx_w, cz_w);
            if heat > 0.25 {
                lerp_color(wire_base, t.caution, heat * 0.55)
            } else {
                wire_base
            }
        } else {
            wire_base
        };
        let wire_alpha = (0.28 + h_norm * 0.62) * (0.68 + 0.32 * ndotl);
        let stroke_w = if h_norm > 0.62 { 1.35 } else { 0.95 };

        let mut wire = PathBuilder::stroke(px(stroke_w));
        wire.move_to(point(px(cell.p10.sx), px(cell.p10.sy)));
        wire.line_to(point(px(cell.p00.sx), px(cell.p00.sy)));
        wire.line_to(point(px(cell.p01.sx), px(cell.p01.sy)));
        if let Ok(path) = wire.build() {
            window.paint_path(path, wire_col.alpha(wire_alpha));
        }
    }
}

/// Marching-squares contour isolines projected directly over the 3D terrain surface.
fn paint_contours(
    window: &mut Window,
    heights: &[[f32; GRID]; GRID],
    proj: &Projector,
    t: &MeridianTheme,
) {
    let levels: &[(f32, f32)] = &[
        (0.20, 0.35),
        (0.34, 0.52),
        (0.47, 0.72),
        (0.58, 0.92),
    ];
    let step = 2.0_f32 / (GRID - 1) as f32;

    for &(lvl, alpha) in levels {
        let color = if lvl > 0.50 {
            t.accent_bright.opacity(alpha)
        } else {
            t.accent.opacity(alpha)
        };
        let width = if lvl > 0.50 { 1.65 } else { 1.15 };

        for iz in 0..(GRID - 1) {
            let z0 = -1.0 + iz as f32 * step;
            let z1 = z0 + step;
            for ix in 0..(GRID - 1) {
                let x0 = -1.0 + ix as f32 * step;
                let x1 = x0 + step;
                let h00 = heights[iz][ix];
                let h10 = heights[iz][ix + 1];
                let h11 = heights[iz + 1][ix + 1];
                let h01 = heights[iz + 1][ix];

                let mut crossings = [Vec3::new(0.0, 0.0, 0.0); 4];
                let mut count = 0usize;

                let mut check_edge = |ax: f32, az: f32, ah: f32, bx: f32, bz: f32, bh: f32| {
                    if (ah < lvl) != (bh < lvl) && (bh - ah).abs() > 1e-5 {
                        let u = ((lvl - ah) / (bh - ah)).clamp(0.0, 1.0);
                        crossings[count] = Vec3::new(ax + (bx - ax) * u, lvl + 0.008, az + (bz - az) * u);
                        count += 1;
                    }
                };
                check_edge(x0, z0, h00, x1, z0, h10);
                check_edge(x1, z0, h10, x1, z1, h11);
                check_edge(x1, z1, h11, x0, z1, h01);
                check_edge(x0, z1, h01, x0, z0, h00);

                if count >= 2
                    && let (Some(a), Some(b)) = (proj.pt(crossings[0]), proj.pt(crossings[1]))
                {
                    stroke_segment(window, a, b, width, color);
                }
            }
        }
    }
}

/// Evaluates a 3D tilted elliptical orbital position for satellite index `i` at angle `theta`.
fn orbital_point(sat: &Satellite, idx: usize, theta: f32) -> Vec3 {
    let ra = 1.24 + idx as f32 * 0.11;
    let rb = 0.96 + idx as f32 * 0.08;
    let tilt = (sat.inclination_deg * 0.42).to_radians();
    let yaw_node = idx as f32 * 1.12 + 0.25;

    let lx = ra * theta.cos();
    let lz = rb * theta.sin();
    let ly = 0.46 + idx as f32 * 0.08 + lz * tilt.sin() * 0.55;
    let lz_tilted = lz * tilt.cos();

    let wx = lx * yaw_node.cos() - lz_tilted * yaw_node.sin();
    let wz = lx * yaw_node.sin() + lz_tilted * yaw_node.cos();
    Vec3::new(wx, ly, wz)
}

fn sat_color(band: u32, t: &MeridianTheme) -> Hsla {
    match band {
        1 => t.nominal,
        2 => t.caution,
        _ => t.orbit_arc,
    }
}

fn paint_orbits(
    window: &mut Window,
    cx: &mut gpui_kit::App,
    bounds: Bounds<Pixels>,
    snap: &SceneSnapshot,
    proj: &Projector,
    orbit_phase: f32,
    t: &MeridianTheme,
) {
    let min_x = bounds.origin.x.as_f32() + 14.0;
    let max_x = bounds.origin.x.as_f32() + bounds.size.width.as_f32() - 128.0;
    let min_y = bounds.origin.y.as_f32() + 44.0;
    let max_y = bounds.origin.y.as_f32() + bounds.size.height.as_f32() - 48.0;
    let segs = 72usize;
    for (idx, sat) in snap.satellites.iter().enumerate() {
        let base_col = sat_color(sat.band, t);

        // Draw tilted elliptical orbital ring with front/back depth attenuation
        for s in 0..segs {
            let a0 = (s as f32 / segs as f32) * TAU;
            let a1 = ((s + 1) as f32 / segs as f32) * TAU;
            let p0 = orbital_point(sat, idx, a0);
            let p1 = orbital_point(sat, idx, a1);
            if let (Some(pr0), Some(pr1)) = (proj.project(p0), proj.project(p1)) {
                let front = ((3.4 - pr0.depth) / 1.8).clamp(0.22, 0.85);
                let alpha = if t.is_dark { front * 0.65 } else { front * 0.72 };
                stroke_segment(
                    window,
                    point(px(pr0.sx), px(pr0.sy)),
                    point(px(pr1.sx), px(pr1.sy)),
                    if front > 0.55 { 1.4 } else { 0.9 },
                    base_col.opacity(alpha),
                );
            }
        }

        // Moving satellite marker + velocity tangent + nadir scan cone onto terrain!
        let sat_theta = sat.phase_offset + orbit_phase * sat.speed_mult;
        let sat_pos = orbital_point(sat, idx, sat_theta);
        let sat_next = orbital_point(sat, idx, sat_theta + 0.14);

        // Clamped nadir projection onto terrain
        let gx = (sat_pos.x * 0.52).clamp(-0.82, 0.82);
        let gz = (sat_pos.z * 0.52).clamp(-0.82, 0.82);
        let gh = terrain_height(snap.sector, gx, gz);

        if let Some(sp) = proj.project(sat_pos) {
            // Nadir scan cone & ground footprint for primary and SAR satellites
            if idx < 2 {
                let foot_r = 0.16;
                let mut foot_pts = Vec::with_capacity(21);
                for k in 0..=20 {
                    let ang = (k as f32 / 20.0) * TAU;
                    let fx = (gx + foot_r * ang.cos()).clamp(-0.96, 0.96);
                    let fz = (gz + foot_r * ang.sin()).clamp(-0.96, 0.96);
                    let fh = terrain_height(snap.sector, fx, fz) + 0.01;
                    if let Some(fp) = proj.pt(Vec3::new(fx, fh, fz)) {
                        foot_pts.push(fp);
                    }
                }
                if foot_pts.len() >= 12 {
                    let left_pt = foot_pts[0];
                    let right_pt = foot_pts[foot_pts.len() / 2];
                    let mut cone = PathBuilder::fill();
                    cone.move_to(point(px(sp.sx), px(sp.sy)));
                    cone.line_to(left_pt);
                    cone.line_to(right_pt);
                    cone.close();
                    if let Ok(path) = cone.build() {
                        window.paint_path(path, base_col.opacity(if t.is_dark { 0.11 } else { 0.10 }));
                    }
                    stroke_segment(
                        window,
                        point(px(sp.sx), px(sp.sy)),
                        left_pt,
                        0.9,
                        base_col.opacity(0.32),
                    );
                    stroke_segment(
                        window,
                        point(px(sp.sx), px(sp.sy)),
                        right_pt,
                        0.9,
                        base_col.opacity(0.32),
                    );
                    stroke_polyline(window, &foot_pts, 1.25, base_col.opacity(0.60));
                }

                // Nadir center laser line
                if let Some(gp) = proj.pt(Vec3::new(gx, gh + 0.01, gz)) {
                    stroke_segment(
                        window,
                        point(px(sp.sx), px(sp.sy)),
                        gp,
                        1.0,
                        base_col.opacity(0.40),
                    );
                }
            }

            // Velocity vector
            if let Some(np) = proj.project(sat_next) {
                stroke_segment(
                    window,
                    point(px(sp.sx), px(sp.sy)),
                    point(px(np.sx), px(np.sy)),
                    1.6,
                    base_col.opacity(0.85),
                );
            }

            // Glowing satellite halo + crisp core diamond
            paint_dot(window, sp.sx, sp.sy, 8.5, base_col.opacity(0.20));
            paint_dot(window, sp.sx, sp.sy, 4.2, base_col);
            paint_dot(window, sp.sx, sp.sy, 1.8, t.text);

            // Sleek floating satellite telemetry tag (clamped inside viewport and layered above paths)
            let tag = format!("{} · {}km", sat.id, sat.altitude_km);
            let tag_x = (sp.sx + 10.0).clamp(min_x, max_x.max(min_x));
            let tag_y = (sp.sy - 11.0).clamp(min_y, max_y.max(min_y));
            window.paint_layer(bounds, |window| {
                window.paint_quad(quad(
                    Bounds {
                        origin: point(px(tag_x - 4.0), px(tag_y - 2.0)),
                        size: size(px(116.0), px(17.0)),
                    },
                    Corners::all(px(4.0)),
                    t.card_elevated.opacity(if t.is_dark { 0.94 } else { 0.97 }),
                    Edges::all(px(1.0)),
                    base_col.opacity(0.65),
                    BorderStyle::Solid,
                ));
                paint_text(
                    window,
                    cx,
                    point(px(tag_x), px(tag_y)),
                    tag,
                    9.5,
                    t.text,
                    true,
                );
            });
        }
    }
}

fn beacon_color(status: BeaconStatus, t: &MeridianTheme) -> Hsla {
    match status {
        BeaconStatus::Nominal => t.nominal,
        BeaconStatus::Degraded => t.caution,
        BeaconStatus::Alert => t.anomaly,
    }
}

fn paint_beacons(
    window: &mut Window,
    cx: &mut gpui_kit::App,
    bounds: Bounds<Pixels>,
    snap: &SceneSnapshot,
    proj: &Projector,
    radar_phase: f32,
    t: &MeridianTheme,
) {
    let mut selected_callout: Option<(Projected, &Beacon, Hsla)> = None;

    for b in &snap.beacons {
        if b.sector != snap.sector {
            continue;
        }
        let is_sel = b.id == snap.selected_beacon_id;
        let col = beacon_color(b.status, t);
        let gh = terrain_height(snap.sector, b.world_x, b.world_z);
        let stalk_h = if is_sel { 0.24 } else { 0.14 };

        let base_3d = Vec3::new(b.world_x, gh + 0.008, b.world_z);
        let tip_3d = Vec3::new(b.world_x, gh + stalk_h, b.world_z);

        let (Some(base_p), Some(tip_p)) = (proj.project(base_3d), proj.project(tip_3d)) else {
            continue;
        };

        // Selected beacon: animated concentric 3D ground radar rings + optional ping pulse
        if is_sel {
            for ring_i in 0..2 {
                let p = (radar_phase + ring_i as f32 * 0.5) % 1.0;
                let rr = 0.04 + p * 0.19;
                let alpha = (1.0 - p) * 0.82;
                let mut ring_pts = Vec::with_capacity(29);
                for k in 0..=28 {
                    let ang = (k as f32 / 28.0) * TAU;
                    let rx = (b.world_x + rr * ang.cos()).clamp(-0.98, 0.98);
                    let rz = (b.world_z + rr * ang.sin()).clamp(-0.98, 0.98);
                    let rh = terrain_height(snap.sector, rx, rz) + 0.014;
                    if let Some(pt) = proj.pt(Vec3::new(rx, rh, rz)) {
                        ring_pts.push(pt);
                    }
                }
                stroke_polyline(window, &ring_pts, 1.6, t.accent.opacity(alpha));
            }

            if snap.ping_pulse > 0.01 {
                let p = 1.0 - snap.ping_pulse;
                let rr = 0.06 + p * 0.42;
                let mut ping_pts = Vec::with_capacity(33);
                for k in 0..=32 {
                    let ang = (k as f32 / 32.0) * TAU;
                    let rx = (b.world_x + rr * ang.cos()).clamp(-0.98, 0.98);
                    let rz = (b.world_z + rr * ang.sin()).clamp(-0.98, 0.98);
                    let rh = terrain_height(snap.sector, rx, rz) + 0.02;
                    if let Some(pt) = proj.pt(Vec3::new(rx, rh, rz)) {
                        ping_pts.push(pt);
                    }
                }
                stroke_polyline(window, &ping_pts, 2.2, t.accent_bright.opacity(snap.ping_pulse));
            }
        }

        // Ground anchor + vertical elevation stalk
        paint_dot(window, base_p.sx, base_p.sy, 2.6, col.opacity(0.8));
        stroke_segment(
            window,
            point(px(base_p.sx), px(base_p.sy)),
            point(px(tip_p.sx), px(tip_p.sy)),
            if is_sel { 2.0 } else { 1.3 },
            if is_sel { t.accent_bright } else { col.opacity(0.85) },
        );

        // Beacon core & halo
        if is_sel {
            paint_dot(window, tip_p.sx, tip_p.sy, 10.0, t.accent.opacity(0.24));
            stroke_circle_2d(window, tip_p.sx, tip_p.sy, 9.5, 24, 1.3, t.accent_bright.opacity(0.85));
            paint_dot(window, tip_p.sx, tip_p.sy, 4.5, col);
            paint_dot(window, tip_p.sx, tip_p.sy, 1.8, t.text);
            selected_callout = Some((tip_p, b, col));
        } else {
            paint_dot(window, tip_p.sx, tip_p.sy, 6.2, col.opacity(0.20));
            paint_dot(window, tip_p.sx, tip_p.sy, 3.3, col);
            paint_text(
                window,
                cx,
                point(px(tip_p.sx + 7.0), px(tip_p.sy - 6.0)),
                b.id.clone(),
                9.0,
                t.text_dim.opacity(0.92),
                true,
            );
        }
    }

    // Render selected beacon floating callout pill in its own paint layer cleanly above all 3D paths
    if let Some((tip_p, b, col)) = selected_callout {
        let box_w = 198.0;
        let box_h = 38.0;
        let max_x = bounds.origin.x.as_f32() + bounds.size.width.as_f32() - box_w - 14.0;
        let min_x = bounds.origin.x.as_f32() + 14.0;
        let min_y = bounds.origin.y.as_f32() + 50.0;
        let max_y = bounds.origin.y.as_f32() + bounds.size.height.as_f32() - box_h - 46.0;
        let elbow_x = (tip_p.sx + 24.0).clamp(min_x, max_x.max(min_x));
        let elbow_y = (tip_p.sy - 32.0).clamp(min_y, max_y.max(min_y));
        stroke_segment(
            window,
            point(px(tip_p.sx + 7.0), px(tip_p.sy - 7.0)),
            point(px(elbow_x), px(elbow_y + 14.0)),
            1.4,
            t.accent_bright.opacity(0.9),
        );
        window.paint_layer(bounds, |window| {
            window.paint_quad(quad(
                Bounds {
                    origin: point(px(elbow_x), px(elbow_y - 4.0)),
                    size: size(px(box_w), px(box_h)),
                },
                Corners::all(px(6.0)),
                t.panel.opacity(if t.is_dark { 0.96 } else { 0.98 }),
                Edges::all(px(1.0)),
                t.accent.opacity(0.85),
                BorderStyle::Solid,
            ));
            paint_dot(window, elbow_x + 11.0, elbow_y + 8.0, 3.3, col);
            paint_text(
                window,
                cx,
                point(px(elbow_x + 20.0), px(elbow_y + 2.0)),
                format!("{} · {}", b.id, b.status.label()),
                10.0,
                t.text,
                true,
            );
            paint_text(
                window,
                cx,
                point(px(elbow_x + 10.0), px(elbow_y + 17.0)),
                format!(
                    "ALT {:+}m · {} dBm · {}%",
                    b.altitude_m, b.signal_dbm, b.battery_pct
                ),
                9.5,
                t.text_secondary,
                true,
            );
        });
    }
}

fn paint_hud_overlay(
    window: &mut Window,
    cx: &mut gpui_kit::App,
    bounds: Bounds<Pixels>,
    snap: &SceneSnapshot,
    cam: CameraState,
    t: &MeridianTheme,
) {
    let ox = bounds.origin.x.as_f32();
    let oy = bounds.origin.y.as_f32();
    let bw = bounds.size.width.as_f32();
    let bh = bounds.size.height.as_f32();
    let pad = 16.0;
    let leg = 18.0;
    let reticle_col = t.accent.opacity(if t.is_dark { 0.45 } else { 0.50 });

    // 4 precision corner targeting brackets
    let corners = [
        // Top-left
        (ox + pad, oy + pad, leg, 0.0, 0.0, leg),
        // Top-right
        (ox + bw - pad, oy + pad, -leg, 0.0, 0.0, leg),
        // Bottom-left
        (ox + pad, oy + bh - pad, leg, 0.0, 0.0, -leg),
        // Bottom-right
        (ox + bw - pad, oy + bh - pad, -leg, 0.0, 0.0, -leg),
    ];
    for &(x, y, dx1, dy1, dx2, dy2) in &corners {
        stroke_segment(
            window,
            point(px(x), px(y)),
            point(px(x + dx1), px(y + dy1)),
            1.5,
            reticle_col,
        );
        stroke_segment(
            window,
            point(px(x), px(y)),
            point(px(x + dx2), px(y + dy2)),
            1.5,
            reticle_col,
        );
    }

    // Top-left telemetry strip
    let yaw_deg = cam.yaw.to_degrees().rem_euclid(360.0);
    let pitch_deg = cam.pitch.to_degrees();
    let hud_tl = format!(
        "{}  ·  {}  ·  YAW {:05.1}°  PITCH {:04.1}°",
        snap.sector.code(),
        snap.sector.peak_elevation_label(),
        yaw_deg,
        pitch_deg
    );
    window.paint_quad(quad(
        Bounds {
            origin: point(px(ox + 26.0), px(oy + 22.0)),
            size: size(px(336.0), px(24.0)),
        },
        Corners::all(px(6.0)),
        t.card.opacity(if t.is_dark { 0.78 } else { 0.88 }),
        Edges::all(px(1.0)),
        t.border.opacity(0.85),
        BorderStyle::Solid,
    ));
    paint_dot(window, ox + 37.0, oy + 34.0, 3.0, t.accent);
    paint_text(
        window,
        cx,
        point(px(ox + 46.0), px(oy + 27.5)),
        hud_tl,
        10.5,
        t.text_secondary,
        true,
    );

    // Top-right orbital lock pill
    let hud_tr = format!(
        "AOS LOCK  ·  MRD-SAT-01  ·  {} BEACONS",
        snap.beacons
            .iter()
            .filter(|b| b.sector == snap.sector)
            .count()
    );
    let tr_w = 246.0;
    window.paint_quad(quad(
        Bounds {
            origin: point(px(ox + bw - tr_w - 26.0), px(oy + 22.0)),
            size: size(px(tr_w), px(24.0)),
        },
        Corners::all(px(6.0)),
        t.card.opacity(if t.is_dark { 0.78 } else { 0.88 }),
        Edges::all(px(1.0)),
        t.border.opacity(0.85),
        BorderStyle::Solid,
    ));
    paint_dot(window, ox + bw - tr_w - 15.0, oy + 34.0, 3.0, t.nominal);
    paint_text(
        window,
        cx,
        point(px(ox + bw - tr_w - 6.0), px(oy + 27.5)),
        hud_tr,
        10.5,
        t.text_secondary,
        true,
    );

    // Bottom-left active layer legend strip
    let active_layers = [
        snap.layers.terrain_mesh.then_some("DEM 28×28"),
        snap.layers.elevation_contours.then_some("CONTOURS"),
        snap.layers.orbital_arcs.then_some("3 ORBITS"),
        snap.layers.beacons.then_some("BEACONS"),
        snap.layers.thermal_glow.then_some("THERMAL"),
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join("  ·  ");
    paint_text(
        window,
        cx,
        point(px(ox + 26.0), px(oy + bh - 34.0)),
        if active_layers.is_empty() {
            "ALL LAYERS HIDDEN — TOGGLE IN RAIL".to_string()
        } else {
            format!("LIVE RENDER  |  {active_layers}  |  DRAG TO ORBIT")
        },
        10.0,
        t.text_dim.opacity(0.9),
        true,
    );
}
