//! The `gpui-kit` half of the bridge: everything `bind_gpui_kit!` emits, plugged into the
//! `GpuiBackend` that `bind_gpui!` generates.
//!
//! Each area (`base`, `inputs`, `navigation`, `display`, `overlays`) returns a [`KitPart`]: its
//! `KitNode` variants, their dispatch functions, the host functions it registers and the names
//! it adds to the "did you mean" hints. [`expand`] assembles the parts into one `KitNode` enum,
//! one `HotCustomNode` impl and one `install_gpui_kit_extensions`.
//!
//! A widget is described once with [`widget`]: its own methods first, then the trait families
//! it implements ([`Family`]), each dispatched by one generic helper shared by every widget.

use proc_macro2::{Span, TokenStream as TokenStream2};
use quote::quote;
use syn::{Ident, Path};

mod base;
mod display;
mod inputs;
mod navigation;
mod overlays;

/// What one area of the kit bridge contributes.
#[derive(Default)]
pub(super) struct KitPart {
    /// `KitNode` variants (`Switch(..),`).
    pub variants: TokenStream2,
    /// Items inside `impl KitNode { .. }` (the `*_node` constructors).
    pub ctors: TokenStream2,
    /// Arms of `HotCustomNode::into_any_element`.
    pub into_any: TokenStream2,
    /// Arms of `HotCustomNode::apply_method`.
    pub dispatch: TokenStream2,
    /// Arms of `HotCustomNode::type_name` (`KitNode::X(..) => "Label",`).
    pub type_names: TokenStream2,
    /// Free items (dispatch functions, helper types, converters).
    pub items: TokenStream2,
    /// Statements run inside `register_host_setup(|table| { .. })`.
    pub setup: TokenStream2,
    /// Arms of the node transition (`(BuiltNode::Div(d), "method") => ..`).
    pub transitions: TokenStream2,
    /// The methods those arms intercept.
    pub transition_methods: Vec<&'static str>,
    /// Arms of `HotCustomNode::apply_method_in_place` (`KitNode::X(el) => ..`).
    pub in_place: TokenStream2,
    /// Arms of `HotCustomNode::apply_method_args` (`KitNode::X(el) => ..`).
    pub in_place_args: TokenStream2,
    /// Arms of `HotCustomNode::style_mut` (`KitNode::X(el) => Some(..)`).
    pub style_mut: TokenStream2,
    /// Method names for hints.
    pub methods: Vec<&'static str>,
    /// Function paths for hints.
    pub fns: Vec<&'static str>,
}

impl KitPart {
    pub fn merge(&mut self, other: KitPart) {
        self.variants.extend(other.variants);
        self.ctors.extend(other.ctors);
        self.into_any.extend(other.into_any);
        self.dispatch.extend(other.dispatch);
        self.type_names.extend(other.type_names);
        self.items.extend(other.items);
        self.setup.extend(other.setup);
        self.transitions.extend(other.transitions);
        self.transition_methods.extend(other.transition_methods);
        self.in_place.extend(other.in_place);
        self.in_place_args.extend(other.in_place_args);
        self.style_mut.extend(other.style_mut);
        self.methods.extend(other.methods);
        self.fns.extend(other.fns);
    }
}

/// A trait family a widget implements, dispatched by one shared generic helper.
#[derive(Clone, Copy)]
pub(super) enum Family {
    /// `gpui::Styled` (`apply_styled_method`).
    Styled,
    /// `gpui::ParentElement` (`apply_parent_method`).
    Parent,
    /// `Sizable` (`xsmall / small / medium / large / with_size`).
    Sizable,
    /// `Disableable` (`disabled`).
    Disableable,
    /// `Selectable` (`selected`).
    Selectable,
    /// `ButtonVariants` (`primary / secondary / danger / ... / text`).
    ButtonVariants,
    /// `ToggleVariants` (`ghost / outline`).
    ToggleVariants,
    /// `gpui::InteractiveElement` (`apply_interactive_method`).
    Interactive,
    /// `gpui::StatefulInteractiveElement` (`apply_stateful_method`).
    Stateful,
}

impl Family {
    fn methods(self) -> &'static [&'static str] {
        match self {
            // The styled and element families are already listed by the core bridge.
            Family::Styled | Family::Parent | Family::Interactive | Family::Stateful => &[],
            Family::Sizable => &["xsmall", "small", "medium", "large", "with_size"],
            Family::Disableable => &["disabled"],
            Family::Selectable => &["selected"],
            Family::ButtonVariants => &[
                "primary",
                "secondary",
                "danger",
                "warning",
                "success",
                "info",
                "ghost",
                "link",
                "text",
            ],
            Family::ToggleVariants => &["ghost", "outline"],
        }
    }
}

/// One widget binding.
pub(super) struct Widget<'a> {
    /// The `KitNode` variant (`Switch`).
    pub variant: &'a str,
    /// The `KitNode::*_node` constructor (`switch_node`).
    pub ctor: &'a str,
    /// The widget type (`gpui_kit::component::switch::Switch`).
    pub ty: TokenStream2,
    /// A builder value that is not an element (a menu item, a notification): used as a child
    /// it renders a visible error instead.
    pub not_element: bool,
    /// The name in "unknown method" messages (`Switch`).
    pub label: &'a str,
    /// Trait families, tried in this order after the widget's own methods.
    pub families: &'a [Family],
    /// The widget's own methods: `"name" => expr_of_widget_type,` arms. Inside them `el` is the
    /// widget, `method`, `args` (`Vec<RtVal>`) and `ctx` are in scope.
    pub arms: TokenStream2,
    /// The widget's own method names (for hints).
    pub methods: &'a [&'static str],
}

pub(super) fn ident(s: &str) -> Ident {
    Ident::new(s, Span::call_site())
}

/// Wraps a widget value of `variant` back into an interpreted node.
pub(super) fn wrap(variant: &str) -> TokenStream2 {
    let v = ident(variant);
    quote! { hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(KitNode::#v(el)))) }
}

/// The shared trait-family chain: each helper either handles `method` (and the widget is
/// returned re-wrapped) or hands the widget back for the next one.
pub(super) fn family_chain(variant: &str, label: &str, families: &[Family]) -> TokenStream2 {
    let wrapped = wrap(variant);
    let mut out = TokenStream2::new();
    for f in families {
        let step = match f {
            Family::Styled => quote! {
                let el = match apply_styled_method(el, method, &args)? {
                    ::std::result::Result::Ok(el) => return ::std::result::Result::Ok(#wrapped),
                    ::std::result::Result::Err(el) => el,
                };
            },
            Family::Sizable => quote! {
                let el = match hot_kit_sizable(el, method, &args)? {
                    ::std::result::Result::Ok(el) => return ::std::result::Result::Ok(#wrapped),
                    ::std::result::Result::Err(el) => el,
                };
            },
            Family::Disableable => quote! {
                let el = match hot_kit_disableable(el, method, &args)? {
                    ::std::result::Result::Ok(el) => return ::std::result::Result::Ok(#wrapped),
                    ::std::result::Result::Err(el) => el,
                };
            },
            Family::Selectable => quote! {
                let el = match hot_kit_selectable(el, method, &args)? {
                    ::std::result::Result::Ok(el) => return ::std::result::Result::Ok(#wrapped),
                    ::std::result::Result::Err(el) => el,
                };
            },
            Family::ButtonVariants => quote! {
                let el = match hot_kit_button_variant(el, method)? {
                    ::std::result::Result::Ok(el) => return ::std::result::Result::Ok(#wrapped),
                    ::std::result::Result::Err(el) => el,
                };
            },
            Family::ToggleVariants => quote! {
                let el = match hot_kit_toggle_variant(el, method)? {
                    ::std::result::Result::Ok(el) => return ::std::result::Result::Ok(#wrapped),
                    ::std::result::Result::Err(el) => el,
                };
            },
            Family::Parent => quote! {
                let (el, args) = match apply_parent_method(el, method, args)? {
                    ::std::result::Result::Ok(el) => return ::std::result::Result::Ok(#wrapped),
                    ::std::result::Result::Err(pair) => pair,
                };
            },
            Family::Interactive => quote! {
                let (el, args) = match apply_interactive_method(el, method, args, ctx)? {
                    ::std::result::Result::Ok(el) => return ::std::result::Result::Ok(#wrapped),
                    ::std::result::Result::Err(pair) => pair,
                };
            },
            Family::Stateful => quote! {
                let (el, args) = match apply_stateful_method(el, method, args, ctx)? {
                    ::std::result::Result::Ok(el) => return ::std::result::Result::Ok(#wrapped),
                    ::std::result::Result::Err(pair) => pair,
                };
            },
        };
        out.extend(step);
    }
    out.extend(quote! {
        let _ = (el, args);
        return ::std::result::Result::Err(format!(concat!("unknown method `.{}()` on ", #label), method));
    });
    out
}

/// Everything one widget contributes: its variant, constructor, element conversion and its
/// dispatch function (own methods first, then the shared trait families).
pub(super) fn widget(kit: &Path, w: Widget<'_>) -> KitPart {
    let variant = ident(w.variant);
    let ctor = ident(w.ctor);
    let ty = &w.ty;
    let label = w.label;
    let dispatch_fn = ident(&format!(
        "hot_kit_dispatch_{}",
        w.ctor.trim_end_matches("_node")
    ));
    let chain = family_chain(w.variant, w.label, w.families);
    let arms = &w.arms;
    let uses = family_uses(kit);
    let into_any = if w.not_element {
        quote! { KitNode::#variant(_) => hot_kit_not_an_element(#label), }
    } else {
        quote! { KitNode::#variant(e) => e.into_any_element(), }
    };
    let ctor_doc = format!("Wraps a `{label}` into a `BuiltNode`.");
    let mut methods: Vec<&'static str> = w.methods.to_vec();
    for f in w.families {
        methods.extend_from_slice(f.methods());
    }
    KitPart {
        variants: quote! { #variant(#ty), },
        ctors: quote! {
            #[doc = #ctor_doc]
            pub fn #ctor(el: #ty) -> BuiltNode {
                BuiltNode::Custom(::std::boxed::Box::new(KitNode::#variant(el)))
            }
        },
        into_any,
        dispatch: quote! { KitNode::#variant(el) => #dispatch_fn(el, method, args, ctx), },
        type_names: quote! { KitNode::#variant(..) => #label, },
        items: quote! {
            #[allow(missing_docs, dead_code, unused_variables, unreachable_code, clippy::all)]
            fn #dispatch_fn(
                el: #ty,
                method: &str,
                args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
                ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
            ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String> {
                #uses
                let el: #ty = match method {
                    #arms
                    _ => {
                        #chain
                    }
                };
                ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::#ctor(el)))
            }
        },
        methods,
        ..KitPart::default()
    }
}

/// How one builder method reads its argument.
#[derive(Clone, Copy)]
pub(super) enum Arg {
    /// No argument (`.outline()`).
    None,
    Str,
    Bool,
    Usize,
    Isize,
    OptUsize,
    F32,
    Color,
    Pixels,
    AbsLength,
    Duration,
    Axis,
    Anchor,
    MouseButton,
    /// An element id (string, usize, `(name, index)`).
    Id,
    /// An `Icon` (an icon node, an opaque icon, or a host value with `.icon()`).
    Icon,
    /// Any finished element.
    Element,
}

/// `"method" => el.method(<arg>),` for a builder method of `label`.
pub(super) fn arm(label: &str, method: &str, arg: Arg) -> TokenStream2 {
    arm_as(label, method, method, arg)
}

/// `"name" => el.real(<arg>),`: `name` is what the hot view writes (an alias such as
/// `aria_label`), `real` the widget's method.
pub(super) fn arm_as(label: &str, name: &str, real: &str, arg: Arg) -> TokenStream2 {
    let what = format!("{label}::{name}");
    let m = ident(real);
    let call = match arg {
        Arg::None => quote! { el.#m() },
        Arg::Str => quote! { el.#m(hot_arg_str(&args, #what)?) },
        Arg::Bool => quote! { el.#m(hot_arg_bool(&args, #what)?) },
        Arg::Usize => quote! { el.#m(hot_arg_usize(&args, #what)?) },
        Arg::Isize => quote! { el.#m(hot_arg_isize(&args, #what)?) },
        Arg::OptUsize => quote! { el.#m(hot_arg_opt_usize(&args, #what)?) },
        Arg::F32 => quote! { el.#m(hot_arg_f32(&args, #what)?) },
        Arg::Color => quote! { el.#m(hot_arg_color(&args, #what)?) },
        Arg::Pixels => quote! { el.#m(hot_arg_pixels(&args, #what)?) },
        Arg::AbsLength => quote! { el.#m(hot_arg_abs_length(&args, #what)?) },
        Arg::Duration => quote! { el.#m(hot_arg_duration(&args, #what)?) },
        Arg::Axis => quote! { el.#m(hot_arg_axis(&args, #what)?) },
        Arg::Anchor => quote! { el.#m(hot_arg_anchor(&args, #what)?) },
        Arg::MouseButton => quote! { el.#m(hot_arg_mouse_button(&args, #what)?) },
        Arg::Id => quote! { el.#m(hot_arg_id(&args, #what)?) },
        Arg::Icon => quote! { el.#m(hot_kit_icon(args, ctx, #what)?) },
        Arg::Element => quote! { el.#m(hot_arg_element(args, #what)?) },
    };
    quote! { #name => #call, }
}

/// The typed payload a callback hands its closure.
#[derive(Clone, Copy)]
pub(super) enum Payload {
    /// `&bool`
    Bool,
    /// `&usize`
    Usize,
    /// `&Vec<usize>`
    Usizes,
    /// `&Vec<bool>`
    Bools,
}

/// `"method" => el.method(move |value, window, cx| <run the closure with value>),`
pub(super) fn payload_arm(label: &str, method: &str, payload: Payload) -> TokenStream2 {
    let what = format!("{label}::{method}");
    let m = ident(method);
    let conv = match payload {
        Payload::Bool => quote! { hot_payload_bool },
        Payload::Usize => quote! { hot_payload_usize },
        Payload::Usizes => quote! { hot_payload_usizes },
        Payload::Bools => quote! { hot_payload_bools },
    };
    quote! {
        #method => {
            let cl = hot_arg_closure(args, #what)?;
            let backend = ctx.backend.clone();
            el.#m(move |value, window, cx| {
                let _ = hot_emit_payload(&backend, &cl, #conv(value), window, cx);
            })
        }
    }
}

/// `"method" => el.method(move |_event, window, cx| ..),` for a `&ClickEvent` handler.
pub(super) fn click_arm(label: &str, method: &str) -> TokenStream2 {
    let what = format!("{label}::{method}");
    let m = ident(method);
    quote! {
        #method => {
            let cl = hot_arg_closure(args, #what)?;
            let backend = ctx.backend.clone();
            el.#m(move |_event, window, cx| {
                let _ = hot_emit_click(&backend, &cl, window, cx);
            })
        }
    }
}

/// A constructor `path` building `ty` with `build` (where `args` and `ctx` are in scope),
/// wrapped by `KitNode::ctor`.
pub(super) fn ctor_fn(part: &mut KitPart, path: &'static str, ctor: &str, build: TokenStream2) {
    let c = ident(ctor);
    host_fn(
        part,
        path,
        quote! {
            ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::#c(#build)))
        },
    );
}

/// `fn hot_kit_take_<name>(v, what) -> Result<Ty, String>`: the widget a node carries, or (with
/// `from_str`) one built from a string through the widget's `From<SharedString>`.
pub(super) fn take_fn(
    kit: &Path,
    name: &str,
    variant: &str,
    ty: TokenStream2,
    from_str: bool,
) -> TokenStream2 {
    let f = ident(&format!("hot_kit_take_{name}"));
    let v = ident(variant);
    let from = if from_str {
        quote! {
            if let ::std::option::Option::Some(s) = v.as_hot().and_then(hot_ui::HotVal::as_str) {
                return ::std::result::Result::Ok(<#ty>::from(#kit::SharedString::from(s.to_string())));
            }
        }
    } else {
        quote! {}
    };
    let expects = format!("`{{what}}` expects a {variant}");
    quote! {
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        fn #f(
            v: hot_ui::RtVal<GpuiBackend>,
            what: &str,
        ) -> ::std::result::Result<#ty, ::std::string::String> {
            #from
            match hot_kit_take(v) {
                ::std::option::Option::Some(KitNode::#v(x)) => ::std::result::Result::Ok(x),
                _ => ::std::result::Result::Err(format!(#expects)),
            }
        }
    }
}

/// `child(one)` and `children(list)` arms that take widgets through `hot_kit_take_<name>`.
pub(super) fn child_arms(label: &str, name: &str) -> TokenStream2 {
    let f = ident(&format!("hot_kit_take_{name}"));
    let child = format!("{label}::child");
    let children = format!("{label}::children");
    quote! {
        "child" => {
            let arg = args
                .into_iter()
                .next()
                .ok_or_else(|| format!("`{}` expects one argument", #child))?;
            el.child(#f(arg, #child)?)
        }
        "children" => {
            let mut out = ::std::vec::Vec::new();
            for item in hot_arg_items(args, #children)? {
                out.push(#f(item, #children)?);
            }
            el.children(out)
        }
    }
}

/// Trait imports for widget dispatch functions.
pub(super) fn family_uses(kit: &Path) -> TokenStream2 {
    quote! {
        #[allow(unused_imports)]
        use #kit::component::{Disableable as _, Selectable as _, Sizable as _};
        #[allow(unused_imports)]
        use #kit::{IntoElement as _, ParentElement as _, Styled as _};
    }
}

/// Registers a host function `path` (also listed for hints).
pub(super) fn host_fn(part: &mut KitPart, path: &'static str, body: TokenStream2) {
    part.fns.push(path);
    part.setup.extend(quote! {
        table.register_fn(#path, |args, ctx| { #body });
    });
}

/// Assembles `bind_gpui_kit!`.
pub(super) fn expand(kit: &Path) -> TokenStream2 {
    let mut all = base::part(kit);
    all.merge(inputs::part(kit));
    all.merge(navigation::part(kit));
    all.merge(display::part(kit));
    all.merge(overlays::part(kit));

    let KitPart {
        variants,
        ctors,
        into_any,
        dispatch,
        type_names,
        items,
        setup,
        transitions,
        transition_methods,
        in_place,
        in_place_args,
        style_mut,
        mut methods,
        mut fns,
    } = all;
    methods.sort_unstable();
    methods.dedup();
    fns.sort_unstable();
    fns.dedup();

    quote! {
        /// `gpui-kit` nodes plugged into `BuiltNode::Custom`: the element wrappers
        /// (`ObservedElement<Stateful<Div>>`, `Scrollable<..>`), the widgets, and the move-only
        /// builders handed to interpreted closures (`PopupMenu`, `Dialog`, `Notification`).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub enum KitNode {
            #variants
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl KitNode {
            #ctors
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl HotCustomNode for KitNode {
            fn into_any_element(self: ::std::boxed::Box<Self>) -> #kit::AnyElement {
                use #kit::IntoElement as _;
                use #kit::component::scroll::ScrollableElement as _;
                match *self {
                    #into_any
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
                args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
                ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
            ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String> {
                match *self {
                    #dispatch
                }
            }

            fn type_name(&self) -> ::std::option::Option<::std::string::String> {
                let name: &str = match self {
                    #type_names
                };
                ::std::option::Option::Some(name.to_string())
            }

            fn apply_method_in_place(
                &mut self,
                method: &str,
                args: &mut ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
                ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
            ) -> ::std::result::Result<bool, ::std::string::String> {
                match self {
                    #in_place
                    _ => ::std::result::Result::Ok(false),
                }
            }

            fn style_mut(&mut self) -> ::std::option::Option<&mut #kit::StyleRefinement> {
                match self {
                    #style_mut
                    _ => ::std::option::Option::None,
                }
            }

            fn apply_method_args(
                &mut self,
                method: &str,
                id: ::std::option::Option<u32>,
                args: &mut hot_ui::Args<'_, GpuiBackend>,
                ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
            ) -> ::std::result::Result<bool, ::std::string::String> {
                match self {
                    #in_place_args
                    _ => {
                        let mut vals = args.take_vec();
                        match self.apply_method_in_place(method, &mut vals, ctx) {
                            ::std::result::Result::Ok(true) => ::std::result::Result::Ok(true),
                            ::std::result::Result::Ok(false) => {
                                args.restore(vals);
                                ::std::result::Result::Ok(false)
                            }
                            ::std::result::Result::Err(e) => ::std::result::Result::Err(e),
                        }
                    }
                }
            }
        }

        #items

        /// Installs the `gpui-kit` extensions into `GpuiBackend`: node transitions
        /// (`.test_support()`, `.tooltip()`, `.overflow_*_scrollbar()`, `.context_menu()`),
        /// `cx.theme()`, the widget constructors (`Button::new`, `Switch::new`, `TabBar::new`,
        /// ...) and the window helpers (`window.open_dialog`, `window.push_notification`, ...).
        /// Idempotent.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn install_gpui_kit_extensions() {
            static ONCE: ::std::sync::Once = ::std::sync::Once::new();
            ONCE.call_once(|| {
                register_node_transition_for(&[#(#transition_methods),*], ::std::sync::Arc::new(|node, method, args, ctx| {
                    match (node, method) {
                        #transitions
                        (other, _) => {
                            ::std::result::Result::Ok(::std::result::Result::Err((other, args)))
                        }
                    }
                }));

                register_known_names(&[#(#methods),*], &[#(#fns),*]);

                register_host_setup(|table| {
                    #setup
                });
            });
        }
    }
}
