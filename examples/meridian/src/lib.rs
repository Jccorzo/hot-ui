//! **MERIDIAN Spatial OS** — Flagship multi-workspace GPUI + `hot-ui` 3D orbital & terrain
//! telemetry studio.

pub mod app;
pub mod archive;
pub mod ccsds;
pub mod hot_bridge;
pub mod icons;
pub mod model;
pub mod orbital;
pub mod report_export;
pub mod rf_canvas;
pub mod scene3d;
pub mod terminal_sim;
pub mod theme;
pub mod ui;

pub use app::{MeridianApp, init, window_options};
pub use icons::MeridianAssets;
