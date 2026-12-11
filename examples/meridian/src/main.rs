//! Desktop launcher for **MERIDIAN Spatial OS**.
//!
//! Run compiled (zero `hot-ui` runtime overhead):
//! `cargo +stable run`
//!
//! Run with live sub-5 ms UI + JSON theme hot-reloading:
//! `cargo +stable run --features hot-ui`

use gpui_kit::AppContext as _;
use meridian_showcase::{MeridianApp, MeridianAssets, hot_bridge, init, window_options};

fn main() {
    gpui_kit::application()
        .with_assets(MeridianAssets)
        .run(|cx| {
            init(cx);
            hot_bridge::start_watcher(cx);
            let options = window_options(cx);
            let _ = gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| {
                    let mut app = MeridianApp::new(window, cx);
                    app.start_live_loop(cx);
                    app
                })
            })
            .expect("failed to open Meridian window");
            cx.activate(true);
        });
}
