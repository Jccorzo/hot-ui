//! The views in a native window, on eframe. With `--features app,hot-ui`, save a file under
//! `src/views/` while it runs: the `#[hot_ui]` views run the edited source from the next
//! frame, and the state of the app carries over.

use egui_demo::views::{
    buttons, form, layout, list, misc, panels, responses, tasks, text, widgets,
};

/// Which view the app shows.
#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Tasks,
    Form,
    List,
    Counter,
    Showcase,
    Panels,
}

struct App {
    tab: Tab,
    tasks: tasks::Tasks,
    form: form::Form,
    list: list::List,
    panels: panels::Panels,
    colors: panels::Colors,
    window_open: bool,
}

impl Default for App {
    fn default() -> Self {
        App {
            tab: Tab::Tasks,
            tasks: tasks::Tasks {
                tasks: vec![tasks::Task {
                    title: "Save a view file while the app runs".to_string(),
                    ..tasks::Task::default()
                }],
                ..tasks::Tasks::default()
            },
            form: form::Form::default(),
            list: list::List {
                items: vec!["milk".to_string(), "eggs".to_string()],
                draft: String::new(),
            },
            panels: panels::Panels::default(),
            colors: panels::Colors::default(),
            window_open: true,
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if self.tab == Tab::Panels {
            // The panels view lays out the whole window itself.
            panels::panels(ui, &mut self.panels);
            if ui.button("Back").clicked() {
                self.tab = Tab::Tasks;
            }
            return;
        }
        egui::CentralPanel::default().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.tab, Tab::Tasks, "Tasks");
                ui.selectable_value(&mut self.tab, Tab::Form, "Form");
                ui.selectable_value(&mut self.tab, Tab::List, "List");
                ui.selectable_value(&mut self.tab, Tab::Counter, "Counter");
                ui.selectable_value(&mut self.tab, Tab::Showcase, "Showcase");
                ui.selectable_value(&mut self.tab, Tab::Panels, "Panels");
            });
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| match self.tab {
                Tab::Tasks => {
                    tasks::tasks(ui, &mut self.tasks);
                }
                Tab::Form => {
                    form::form(ui, &mut self.form);
                    panels::colors(ui, &mut self.colors);
                    form::window(ui, &mut self.window_open);
                }
                Tab::List => list::list(ui, &mut self.list),
                Tab::Counter => {
                    buttons::kept_counter(ui);
                    buttons::toolbar(ui);
                }
                Tab::Showcase => {
                    text::text(ui);
                    buttons::buttons(ui, 1);
                    layout::layout(ui, 4);
                    widgets::widgets(ui, 0.4);
                    let said = responses::responses(ui);
                    ui.label(said);
                    misc::misc(ui, vec!["a".to_string(), "b".to_string()]);
                }
                Tab::Panels => {}
            });
        });
    }
}

fn main() -> eframe::Result {
    eframe::run_native(
        "hot-ui egui demo",
        eframe::NativeOptions::default(),
        Box::new(|cc| {
            #[cfg(feature = "hot-ui")]
            egui_demo::start_hot_ui_watcher(
                &cc.egui_ctx,
                hot_ui::WatchConfig::default()
                    .watch_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
            );
            #[cfg(not(feature = "hot-ui"))]
            let _ = cc;
            Ok(Box::new(App::default()))
        }),
    )
}
