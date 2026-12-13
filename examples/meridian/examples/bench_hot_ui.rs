//! Headless micro-benchmark measuring real `hot-ui` source reloads (the first reload of each
//! view file, and reloads after a one-line edit), live `hot-theme.json` reloads, and full
//! `1440 x 900` `MeridianApp` frame render latency (`compiled` vs every view interpreted).
//! Prints structured JSON to stdout.
//!
//! Run with:
//! `cargo +stable run --example bench_hot_ui --features capture,hot-ui`

use std::path::Path;
use std::time::Instant;

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, Point, TestAppContext, WindowBounds, WindowOptions, px, size,
};
use meridian_showcase::theme::ThemeFile;
use meridian_showcase::{MeridianApp, hot_bridge, init};
use serde::Serialize;

const RELOAD_ITERS: usize = 15;
const THEME_ITERS: usize = 15;
/// Rounds of frame measurements, each a block of compiled frames then a block of interpreted
/// frames.
const FRAME_ROUNDS: usize = 15;
const FRAME_BLOCK: usize = 8;

#[derive(Serialize)]
struct FileReloadBench {
    file: String,
    lines: usize,
    /// The first reload of the file (nothing cached).
    cold_ms: f64,
    /// Reloads alternating between the file and a copy with one line edited.
    min_ms: f64,
    median_ms: f64,
    max_ms: f64,
}

/// One block of frames, timed.
#[derive(Clone, Copy)]
struct Timed {
    /// Wall-clock microseconds per frame.
    wall: f64,
    /// Microseconds of this thread's CPU time per frame.
    cpu: f64,
}

/// One round of frame blocks: compiled, interpreted, interpreted with style fusion off.
struct Round {
    compiled: Timed,
    hot: Timed,
    unfused: Timed,
}

#[derive(Serialize)]
struct BenchReport {
    reload_iterations: usize,
    theme_iterations: usize,
    frame_rounds: usize,
    frame_block: usize,
    file_reloads: Vec<FileReloadBench>,
    inspector_reload_median_ms: f64,
    inspector_reload_cold_ms: f64,
    all_views_median_ms: f64,
    all_views_cold_median_ms: f64,
    theme_json_reload_min_ms: f64,
    theme_json_reload_median_ms: f64,
    theme_json_reload_max_ms: f64,
    frame_compiled_us: f64,
    frame_hot_interpreted_us: f64,
    frame_overhead_us: f64,
    /// The same three figures by this thread's CPU clock, and the lowest and highest round.
    frame_compiled_cpu_us: f64,
    frame_hot_interpreted_cpu_us: f64,
    frame_overhead_cpu_us: f64,
    frame_overhead_cpu_spread_us: [f64; 2],
    frame_overhead_pct: f64,
    /// Builder calls per interpreted frame: applied one by one, and fused into batches.
    builder_calls_per_frame: f64,
    fused_calls_per_frame: f64,
    style_batches_per_frame: f64,
    /// Median over the rounds of the CPU time per interpreted frame with style fusion off minus
    /// with it on.
    style_fusion_saving_cpu_us: f64,
    rtval_size_bytes: usize,
    built_node_size_bytes: usize,
}

/// CPU time of this thread in microseconds: unlike the wall clock, it does not count the time
/// the thread waits while other programs run, which on a busy machine is most of the noise.
#[cfg(unix)]
fn thread_cpu_us() -> f64 {
    let mut ts = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    // SAFETY: `ts` is a valid `timespec` to write to.
    let rc = unsafe { libc::clock_gettime(libc::CLOCK_THREAD_CPUTIME_ID, &mut ts) };
    assert_eq!(rc, 0, "clock_gettime(CLOCK_THREAD_CPUTIME_ID) failed");
    ts.tv_sec as f64 * 1_000_000.0 + ts.tv_nsec as f64 / 1000.0
}

#[cfg(not(unix))]
fn thread_cpu_us() -> f64 {
    f64::NAN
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

/// `source` with a comment appended to the line after its first `#[hot_ui` attribute.
fn one_line_edit(source: &str) -> String {
    let mut lines: Vec<String> = source.lines().map(str::to_string).collect();
    let at = lines
        .iter()
        .position(|l| l.contains("#[hot_ui"))
        .map_or(0, |i| i + 1);
    lines[at].push_str(" // edited");
    lines.join("\n") + "\n"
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

    // 1. Reload latency of every view file: the first reload (parse + lower of every item), then
    //    reloads alternating with a copy whose first `#[hot_ui]` signature line has a comment
    //    appended (a one-line edit: only that item is parsed and lowered again).
    let mut file_reloads = Vec::new();
    for rel in view_files {
        let full = std::fs::canonicalize(manifest.join(rel)).expect("view file exists");
        let source = std::fs::read_to_string(&full).expect("view file reads");
        let lines = source.lines().count();
        let edited = one_line_edit(&source);
        let t0 = Instant::now();
        hot_ui::HotRegistry::reload_source_for_test(&full, &source)
            .expect("first reload must succeed");
        let cold_ms = t0.elapsed().as_secs_f64() * 1000.0;
        let mut times = Vec::with_capacity(RELOAD_ITERS);
        for i in 0..RELOAD_ITERS {
            let text = if i % 2 == 0 { &edited } else { &source };
            let t0 = Instant::now();
            hot_ui::HotRegistry::reload_source_for_test(&full, text)
                .expect("view file reloads cleanly");
            times.push(t0.elapsed().as_secs_f64() * 1000.0);
        }
        let med = median(&mut times);
        file_reloads.push(FileReloadBench {
            file: rel.to_string(),
            lines,
            cold_ms,
            min_ms: times[0],
            median_ms: med,
            max_ms: *times.last().unwrap(),
        });
    }

    let inspector_reload_median_ms = file_reloads[0].median_ms;
    let inspector_reload_cold_ms = file_reloads[0].cold_ms;
    let mut all_medians: Vec<f64> = file_reloads.iter().map(|r| r.median_ms).collect();
    let all_views_median_ms = median(&mut all_medians);
    let mut all_cold: Vec<f64> = file_reloads.iter().map(|r| r.cold_ms).collect();
    let all_views_cold_median_ms = median(&mut all_cold);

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

    // 4. Measure full 1440x900 frame render time, compiled (no view reloaded) and with every view
    //    interpreted, in alternating rounds of `FRAME_BLOCK` frames: each round's overhead is the
    //    difference of two measurements taken moments apart, so load that comes and goes on a
    //    shared machine shifts both alike. Each block is timed by the wall clock and by this
    //    thread's CPU clock (GPUI's test executor runs everything on this thread). The figures
    //    are the medians over the rounds.
    let mut rounds: Vec<Round> = Vec::with_capacity(FRAME_ROUNDS);
    let mut stats = Vec::with_capacity(FRAME_ROUNDS);
    let time_block = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            for _ in 0..3 {
                window.refresh();
                window.render_frame(cx);
            }
            let _ = hot_ui::vm::stats::take();
            let t0 = Instant::now();
            let c0 = thread_cpu_us();
            for _ in 0..FRAME_BLOCK {
                window.refresh();
                window.render_frame(cx);
            }
            let cpu = (thread_cpu_us() - c0) / FRAME_BLOCK as f64;
            let wall = t0.elapsed().as_secs_f64() * 1_000_000.0 / FRAME_BLOCK as f64;
            (Timed { wall, cpu }, hot_ui::vm::stats::take())
        })
        .unwrap()
    };
    for _ in 0..FRAME_ROUNDS {
        hot_ui::HotRegistry::global().reset_for_test();
        let (compiled, _) = time_block(&mut cx);
        for rel in view_files {
            hot_ui::HotRegistry::global()
                .reload_file(&manifest.join(rel))
                .expect("hot-ui view reloads cleanly");
        }
        cx.update_window(window, |_, window, cx| {
            window.refresh();
            window.render_frame(cx);
            assert!(
                hot_ui::latest_diagnostic().is_none(),
                "unexpected hot-ui diagnostic during frame benchmark: {:?}",
                hot_ui::latest_diagnostic()
            );
        })
        .unwrap();
        let (hot, round_stats) = time_block(&mut cx);
        // The same frames with every builder call on its own (style fusion off).
        let was = hot_ui::vm::stats::set_style_fusion(false);
        let (unfused, _) = time_block(&mut cx);
        hot_ui::vm::stats::set_style_fusion(was);
        rounds.push(Round {
            compiled,
            hot,
            unfused,
        });
        stats.push(round_stats);
    }
    if let Some(s) = stats.last() {
        eprintln!("vm stats per frame: {s:?} / {FRAME_BLOCK}");
    }
    let med = |f: &dyn Fn(&Round) -> f64| median(&mut rounds.iter().map(f).collect::<Vec<_>>());
    let frame_compiled_us = med(&|r| r.compiled.wall);
    let frame_hot_interpreted_us = med(&|r| r.hot.wall);
    let frame_overhead_us = med(&|r| r.hot.wall - r.compiled.wall);
    let frame_compiled_cpu_us = med(&|r| r.compiled.cpu);
    let frame_hot_interpreted_cpu_us = med(&|r| r.hot.cpu);
    let frame_overhead_cpu_us = med(&|r| r.hot.cpu - r.compiled.cpu);
    let mut cpu_overheads: Vec<f64> = rounds.iter().map(|r| r.hot.cpu - r.compiled.cpu).collect();
    cpu_overheads.sort_by(f64::total_cmp);
    let frame_overhead_cpu_spread_us = [cpu_overheads[0], cpu_overheads[cpu_overheads.len() - 1]];
    let style_fusion_saving_cpu_us = med(&|r| r.unfused.cpu - r.hot.cpu);

    // For profiling: keep rendering interpreted frames for `BENCH_HOT_UI_SPIN_SECS` seconds so a
    // sampling profiler can attach to the process.
    if let Some(secs) = std::env::var("BENCH_HOT_UI_SPIN_SECS")
        .ok()
        .and_then(|s| s.parse::<f64>().ok())
    {
        eprintln!(
            "spinning interpreted frames for {secs}s (pid {})",
            std::process::id()
        );
        cx.update_window(window, |_, window, cx| {
            let t0 = Instant::now();
            while t0.elapsed().as_secs_f64() < secs {
                window.refresh();
                window.render_frame(cx);
            }
        })
        .unwrap();
    }

    let per_frame = |f: fn(&hot_ui::vm::stats::VmStats) -> u64| {
        stats.iter().map(f).sum::<u64>() as f64 / (stats.len() * FRAME_BLOCK) as f64
    };
    let frame_overhead_pct = if frame_compiled_us > 0.0 {
        (frame_overhead_us / frame_compiled_us) * 100.0
    } else {
        0.0
    };

    let report = BenchReport {
        reload_iterations: RELOAD_ITERS,
        theme_iterations: THEME_ITERS,
        frame_rounds: FRAME_ROUNDS,
        frame_block: FRAME_BLOCK,
        file_reloads,
        inspector_reload_median_ms,
        inspector_reload_cold_ms,
        all_views_median_ms,
        all_views_cold_median_ms,
        theme_json_reload_min_ms: theme_min,
        theme_json_reload_median_ms: theme_med,
        theme_json_reload_max_ms: theme_max,
        frame_compiled_us,
        frame_hot_interpreted_us,
        frame_overhead_us,
        frame_compiled_cpu_us,
        frame_hot_interpreted_cpu_us,
        frame_overhead_cpu_us,
        frame_overhead_cpu_spread_us,
        frame_overhead_pct,
        builder_calls_per_frame: per_frame(|s| s.in_place + s.node_calls),
        fused_calls_per_frame: per_frame(|s| s.fused),
        style_batches_per_frame: per_frame(|s| s.batches),
        style_fusion_saving_cpu_us,
        rtval_size_bytes: std::mem::size_of::<hot_ui::RtVal<hot_bridge::GpuiBackend>>(),
        built_node_size_bytes: std::mem::size_of::<hot_bridge::BuiltNode>(),
    };

    println!("{}", serde_json::to_string_pretty(&report).unwrap());
}
