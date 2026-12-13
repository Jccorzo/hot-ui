//! The `gpui-kit` half of the bridge: everything `bind_gpui_kit!` emits, plugged into the
//! `GpuiBackend` that `bind_gpui!` generates.

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::Path;

/// `HotKitTheme`, `HotTooltip` and `to_kit_size`.
pub(super) fn theme_and_helpers(gpui: &Path) -> TokenStream2 {
    quote! {
        /// Lightweight snapshot of `cx.theme()` fields exposed to interpreted views.
        #[derive(Clone)]
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub struct HotKitTheme {
            pub is_dark: bool,
            pub background: #gpui::Hsla,
            pub foreground: #gpui::Hsla,
            pub border: #gpui::Hsla,
            pub muted: #gpui::Hsla,
            pub muted_foreground: #gpui::Hsla,
            pub primary: #gpui::Hsla,
            pub primary_foreground: #gpui::Hsla,
            pub secondary: #gpui::Hsla,
            pub secondary_foreground: #gpui::Hsla,
            pub accent: #gpui::Hsla,
            pub accent_foreground: #gpui::Hsla,
            pub danger: #gpui::Hsla,
            pub warning: #gpui::Hsla,
            pub success: #gpui::Hsla,
            pub info: #gpui::Hsla,
            pub popover: #gpui::Hsla,
            pub popover_foreground: #gpui::Hsla,
            pub ring: #gpui::Hsla,
            pub link: #gpui::Hsla,
            pub selection: #gpui::Hsla,
            pub font_family: #gpui::SharedString,
            pub mono_font_family: #gpui::SharedString,
            pub font_size: #gpui::Pixels,
            pub mono_font_size: #gpui::Pixels,
        }

        /// Opaque carrier for `Tooltip::new(text)` inside `.tooltip(|window, cx| ...)`.
        #[derive(Clone)]
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub struct HotTooltip(pub #gpui::SharedString);

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_kit_size(
            v: &hot_ui::RtVal<GpuiBackend>,
        ) -> ::std::option::Option<#gpui::component::Size> {
            let h = v.as_hot()?;
            if let ::std::option::Option::Some(sz) = h.downcast_opaque::<#gpui::component::Size>() {
                return ::std::option::Option::Some(*sz);
            }
            if let hot_ui::HotVal::Enum { variant, .. } = h {
                return match &**variant {
                    "XSmall" => ::std::option::Option::Some(#gpui::component::Size::XSmall),
                    "Small" => ::std::option::Option::Some(#gpui::component::Size::Small),
                    "Medium" => ::std::option::Option::Some(#gpui::component::Size::Medium),
                    "Large" => ::std::option::Option::Some(#gpui::component::Size::Large),
                    _ => ::std::option::Option::None,
                };
            }
            ::std::option::Option::None
        }
    }
}

/// `HotScrollAxis`, `KitNode` and its node constructors.
pub(super) fn node_enum(gpui: &Path) -> TokenStream2 {
    quote! {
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

        /// `gpui-kit` custom nodes (`ObservedElement<Stateful<Div>>`, `Scrollable<...>`,
        /// `Button`, `Icon`, `Checkbox`, `DialogFooter`, `StatusBar`, `Alert`) plugged into
        /// `BuiltNode::Custom`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub enum KitNode {
            AccessibleStatefulDiv(#gpui::base::ObservedElement<#gpui::Stateful<#gpui::Div>>),
            ScrollableAccessible(
                #gpui::base::ObservedElement<#gpui::Stateful<#gpui::Div>>,
                HotScrollAxis,
            ),
            ScrollableStateful(#gpui::Stateful<#gpui::Div>, HotScrollAxis),
            ScrollableDiv(#gpui::Div, HotScrollAxis),
            Button(#gpui::component::button::Button),
            Icon(#gpui::component::Icon),
            Checkbox(#gpui::component::checkbox::Checkbox),
            DialogFooter(#gpui::component::dialog::DialogFooter),
            StatusBar(#gpui::component::status_bar::StatusBar),
            Alert(#gpui::component::alert::Alert),
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl KitNode {
            /// Wraps a `gpui_kit::component::Icon` into a `BuiltNode` so interpreted views can
            /// chain `.small()`, `.xsmall()`, `.text_color(...)`, or pass it to `Button::icon(...)`.
            pub fn icon_node(icon: #gpui::component::Icon) -> BuiltNode {
                BuiltNode::Custom(::std::boxed::Box::new(KitNode::Icon(icon)))
            }

            /// Wraps a `gpui_kit::component::button::Button` into a `BuiltNode`.
            pub fn button_node(btn: #gpui::component::button::Button) -> BuiltNode {
                BuiltNode::Custom(::std::boxed::Box::new(KitNode::Button(btn)))
            }

            /// Wraps a `gpui_kit::component::checkbox::Checkbox` into a `BuiltNode`.
            pub fn checkbox_node(cb: #gpui::component::checkbox::Checkbox) -> BuiltNode {
                BuiltNode::Custom(::std::boxed::Box::new(KitNode::Checkbox(cb)))
            }

            /// Wraps a `gpui_kit::component::dialog::DialogFooter` into a `BuiltNode`.
            pub fn dialog_footer_node(f: #gpui::component::dialog::DialogFooter) -> BuiltNode {
                BuiltNode::Custom(::std::boxed::Box::new(KitNode::DialogFooter(f)))
            }

            /// Wraps a `gpui_kit::component::status_bar::StatusBar` into a `BuiltNode`.
            pub fn status_bar_node(bar: #gpui::component::status_bar::StatusBar) -> BuiltNode {
                BuiltNode::Custom(::std::boxed::Box::new(KitNode::StatusBar(bar)))
            }

            /// Wraps a `gpui_kit::component::alert::Alert` into a `BuiltNode`.
            pub fn alert_node(alert: #gpui::component::alert::Alert) -> BuiltNode {
                BuiltNode::Custom(::std::boxed::Box::new(KitNode::Alert(alert)))
            }
        }
    }
}

/// `.tooltip(..)` on stateful elements.
pub(super) fn tooltip_helper(gpui: &Path) -> TokenStream2 {
    quote! {
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        fn apply_tooltip_on_stateful<T: #gpui::StatefulInteractiveElement>(
            el: T,
            mut args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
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
                        match hot_ui::dispatch::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        ) {
                            ::std::result::Result::Ok(val) => {
                                if let ::std::option::Option::Some(view) =
                                    val.downcast::<#gpui::AnyView>()
                                {
                                    view
                                } else if let ::std::option::Option::Some(t) =
                                    val.downcast::<HotTooltip>()
                                {
                                    #gpui::component::tooltip::Tooltip::new(t.0).build(window, cx)
                                } else if let ::std::option::Option::Some(s) = val.as_str() {
                                    #gpui::component::tooltip::Tooltip::new(
                                        #gpui::SharedString::from(s.to_string()),
                                    )
                                    .build(window, cx)
                                } else {
                                    #gpui::component::tooltip::Tooltip::new("").build(window, cx)
                                }
                            }
                            ::std::result::Result::Err(_) => {
                                #gpui::component::tooltip::Tooltip::new("").build(window, cx)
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
                        #gpui::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
                    }))
                }
            }
        }
    }
}

/// `impl HotCustomNode for KitNode`.
pub(super) fn custom_node_impl(gpui: &Path) -> TokenStream2 {
    quote! {
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl HotCustomNode for KitNode {
            fn into_any_element(self: ::std::boxed::Box<Self>) -> #gpui::AnyElement {
                use #gpui::component::scroll::ScrollableElement as _;
                use #gpui::IntoElement as _;
                match *self {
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
                    KitNode::Button(b) => b.into_any_element(),
                    KitNode::Icon(i) => i.into_any_element(),
                    KitNode::Checkbox(c) => c.into_any_element(),
                    KitNode::DialogFooter(f) => f.into_any_element(),
                    KitNode::StatusBar(s) => s.into_any_element(),
                    KitNode::Alert(a) => a.into_any_element(),
                }
            }

            fn into_boxed_any(
                self: ::std::boxed::Box<Self>,
            ) -> ::std::boxed::Box<dyn ::std::any::Any> {
                self
            }

            fn apply_method(
                self: ::std::boxed::Box<Self>,
                method: &str,
                mut args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
                ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
            ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String> {
                use #gpui::component::button::ButtonVariants as _;
                use #gpui::component::{Disableable as _, Selectable as _, Sizable as _};
                use #gpui::{InteractiveElement as _, TestSupportExt as _};
                use hot_ui::UiBackend as _;

                match *self {
                    KitNode::AccessibleStatefulDiv(el) => {
                        match method {
                            "test_support" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::AccessibleStatefulDiv(el),
                                    )),
                                ));
                            }
                            "tooltip" => {
                                let next = apply_tooltip_on_stateful(el, args, ctx)?;
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::AccessibleStatefulDiv(next),
                                    )),
                                ));
                            }
                            "overflow_y_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el, HotScrollAxis::Y),
                                    )),
                                ));
                            }
                            "overflow_x_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el, HotScrollAxis::X),
                                    )),
                                ));
                            }
                            "overflow_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el, HotScrollAxis::Both),
                                    )),
                                ));
                            }
                            _ => {}
                        }
                        let el = match apply_styled_method(el, method, &args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::AccessibleStatefulDiv(el),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(el) => el,
                        };
                        let (el, args) = match apply_parent_method(el, method, args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::AccessibleStatefulDiv(el),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        let (el, args) = match apply_interactive_method(el, method, args, ctx)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::AccessibleStatefulDiv(el),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        match apply_stateful_method(el, method, args, ctx)? {
                            ::std::result::Result::Ok(el) => ::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::AccessibleStatefulDiv(el),
                                ))),
                            ),
                            ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                                "unknown method `.{method}()` on ObservedElement<Stateful<Div>>"
                            )),
                        }
                    }
                    KitNode::ScrollableAccessible(el, axis) => {
                        match method {
                            "test_support" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el, axis),
                                    )),
                                ));
                            }
                            "tooltip" => {
                                let next = apply_tooltip_on_stateful(el, args, ctx)?;
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(next, axis),
                                    )),
                                ));
                            }
                            "overflow_y_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el, HotScrollAxis::Y),
                                    )),
                                ));
                            }
                            "overflow_x_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el, HotScrollAxis::X),
                                    )),
                                ));
                            }
                            "overflow_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el, HotScrollAxis::Both),
                                    )),
                                ));
                            }
                            _ => {}
                        }
                        let el = match apply_styled_method(el, method, &args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el, axis),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(el) => el,
                        };
                        let (el, args) = match apply_parent_method(el, method, args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el, axis),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        let (el, args) = match apply_interactive_method(el, method, args, ctx)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el, axis),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        match apply_stateful_method(el, method, args, ctx)? {
                            ::std::result::Result::Ok(el) => ::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableAccessible(el, axis),
                                ))),
                            ),
                            ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                                "unknown method `.{method}()` on Scrollable"
                            )),
                        }
                    }
                    KitNode::ScrollableStateful(el, axis) => {
                        match method {
                            "test_support" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el.test_support(), axis),
                                    )),
                                ));
                            }
                            "tooltip" => {
                                let next = apply_tooltip_on_stateful(el, args, ctx)?;
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableStateful(next, axis),
                                    )),
                                ));
                            }
                            "overflow_y_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableStateful(el, HotScrollAxis::Y),
                                    )),
                                ));
                            }
                            "overflow_x_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableStateful(el, HotScrollAxis::X),
                                    )),
                                ));
                            }
                            "overflow_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableStateful(el, HotScrollAxis::Both),
                                    )),
                                ));
                            }
                            _ => {}
                        }
                        let el = match apply_styled_method(el, method, &args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableStateful(el, axis),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(el) => el,
                        };
                        let (el, args) = match apply_parent_method(el, method, args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableStateful(el, axis),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        let (el, args) = match apply_interactive_method(el, method, args, ctx)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableStateful(el, axis),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        match apply_stateful_method(el, method, args, ctx)? {
                            ::std::result::Result::Ok(el) => ::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableStateful(el, axis),
                                ))),
                            ),
                            ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                                "unknown method `.{method}()` on Scrollable"
                            )),
                        }
                    }
                    KitNode::ScrollableDiv(el, axis) => {
                        if method == "id" {
                            let id = args
                                .first()
                                .and_then(to_element_id)
                                .ok_or_else(|| "`.id()` expects an ElementId".to_string())?;
                            return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableStateful(el.id(id), axis),
                                )),
                            ));
                        }
                        let el = match apply_styled_method(el, method, &args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableDiv(el, axis),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(el) => el,
                        };
                        let (el, args) = match apply_parent_method(el, method, args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableDiv(el, axis),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        match apply_interactive_method(el, method, args, ctx)? {
                            ::std::result::Result::Ok(el) => ::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableDiv(el, axis),
                                ))),
                            ),
                            ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                                "unknown method `.{method}()` on Scrollable"
                            )),
                        }
                    }
                    KitNode::Button(btn) => {
                        let btn = match apply_styled_method(btn, method, &args)? {
                            ::std::result::Result::Ok(b) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    KitNode::button_node(b),
                                ));
                            }
                            ::std::result::Result::Err(b) => b,
                        };
                        let (btn, mut args) = match apply_parent_method(btn, method, args)? {
                            ::std::result::Result::Ok(b) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    KitNode::button_node(b),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        let next = match method {
                            "primary" => btn.primary(),
                            "secondary" => btn.secondary(),
                            "danger" => btn.danger(),
                            "warning" => btn.warning(),
                            "success" => btn.success(),
                            "info" => btn.info(),
                            "ghost" => btn.ghost(),
                            "link" => btn.link(),
                            "text" => btn.text(),
                            "outline" => btn.outline(),
                            "xsmall" => btn.xsmall(),
                            "small" => btn.small(),
                            "medium" => btn.with_size(#gpui::component::Size::Medium),
                            "large" => btn.large(),
                            "with_size" => {
                                let sz = args
                                    .first()
                                    .and_then(to_kit_size)
                                    .ok_or_else(|| "`Button::with_size` expects Size".to_string())?;
                                btn.with_size(sz)
                            }
                            "compact" => btn.compact(),
                            "selected" => {
                                let s = args.first().and_then(hot_ui::RtVal::as_bool).unwrap_or(true);
                                btn.selected(s)
                            }
                            "disabled" => {
                                let d = args.first().and_then(hot_ui::RtVal::as_bool).unwrap_or(true);
                                btn.disabled(d)
                            }
                            "loading" => {
                                let l = args.first().and_then(hot_ui::RtVal::as_bool).unwrap_or(true);
                                btn.loading(l)
                            }
                            "toggled" => {
                                let t = args.first().and_then(hot_ui::RtVal::as_bool).unwrap_or(true);
                                btn.toggled(t)
                            }
                            "dropdown_caret" => {
                                let c = args.first().and_then(hot_ui::RtVal::as_bool).unwrap_or(true);
                                btn.dropdown_caret(c)
                            }
                            "label" => {
                                let s = args
                                    .first()
                                    .and_then(hot_ui::RtVal::as_str)
                                    .ok_or_else(|| "`Button::label` expects string".to_string())?;
                                btn.label(#gpui::SharedString::from(s.to_string()))
                            }
                            "tooltip" => {
                                let s = args
                                    .first()
                                    .and_then(hot_ui::RtVal::as_str)
                                    .ok_or_else(|| "`Button::tooltip` expects string".to_string())?;
                                btn.tooltip(#gpui::SharedString::from(s.to_string()))
                            }
                            "accessibility_label" | "aria_label" => {
                                let s = args
                                    .first()
                                    .and_then(hot_ui::RtVal::as_str)
                                    .ok_or_else(|| "`Button::accessibility_label` expects string".to_string())?;
                                btn.accessibility_label(#gpui::SharedString::from(s.to_string()))
                            }
                            "accessibility_id" => {
                                let s = args
                                    .first()
                                    .and_then(hot_ui::RtVal::as_str)
                                    .ok_or_else(|| "`Button::accessibility_id` expects string".to_string())?;
                                btn.accessibility_id(#gpui::SharedString::from(s.to_string()))
                            }
                            "role" => {
                                let r = args
                                    .first()
                                    .and_then(to_role)
                                    .ok_or_else(|| "`Button::role` expects Role".to_string())?;
                                btn.role(r)
                            }
                            "icon" => {
                                let arg = args
                                    .into_iter()
                                    .next()
                                    .ok_or_else(|| "`Button::icon` expects Icon".to_string())?;
                                match arg {
                                    hot_ui::RtVal::Node(BuiltNode::Custom(custom)) => {
                                        let boxed = custom.into_boxed_any();
                                        if let ::std::result::Result::Ok(kit) = boxed.downcast::<KitNode>() {
                                            if let KitNode::Icon(ic) = *kit {
                                                btn.icon(ic)
                                            } else {
                                                return ::std::result::Result::Err(
                                                    "`Button::icon` expects an Icon".to_string(),
                                                );
                                            }
                                        } else {
                                            return ::std::result::Result::Err(
                                                "`Button::icon` expects an Icon".to_string(),
                                            );
                                        }
                                    }
                                    hot_ui::RtVal::Data(h) => {
                                        if let ::std::option::Option::Some(ic) =
                                            h.downcast_opaque::<#gpui::component::Icon>()
                                        {
                                            btn.icon(ic.clone())
                                        } else {
                                            let backend = ctx.backend.clone();
                                            let res = backend.host().call_method(
                                                &h,
                                                "icon",
                                                ::std::vec::Vec::new(),
                                                ctx,
                                            )?;
                                            if let ::std::option::Option::Some(
                                                hot_ui::RtVal::Node(BuiltNode::Custom(custom)),
                                            ) = res
                                            {
                                                let boxed = custom.into_boxed_any();
                                                if let ::std::result::Result::Ok(kit) =
                                                    boxed.downcast::<KitNode>()
                                                {
                                                    if let KitNode::Icon(ic) = *kit {
                                                        btn.icon(ic)
                                                    } else {
                                                        return ::std::result::Result::Err(
                                                            "`Button::icon` expects an Icon".to_string(),
                                                        );
                                                    }
                                                } else {
                                                    return ::std::result::Result::Err(
                                                        "`Button::icon` expects an Icon".to_string(),
                                                    );
                                                }
                                            } else {
                                                return ::std::result::Result::Err(
                                                    "`Button::icon` expects an Icon".to_string(),
                                                );
                                            }
                                        }
                                    }
                                    _ => {
                                        return ::std::result::Result::Err(
                                            "`Button::icon` expects an Icon".to_string(),
                                        );
                                    }
                                }
                            }
                            "on_click" => {
                                let hot_ui::RtVal::Closure(cl) = args
                                    .into_iter()
                                    .next()
                                    .ok_or_else(|| "`Button::on_click` expects a closure".to_string())?
                                else {
                                    return ::std::result::Result::Err(
                                        "`Button::on_click` expects a closure".to_string(),
                                    );
                                };
                                let backend = ctx.backend.clone();
                                btn.on_click(move |_ev, window, cx| {
                                    let call_args = match cl.arity() {
                                        0 => ::std::vec::Vec::new(),
                                        1 => vec![hot_ui::RtVal::Data(hot_ui::HotVal::Unit)],
                                        2 => vec![hot_ui::RtVal::Window, hot_ui::RtVal::Cx],
                                        _ => vec![
                                            hot_ui::RtVal::Data(hot_ui::HotVal::Unit),
                                            hot_ui::RtVal::Window,
                                            hot_ui::RtVal::Cx,
                                        ],
                                    };
                                    let _ = hot_ui::dispatch::invoke_event_closure(
                                        &backend,
                                        &cl,
                                        call_args,
                                        ::std::option::Option::Some(window),
                                        cx,
                                    );
                                })
                            }
                            _ => {
                                return ::std::result::Result::Err(format!(
                                    "unknown method `.{method}()` on Button"
                                ));
                            }
                        };
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::button_node(next)))
                    }
                    KitNode::Icon(ic) => {
                        let ic = match apply_styled_method(ic, method, &args)? {
                            ::std::result::Result::Ok(i) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    KitNode::icon_node(i),
                                ));
                            }
                            ::std::result::Result::Err(i) => i,
                        };
                        let next = match method {
                            "xsmall" => ic.xsmall(),
                            "small" => ic.small(),
                            "medium" => ic.with_size(#gpui::component::Size::Medium),
                            "large" => ic.large(),
                            "with_size" => {
                                let sz = args
                                    .first()
                                    .and_then(to_kit_size)
                                    .ok_or_else(|| "`Icon::with_size` expects Size".to_string())?;
                                ic.with_size(sz)
                            }
                            _ => {
                                return ::std::result::Result::Err(format!(
                                    "unknown method `.{method}()` on Icon"
                                ));
                            }
                        };
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::icon_node(next)))
                    }
                    KitNode::Checkbox(cb) => {
                        let cb = match apply_styled_method(cb, method, &args)? {
                            ::std::result::Result::Ok(c) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    KitNode::checkbox_node(c),
                                ));
                            }
                            ::std::result::Result::Err(c) => c,
                        };
                        let next = match method {
                            "label" => {
                                let s = args
                                    .first()
                                    .and_then(hot_ui::RtVal::as_str)
                                    .ok_or_else(|| "`Checkbox::label` expects string".to_string())?;
                                cb.label(#gpui::SharedString::from(s.to_string()))
                            }
                            "checked" => {
                                let b = args.first().and_then(hot_ui::RtVal::as_bool).unwrap_or(false);
                                cb.checked(b)
                            }
                            "disabled" => {
                                let b = args.first().and_then(hot_ui::RtVal::as_bool).unwrap_or(true);
                                cb.disabled(b)
                            }
                            "accessibility_label" | "aria_label" => {
                                let s = args
                                    .first()
                                    .and_then(hot_ui::RtVal::as_str)
                                    .ok_or_else(|| {
                                        "`Checkbox::accessibility_label` expects string".to_string()
                                    })?;
                                cb.accessibility_label(#gpui::SharedString::from(s.to_string()))
                            }
                            "on_click" => {
                                let hot_ui::RtVal::Closure(cl) = args
                                    .into_iter()
                                    .next()
                                    .ok_or_else(|| {
                                        "`Checkbox::on_click` expects a closure".to_string()
                                    })?
                                else {
                                    return ::std::result::Result::Err(
                                        "`Checkbox::on_click` expects a closure".to_string(),
                                    );
                                };
                                let backend = ctx.backend.clone();
                                cb.on_click(move |checked, window, cx| {
                                    let call_args = match cl.arity() {
                                        0 => ::std::vec::Vec::new(),
                                        1 => vec![hot_ui::RtVal::Data(hot_ui::HotVal::Bool(*checked))],
                                        2 => vec![
                                            hot_ui::RtVal::Data(hot_ui::HotVal::Bool(*checked)),
                                            hot_ui::RtVal::Cx,
                                        ],
                                        _ => vec![
                                            hot_ui::RtVal::Data(hot_ui::HotVal::Bool(*checked)),
                                            hot_ui::RtVal::Window,
                                            hot_ui::RtVal::Cx,
                                        ],
                                    };
                                    let _ = hot_ui::dispatch::invoke_event_closure(
                                        &backend,
                                        &cl,
                                        call_args,
                                        ::std::option::Option::Some(window),
                                        cx,
                                    );
                                })
                            }
                            _ => {
                                return ::std::result::Result::Err(format!(
                                    "unknown method `.{method}()` on Checkbox"
                                ));
                            }
                        };
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::checkbox_node(next)))
                    }
                    KitNode::DialogFooter(footer) => {
                        let footer = match apply_styled_method(footer, method, &args)? {
                            ::std::result::Result::Ok(f) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    KitNode::dialog_footer_node(f),
                                ));
                            }
                            ::std::result::Result::Err(f) => f,
                        };
                        match apply_parent_method(footer, method, args)? {
                            ::std::result::Result::Ok(f) => ::std::result::Result::Ok(
                                hot_ui::RtVal::Node(KitNode::dialog_footer_node(f)),
                            ),
                            ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                                "unknown method `.{method}()` on DialogFooter"
                            )),
                        }
                    }
                    KitNode::StatusBar(bar) => {
                        match method {
                            "left" => {
                                let arg = args
                                    .into_iter()
                                    .next()
                                    .ok_or_else(|| "`StatusBar::left` expects 1 element".to_string())?;
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    KitNode::status_bar_node(bar.left(rt_to_any_element(arg)?)),
                                ));
                            }
                            "right" => {
                                let arg = args
                                    .into_iter()
                                    .next()
                                    .ok_or_else(|| "`StatusBar::right` expects 1 element".to_string())?;
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    KitNode::status_bar_node(bar.right(rt_to_any_element(arg)?)),
                                ));
                            }
                            _ => {}
                        }
                        match apply_styled_method(bar, method, &args)? {
                            ::std::result::Result::Ok(b) => ::std::result::Result::Ok(
                                hot_ui::RtVal::Node(KitNode::status_bar_node(b)),
                            ),
                            ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                                "unknown method `.{method}()` on StatusBar"
                            )),
                        }
                    }
                    KitNode::Alert(alert) => {
                        let alert = match apply_styled_method(alert, method, &args)? {
                            ::std::result::Result::Ok(a) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    KitNode::alert_node(a),
                                ));
                            }
                            ::std::result::Result::Err(a) => a,
                        };
                        let next = match method {
                            "title" => {
                                let s = args
                                    .first()
                                    .and_then(hot_ui::RtVal::as_str)
                                    .ok_or_else(|| "`Alert::title` expects string".to_string())?;
                                alert.title(#gpui::SharedString::from(s.to_string()))
                            }
                            _ => {
                                return ::std::result::Result::Err(format!(
                                    "unknown method `.{method}()` on Alert"
                                ));
                            }
                        };
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::alert_node(next)))
                    }
                }
            }
        }
    }
}

/// `install_gpui_kit_extensions`: node transitions, `cx.theme()` and constructors.
pub(super) fn install(gpui: &Path) -> TokenStream2 {
    quote! {
        /// Installs `gpui-kit` node transitions (`.test_support()`, `.tooltip()`,
        /// `.overflow_*_scrollbar()`), `cx.theme()` fallback fields, and constructors
        /// (`Button::new`, `Checkbox::new`, `DialogFooter::new`, `StatusBar::new`, `Alert::info`,
        /// `Tooltip::new`, `h_flex`, `v_flex`) into `GpuiBackend`. Idempotent.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn install_gpui_kit_extensions() {
            static ONCE: ::std::sync::Once = ::std::sync::Once::new();
            ONCE.call_once(|| {
                use #gpui::component::scroll::ScrollableElement as _;
                use #gpui::component::ActiveTheme as _;
                use #gpui::TestSupportExt as _;

                register_node_transition(::std::sync::Arc::new(|node, method, args, ctx| {
                    match (node, method) {
                        (BuiltNode::StatefulDiv(s), "test_support") => {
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
                        (BuiltNode::StatefulDiv(s), "overflow_y_scrollbar") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableStateful(s, HotScrollAxis::Y),
                                ))),
                            ))
                        }
                        (BuiltNode::StatefulDiv(s), "overflow_x_scrollbar") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableStateful(s, HotScrollAxis::X),
                                ))),
                            ))
                        }
                        (BuiltNode::StatefulDiv(s), "overflow_scrollbar") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableStateful(s, HotScrollAxis::Both),
                                ))),
                            ))
                        }
                        (BuiltNode::Div(d), "overflow_y_scrollbar") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableDiv(d, HotScrollAxis::Y),
                                ))),
                            ))
                        }
                        (BuiltNode::Div(d), "overflow_x_scrollbar") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableDiv(d, HotScrollAxis::X),
                                ))),
                            ))
                        }
                        (BuiltNode::Div(d), "overflow_scrollbar") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableDiv(d, HotScrollAxis::Both),
                                ))),
                            ))
                        }
                        (other, _) => {
                            ::std::result::Result::Ok(::std::result::Result::Err((other, args)))
                        }
                    }
                }));

                register_host_setup(|table| {
                    // `cx.theme()` fallback snapshot + fields + `.is_dark()`
                    table.register_fn("__cx::theme", |_args, ctx| {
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
                        let ::std::option::Option::Some(t) = recv.downcast_opaque::<HotKitTheme>()
                        else {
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
                        ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::opaque(
                            HotTooltip(#gpui::SharedString::from(s)),
                        )))
                    });
                    table.register_methods("HotTooltip", &["build"], |recv, method, _args, ctx| {
                        let ::std::option::Option::Some(t) = recv.downcast_opaque::<HotTooltip>()
                        else {
                            return ::std::result::Result::Ok(::std::option::Option::None);
                        };
                        if method == "build" {
                            let window = ctx.window.as_deref_mut().ok_or_else(|| {
                                "`Tooltip::build(window, cx)` requires `&mut Window`".to_string()
                            })?;
                            let view = #gpui::component::tooltip::Tooltip::new(t.0.clone())
                                .build(window, ctx.cx);
                            return ::std::result::Result::Ok(::std::option::Option::Some(
                                hot_ui::RtVal::Data(hot_ui::HotVal::opaque(view)),
                            ));
                        }
                        ::std::result::Result::Ok(::std::option::Option::None)
                    });

                    table.register_fn("Button::new", |args, _ctx| {
                        let id = args
                            .first()
                            .and_then(to_element_id)
                            .ok_or_else(|| "`Button::new(id)` expects an ElementId".to_string())?;
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::button_node(
                            #gpui::component::button::Button::new(id),
                        )))
                    });
                    table.register_fn("Checkbox::new", |args, _ctx| {
                        let id = args
                            .first()
                            .and_then(to_element_id)
                            .ok_or_else(|| "`Checkbox::new(id)` expects an ElementId".to_string())?;
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::checkbox_node(
                            #gpui::component::checkbox::Checkbox::new(id),
                        )))
                    });
                    table.register_fn("DialogFooter::new", |_args, _ctx| {
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::dialog_footer_node(
                            #gpui::component::dialog::DialogFooter::new(),
                        )))
                    });
                    table.register_fn("StatusBar::new", |_args, _ctx| {
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::status_bar_node(
                            #gpui::component::status_bar::StatusBar::new(),
                        )))
                    });
                    table.register_fn("Alert::info", |args, _ctx| {
                        let id = args
                            .first()
                            .and_then(to_element_id)
                            .ok_or_else(|| "`Alert::info(id, message)` expects ElementId".to_string())?;
                        let msg = args
                            .get(1)
                            .and_then(hot_ui::RtVal::as_str)
                            .ok_or_else(|| "`Alert::info(id, message)` expects string".to_string())?;
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::alert_node(
                            #gpui::component::alert::Alert::info(
                                id,
                                #gpui::SharedString::from(msg.to_string()),
                            ),
                        )))
                    });
                    table.register_fn("h_flex", |_args, _ctx| {
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Div(
                            #gpui::component::h_flex(),
                        )))
                    });
                    table.register_fn("v_flex", |_args, _ctx| {
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Div(
                            #gpui::component::v_flex(),
                        )))
                    });
                });
            });
        }
    }
}
