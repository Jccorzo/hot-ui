//! Base nodes: the element wrappers (`.test_support()`, `.overflow_*_scrollbar()`,
//! `.tooltip(..)`, `.context_menu(..)`), `cx.theme()`, the shared trait-family helpers and
//! the argument converters every widget area uses.

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::Path;

use super::KitPart;

pub(super) fn part(kit: &Path) -> KitPart {
    let mut part = KitPart {
        variants: quote! {
            AccessibleStatefulDiv(#kit::base::ObservedElement<#kit::Stateful<#kit::Div>>),
            ScrollableAccessible(
                #kit::base::ObservedElement<#kit::Stateful<#kit::Div>>,
                HotScrollAxis,
            ),
            ScrollableStateful(#kit::Stateful<#kit::Div>, HotScrollAxis),
            ScrollableDiv(#kit::Div, HotScrollAxis),
            ContextMenu(#kit::component::menu::ContextMenu<#kit::Stateful<#kit::Div>>),
            ContextMenuObserved(
                #kit::component::menu::ContextMenu<
                    #kit::base::ObservedElement<#kit::Stateful<#kit::Div>>,
                >,
            ),
        },
        into_any: quote! {
            KitNode::AccessibleStatefulDiv(e) => e.into_any_element(),
            KitNode::ScrollableAccessible(e, axis) => match axis {
                HotScrollAxis::Y => e.overflow_y_scrollbar().into_any_element(),
                HotScrollAxis::X => e.overflow_x_scrollbar().into_any_element(),
                HotScrollAxis::Both => e.overflow_scrollbar().into_any_element(),
            },
            KitNode::ScrollableStateful(e, axis) => match axis {
                HotScrollAxis::Y => e.overflow_y_scrollbar().into_any_element(),
                HotScrollAxis::X => e.overflow_x_scrollbar().into_any_element(),
                HotScrollAxis::Both => e.overflow_scrollbar().into_any_element(),
            },
            KitNode::ScrollableDiv(e, axis) => match axis {
                HotScrollAxis::Y => e.overflow_y_scrollbar().into_any_element(),
                HotScrollAxis::X => e.overflow_x_scrollbar().into_any_element(),
                HotScrollAxis::Both => e.overflow_scrollbar().into_any_element(),
            },
            KitNode::ContextMenu(e) => e.into_any_element(),
            KitNode::ContextMenuObserved(e) => e.into_any_element(),
        },
        type_names: quote! {
            KitNode::AccessibleStatefulDiv(..) | KitNode::ScrollableAccessible(..) => {
                "ObservedElement<Stateful<Div>>"
            }
            KitNode::ScrollableStateful(..) | KitNode::ScrollableDiv(..) => "Scrollable",
            KitNode::ContextMenu(..) | KitNode::ContextMenuObserved(..) => "ContextMenu",
        },
        dispatch: quote! {
            KitNode::AccessibleStatefulDiv(el) => hot_kit_dispatch_observed(el, None, method, args, ctx),
            KitNode::ScrollableAccessible(el, axis) => {
                hot_kit_dispatch_observed(el, Some(axis), method, args, ctx)
            }
            KitNode::ScrollableStateful(el, axis) => {
                hot_kit_dispatch_scrollable_stateful(el, axis, method, args, ctx)
            }
            KitNode::ScrollableDiv(el, axis) => hot_kit_dispatch_scrollable_div(el, axis, method, args, ctx),
            KitNode::ContextMenu(el) => {
                hot_kit_dispatch_context_menu(el, method, args, |el| KitNode::ContextMenu(el), "ContextMenu")
            }
            KitNode::ContextMenuObserved(el) => hot_kit_dispatch_context_menu(
                el,
                method,
                args,
                |el| KitNode::ContextMenuObserved(el),
                "ContextMenu",
            ),
        },
        transitions: quote! {
            (BuiltNode::StatefulDiv(s), "test_support") => {
                use #kit::TestSupportExt as _;
                ::std::result::Result::Ok(::std::result::Result::Ok(
                    hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                        KitNode::AccessibleStatefulDiv(s.test_support()),
                    ))),
                ))
            }
            (BuiltNode::StatefulDiv(s), "tooltip") => {
                let next = apply_tooltip_on_stateful(s, args, ctx)?;
                ::std::result::Result::Ok(::std::result::Result::Ok(
                    hot_ui::RtVal::Node(BuiltNode::StatefulDiv(next)),
                ))
            }
            (BuiltNode::StatefulDiv(s), "context_menu") => {
                let next = hot_kit_context_menu(s, args, ctx)?;
                ::std::result::Result::Ok(::std::result::Result::Ok(
                    hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                        KitNode::ContextMenu(next),
                    ))),
                ))
            }
            (BuiltNode::Div(_), "context_menu") => ::std::result::Result::Err(
                "`.context_menu(..)` needs an id in a hot view: call `.id(..)` before it".to_string(),
            ),
            (BuiltNode::StatefulDiv(s), "overflow_y_scrollbar") => ::std::result::Result::Ok(
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(KitNode::ScrollableStateful(s, HotScrollAxis::Y)),
                ))),
            ),
            (BuiltNode::StatefulDiv(s), "overflow_x_scrollbar") => ::std::result::Result::Ok(
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(KitNode::ScrollableStateful(s, HotScrollAxis::X)),
                ))),
            ),
            (BuiltNode::StatefulDiv(s), "overflow_scrollbar") => ::std::result::Result::Ok(
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(KitNode::ScrollableStateful(s, HotScrollAxis::Both)),
                ))),
            ),
            (BuiltNode::Div(d), "overflow_y_scrollbar") => ::std::result::Result::Ok(
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(KitNode::ScrollableDiv(d, HotScrollAxis::Y)),
                ))),
            ),
            (BuiltNode::Div(d), "overflow_x_scrollbar") => ::std::result::Result::Ok(
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(KitNode::ScrollableDiv(d, HotScrollAxis::X)),
                ))),
            ),
            (BuiltNode::Div(d), "overflow_scrollbar") => ::std::result::Result::Ok(
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(KitNode::ScrollableDiv(d, HotScrollAxis::Both)),
                ))),
            ),
        },
        transition_methods: vec![
            "test_support",
            "tooltip",
            "context_menu",
            "overflow_y_scrollbar",
            "overflow_x_scrollbar",
            "overflow_scrollbar",
        ],
        in_place: quote! {
            KitNode::AccessibleStatefulDiv(el)
                if !matches!(
                    method,
                    "test_support"
                        | "tooltip"
                        | "context_menu"
                        | "overflow_y_scrollbar"
                        | "overflow_x_scrollbar"
                        | "overflow_scrollbar"
                ) =>
            {
                hot_apply_in_place(el, method, args)
            }
        },
        style_mut: quote! {
            KitNode::AccessibleStatefulDiv(el) => ::std::option::Option::Some(#kit::Styled::style(el)),
        },
        in_place_args: quote! {
            KitNode::AccessibleStatefulDiv(el)
                if !matches!(
                    method,
                    "test_support"
                        | "tooltip"
                        | "context_menu"
                        | "overflow_y_scrollbar"
                        | "overflow_x_scrollbar"
                        | "overflow_scrollbar"
                ) =>
            {
                hot_stateful_in_place(el, method, id, args, ctx)
            }
        },
        methods: vec![
            "test_support",
            "tooltip",
            "context_menu",
            "overflow_y_scrollbar",
            "overflow_x_scrollbar",
            "overflow_scrollbar",
            "is_dark",
        ],
        fns: vec![
            "h_flex",
            "v_flex",
            "Tooltip::new",
            "Duration::from_millis",
            "Duration::from_secs",
        ],
        ..KitPart::default()
    };
    part.items.extend(theme(kit));
    part.items.extend(helpers(kit));
    part.items.extend(element_dispatch(kit));
    part.setup.extend(setup(kit));
    part
}

/// `HotKitTheme` (the `cx.theme()` snapshot) and `HotTooltip`.
fn theme(kit: &Path) -> TokenStream2 {
    quote! {
        /// Lightweight snapshot of `cx.theme()` fields exposed to interpreted views.
        #[derive(Clone)]
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub struct HotKitTheme {
            pub is_dark: bool,
            pub background: #kit::Hsla,
            pub foreground: #kit::Hsla,
            pub border: #kit::Hsla,
            pub muted: #kit::Hsla,
            pub muted_foreground: #kit::Hsla,
            pub primary: #kit::Hsla,
            pub primary_foreground: #kit::Hsla,
            pub secondary: #kit::Hsla,
            pub secondary_foreground: #kit::Hsla,
            pub accent: #kit::Hsla,
            pub accent_foreground: #kit::Hsla,
            pub danger: #kit::Hsla,
            pub warning: #kit::Hsla,
            pub success: #kit::Hsla,
            pub info: #kit::Hsla,
            pub popover: #kit::Hsla,
            pub popover_foreground: #kit::Hsla,
            pub ring: #kit::Hsla,
            pub link: #kit::Hsla,
            pub selection: #kit::Hsla,
            pub font_family: #kit::SharedString,
            pub mono_font_family: #kit::SharedString,
            pub font_size: #kit::Pixels,
            pub mono_font_size: #kit::Pixels,
        }

        /// Opaque carrier for `Tooltip::new(text)` inside `.tooltip(|window, cx| ...)`.
        #[derive(Clone)]
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub struct HotTooltip(pub #kit::SharedString);

        /// Deferred scrollbar axis wrapped at [`HotCustomNode::into_any_element`] so
        /// `StatefulInteractiveElement`, `.test_support()`, and `.tooltip()` chains work cleanly
        /// both before and after `.overflow_{y,x,}_scrollbar()`.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[allow(missing_docs, dead_code)]
        pub enum HotScrollAxis {
            Y,
            X,
            Both,
        }
    }
}

/// Converters and the shared trait-family helpers.
fn helpers(kit: &Path) -> TokenStream2 {
    quote! {
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_kit_size(
            v: &hot_ui::RtVal<GpuiBackend>,
        ) -> ::std::option::Option<#kit::component::Size> {
            let h = v.as_hot()?;
            if let ::std::option::Option::Some(sz) = h.downcast_opaque::<#kit::component::Size>() {
                return ::std::option::Option::Some(*sz);
            }
            if let ::std::option::Option::Some(p) = h.downcast_opaque::<#kit::Pixels>() {
                return ::std::option::Option::Some(#kit::component::Size::from(*p));
            }
            if let hot_ui::HotVal::Enum { variant, .. } = h {
                return match &**variant {
                    "XSmall" => ::std::option::Option::Some(#kit::component::Size::XSmall),
                    "Small" => ::std::option::Option::Some(#kit::component::Size::Small),
                    "Medium" => ::std::option::Option::Some(#kit::component::Size::Medium),
                    "Large" => ::std::option::Option::Some(#kit::component::Size::Large),
                    _ => ::std::option::Option::None,
                };
            }
            ::std::option::Option::None
        }

        /// A widget a kit node carries, if `v` is one.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_kit_take(v: hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<KitNode> {
            match v {
                hot_ui::RtVal::Node(BuiltNode::Custom(custom)) => {
                    custom.into_boxed_any().downcast::<KitNode>().ok().map(|b| *b)
                }
                _ => ::std::option::Option::None,
            }
        }

        /// The visible stand-in for a builder value (a menu item, a notification) used where an
        /// element is expected.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_kit_not_an_element(what: &str) -> #kit::AnyElement {
            hot_kit_error_element(&format!(
                "`{what}` is not an element; pass it to the method that takes it"
            ))
        }

        /// A visible error box, for a builder closure that failed where an element or a
        /// dialog must still be returned (the failure itself is already a diagnostic).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_kit_error_element(msg: &str) -> #kit::AnyElement {
            use #kit::{IntoElement as _, ParentElement as _, Styled as _};
            #kit::div()
                .p_2()
                .border_1()
                .rounded_md()
                .text_xs()
                .child(#kit::SharedString::from(format!("hot-ui error — {msg}")))
                .into_any_element()
        }

        /// An `Icon` from an icon node, an opaque `Icon`, or any host value with an `.icon()`
        /// method (an app's own icon enum).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_kit_icon(
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
            what: &str,
        ) -> ::std::result::Result<#kit::component::Icon, ::std::string::String> {
            use hot_ui::UiBackend as _;
            let bad = || format!("`{what}` expects an Icon");
            let arg = args.into_iter().next().ok_or_else(bad)?;
            let arg = match arg {
                hot_ui::RtVal::Data(h) => {
                    if let ::std::option::Option::Some(ic) = h.downcast_opaque::<#kit::component::Icon>() {
                        return ::std::result::Result::Ok(ic.clone());
                    }
                    let backend = ctx.backend.clone();
                    backend
                        .host()
                        .call_method(&h, "icon", ::std::vec::Vec::new(), ctx)?
                        .ok_or_else(bad)?
                }
                other => other,
            };
            match hot_kit_take(arg) {
                ::std::option::Option::Some(KitNode::Icon(ic)) => ::std::result::Result::Ok(ic),
                _ => ::std::result::Result::Err(bad()),
            }
        }

        /// `Sizable`: `xsmall / small / medium / large / with_size`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_kit_sizable<T: #kit::component::Sizable>(
            el: T,
            method: &str,
            args: &[hot_ui::RtVal<GpuiBackend>],
        ) -> ::std::result::Result<::std::result::Result<T, T>, ::std::string::String> {
            ::std::result::Result::Ok(::std::result::Result::Ok(match method {
                "xsmall" => el.xsmall(),
                "small" => el.small(),
                "medium" => el.with_size(#kit::component::Size::Medium),
                "large" => el.large(),
                "with_size" => {
                    let sz = args.first().and_then(to_kit_size).ok_or_else(|| {
                        "`.with_size(..)` expects a Size (`Size::Small`, `px(..)`)".to_string()
                    })?;
                    el.with_size(sz)
                }
                _ => return ::std::result::Result::Ok(::std::result::Result::Err(el)),
            }))
        }

        /// `Disableable`: `disabled(bool)`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_kit_disableable<T: #kit::component::Disableable>(
            el: T,
            method: &str,
            args: &[hot_ui::RtVal<GpuiBackend>],
        ) -> ::std::result::Result<::std::result::Result<T, T>, ::std::string::String> {
            if method != "disabled" {
                return ::std::result::Result::Ok(::std::result::Result::Err(el));
            }
            let d = hot_arg_bool(args, "disabled")?;
            ::std::result::Result::Ok(::std::result::Result::Ok(el.disabled(d)))
        }

        /// `Selectable`: `selected(bool)`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_kit_selectable<T: #kit::component::Selectable>(
            el: T,
            method: &str,
            args: &[hot_ui::RtVal<GpuiBackend>],
        ) -> ::std::result::Result<::std::result::Result<T, T>, ::std::string::String> {
            if method != "selected" {
                return ::std::result::Result::Ok(::std::result::Result::Err(el));
            }
            let s = hot_arg_bool(args, "selected")?;
            ::std::result::Result::Ok(::std::result::Result::Ok(el.selected(s)))
        }

        /// `ButtonVariants`: `primary / secondary / danger / warning / success / info / ghost /
        /// link / text`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_kit_button_variant<T: #kit::component::button::ButtonVariants>(
            el: T,
            method: &str,
        ) -> ::std::result::Result<::std::result::Result<T, T>, ::std::string::String> {
            ::std::result::Result::Ok(::std::result::Result::Ok(match method {
                "primary" => el.primary(),
                "secondary" => el.secondary(),
                "danger" => el.danger(),
                "warning" => el.warning(),
                "success" => el.success(),
                "info" => el.info(),
                "ghost" => el.ghost(),
                "link" => el.link(),
                "text" => el.text(),
                _ => return ::std::result::Result::Ok(::std::result::Result::Err(el)),
            }))
        }

        /// `ToggleVariants`: `ghost / outline`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_kit_toggle_variant<T: #kit::component::button::ToggleVariants>(
            el: T,
            method: &str,
        ) -> ::std::result::Result<::std::result::Result<T, T>, ::std::string::String> {
            ::std::result::Result::Ok(::std::result::Result::Ok(match method {
                "ghost" => el.ghost(),
                "outline" => el.outline(),
                _ => return ::std::result::Result::Ok(::std::result::Result::Err(el)),
            }))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        fn apply_tooltip_on_stateful<T: #kit::StatefulInteractiveElement>(
            el: T,
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<T, ::std::string::String> {
            let arg = args
                .into_iter()
                .next()
                .ok_or_else(|| "`.tooltip(...)` expects a closure or string".to_string())?;
            match arg {
                hot_ui::RtVal::Closure(cl) => {
                    let backend = ctx.backend.clone();
                    ::std::result::Result::Ok(el.tooltip(move |window, cx| {
                        let call_args = match cl.arity() {
                            0 => ::std::vec::Vec::new(),
                            1 => vec![hot_ui::RtVal::Cx],
                            _ => vec![hot_ui::RtVal::Window, hot_ui::RtVal::Cx],
                        };
                        match hot_ui::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        ) {
                            ::std::result::Result::Ok(val) => {
                                if let ::std::option::Option::Some(view) =
                                    val.downcast::<#kit::AnyView>()
                                {
                                    view
                                } else if let ::std::option::Option::Some(t) =
                                    val.downcast::<HotTooltip>()
                                {
                                    #kit::component::tooltip::Tooltip::new(t.0).build(window, cx)
                                } else if let ::std::option::Option::Some(s) = val.as_str() {
                                    #kit::component::tooltip::Tooltip::new(
                                        #kit::SharedString::from(s.to_string()),
                                    )
                                    .build(window, cx)
                                } else {
                                    #kit::component::tooltip::Tooltip::new("").build(window, cx)
                                }
                            }
                            ::std::result::Result::Err(_) => {
                                #kit::component::tooltip::Tooltip::new("").build(window, cx)
                            }
                        }
                    }))
                }
                other => {
                    let text = other
                        .as_str()
                        .ok_or_else(|| "`.tooltip(...)` expects a closure or string".to_string())?
                        .to_string();
                    ::std::result::Result::Ok(el.tooltip(move |window, cx| {
                        #kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                    }))
                }
            }
        }
    }
}

/// Dispatch for the element wrappers and `.context_menu(..)`.
fn element_dispatch(kit: &Path) -> TokenStream2 {
    quote! {
        /// One operation recorded on the menu an interpreted `.context_menu(|menu, window, cx| ..)`
        /// closure builds; replayed onto the real `PopupMenu`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub enum HotMenuOp {
            Item(#kit::component::menu::PopupMenuItem),
            Separator,
            Label(#kit::SharedString),
            Link(#kit::SharedString, ::std::string::String),
            MinW(#kit::Pixels),
            MaxW(#kit::Pixels),
            MaxH(#kit::Pixels),
            Scrollable(bool),
            ExternalLinkIcon(bool),
        }

        /// The menu an interpreted menu builder receives: it records `item`, `separator`,
        /// `label`, `link`, `min_w`, `max_w`, `max_h`, `scrollable` and `external_link_icon`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub struct HotPopupMenu(pub ::std::vec::Vec<HotMenuOp>);

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl HotPopupMenu {
            /// Replays the recorded operations onto `menu`.
            pub fn apply(
                self,
                mut menu: #kit::component::menu::PopupMenu,
            ) -> #kit::component::menu::PopupMenu {
                for op in self.0 {
                    menu = match op {
                        HotMenuOp::Item(item) => menu.item(item),
                        HotMenuOp::Separator => menu.separator(),
                        HotMenuOp::Label(s) => menu.label(s),
                        HotMenuOp::Link(label, href) => menu.link(label, href),
                        HotMenuOp::MinW(w) => menu.min_w(w),
                        HotMenuOp::MaxW(w) => menu.max_w(w),
                        HotMenuOp::MaxH(h) => menu.max_h(h),
                        HotMenuOp::Scrollable(s) => menu.scrollable(s),
                        HotMenuOp::ExternalLinkIcon(v) => menu.external_link_icon(v),
                    };
                }
                menu
            }
        }

        /// `.context_menu(|menu, window, cx| ..)` with an interpreted builder.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        fn hot_kit_context_menu<E>(
            el: E,
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<#kit::component::menu::ContextMenu<E>, ::std::string::String>
        where
            E: #kit::InteractiveElement + #kit::ParentElement + #kit::Styled,
        {
            use #kit::component::menu::ContextMenuExt as _;
            let cl = hot_arg_closure(args, "context_menu")?;
            let backend = ctx.backend.clone();
            ::std::result::Result::Ok(el.context_menu(move |menu, window, cx| {
                let recorder = hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                    KitNode::PopupMenu(HotPopupMenu(::std::vec::Vec::new())),
                )));
                let call_args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>> =
                    vec![recorder, hot_ui::RtVal::Window, hot_ui::RtVal::Cx]
                        .into_iter()
                        .take(cl.arity())
                        .collect();
                let out = hot_ui::invoke_event_closure(
                    &backend,
                    &cl,
                    call_args,
                    ::std::option::Option::Some(window),
                    cx,
                );
                match out.map(hot_kit_take) {
                    ::std::result::Result::Ok(::std::option::Option::Some(KitNode::PopupMenu(rec))) => {
                        rec.apply(menu)
                    }
                    ::std::result::Result::Ok(_) => {
                        menu.label("hot-ui error — the menu builder must return the menu")
                    }
                    ::std::result::Result::Err(e) => menu.label(format!("hot-ui error — {e}")),
                }
            }))
        }

        /// `ObservedElement<Stateful<Div>>`, optionally waiting for its scrollbar axis.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        fn hot_kit_dispatch_observed(
            el: #kit::base::ObservedElement<#kit::Stateful<#kit::Div>>,
            axis: ::std::option::Option<HotScrollAxis>,
            method: &str,
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String> {
            let wrap = move |el| match axis {
                ::std::option::Option::Some(axis) => KitNode::ScrollableAccessible(el, axis),
                ::std::option::Option::None => KitNode::AccessibleStatefulDiv(el),
            };
            let node = |k: KitNode| {
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(k),
                )))
            };
            match method {
                "test_support" => return node(wrap(el)),
                "tooltip" => return node(wrap(apply_tooltip_on_stateful(el, args, ctx)?)),
                "overflow_y_scrollbar" => return node(KitNode::ScrollableAccessible(el, HotScrollAxis::Y)),
                "overflow_x_scrollbar" => return node(KitNode::ScrollableAccessible(el, HotScrollAxis::X)),
                "overflow_scrollbar" => return node(KitNode::ScrollableAccessible(el, HotScrollAxis::Both)),
                "context_menu" if axis.is_none() => {
                    return node(KitNode::ContextMenuObserved(hot_kit_context_menu(el, args, ctx)?));
                }
                _ => {}
            }
            hot_kit_element_chain(el, method, args, ctx, wrap, "ObservedElement<Stateful<Div>>")
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        fn hot_kit_dispatch_scrollable_stateful(
            el: #kit::Stateful<#kit::Div>,
            axis: HotScrollAxis,
            method: &str,
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String> {
            use #kit::TestSupportExt as _;
            let node = |k: KitNode| {
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(k),
                )))
            };
            match method {
                "test_support" => return node(KitNode::ScrollableAccessible(el.test_support(), axis)),
                "tooltip" => {
                    return node(KitNode::ScrollableStateful(apply_tooltip_on_stateful(el, args, ctx)?, axis));
                }
                "overflow_y_scrollbar" => return node(KitNode::ScrollableStateful(el, HotScrollAxis::Y)),
                "overflow_x_scrollbar" => return node(KitNode::ScrollableStateful(el, HotScrollAxis::X)),
                "overflow_scrollbar" => return node(KitNode::ScrollableStateful(el, HotScrollAxis::Both)),
                _ => {}
            }
            hot_kit_element_chain(el, method, args, ctx, move |el| KitNode::ScrollableStateful(el, axis), "Scrollable")
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        fn hot_kit_dispatch_scrollable_div(
            el: #kit::Div,
            axis: HotScrollAxis,
            method: &str,
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String> {
            use #kit::InteractiveElement as _;
            let wrap = move |el| KitNode::ScrollableDiv(el, axis);
            let node = |k: KitNode| {
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(k),
                )))
            };
            if method == "id" {
                let id = hot_arg_id(&args, "id")?;
                return node(KitNode::ScrollableStateful(el.id(id), axis));
            }
            let el = match apply_styled_method(el, method, &args)? {
                ::std::result::Result::Ok(el) => return node(wrap(el)),
                ::std::result::Result::Err(el) => el,
            };
            let (el, args) = match apply_parent_method(el, method, args)? {
                ::std::result::Result::Ok(el) => return node(wrap(el)),
                ::std::result::Result::Err(pair) => pair,
            };
            match apply_interactive_method(el, method, args, ctx)? {
                ::std::result::Result::Ok(el) => node(wrap(el)),
                ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                    "unknown method `.{method}()` on Scrollable"
                )),
            }
        }

        /// Styled, parent, interactive and stateful methods on an element wrapper.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        fn hot_kit_element_chain<T>(
            el: T,
            method: &str,
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
            wrap: impl Fn(T) -> KitNode,
            label: &str,
        ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String>
        where
            T: #kit::Styled
                + #kit::ParentElement
                + #kit::InteractiveElement
                + #kit::StatefulInteractiveElement,
        {
            let node = |el: T| {
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(wrap(el)),
                )))
            };
            let el = match apply_styled_method(el, method, &args)? {
                ::std::result::Result::Ok(el) => return node(el),
                ::std::result::Result::Err(el) => el,
            };
            let (el, args) = match apply_parent_method(el, method, args)? {
                ::std::result::Result::Ok(el) => return node(el),
                ::std::result::Result::Err(pair) => pair,
            };
            let (el, args) = match apply_interactive_method(el, method, args, ctx)? {
                ::std::result::Result::Ok(el) => return node(el),
                ::std::result::Result::Err(pair) => pair,
            };
            match apply_stateful_method(el, method, args, ctx)? {
                ::std::result::Result::Ok(el) => node(el),
                ::std::result::Result::Err(_) => {
                    ::std::result::Result::Err(format!("unknown method `.{method}()` on {label}"))
                }
            }
        }

        /// `ContextMenu<E>`: styled and parent methods.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        fn hot_kit_dispatch_context_menu<E>(
            el: #kit::component::menu::ContextMenu<E>,
            method: &str,
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            wrap: impl Fn(#kit::component::menu::ContextMenu<E>) -> KitNode,
            label: &str,
        ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String>
        where
            E: #kit::ParentElement + #kit::Styled,
        {
            let node = |el| {
                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Custom(
                    ::std::boxed::Box::new(wrap(el)),
                )))
            };
            let el = match apply_styled_method(el, method, &args)? {
                ::std::result::Result::Ok(el) => return node(el),
                ::std::result::Result::Err(el) => el,
            };
            match apply_parent_method(el, method, args)? {
                ::std::result::Result::Ok(el) => node(el),
                ::std::result::Result::Err(_) => {
                    ::std::result::Result::Err(format!("unknown method `.{method}()` on {label}"))
                }
            }
        }
    }
}

/// `cx.theme()`, `Tooltip::new`, `h_flex` / `v_flex` and `Duration`.
fn setup(kit: &Path) -> TokenStream2 {
    quote! {
        // `cx.theme()` fallback snapshot + fields + `.is_dark()`
        table.register_fn("__cx::theme", |_args, ctx| {
            use #kit::component::ActiveTheme as _;
            let t = ctx.cx.theme();
            ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::opaque(
                HotKitTheme {
                    is_dark: t.is_dark(),
                    background: t.background,
                    foreground: t.foreground,
                    border: t.border,
                    muted: t.muted,
                    muted_foreground: t.muted_foreground,
                    primary: t.primary,
                    primary_foreground: t.primary_foreground,
                    secondary: t.secondary,
                    secondary_foreground: t.secondary_foreground,
                    accent: t.accent,
                    accent_foreground: t.accent_foreground,
                    danger: t.danger,
                    warning: t.warning,
                    success: t.success,
                    info: t.info,
                    popover: t.popover,
                    popover_foreground: t.popover_foreground,
                    ring: t.ring,
                    link: t.link,
                    selection: t.selection,
                    font_family: t.font_family.clone(),
                    mono_font_family: t.mono_font_family.clone(),
                    font_size: t.font_size,
                    mono_font_size: t.mono_font_size,
                },
            )))
        });
        table.register_fields::<HotKitTheme>(|t, field| {
            ::std::option::Option::Some(match field {
                "background" => hot_ui::HotVal::opaque(t.background),
                "foreground" => hot_ui::HotVal::opaque(t.foreground),
                "border" => hot_ui::HotVal::opaque(t.border),
                "muted" => hot_ui::HotVal::opaque(t.muted),
                "muted_foreground" => hot_ui::HotVal::opaque(t.muted_foreground),
                "primary" => hot_ui::HotVal::opaque(t.primary),
                "primary_foreground" => hot_ui::HotVal::opaque(t.primary_foreground),
                "secondary" => hot_ui::HotVal::opaque(t.secondary),
                "secondary_foreground" => hot_ui::HotVal::opaque(t.secondary_foreground),
                "accent" => hot_ui::HotVal::opaque(t.accent),
                "accent_foreground" => hot_ui::HotVal::opaque(t.accent_foreground),
                "danger" => hot_ui::HotVal::opaque(t.danger),
                "warning" => hot_ui::HotVal::opaque(t.warning),
                "success" => hot_ui::HotVal::opaque(t.success),
                "info" => hot_ui::HotVal::opaque(t.info),
                "popover" => hot_ui::HotVal::opaque(t.popover),
                "popover_foreground" => hot_ui::HotVal::opaque(t.popover_foreground),
                "ring" => hot_ui::HotVal::opaque(t.ring),
                "link" => hot_ui::HotVal::opaque(t.link),
                "selection" => hot_ui::HotVal::opaque(t.selection),
                "font_family" => hot_ui::HotVal::str(t.font_family.as_ref()),
                "mono_font_family" => hot_ui::HotVal::str(t.mono_font_family.as_ref()),
                "font_size" => hot_ui::HotVal::opaque(t.font_size),
                "mono_font_size" => hot_ui::HotVal::opaque(t.mono_font_size),
                _ => return ::std::option::Option::None,
            })
        });
        table.register_methods("HotKitTheme", &["is_dark"], |recv, method, _args, _ctx| {
            let ::std::option::Option::Some(t) = recv.downcast_opaque::<HotKitTheme>() else {
                return ::std::result::Result::Ok(::std::option::Option::None);
            };
            match method {
                "is_dark" => ::std::result::Result::Ok(::std::option::Option::Some(
                    hot_ui::RtVal::Data(hot_ui::HotVal::Bool(t.is_dark)),
                )),
                _ => ::std::result::Result::Ok(::std::option::Option::None),
            }
        });

        // `Tooltip::new(str)` + `.build(window, cx)`
        table.register_fn("Tooltip::new", |args, _ctx| {
            let s = args
                .first()
                .and_then(hot_ui::RtVal::as_str)
                .unwrap_or("")
                .to_string();
            ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::opaque(HotTooltip(
                #kit::SharedString::from(s),
            ))))
        });
        table.register_methods("HotTooltip", &["build"], |recv, method, _args, ctx| {
            let ::std::option::Option::Some(t) = recv.downcast_opaque::<HotTooltip>() else {
                return ::std::result::Result::Ok(::std::option::Option::None);
            };
            if method == "build" {
                let window = ctx.window.as_deref_mut().ok_or_else(|| {
                    "`Tooltip::build(window, cx)` requires `&mut Window`".to_string()
                })?;
                let view = #kit::component::tooltip::Tooltip::new(t.0.clone()).build(window, ctx.cx);
                return ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Data(
                    hot_ui::HotVal::opaque(view),
                )));
            }
            ::std::result::Result::Ok(::std::option::Option::None)
        });

        table.register_fn("h_flex", |_args, _ctx| {
            ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Div(#kit::component::h_flex())))
        });
        table.register_fn("v_flex", |_args, _ctx| {
            ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Div(#kit::component::v_flex())))
        });

        table.register_fn("Duration::from_millis", |args, _ctx| {
            let ms = args
                .first()
                .and_then(hot_ui::RtVal::as_hot)
                .and_then(hot_ui::HotVal::as_int)
                .and_then(|i| u64::try_from(i).ok())
                .ok_or_else(|| "`Duration::from_millis` expects a u64".to_string())?;
            ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::opaque(
                ::std::time::Duration::from_millis(ms),
            )))
        });
        table.register_fn("Duration::from_secs", |args, _ctx| {
            let s = args
                .first()
                .and_then(hot_ui::RtVal::as_hot)
                .and_then(hot_ui::HotVal::as_int)
                .and_then(|i| u64::try_from(i).ok())
                .ok_or_else(|| "`Duration::from_secs` expects a u64".to_string())?;
            ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::opaque(
                ::std::time::Duration::from_secs(s),
            )))
        });
    }
}
