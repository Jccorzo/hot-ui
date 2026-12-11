//! Theme tokens, 3 built-in aerospace palettes, and live `hot-theme.json` reloader.

use std::path::Path;
use std::rc::Rc;

use gpui_kit::component::{Theme, ThemeConfig, ThemeMode};
use gpui_kit::{App, Global, Hsla, Pixels, Rgba, SharedString, Window, px, rgb};
use serde::{Deserialize, Serialize};

/// Built-in curated Meridian palettes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, hot_ui::HotValue)]
pub enum ThemePreset {
    /// Deep orbital obsidian with electric cyan accents.
    Obsidian,
    /// Tactical warm carbon with solar amber accents.
    Solaris,
    /// High-clarity daylight aerospace laboratory theme.
    Alabaster,
}

impl ThemePreset {
    /// Human-readable display label.
    pub fn label(self) -> &'static str {
        match self {
            ThemePreset::Obsidian => "Obsidian",
            ThemePreset::Solaris => "Solaris",
            ThemePreset::Alabaster => "Alabaster",
        }
    }

    /// Cycles to the next palette (`T` keyboard shortcut).
    pub fn next(self) -> Self {
        match self {
            ThemePreset::Obsidian => ThemePreset::Solaris,
            ThemePreset::Solaris => ThemePreset::Alabaster,
            ThemePreset::Alabaster => ThemePreset::Obsidian,
        }
    }

    /// Returns the JSON-serializable [`ThemeFile`] for this preset.
    pub fn theme_file(self) -> ThemeFile {
        match self {
            ThemePreset::Obsidian => ThemeFile::obsidian_cyan(),
            ThemePreset::Solaris => ThemeFile::solaris_amber(),
            ThemePreset::Alabaster => ThemeFile::alabaster_lab(),
        }
    }
}

/// Appearance polarity for syncing GPUI-kit native controls (`Input`, scrollbars).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Appearance {
    Dark,
    Light,
}

/// Live-editable JSON theme schema (`hot-theme.json`).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ThemeFile {
    pub name: String,
    pub preset: ThemePreset,
    pub appearance: Appearance,
    pub canvas: String,
    pub topbar: String,
    pub panel: String,
    pub card: String,
    pub card_elevated: String,
    pub card_hover: String,
    pub input_bg: String,
    pub border: String,
    pub border_subtle: String,
    pub border_strong: String,
    pub text: String,
    pub text_secondary: String,
    pub text_dim: String,
    pub accent: String,
    pub accent_bright: String,
    pub nominal: String,
    pub caution: String,
    pub anomaly: String,
    pub scene_bg: String,
    pub scene_grid: String,
    pub terrain_low: String,
    pub terrain_mid: String,
    pub terrain_high: String,
    pub orbit_arc: String,
}

impl ThemeFile {
    /// Palette 1: **Obsidian Cyan** (default dark aerospace studio).
    pub fn obsidian_cyan() -> Self {
        Self {
            name: "Obsidian Cyan".into(),
            preset: ThemePreset::Obsidian,
            appearance: Appearance::Dark,
            canvas: "#080C12".into(),
            topbar: "#0B111A".into(),
            panel: "#0E1521".into(),
            card: "#131C2B".into(),
            card_elevated: "#182336".into(),
            card_hover: "#1D2A40".into(),
            input_bg: "#090E16".into(),
            border: "#1E2C42".into(),
            border_subtle: "#162033".into(),
            border_strong: "#2C4263".into(),
            text: "#F1F5F9".into(),
            text_secondary: "#B8C7DC".into(),
            text_dim: "#7C8EA6".into(),
            accent: "#22D3EE".into(),
            accent_bright: "#67E8F9".into(),
            nominal: "#34D399".into(),
            caution: "#F59E0B".into(),
            anomaly: "#FB7185".into(),
            scene_bg: "#060A10".into(),
            scene_grid: "#1B2C44".into(),
            terrain_low: "#1D4468".into(),
            terrain_mid: "#0E8AA8".into(),
            terrain_high: "#38E8FF".into(),
            orbit_arc: "#38BDF8".into(),
        }
    }

    /// Palette 2: **Solaris Amber** (tactical warm obsidian & gold).
    pub fn solaris_amber() -> Self {
        Self {
            name: "Solaris Amber".into(),
            preset: ThemePreset::Solaris,
            appearance: Appearance::Dark,
            canvas: "#0C0A09".into(),
            topbar: "#130F0D".into(),
            panel: "#171311".into(),
            card: "#1F1916".into(),
            card_elevated: "#29211C".into(),
            card_hover: "#332822".into(),
            input_bg: "#100D0B".into(),
            border: "#342820".into(),
            border_subtle: "#261E18".into(),
            border_strong: "#4F3B2E".into(),
            text: "#FAF5F0".into(),
            text_secondary: "#D8C8BC".into(),
            text_dim: "#9E8B7D".into(),
            accent: "#F59E0B".into(),
            accent_bright: "#FCD34D".into(),
            nominal: "#34D399".into(),
            caution: "#FB923C".into(),
            anomaly: "#F43F5E".into(),
            scene_bg: "#090706".into(),
            scene_grid: "#36271D".into(),
            terrain_low: "#593218".into(),
            terrain_mid: "#C96A14".into(),
            terrain_high: "#FBBF24".into(),
            orbit_arc: "#FB923C".into(),
        }
    }

    /// Palette 3: **Alabaster Lab** (ultra-clean daylight aerospace light mode).
    pub fn alabaster_lab() -> Self {
        Self {
            name: "Alabaster Lab".into(),
            preset: ThemePreset::Alabaster,
            appearance: Appearance::Light,
            canvas: "#F2F5FA".into(),
            topbar: "#FFFFFF".into(),
            panel: "#F8FAFD".into(),
            card: "#FFFFFF".into(),
            card_elevated: "#EEF3F9".into(),
            card_hover: "#E4ECF6".into(),
            input_bg: "#F1F5F9".into(),
            border: "#D5DFEC".into(),
            border_subtle: "#E5ECF5".into(),
            border_strong: "#B6C6DC".into(),
            text: "#0F172A".into(),
            text_secondary: "#334155".into(),
            text_dim: "#64748B".into(),
            accent: "#0284C7".into(),
            accent_bright: "#0EA5E9".into(),
            nominal: "#059669".into(),
            caution: "#D97706".into(),
            anomaly: "#E11D48".into(),
            scene_bg: "#E9F0F8".into(),
            scene_grid: "#C4D3E6".into(),
            terrain_low: "#64748B".into(),
            terrain_mid: "#0369A1".into(),
            terrain_high: "#0284C7".into(),
            orbit_arc: "#0284C7".into(),
        }
    }

    /// Parses a JSON theme file from disk.
    pub fn load(path: &Path) -> Result<Self, String> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| format!("failed reading {}: {e}", path.display()))?;
        serde_json::from_str::<Self>(&raw)
            .map_err(|e| format!("invalid theme JSON in {}: {e}", path.display()))
    }

    /// Resolves all hex color strings into a GPUI [`MeridianTheme`].
    pub fn resolve(&self) -> Result<MeridianTheme, String> {
        let is_dark = self.appearance == Appearance::Dark;
        let canvas = parse_hex(&self.canvas, "canvas")?;
        let topbar = parse_hex(&self.topbar, "topbar")?;
        let panel = parse_hex(&self.panel, "panel")?;
        let card = parse_hex(&self.card, "card")?;
        let card_elevated = parse_hex(&self.card_elevated, "card_elevated")?;
        let card_hover = parse_hex(&self.card_hover, "card_hover")?;
        let input_bg = parse_hex(&self.input_bg, "input_bg")?;
        let border = parse_hex(&self.border, "border")?;
        let border_subtle = parse_hex(&self.border_subtle, "border_subtle")?;
        let border_strong = parse_hex(&self.border_strong, "border_strong")?;
        let text = parse_hex(&self.text, "text")?;
        let text_secondary = parse_hex(&self.text_secondary, "text_secondary")?;
        let text_dim = parse_hex(&self.text_dim, "text_dim")?;
        let accent = parse_hex(&self.accent, "accent")?;
        let accent_bright = parse_hex(&self.accent_bright, "accent_bright")?;
        let nominal = parse_hex(&self.nominal, "nominal")?;
        let caution = parse_hex(&self.caution, "caution")?;
        let anomaly = parse_hex(&self.anomaly, "anomaly")?;
        let scene_bg = parse_hex(&self.scene_bg, "scene_bg")?;
        let scene_grid = parse_hex(&self.scene_grid, "scene_grid")?;
        let terrain_low = parse_hex(&self.terrain_low, "terrain_low")?;
        let terrain_mid = parse_hex(&self.terrain_mid, "terrain_mid")?;
        let terrain_high = parse_hex(&self.terrain_high, "terrain_high")?;
        let orbit_arc = parse_hex(&self.orbit_arc, "orbit_arc")?;

        let wash_alpha = if is_dark { 0.15 } else { 0.11 };
        let accent_border_alpha = if is_dark { 0.52 } else { 0.45 };

        Ok(MeridianTheme {
            is_dark,
            preset: self.preset,
            canvas,
            topbar,
            panel,
            card,
            card_elevated,
            card_hover,
            input_bg,
            border,
            border_subtle,
            border_strong,
            text,
            text_secondary,
            text_dim,
            accent,
            accent_bright,
            accent_wash: accent.opacity(wash_alpha),
            accent_border: accent.opacity(accent_border_alpha),
            nominal,
            nominal_wash: nominal.opacity(wash_alpha),
            caution,
            caution_wash: caution.opacity(wash_alpha),
            anomaly,
            anomaly_wash: anomaly.opacity(wash_alpha),
            scene_bg,
            scene_grid,
            terrain_low,
            terrain_mid,
            terrain_high,
            terrain_fill_low: terrain_low.opacity(if is_dark { 0.24 } else { 0.14 }),
            terrain_fill_high: terrain_high.opacity(if is_dark { 0.30 } else { 0.20 }),
            orbit_arc,
            orbit_scan: accent_bright.opacity(if is_dark { 0.16 } else { 0.14 }),
            radius_card: px(10.),
            radius_control: px(7.),
            radius_pill: px(999.),
        })
    }
}

/// Resolved GPUI semantic color & geometry tokens for Meridian.
#[derive(Clone, Copy, Debug)]
pub struct MeridianTheme {
    pub is_dark: bool,
    pub preset: ThemePreset,
    pub canvas: Hsla,
    pub topbar: Hsla,
    pub panel: Hsla,
    pub card: Hsla,
    pub card_elevated: Hsla,
    pub card_hover: Hsla,
    pub input_bg: Hsla,
    pub border: Hsla,
    pub border_subtle: Hsla,
    pub border_strong: Hsla,
    pub text: Hsla,
    pub text_secondary: Hsla,
    pub text_dim: Hsla,
    pub accent: Hsla,
    pub accent_bright: Hsla,
    pub accent_wash: Hsla,
    pub accent_border: Hsla,
    pub nominal: Hsla,
    pub nominal_wash: Hsla,
    pub caution: Hsla,
    pub caution_wash: Hsla,
    pub anomaly: Hsla,
    pub anomaly_wash: Hsla,
    pub scene_bg: Hsla,
    pub scene_grid: Hsla,
    pub terrain_low: Hsla,
    pub terrain_mid: Hsla,
    pub terrain_high: Hsla,
    pub terrain_fill_low: Hsla,
    pub terrain_fill_high: Hsla,
    pub orbit_arc: Hsla,
    pub orbit_scan: Hsla,
    pub radius_card: Pixels,
    pub radius_control: Pixels,
    pub radius_pill: Pixels,
}

struct ActiveMeridianTheme {
    file: ThemeFile,
    resolved: MeridianTheme,
}

impl Global for ActiveMeridianTheme {}

/// Transparent color helper bridged into `hot-ui` views.
pub fn no_fill() -> Hsla {
    Hsla::transparent_black()
}

/// Primary sans-serif UI font family.
pub fn ui_font() -> SharedString {
    #[cfg(target_os = "macos")]
    {
        SharedString::from(".AppleSystemUIFont")
    }
    #[cfg(not(target_os = "macos"))]
    {
        SharedString::from("Inter")
    }
}

/// Crisp aerospace monospace font family for telemetry coordinates & readouts.
pub fn mono_font() -> SharedString {
    #[cfg(target_os = "macos")]
    {
        SharedString::from("SF Mono")
    }
    #[cfg(not(target_os = "macos"))]
    {
        SharedString::from("JetBrains Mono")
    }
}

/// Installs the default **Obsidian Cyan** theme into GPUI and `gpui-kit`.
pub fn install(cx: &mut App) {
    let file = ThemeFile::obsidian_cyan();
    apply_theme_file(&file, None, cx);
}

/// Returns the currently active [`MeridianTheme`] from GPUI globals.
pub fn current(cx: &App) -> MeridianTheme {
    if let Some(active) = cx.try_global::<ActiveMeridianTheme>() {
        active.resolved
    } else {
        ThemeFile::obsidian_cyan()
            .resolve()
            .expect("built-in obsidian_cyan theme must parse")
    }
}

/// Returns the active [`ThemeFile`] (useful for inspection or export).
pub fn active_file(cx: &App) -> ThemeFile {
    if let Some(active) = cx.try_global::<ActiveMeridianTheme>() {
        active.file.clone()
    } else {
        ThemeFile::obsidian_cyan()
    }
}

/// Applies one of the 3 curated presets immediately and refreshes all open windows.
pub fn apply_preset(preset: ThemePreset, window: Option<&mut Window>, cx: &mut App) {
    apply_theme_file(&preset.theme_file(), window, cx);
}

/// Applies a validated [`ThemeFile`] live on the GPUI main thread and refreshes all open windows.
pub fn apply_theme_file(file: &ThemeFile, window: Option<&mut Window>, cx: &mut App) {
    let Ok(resolved) = file.resolve() else {
        return;
    };
    cx.set_global(ActiveMeridianTheme {
        file: file.clone(),
        resolved,
    });
    let dark = file.appearance == Appearance::Dark;
    Theme::update(cx, |theme| {
        if dark {
            theme.dark_theme = Rc::new(kit_config_from(&theme.dark_theme, &resolved, true));
        } else {
            theme.light_theme = Rc::new(kit_config_from(&theme.light_theme, &resolved, false));
        }
    });
    let mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    Theme::change(mode, window, cx);
    cx.refresh_windows();
}

/// Loads `hot-theme.json` from `path` and applies it live without restarting.
pub fn try_apply_theme_path(
    path: &Path,
    window: Option<&mut Window>,
    cx: &mut App,
) -> Result<(), String> {
    let file = ThemeFile::load(path)?;
    let _ = file.resolve()?;
    apply_theme_file(&file, window, cx);
    Ok(())
}

fn parse_hex(raw: &str, field: &str) -> Result<Hsla, String> {
    let s = raw.trim().trim_start_matches('#');
    match s.len() {
        6 => {
            let v = u32::from_str_radix(s, 16)
                .map_err(|_| format!("invalid hex color for `{field}`: {raw}"))?;
            Ok(rgb(v).into())
        }
        8 => {
            let r = u8::from_str_radix(&s[0..2], 16)
                .map_err(|_| format!("invalid hex color for `{field}`: {raw}"))?;
            let g = u8::from_str_radix(&s[2..4], 16)
                .map_err(|_| format!("invalid hex color for `{field}`: {raw}"))?;
            let b = u8::from_str_radix(&s[4..6], 16)
                .map_err(|_| format!("invalid hex color for `{field}`: {raw}"))?;
            let a = u8::from_str_radix(&s[6..8], 16)
                .map_err(|_| format!("invalid hex color for `{field}`: {raw}"))?;
            Ok(Rgba {
                r: f32::from(r) / 255.0,
                g: f32::from(g) / 255.0,
                b: f32::from(b) / 255.0,
                a: f32::from(a) / 255.0,
            }
            .into())
        }
        _ => Err(format!(
            "expected #RRGGBB or #RRGGBBAA for `{field}`, got `{raw}`"
        )),
    }
}

fn hsla_hex(c: Hsla) -> SharedString {
    let c = Rgba::from(c);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b)).into()
}

fn mix_hsla(bg: Hsla, fg: Hsla, ratio: f32) -> Hsla {
    let a = Rgba::from(bg);
    let b = Rgba::from(fg);
    let t = ratio.clamp(0.0, 1.0);
    Rgba {
        r: (a.r + (b.r - a.r) * t).clamp(0.0, 1.0),
        g: (a.g + (b.g - a.g) * t).clamp(0.0, 1.0),
        b: (a.b + (b.b - a.b) * t).clamp(0.0, 1.0),
        a: 1.0,
    }
    .into()
}

fn kit_config_from(base: &ThemeConfig, t: &MeridianTheme, dark: bool) -> ThemeConfig {
    let mut config = base.clone();
    config.mode = if dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    let canvas = hsla_hex(t.canvas);
    let panel = hsla_hex(t.panel);
    let card = hsla_hex(t.card);
    let elevated = hsla_hex(t.card_elevated);
    let hover = hsla_hex(t.card_hover);
    let input = hsla_hex(t.input_bg);
    let border = hsla_hex(t.border);
    let text = hsla_hex(t.text);
    let text_dim = hsla_hex(t.text_dim);
    let accent = hsla_hex(t.accent);
    let selection = hsla_hex(mix_hsla(
        t.input_bg,
        t.accent,
        if dark { 0.34 } else { 0.25 },
    ));
    let primary_fg: SharedString = if dark { "#060B12" } else { "#FFFFFF" }.into();

    let c = &mut config.colors;
    c.background = Some(canvas.clone());
    c.foreground = Some(text.clone());
    c.border = Some(border.clone());
    c.window_border = Some(border.clone());
    c.title_bar = Some(hsla_hex(t.topbar));
    c.title_bar_border = Some(border.clone());
    c.status_bar = Some(hsla_hex(t.topbar));
    c.status_bar_border = Some(border.clone());
    c.sidebar = Some(panel.clone());
    c.sidebar_foreground = Some(text.clone());
    c.sidebar_border = Some(border.clone());
    c.popover = Some(card.clone());
    c.popover_foreground = Some(text.clone());
    c.muted = Some(elevated.clone());
    c.muted_foreground = Some(text_dim.clone());
    c.accent = Some(hover.clone());
    c.accent_foreground = Some(text.clone());
    c.primary = Some(accent.clone());
    c.primary_hover = Some(hsla_hex(t.accent_bright));
    c.primary_active = Some(accent.clone());
    c.primary_foreground = Some(primary_fg.clone());
    c.button_primary = Some(accent.clone());
    c.button_primary_hover = Some(hsla_hex(t.accent_bright));
    c.button_primary_active = Some(accent.clone());
    c.button_primary_foreground = Some(primary_fg);
    c.secondary = Some(elevated.clone());
    c.secondary_hover = Some(hover.clone());
    c.secondary_active = Some(hover);
    c.secondary_foreground = Some(text.clone());
    c.button = Some(elevated);
    c.button_foreground = Some(text);
    c.input = Some(input);
    c.ring = Some(accent.clone());
    c.caret = Some(accent.clone());
    c.selection = Some(selection);
    c.link = Some(accent.clone());
    c.link_hover = Some(accent);
    c.success = Some(hsla_hex(t.nominal));
    c.warning = Some(hsla_hex(t.caution));
    c.danger = Some(hsla_hex(t.anomaly));
    c.info = Some(hsla_hex(t.orbit_arc));
    c.scrollbar = Some(panel);
    c.scrollbar_thumb = Some(border);
    c.scrollbar_thumb_hover = Some(text_dim);

    config.radius = Some(7);
    config.radius_lg = Some(10);
    config
}
