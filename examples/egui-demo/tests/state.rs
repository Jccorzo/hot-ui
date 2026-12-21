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
