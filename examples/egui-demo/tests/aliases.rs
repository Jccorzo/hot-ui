//! Writing through a `&mut` alias or a pattern over a `&mut` place (`let r = &mut s.count`,
//! `if let Some(sel) = &mut s.selected`, `match &mut s.mode`, `get_mut`, `as_mut`),
//! compiled and interpreted, in the same frames.
//!
//! Each view is written once: the `guest!` macro compiles it and hands its text to the engine.
//! Ignored until the engine writes through these forms (today they edit a copy, silently).

#![cfg(feature = "vm")]

mod common;

use common::{Step, assert_same_frames, drive};
use egui_demo::{EguiBackend, hot_egui};
use hot_ui::{HotEngine, HotPlace, HotValue, RtVal};

/// Defines `mod $name { .. }` from the items, and `$name::SRC`, their text.
macro_rules! guest {
    ($name:ident { $($item:tt)* }) => {
        mod $name {
            $($item)*
            pub const SRC: &str = stringify!($($item)*);
        }
    };
}

/// Runs `module::view` compiled over `state` and interpreted over a place holding it through
/// `steps`; asserts equal frames and final states; returns the final state.
fn parity<S: HotValue + Clone + PartialEq + std::fmt::Debug>(
    src: &str,
    steps: &[Step],
    state: S,
    mut compiled: impl FnMut(&mut egui::Ui, &mut S),
) -> S {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module("hot_egui", hot_egui::HOT_EGUI_ENGINE_MODULE)
        .expect("the hot_egui module");
    engine.upsert_module("m", src).expect("the view compiles");
    let backend = EguiBackend::current();
    let mut rust = state.clone();
    let (a, _) = drive(steps, |ui| compiled(ui, &mut rust));
    let place = HotPlace::new(state.to_hot());
    let (b, _) = drive(steps, |ui| {
        backend
            .run_view_with(&engine, "m", "view", ui, vec![RtVal::MutRef(place.clone())])
            .unwrap_or_else(|d| panic!("{}", d.one_line()))
    });
    assert_same_frames("view", &a, &b);
    assert_eq!(rust.to_hot(), place.get(), "final state");
    assert!(engine.take_callback_errors().is_empty());
    rust
}

guest!(alias {
    #[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
    pub struct State {
        pub count: i64,
    }

    pub fn view(ui: &mut egui::Ui, s: &mut State) {
        let r = &mut s.count;
        if ui.button("more").clicked() {
            *r += 1;
        }
        ui.label(format!("count {}", s.count));
    }
});

#[test]
#[ignore = "waits on `let r = &mut place` writing back in the engine"]
fn a_mut_alias_writes_its_place() {
    let s = parity(
        alias::SRC,
        &[Step::ClickText("more"), Step::ClickText("more")],
        alias::State::default(),
        alias::view,
    );
    assert_eq!(s.count, 2);
}

guest!(if_let {
    #[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
    pub struct State {
        pub selected: Option<i64>,
    }

    pub fn view(ui: &mut egui::Ui, s: &mut State) {
        if let Some(sel) = &mut s.selected {
            if ui.button("next").clicked() {
                *sel += 1;
            }
            ui.add(egui::DragValue::new(sel));
        }
        ui.label(format!("{:?}", s.selected));
    }
});

#[test]
#[ignore = "waits on `if let` over a `&mut` place writing back in the engine"]
fn if_let_over_a_mut_option() {
    let s = parity(
        if_let::SRC,
        &[Step::ClickText("next")],
        if_let::State { selected: Some(4) },
        if_let::view,
    );
    assert_eq!(s.selected, Some(5));
}

guest!(match_mut {
    #[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
    pub enum Mode {
        #[default]
        Off,
        Level(i64),
    }

    #[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
    pub struct State {
        pub mode: Mode,
    }

    pub fn view(ui: &mut egui::Ui, s: &mut State) {
        match &mut s.mode {
            Mode::Level(n) => {
                if ui.button("up").clicked() {
                    *n += 1;
                }
                ui.add(egui::Slider::new(n, 0..=10));
            }
            Mode::Off => {
                if ui.button("on").clicked() {
                    s.mode = Mode::Level(0);
                }
            }
        }
    }
});

#[test]
#[ignore = "waits on `match` over a `&mut` place writing back in the engine"]
fn match_over_a_mut_enum() {
    let s = parity(
        match_mut::SRC,
        &[
            Step::ClickText("on"),
            Step::ClickText("up"),
            Step::ClickText("up"),
        ],
        match_mut::State::default(),
        match_mut::view,
    );
    assert_eq!(s.mode, match_mut::Mode::Level(2));
}

guest!(get_mut {
    #[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
    pub struct Row {
        pub on: bool,
    }

    #[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
    pub struct State {
        pub rows: Vec<Row>,
        pub title: Option<String>,
    }

    pub fn view(ui: &mut egui::Ui, s: &mut State) {
        if let Some(row) = s.rows.get_mut(1) {
            ui.checkbox(&mut row.on, "second");
        }
        if let Some(title) = s.title.as_mut() {
            ui.text_edit_singleline(title);
        }
        ui.label(format!("{:?}", s.rows));
    }
});

#[test]
#[ignore = "waits on `get_mut` and `as_mut` handing out places in the engine"]
fn get_mut_and_as_mut_hand_out_places() {
    let s = parity(
        get_mut::SRC,
        &[
            Step::ClickText("second"),
            Step::ClickText("title"),
            Step::Type("!"),
        ],
        get_mut::State {
            rows: vec![get_mut::Row::default(), get_mut::Row::default()],
            title: Some("title".to_string()),
        },
        get_mut::view,
    );
    assert!(s.rows[1].on);
    assert_eq!(s.title.as_deref(), Some("title!"));
}
