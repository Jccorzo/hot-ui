//! Display: `Icon`, `Label`, `Badge`, `Tag`, `Kbd`, `Separator`, `Spinner`, `Skeleton`,
//! `Progress`, `ProgressCircle`, `Avatar`, `Alert`, `StatusBar`.

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::Path;

use super::{
    arm, arm_as, click_arm, ctor_fn, host_fn, ident, widget, Arg, Family, KitPart, Widget,
};

/// One widget whose own methods are all plain builder arms.
struct Simple<'a> {
    variant: &'a str,
    ctor: &'a str,
    ty: TokenStream2,
    families: &'a [Family],
    own: &'a [(&'static str, Arg)],
    extra: TokenStream2,
    extra_methods: &'a [&'static str],
}

fn simple(kit: &Path, part: &mut KitPart, s: Simple<'_>) {
    let mut arms = s.extra;
    let mut methods: Vec<&'static str> = s.extra_methods.to_vec();
    for (m, a) in s.own {
        arms.extend(arm(s.variant, m, *a));
        methods.push(m);
    }
    part.merge(widget(
        kit,
        Widget {
            variant: s.variant,
            ctor: s.ctor,
            ty: s.ty,
            label: s.variant,
            not_element: false,
            families: s.families,
            arms,
            methods: &methods,
        },
    ));
}

pub(super) fn part(kit: &Path) -> KitPart {
    let mut part = KitPart::default();

    // Icon (built by the host: an app's icon enum hands out `KitNode::icon_node`)
    simple(
        kit,
        &mut part,
        Simple {
            variant: "Icon",
            ctor: "icon_node",
            ty: quote! { #kit::component::Icon },
            families: &[Family::Styled, Family::Sizable],
            own: &[],
            extra: quote! {},
            extra_methods: &[],
        },
    );

    // Label
    simple(
        kit,
        &mut part,
        Simple {
            variant: "Label",
            ctor: "label_node",
            ty: quote! { #kit::component::label::Label },
            families: &[Family::Styled],
            own: &[
                ("id", Arg::Id),
                ("secondary", Arg::Str),
                ("masked", Arg::Bool),
            ],
            extra: quote! {},
            extra_methods: &[],
        },
    );
    ctor_fn(
        &mut part,
        "Label::new",
        "label_node",
        quote! { #kit::component::label::Label::new(hot_arg_str(&args, "Label::new")?) },
    );

    // Badge
    simple(
        kit,
        &mut part,
        Simple {
            variant: "Badge",
            ctor: "badge_node",
            ty: quote! { #kit::component::badge::Badge },
            families: &[Family::Parent, Family::Sizable],
            own: &[
                ("dot", Arg::None),
                ("count", Arg::Usize),
                ("max", Arg::Usize),
                ("icon", Arg::Icon),
                ("color", Arg::Color),
            ],
            extra: quote! {},
            extra_methods: &[],
        },
    );
    ctor_fn(
        &mut part,
        "Badge::new",
        "badge_node",
        quote! { #kit::component::badge::Badge::new() },
    );

    // Tag
    simple(
        kit,
        &mut part,
        Simple {
            variant: "Tag",
            ctor: "tag_node",
            ty: quote! { #kit::component::tag::Tag },
            families: &[Family::Styled, Family::Parent, Family::Sizable],
            own: &[
                ("outline", Arg::None),
                ("rounded", Arg::AbsLength),
                ("rounded_full", Arg::None),
            ],
            extra: quote! {},
            extra_methods: &[],
        },
    );
    for (path, f) in [
        ("Tag::new", "new"),
        ("Tag::primary", "primary"),
        ("Tag::secondary", "secondary"),
        ("Tag::danger", "danger"),
        ("Tag::success", "success"),
        ("Tag::warning", "warning"),
        ("Tag::info", "info"),
    ] {
        let f = ident(f);
        ctor_fn(
            &mut part,
            path,
            "tag_node",
            quote! { #kit::component::tag::Tag::#f() },
        );
    }
    ctor_fn(
        &mut part,
        "Tag::custom",
        "tag_node",
        quote! {{
            let c = |i: usize| {
                args.get(i)
                    .and_then(to_hsla)
                    .ok_or_else(|| "`Tag::custom(color, foreground, border)` expects three colors".to_string())
            };
            #kit::component::tag::Tag::custom(c(0)?, c(1)?, c(2)?)
        }},
    );
    ctor_fn(
        &mut part,
        "Tag::color",
        "tag_node",
        quote! {{
            let name = hot_arg_str(&args, "Tag::color")?;
            let color = #kit::component::ColorName::try_from(name.as_ref())
                .map_err(|e| format!("`Tag::color`: {e}"))?;
            #kit::component::tag::Tag::color(color)
        }},
    );

    // Kbd
    simple(
        kit,
        &mut part,
        Simple {
            variant: "Kbd",
            ctor: "kbd_node",
            ty: quote! { #kit::component::kbd::Kbd },
            families: &[Family::Styled],
            own: &[("appearance", Arg::Bool), ("outline", Arg::None)],
            extra: quote! {},
            extra_methods: &[],
        },
    );
    ctor_fn(
        &mut part,
        "Kbd::new",
        "kbd_node",
        quote! {{
            let ks = args
                .first()
                .and_then(|a| a.downcast::<#kit::Keystroke>())
                .ok_or_else(|| "`Kbd::new` expects a Keystroke (`Keystroke::parse(\"cmd-s\")?`)".to_string())?;
            #kit::component::kbd::Kbd::new(ks)
        }},
    );
    // `Keystroke::parse` only takes `&'static str`; a hot view's string is parsed with the
    // app's own OS conventions, which is what `parse` resolves at compile time.
    host_fn(
        &mut part,
        "Keystroke::parse",
        quote! {
            let src = hot_arg_str(&args, "Keystroke::parse")?;
            let os = ctx.cx.platform_info().os;
            let (variant, payload) = match #kit::Keystroke::parse_with_os(src.as_ref(), os) {
                ::std::result::Result::Ok(ks) => ("Ok", hot_ui::HotVal::opaque(ks)),
                ::std::result::Result::Err(e) => ("Err", hot_ui::HotVal::str(e.to_string())),
            };
            ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::Enum {
                ty: ::std::rc::Rc::from("Result"),
                variant: ::std::rc::Rc::from(variant),
                fields: hot_ui::EnumFields::Tuple(vec![payload]),
            }))
        },
    );

    // Separator
    simple(
        kit,
        &mut part,
        Simple {
            variant: "Separator",
            ctor: "separator_node",
            ty: quote! { #kit::component::separator::Separator },
            families: &[Family::Styled],
            own: &[
                ("label", Arg::Str),
                ("color", Arg::Color),
                ("dashed", Arg::None),
            ],
            extra: quote! {},
            extra_methods: &[],
        },
    );
    for (path, f) in [
        ("Separator::horizontal", "horizontal"),
        ("Separator::vertical", "vertical"),
        ("Separator::horizontal_dashed", "horizontal_dashed"),
        ("Separator::vertical_dashed", "vertical_dashed"),
    ] {
        let f = ident(f);
        ctor_fn(
            &mut part,
            path,
            "separator_node",
            quote! { #kit::component::separator::Separator::#f() },
        );
    }

    // Spinner
    simple(
        kit,
        &mut part,
        Simple {
            variant: "Spinner",
            ctor: "spinner_node",
            ty: quote! { #kit::component::spinner::Spinner },
            families: &[Family::Sizable],
            own: &[("icon", Arg::Icon), ("color", Arg::Color)],
            extra: quote! {},
            extra_methods: &[],
        },
    );
    ctor_fn(
        &mut part,
        "Spinner::new",
        "spinner_node",
        quote! { #kit::component::spinner::Spinner::new() },
    );

    // Skeleton
    simple(
        kit,
        &mut part,
        Simple {
            variant: "Skeleton",
            ctor: "skeleton_node",
            ty: quote! { #kit::component::skeleton::Skeleton },
            families: &[Family::Styled],
            own: &[("secondary", Arg::None)],
            extra: quote! {},
            extra_methods: &[],
        },
    );
    ctor_fn(
        &mut part,
        "Skeleton::new",
        "skeleton_node",
        quote! { #kit::component::skeleton::Skeleton::new() },
    );

    // Progress, ProgressCircle
    for (variant, ctor, path, ty, families) in [
        (
            "Progress",
            "progress_node",
            "Progress::new",
            quote! { #kit::component::progress::Progress },
            &[Family::Styled, Family::Sizable][..],
        ),
        (
            "ProgressCircle",
            "progress_circle_node",
            "ProgressCircle::new",
            quote! { #kit::component::progress::ProgressCircle },
            &[Family::Styled, Family::Parent, Family::Sizable][..],
        ),
    ] {
        simple(
            kit,
            &mut part,
            Simple {
                variant,
                ctor,
                ty: ty.clone(),
                families,
                own: &[
                    ("loading", Arg::Bool),
                    ("color", Arg::Color),
                    ("value", Arg::F32),
                    ("accessibility_label", Arg::Str),
                ],
                extra: arm_as(variant, "aria_label", "accessibility_label", Arg::Str),
                extra_methods: &["aria_label"],
            },
        );
        ctor_fn(
            &mut part,
            path,
            ctor,
            quote! { <#ty>::new(hot_arg_id(&args, #path)?) },
        );
    }

    // Avatar
    simple(
        kit,
        &mut part,
        Simple {
            variant: "Avatar",
            ctor: "avatar_node",
            ty: quote! { #kit::component::avatar::Avatar },
            families: &[Family::Styled, Family::Sizable, Family::Interactive],
            own: &[
                ("src", Arg::Str),
                ("name", Arg::Str),
                ("placeholder", Arg::Icon),
            ],
            extra: quote! {},
            extra_methods: &[],
        },
    );
    ctor_fn(
        &mut part,
        "Avatar::new",
        "avatar_node",
        quote! { #kit::component::avatar::Avatar::new() },
    );

    // Alert
    simple(
        kit,
        &mut part,
        Simple {
            variant: "Alert",
            ctor: "alert_node",
            ty: quote! { #kit::component::alert::Alert },
            families: &[Family::Styled, Family::Sizable],
            own: &[
                ("title", Arg::Str),
                ("icon", Arg::Icon),
                ("banner", Arg::None),
                ("visible", Arg::Bool),
            ],
            extra: click_arm("Alert", "on_close"),
            extra_methods: &["on_close"],
        },
    );
    for (path, f) in [
        ("Alert::new", "new"),
        ("Alert::info", "info"),
        ("Alert::success", "success"),
        ("Alert::warning", "warning"),
        ("Alert::error", "error"),
    ] {
        let f = ident(f);
        ctor_fn(
            &mut part,
            path,
            "alert_node",
            quote! {{
                let id = hot_arg_id(&args, #path)?;
                let msg = hot_arg_str(args.get(1..).unwrap_or(&[]), #path)?;
                #kit::component::alert::Alert::#f(id, msg)
            }},
        );
    }

    // StatusBar
    simple(
        kit,
        &mut part,
        Simple {
            variant: "StatusBar",
            ctor: "status_bar_node",
            ty: quote! { #kit::component::status_bar::StatusBar },
            families: &[Family::Styled, Family::Parent],
            own: &[("left", Arg::Element), ("right", Arg::Element)],
            extra: quote! {},
            extra_methods: &[],
        },
    );
    ctor_fn(
        &mut part,
        "StatusBar::new",
        "status_bar_node",
        quote! { #kit::component::status_bar::StatusBar::new() },
    );

    part
}
