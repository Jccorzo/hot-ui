//! A view of about a hundred widgets, for timing.

use egui::{Button, Color32, RichText};

/// About a hundred widgets: rows of labels and buttons in a grid, and a frame.
pub fn bench(ui: &mut egui::Ui, n: usize) -> usize {
    let mut clicks = 0;
    egui::Grid::new("bench").striped(true).show(ui, |ui| {
        for i in 0..n {
            ui.label(format!("item {i}"));
            ui.label(RichText::new("status").color(Color32::LIGHT_GREEN));
            if ui.add(Button::new("open").small()).clicked() {
                clicks += 1;
            }
            ui.end_row();
        }
    });
    ui.horizontal(|ui| {
        for i in 0..n / 4 {
            if ui.button(format!("b{i}")).clicked() {
                clicks += 1;
            }
        }
    });
    clicks
}
