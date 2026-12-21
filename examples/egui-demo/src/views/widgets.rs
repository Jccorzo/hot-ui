//! Widgets built as values and added with `ui.add(..)` and friends.

use egui::{Button, Hyperlink, Label, Link, ProgressBar, Separator, Spinner, Widget};

/// Every recorded widget the bridge knows, added every way.
#[hot_ui::hot_ui]
pub fn widgets(ui: &mut egui::Ui, progress: f32) {
    ui.add(Label::new("a label widget").wrap());
    ui.add(Label::new("truncated label that is long enough to be cut off somewhere").truncate());
    ui.add(Separator::default().spacing(12.0));
    ui.add(
        ProgressBar::new(progress)
            .show_percentage()
            .desired_width(160.0),
    );
    ui.add(ProgressBar::new(progress).text("loading"));
    ui.add(Spinner::new().size(24.0));
    ui.add(Hyperlink::from_label_and_url(
        "docs",
        "https://docs.rs/egui",
    ));
    ui.add(Hyperlink::new("https://github.com/emilk/egui").open_in_new_tab(true));
    let _ = ui.add(Link::new("a link widget"));
    let _ = ui.add_sized([140.0, 40.0], Button::new("sized"));
    let _ = ui.add_enabled(false, Button::new("disabled"));
    let _ = ui.add_visible(false, Button::new("invisible"));
    let _ = ui.add_visible(true, Button::new("visible"));
    let _ = Button::new("via .ui(ui)").ui(ui);
    let _ = egui::RadioButton::new(true, "radio widget").ui(ui);
}
