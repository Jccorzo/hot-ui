//! Text: labels, headings, rich text and links.

use egui::{Color32, RichText, TextStyle};

/// Every way to show text.
#[hot_ui::hot_ui]
pub fn text(ui: &mut egui::Ui) {
    ui.heading("Text");
    ui.label("A plain label");
    ui.label(format!("{} + {} = {}", 2, 3, 2 + 3));
    ui.strong("strong");
    ui.weak("weak");
    ui.small("small");
    ui.monospace("monospace");
    ui.code("let x = 1;");
    ui.colored_label(Color32::from_rgb(200, 80, 40), "colored");
    ui.colored_label(Color32::GOLD, RichText::new("gold and italic").italics());
    ui.label(
        RichText::new("rich")
            .color(Color32::LIGHT_BLUE)
            .strong()
            .size(18.0),
    );
    ui.label(
        RichText::new("underlined")
            .underline()
            .background_color(Color32::DARK_GRAY),
    );
    ui.label(RichText::new("struck").strikethrough().weak());
    ui.label(RichText::new("raised").small_raised());
    ui.label(RichText::new("styled").text_style(TextStyle::Monospace));
    ui.label(RichText::new("sized font").font(egui::FontId::proportional(20.0)));
    ui.heading(RichText::new("colored heading").color(Color32::from_gray(120)));
    ui.hyperlink("https://example.com");
    ui.hyperlink_to("a link to", "https://example.com/to");
    let _ = ui.link("a link button");
}
