//! The view that shows both lists: it calls the two `rows` functions by their module paths.

use gpui_kit::{
    AnyElement, App, ParentElement as _, Styled as _, TestSupportExt as _, Window, div, prelude::*,
};

use super::{footer_c, rows_a, rows_b};

#[hot_ui::hot_ui]
pub fn confirm_host(window: &mut Window, cx: &mut App) -> AnyElement {
    div()
        .id("confirm-host")
        .test_support()
        .flex()
        .flex_col()
        .child(rows_a::rows(false, window, cx))
        .child(rows_b::rows(false, window, cx))
        .child(footer_c::footer_c(window, cx))
        .into_any_element()
}
