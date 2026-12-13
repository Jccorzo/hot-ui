//! Headless micro-benchmark measuring real `hot-ui` source reloads, live `hot-theme.json`
//! reloads, and full `1440 x 900` `MeridianApp` frame render latency (`compiled` vs `hot-ui`
//! interpreted across all 5 views). Prints structured JSON to stdout.
//!
//! Run with:
//! `cargo +stable run --example bench_hot_ui --features capture,hot-ui`

use std::path::Path;
use std::time::Instant;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Bounds, Point, TestAppContext, WindowBounds, WindowOptions, px, size};
use meridian_showcase::theme::ThemeFile;
use meridian_showcase::{MeridianApp, hot_bridge, init};
use serde::Serialize;

const RELOAD_ITERS: usize = 15;
const THEME_ITERS: usize = 15;
const FRAME_ITERS: usize = 60;

#[derive(Serialize)]
struct FileReloadBench {
    file: String,
    lines: usize,
    min_ms: f64,
    median_ms: f64,
    max_ms: f64,
}

#[derive(Serialize)]
struct BenchReport {
    reload_iterations: usize,
    theme_iterations: usize,
    frame_iterations: usize,
    file_reloads: Vec<FileReloadBench>,
    inspector_reload_median_ms: f64,
    all_views_median_ms: f64,
    theme_json_reload_min_ms: f64,
    theme_json_reload_median_ms: f64,
    theme_json_reload_max_ms: f64,
    frame_compiled_us: f64,
    frame_hot_interpreted_us: f64,
    frame_overhead_us: f64,
    frame_overhead_pct: f64,
    rtval_size_bytes: usize,
    built_node_size_bytes: usize,
}

fn median(samples: &mut [f64]) -> f64 {
    samples.sort_by(|a, b| a.total_cmp(b));
    let n = samples.len();
    if n % 2 == 1 {
        samples[n / 2]
    } else {
        (samples[n / 2 - 1] + samples[n / 2]) * 0.5
    }
}

fn main() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    hot_ui::HotRegistry::global().reset_for_test();

    let mut cx = TestAppContext::single();
    cx.executor().allow_parking();
    cx.update(init);

    let view_files = [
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

    // 1. Measure real `hot-ui` syn parse + IR lower latency on every declarative view file
    let mut file_reloads = Vec::new();
    for rel in view_files {
        let full = manifest.join(rel);
        let lines = std::fs::read_to_string(&full)
            .map(|s| s.lines().count())
            .unwrap_or(0);
        // Warmup
        hot_ui::HotRegistry::global()
            .reload_file(&full)
            .expect("warmup reload must succeed");
        let mut times = Vec::with_capacity(RELOAD_ITERS);
        for _ in 0..RELOAD_ITERS {
            let t0 = Instant::now();
            hot_ui::HotRegistry::global()
                .reload_file(&full)
                .expect("view file reloads cleanly");
            times.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let med = median(&mut times);
        file_reloads.push(FileReloadBench {
            file: rel.to_string(),
            lines,
            min_ms: times[0],
            median_ms: med,
            max_ms: *times.last().unwrap(),
        });
    }

    let inspector_reload_median_ms = file_reloads[0].median_ms;
    let mut all_medians: Vec<f64> = file_reloads.iter().map(|r| r.median_ms).collect();
    let all_views_median_ms = median(&mut all_medians);

    // 2. Mount full 1440x900 MeridianApp in headless GPUI
    hot_ui::HotRegistry::global().reset_for_test();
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
        .expect("Meridian bench window opens")
    });

    cx.update_window(window, |_, window, cx| {
        app.update(cx, |m, cx| {
            m.set_search_text("OLYMPUS", window, cx);
            m.set_comms_text("adjust inclination +1.4deg", window, cx);
        });
        for _ in 0..5 {
            window.refresh();
            window.render_frame(cx);
        }
    })
    .unwrap();

    // 3. Measure live `hot-theme.json` reload latency (alternating Solaris <-> Obsidian)
    let tmp_a = std::env::temp_dir().join("meridian-bench-theme-a.json");
    let tmp_b = std::env::temp_dir().join("meridian-bench-theme-b.json");
    std::fs::write(
        &tmp_a,
        serde_json::to_string_pretty(&ThemeFile::solaris_amber()).unwrap(),
    )
    .unwrap();
    std::fs::write(
        &tmp_b,
        serde_json::to_string_pretty(&ThemeFile::obsidian_cyan()).unwrap(),
    )
    .unwrap();

    let mut theme_times = Vec::with_capacity(THEME_ITERS);
    for i in 0..THEME_ITERS {
        let path = if i % 2 == 0 { &tmp_a } else { &tmp_b };
        let t0 = Instant::now();
        cx.update(|cx| {
            hot_bridge::reload_hot_theme_path(path, cx).expect("theme JSON reloads");
        });
        theme_times.push(t0.elapsed().as_secs_f64() * 1000.0);
    }
    let _ = std::fs::remove_file(&tmp_a);
    let _ = std::fs::remove_file(&tmp_b);
    let theme_med = median(&mut theme_times);
    let theme_min = theme_times[0];
    let theme_max = *theme_times.last().unwrap();

    // 4. Measure full 1440x900 frame render time: compiled (gen #0) vs all-5-views hot-ui interpreted
    hot_ui::HotRegistry::global().reset_for_test();
    let frame_compiled_us = cx
        .update_window(window, |_, window, cx| {
            for _ in 0..5 {
                window.refresh();
                window.render_frame(cx);
            }
            let t0 = Instant::now();
            for _ in 0..FRAME_ITERS {
                window.refresh();
                window.render_frame(cx);
            }
            t0.elapsed().as_secs_f64() * 1_000_000.0 / FRAME_ITERS as f64
        })
        .unwrap();

    // Reload ALL 5 declarative UI modules into HotRegistry
    for rel in view_files {
        hot_ui::HotRegistry::global()
            .reload_file(&manifest.join(rel))
            .expect("hot-ui view reloads cleanly");
    }

    let frame_hot_interpreted_us = cx
        .update_window(window, |_, window, cx| {
            window.refresh();
            window.render_frame(cx);
            assert!(
                hot_ui::latest_diagnostic().is_none(),
                "unexpected hot-ui diagnostic during frame benchmark: {:?}",
                hot_ui::latest_diagnostic()
            );
            for _ in 0..5 {
                window.refresh();
                window.render_frame(cx);
            }
            let _ = hot_ui::vm::stats::take();
            let t0 = Instant::now();
            for _ in 0..FRAME_ITERS {
                window.refresh();
                window.render_frame(cx);
            }
            let us = t0.elapsed().as_secs_f64() * 1_000_000.0 / FRAME_ITERS as f64;
            let stats = hot_ui::vm::stats::take();
            eprintln!("vm stats per frame: {:?} / {FRAME_ITERS}", stats);
            us
        })
        .unwrap();

    // For profiling: keep rendering interpreted frames for `BENCH_HOT_UI_SPIN_SECS` seconds so a
    // sampling profiler can attach to the process.
    if let Some(secs) = std::env::var("BENCH_HOT_UI_SPIN_SECS")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
    {
        eprintln!("spinning interpreted frames for {secs}s (pid {})", std::process::id());
        cx.update_window(window, |_, window, cx| {
            let t0 = Instant::now();
            while t0.elapsed().as_secs_f64() < secs {
                window.refresh();
                window.render_frame(cx);
            }
        })
        .unwrap();
    }

    let frame_overhead_us = frame_hot_interpreted_us - frame_compiled_us;
    let frame_overhead_pct = if frame_compiled_us > 0.0 {
        (frame_overhead_us / frame_compiled_us) * 100.0
    } else {
        0.0
    };

    let report = BenchReport {
        reload_iterations: RELOAD_ITERS,
        theme_iterations: THEME_ITERS,
        frame_iterations: FRAME_ITERS,
        file_reloads,
        inspector_reload_median_ms,
        all_views_median_ms,
        theme_json_reload_min_ms: theme_min,
        theme_json_reload_median_ms: theme_med,
        theme_json_reload_max_ms: theme_max,
        frame_compiled_us,
        frame_hot_interpreted_us,
        frame_overhead_us,
        frame_overhead_pct,
        rtval_size_bytes: std::mem::size_of::<hot_ui::RtVal<hot_bridge::GpuiBackend>>(),
        built_node_size_bytes: std::mem::size_of::<hot_bridge::BuiltNode>(),
    };

    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
