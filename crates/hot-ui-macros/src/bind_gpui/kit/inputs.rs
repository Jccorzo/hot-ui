//! Inputs: `Button`, `ButtonGroup`, `Checkbox`, `Switch`, `Radio`, `RadioGroup`, `Toggle`,
//! `ToggleGroup`.

use quote::quote;
use syn::Path;

use super::{
    arm, arm_as, child_arms, click_arm, ctor_fn, payload_arm, take_fn, widget, Arg, Family,
    KitPart, Payload, Widget,
};

pub(super) fn part(kit: &Path) -> KitPart {
    let mut part = KitPart::default();

    // Button
    let l = "Button";
    let mut arms = quote! {
        "role" => {
            let r = args
                .first()
                .and_then(to_role)
                .ok_or_else(|| "`Button::role` expects Role".to_string())?;
            el.role(r)
        }
    };
    for (m, a) in [
        ("outline", Arg::None),
        ("compact", Arg::None),
        ("loading", Arg::Bool),
        ("toggled", Arg::Bool),
        ("dropdown_caret", Arg::Bool),
        ("label", Arg::Str),
        ("tooltip", Arg::Str),
        ("tooltip_show_delay", Arg::Duration),
        ("tab_index", Arg::Isize),
        ("tab_stop", Arg::Bool),
        ("accessibility_label", Arg::Str),
        ("accessibility_id", Arg::Str),
        ("icon", Arg::Icon),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(arm_as(l, "aria_label", "accessibility_label", Arg::Str));
    arms.extend(click_arm(l, "on_click"));
    part.merge(widget(
        kit,
        Widget {
            variant: "Button",
            ctor: "button_node",
            ty: quote! { #kit::component::button::Button },
            label: l,
            not_element: false,
            families: &[
                Family::Styled,
                Family::Parent,
                Family::ButtonVariants,
                Family::Sizable,
                Family::Selectable,
                Family::Disableable,
                Family::Interactive,
            ],
            arms,
            methods: &[
                "role",
                "outline",
                "compact",
                "loading",
                "toggled",
                "dropdown_caret",
                "label",
                "tooltip",
                "tooltip_show_delay",
                "tab_index",
                "tab_stop",
                "accessibility_label",
                "accessibility_id",
                "aria_label",
                "icon",
                "on_click",
            ],
        },
    ));
    ctor_fn(
        &mut part,
        "Button::new",
        "button_node",
        quote! { #kit::component::button::Button::new(hot_arg_id(&args, "Button::new")?) },
    );
    part.items.extend(take_fn(
        kit,
        "button",
        "Button",
        quote! { #kit::component::button::Button },
        false,
    ));

    // Checkbox
    let l = "Checkbox";
    let mut arms = quote! {};
    for (m, a) in [
        ("label", Arg::Str),
        ("checked", Arg::Bool),
        ("indeterminate", Arg::Bool),
        ("tooltip", Arg::Str),
        ("tooltip_show_delay", Arg::Duration),
        ("tab_index", Arg::Isize),
        ("tab_stop", Arg::Bool),
        ("accessibility_label", Arg::Str),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(arm_as(l, "aria_label", "accessibility_label", Arg::Str));
    arms.extend(payload_arm(l, "on_click", Payload::Bool));
    arms.extend(payload_arm(l, "on_change", Payload::Bool));
    part.merge(widget(
        kit,
        Widget {
            variant: "Checkbox",
            ctor: "checkbox_node",
            ty: quote! { #kit::component::checkbox::Checkbox },
            label: l,
            not_element: false,
            families: &[
                Family::Styled,
                Family::Parent,
                Family::Sizable,
                Family::Selectable,
                Family::Disableable,
                Family::Interactive,
                Family::Stateful,
            ],
            arms,
            methods: &[
                "label",
                "checked",
                "indeterminate",
                "tooltip",
                "tooltip_show_delay",
                "tab_index",
                "tab_stop",
                "accessibility_label",
                "aria_label",
                "on_click",
                "on_change",
            ],
        },
    ));
    ctor_fn(
        &mut part,
        "Checkbox::new",
        "checkbox_node",
        quote! { #kit::component::checkbox::Checkbox::new(hot_arg_id(&args, "Checkbox::new")?) },
    );

    // Switch
    let l = "Switch";
    let mut arms = quote! {};
    for (m, a) in [
        ("checked", Arg::Bool),
        ("label", Arg::Str),
        ("color", Arg::Color),
        ("tooltip", Arg::Str),
        ("tooltip_show_delay", Arg::Duration),
        ("tab_index", Arg::Isize),
        ("tab_stop", Arg::Bool),
        ("accessibility_label", Arg::Str),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(arm_as(l, "aria_label", "accessibility_label", Arg::Str));
    arms.extend(payload_arm(l, "on_click", Payload::Bool));
    arms.extend(payload_arm(l, "on_change", Payload::Bool));
    part.merge(widget(
        kit,
        Widget {
            variant: "Switch",
            ctor: "switch_node",
            ty: quote! { #kit::component::switch::Switch },
            label: l,
            not_element: false,
            families: &[Family::Styled, Family::Sizable, Family::Disableable],
            arms,
            methods: &[
                "checked",
                "label",
                "color",
                "tooltip",
                "tooltip_show_delay",
                "tab_index",
                "tab_stop",
                "accessibility_label",
                "aria_label",
                "on_click",
                "on_change",
            ],
        },
    ));
    ctor_fn(
        &mut part,
        "Switch::new",
        "switch_node",
        quote! { #kit::component::switch::Switch::new(hot_arg_id(&args, "Switch::new")?) },
    );

    // Radio
    let l = "Radio";
    let mut arms = quote! {};
    for (m, a) in [
        ("checked", Arg::Bool),
        ("disabled", Arg::Bool),
        ("label", Arg::Str),
        ("tooltip", Arg::Str),
        ("tooltip_show_delay", Arg::Duration),
        ("tab_index", Arg::Isize),
        ("tab_stop", Arg::Bool),
        ("accessibility_label", Arg::Str),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(arm_as(l, "aria_label", "accessibility_label", Arg::Str));
    arms.extend(payload_arm(l, "on_click", Payload::Bool));
    arms.extend(payload_arm(l, "on_change", Payload::Bool));
    part.merge(widget(
        kit,
        Widget {
            variant: "Radio",
            ctor: "radio_node",
            ty: quote! { #kit::component::radio::Radio },
            label: l,
            not_element: false,
            families: &[
                Family::Styled,
                Family::Parent,
                Family::Sizable,
                Family::Interactive,
                Family::Stateful,
            ],
            arms,
            methods: &[
                "checked",
                "disabled",
                "label",
                "tooltip",
                "tooltip_show_delay",
                "tab_index",
                "tab_stop",
                "accessibility_label",
                "aria_label",
                "on_click",
                "on_change",
            ],
        },
    ));
    ctor_fn(
        &mut part,
        "Radio::new",
        "radio_node",
        quote! { #kit::component::radio::Radio::new(hot_arg_id(&args, "Radio::new")?) },
    );
    part.items.extend(take_fn(
        kit,
        "radio",
        "Radio",
        quote! { #kit::component::radio::Radio },
        true,
    ));

    // RadioGroup
    let l = "RadioGroup";
    let mut arms = child_arms(l, "radio");
    for (m, a) in [
        ("layout", Arg::Axis),
        ("selected_index", Arg::OptUsize),
        ("disabled", Arg::Bool),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(payload_arm(l, "on_click", Payload::Usize));
    arms.extend(payload_arm(l, "on_change", Payload::Usize));
    part.merge(widget(
        kit,
        Widget {
            variant: "RadioGroup",
            ctor: "radio_group_node",
            ty: quote! { #kit::component::radio::RadioGroup },
            label: l,
            not_element: false,
            families: &[Family::Styled],
            arms,
            methods: &[
                "child",
                "children",
                "layout",
                "selected_index",
                "disabled",
                "on_click",
                "on_change",
            ],
        },
    ));
    for (path, f) in [
        ("RadioGroup::new", "new"),
        ("RadioGroup::vertical", "vertical"),
        ("RadioGroup::horizontal", "horizontal"),
    ] {
        let f = super::ident(f);
        ctor_fn(
            &mut part,
            path,
            "radio_group_node",
            quote! { #kit::component::radio::RadioGroup::#f(hot_arg_id(&args, #path)?) },
        );
    }

    // Toggle
    let l = "Toggle";
    let mut arms = quote! {};
    for (m, a) in [
        ("checked", Arg::Bool),
        ("label", Arg::Str),
        ("icon", Arg::Icon),
        ("tooltip", Arg::Str),
        ("tooltip_show_delay", Arg::Duration),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(payload_arm(l, "on_click", Payload::Bool));
    part.merge(widget(
        kit,
        Widget {
            variant: "Toggle",
            ctor: "toggle_node",
            ty: quote! { #kit::component::button::Toggle },
            label: l,
            not_element: false,
            families: &[
                Family::Styled,
                Family::Parent,
                Family::ToggleVariants,
                Family::Sizable,
                Family::Disableable,
            ],
            arms,
            methods: &[
                "checked",
                "label",
                "icon",
                "tooltip",
                "tooltip_show_delay",
                "on_click",
            ],
        },
    ));
    ctor_fn(
        &mut part,
        "Toggle::new",
        "toggle_node",
        quote! { #kit::component::button::Toggle::new(hot_arg_id(&args, "Toggle::new")?) },
    );
    part.items.extend(take_fn(
        kit,
        "toggle",
        "Toggle",
        quote! { #kit::component::button::Toggle },
        false,
    ));

    // ToggleGroup
    let l = "ToggleGroup";
    let mut arms = child_arms(l, "toggle");
    arms.extend(arm(l, "segmented", Arg::None));
    arms.extend(arm(l, "single", Arg::None));
    arms.extend(payload_arm(l, "on_click", Payload::Bools));
    part.merge(widget(
        kit,
        Widget {
            variant: "ToggleGroup",
            ctor: "toggle_group_node",
            ty: quote! { #kit::component::button::ToggleGroup },
            label: l,
            not_element: false,
            families: &[
                Family::Styled,
                Family::ToggleVariants,
                Family::Sizable,
                Family::Disableable,
            ],
            arms,
            methods: &["child", "children", "segmented", "single", "on_click"],
        },
    ));
    ctor_fn(
        &mut part,
        "ToggleGroup::new",
        "toggle_group_node",
        quote! { #kit::component::button::ToggleGroup::new(hot_arg_id(&args, "ToggleGroup::new")?) },
    );

    // ButtonGroup
    let l = "ButtonGroup";
    let mut arms = child_arms(l, "button");
    for (m, a) in [
        ("multiple", Arg::Bool),
        ("layout", Arg::Axis),
        ("compact", Arg::None),
        ("outline", Arg::None),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(payload_arm(l, "on_click", Payload::Usizes));
    part.merge(widget(
        kit,
        Widget {
            variant: "ButtonGroup",
            ctor: "button_group_node",
            ty: quote! { #kit::component::button::ButtonGroup },
            label: l,
            not_element: false,
            families: &[
                Family::Styled,
                Family::ButtonVariants,
                Family::Sizable,
                Family::Disableable,
            ],
            arms,
            methods: &[
                "child", "children", "multiple", "layout", "compact", "outline", "on_click",
            ],
        },
    ));
    ctor_fn(
        &mut part,
        "ButtonGroup::new",
        "button_group_node",
        quote! { #kit::component::button::ButtonGroup::new(hot_arg_id(&args, "ButtonGroup::new")?) },
    );

    part
}
