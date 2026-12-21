//! Panels, a menu bar, an area, a modal and a popup, and the color editors.

use egui::{Area, CentralPanel, Color32, MenuBar, Modal, Panel, Popup, pos2};

/// What the panels view edits.
#[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
pub struct Panels {
    /// The left panel is expanded.
    pub side_open: bool,
    /// The modal is shown.
    pub modal: bool,
    /// Menu clicks.
    pub quits: i64,
    /// Text of the code editor.
    pub code: String,
}

/// Panels around a central panel; returns what the modal's closure returned, if it was shown.
#[hot_ui::hot_ui]
pub fn panels(ui: &mut egui::Ui, state: &mut Panels) -> i64 {
    Panel::top("top").show(ui, |ui| {
        MenuBar::new().ui(ui, |ui| {
            ui.menu_button("File", |ui| {
                if ui.button("Quit").clicked() {
                    state.quits += 1;
                    ui.close();
                }
            });
        });
    });
    Panel::left("left")
        .resizable(false)
        .default_size(140.0)
        .show_collapsible(ui, &mut state.side_open, |ui| {
            ui.label("Side panel");
        });
    let mut from_modal = 0;
    CentralPanel::default().show(ui, |ui| {
        ui.heading("Center");
        if ui.button("Open modal").clicked() {
            state.modal = true;
        }
        let popup_button = ui.button("Popup");
        Popup::menu(&popup_button).show(|ui| {
            ui.label("In the popup");
        });
        ui.code_editor(&mut state.code);
        Area::new(ui.make_persistent_id("corner"))
            .fixed_pos(pos2(600.0, 500.0))
            .show(ui.ctx(), |ui| {
                ui.label("An area");
            });
        if state.modal {
            let r = Modal::new(ui.make_persistent_id("modal")).show(ui.ctx(), |ui| {
                ui.label("A modal");
                if ui.button("Close modal").clicked() {
                    state.modal = false;
                }
                7
            });
            from_modal = r.inner;
        }
    });
    from_modal
}

/// What the color editors edit.
#[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
pub struct Colors {
    pub srgb: [u8; 3],
    pub srgba: [u8; 4],
    pub rgba: [f32; 4],
}

/// Every color editor button.
#[hot_ui::hot_ui]
pub fn colors(ui: &mut egui::Ui, colors: &mut Colors) {
    let mut c = Color32::from_rgb(10, 200, 30);
    ui.color_edit_button_srgba(&mut c);
    ui.color_edit_button_srgb(&mut colors.srgb);
    ui.color_edit_button_srgba_unmultiplied(&mut colors.srgba);
    ui.color_edit_button_srgba_premultiplied(&mut colors.srgba);
    ui.color_edit_button_rgba_unmultiplied(&mut colors.rgba);
    ui.color_edit_button_rgba_premultiplied(&mut colors.rgba);
    ui.colored_label(c, "the color");
}
