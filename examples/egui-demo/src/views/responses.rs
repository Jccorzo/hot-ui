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
