//! Layout: rows, columns, groups, indents, ids and spacing.

use egui::{Align, Layout};

/// Nested layouts with labels in each.
#[hot_ui::hot_ui]
pub fn layout(ui: &mut egui::Ui, items: usize) {
    ui.horizontal(|ui| {
        ui.label("left");
        ui.label("right");
    });
    ui.horizontal_wrapped(|ui| {
        for i in 0..items {
            ui.label(format!("word{i}"));
        }
    });
    ui.horizontal_centered(|ui| {
        ui.label("centered row");
    });
    ui.horizontal_top(|ui| {
        ui.heading("top");
        ui.small("aligned");
    });
    ui.vertical(|ui| {
        ui.label("a");
        ui.label("b");
    });
    ui.vertical_centered(|ui| {
        ui.label("vertically centered");
    });
    ui.vertical_centered_justified(|ui| {
        let _ = ui.button("justified");
    });
    ui.add_space(12.0);
    ui.separator();
    ui.group(|ui| {
        ui.label("in a group");
        ui.indent("indent", |ui| {
            ui.label("indented");
        });
    });
    ui.scope(|ui| {
        ui.set_min_width(200.0);
        ui.label("scoped");
    });
    for i in 0..items {
        ui.push_id(i, |ui| {
            ui.collapsing(format!("section {i}"), |ui| {
                ui.label("body");
            });
        });
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label("from the right");
        ui.label("second");
    });
    ui.with_layout(
        Layout::top_down(Align::Max).with_cross_justify(true),
        |ui| {
            ui.label("top-down, right aligned");
        },
    );
    ui.add_enabled_ui(false, |ui| {
        let _ = ui.button("disabled");
        ui.label(format!("enabled: {}", ui.is_enabled()));
    });
    ui.label(format!("width {:.1}", ui.available_width()));
    let size = ui.available_size();
    ui.label(format!("size {:.1} x {:.1}", size.x, size.y));
    ui.spinner();
}

/// Whether two labels inside `horizontal` sit side by side (the guest's inner `ui` is the
/// child `Ui`).
#[hot_ui::hot_ui]
pub fn row_is_horizontal(ui: &mut egui::Ui) -> bool {
    let r = ui.horizontal(|ui| {
        let a = ui.label("a");
        let b = ui.label("b");
        a.rect.min.y == b.rect.min.y && b.rect.min.x > a.rect.max.x
    });
    r.inner
}

/// Counts the rows it adds from inside their closures: the closures change `n` of this
/// function.
#[hot_ui::hot_ui]
pub fn counted_rows(ui: &mut egui::Ui) -> i64 {
    let mut n = 0;
    for i in 0..3 {
        ui.horizontal(|ui| {
            n += 1;
            ui.label(format!("row {i}"));
        });
    }
    ui.group(|ui| {
        ui.vertical(|ui| {
            n += 10;
            ui.label("nested");
        });
    });
    n
}
