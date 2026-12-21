//! Helpers that take the `ui`, sizes, ids, layouts and contexts.

use egui::{Align, CollapsingHeader, Direction, Layout, ScrollArea, Separator, Ui};

/// A titled section whose body is a closure (a helper taking `impl FnOnce(&mut Ui)`).
fn section(ui: &mut Ui, title: &str, add_body: impl FnOnce(&mut Ui)) {
    ui.strong(title);
    ui.indent(title, |ui| add_body(ui));
}

/// A row of a key and a value.
fn row(ui: &mut Ui, key: &str, value: f32) {
    ui.horizontal(|ui: &mut Ui| {
        ui.label(key);
        ui.monospace(format!("{value:.2}"));
    });
}

/// Helpers, sizes, ids, layouts, the context and the visuals.
#[hot_ui::hot_ui]
pub fn misc(ui: &mut Ui, names: Vec<String>) {
    section(ui, "sizes", |ui| {
        ui.set_max_width(300.0);
        row(ui, "available", ui.available_width());
        row(ui, "height", ui.available_height());
        let min = ui.min_rect();
        row(ui, "min width", min.width());
        row(ui, "ppp", ui.pixels_per_point());
    });
    section(ui, "names", |ui| {
        for (i, name) in names.iter().enumerate() {
            ui.push_id(name, |ui| {
                let id = ui.make_persistent_id("k");
                ui.label(format!("{i}: {name} {}", id == ui.make_persistent_id("k")));
            });
        }
    });
    ui.horizontal(|ui| {
        ui.label("a");
        ui.add(Separator::default().vertical());
        ui.label("b");
    });
    ui.with_layout(Layout::centered_and_justified(Direction::TopDown), |ui| {
        ui.set_height(30.0);
        ui.label("centered and justified");
    });
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        ui.set_height(40.0);
        ui.label("bottom up");
    });
    CollapsingHeader::new("unindented")
        .default_open(true)
        .show_unindented(ui, |ui| {
            ui.label("flush");
        });
    ScrollArea::both()
        .auto_shrink([false, true])
        .max_height(50.0)
        .show(ui, |ui| {
            ui.set_width(1000.0);
            ui.label("wide content");
        });
    let ctx = ui.ctx().clone();
    let dark = ui.visuals().dark_mode;
    ui.label(format!("dark {} ppp {}", dark, ctx.pixels_per_point()));
    let r = ui.menu_button("menu", |ui| {
        ui.label("item");
    });
    ui.label(format!("menu open: {}", r.inner.is_some()));
    ui.centered_and_justified(|ui| {
        ui.label("end");
    });
}
