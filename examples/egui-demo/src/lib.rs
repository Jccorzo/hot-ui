//! egui views that run compiled, or interpreted on hot-ui's engine through the egui bridge
//! (`hot_ui::bind_egui!`).
//!
//! Each file under `views/` is ordinary Rust: compiled as a module of [`views`], and embedded as
//! text in [`sources`] so the engine runs the same functions. `tests/parity.rs` runs each view
//! both ways in headless egui frames and compares what egui painted.

/// The views, compiled.
pub mod views {
    pub mod bench;
    pub mod buttons;
    pub mod containers;
    pub mod form;
    pub mod layout;
    pub mod list;
    pub mod misc;
    pub mod panels;
    pub mod responses;
    pub mod tasks;
    pub mod text;
    pub mod widgets;
}

/// The text of each view file, as the engine's modules.
pub mod sources {
    /// `(module name, source)` of every view file.
    pub const ALL: &[(&str, &str)] = &[
        ("views::bench", include_str!("views/bench.rs")),
        ("views::buttons", include_str!("views/buttons.rs")),
        ("views::containers", include_str!("views/containers.rs")),
        ("views::form", include_str!("views/form.rs")),
        ("views::layout", include_str!("views/layout.rs")),
        ("views::list", include_str!("views/list.rs")),
        ("views::misc", include_str!("views/misc.rs")),
        ("views::panels", include_str!("views/panels.rs")),
        ("views::responses", include_str!("views/responses.rs")),
        ("views::tasks", include_str!("views/tasks.rs")),
        ("views::text", include_str!("views/text.rs")),
        ("views::widgets", include_str!("views/widgets.rs")),
    ];
}

hot_ui::bind_egui!(egui);

/// An engine with every view module loaded.
///
/// # Panics
///
/// When a view file does not compile on the engine.
#[cfg(feature = "vm")]
pub fn engine() -> hot_ui::HotEngine {
    let mut engine = hot_ui::HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    // `crate::hot_egui::hot_state` in the views resolves among the engine's modules.
    if let Err(errors) = engine.upsert_module("hot_egui", hot_egui::HOT_EGUI_ENGINE_MODULE) {
        panic!("the hot_egui module does not compile on the engine: {errors:?}");
    }
    for (name, src) in sources::ALL {
        if let Err(errors) = engine.upsert_module(name, src) {
            panic!("{name} does not compile on the engine: {errors:?}");
        }
    }
    engine
}
