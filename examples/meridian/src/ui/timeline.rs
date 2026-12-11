//! Bottom orbital pass timeline strip (`#[hot_ui::hot_ui]`): play/pause orbit control,
//! satellite pass window track with live playhead marker, and camera angle telemetry.

use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, Role, TestSupportExt as _, Window, div, prelude::*, px, relative,
};

use crate::hot_bridge::UiCallback;
use crate::icons::MeridianIcon;
use crate::model::{TimelineAction, TimelineProps};
use crate::theme;

#[hot_ui::hot_ui]
pub fn render_timeline(
    props: &TimelineProps,
    on_action: UiCallback<TimelineAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let play_cb = on_action.clone();
    let reset_cb = on_action.clone();

    let play_icon = if props.playing {
        MeridianIcon::Pause
    } else {
        MeridianIcon::Play
    };

    // Build satellite pass window bars on a shared normalized track
    let mut pass_track = div()
        .relative()
        .w_full()
        .h(px(28.))
        .rounded(px(6.))
        .bg(t.input_bg)
        .border_1()
        .border_color(t.border)
        .overflow_hidden();

    for (ix, sat) in props.satellites.iter().enumerate() {
        let bar_col = match sat.band {
            1 => t.nominal,
            2 => t.caution,
            _ => t.orbit_arc,
        };
        let span = sat.pass_end - sat.pass_start;
        let width_frac = if span < 0.08 { 0.08 } else { span };
        let top_px = 4.0 + (ix as f32) * 7.5;
        pass_track = pass_track.child(
            h_flex()
                .absolute()
                .left(relative(sat.pass_start))
                .top(px(top_px))
                .w(relative(width_frac))
                .h(px(5.))
                .rounded_full()
                .bg(if sat.in_pass {
                    bar_col
                } else {
                    bar_col.opacity(0.48)
                }),
        );
    }

    // Live vertical playhead cursor
    pass_track = pass_track.child(
        div()
            .absolute()
            .top(px(0.))
            .bottom(px(0.))
            .left(relative(props.progress))
            .w(px(2.))
            .bg(t.accent_bright),
    );

    // Compact satellite legend pills
    let mut sat_pills = h_flex().items_center().gap_2();
    for sat in &props.satellites {
        let col = match sat.band {
            1 => t.nominal,
            2 => t.caution,
            _ => t.orbit_arc,
        };
        sat_pills = sat_pills.child(
            h_flex()
                .items_center()
                .gap_1()
                .child(div().size(px(6.)).rounded_full().bg(col))
                .child(
                    div()
                        .font_family(mono_font.clone())
                        .text_size(px(10.))
                        .font_weight(if sat.in_pass {
                            FontWeight::BOLD
                        } else {
                            FontWeight::NORMAL
                        })
                        .text_color(if sat.in_pass { t.text } else { t.text_dim })
                        .child(sat.id.clone()),
                ),
        );
    }

    h_flex()
        .id("meridian-timeline")
        .test_support()
        .role(Role::Toolbar)
        .aria_label("Orbital Pass Timeline")
        .w_full()
        .h(px(48.))
        .flex_none()
        .px_3()
        .gap_3()
        .items_center()
        .bg(t.topbar)
        .border_t_1()
        .border_color(t.border)
        .font_family(ui_font)
        // Left: Orbit Play/Pause + Reset Cam
        .child(
            h_flex()
                .items_center()
                .gap_1p5()
                .child(
                    h_flex()
                        .id("timeline-play-toggle")
                        .test_support()
                        .role(Role::Button)
                        .aria_label(if props.playing {
                            "Pause orbital motion"
                        } else {
                            "Resume orbital motion"
                        })
                        .px_2p5()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .rounded(t.radius_control)
                        .cursor_pointer()
                        .bg(if props.playing {
                            t.accent_wash
                        } else {
                            t.card_elevated
                        })
                        .border_1()
                        .border_color(if props.playing {
                            t.accent_border
                        } else {
                            t.border
                        })
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            play_cb.emit(TimelineAction::TogglePlay, window, cx);
                        })
                        .child(play_icon.icon().xsmall().text_color(if props.playing {
                            t.accent_bright
                        } else {
                            t.text
                        }))
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(if props.playing {
                                    t.accent_bright
                                } else {
                                    t.text
                                })
                                .child(if props.playing { "ORBIT" } else { "PAUSED" }),
                        ),
                )
                .child(
                    h_flex()
                        .id("timeline-reset-cam")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Reset 3D camera")
                        .px_2()
                        .py_1()
                        .gap_1()
                        .items_center()
                        .rounded(t.radius_control)
                        .cursor_pointer()
                        .bg(t.card)
                        .border_1()
                        .border_color(t.border_subtle)
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            reset_cb.emit(TimelineAction::ResetCamera, window, cx);
                        })
                        .child(MeridianIcon::Reset.icon().xsmall().text_color(t.text_dim)),
                ),
        )
        // Center: Orbital Pass Track
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(pass_track),
        )
        // Right: Satellite pass legend + Camera orientation
        .child(
            h_flex()
                .flex_none()
                .items_center()
                .gap_3()
                .child(sat_pills)
                .child(div().w(px(1.)).h(px(16.)).bg(t.border))
                .child(
                    div()
                        .font_family(mono_font)
                        .text_size(px(10.5))
                        .text_color(t.text_secondary)
                        .child(format!(
                            "YAW {:03}° · PITCH {:02}°",
                            props.yaw_deg, props.pitch_deg
                        )),
                ),
        )
        .into_any_element()
}
