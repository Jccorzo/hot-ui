//! A task list as real egui code writes one: rows edited in place, added, removed and moved;
//! the selected task edited through a helper; a settings window with an open flag.

use egui::{Color32, DragValue, RichText, Slider, TextEdit, Ui};

/// One task.
#[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
pub struct Task {
    pub title: String,
    pub done: bool,
    pub priority: i64,
    pub notes: String,
}

/// How the list shows.
#[derive(Clone, Debug, PartialEq, hot_ui::HotValue)]
pub struct Settings {
    pub show_done: bool,
    pub title_size: f32,
    pub accent: [u8; 3],
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            show_done: true,
            title_size: 14.0,
            accent: [90, 170, 255],
        }
    }
}

/// Counts kept across frames.
#[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
pub struct Stats {
    pub added: i64,
    pub removed: i64,
}

/// Everything the view edits.
#[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
pub struct Tasks {
    pub tasks: Vec<Task>,
    pub draft: String,
    pub selected: Option<usize>,
    pub settings_open: bool,
    pub settings: Settings,
    pub stats: Stats,
}

/// What a row's buttons asked for, done after the loop over the rows.
enum Action {
    Select(usize),
    Up(usize),
    Down(usize),
    Remove(usize),
}

/// The task list. Returns how many tasks are done.
#[hot_ui::hot_ui]
pub fn tasks(ui: &mut Ui, state: &mut Tasks) -> usize {
    ui.horizontal(|ui| {
        ui.heading("Tasks");
        if ui.button("Settings").clicked() {
            state.settings_open = !state.settings_open;
        }
    });

    ui.horizontal(|ui| {
        ui.add(TextEdit::singleline(&mut state.draft).hint_text("new task"));
        if ui.button("Add task").clicked() && !state.draft.trim().is_empty() {
            state.tasks.push(Task {
                title: state.draft.trim().to_string(),
                ..Task::default()
            });
            state.draft.clear();
            state.stats.added += 1;
        }
    });

    let accent = Color32::from_rgb(
        state.settings.accent[0],
        state.settings.accent[1],
        state.settings.accent[2],
    );
    let count = state.tasks.len();
    let mut action = None;
    for (i, task) in state.tasks.iter_mut().enumerate() {
        if task.done && !state.settings.show_done {
            continue;
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut task.done, format!("done {i}"));
            let mut title = RichText::new(task.title.as_str()).size(state.settings.title_size);
            if state.selected == Some(i) {
                title = title.color(accent).strong();
            }
            if ui
                .selectable_label(state.selected == Some(i), title)
                .clicked()
            {
                action = Some(Action::Select(i));
            }
            ui.label(format!("p{}", task.priority));
            if i > 0 && ui.small_button(format!("up {i}")).clicked() {
                action = Some(Action::Up(i));
            }
            if i + 1 < count && ui.small_button(format!("down {i}")).clicked() {
                action = Some(Action::Down(i));
            }
            if ui.small_button(format!("remove {i}")).clicked() {
                action = Some(Action::Remove(i));
            }
        });
    }
    match action {
        Some(Action::Select(i)) => {
            state.selected = if state.selected == Some(i) {
                None
            } else {
                Some(i)
            };
        }
        Some(Action::Up(i)) => {
            state.tasks.swap(i, i - 1);
            state.selected = Some(i - 1);
        }
        Some(Action::Down(i)) => {
            state.tasks.swap(i, i + 1);
            state.selected = Some(i + 1);
        }
        Some(Action::Remove(i)) => {
            state.tasks.remove(i);
            state.stats.removed += 1;
            state.selected = None;
        }
        None => {}
    }

    ui.separator();
    if let Some(i) = state.selected {
        if i < state.tasks.len() {
            task_editor(ui, &mut state.tasks[i]);
        }
    } else {
        ui.weak("Select a task to edit it");
    }

    egui::Window::new("Task settings")
        .open(&mut state.settings_open)
        .default_pos(egui::pos2(420.0, 40.0))
        .show(ui.ctx(), |ui| {
            ui.checkbox(&mut state.settings.show_done, "Show done tasks");
            ui.add(Slider::new(&mut state.settings.title_size, 10.0..=24.0).text("Title size"));
            ui.horizontal(|ui| {
                ui.label("Accent");
                ui.color_edit_button_srgb(&mut state.settings.accent);
            });
        });

    let done = state.tasks.iter().filter(|t| t.done).count();
    ui.label(format!(
        "{done} of {} done, {} added, {} removed",
        state.tasks.len(),
        state.stats.added,
        state.stats.removed
    ));
    done
}

/// The editor of one task.
fn task_editor(ui: &mut Ui, task: &mut Task) {
    ui.label(format!("Editing {}", task.title));
    ui.text_edit_singleline(&mut task.title);
    ui.horizontal(|ui| {
        ui.label("Priority");
        ui.add(DragValue::new(&mut task.priority).range(0..=5));
        if ui.button("Raise").clicked() && task.priority < 5 {
            task.priority += 1;
        }
    });
    ui.add(
        TextEdit::multiline(&mut task.notes)
            .hint_text("notes")
            .desired_rows(2),
    );
}
