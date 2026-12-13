//! A view that shares nothing with the rows.

use gpui_kit::{
    AnyElement, App, ParentElement as _, Styled as _, TestSupportExt as _, Window, div, prelude::*,
};

#[hot_ui::hot_ui]
pub fn footer_c(window: &mut Window, cx: &mut App) -> AnyElement {
    div()
        .id("footer-c")
        .test_support()
        .p_1()
        .child("footer")
        .into_any_element()
}
