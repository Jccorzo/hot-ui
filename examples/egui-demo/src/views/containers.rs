//! Containers shown with `.show(ui, |ui| ..)`.

use egui::{CollapsingHeader, Color32, Frame, Grid, Margin, ScrollArea, Stroke};

/// A frame, a scroll area, collapsing headers and a grid.
#[hot_ui::hot_ui]
pub fn containers(ui: &mut egui::Ui, rows: usize) {
    Frame::new()
        .fill(Color32::from_rgb(20, 30, 40))
        .stroke(Stroke::new(1.0, Color32::GRAY))
        .inner_margin(Margin::same(8))
        .corner_radius(4)
        .show(ui, |ui| {
            ui.label("inside a frame");
        });
    Frame::group(ui.style()).show(ui, |ui| {
        ui.label("group frame");
    });
    ScrollArea::vertical()
        .max_height(80.0)
        .id_salt("scroll")
        .show(ui, |ui| {
            for i in 0..rows {
                ui.label(format!("row {i}"));
            }
        });
    CollapsingHeader::new("open by default")
        .default_open(true)
        .show(ui, |ui| {
            ui.label("visible body");
        });
    CollapsingHeader::new("closed")
        .id_salt("closed-header")
        .show(ui, |ui| {
            ui.label("hidden body");
        });
    Grid::new("grid")
        .striped(true)
        .num_columns(3)
        .show(ui, |ui| {
            for r in 0..rows {
                ui.label(format!("r{r}"));
                ui.label(format!("{}", r * r));
                ui.monospace(format!("{:03}", r));
                ui.end_row();
            }
        });
}

/// The values containers hand back: `.inner`, `.response`, the scroll area's output.
#[hot_ui::hot_ui]
pub fn container_values(ui: &mut egui::Ui) -> f32 {
    let framed = Frame::new().inner_margin(4).show(ui, |ui| {
        ui.label("x");
        3
    });
    let scrolled = ScrollArea::horizontal().show(ui, |ui| {
        ui.label("wide");
        2
    });
    let section = ui.collapsing("values", |ui| {
        ui.label("open?");
    });
    let width = framed.response.rect.width();
    let total = framed.inner + scrolled.inner;
    let header = section.header_response.rect.height();
    width + total as f32 + header + scrolled.content_size.x
}
