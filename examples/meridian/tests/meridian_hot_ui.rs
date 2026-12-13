//! Headless GPUI verification suite for **MERIDIAN Spatial OS**:
//! - Mounts full 5-workspace `MeridianApp` at `1440 x 900` with 3D `Viewport3D`, `DataTable`,
//!   `syntect` `Editor` + `Diff`, 2 RF Lab canvases, Settings inputs + `Checkbox`es, `Cmd+K`
//!   Command Palette, Delta-V Maneuver Modal, and Incident Alerts Drawer.
//! - Verifies switching across all 5 workspaces and opening/interacting with every overlay.
//! - Under `feature = "hot-ui"`, reloads ALL 11 real `#[hot_ui::hot_ui]` source files cleanly
//!   with ZERO runtime diagnostics across every workspace & overlay, verifies live `UiSlots` +
//!   3D camera + `use_keyed_state` persistence, LKG syntax recovery, and live `hot-theme.json`.

#![cfg(feature = "capture")]

#[cfg(feature = "hot-ui")]
use std::path::Path;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Point, TestAppContext, WindowBounds, WindowOptions, px, size,
};
#[cfg(feature = "hot-ui")]
use meridian_showcase::hot_bridge;
use meridian_showcase::model::{SectorId, WorkspaceTab};
#[cfg(feature = "hot-ui")]
use meridian_showcase::theme::ThemeFile;
use meridian_showcase::theme::{self, ThemePreset};
use meridian_showcase::{MeridianApp, init};

#[cfg(feature = "hot-ui")]
static REGISTRY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[gpui_kit::test]
fn meridian_mounts_switches_all_five_workspaces_and_overlays(cx: &mut TestAppContext) {
    #[cfg(feature = "hot-ui")]
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "hot-ui")]
    hot_ui::HotRegistry::global().reset_for_test();

    cx.executor().allow_parking();
    cx.update(init);

    let (window, app) = cx.update(|cx| {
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

    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("meridian-root").is_some());
        assert!(window.try_find("meridian-top-bar").is_some());
        assert!(window.try_find("meridian-sidebar").is_some());
        assert!(window.try_find("meridian-viewport-3d").is_some());
        assert!(window.try_find("meridian-inspector-v1").is_some());
        assert!(window.try_find("meridian-comms-v1").is_some());
        assert!(window.try_find("meridian-timeline").is_some());

        // Diagnostics drawer keyed state
        assert!(window.try_find("diag-drawer-body").is_none());
        window.click("diag-drawer-toggle", cx);
        window.render_frame(cx);
        assert!(window.try_find("diag-drawer-body").is_some());

        // Workspace 2: Telemetry Matrix (`DataTable` + 4-tab GPU `TelemetryAnalyticsDeck`)
        window.click("ws-matrix", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).state.active_workspace, WorkspaceTab::TelemetryMatrix);
        assert!(window.try_find("meridian-telemetry-matrix").is_some());
        assert!(window.try_find("meridian-analytics-deck").is_some());
        for (tab_btn, panel) in [
            ("analytics-tab-flow", "analytics-panel-flow"),
            ("analytics-tab-health", "analytics-panel-health"),
            ("analytics-tab-playbooks", "analytics-panel-playbooks"),
            ("analytics-tab-signals", "analytics-panel-signals"),
        ] {
            window.click(tab_btn, cx);
            window.render_frame(cx);
            assert!(window.try_find(panel).is_some(), "expected {panel}");
        }

        // Workspace 3: Flight Plan & Diff (`syntect` `Editor` + `similar` `Diff` + `toml` validation)
        window.click("ws-flight-plan", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).state.active_workspace, WorkspaceTab::FlightPlan);
        assert!(window.try_find("meridian-flight-plan").is_some());

        // Workspace 4: Orbital RF Lab (Ground Track + FFT Spectrum/Skyplot canvases)
        window.click("ws-rf-lab", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).state.active_workspace, WorkspaceTab::RfLab);
        assert!(window.try_find("meridian-rf-lab").is_some());
        assert!(window.try_find("rf-ground-track-canvas").is_some());
        assert!(window.try_find("rf-spectrum-skyplot-canvas").is_some());

        // Workspace 6: Mission Ops & SQLite Telemetry Archive + CCSDS + Markdown + Calendar
        window.click("ws-mission-ops", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).state.active_workspace, WorkspaceTab::MissionOps);
        assert!(window.try_find("meridian-mission-ops").is_some());
        window.click("ops-sql-alerts", cx);
        window.render_frame(cx);
        window.click("runbook-1", cx);
        window.render_frame(cx);

        // Workspace 7: Orbital Bus Simulator (drag-resizable multi-pane GPU charts)
        window.click("ws-bus-sim", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).state.active_workspace, WorkspaceTab::BusSim);
        assert!(window.try_find("meridian-bus-simulator").is_some());

        // Workspace 8: Launch Readiness & Alacritty DSN Terminal + Plotters SVG Export
        window.click("ws-launch-dsn", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).state.active_workspace, WorkspaceTab::LaunchDsn);
        assert!(window.try_find("meridian-launch-control").is_some());
        assert!(window.try_find("inspector-readiness-bench").is_some());
        window.click("dsn-quick-ephemeris", cx);
        window.click("dsn-export-svg-btn", cx);
        window.render_frame(cx);
        assert!(app.read(cx).svg_export_status.contains("bytes SVG"));
        for (btab, bpanel) in [
            ("bench-tab-guidance", "bench-panel-guidance"),
            ("bench-tab-cryo", "bench-panel-cryo"),
            ("bench-tab-ascent", "bench-panel-ascent"),
        ] {
            window.click(btab, cx);
            window.render_frame(cx);
            assert!(window.try_find(bpanel).is_some(), "expected {bpanel}");
        }

        // Workspace 5: Calibration & Settings
        window.click("ws-settings", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).state.active_workspace, WorkspaceTab::Settings);
        assert!(window.try_find("meridian-settings-view").is_some());

        // Open Cmd+K Command Palette overlay
        window.click("topbar-cmd-palette-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("meridian-command-palette-card").is_some());
        window.click("topbar-cmd-palette-btn", cx);
        window.render_frame(cx);

        // Open Delta-V Maneuver Modal and commit a burn
        window.click("topbar-maneuver-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("meridian-maneuver-modal").is_some());
        window.click("maneuver-commit-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("meridian-maneuver-modal").is_none());
        assert_eq!(app.read(cx).state.active_workspace, WorkspaceTab::FlightPlan);

        // Open Incident Alerts Drawer and acknowledge first alert
        let before_unacked = app.read(cx).state.unacked_alert_count();
        window.click("topbar-alerts-btn", cx);
        window.render_frame(cx);
        assert!(window.try_find("meridian-alerts-drawer").is_some());
        window.click(("alert-ack", 0usize), cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).state.unacked_alert_count(), before_unacked - 1);
        window.click("alerts-close-x", cx);
        window.render_frame(cx);

        // Return to 3D Spatial + test sector & theme switching
        window.click("ws-spatial", cx);
        window.click("sector-arcadia", cx);
        window.render_frame(cx);
        assert_eq!(app.read(cx).state.active_sector, SectorId::Arcadia7);

        window.click("theme-solaris", cx);
        window.render_frame(cx);
        assert_eq!(theme::current(cx).preset, ThemePreset::Solaris);

        window.click("theme-alabaster", cx);
        window.render_frame(cx);
        assert_eq!(theme::current(cx).preset, ThemePreset::Alabaster);
        assert!(!theme::current(cx).is_dark);
    })
    .unwrap();
}

#[cfg(feature = "hot-ui")]
#[gpui_kit::test]
fn meridian_hot_reloads_all_eleven_views_preserves_state_and_recovers_lkg(cx: &mut TestAppContext) {
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::HotRegistry::global().reset_for_test();

    cx.executor().allow_parking();
    cx.update(init);

    let (window, app) = cx.update(|cx| {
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

    // 1. Pre-populate BOTH live inputs and advance 3D camera yaw
    cx.update_window(window, |_, window, cx| {
        app.update(cx, |m, cx| {
            m.set_search_text("OLYMPUS", window, cx);
            m.set_comms_text("adjust inclination +1.4deg", window, cx);
            m.step_frame(1.0 / 30.0, Some(0.50), cx);
        });
        window.render_frame(cx);
    })
    .unwrap();

    let yaw_before = cx.read(|cx| app.read(cx).viewport.read(cx).yaw);

    // 2. Reload ALL 15 real `#[hot_ui::hot_ui]` source files from disk and render EVERY workspace + overlay!
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    for rel in [
        "src/ui/top_bar.rs",
        "src/ui/sidebar.rs",
        "src/ui/inspector.rs",
        "src/ui/comms.rs",
        "src/ui/timeline.rs",
        "src/ui/telemetry_matrix.rs",
        "src/ui/mission_editor.rs",
        "src/ui/rf_lab.rs",
        "src/ui/settings_view.rs",
        "src/ui/control_deck.rs",
        "src/ui/maneuver_modal.rs",
        "src/ui/alerts_drawer.rs",
        "src/ui/mission_ops.rs",
        "src/ui/bus_simulator.rs",
        "src/ui/launch_control.rs",
    ] {
        hot_ui::HotRegistry::global()
            .reload_file(&manifest.join(rel))
            .unwrap_or_else(|e| panic!("failed reloading {rel}: {e}"));
    }

    cx.update_window(window, |_, window, cx| {
        // Render every workspace & overlay while interpreted and assert ZERO diagnostics!
        for ws_btn in [
            "ws-matrix",
            "ws-flight-plan",
            "ws-rf-lab",
            "ws-mission-ops",
            "ws-bus-sim",
            "ws-launch-dsn",
            "ws-settings",
            "ws-spatial",
        ] {
            window.click(ws_btn, cx);
            window.refresh();
            window.render_frame(cx);
            assert!(
                hot_ui::latest_diagnostic().is_none(),
                "hot-ui runtime diagnostic on {ws_btn}: {:?}",
                hot_ui::latest_diagnostic()
            );
        }
        // Test overlays interpreted too
        window.click("topbar-maneuver-btn", cx);
        window.render_frame(cx);
        assert!(hot_ui::latest_diagnostic().is_none());
        window.click("maneuver-close-x", cx);
        window.click("topbar-alerts-btn", cx);
        window.render_frame(cx);
        assert!(hot_ui::latest_diagnostic().is_none());
        window.click("alerts-close-x", cx);
        window.render_frame(cx);

        // Open diagnostics drawer in interpreted mode so we can prove persistence
        window.click("diag-drawer-toggle", cx);
        window.render_frame(cx);
        assert!(window.try_find("diag-drawer-body").is_some());

        // Exercise all 4 Inspector sub-tabs while hot-ui interpreted
        for (tab_id, panel_id) in [
            ("insp-tab-rf", "inspector-panel-rf"),
            ("insp-tab-health", "inspector-panel-health"),
            ("insp-tab-log", "inspector-panel-log"),
            ("insp-tab-overview", "inspector-panel-overview"),
        ] {
            window.click(tab_id, cx);
            window.render_frame(cx);
            assert!(
                hot_ui::latest_diagnostic().is_none(),
                "hot-ui diagnostic on inspector tab {tab_id}: {:?}",
                hot_ui::latest_diagnostic()
            );
            assert!(window.try_find(panel_id).is_some());
        }
    })
    .unwrap();

    // 3. Hot-reload `inspector.rs` with brand-new `use_keyed_state("boost-mode")` + `comms.rs`
    let upgraded_inspector = r#"
        #[hot_ui::hot_ui]
        pub fn render_inspector(
            props: &InspectorProps,
            on_action: UiCallback<InspectorAction>,
            window: &mut Window,
            cx: &mut App,
        ) -> AnyElement {
            let t = theme::current(cx);
            let diag_open = window.use_keyed_state("diag-expanded", cx, |_, _| false);
            let is_diag_open = *diag_open.read(cx);
            let boost = window.use_keyed_state("boost-mode", cx, |_, _| false);
            let is_boost = *boost.read(cx);
            let boost_cb = boost.clone();
            let _ = on_action;
            v_flex()
                .id("meridian-inspector-hot-v2")
                .test_support()
                .size_full()
                .p_3()
                .gap_2()
                .child(div().text_color(t.accent_bright).child(format!("LIVE {}", props.beacon_id)))
                .child(
                    div()
                        .id("boost-mode-toggle")
                        .test_support()
                        .role(Role::Button)
                        .aria_label(if is_boost { "BOOST ON" } else { "BOOST OFF" })
                        .cursor_pointer()
                        .on_click(move |_, _, cx| {
                            boost_cb.update(cx, |v, cx| {
                                *v = !*v;
                                cx.notify();
                            });
                        })
                        .child(if is_boost { "BOOST ON" } else { "BOOST OFF" }),
                )
                .when(is_diag_open, |el| {
                    el.child(div().id("diag-drawer-body").test_support().child("DIAG PERSISTED"))
                })
                .into_any_element()
        }
    "#;
    let upgraded_comms = r#"
        #[hot_ui::hot_ui]
        pub fn render_comms(
            props: &CommsProps,
            slots: &mut UiSlots,
            on_action: UiCallback<CommsAction>,
            window: &mut Window,
            cx: &mut App,
        ) -> AnyElement {
            let _ = (window, on_action);
            let t = theme::current(cx);
            v_flex()
                .id("meridian-comms-hot-v2")
                .test_support()
                .w_full()
                .h(px(286.))
                .p_3()
                .gap_2()
                .border_t_2()
                .border_color(t.accent)
                .child(div().text_color(t.accent_bright).child(props.sector_code.clone()))
                .child(
                    h_flex()
                        .id("comms-composer-frame-hot-v2")
                        .test_support()
                        .p_2()
                        .when_some(slots.try_take("comms_input"), |d, el| d.child(el)),
                )
                .into_any_element()
        }
    "#;

    hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/inspector.rs",
        upgraded_inspector,
    )
    .expect("upgraded inspector reloads");
    hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/comms.rs",
        upgraded_comms,
    )
    .expect("upgraded comms reloads");

    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
        assert!(window.try_find("meridian-inspector-hot-v2").is_some());
        assert!(window.try_find("meridian-comms-hot-v2").is_some());
        assert!(window.try_find("diag-drawer-body").is_some());
        assert_eq!(app.read(cx).search_input.read(cx).value().as_ref(), "OLYMPUS");
        assert_eq!(
            app.read(cx).comms_input.read(cx).value().as_ref(),
            "adjust inclination +1.4deg"
        );
        assert!((app.read(cx).viewport.read(cx).yaw - yaw_before).abs() < 1e-5);

        window.click("boost-mode-toggle", cx);
        window.render_frame(cx);
        assert_eq!(
            window
                .try_find("boost-mode-toggle")
                .and_then(|e| e.label().map(str::to_string)),
            Some("BOOST ON".to_string())
        );
    })
    .unwrap();

    // 4. LKG fault recovery on broken syntax
    let broken =
        "#[hot_ui::hot_ui]\npub fn render_inspector() -> AnyElement {\n    div().gap_2(\n}\n";
    let err = hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/inspector.rs",
        broken,
    )
    .expect_err("broken syntax must fail reload");
    assert!(err.line >= 3);
    assert!(hot_ui::latest_diagnostic().is_some());

    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
        assert!(window.try_find("meridian-inspector-hot-v2").is_some());
        assert_eq!(
            window
                .try_find("boost-mode-toggle")
                .and_then(|e| e.label().map(str::to_string)),
            Some("BOOST ON".to_string())
        );
        let badge = window
            .try_find("hot-ui-status-badge")
            .and_then(|e| e.label().map(str::to_string))
            .unwrap_or_default();
        assert!(badge.contains("hot-ui error") && badge.contains("LKG active"));
    })
    .unwrap();

    // 5. Recover cleanly + live JSON theme reloads across all 3 palettes
    hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/inspector.rs",
        upgraded_inspector,
    )
    .expect("clean inspector recovers");
    assert!(hot_ui::latest_diagnostic().is_none());

    let tmp_theme = std::env::temp_dir().join("meridian-test-hot-theme.json");
    for (file, expected_preset) in [
        (ThemeFile::solaris_amber(), ThemePreset::Solaris),
        (ThemeFile::alabaster_lab(), ThemePreset::Alabaster),
        (ThemeFile::obsidian_cyan(), ThemePreset::Obsidian),
    ] {
        std::fs::write(&tmp_theme, serde_json::to_string_pretty(&file).unwrap()).unwrap();
        cx.update(|cx| {
            hot_bridge::reload_hot_theme_path(&tmp_theme, cx).expect("theme JSON reloads");
        });
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            assert_eq!(theme::current(cx).preset, expected_preset);
        })
        .unwrap();
    }
    let _ = std::fs::remove_file(&tmp_theme);
    hot_ui::HotRegistry::global().reset_for_test();
}
