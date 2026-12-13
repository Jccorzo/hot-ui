//! Workspace 5 — **Calibration & Settings** (`#[hot_ui::hot_ui]`): ground-station antenna &
//! RF calibration inputs (`UiSlots`), 8 live `gpui-kit` `Checkbox` subsystem switches (`UiSlots`),
//! Theme Studio preset cards, live `hot-theme.json` preview, and runtime diagnostics.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, Role, TestSupportExt as _, Window, div, prelude::*, px,
};

use crate::hot_bridge::{UiCallback, UiSlots};
use crate::icons::MeridianIcon;
use crate::model::{SettingsAction, SettingsProps};
use crate::theme::{self, ThemePreset};

#[hot_ui::hot_ui]
pub fn render_settings_view(
    props: &SettingsProps,
    slots: &mut UiSlots,
    on_action: UiCallback<SettingsAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let apply_cb = on_action.clone();
    let export_cb = on_action.clone();
    let reset_cb = on_action.clone();

    let th_obs = on_action.clone();
    let th_sol = on_action.clone();
    let th_ala = on_action.clone();

    let is_obs = props.active_theme == ThemePreset::Obsidian;
    let is_sol = props.active_theme == ThemePreset::Solaris;
    let is_ala = props.active_theme == ThemePreset::Alabaster;

    let input_specs = [
        ("lat_input", "GROUND STATION LATITUDE", "WGS-84 / Areocentric deg"),
        ("lon_input", "GROUND STATION LONGITUDE", "East / West meridian deg"),
        ("gain_input", "DISH APERTURE GAIN (dBi)", "Parabolic reflector Ka/X"),
        ("freq_input", "NOMINAL CARRIER (GHz)", "Primary downlink lock"),
        ("rate_input", "TELEMETRY SAMPLE RATE (Hz)", "Frame ingest cadence"),
        ("endpoint_input", "DSN TELEMETRY ENDPOINT", "Encrypted stream URI"),
    ];

    let mut input_grid = v_flex().gap_2p5();
    for row_ix in 0..3usize {
        let left = input_specs[row_ix * 2];
        let right = input_specs[row_ix * 2 + 1];
        input_grid = input_grid.child(
            h_flex()
                .gap_3()
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_secondary)
                                        .child(left.1),
                                )
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .text_color(t.text_dim)
                                        .child(left.2),
                                ),
                        )
                        .child(
                            div()
                                .px_2()
                                .py(px(4.))
                                .rounded(t.radius_control)
                                .bg(t.input_bg)
                                .border_1()
                                .border_color(t.border)
                                .when_some(slots.try_take(left.0), |d, el| d.child(el)),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .gap_1()
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text_secondary)
                                        .child(right.1),
                                )
                                .child(
                                    div()
                                        .text_size(px(9.5))
                                        .text_color(t.text_dim)
                                        .child(right.2),
                                ),
                        )
                        .child(
                            div()
                                .px_2()
                                .py(px(4.))
                                .rounded(t.radius_control)
                                .bg(t.input_bg)
                                .border_1()
                                .border_color(t.border)
                                .when_some(slots.try_take(right.0), |d, el| d.child(el)),
                        ),
                ),
        );
    }

    let toggle_specs = [
        ("chk_0", "Auto-Track Antenna Servo", "Continuously steer parabolic dish along active ephemeris"),
        ("chk_1", "Doppler Frequency Compensation", "Apply real-time range-rate carrier offset correction"),
        ("chk_2", "Thermal Envelope Safeguard", "Auto-open radiator louvers when beacon chassis exceeds 42°C"),
        ("chk_3", "Redundant Orbital Relay Failover", "Switch to secondary satellite when link margin drops below 4 dB"),
        ("chk_4", "Auto-Archive Telemetry Frames", "Persist 60 Hz frame telemetry to local mission recorder"),
        ("chk_5", "hot-ui Last-Known-Good Safe Mode", "Retain last valid UI tree on mid-save syntax diagnostics"),
        ("chk_6", "AES-256-GCM Uplink Encryption", "Sign and encrypt all Flight-Ops maneuver commands"),
        ("chk_7", "High-Contrast 3D HUD Reticle", "Boost targeting bracket and contour contrast in daylight"),
    ];

    let mut toggle_grid = v_flex().gap_2();
    for row_ix in 0..4usize {
        let left = toggle_specs[row_ix * 2];
        let right = toggle_specs[row_ix * 2 + 1];
        toggle_grid = toggle_grid.child(
            h_flex()
                .gap_2p5()
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .p_2p5()
                        .gap_2p5()
                        .items_start()
                        .rounded(t.radius_control)
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border_subtle)
                        .when_some(slots.try_take(left.0), |d, el| d.child(el))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(t.text).child(left.1))
                                .child(div().text_size(px(10.5)).text_color(t.text_dim).child(left.2)),
                        ),
                )
                .child(
                    h_flex()
                        .flex_1()
                        .min_w_0()
                        .p_2p5()
                        .gap_2p5()
                        .items_start()
                        .rounded(t.radius_control)
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border_subtle)
                        .when_some(slots.try_take(right.0), |d, el| d.child(el))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .gap(px(2.))
                                .child(div().text_xs().font_weight(FontWeight::SEMIBOLD).text_color(t.text).child(right.1))
                                .child(div().text_size(px(10.5)).text_color(t.text_dim).child(right.2)),
                        ),
                ),
        );
    }

    h_flex()
        .id("meridian-settings-view")
        .test_support()
        .role(Role::Region)
        .aria_label("Station Calibration and Settings Workspace")
        .size_full()
        .bg(t.canvas)
        .font_family(ui_font)
        // Left Main Calibration & Subsystem Form (scrollable)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scrollbar()
                .child(
                    v_flex()
                        .w_full()
                        .p_4()
                        .gap_4()
                        // Header + Action Buttons
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    v_flex()
                                        .gap(px(2.))
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_2()
                                                .child(MeridianIcon::Settings.icon().small().text_color(t.accent))
                                                .child(
                                                    div()
                                                        .text_size(px(16.))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(t.text)
                                                        .child("Ground Station Calibration & Subsystems"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(t.text_dim)
                                                .child(props.last_saved_note.clone()),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .id("settings-reset-btn")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Reset station settings to defaults")
                                                .px_3()
                                                .py_1p5()
                                                .rounded(t.radius_control)
                                                .cursor_pointer()
                                                .bg(t.card)
                                                .border_1()
                                                .border_color(t.border)
                                                .font_family(mono_font.clone())
                                                .text_size(px(10.5))
                                                .text_color(t.text_secondary)
                                                .hover(move |s| s.bg(t.card_hover))
                                                .on_click(move |_, window, cx| {
                                                    reset_cb.emit(
                                                        SettingsAction::ResetDefaults,
                                                        window,
                                                        cx,
                                                    );
                                                })
                                                .child("RESET DEFAULTS"),
                                        )
                                        .child(
                                            div()
                                                .id("settings-apply-btn")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Apply calibration parameters")
                                                .px_3()
                                                .py_1p5()
                                                .rounded(t.radius_control)
                                                .cursor_pointer()
                                                .bg(t.accent_wash)
                                                .border_1()
                                                .border_color(t.accent_border)
                                                .font_family(mono_font.clone())
                                                .text_size(px(10.5))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(t.accent_bright)
                                                .hover(move |s| s.bg(t.card_hover))
                                                .on_click(move |_, window, cx| {
                                                    apply_cb.emit(
                                                        SettingsAction::ApplyCalibration,
                                                        window,
                                                        cx,
                                                    );
                                                })
                                                .child("APPLY CALIBRATION"),
                                        ),
                                ),
                        )
                        // Antenna & RF Inputs Card
                        .child(
                            v_flex()
                                .p_3()
                                .gap_3()
                                .rounded(t.radius_card)
                                .bg(t.panel)
                                .border_1()
                                .border_color(t.border)
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.accent)
                                        .child("ANTENNA & TELEMETRY LINK PARAMETERS"),
                                )
                                .child(input_grid),
                        )
                        // 8 Subsystem Checkboxes Card
                        .child(
                            v_flex()
                                .p_3()
                                .gap_3()
                                .rounded(t.radius_card)
                                .bg(t.panel)
                                .border_1()
                                .border_color(t.border)
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.accent)
                                        .child("AUTONOMOUS SUBSYSTEM INTERLOCKS (8)"),
                                )
                                .child(toggle_grid),
                        )
                        // Theme Studio Presets
                        .child(
                            v_flex()
                                .p_3()
                                .gap_2p5()
                                .rounded(t.radius_card)
                                .bg(t.panel)
                                .border_1()
                                .border_color(t.border)
                                .child(
                                    h_flex()
                                        .items_center()
                                        .justify_between()
                                        .child(
                                            h_flex()
                                                .items_center()
                                                .gap_1p5()
                                                .child(MeridianIcon::Palette.icon().xsmall().text_color(t.accent))
                                                .child(
                                                    div()
                                                        .font_family(mono_font.clone())
                                                        .text_size(px(10.))
                                                        .font_weight(FontWeight::BOLD)
                                                        .text_color(t.accent)
                                                        .child("THEME STUDIO · LIVE hot-theme.json"),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .id("settings-export-theme-btn")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Write active theme to hot-theme.json")
                                                .px_2p5()
                                                .py(px(4.))
                                                .rounded(px(5.))
                                                .cursor_pointer()
                                                .bg(t.card_elevated)
                                                .border_1()
                                                .border_color(t.border)
                                                .font_family(mono_font.clone())
                                                .text_size(px(9.5))
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(t.text)
                                                .on_click(move |_, window, cx| {
                                                    export_cb.emit(
                                                        SettingsAction::ExportThemeJson,
                                                        window,
                                                        cx,
                                                    );
                                                })
                                                .child("WRITE hot-theme.json"),
                                        ),
                                )
                                .child(
                                    h_flex()
                                        .gap_2p5()
                                        .child(
                                            v_flex()
                                                .id("settings-theme-obsidian")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Activate Obsidian Cyan theme")
                                                .flex_1()
                                                .p_3()
                                                .gap_1()
                                                .rounded(t.radius_control)
                                                .cursor_pointer()
                                                .bg(if is_obs { t.accent_wash } else { t.card })
                                                .border_1()
                                                .border_color(if is_obs { t.accent } else { t.border_subtle })
                                                .on_click(move |_, window, cx| {
                                                    th_obs.emit(
                                                        SettingsAction::SelectTheme(ThemePreset::Obsidian),
                                                        window,
                                                        cx,
                                                    );
                                                })
                                                .child(div().font_family(mono_font.clone()).text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(t.text).child("Obsidian Cyan"))
                                                .child(div().text_xs().text_color(t.text_dim).child("Deep orbital aerospace dark · #22D3EE")),
                                        )
                                        .child(
                                            v_flex()
                                                .id("settings-theme-solaris")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Activate Solaris Amber theme")
                                                .flex_1()
                                                .p_3()
                                                .gap_1()
                                                .rounded(t.radius_control)
                                                .cursor_pointer()
                                                .bg(if is_sol { t.accent_wash } else { t.card })
                                                .border_1()
                                                .border_color(if is_sol { t.accent } else { t.border_subtle })
                                                .on_click(move |_, window, cx| {
                                                    th_sol.emit(
                                                        SettingsAction::SelectTheme(ThemePreset::Solaris),
                                                        window,
                                                        cx,
                                                    );
                                                })
                                                .child(div().font_family(mono_font.clone()).text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(t.text).child("Solaris Amber"))
                                                .child(div().text_xs().text_color(t.text_dim).child("Tactical warm carbon gold · #F59E0B")),
                                        )
                                        .child(
                                            v_flex()
                                                .id("settings-theme-alabaster")
                                                .test_support()
                                                .role(Role::Button)
                                                .aria_label("Activate Alabaster Lab theme")
                                                .flex_1()
                                                .p_3()
                                                .gap_1()
                                                .rounded(t.radius_control)
                                                .cursor_pointer()
                                                .bg(if is_ala { t.accent_wash } else { t.card })
                                                .border_1()
                                                .border_color(if is_ala { t.accent } else { t.border_subtle })
                                                .on_click(move |_, window, cx| {
                                                    th_ala.emit(
                                                        SettingsAction::SelectTheme(ThemePreset::Alabaster),
                                                        window,
                                                        cx,
                                                    );
                                                })
                                                .child(div().font_family(mono_font.clone()).text_size(px(11.5)).font_weight(FontWeight::BOLD).text_color(t.text).child("Alabaster Lab"))
                                                .child(div().text_xs().text_color(t.text_dim).child("Daylight clean laboratory · #0284C7")),
                                        ),
                                ),
                        )
                        // Kit widget control deck (a live child slot)
                        .when_some(slots.try_take("control_deck"), |el, deck| el.child(deck)),
                ),
        )
        // Right Column: Live `hot-theme.json` Token Inspector & Engine Diagnostics
        .child(
            v_flex()
                .w(px(368.))
                .h_full()
                .flex_none()
                .bg(t.panel)
                .border_l_1()
                .border_color(t.border)
                .p_3()
                .gap_3()
                .child(
                    v_flex()
                        .p_3()
                        .gap_1p5()
                        .rounded(t.radius_card)
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border_subtle)
                        .child(
                            h_flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.accent)
                                        .child("RUNTIME ENGINE"),
                                )
                                .child(
                                    div()
                                        .px_1p5()
                                        .py(px(1.))
                                        .rounded(px(4.))
                                        .bg(t.nominal_wash)
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.nominal)
                                        .child("GPUI METAL"),
                                ),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .text_color(t.text_secondary)
                                .child(format!(
                                    "Active Theme: {} · hot-ui gen #{}",
                                    props.theme_name, props.hot_generation
                                )),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .text_color(t.text_dim)
                                .child(format!(
                                    "Last Reload: {} · Propagator: Kepler-NR8",
                                    props.hot_reload_ms_label
                                )),
                        ),
                )
                .child(
                    v_flex()
                        .flex_1()
                        .min_h_0()
                        .rounded(t.radius_card)
                        .bg(t.input_bg)
                        .border_1()
                        .border_color(t.border)
                        .overflow_hidden()
                        .child(
                            h_flex()
                                .px_3()
                                .py_2()
                                .items_center()
                                .justify_between()
                                .bg(t.topbar)
                                .border_b_1()
                                .border_color(t.border_subtle)
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(10.5))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.text)
                                        .child("hot-theme.json (LIVE)"),
                                )
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(9.5))
                                        .text_color(t.nominal)
                                        .child("WATCHED"),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_h_0()
                                .w_full()
                                .overflow_y_scrollbar()
                                .child(
                                    div()
                                        .p_3()
                                        .font_family(mono_font)
                                        .text_size(px(10.5))
                                        .text_color(t.text_secondary)
                                        .child(props.theme_json_preview.clone()),
                                ),
                        ),
                ),
        )
        .into_any_element()
}
