//! Buttons, selectable labels and radio buttons.

use egui::{Button, Color32, RichText};

/// A row of buttons; `selected` picks which radio is on. Returns whether any was clicked.
#[hot_ui::hot_ui]
pub fn buttons(ui: &mut egui::Ui, selected: usize) -> bool {
    let mut clicked = false;
    if ui.button("Plain").clicked() {
        clicked = true;
    }
    if ui.small_button("small").clicked() {
        clicked = true;
    }
    if ui
        .button(RichText::new("Rich").color(Color32::YELLOW))
        .clicked()
    {
        clicked = true;
    }
    let names = ["one", "two", "three"];
    for (i, name) in names.iter().enumerate() {
        if ui.radio(i == selected, *name).clicked() {
            clicked = true;
        }
    }
    for (i, name) in names.iter().enumerate() {
        if ui.selectable_label(i == selected, *name).clicked() {
            clicked = true;
        }
    }
    let fancy = Button::new("Fancy")
        .fill(Color32::from_rgb(30, 60, 90))
        .stroke(egui::Stroke::new(2.0, Color32::WHITE))
        .corner_radius(6)
        .min_size(egui::vec2(120.0, 30.0));
    if ui.add(fancy).clicked() {
        clicked = true;
    }
    if ui
        .add(Button::selectable(selected == 1, "selectable button"))
        .clicked()
    {
        clicked = true;
    }
    if ui
        .add(Button::new("frameless").frame(false).small())
        .clicked()
    {
        clicked = true;
    }
    clicked
}

/// A counter's view: shows `count` and an increment button; returns whether it was clicked.
#[hot_ui::hot_ui]
pub fn counter(ui: &mut egui::Ui, count: i64) -> bool {
    ui.label(format!("Count: {count}"));
    ui.button("Increment").clicked()
}

/// A button titled `title`; returns its response.
#[hot_ui::hot_ui]
pub fn titled_button(ui: &mut egui::Ui, title: &str) -> egui::Response {
    ui.button(format!("[{title}]"))
}

/// A button when `on`.
#[hot_ui::hot_ui]
pub fn maybe_button(ui: &mut egui::Ui, on: bool) -> Option<egui::Response> {
    if on { Some(ui.button("maybe")) } else { None }
}

/// The counter and a titled button, each a `#[hot_ui]` view of its own.
#[hot_ui::hot_ui]
pub fn toolbar(ui: &mut egui::Ui) -> bool {
    let a = counter(ui, 7);
    let b = titled_button(ui, "tool").clicked();
    a || b
}

/// A counter kept by key between frames (`hot_state`), so it survives a reload.
#[hot_ui::hot_ui]
pub fn kept_counter(ui: &mut egui::Ui) -> i64 {
    let mut count: i64 = crate::hot_egui::hot_state(ui, "count", 0);
    if ui.button("Add one").clicked() {
        count += 1;
        crate::hot_egui::set_hot_state(ui, "count", count);
    }
    ui.label(format!("Kept: {count}"));
    count
}
