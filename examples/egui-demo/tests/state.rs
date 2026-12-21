//! `hot_state` / `set_hot_state` in every build: in egui's memory without the engine, in the
//! bridge's store with it.

mod common;

use egui_demo::{hot_state, set_hot_state};

#[test]
fn a_value_is_kept_between_frames() {
    let ctx = egui::Context::default();
    let mut seen = Vec::new();
    for i in 0..3 {
        let out = ctx.run_ui(common::input(i, vec![]), |ui| {
            let n: i64 = hot_state(ui, "n", 10);
            seen.push(n);
            set_hot_state(ui, "n", n + 1);
            // Another key, another value.
            let s: String = hot_state(ui, "s", "x".to_string());
            assert_eq!(s, "x");
        });
        common::frame_text_cheap(out);
    }
    assert_eq!(seen, [10, 11, 12]);
}

/// Counts up `"n"` once a frame for `frames` frames of `ctx`; returns the values seen.
fn count_on(ctx: &egui::Context, frames: usize) -> Vec<i64> {
    let mut seen = Vec::new();
    for i in 0..frames {
        let out = ctx.run_ui(common::input(i, vec![]), |ui| {
            let n: i64 = hot_state(ui, "n", 0);
            seen.push(n);
            set_hot_state(ui, "n", n + 1);
        });
        common::frame_text_cheap(out);
    }
    seen
}

#[test]
fn each_context_keeps_its_own_values() {
    let (a, b) = (egui::Context::default(), egui::Context::default());
    assert_eq!(count_on(&a, 3), [0, 1, 2]);
    // The same key and the same id in another context: its own value, as in egui's memory.
    assert_eq!(count_on(&b, 2), [0, 1]);
    assert_eq!(count_on(&a, 1), [3]);
    // Clearing a context's memory forgets its values, as it does egui's own.
    a.memory_mut(|m| m.data.clear());
    assert_eq!(count_on(&a, 1), [0]);
    assert_eq!(count_on(&b, 1), [2]);
}

#[cfg(feature = "vm")]
#[test]
fn the_values_of_a_dropped_context_are_freed() {
    egui_demo::hot_egui::clear_hot_state();
    for _ in 0..50 {
        let ctx = egui::Context::default();
        count_on(&ctx, 1);
    }
    let ctx = egui::Context::default();
    count_on(&ctx, 1);
    assert_eq!(egui_demo::hot_egui::hot_state_len(), 1);
}
