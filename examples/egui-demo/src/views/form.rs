//! Widgets that write through `&mut`: a form over one state struct.

use egui::{Checkbox, ComboBox, DragValue, Slider, TextEdit};

/// How the form runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, hot_ui::HotValue)]
pub enum Mode {
    /// The default.
    #[default]
    Fast,
    /// Careful.
    Safe,
    /// Not at all.
    Off,
}

/// Everything the form edits.
#[derive(Clone, Debug, Default, PartialEq, hot_ui::HotValue)]
pub struct Form {
    pub enabled: bool,
    pub toggled: bool,
    pub deep: bool,
    pub name: String,
    pub notes: String,
    pub level: i64,
    pub speed: f64,
    pub mode: Mode,
    pub choice: usize,
    // Three fields, not an `[f32; 3]`: a `#[hot_ui]` function's `&mut` state is converted back
    // with `HotValue::from_hot`, which arrays do not have yet.
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub angle: f32,
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Fast => "fast",
        Mode::Safe => "safe",
        Mode::Off => "off",
    }
}

/// The form: every writing widget over `form`. Returns how many reported a change.
#[hot_ui::hot_ui]
pub fn form(ui: &mut egui::Ui, form: &mut Form) -> i64 {
    let mut changed = 0;
    if ui.checkbox(&mut form.enabled, "Enabled").changed() {
        changed += 1;
    }
    if ui.toggle_value(&mut form.toggled, "Toggle").changed() {
        changed += 1;
    }
    ui.horizontal(|ui| {
        ui.group(|ui| {
            if ui.add(Checkbox::new(&mut form.deep, "Deep")).changed() {
                changed += 1;
            }
        });
    });
    ui.horizontal(|ui| {
        ui.radio_value(&mut form.mode, Mode::Fast, "Fast");
        ui.radio_value(&mut form.mode, Mode::Safe, "Safe");
        ui.selectable_value(&mut form.mode, Mode::Off, "Stop");
    });
    if ui
        .add(TextEdit::singleline(&mut form.name).hint_text("your name"))
        .changed()
    {
        changed += 1;
    }
    ui.text_edit_multiline(&mut form.notes);
    let slider = Slider::new(&mut form.level, 0..=100)
        .show_value(false)
        .text("Level");
    if ui.add(slider).changed() {
        changed += 1;
    }
    ui.add(DragValue::new(&mut form.speed).speed(0.5).suffix(" m/s"));
    ComboBox::from_label("Mode")
        .selected_text(mode_name(form.mode))
        .show_ui(ui, |ui| {
            ui.selectable_value(&mut form.mode, Mode::Fast, "Fast mode");
            ui.selectable_value(&mut form.mode, Mode::Safe, "Safe mode");
            ui.selectable_value(&mut form.mode, Mode::Off, "Off mode");
        });
    let names = ["alpha", "beta", "gamma"];
    ComboBox::from_id_salt("choice").show_index(ui, &mut form.choice, 3, |i| names[i].to_string());
    let mut rgb = [form.r, form.g, form.b];
    if ui.color_edit_button_rgb(&mut rgb).changed() {
        form.r = rgb[0];
        form.g = rgb[1];
        form.b = rgb[2];
    }
    ui.drag_angle(&mut form.angle);
    ui.label(format!(
        "{} {} {} {} {}",
        form.enabled,
        form.name,
        form.level,
        mode_name(form.mode),
        names[form.choice]
    ));
    changed
}

/// A slider over a float (needs float ranges on the engine).
#[hot_ui::hot_ui]
pub fn float_slider(ui: &mut egui::Ui, value: &mut f64) {
    ui.add(
        Slider::new(value, 0.0..=1.0)
            .show_value(false)
            .text("Ratio"),
    );
}

/// A window with a close button bound to `open`; returns whether it is shown.
#[hot_ui::hot_ui]
pub fn window(ui: &mut egui::Ui, open: &mut bool) -> bool {
    let shown = egui::Window::new("Settings")
        .open(&mut *open)
        .default_pos(egui::pos2(300.0, 100.0))
        .resizable(false)
        .show(ui.ctx(), |ui| {
            ui.label("Inside the window");
        });
    shown.is_some()
}

/// A `&mut` parameter handed on bare (reborrowed implicitly by Rust).
#[hot_ui::hot_ui]
pub fn bare(ui: &mut egui::Ui, open: &mut bool) {
    ui.checkbox(open, "Bare");
}

/// A window shown on the `Context`, without a `ui`.
#[hot_ui::hot_ui]
pub fn settings_window(ctx: &egui::Context, open: &mut bool) {
    egui::Window::new("Window without ui")
        .open(&mut *open)
        .show(ctx, |ui| {
            ui.label("Shown on the context");
        });
}
