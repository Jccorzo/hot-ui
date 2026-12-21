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

/// The same widgets with each row in its own `ui.horizontal(|ui| ..)`: one closure run per row.
pub fn bench_rows(ui: &mut egui::Ui, n: usize) -> usize {
    let mut clicks = 0;
    for i in 0..n {
        let row = ui.horizontal(|ui| {
            ui.label(format!("item {i}"));
            ui.label(RichText::new("status").color(Color32::LIGHT_GREEN));
            ui.add(Button::new("open").small()).clicked()
        });
        if row.inner {
            clicks += 1;
        }
    }
    clicks
}

/// One row of the writing bench.
#[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
pub struct BenchRow {
    pub on: bool,
    pub level: i64,
    pub name: String,
    pub speed: f64,
}

/// A grid of writing widgets: per row a checkbox, a slider, a text edit and a drag value, each
/// over a field of `rows`. Returns how many rows are on.
///
/// Indexed, not `rows.iter_mut()`: the engine has no `iter_mut`, and `for row in rows` over a
/// `&mut` list does not write `row` back.
#[allow(clippy::ptr_arg, clippy::needless_range_loop)]
pub fn bench_form(ui: &mut egui::Ui, rows: &mut Vec<BenchRow>) -> usize {
    let mut on = 0;
    egui::Grid::new("bench_form").show(ui, |ui| {
        for i in 0..rows.len() {
            ui.checkbox(&mut rows[i].on, format!("row {i}"));
            ui.add(egui::Slider::new(&mut rows[i].level, 0..=10));
            ui.add(egui::TextEdit::singleline(&mut rows[i].name).desired_width(80.0));
            ui.add(egui::DragValue::new(&mut rows[i].speed).speed(0.1));
            ui.end_row();
            if rows[i].on {
                on += 1;
            }
        }
    });
    on
}
