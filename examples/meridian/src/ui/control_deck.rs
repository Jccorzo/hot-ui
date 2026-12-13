//! Settings workspace — **Uplink Control Deck** (`#[hot_ui::hot_ui]`): one panel built from
//! `gpui-kit` widgets with typed callbacks (`Switch`, `Radio`, `RadioGroup`, `Toggle`,
//! `ToggleGroup`, `ButtonGroup`, `TabBar`) and display widgets (`Badge`, `Tag`, `Kbd`,
//! `Label`, `Separator`, `Spinner`, `Skeleton`, `Progress`, `ProgressCircle`, `Avatar`), a
//! `Popover`, tooltips, a context menu, a notification and an alert dialog.
//!
//! The Sync button runs an async callback: it waits on a background timer, then bumps a
//! keyed counter (`cx.spawn(async move |cx| ..).detach()`), compiled or interpreted. The
//! Downlink button runs a window task (`window.spawn(cx, async move |cx| ..).detach()`): after
//! its timer it counts the pass in keyed state, pushes a notification into the window and
//! reports the pass, all inside `cx.update(|window, cx| ..)`. If the window closes first, the
//! task does nothing.
//!
//! Each interactive control carries a small `test_support()` marker so headless tests can
//! click it. The view also calls a plain helper function and the associated functions and
//! consts of [`DeckText`]; a hot reload interprets those along with the view.

use gpui_kit::component::avatar::Avatar;
use gpui_kit::component::badge::Badge;
use gpui_kit::component::button::{
    Button, ButtonGroup, ButtonVariants as _, Toggle, ToggleGroup, ToggleVariants as _,
};
use gpui_kit::component::kbd::Kbd;
use gpui_kit::component::label::Label;
use gpui_kit::component::menu::{ContextMenuExt as _, PopupMenuItem};
use gpui_kit::component::notification::Notification;
use gpui_kit::component::popover::Popover;
use gpui_kit::component::progress::{Progress, ProgressCircle};
use gpui_kit::component::radio::{Radio, RadioGroup};
use gpui_kit::component::separator::Separator;
use gpui_kit::component::skeleton::Skeleton;
use gpui_kit::component::spinner::Spinner;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::tab::{Tab, TabBar};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Selectable as _, Sizable as _, WindowExt as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Axis, FontWeight, Keystroke, Role, TestSupportExt as _, Window, div,
    prelude::*, px,
};

use std::time::Duration;

use crate::hot_bridge::UiCallback;
use crate::icons::MeridianIcon;
use crate::model::{ControlDeckAction, ControlDeckProps};
use crate::theme;

/// The readout next to the link-margin bars. A plain (unannotated) helper: after a hot reload
/// the interpreted deck runs it from the same file.
fn margin_readout(pct: u32) -> String {
    format!("MARGIN {pct}%")
}

/// Text the deck shows, kept in one place.
struct DeckText;

impl DeckText {
    /// The deck's heading.
    const TITLE: &'static str = "UPLINK CONTROL DECK";

    /// The status tag for the uplink's armed state.
    fn arm_state(armed: bool) -> &'static str {
        if armed { "ARMED" } else { "SAFE" }
    }
}

#[hot_ui::hot_ui]
pub fn render_control_deck(
    props: &ControlDeckProps,
    on_action: UiCallback<ControlDeckAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let mono = theme::mono_font();
    let syncs = window.use_keyed_state("deck-syncs", cx, |_, _| 0usize);
    let syncs_now = *syncs.read(cx);
    let downlinks = window.use_keyed_state("deck-downlinks", cx, |_, _| 0usize);
    let downlinks_now = *downlinks.read(cx);

    let arm_cb = on_action.clone();
    let polar_cb = on_action.clone();
    let antenna_cb = on_action.clone();
    let lock_cb = on_action.clone();
    let channels_cb = on_action.clone();
    let bands_cb = on_action.clone();
    let tab_cb = on_action.clone();
    let menu_cb = on_action.clone();
    let abort_cb = on_action.clone();
    let downlink_cb = on_action.clone();

    let margin = props.link_margin_pct as f32;
    let tab_names = ["Uplink", "Downlink", "Ranging"];
    let band_names = ["S", "X", "Ka"];
    let channel_names = ["CH1", "CH2", "CH3"];

    let tabs = tab_names
        .iter()
        .enumerate()
        .map(|(ix, name)| {
            Tab::new().child(
                div()
                    .id(("deck-tab", ix))
                    .test_support()
                    .px_1()
                    .child(name.to_string()),
            )
        })
        .collect::<Vec<_>>();

    let bands = band_names
        .iter()
        .enumerate()
        .map(|(ix, name)| {
            Button::new(("deck-band-btn", ix))
                .selected(props.bands.contains(&ix))
                .child(
                    div()
                        .id(("deck-band", ix))
                        .test_support()
                        .child(name.to_string()),
                )
        })
        .collect::<Vec<_>>();

    let channels = channel_names
        .iter()
        .enumerate()
        .map(|(ix, name)| {
            Toggle::new(("deck-channel-toggle", ix))
                .checked(ix < props.channels.len() && props.channels[ix])
                .child(
                    div()
                        .id(("deck-channel", ix))
                        .test_support()
                        .child(name.to_string()),
                )
        })
        .collect::<Vec<_>>();

    let antennas = ["DSS-14", "DSS-43", "DSS-63"]
        .iter()
        .enumerate()
        .map(|(ix, name)| {
            Radio::new(("deck-antenna-radio", ix)).child(
                div()
                    .id(("deck-antenna", ix))
                    .test_support()
                    .child(name.to_string()),
            )
        })
        .collect::<Vec<_>>();

    v_flex()
        .id("meridian-control-deck")
        .test_support()
        .role(Role::Region)
        .aria_label("Uplink control deck")
        .w_full()
        .p_3()
        .gap_3()
        .rounded(t.radius_card)
        .bg(t.card)
        .border_1()
        .border_color(t.border_subtle)
        // Header: label, badge, tags, shortcut, avatar
        .child(
            h_flex()
                .items_center()
                .justify_between()
                .child(
                    h_flex()
                        .items_center()
                        .gap_2()
                        .child(
                            Label::new(DeckText::TITLE)
                                .secondary("gpui-kit")
                                .font_family(mono.clone())
                                .text_size(px(10.5))
                                .font_weight(FontWeight::BOLD)
                                .text_color(t.accent),
                        )
                        .child(
                            Badge::new().count(props.bands.len()).child(
                                MeridianIcon::Send
                                    .icon()
                                    .small()
                                    .text_color(t.text_secondary),
                            ),
                        )
                        .child(if props.uplink_armed {
                            Tag::danger()
                                .small()
                                .child(DeckText::arm_state(props.uplink_armed))
                        } else {
                            Tag::secondary()
                                .small()
                                .child(DeckText::arm_state(props.uplink_armed))
                        })
                        .when_some(Keystroke::parse("cmd-k").ok(), |el, ks| {
                            el.child(Kbd::new(ks).outline())
                        }),
                )
                .child(
                    div()
                        .id("deck-operator")
                        .tooltip(|window, cx| {
                            Tooltip::new("Flight operator on console").build(window, cx)
                        })
                        .test_support()
                        .child(Avatar::new().name("Flight Operator").xsmall()),
                ),
        )
        .child(Separator::horizontal().color(t.border_subtle))
        // Switch + standalone Radio + Toggle
        .child(
            h_flex()
                .items_center()
                .gap_4()
                .child(
                    div().id("deck-arm").test_support().child(
                        Switch::new("deck-arm-switch")
                            .checked(props.uplink_armed)
                            .label("Arm uplink")
                            .tooltip("Arms the uplink carrier")
                            .small()
                            .on_click(move |checked, window, cx| {
                                arm_cb.emit(ControlDeckAction::ArmUplink(*checked), window, cx)
                            }),
                    ),
                )
                .child(
                    Radio::new("deck-polar-radio")
                        .checked(props.circular_polarization)
                        .on_click(move |&on, window, cx| {
                            polar_cb.emit(ControlDeckAction::SetCircular(on), window, cx)
                        })
                        .child(
                            div()
                                .id("deck-polar")
                                .test_support()
                                .child("Circular polarization"),
                        ),
                )
                .child(
                    Toggle::new("deck-lock-toggle")
                        .checked(props.carrier_lock)
                        .outline()
                        .small()
                        .on_click(move |locked, window, cx| {
                            lock_cb.emit(ControlDeckAction::LockCarrier(*locked), window, cx)
                        })
                        .child(div().id("deck-lock").test_support().child("Carrier lock")),
                ),
        )
        // RadioGroup (antenna) + ToggleGroup (channels) + ButtonGroup (bands)
        .child(
            h_flex()
                .items_center()
                .gap_4()
                .child(
                    RadioGroup::horizontal("deck-antenna-group")
                        .selected_index(Some(props.antenna_ix))
                        .children(antennas)
                        .on_click(move |ix, window, cx| {
                            antenna_cb.emit(ControlDeckAction::SelectAntenna(*ix), window, cx)
                        }),
                )
                .child(
                    ToggleGroup::new("deck-channels")
                        .outline()
                        .xsmall()
                        .children(channels)
                        .on_click(move |flags: &Vec<bool>, window, cx| {
                            channels_cb.emit(
                                ControlDeckAction::SetChannels(flags.clone()),
                                window,
                                cx,
                            )
                        }),
                )
                .child(
                    ButtonGroup::new("deck-bands")
                        .multiple(true)
                        .layout(Axis::Horizontal)
                        .outline()
                        .xsmall()
                        .children(bands)
                        .on_click(move |ixs, window, cx| {
                            bands_cb.emit(ControlDeckAction::SetBands(ixs.clone()), window, cx)
                        }),
                ),
        )
        // TabBar + link margin
        .child(
            TabBar::new("deck-tabs")
                .underline()
                .small()
                .selected_index(props.tab_ix)
                .children(tabs)
                .on_click(move |&ix, window, cx| {
                    tab_cb.emit(ControlDeckAction::SelectTab(ix), window, cx)
                }),
        )
        .child(
            h_flex()
                .items_center()
                .gap_3()
                .child(
                    Progress::new("deck-margin")
                        .value(margin)
                        .color(t.nominal)
                        .accessibility_label("Link margin")
                        .w(px(160.)),
                )
                .child(
                    ProgressCircle::new("deck-margin-ring")
                        .value(margin)
                        .color(t.accent)
                        .small(),
                )
                .child(
                    div()
                        .font_family(mono.clone())
                        .text_size(px(10.))
                        .text_color(t.text_dim)
                        .child(margin_readout(props.link_margin_pct)),
                )
                .when(props.uplink_armed && !props.carrier_lock, |el| {
                    el.child(Spinner::new().xsmall().color(t.caution))
                }),
        )
        // Popover with details, notification and alert dialog, skeleton rows while the
        // carrier is unlocked
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .child(
                    Button::new("deck-save-btn")
                        .xsmall()
                        .child(div().id("deck-save").test_support().child("Save"))
                        .on_click(move |_, window, cx| {
                            window.push_notification(
                                Notification::success("Uplink deck saved").title("Control deck"),
                                cx,
                            );
                        }),
                )
                .child(
                    Button::new("deck-sync-btn")
                        .xsmall()
                        .child(
                            div()
                                .id("deck-sync")
                                .test_support()
                                .aria_label(format!("Synced {syncs_now}"))
                                .child("Sync"),
                        )
                        .on_click(move |_, _, cx| {
                            let syncs = syncs.clone();
                            cx.spawn(async move |cx| {
                                cx.background_executor()
                                    .timer(Duration::from_millis(250))
                                    .await;
                                syncs.update(cx, |n, cx| {
                                    *n += 1;
                                    cx.notify();
                                });
                            })
                            .detach();
                        }),
                )
                .child(
                    Button::new("deck-downlink-btn")
                        .xsmall()
                        .child(
                            div()
                                .id("deck-downlink")
                                .test_support()
                                .aria_label(format!("Downlinks {downlinks_now}"))
                                .child("Downlink"),
                        )
                        .on_click(move |_, window, cx| {
                            let downlinks = downlinks.clone();
                            let report = downlink_cb.clone();
                            window
                                .spawn(cx, async move |cx| {
                                    cx.background_executor()
                                        .timer(Duration::from_millis(400))
                                        .await;
                                    let _ = cx.update(|window, cx| {
                                        let pass = downlinks.update(cx, |n, cx| {
                                            *n += 1;
                                            cx.notify();
                                            *n
                                        });
                                        window.push_notification(
                                            Notification::info(format!("Pass {pass} received"))
                                                .title("Downlink"),
                                            cx,
                                        );
                                        report.emit(
                                            ControlDeckAction::DownlinkReceived(pass),
                                            window,
                                            cx,
                                        );
                                    });
                                })
                                .detach();
                        }),
                )
                .child(
                    Button::new("deck-abort-btn")
                        .xsmall()
                        .danger()
                        .child(div().id("deck-abort").test_support().child("Abort"))
                        .on_click(move |_, window, cx| {
                            let abort = abort_cb.clone();
                            window.open_alert_dialog(cx, move |dialog, _, _| {
                                let abort = abort.clone();
                                dialog
                                    .title("Abort uplink?")
                                    .description("The carrier drops at once.")
                                    .show_cancel(true)
                                    .on_ok(move |_, window, cx| {
                                        abort.emit(ControlDeckAction::ArmUplink(false), window, cx);
                                        true
                                    })
                            });
                        }),
                )
                .child(
                    Popover::new("deck-details")
                        .trigger(
                            Button::new("deck-details-btn")
                                .xsmall()
                                .child(div().id("deck-details").test_support().child("Details")),
                        )
                        .content(move |_, _, _| {
                            v_flex()
                                .id("deck-details-body")
                                .test_support()
                                .p_2()
                                .gap_1()
                                .child(Label::new("Carrier").secondary("8.4 GHz"))
                                .child(Label::new("EIRP").secondary("72 dBW"))
                                .into_any_element()
                        }),
                )
                .child(
                    v_flex()
                        .id("deck-telemetry")
                        .test_support()
                        .flex_1()
                        .gap_1()
                        .context_menu(move |menu, _, _| {
                            let reset = menu_cb.clone();
                            menu.label("Deck").separator().item(
                                PopupMenuItem::new("Return to first tab").on_click(
                                    move |_, window, cx| {
                                        reset.emit(ControlDeckAction::SelectTab(0), window, cx)
                                    },
                                ),
                            )
                        })
                        .when(!props.carrier_lock, |el| {
                            el.child(Skeleton::new().h(px(8.)).w_full())
                                .child(Skeleton::new().secondary().h(px(8.)).w(px(120.)))
                        })
                        .when(props.carrier_lock, |el| {
                            el.child(
                                div()
                                    .font_family(mono)
                                    .text_size(px(10.))
                                    .text_color(t.nominal)
                                    .child("CARRIER LOCKED"),
                            )
                        }),
                ),
        )
        .into_any_element()
}
