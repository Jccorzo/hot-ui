//! Single GPUI + `hot-ui` bridge for Meridian.
//!
//! - In default builds (`not(feature = "hot-ui-vm")`), exports zero-overhead `UiCallback` /
//!   `UiSlots` and compiles zero interpreter or watcher code.
//! - With `feature = "hot-ui-vm"`, invokes `hot_ui::bind_gpui!(gpui_kit)` and
//!   `hot_ui::bind_gpui_kit!(gpui_kit)` and bridges [`MeridianTheme`] fields, `theme::*` helpers
//!   and [`MeridianIcon`], so a `hot_ui::HotEngine` can render views given as source text
//!   ([`vm_backend`]). `#[hot_ui]` views stay compiled.
//! - In dev builds (`feature = "hot-ui"`), also watches `src/` + `hot-theme.json`, reloads the
//!   `#[hot_ui]` views, and paints the sleek bottom-right `hot-ui | gen #N | X.Xms` (or LKG
//!   error) HUD pill.

use std::path::{Path, PathBuf};

use gpui_kit::{AnyElement, App, Window};

use crate::theme;

/// Environment variable overriding the live JSON theme path watched in `hot-ui` mode.
pub const ENV_HOT_THEME_PATH: &str = "MERIDIAN_HOT_THEME_PATH";

/// Typed action callback passed into `#[hot_ui::hot_ui]` views.
pub type UiCallback<A> = hot_ui::HotCallback<A, Window, App>;

/// Named live child element container (`Viewport3D`, `Input`, child `Entity` views) passed into
/// `#[hot_ui::hot_ui]` views so stateful controls & 3D cameras survive every layout reload.
pub type UiSlots = hot_ui::HotSlots<AnyElement>;

#[cfg(feature = "hot-ui-vm")]
mod inner {
    use std::collections::HashMap;
    #[cfg(feature = "hot-ui")]
    use std::path::PathBuf;
    use std::sync::OnceLock;

    use gpui_kit::App;
    use gpui_kit::component::Sizable as _;
    #[cfg(feature = "hot-ui")]
    use gpui_kit::{
        AnyElement, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
        Role, StatefulInteractiveElement as _, Styled as _, TestSupportExt as _, component::h_flex,
        div, px,
    };

    #[cfg(feature = "hot-ui")]
    use super::ENV_HOT_THEME_PATH;
    use crate::icons::MeridianIcon;
    use crate::theme::{self, MeridianTheme};

    hot_ui::bind_gpui!(gpui_kit);
    hot_ui::bind_gpui_kit!(gpui_kit);

    fn meridian_icon_by_name(name: &str) -> Option<MeridianIcon> {
        static MAP: OnceLock<HashMap<String, MeridianIcon>> = OnceLock::new();
        let map = MAP.get_or_init(|| {
            MeridianIcon::ALL
                .iter()
                .copied()
                .map(|ic| (format!("{ic:?}"), ic))
                .collect()
        });
        map.get(name).copied()
    }

    #[cfg(feature = "hot-ui")]
    fn resolve_hot_theme_path() -> PathBuf {
        if let Ok(raw) = std::env::var(ENV_HOT_THEME_PATH) {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("hot-theme.json")
    }

    fn meridian_theme_field(t: &MeridianTheme, field: &str) -> Option<hot_ui::HotVal> {
        match field {
            "is_dark" => Some(hot_ui::HotVal::Bool(t.is_dark)),
            "canvas" => Some(hot_ui::HotVal::opaque(t.canvas)),
            "topbar" => Some(hot_ui::HotVal::opaque(t.topbar)),
            "panel" => Some(hot_ui::HotVal::opaque(t.panel)),
            "card" => Some(hot_ui::HotVal::opaque(t.card)),
            "card_elevated" => Some(hot_ui::HotVal::opaque(t.card_elevated)),
            "card_hover" => Some(hot_ui::HotVal::opaque(t.card_hover)),
            "input_bg" => Some(hot_ui::HotVal::opaque(t.input_bg)),
            "border" => Some(hot_ui::HotVal::opaque(t.border)),
            "border_subtle" => Some(hot_ui::HotVal::opaque(t.border_subtle)),
            "border_strong" => Some(hot_ui::HotVal::opaque(t.border_strong)),
            "text" => Some(hot_ui::HotVal::opaque(t.text)),
            "text_secondary" => Some(hot_ui::HotVal::opaque(t.text_secondary)),
            "text_dim" => Some(hot_ui::HotVal::opaque(t.text_dim)),
            "accent" => Some(hot_ui::HotVal::opaque(t.accent)),
            "accent_bright" => Some(hot_ui::HotVal::opaque(t.accent_bright)),
            "accent_wash" => Some(hot_ui::HotVal::opaque(t.accent_wash)),
            "accent_border" => Some(hot_ui::HotVal::opaque(t.accent_border)),
            "nominal" => Some(hot_ui::HotVal::opaque(t.nominal)),
            "nominal_wash" => Some(hot_ui::HotVal::opaque(t.nominal_wash)),
            "caution" => Some(hot_ui::HotVal::opaque(t.caution)),
            "caution_wash" => Some(hot_ui::HotVal::opaque(t.caution_wash)),
            "anomaly" => Some(hot_ui::HotVal::opaque(t.anomaly)),
            "anomaly_wash" => Some(hot_ui::HotVal::opaque(t.anomaly_wash)),
            "scene_bg" => Some(hot_ui::HotVal::opaque(t.scene_bg)),
            "scene_grid" => Some(hot_ui::HotVal::opaque(t.scene_grid)),
            "terrain_low" => Some(hot_ui::HotVal::opaque(t.terrain_low)),
            "terrain_mid" => Some(hot_ui::HotVal::opaque(t.terrain_mid)),
            "terrain_high" => Some(hot_ui::HotVal::opaque(t.terrain_high)),
            "terrain_fill_low" => Some(hot_ui::HotVal::opaque(t.terrain_fill_low)),
            "terrain_fill_high" => Some(hot_ui::HotVal::opaque(t.terrain_fill_high)),
            "orbit_arc" => Some(hot_ui::HotVal::opaque(t.orbit_arc)),
            "orbit_scan" => Some(hot_ui::HotVal::opaque(t.orbit_scan)),
            "radius_card" => Some(hot_ui::HotVal::opaque(t.radius_card)),
            "radius_control" => Some(hot_ui::HotVal::opaque(t.radius_control)),
            "radius_pill" => Some(hot_ui::HotVal::opaque(t.radius_pill)),
            _ => None,
        }
    }

    fn register_meridian_bridges() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            install_hot_ui_backend();
            install_gpui_kit_extensions();

            register_host_setup(|table| {
                table.register_fields::<MeridianTheme>(meridian_theme_field);

                table.register_fn("theme::current", |_args, ctx| {
                    Ok(hot_ui::RtVal::Data(hot_ui::HotVal::opaque(theme::current(
                        ctx.cx,
                    ))))
                });
                table.register_fn("theme::no_fill", |_args, _ctx| {
                    Ok(hot_ui::RtVal::Data(hot_ui::HotVal::opaque(
                        theme::no_fill(),
                    )))
                });
                table.register_fn("theme::ui_font", |_args, _ctx| {
                    Ok(hot_ui::RtVal::Data(hot_ui::HotVal::str(
                        theme::ui_font().as_ref(),
                    )))
                });
                table.register_fn("theme::mono_font", |_args, _ctx| {
                    Ok(hot_ui::RtVal::Data(hot_ui::HotVal::str(
                        theme::mono_font().as_ref(),
                    )))
                });

                table.register_methods(
                    "MeridianIcon",
                    &["icon", "muted", "small", "xsmall"],
                    |recv, method, _args, ctx| {
                        let ic = match recv {
                            hot_ui::HotVal::Opaque(o) => o.downcast::<MeridianIcon>(),
                            hot_ui::HotVal::Enum { variant, .. } => meridian_icon_by_name(variant),
                            _ => None,
                        };
                        let Some(icon) = ic else {
                            return Ok(None);
                        };
                        let built = match method {
                            "icon" => icon.icon(),
                            "muted" => icon.muted(ctx.cx),
                            "small" => icon.icon().small(),
                            "xsmall" => icon.icon().xsmall(),
                            _ => return Ok(None),
                        };
                        Ok(Some(hot_ui::RtVal::Node(KitNode::icon_node(built))))
                    },
                );
            });
        });
    }

    pub fn init(_cx: &mut App) {
        register_meridian_bridges();
    }

    pub fn vm_backend() -> GpuiBackend {
        register_meridian_bridges();
        GpuiBackend::current()
    }

    #[cfg(feature = "hot-ui")]
    pub fn start_watcher(cx: &mut App) {
        register_meridian_bridges();
        static WATCHER_STARTED: std::sync::Once = std::sync::Once::new();
        WATCHER_STARTED.call_once(|| {
            let theme_path = resolve_hot_theme_path();
            let cfg = hot_ui::WatchConfig::for_crate(env!("CARGO_MANIFEST_DIR"))
                .watch_extra_file(theme_path.clone());
            start_hot_ui_watcher(cx, cfg, move |evt, cx| match evt {
                hot_ui::HotWakeEvent::ExtraFileChanged { path } => {
                    if let Err(err) = theme::try_apply_theme_path(&path, None, cx) {
                        eprintln!("[hot-ui] theme reload failed ({}): {err}", path.display());
                    }
                }
                hot_ui::HotWakeEvent::SourceReloaded { .. }
                | hot_ui::HotWakeEvent::SourceError { .. } => {}
            });
            if theme_path.is_file()
                && let Err(err) = theme::try_apply_theme_path(&theme_path, None, cx)
            {
                eprintln!(
                    "[hot-ui] initial hot-theme load failed ({}): {err}",
                    theme_path.display()
                );
            }
        });
    }

    #[cfg(feature = "hot-ui")]
    pub fn status_badge(cx: &App) -> Option<AnyElement> {
        let status = hot_ui::status();
        let t = theme::current(cx);
        let mono = theme::mono_font();

        let (label, icon, fg, bg, border) = match &status.diagnostic {
            Some(diag) => (
                format!("hot-ui error — {} (LKG active)", diag.short_location()),
                MeridianIcon::AlertTriangle
                    .icon()
                    .xsmall()
                    .text_color(t.anomaly),
                t.anomaly,
                t.card_elevated.blend(t.anomaly_wash),
                t.anomaly,
            ),
            None => (
                format!(
                    "hot-ui | gen #{} | {:.1}ms",
                    status.generation, status.last_reload_ms
                ),
                MeridianIcon::Zap.icon().xsmall().text_color(t.nominal),
                t.text_secondary,
                t.card_elevated,
                t.border_strong,
            ),
        };

        Some(
            h_flex()
                .id("hot-ui-status-badge")
                .test_support()
                .role(Role::Status)
                .aria_label(label.clone())
                .absolute()
                .bottom(px(54.))
                .right(px(336.))
                .px_2p5()
                .py_1()
                .gap_1p5()
                .items_center()
                .rounded(t.radius_control)
                .bg(bg)
                .border_1()
                .border_color(border)
                .shadow_md()
                .font_family(mono)
                .text_size(px(11.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(icon)
                .child(div().child(label))
                .into_any_element(),
        )
    }
}

/// Registers the `hot-ui` GPUI backend and Meridian theme/icon bridges.
/// No-op when compiled without `feature = "hot-ui-vm"`.
pub fn init(cx: &mut App) {
    #[cfg(feature = "hot-ui-vm")]
    inner::init(cx);
    #[cfg(not(feature = "hot-ui-vm"))]
    let _ = cx;
}

#[cfg(feature = "hot-ui-vm")]
pub use inner::{BuiltNode, GpuiBackend};

/// The GPUI backend generated by `bind_gpui!`, with Meridian's theme, helpers and icons
/// registered: render a `hot_ui::HotEngine` module with it.
#[cfg(feature = "hot-ui-vm")]
pub fn vm_backend() -> GpuiBackend {
    inner::vm_backend()
}

/// Starts the background recursive file watcher (`src/`, `hot-theme.json`) and unfocused window
/// wake loop. No-op without `feature = "hot-ui"`.
pub fn start_watcher(cx: &mut App) {
    #[cfg(feature = "hot-ui")]
    inner::start_watcher(cx);
    #[cfg(not(feature = "hot-ui"))]
    let _ = cx;
}

/// Renders the floating `hot-ui` HUD status pill (`hot-ui | gen #N | X.Xms` or LKG error).
pub fn status_badge(cx: &App) -> Option<AnyElement> {
    #[cfg(feature = "hot-ui")]
    {
        inner::status_badge(cx)
    }
    #[cfg(not(feature = "hot-ui"))]
    {
        let _ = cx;
        None
    }
}

/// Returns `(generation, last_reload_ms)` for display in Settings (`(0, 0.0)` in compiled mode).
pub fn hot_status_summary() -> (u64, f64) {
    #[cfg(feature = "hot-ui")]
    {
        let s = hot_ui::status();
        (s.generation, s.last_reload_ms)
    }
    #[cfg(not(feature = "hot-ui"))]
    {
        (0, 0.0)
    }
}

/// Loads `hot-theme.json` from `path` and applies it live.
pub fn reload_hot_theme_path(path: &Path, cx: &mut App) -> Result<(), String> {
    theme::try_apply_theme_path(path, None, cx)
}

/// Returns the default `hot-theme.json` path (or `MERIDIAN_HOT_THEME_PATH`).
pub fn default_hot_theme_path() -> PathBuf {
    if let Ok(raw) = std::env::var(ENV_HOT_THEME_PATH) {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("hot-theme.json")
}
