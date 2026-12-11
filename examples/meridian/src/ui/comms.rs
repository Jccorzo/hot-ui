//! Live Flight-Ops Comms & AI Mission Command panel (`#[hot_ui::hot_ui]`) with a persistent
//! `UiSlots` command composer `Input` (`"comms_input"`) so half-typed commands survive every
//! hot-reload intact.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, Role, TestSupportExt as _, Window, div, prelude::*, px,
};

use crate::hot_bridge::{UiCallback, UiSlots};
use crate::icons::MeridianIcon;
use crate::model::{CommsAction, CommsProps, CommsRole};
use crate::theme;

#[hot_ui::hot_ui]
pub fn render_comms(
    props: &CommsProps,
    slots: &mut UiSlots,
    on_action: UiCallback<CommsAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let send_cb = on_action.clone();
    let opt_cb = on_action.clone();

    let mut feed = v_flex().id("comms-feed").test_support().gap_1p5();
    for (ix, msg) in props.messages.iter().enumerate() {
        let (role_label, role_color, role_bg) = match msg.role {
            CommsRole::FlightAi => ("FLIGHT-AI", t.accent_bright, t.accent_wash),
            CommsRole::OrbitalNav => ("ORBITAL-NAV", t.nominal, t.nominal_wash),
            CommsRole::Commander => ("CMDR", t.caution, t.caution_wash),
        };
        feed = feed.child(
            v_flex()
                .id(("comms-msg", ix))
                .test_support()
                .p_2()
                .gap_1()
                .rounded(t.radius_control)
                .bg(t.card)
                .border_1()
                .border_color(t.border_subtle)
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .px_1p5()
                                .py(px(1.))
                                .rounded(px(4.))
                                .bg(role_bg)
                                .font_family(mono_font.clone())
                                .text_size(px(9.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(role_color)
                                .child(role_label),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_dim)
                                .child(msg.timestamp.clone()),
                        ),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(t.text_secondary)
                        .child(msg.body.clone()),
                ),
        );
    }

    v_flex()
        .id("meridian-comms-v1")
        .test_support()
        .role(Role::Region)
        .aria_label("Flight Operations Comms")
        .w_full()
        .h(px(286.))
        .flex_none()
        .border_t_1()
        .border_color(t.border)
        .bg(t.panel)
        .p_3()
        .gap_2()
        .font_family(ui_font)
        // Header
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(MeridianIcon::Bot.icon().xsmall().text_color(t.accent))
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.text_dim)
                                .child(format!("FLIGHT COMMS · {}", props.sector_code)),
                        ),
                )
                .child(
                    h_flex()
                        .id("comms-optimize-btn")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Auto-optimize orbital link")
                        .items_center()
                        .gap_1()
                        .px_1p5()
                        .py(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .bg(t.card_elevated)
                        .border_1()
                        .border_color(t.border)
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            opt_cb.emit(CommsAction::QuickOptimize, window, cx);
                        })
                        .child(
                            MeridianIcon::Sparkles
                                .icon()
                                .xsmall()
                                .text_color(t.accent),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .text_color(t.text_secondary)
                                .child("AUTO-TRIM"),
                        ),
                ),
        )
        // Scrollable message feed
        .child(
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .overflow_y_scrollbar()
                .child(feed),
        )
        // Persistent Command Composer Input + Send Button
        .child(
            h_flex()
                .id("comms-composer-frame")
                .test_support()
                .items_center()
                .gap_1p5()
                .p(px(4.))
                .rounded(t.radius_control)
                .bg(t.input_bg)
                .border_1()
                .border_color(if props.uplink_ready {
                    t.border_strong
                } else {
                    t.border
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .when_some(slots.try_take("comms_input"), |d, el| d.child(el)),
                )
                .child(
                    h_flex()
                        .id("comms-send-btn")
                        .test_support()
                        .role(Role::Button)
                        .aria_label("Transmit mission command")
                        .px_2p5()
                        .py(px(5.))
                        .gap_1()
                        .items_center()
                        .rounded(px(5.))
                        .cursor_pointer()
                        .bg(t.accent_wash)
                        .border_1()
                        .border_color(t.accent_border)
                        .hover(move |s| s.bg(t.card_hover))
                        .on_click(move |_, window, cx| {
                            send_cb.emit(CommsAction::SendCommand, window, cx);
                        })
                        .child(MeridianIcon::Send.icon().xsmall().text_color(t.accent_bright))
                        .child(
                            div()
                                .font_family(mono_font)
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.accent_bright)
                                .child("TX"),
                        ),
                ),
        )
        .into_any_element()
}
