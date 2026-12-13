//! Rows whose button asks for a confirmation, sharing the keyed state `confirm-row` with
//! `rows_a.rs`.

use gpui_kit::{
    AnyElement, App, ParentElement as _, Styled as _, TestSupportExt as _, Window, div, prelude::*,
};

const KEY: &str = "confirm-row";

#[hot_ui::hot_ui]
pub fn rows(busy: bool, window: &mut Window, cx: &mut App) -> AnyElement {
    let confirm_state = window.use_keyed_state(KEY, cx, |_, _| "".to_string());
    let confirm_key = confirm_state.read(cx).clone();
    let mut list = div().id("rows-b").test_support().flex().flex_col().gap_1();
    for key in ["gamma", "delta"] {
        let toggle_state = confirm_state.clone();
        let key_toggle = key.to_string();
        list = list.child(
            div()
                .id(format!("b-{key}-btn"))
                .test_support()
                .p_1()
                .child(key)
                .on_click(move |_, _, cx| {
                    if !busy {
                        toggle_state.update(cx, |cur, cx| {
                            if *cur == key_toggle {
                                *cur = "".to_string();
                            } else {
                                *cur = key_toggle.clone();
                            }
                            cx.notify();
                        });
                    }
                }),
        );
        if confirm_key == key {
            list = list.child(
                div()
                    .id(format!("b-{key}-confirm"))
                    .test_support()
                    .child("Confirm?"),
            );
        }
    }
    list.into_any_element()
}
