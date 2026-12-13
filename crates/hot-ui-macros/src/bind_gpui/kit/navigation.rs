//! Navigation: `TabBar` and `Tab`.

use quote::quote;
use syn::Path;

use super::{
    arm, child_arms, click_arm, ctor_fn, payload_arm, take_fn, widget, Arg, Family, KitPart,
    Payload, Widget,
};

pub(super) fn part(kit: &Path) -> KitPart {
    let mut part = KitPart::default();

    // TabBar
    let l = "TabBar";
    let mut arms = child_arms(l, "tab");
    for (m, a) in [
        ("pill", Arg::None),
        ("outline", Arg::None),
        ("segmented", Arg::None),
        ("underline", Arg::None),
        ("folder", Arg::None),
        ("menu", Arg::Bool),
        ("max_width", Arg::Pixels),
        ("prefix", Arg::Element),
        ("suffix", Arg::Element),
        ("last_empty_space", Arg::Element),
        ("selected_index", Arg::Usize),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(payload_arm(l, "on_click", Payload::Usize));
    part.merge(widget(
        kit,
        Widget {
            variant: "TabBar",
            ctor: "tab_bar_node",
            ty: quote! { #kit::component::tab::TabBar },
            label: l,
            not_element: false,
            families: &[Family::Styled, Family::Sizable],
            arms,
            methods: &[
                "child",
                "children",
                "pill",
                "outline",
                "segmented",
                "underline",
                "folder",
                "menu",
                "max_width",
                "prefix",
                "suffix",
                "last_empty_space",
                "selected_index",
                "on_click",
            ],
        },
    ));
    ctor_fn(
        &mut part,
        "TabBar::new",
        "tab_bar_node",
        quote! { #kit::component::tab::TabBar::new(hot_arg_id(&args, "TabBar::new")?) },
    );

    // Tab
    let l = "Tab";
    let mut arms = quote! {};
    for (m, a) in [
        ("label", Arg::Str),
        ("aria_label", Arg::Str),
        ("icon", Arg::Icon),
        ("pill", Arg::None),
        ("outline", Arg::None),
        ("segmented", Arg::None),
        ("underline", Arg::None),
        ("folder", Arg::None),
        ("prefix", Arg::Element),
        ("suffix", Arg::Element),
        ("disabled", Arg::Bool),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(click_arm(l, "on_click"));
    part.merge(widget(
        kit,
        Widget {
            variant: "Tab",
            ctor: "tab_node",
            ty: quote! { #kit::component::tab::Tab },
            label: l,
            not_element: false,
            families: &[
                Family::Styled,
                Family::Parent,
                Family::Selectable,
                Family::Sizable,
                Family::Interactive,
                Family::Stateful,
            ],
            arms,
            methods: &[
                "label",
                "aria_label",
                "icon",
                "pill",
                "outline",
                "segmented",
                "underline",
                "folder",
                "prefix",
                "suffix",
                "disabled",
                "on_click",
            ],
        },
    ));
    ctor_fn(
        &mut part,
        "Tab::new",
        "tab_node",
        quote! { #kit::component::tab::Tab::new() },
    );
    part.items.extend(take_fn(
        kit,
        "tab",
        "Tab",
        quote! { #kit::component::tab::Tab },
        true,
    ));

    part
}
