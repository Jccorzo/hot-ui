//! Crisp thin-stroke Lucide icon catalog & GPUI asset source for Meridian.

use std::borrow::Cow;
use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::{ActiveTheme as _, Icon, IconNamed};
use gpui_kit::{App, AssetSource, Result, SharedString, Styled as _};

const STROKE: &str = "1.5";
const KIT_STROKE: &str = r#"stroke-width="2""#;
const SMOOTH_DIR: &str = "icons/smooth/";

/// Every semantic icon rendered in Meridian.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MeridianIcon {
    Globe,
    Map,
    Search,
    Play,
    Pause,
    Refresh,
    Reset,
    Eye,
    EyeOff,
    Zap,
    AlertTriangle,
    CircleCheck,
    Check,
    Cpu,
    Send,
    Sparkles,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    Sliders,
    Pin,
    Shield,
    Palette,
    Bot,
    FileText,
    Code,
    Columns2,
    Settings,
    Close,
    Terminal,
}

impl MeridianIcon {
    /// All icon variants (used to register enum lookup in `hot_bridge`).
    pub const ALL: [MeridianIcon; 30] = [
        MeridianIcon::Globe,
        MeridianIcon::Map,
        MeridianIcon::Search,
        MeridianIcon::Play,
        MeridianIcon::Pause,
        MeridianIcon::Refresh,
        MeridianIcon::Reset,
        MeridianIcon::Eye,
        MeridianIcon::EyeOff,
        MeridianIcon::Zap,
        MeridianIcon::AlertTriangle,
        MeridianIcon::CircleCheck,
        MeridianIcon::Check,
        MeridianIcon::Cpu,
        MeridianIcon::Send,
        MeridianIcon::Sparkles,
        MeridianIcon::ChevronDown,
        MeridianIcon::ChevronRight,
        MeridianIcon::ChevronUp,
        MeridianIcon::Sliders,
        MeridianIcon::Pin,
        MeridianIcon::Shield,
        MeridianIcon::Palette,
        MeridianIcon::Bot,
        MeridianIcon::FileText,
        MeridianIcon::Code,
        MeridianIcon::Columns2,
        MeridianIcon::Settings,
        MeridianIcon::Close,
        MeridianIcon::Terminal,
    ];

    fn lucide(self) -> Lucide {
        match self {
            MeridianIcon::Globe => Lucide::Globe,
            MeridianIcon::Map => Lucide::Map,
            MeridianIcon::Search => Lucide::Search,
            MeridianIcon::Play => Lucide::Play,
            MeridianIcon::Pause => Lucide::Pause,
            MeridianIcon::Refresh => Lucide::RefreshCw,
            MeridianIcon::Reset => Lucide::RotateCcw,
            MeridianIcon::Eye => Lucide::Eye,
            MeridianIcon::EyeOff => Lucide::EyeOff,
            MeridianIcon::Zap => Lucide::Zap,
            MeridianIcon::AlertTriangle => Lucide::TriangleAlert,
            MeridianIcon::CircleCheck => Lucide::CircleCheck,
            MeridianIcon::Check => Lucide::Check,
            MeridianIcon::Cpu => Lucide::Cpu,
            MeridianIcon::Send => Lucide::Send,
            MeridianIcon::Sparkles => Lucide::Sparkles,
            MeridianIcon::ChevronDown => Lucide::ChevronDown,
            MeridianIcon::ChevronRight => Lucide::ChevronRight,
            MeridianIcon::ChevronUp => Lucide::ChevronUp,
            MeridianIcon::Sliders => Lucide::Settings2,
            MeridianIcon::Pin => Lucide::Pin,
            MeridianIcon::Shield => Lucide::Shield,
            MeridianIcon::Palette => Lucide::Palette,
            MeridianIcon::Bot => Lucide::Bot,
            MeridianIcon::FileText => Lucide::FileText,
            MeridianIcon::Code => Lucide::Code,
            MeridianIcon::Columns2 => Lucide::Columns2,
            MeridianIcon::Settings => Lucide::Settings,
            MeridianIcon::Close => Lucide::Close,
            MeridianIcon::Terminal => Lucide::SquareTerminal,
        }
    }

    /// Builds a GPUI [`Icon`] for this variant.
    pub fn icon(self) -> Icon {
        Icon::new(self)
    }

    /// Builds a muted-foreground [`Icon`] matching the active theme.
    pub fn muted(self, cx: &App) -> Icon {
        self.icon().text_color(cx.theme().muted_foreground)
    }
}

impl IconNamed for MeridianIcon {
    fn path(self) -> SharedString {
        self.lucide().path()
    }
}

gpui_kit::assets::icon_assets!(
    CatalogIcons,
    [
        RotateCcw, Zap, Send, Sparkles, Pin, Shield, Palette, Bot, Code, Columns2
    ]
);

/// Asset source serving Lucide icons with refined 1.5 px strokes.
#[derive(Clone, Copy, Debug, Default)]
pub struct MeridianAssets;

impl MeridianAssets {
    fn load_bundled(path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match CatalogIcons.load(path)? {
            Some(bytes) => Ok(Some(bytes)),
            None => gpui_kit::assets::Assets.load(path),
        }
    }

    fn list_bundled(path: &str) -> Result<Vec<SharedString>> {
        let mut paths = gpui_kit::assets::Assets.list(path)?;
        for extra in CatalogIcons.list(path)? {
            if !paths.contains(&extra) {
                paths.push(extra);
            }
        }
        Ok(paths)
    }
}

impl AssetSource for MeridianAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path.strip_prefix(SMOOTH_DIR) {
            Some(name) => Ok(Self::load_bundled(&format!("icons/{name}"))?.map(smooth)),
            None => Self::load_bundled(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Self::list_bundled(path)?;
        for icon in Self::list_bundled("icons/")? {
            if let Some(light) = smooth_path(&icon)
                && light.starts_with(path)
            {
                paths.push(light);
            }
        }
        Ok(paths)
    }
}

fn smooth_path(path: &str) -> Option<SharedString> {
    if path.starts_with(SMOOTH_DIR) {
        return None;
    }
    let name = path.strip_prefix("icons/")?;
    Some(format!("{SMOOTH_DIR}{name}").into())
}

fn smooth(svg: Cow<'static, [u8]>) -> Cow<'static, [u8]> {
    match std::str::from_utf8(&svg) {
        Ok(text) if text.contains(KIT_STROKE) => Cow::Owned(
            text.replace(KIT_STROKE, &format!(r#"stroke-width="{STROKE}""#))
                .into_bytes(),
        ),
        _ => svg,
    }
}

/// Points all kit and custom icons at their 1.5 px smooth variants.
pub fn install(cx: &mut App) {
    let seen: RefCell<HashMap<String, Option<SharedString>>> = RefCell::default();
    gpui_kit::component::set_icon_resolver(cx, move |path, _| {
        if let Some(found) = seen.borrow().get(path) {
            return found.clone();
        }
        let light = smooth_path(path);
        seen.borrow_mut().insert(path.to_owned(), light.clone());
        light
    });
}
