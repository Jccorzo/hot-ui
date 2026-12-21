//! Widgets that write through `&mut`, compiled and interpreted, driven by the same input: the
//! frames egui paints, the view's values, and the final state must be equal, and the input
//! must actually have changed the state.

#![cfg(feature = "vm")]

mod common;

use common::{Step, assert_same_frames, drive};
use egui::vec2;
use egui_demo::views::form::{self, Form, Mode};
use egui_demo::views::panels::{self, Colors, Panels};
use egui_demo::{EguiBackend, engine};
use hot_ui::{HotPlace, HotVal, HotValue, RtVal};

/// Runs `form::<function>` compiled over `state` and interpreted over a place holding it,
/// through `steps`; asserts equal frames and values; returns (compiled state, interpreted
/// state as data).
fn parity_with_state<S: HotValue + Clone, T: HotValue>(
    steps: &[Step],
    state: S,
    function: &str,
    compiled: impl FnMut(&mut egui::Ui, &mut S) -> T,
) -> (S, HotVal) {
    parity_in("views::form", steps, state, function, compiled)
}

/// [`parity_with_state`] for a function of `module`.
fn parity_in<S: HotValue + Clone, T: HotValue>(
    module: &str,
    steps: &[Step],
    state: S,
    function: &str,
    mut compiled: impl FnMut(&mut egui::Ui, &mut S) -> T,
) -> (S, HotVal) {
    let engine = engine();
    let backend = EguiBackend::current();
    let mut rust = state.clone();
    let (a, va) = drive(steps, |ui| compiled(ui, &mut rust));
    let place = HotPlace::new(state.to_hot());
    let (b, vb) = drive(steps, |ui| {
        match backend.run_view_with(
            &engine,
            module,
            function,
            ui,
            vec![RtVal::MutRef(place.clone())],
        ) {
            Ok(v) => v,
            Err(d) => panic!("{module}::{function} failed: {}", d.one_line()),
        }
    });
    assert_same_frames(&format!("{module}::{function}"), &a, &b);
    assert_eq!(
        va.iter().map(HotValue::to_hot).collect::<Vec<_>>(),
        vb,
        "values of {function}"
    );
    let errors = engine.take_callback_errors();
    assert!(errors.is_empty(), "{errors:?}");
    let interp = place.get();
    assert_eq!(rust.to_hot(), interp, "final state of {function}");
    (rust, interp)
}

fn run_form(steps: &[Step]) -> Form {
    parity_with_state(steps, Form::default(), "form", form::form).0
}

#[test]
fn the_form_renders_the_same() {
    let state = run_form(&[Step::Idle]);
    assert_eq!(state, Form::default());
}

#[test]
fn clicking_a_checkbox() {
    let state = run_form(&[Step::ClickText("Enabled")]);
    assert!(state.enabled);
}

#[test]
fn toggle_value_flips() {
    let state = run_form(&[Step::ClickText("Toggle"), Step::ClickText("Toggle")]);
    assert!(!state.toggled);
    let state = run_form(&[Step::ClickText("Toggle")]);
    assert!(state.toggled);
}

#[test]
fn a_checkbox_two_closures_deep() {
    let state = run_form(&[Step::ClickText("Deep")]);
    assert!(state.deep);
}

#[test]
fn radio_and_selectable_values_assign_enum_values() {
    let state = run_form(&[Step::ClickText("Safe")]);
    assert_eq!(state.mode, Mode::Safe);
    let state = run_form(&[Step::ClickText("Safe"), Step::ClickText("Stop")]);
    assert_eq!(state.mode, Mode::Off);
}

#[test]
fn typing_into_a_text_edit() {
    let state = run_form(&[Step::ClickText("your name"), Step::Type("Ada")]);
    assert_eq!(state.name, "Ada");
}

#[test]
fn dragging_a_slider() {
    // The rail ends one item spacing left of the slider's text.
    let state = run_form(&[Step::DragFromText(
        "Level",
        vec2(-100.0, 0.0),
        vec2(-40.0, 0.0),
    )]);
    assert!(state.level > 0, "{state:?}");
}

#[test]
fn dragging_a_drag_value() {
    let state = run_form(&[Step::DragFromText("0.0", vec2(5.0, 0.0), vec2(45.0, 0.0))]);
    assert!(state.speed > 0.0, "{state:?}");
}

#[test]
fn picking_a_combo_box_item() {
    let state = run_form(&[Step::ClickText("fast"), Step::ClickText("Off mode")]);
    assert_eq!(state.mode, Mode::Off);
}

#[test]
fn picking_by_index() {
    let state = run_form(&[Step::ClickText("alpha"), Step::ClickText("gamma")]);
    assert_eq!(state.choice, 2);
}

#[test]
fn a_window_closed_by_its_button() {
    let (open, _) = parity_with_state(&[Step::Idle], true, "window", form::window);
    assert!(open);
    // The close button sits at the right end of the title bar (340 points wide here).
    let (open, _) = parity_with_state(
        &[
            Step::Idle,
            Step::ClickRightOf("Settings", "Settings", 125.0),
            Step::Idle,
        ],
        true,
        "window",
        form::window,
    );
    assert!(!open);
}

#[test]
fn a_float_slider() {
    let (v, _) = parity_with_state(
        &[Step::DragFromText(
            "Ratio",
            vec2(-100.0, 0.0),
            vec2(-40.0, 0.0),
        )],
        0.0_f64,
        "float_slider",
        form::float_slider,
    );
    assert!(v > 0.0);
}

#[test]
fn a_bare_mut_parameter() {
    let (on, _) = parity_with_state(&[Step::ClickText("Bare")], false, "bare", form::bare);
    assert!(on);
}

fn run_panels(steps: &[Step]) -> (Panels, Vec<i64>) {
    run_panels_from(Panels::default(), steps)
}

fn run_panels_from(start: Panels, steps: &[Step]) -> (Panels, Vec<i64>) {
    let mut values = Vec::new();
    let (state, _) = parity_in("views::panels", steps, start, "panels", |ui, s| {
        let v = panels::panels(ui, s);
        values.push(v);
        v
    });
    (state, values)
}

#[test]
fn panels_render_the_same() {
    run_panels(&[Step::Idle, Step::Idle]);
}

#[test]
fn a_menu_item_in_a_menu_bar() {
    let (state, _) = run_panels(&[Step::ClickText("File"), Step::ClickText("Quit"), Step::Idle]);
    assert_eq!(state.quits, 1);
}

#[test]
fn a_modal_opens_returns_and_closes() {
    let (state, values) = run_panels(&[Step::ClickText("Open modal"), Step::Idle]);
    assert!(state.modal);
    assert_eq!(values.last(), Some(&7));
    let (state, _) = run_panels(&[
        Step::ClickText("Open modal"),
        Step::Idle,
        Step::ClickText("Close modal"),
    ]);
    assert!(!state.modal);
}

#[test]
fn a_popup_opens_on_click() {
    let (state, _) = run_panels(&[Step::ClickText("Popup"), Step::ClickText("In the popup")]);
    assert_eq!(state, Panels::default());
}

#[test]
fn typing_into_a_code_editor() {
    let start = Panels {
        code: "fn".to_string(),
        ..Panels::default()
    };
    let (state, _) = run_panels_from(start, &[Step::ClickText("fn"), Step::Type(" main")]);
    assert!(state.code.contains("main"), "{state:?}");
}

#[test]
fn color_editors_render_the_same() {
    let (c, _) = parity_in(
        "views::panels",
        &[Step::Idle],
        Colors {
            srgb: [1, 2, 3],
            srgba: [10, 20, 30, 40],
            rgba: [0.1, 0.2, 0.3, 0.4],
        },
        "colors",
        panels::colors,
    );
    assert_eq!(c.srgb, [1, 2, 3]);
}

#[test]
fn keyed_state_counts_the_same() {
    let engine = engine();
    let backend = EguiBackend::current();
    let steps = [Step::ClickText("Add one"), Step::ClickText("Add one")];
    egui_demo::hot_egui::clear_hot_state();
    let (a, va) = drive(&steps, egui_demo::views::buttons::kept_counter);
    egui_demo::hot_egui::clear_hot_state();
    let (b, vb) = drive(&steps, |ui| {
        backend
            .run_view(&engine, "views::buttons", "kept_counter", ui, vec![])
            .unwrap_or_else(|d| panic!("{}", d.one_line()))
    });
    assert_same_frames("kept_counter", &a, &b);
    assert_eq!(va.last(), Some(&2));
    assert_eq!(vb.last(), Some(&HotVal::Int(2)));
}

#[test]
fn a_list_with_add_and_remove() {
    use egui_demo::views::list::{self, List};
    let steps = [
        Step::ClickText("new item"),
        Step::Type("milk"),
        Step::ClickText("Add"),
        Step::ClickText("new item"),
        Step::Type("eggs"),
        Step::ClickText("Add"),
        Step::ClickText("remove 0"),
    ];
    let (state, _) = parity_in("views::list", &steps, List::default(), "list", list::list);
    assert_eq!(state.items, vec!["eggs".to_string()]);
    assert_eq!(state.draft, "");
}

#[test]
fn the_writing_bench_renders_the_same() {
    use egui_demo::views::bench::{self, BenchRow};
    let rows: Vec<BenchRow> = (0..4)
        .map(|i| BenchRow {
            on: i % 2 == 0,
            level: i,
            name: format!("name {i}"),
            speed: i as f64,
        })
        .collect();
    let (state, _) = parity_in(
        "views::bench",
        &[Step::Idle, Step::ClickText("row 1")],
        rows,
        "bench_form",
        |ui, rows: &mut Vec<BenchRow>| bench::bench_form(ui, rows),
    );
    assert!(state[1].on);
}

fn three_tasks() -> egui_demo::views::tasks::Tasks {
    use egui_demo::views::tasks::{Task, Tasks};
    let task = |title: &str, priority| Task {
        title: title.to_string(),
        priority,
        ..Task::default()
    };
    Tasks {
        tasks: vec![task("alpha", 1), task("beta", 2), task("gamma", 3)],
        ..Tasks::default()
    }
}

fn run_tasks(steps: &[Step]) -> egui_demo::views::tasks::Tasks {
    use egui_demo::views::tasks;
    parity_in("views::tasks", steps, three_tasks(), "tasks", tasks::tasks).0
}

#[test]
fn tasks_are_added_checked_moved_and_removed_in_place() {
    let state = run_tasks(&[
        Step::ClickText("new task"),
        Step::Type("delta"),
        Step::ClickText("Add task"),
        Step::ClickText("done 1"),
        Step::ClickText("up 2"),
        Step::ClickText("down 0"),
        Step::ClickText("remove 3"),
    ]);
    let titles: Vec<&str> = state.tasks.iter().map(|t| t.title.as_str()).collect();
    // Added "delta"; "gamma" up over "beta"; "alpha" down below "gamma"; "delta" removed.
    assert_eq!(titles, ["gamma", "alpha", "beta"]);
    assert!(state.tasks[2].done, "{state:?}");
    assert_eq!((state.stats.added, state.stats.removed), (1, 1));
    assert_eq!(state.draft, "");
}

#[test]
fn the_selected_task_is_edited_through_a_helper() {
    let state = run_tasks(&[
        Step::ClickText("beta"),
        Step::ClickText("Raise"),
        Step::ClickText("Raise"),
        Step::ClickText("notes"),
        Step::Type("call back"),
    ]);
    assert_eq!(state.selected, Some(1));
    assert_eq!(state.tasks[1].priority, 4);
    assert_eq!(state.tasks[1].notes, "call back");
}

#[test]
fn the_settings_window_opens_edits_and_hides_done_tasks() {
    let state = run_tasks(&[
        Step::ClickText("done 0"),
        Step::ClickText("Settings"),
        Step::Idle,
        Step::ClickText("Show done tasks"),
        Step::Idle,
    ]);
    assert!(state.settings_open);
    assert!(!state.settings.show_done);
    assert!(state.tasks[0].done);
}
