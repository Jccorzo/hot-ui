//! Style fusion parity: with every view file interpreted, each screen of Meridian renders the
//! same element tree (roles, labels, values, bounds, texts) with runs of constant style calls
//! fused into one backend call each and with every call on its own.

#![cfg(all(feature = "capture", feature = "hot-ui"))]

use std::path::Path;

use gpui_kit::base::test_support::{snapshots, texts};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Point, TestAppContext, WindowBounds, WindowOptions,
    px, size,
};
use meridian_showcase::{MeridianApp, init};

const VIEW_FILES: &[&str] = &[
    "src/ui/inspector.rs",
    "src/ui/sidebar.rs",
    "src/ui/comms.rs",
    "src/ui/top_bar.rs",
    "src/ui/timeline.rs",
    "src/ui/telemetry_matrix.rs",
    "src/ui/mission_editor.rs",
    "src/ui/rf_lab.rs",
    "src/ui/settings_view.rs",
    "src/ui/maneuver_modal.rs",
    "src/ui/alerts_drawer.rs",
    "src/ui/mission_ops.rs",
    "src/ui/bus_simulator.rs",
    "src/ui/launch_control.rs",
];

/// The element tree of the current frame, rendered with fusion `on`.
fn tree(cx: &mut TestAppContext, window: AnyWindowHandle, on: bool) -> String {
    let was = hot_ui::vm::stats::set_style_fusion(on);
    let out = cx
        .update_window(window, |_, window, cx| {
            window.refresh();
            window.render_frame(cx);
            window.refresh();
            window.render_frame(cx);
            format!("{:#?}\n{:#?}", snapshots(window), texts(window))
        })
        .unwrap();
    hot_ui::vm::stats::set_style_fusion(was);
    out
}

#[gpui_kit::test]
fn every_screen_renders_the_same_with_and_without_style_fusion(cx: &mut TestAppContext) {
    hot_ui::HotRegistry::global().reset_for_test();
    cx.executor().allow_parking();
    cx.update(init);
    let (window, _app) = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1440.), px(900.)),
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| MeridianApp::new(window, cx))
        })
        .expect("Meridian window opens")
    });
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in VIEW_FILES {
        hot_ui::HotRegistry::global()
            .reload_file(&manifest.join(rel))
            .expect("view file reloads");
    }

    // Each screen: the workspaces, then the overlays, reached by clicking.
    let screens: &[&[&str]] = &[
        &["diag-drawer-toggle"],
        &["ws-matrix"],
        &["ws-flight-plan"],
        &["ws-rf-lab"],
        &["ws-mission-ops"],
        &["ws-bus-sim"],
        &["ws-launch-dsn"],
        &["ws-settings"],
        &["topbar-cmd-palette-btn"],
        &["topbar-cmd-palette-btn", "topbar-maneuver-btn"],
        &["maneuver-commit-btn", "topbar-alerts-btn"],
    ];
    let _ = hot_ui::vm::stats::take();
    for clicks in screens {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            for id in *clicks {
                window.click(*id, cx);
                window.render_frame(cx);
            }
        })
        .unwrap();
        let fused = tree(cx, window, true);
        let plain = tree(cx, window, false);
        assert!(
            fused == plain,
            "after {clicks:?} the trees differ:\n--- fused\n{fused}\n--- one by one\n{plain}"
        );
        assert!(
            hot_ui::all_diagnostics().is_empty(),
            "{:?}",
            hot_ui::all_diagnostics()
        );
    }
    let stats = hot_ui::vm::stats::take();
    assert!(stats.batches > 0 && stats.fused > 0, "{stats:?}");
}
