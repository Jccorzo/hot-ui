//! Left Mission Rail (`#[hot_ui::hot_ui]`): live search `Input` slot (`"search_input"`),
//! 5 interactive 3D layer toggles, scrollable filtered beacon directory cards, and summary footer.

use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::{Sizable as _, h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, FontWeight, Role, TestSupportExt as _, Window, div, prelude::*, px,
};

use crate::hot_bridge::{UiCallback, UiSlots};
use crate::icons::MeridianIcon;
use crate::model::{BeaconStatus, SidebarAction, SidebarProps};
use crate::theme;

#[hot_ui::hot_ui]
pub fn render_sidebar(
    props: &SidebarProps,
    slots: &mut UiSlots,
    on_action: UiCallback<SidebarAction>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let _ = window;
    let t = theme::current(cx);
    let ui_font = theme::ui_font();
    let mono_font = theme::mono_font();

    let layer_items = [
        (0usize, "Mesh", props.layers.terrain_mesh),
        (1usize, "Contours", props.layers.elevation_contours),
        (2usize, "Orbits", props.layers.orbital_arcs),
        (3usize, "Beacons", props.layers.beacons),
        (4usize, "Thermal", props.layers.thermal_glow),
    ];

    let mut layer_row = h_flex().flex_wrap().gap_1p5();
    for (idx, label, active) in layer_items {
        let cb = on_action.clone();
        layer_row = layer_row.child(
            h_flex()
                .id(("layer-toggle", idx))
                .test_support()
                .role(Role::Button)
                .aria_label(format!("Toggle {label} layer"))
                .items_center()
                .gap_1()
                .px_2()
                .py(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .bg(if active { t.accent_wash } else { t.card })
                .border_1()
                .border_color(if active {
                    t.accent_border
                } else {
                    t.border_subtle
                })
                .hover(move |s| s.bg(t.card_hover))
                .on_click(move |_, window, cx| {
                    cb.emit(SidebarAction::ToggleLayer(idx), window, cx);
                })
                .child(
                    div()
                        .size(px(6.))
                        .rounded_full()
                        .bg(if active { t.accent_bright } else { t.text_dim }),
                )
                .child(
                    div()
                        .text_size(px(10.5))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if active { t.text } else { t.text_dim })
                        .child(label),
                ),
        );
    }

    let mut beacon_list = v_flex().id("beacon-list").test_support().gap_1p5();
    if props.beacons.is_empty() {
        beacon_list = beacon_list.child(
            div()
                .p_3()
                .rounded(t.radius_control)
                .bg(t.card)
                .border_1()
                .border_color(t.border_subtle)
                .text_xs()
                .text_color(t.text_dim)
                .child("No beacons match the current filter."),
        );
    } else {
        for (ix, row) in props.beacons.iter().enumerate() {
            let status_color = match row.status {
                BeaconStatus::Nominal => t.nominal,
                BeaconStatus::Degraded => t.caution,
                BeaconStatus::Alert => t.anomaly,
            };
            let sel = row.selected;
            let row_id = row.id.clone();
            let cb = on_action.clone();
            let bars = row.signal_bars;

            beacon_list = beacon_list.child(
                h_flex()
                    .id(("beacon-row", ix))
                    .test_support()
                    .role(Role::Button)
                    .aria_label(format!("Select beacon {}", row.id))
                    .w_full()
                    .p_2()
                    .gap_2()
                    .items_center()
                    .rounded(t.radius_control)
                    .cursor_pointer()
                    .bg(if sel { t.card_elevated } else { t.card })
                    .border_1()
                    .border_color(if sel {
                        t.accent_border
                    } else {
                        t.border_subtle
                    })
                    .hover(move |s| s.bg(t.card_hover))
                    .on_click(move |_, window, cx| {
                        cb.emit(SidebarAction::SelectBeacon(row_id.clone()), window, cx);
                    })
                    // Active left accent bar
                    .child(
                        div()
                            .w(px(3.))
                            .h(px(28.))
                            .rounded_full()
                            .bg(if sel { t.accent } else { status_color.opacity(0.45) }),
                    )
                    // Main label + subtitle
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .gap(px(2.))
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(div().size(px(6.)).rounded_full().bg(status_color))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_family(mono_font.clone())
                                            .text_size(px(11.))
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(if sel { t.accent_bright } else { t.text })
                                            .child(row.id.clone()),
                                    ),
                            )
                            .child(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_1()
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .text_size(px(10.5))
                                            .text_color(t.text_dim)
                                            .child(row.name.clone()),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .font_family(mono_font.clone())
                                            .text_size(px(10.))
                                            .text_color(t.text_secondary)
                                            .child(row.altitude_label.clone()),
                                    ),
                            ),
                    )
                    // Signal bars + dBm
                    .child(
                        v_flex()
                            .flex_none()
                            .items_end()
                            .gap(px(3.))
                            .child(
                                h_flex()
                                    .items_end()
                                    .gap(px(2.))
                                    .h(px(12.))
                                    .child(
                                        div()
                                            .w(px(3.))
                                            .h(px(4.))
                                            .rounded(px(1.))
                                            .bg(if bars >= 1 { status_color } else { t.border }),
                                    )
                                    .child(
                                        div()
                                            .w(px(3.))
                                            .h(px(6.))
                                            .rounded(px(1.))
                                            .bg(if bars >= 2 { status_color } else { t.border }),
                                    )
                                    .child(
                                        div()
                                            .w(px(3.))
                                            .h(px(9.))
                                            .rounded(px(1.))
                                            .bg(if bars >= 3 { status_color } else { t.border }),
                                    )
                                    .child(
                                        div()
                                            .w(px(3.))
                                            .h(px(12.))
                                            .rounded(px(1.))
                                            .bg(if bars >= 4 { status_color } else { t.border }),
                                    ),
                            )
                            .child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(px(9.5))
                                    .text_color(t.text_dim)
                                    .child(format!("{} dBm", row.signal_dbm)),
                            ),
                    ),
            );
        }
    }

    v_flex()
        .id("meridian-sidebar")
        .test_support()
        .role(Role::Navigation)
        .aria_label("Mission Rail")
        .w(px(272.))
        .h_full()
        .flex_none()
        .bg(t.panel)
        .border_r_1()
        .border_color(t.border)
        .font_family(ui_font)
        // Sector Identity Header
        .child(
            v_flex()
                .p_3()
                .gap_1()
                .border_b_1()
                .border_color(t.border_subtle)
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            h_flex()
                                .items_center()
                                .gap_1p5()
                                .child(MeridianIcon::Map.icon().xsmall().text_color(t.accent))
                                .child(
                                    div()
                                        .font_family(mono_font.clone())
                                        .text_size(px(11.5))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(t.text)
                                        .child(props.sector_code.clone()),
                                ),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py(px(1.))
                                .rounded(px(4.))
                                .bg(t.nominal_wash)
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.nominal)
                                .child("LIVE DEM"),
                        ),
                )
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_secondary)
                                .child(props.sector_subtitle.clone()),
                        )
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .text_color(t.text_dim)
                                .child(props.sector_coords.clone()),
                        ),
                ),
        )
        // Search Input Slot + Layer Toggles
        .child(
            v_flex()
                .p_3()
                .gap_2p5()
                .border_b_1()
                .border_color(t.border_subtle)
                .child(
                    h_flex()
                        .id("sidebar-search-box")
                        .test_support()
                        .items_center()
                        .gap_1p5()
                        .px_2()
                        .py(px(3.))
                        .rounded(t.radius_control)
                        .bg(t.input_bg)
                        .border_1()
                        .border_color(t.border)
                        .child(MeridianIcon::Search.icon().xsmall().text_color(t.text_dim))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .when_some(slots.try_take("search_input"), |d, el| d.child(el)),
                        ),
                )
                .child(
                    v_flex()
                        .gap_1p5()
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text_dim)
                                .child("RENDER LAYERS"),
                        )
                        .child(layer_row),
                ),
        )
        // Scrollable Beacon Directory
        .child(
            v_flex()
                .flex_1()
                .min_h_0()
                .p_3()
                .gap_2()
                .child(
                    h_flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(9.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text_dim)
                                .child(format!("GROUND BEACONS ({})", props.beacons.len())),
                        )
                        .when(!props.search_query.is_empty(), |el| {
                            el.child(
                                div()
                                    .font_family(mono_font.clone())
                                    .text_size(px(9.5))
                                    .text_color(t.accent)
                                    .child("FILTERED"),
                            )
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .w_full()
                        .overflow_y_scrollbar()
                        .child(beacon_list),
                ),
        )
        // Sector Summary Footer
        .child(
            h_flex()
                .px_3()
                .py_2()
                .items_center()
                .justify_between()
                .border_t_1()
                .border_color(t.border_subtle)
                .bg(t.topbar)
                .child(
                    h_flex()
                        .items_center()
                        .gap_1p5()
                        .child(div().size(px(6.)).rounded_full().bg(t.nominal))
                        .child(
                            div()
                                .font_family(mono_font.clone())
                                .text_size(px(10.))
                                .text_color(t.text_secondary)
                                .child(format!(
                                    "{}/{} NOMINAL",
                                    props.nominal_count, props.total_beacons
                                )),
                        ),
                )
                .child(
                    div()
                        .font_family(mono_font)
                        .text_size(px(10.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if props.alert_count > 0 {
                            t.anomaly
                        } else {
                            t.text_dim
                        })
                        .child(format!("{} ALERT", props.alert_count)),
                ),
        )
        .into_any_element()
}
