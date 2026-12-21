//! The per-frame time of a view of about a hundred widgets, compiled and interpreted. Ignored by
//! default; run it optimized:
//!
//! ```text
//! cargo test --release --test timing -- --ignored --nocapture
//! ```

#![cfg(feature = "vm")]

mod common;

use std::time::{Duration, Instant};

use egui_demo::{EguiBackend, engine, views};
use hot_ui::{HotPlace, HotVal, HotValue, RtVal};
use views::bench::BenchRow;

/// Rows of the bench view: 3 widgets per row, plus a row of `ROWS / 4` buttons.
const ROWS: usize = 32;
const FRAMES: usize = 400;

/// The median frame time and the median time spent in the view, over `FRAMES` frames after a
/// warm-up.
fn measure(mut view: impl FnMut(&mut egui::Ui)) -> (Duration, Duration) {
    let ctx = egui::Context::default();
    let mut frame_times = Vec::new();
    let mut view_times = Vec::new();
    for i in 0..FRAMES + 50 {
        let mut in_view = Duration::ZERO;
        let start = Instant::now();
        let out = ctx.run_ui(common::input(i, vec![]), |ui| {
            let t = Instant::now();
            view(ui);
            in_view += t.elapsed();
        });
        let total = start.elapsed();
        common::frame_text_cheap(out);
        if i >= 50 {
            frame_times.push(total);
            view_times.push(in_view);
        }
    }
    frame_times.sort();
    view_times.sort();
    (frame_times[FRAMES / 2], view_times[FRAMES / 2])
}

/// Times `function` of `views::bench` compiled (`compiled`) and interpreted, and prints both.
fn compare(function: &str, mut compiled: impl FnMut(&mut egui::Ui)) {
    let engine = engine();
    let backend = EguiBackend::current();
    let widgets = ROWS * 3 + if function == "bench" { ROWS / 4 } else { 0 };
    let (cf, cv) = measure(|ui| compiled(ui));
    let (iff, iv) = measure(|ui| {
        backend
            .run_view(
                &engine,
                "views::bench",
                function,
                ui,
                vec![HotVal::Int(ROWS as i64)],
            )
            .unwrap();
    });
    println!("{function}: {widgets} widgets, median of {FRAMES} frames");
    println!("  compiled:    frame {cf:?}, view {cv:?}");
    println!("  interpreted: frame {iff:?}, view {iv:?}");
    println!(
        "  view time interpreted / compiled: {:.2}x; frame time: {:.2}x",
        iv.as_secs_f64() / cv.as_secs_f64(),
        iff.as_secs_f64() / cf.as_secs_f64()
    );
}

#[test]
#[ignore = "timing; run with --release --ignored --nocapture"]
fn hundred_widgets() {
    compare("bench", |ui| {
        views::bench::bench(ui, ROWS);
    });
    compare("bench_rows", |ui| {
        views::bench::bench_rows(ui, ROWS);
    });
}

#[test]
#[ignore = "timing; run with --release --ignored --nocapture"]
fn hundred_writing_widgets() {
    let rows = || {
        (0..25)
            .map(|i| BenchRow {
                on: i % 2 == 0,
                level: i,
                name: format!("name {i}"),
                speed: i as f64,
            })
            .collect::<Vec<_>>()
    };
    let engine = engine();
    let backend = EguiBackend::current();
    let mut state = rows();
    let (cf, cv) = measure(|ui| {
        views::bench::bench_form(ui, &mut state);
    });
    let place = HotPlace::new(rows().to_hot());
    let (iff, iv) = measure(|ui| {
        backend
            .run_view_with(
                &engine,
                "views::bench",
                "bench_form",
                ui,
                vec![RtVal::MutRef(place.clone())],
            )
            .unwrap();
    });
    println!("bench_form: 100 writing widgets (25 rows of 4), median of {FRAMES} frames");
    println!("  compiled:    frame {cf:?}, view {cv:?}");
    println!("  interpreted: frame {iff:?}, view {iv:?}");
    println!(
        "  view time interpreted / compiled: {:.2}x; frame time: {:.2}x",
        iv.as_secs_f64() / cv.as_secs_f64(),
        iff.as_secs_f64() / cf.as_secs_f64()
    );
}
