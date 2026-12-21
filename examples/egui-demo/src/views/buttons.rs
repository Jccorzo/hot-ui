//! Buttons, selectable labels and radio buttons.

use egui::{Button, Color32, RichText};

/// A row of buttons; `selected` picks which radio is on. Returns whether any was clicked.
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
pub fn counter(ui: &mut egui::Ui, count: i64) -> bool {
    ui.label(format!("Count: {count}"));
    ui.button("Increment").clicked()
}
