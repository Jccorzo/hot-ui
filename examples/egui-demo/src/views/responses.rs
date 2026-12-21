//! Responses and value types.

use egui::{Color32, Sense, Vec2, pos2, vec2};

/// Reads responses and does arithmetic on egui values; returns a summary line.
#[hot_ui::hot_ui]
pub fn responses(ui: &mut egui::Ui) -> String {
    let r = ui
        .button("hover me")
        .on_hover_text("a tooltip")
        .on_hover_ui(|ui| {
            ui.label("more in the tooltip");
        });
    let l = ui.label("plain");
    let both = r.union(l.clone());
    let a = vec2(1.0, 2.0) + Vec2::splat(3.0) * 2.0;
    let p = pos2(10.0, 10.0) + a;
    let rect = egui::Rect::from_min_size(pos2(0.0, 0.0), vec2(40.0, 20.0));
    let c = Color32::from_rgb(10, 20, 30).gamma_multiply(0.5);
    let (space, resp) = ui.allocate_exact_size(vec2(30.0, 10.0), Sense::click());
    ui.label(format!(
        "{} {} {} {:.1} {:.1} {} {} {}",
        r.clicked(),
        r.hovered(),
        both.rect.width() >= l.rect.width(),
        p.x,
        rect.center().y,
        rect.contains(pos2(5.0, 5.0)),
        c == Color32::from_rgb(10, 20, 30),
        space.width() == resp.rect.width(),
    ));
    format!("{:.1} {:.1} {}", a.x, a.y, c.r())
}

/// Each bridged value type printed with `{:?}`, and with `{}` where it has `Display`; returns
/// the lines.
#[hot_ui::hot_ui]
pub fn formatted(ui: &mut egui::Ui) -> String {
    use egui::{Align, Align2, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle};
    let r = ui.button("formatted");
    let rect = egui::Rect::from_min_size(pos2(1.0, 2.0), vec2(3.0, 4.0));
    let lines = [
        format!("{:?} {}", vec2(1.5, -2.0), vec2(1.5, -2.0)),
        format!("{:?} {}", pos2(3.0, 4.25), pos2(3.0, 4.25)),
        format!("{rect:?} {rect}"),
        format!("{:?}", Color32::from_rgb(10, 20, 30)),
        format!("{:?}", Color32::RED),
        format!("{:?}", Sense::click()),
        format!("{:?}", Margin::same(4)),
        format!("{:?}", CornerRadius::same(3)),
        format!("{:?}", Stroke::new(1.0, Color32::BLUE)),
        format!("{:?}", FontId::proportional(13.0)),
        format!("{:?} {}", FontFamily::Monospace, FontFamily::Monospace),
        format!("{:?} {}", TextStyle::Heading, TextStyle::Heading),
        format!("{:?} {:?}", Align::Center, Align2::RIGHT_TOP),
        format!("{:?}", ui.make_persistent_id("formatted")),
        format!("{:?}", r.rect),
    ];
    for line in &lines {
        ui.label(line.as_str());
    }
    lines.join("\n")
}
