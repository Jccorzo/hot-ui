//! The plain-GPUI half of the bridge: everything `bind_gpui!` emits. It never names a
//! `gpui-kit` type, so it compiles against `gpui` alone.

use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::Path;

/// `install_hot_ui_backend`'s body: registers the runner of `#[hot_ui]` dispatch with the `dev`
/// feature, nothing without it (no registry exists then).
fn register_runner() -> TokenStream2 {
    if cfg!(feature = "dev") {
        quote! {
            static ONCE: ::std::sync::Once = ::std::sync::Once::new();
            ONCE.call_once(|| {
                hot_ui::register_backend_runner(GpuiBackend::current);
            });
        }
    } else {
        quote! {}
    }
}

/// `start_hot_ui_watcher` (only with the `dev` feature).
pub(super) fn watcher(gpui: &Path) -> TokenStream2 {
    #[cfg(feature = "dev")]
    let watcher_fn = quote! {
        /// Starts the background recursive watcher and spawns the GPUI main-thread task that
        /// wakes and repaints unfocused windows whenever a `.rs` or extra file changes.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn start_hot_ui_watcher(
            cx: &mut #gpui::App,
            watch_config: hot_ui::WatchConfig,
            on_event: impl Fn(hot_ui::HotWakeEvent, &mut #gpui::App) + 'static,
        ) {
            install_hot_ui_backend();
            let (tx, rx) = hot_ui::wake_channel();
            hot_ui::HotRegistry::global().add_wake_handler(::std::sync::Arc::new(move |evt| {
                tx.send(evt);
            }));
            if let ::std::result::Result::Err(err) = hot_ui::start_watching(watch_config) {
                eprintln!("[hot-ui] watcher disabled: {err}");
            }
            cx.spawn(async move |cx| {
                while let ::std::option::Option::Some(evt) = rx.next().await {
                    let _ = cx.update(|cx| {
                        on_event(evt, cx);
                        cx.refresh_windows();
                    });
                }
            })
            .detach();
        }
    };

    #[cfg(not(feature = "dev"))]
    let watcher_fn = {
        let _ = gpui;
        quote! {}
    };
    watcher_fn
}

/// `HotLocalConvert` and its impls for GPUI value types.
pub(super) fn local_convert(gpui: &Path) -> TokenStream2 {
    quote! {
        /// Consumer-local GPUI type conversion helper (orphan-rule safe).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub trait HotLocalConvert: ::std::marker::Sized {
            fn to_hot_local(&self) -> hot_ui::HotVal;
            fn from_hot_local(v: &hot_ui::HotVal) -> ::std::option::Option<Self>;
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl HotLocalConvert for #gpui::Hsla {
            fn to_hot_local(&self) -> hot_ui::HotVal {
                hot_ui::HotVal::opaque(*self)
            }
            fn from_hot_local(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
                v.downcast_opaque::<#gpui::Hsla>().copied()
            }
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl HotLocalConvert for #gpui::Pixels {
            fn to_hot_local(&self) -> hot_ui::HotVal {
                hot_ui::HotVal::opaque(*self)
            }
            fn from_hot_local(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
                v.downcast_opaque::<#gpui::Pixels>()
                    .copied()
                    .or_else(|| v.as_float().map(|f| #gpui::px(f as f32)))
            }
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl HotLocalConvert for #gpui::SharedString {
            fn to_hot_local(&self) -> hot_ui::HotVal {
                hot_ui::HotVal::str(self.as_ref())
            }
            fn from_hot_local(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
                v.as_str().map(|s| #gpui::SharedString::from(s.to_string()))
            }
        }
    }
}

/// `HotCustomNode`, `BuiltNode`, node transitions, host setups and `register_widget`.
pub(super) fn node_types(gpui: &Path) -> TokenStream2 {
    quote! {
        /// Extensible custom node slot used by `bind_gpui_kit!()` (`ObservedElement`, `Scrollable`,
        /// `Button`, `Icon`) and custom widgets without duplicating `BuiltNode`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub trait HotCustomNode: 'static {
            fn apply_method(
                self: ::std::boxed::Box<Self>,
                method: &str,
                args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
                ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
            ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String>;

            fn into_any_element(self: ::std::boxed::Box<Self>) -> #gpui::AnyElement;

            fn into_boxed_any(self: ::std::boxed::Box<Self>) -> ::std::boxed::Box<dyn ::std::any::Any>;

            /// The node's type name in its "unknown method" messages (`Button`): what a
            /// builder method the engine's outside filter refuses reports (see
            /// `hot_ui::UiBackend::node_type_name`). The default is `None`.
            fn type_name(&self) -> ::std::option::Option<::std::string::String> {
                ::std::option::Option::None
            }

            /// Applies `method` without moving the node (see
            /// `hot_ui::UiBackend::node_method_in_place`); `Ok(false)` leaves it to
            /// `apply_method`. The default applies nothing in place.
            fn apply_method_in_place(
                &mut self,
                method: &str,
                args: &mut ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
                ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
            ) -> ::std::result::Result<bool, ::std::string::String> {
                ::std::result::Result::Ok(false)
            }

            /// Applies `method` (`id` is its `hot_ui::UiBackend::method_id`) without moving the
            /// node, reading the arguments where the VM holds them (see
            /// `hot_ui::UiBackend::node_call`); `Ok(false)` leaves the node and the arguments as
            /// they were. The default takes the arguments into a vector for
            /// `apply_method_in_place`.
            /// The node's style, when every style method on the node is `Styled` applied to
            /// it, so a batch of style calls can be applied there at once (see
            /// `hot_ui::UiBackend::apply_style_batch`). The default is `None`: the calls run one
            /// by one.
            fn style_mut(&mut self) -> ::std::option::Option<&mut #gpui::StyleRefinement> {
                ::std::option::Option::None
            }

            fn apply_method_args(
                &mut self,
                method: &str,
                id: ::std::option::Option<u32>,
                args: &mut hot_ui::Args<'_, GpuiBackend>,
                ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
            ) -> ::std::result::Result<bool, ::std::string::String> {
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

        /// `Styled` through `&mut` access to an element's style, so a style method changes the
        /// element where it stands.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub struct HotStyleMut<'a>(pub &'a mut #gpui::StyleRefinement);

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl #gpui::Styled for HotStyleMut<'_> {
            fn style(&mut self) -> &mut #gpui::StyleRefinement {
                self.0
            }
        }

        /// `ParentElement` through `&mut` access, so `.child(..)` adds to the element where it
        /// stands.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub struct HotParentMut<'a, T: #gpui::ParentElement>(pub &'a mut T);

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl<T: #gpui::ParentElement> #gpui::ParentElement for HotParentMut<'_, T> {
            fn extend(&mut self, elements: impl ::std::iter::IntoIterator<Item = #gpui::AnyElement>) {
                self.0.extend(elements)
            }
        }

        /// Applies a style or parent method to `el` in place; `Ok(false)` (with `args` as they
        /// were) for any other method.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_apply_in_place<T: #gpui::Styled + #gpui::ParentElement>(
            el: &mut T,
            method: &str,
            args: &mut ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
        ) -> ::std::result::Result<bool, ::std::string::String> {
            if apply_styled_method(HotStyleMut(el.style()), method, args)?.is_ok() {
                return ::std::result::Result::Ok(true);
            }
            if method != "child" && method != "children" {
                return ::std::result::Result::Ok(false);
            }
            let taken = ::std::mem::take(args);
            match apply_parent_method(HotParentMut(el), method, taken)? {
                ::std::result::Result::Ok(_) => ::std::result::Result::Ok(true),
                ::std::result::Result::Err((_, back)) => {
                    *args = back;
                    ::std::result::Result::Ok(false)
                }
            }
        }

        /// Applies a style method to `style` in place, reading its argument where the VM holds
        /// it; `Ok(false)` for any other method. `id` is the method's `method_id`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_style_in_place_args(
            style: &mut #gpui::StyleRefinement,
            method: &str,
            id: ::std::option::Option<u32>,
            args: &hot_ui::Args<'_, GpuiBackend>,
        ) -> ::std::result::Result<bool, ::std::string::String> {
            match id.or_else(|| hot_style_id(method)) {
                ::std::option::Option::Some(id) if (id as usize) < HOT_STYLE_METHODS.len() => {
                    // Style methods read only their first argument, and only as plain data.
                    ::std::result::Result::Ok(
                        hot_style_by_id(HotStyleMut(style), id, method, args.hot(0))?.is_ok(),
                    )
                }
                _ => ::std::result::Result::Ok(false),
            }
        }

        /// Takes argument `i` as a finished element (`.child(..)`).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_args_element(
            args: &mut hot_ui::Args<'_, GpuiBackend>,
            i: usize,
            method: &str,
        ) -> ::std::result::Result<#gpui::AnyElement, ::std::string::String> {
            if let ::std::option::Option::Some(node) = args.take_node(i) {
                return ::std::result::Result::Ok(node.into_any_element());
            }
            match args.take(i) {
                ::std::option::Option::Some(v) => rt_to_any_element(v),
                ::std::option::Option::None => {
                    ::std::result::Result::Err(format!("`.{method}()` expects 1 argument"))
                }
            }
        }

        /// `hot_apply_in_place`, reading the arguments where the VM holds them.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_apply_in_place_args<T: #gpui::Styled + #gpui::ParentElement>(
            el: &mut T,
            method: &str,
            id: ::std::option::Option<u32>,
            args: &mut hot_ui::Args<'_, GpuiBackend>,
        ) -> ::std::result::Result<bool, ::std::string::String> {
            if hot_style_in_place_args(el.style(), method, id, args)? {
                return ::std::result::Result::Ok(true);
            }
            if id == ::std::option::Option::Some(HOT_M_CHILD) {
                let child = hot_args_element(args, 0, method)?;
                el.extend([child]);
                return ::std::result::Result::Ok(true);
            }
            match method {
                "child" => {
                    let child = hot_args_element(args, 0, method)?;
                    el.extend([child]);
                    ::std::result::Result::Ok(true)
                }
                "children" => {
                    let taken = args.take_vec();
                    match apply_parent_method(HotParentMut(el), method, taken)? {
                        ::std::result::Result::Ok(_) => ::std::result::Result::Ok(true),
                        ::std::result::Result::Err((_, back)) => {
                            args.restore(back);
                            ::std::result::Result::Ok(false)
                        }
                    }
                }
                _ => ::std::result::Result::Ok(false),
            }
        }

        /// `InteractiveElement` (and `StatefulInteractiveElement`) through `&mut` access, so a
        /// listener, `hover` or an accessibility property changes the element where it stands.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub struct HotInteractiveMut<'a, T: #gpui::InteractiveElement>(pub &'a mut T);

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl<T: #gpui::InteractiveElement> #gpui::InteractiveElement for HotInteractiveMut<'_, T> {
            fn interactivity(&mut self) -> &mut #gpui::Interactivity {
                self.0.interactivity()
            }
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl<T: #gpui::StatefulInteractiveElement> #gpui::StatefulInteractiveElement
            for HotInteractiveMut<'_, T>
        {
        }

        /// Applies a style, parent or `InteractiveElement` method to `el` in place; `Ok(false)`
        /// (arguments as they were) for any other method. `id` is the method's `method_id`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_interactive_in_place<T>(
            el: &mut T,
            method: &str,
            id: ::std::option::Option<u32>,
            args: &mut hot_ui::Args<'_, GpuiBackend>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<bool, ::std::string::String>
        where
            T: #gpui::Styled + #gpui::ParentElement + #gpui::InteractiveElement,
        {
            if hot_apply_in_place_args(el, method, id, args)? {
                return ::std::result::Result::Ok(true);
            }
            match id {
                ::std::option::Option::Some(i) if (HOT_M_INTERACTIVE..HOT_M_STATEFUL).contains(&i) => {
                    ::std::result::Result::Ok(apply_interactive_method_args(HotInteractiveMut(el), method, args, ctx)?.is_ok())
                }
                _ => ::std::result::Result::Ok(false),
            }
        }

        /// `hot_interactive_in_place` and the `StatefulInteractiveElement` methods.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_stateful_in_place<T>(
            el: &mut T,
            method: &str,
            id: ::std::option::Option<u32>,
            args: &mut hot_ui::Args<'_, GpuiBackend>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<bool, ::std::string::String>
        where
            T: #gpui::Styled + #gpui::ParentElement + #gpui::StatefulInteractiveElement,
        {
            if hot_interactive_in_place(el, method, id, args, ctx)? {
                return ::std::result::Result::Ok(true);
            }
            match id {
                ::std::option::Option::Some(i) if (HOT_M_STATEFUL..HOT_M_END).contains(&i) => {
                    ::std::result::Result::Ok(apply_stateful_method_args(HotInteractiveMut(el), method, args, ctx)?.is_ok())
                }
                _ => ::std::result::Result::Ok(false),
            }
        }

        /// Fluent GPUI element builder node tracking exact Rust type transitions across chains.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub enum BuiltNode {
            Div(#gpui::Div),
            StatefulDiv(#gpui::Stateful<#gpui::Div>),
            Style(#gpui::StyleRefinement),
            Any(#gpui::AnyElement),
            Custom(::std::boxed::Box<dyn HotCustomNode>),
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl BuiltNode {
            pub fn into_any_element(self) -> #gpui::AnyElement {
                use #gpui::IntoElement as _;
                match self {
                    BuiltNode::Div(d) => d.into_any_element(),
                    BuiltNode::StatefulDiv(s) => s.into_any_element(),
                    BuiltNode::Style(_) => #gpui::div().into_any_element(),
                    BuiltNode::Any(a) => a,
                    BuiltNode::Custom(c) => c.into_any_element(),
                }
            }
        }

        /// Hook allowing `bind_gpui_kit!()` to transition `Div`/`StatefulDiv` into kit wrapper types
        /// (`ObservedElement<Stateful<Div>>`, `Scrollable<...>`).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub type HotNodeTransition = ::std::sync::Arc<
            dyn Fn(
                    BuiltNode,
                    &str,
                    ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
                    &mut hot_ui::Ctx<'_, GpuiBackend>,
                ) -> ::std::result::Result<
                    ::std::result::Result<
                        hot_ui::RtVal<GpuiBackend>,
                        (BuiltNode, ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>),
                    >,
                    ::std::string::String,
                > + Send
                + Sync,
        >;

        /// Setup callback registering consumer host functions, fields, methods, or widgets into
        /// each thread's [`hot_ui::HostTable<GpuiBackend>`].
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub type HotHostSetup =
            ::std::sync::Arc<dyn Fn(&mut hot_ui::HostTable<GpuiBackend>) + Send + Sync>;

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        static __HOT_GPUI_SETUPS: ::std::sync::OnceLock<
            ::std::sync::RwLock<::std::vec::Vec<HotHostSetup>>,
        > = ::std::sync::OnceLock::new();

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        static __HOT_GPUI_TRANSITIONS: ::std::sync::OnceLock<
            ::std::sync::RwLock<::std::vec::Vec<HotScopedTransition>>,
        > = ::std::sync::OnceLock::new();

        /// A node transition with the methods it can intercept (`None`: any method).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub type HotScopedTransition = (
            ::std::option::Option<&'static [&'static str]>,
            HotNodeTransition,
        );

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        static __HOT_GPUI_SETUP_VER: ::std::sync::atomic::AtomicU64 =
            ::std::sync::atomic::AtomicU64::new(1);

        /// Method and function names an extension (such as `bind_gpui_kit!`) adds to the ones the
        /// backend reports for "did you mean" hints.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub type HotKnownNames = (&'static [&'static str], &'static [&'static str]);

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        static __HOT_GPUI_KNOWN: ::std::sync::OnceLock<
            ::std::sync::RwLock<::std::vec::Vec<HotKnownNames>>,
        > = ::std::sync::OnceLock::new();

        /// Adds method names and function paths to the ones `known_methods` / `known_fns` report.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn register_known_names(
            methods: &'static [&'static str],
            fns: &'static [&'static str],
        ) {
            let lock = __HOT_GPUI_KNOWN
                .get_or_init(|| ::std::sync::RwLock::new(::std::vec::Vec::new()));
            if let ::std::result::Result::Ok(mut g) = lock.write() {
                g.push((methods, fns));
                __HOT_GPUI_SETUP_VER.fetch_add(1, ::std::sync::atomic::Ordering::Release);
            }
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn register_host_setup(
            setup: impl Fn(&mut hot_ui::HostTable<GpuiBackend>) + Send + Sync + 'static,
        ) {
            let lock = __HOT_GPUI_SETUPS
                .get_or_init(|| ::std::sync::RwLock::new(::std::vec::Vec::new()));
            if let ::std::result::Result::Ok(mut g) = lock.write() {
                g.push(::std::sync::Arc::new(setup));
                __HOT_GPUI_SETUP_VER.fetch_add(1, ::std::sync::atomic::Ordering::Release);
            }
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn register_node_transition(transition: HotNodeTransition) {
            register_scoped_transition(::std::option::Option::None, transition);
        }

        /// Registers a node transition that only intercepts `methods` (calls of other methods
        /// skip it, and style and child methods can then change an element in place).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn register_node_transition_for(
            methods: &'static [&'static str],
            transition: HotNodeTransition,
        ) {
            register_scoped_transition(::std::option::Option::Some(methods), transition);
        }

        fn register_scoped_transition(
            methods: ::std::option::Option<&'static [&'static str]>,
            transition: HotNodeTransition,
        ) {
            let lock = __HOT_GPUI_TRANSITIONS
                .get_or_init(|| ::std::sync::RwLock::new(::std::vec::Vec::new()));
            if let ::std::result::Result::Ok(mut g) = lock.write() {
                g.push((methods, transition));
                __HOT_GPUI_SETUP_VER.fetch_add(1, ::std::sync::atomic::Ordering::Release);
            }
        }

        /// Registers any `#[derive(hot_ui::HotWidget)]` + `IntoElement` widget type.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn register_widget<W>(table: &mut hot_ui::HostTable<GpuiBackend>)
        where
            W: hot_ui::HotWidget + #gpui::IntoElement + 'static,
        {
            struct DerivedWidgetPlugin<W>(::std::marker::PhantomData<W>);

            impl<W> hot_ui::WidgetPlugin<GpuiBackend> for DerivedWidgetPlugin<W>
            where
                W: hot_ui::HotWidget + #gpui::IntoElement + 'static,
            {
                fn name(&self) -> &'static str {
                    W::widget_name()
                }
                fn methods(&self) -> &'static [&'static str] {
                    W::widget_methods()
                }
                fn construct(
                    &self,
                    args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
                    _ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
                ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String> {
                    let mut hargs = ::std::vec::Vec::with_capacity(args.len());
                    for a in args {
                        hargs.push(
                            a.into_hot()
                                .map_err(|o| format!("widget arg must be data, got {}", o.kind_name()))?,
                        );
                    }
                    let widget = W::from_hot_args(&hargs)?;
                    ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::opaque(widget)))
                }
                fn call_method(
                    &self,
                    recv: &hot_ui::HotVal,
                    method: &str,
                    args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
                    _ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
                ) -> ::std::result::Result<
                    ::std::option::Option<hot_ui::RtVal<GpuiBackend>>,
                    ::std::string::String,
                > {
                    let ::std::option::Option::Some(existing) = recv.downcast_opaque::<W>() else {
                        return ::std::result::Result::Ok(::std::option::Option::None);
                    };
                    if method == "into_any_element" {
                        use #gpui::IntoElement as _;
                        return ::std::result::Result::Ok(::std::option::Option::Some(
                            hot_ui::RtVal::Element(existing.clone().into_any_element()),
                        ));
                    }
                    let mut hargs = ::std::vec::Vec::with_capacity(args.len());
                    for a in args {
                        hargs.push(
                            a.into_hot()
                                .map_err(|o| format!("widget method arg must be data, got {}", o.kind_name()))?,
                        );
                    }
                    let mut next = existing.clone();
                    if next.apply_hot_method(method, &hargs)? {
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Data(
                            hot_ui::HotVal::opaque(next),
                        )))
                    } else {
                        ::std::result::Result::Ok(::std::option::Option::None)
                    }
                }
            }

            table.register_widget(DerivedWidgetPlugin::<W>(::std::marker::PhantomData));
        }
    }
}

/// `GpuiBackend`, its thread-local instance and `install_hot_ui_backend`.
pub(super) fn backend_struct() -> TokenStream2 {
    let register_runner = register_runner();
    quote! {
        /// Consumer-local GPUI [`hot_ui::UiBackend`] bound to `#gpui`.
        #[derive(Clone)]
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub struct GpuiBackend {
            host: ::std::rc::Rc<hot_ui::HostTable<Self>>,
            transitions: ::std::rc::Rc<[HotScopedTransition]>,
            known: ::std::rc::Rc<[HotKnownNames]>,
            /// By method id: whether a node transition intercepts the method.
            intercepted: ::std::rc::Rc<[bool]>,
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl GpuiBackend {
            /// Returns the thread-local backend instance (rebuilt automatically whenever new host
            /// setups or node transitions are registered).
            pub fn current() -> Self {
                ::std::thread_local! {
                    static BACKEND_CELL: ::std::cell::RefCell<(u64, ::std::option::Option<GpuiBackend>)> =
                        const { ::std::cell::RefCell::new((0, ::std::option::Option::None)) };
                }
                let ver = __HOT_GPUI_SETUP_VER.load(::std::sync::atomic::Ordering::Acquire);
                BACKEND_CELL.with(|cell| {
                    let mut guard = cell.borrow_mut();
                    if guard.0 != ver || guard.1.is_none() {
                        let mut table = hot_ui::HostTable::new();
                        if let ::std::option::Option::Some(lock) = __HOT_GPUI_SETUPS.get() {
                            if let ::std::result::Result::Ok(setups) = lock.read() {
                                for setup in setups.iter() {
                                    setup(&mut table);
                                }
                            }
                        }
                        let transitions: ::std::vec::Vec<HotScopedTransition> = __HOT_GPUI_TRANSITIONS
                            .get()
                            .and_then(|lock| lock.read().ok().map(|g| g.clone()))
                            .unwrap_or_default();
                        let known: ::std::vec::Vec<HotKnownNames> = __HOT_GPUI_KNOWN
                            .get()
                            .and_then(|lock| lock.read().ok().map(|g| g.clone()))
                            .unwrap_or_default();
                        let intercepted: ::std::vec::Vec<bool> = HOT_STYLE_METHODS
                            .iter()
                            .chain(HOT_ELEMENT_METHODS)
                            .map(|name| {
                                transitions
                                    .iter()
                                    .any(|(only, _)| only.is_none_or(|m| m.contains(name)))
                            })
                            .collect();
                        let backend = GpuiBackend {
                            host: ::std::rc::Rc::new(table),
                            transitions: ::std::rc::Rc::from(transitions.into_boxed_slice()),
                            known: ::std::rc::Rc::from(known.into_boxed_slice()),
                            intercepted: ::std::rc::Rc::from(intercepted.into_boxed_slice()),
                        };
                        *guard = (ver, ::std::option::Option::Some(backend.clone()));
                        backend
                    } else {
                        guard.1.clone().unwrap()
                    }
                })
            }

            /// Whether a node transition intercepts `method` (`id` its method id).
            fn intercepts(&self, method: &str, id: ::std::option::Option<u32>) -> bool {
                match id.and_then(|i| self.intercepted.get(i as usize)) {
                    ::std::option::Option::Some(hit) => *hit,
                    ::std::option::Option::None => self
                        .transitions
                        .iter()
                        .any(|(only, _)| only.is_none_or(|m| m.contains(&method))),
                }
            }
        }

        /// Registers the GPUI backend runner with `hot-ui` (safe to call repeatedly and from
        /// headless tests without starting an OS watcher thread).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn install_hot_ui_backend() {
            #register_runner
        }
    }
}

/// Argument converters (`to_element_id`, `to_pixels`, ...) and `rt_to_any_element`.
pub(super) fn converters(gpui: &Path) -> TokenStream2 {
    quote! {
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_element_id(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::ElementId> {
            v.as_hot().and_then(to_element_id_hot)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_element_id_hot(h: &hot_ui::HotVal) -> ::std::option::Option<#gpui::ElementId> {
            match h {
                hot_ui::HotVal::Str(s) => {
                    ::std::option::Option::Some(#gpui::ElementId::Name(#gpui::SharedString::from(s.to_string())))
                }
                hot_ui::HotVal::Int(_) => {
                    ::std::option::Option::Some(#gpui::ElementId::Integer(h.as_u64()?))
                }
                // An integer above `i64::MAX`.
                hot_ui::HotVal::Opaque(_) if h.as_u64().is_some() => {
                    ::std::option::Option::Some(#gpui::ElementId::Integer(h.as_u64()?))
                }
                hot_ui::HotVal::Tuple(items) if items.len() == 2 => {
                    let tag = match &items[0] {
                        hot_ui::HotVal::Str(s) => #gpui::SharedString::from(s.to_string()),
                        hot_ui::HotVal::Opaque(o) => o.downcast::<#gpui::SharedString>()?,
                        _ => return ::std::option::Option::None,
                    };
                    let ix = usize::try_from(items[1].as_int()?).ok()?;
                    ::std::option::Option::Some(#gpui::ElementId::from((tag, ix)))
                }
                hot_ui::HotVal::Opaque(o) => o
                    .downcast::<#gpui::ElementId>()
                    .or_else(|| o.downcast::<#gpui::SharedString>().map(#gpui::ElementId::Name)),
                _ => ::std::option::Option::None,
            }
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_pixels(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::Pixels> {
            v.as_hot().and_then(to_pixels_hot)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_pixels_hot(h: &hot_ui::HotVal) -> ::std::option::Option<#gpui::Pixels> {
            h.downcast_opaque::<#gpui::Pixels>()
                .copied()
                .or_else(|| h.as_float().map(|f| #gpui::px(f as f32)))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_absolute_length(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::AbsoluteLength> {
            v.as_hot().and_then(to_absolute_length_hot)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_absolute_length_hot(h: &hot_ui::HotVal) -> ::std::option::Option<#gpui::AbsoluteLength> {
            if let ::std::option::Option::Some(p) = h.downcast_opaque::<#gpui::Pixels>() {
                return ::std::option::Option::Some(#gpui::AbsoluteLength::Pixels(*p));
            }
            if let ::std::option::Option::Some(r) = h.downcast_opaque::<#gpui::Rems>() {
                return ::std::option::Option::Some(#gpui::AbsoluteLength::Rems(*r));
            }
            if let ::std::option::Option::Some(a) = h.downcast_opaque::<#gpui::AbsoluteLength>() {
                return ::std::option::Option::Some(*a);
            }
            h.as_float()
                .map(|f| #gpui::AbsoluteLength::Pixels(#gpui::px(f as f32)))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_definite_length(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::DefiniteLength> {
            v.as_hot().and_then(to_definite_length_hot)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_definite_length_hot(h: &hot_ui::HotVal) -> ::std::option::Option<#gpui::DefiniteLength> {
            if let ::std::option::Option::Some(d) = h.downcast_opaque::<#gpui::DefiniteLength>() {
                return ::std::option::Option::Some(*d);
            }
            to_absolute_length_hot(h).map(#gpui::DefiniteLength::Absolute)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_length(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::Length> {
            v.as_hot().and_then(to_length_hot)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_length_hot(h: &hot_ui::HotVal) -> ::std::option::Option<#gpui::Length> {
            if let ::std::option::Option::Some(l) = h.downcast_opaque::<#gpui::Length>() {
                return ::std::option::Option::Some(*l);
            }
            to_definite_length_hot(h).map(#gpui::Length::Definite)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_hsla(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::Hsla> {
            v.as_hot().and_then(to_hsla_hot)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_hsla_hot(h: &hot_ui::HotVal) -> ::std::option::Option<#gpui::Hsla> {
            h.downcast_opaque::<#gpui::Hsla>()
                .copied()
                .or_else(|| h.downcast_opaque::<#gpui::Rgba>().map(|r| (*r).into()))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_font_weight(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::FontWeight> {
            v.as_hot().and_then(to_font_weight_hot)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_font_weight_hot(h: &hot_ui::HotVal) -> ::std::option::Option<#gpui::FontWeight> {
            if let ::std::option::Option::Some(w) = h.downcast_opaque::<#gpui::FontWeight>() {
                return ::std::option::Option::Some(*w);
            }
            if let hot_ui::HotVal::Enum { variant, .. } = h {
                return match &**variant {
                    "THIN" => ::std::option::Option::Some(#gpui::FontWeight::THIN),
                    "EXTRA_LIGHT" => ::std::option::Option::Some(#gpui::FontWeight::EXTRA_LIGHT),
                    "LIGHT" => ::std::option::Option::Some(#gpui::FontWeight::LIGHT),
                    "NORMAL" => ::std::option::Option::Some(#gpui::FontWeight::NORMAL),
                    "MEDIUM" => ::std::option::Option::Some(#gpui::FontWeight::MEDIUM),
                    "SEMIBOLD" => ::std::option::Option::Some(#gpui::FontWeight::SEMIBOLD),
                    "BOLD" => ::std::option::Option::Some(#gpui::FontWeight::BOLD),
                    "EXTRA_BOLD" => ::std::option::Option::Some(#gpui::FontWeight::EXTRA_BOLD),
                    "BLACK" => ::std::option::Option::Some(#gpui::FontWeight::BLACK),
                    _ => ::std::option::Option::None,
                };
            }
            h.as_float().map(|f| #gpui::FontWeight(f as f32))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn role_by_name(name: &str) -> ::std::option::Option<#gpui::Role> {
            use #gpui::Role;
            ::std::option::Option::Some(match name {
                "Alert" => Role::Alert,
                "AlertDialog" => Role::AlertDialog,
                "Application" => Role::Application,
                "Article" => Role::Article,
                "Banner" => Role::Banner,
                "Button" => Role::Button,
                "Canvas" => Role::Canvas,
                "CheckBox" => Role::CheckBox,
                "ColorWell" => Role::ColorWell,
                "ComboBox" => Role::ComboBox,
                "Complementary" => Role::Complementary,
                "DefaultButton" => Role::DefaultButton,
                "Dialog" => Role::Dialog,
                "DisclosureTriangle" => Role::DisclosureTriangle,
                "Document" => Role::Document,
                "EditableComboBox" => Role::EditableComboBox,
                "Feed" => Role::Feed,
                "Footer" => Role::Footer,
                "Form" => Role::Form,
                "GenericContainer" => Role::GenericContainer,
                "Grid" => Role::Grid,
                "GridCell" => Role::GridCell,
                "Group" => Role::Group,
                "Heading" => Role::Heading,
                "Image" => Role::Image,
                "Label" => Role::Label,
                "Link" => Role::Link,
                "List" => Role::List,
                "ListBox" => Role::ListBox,
                "ListBoxOption" => Role::ListBoxOption,
                "ListItem" => Role::ListItem,
                "Main" => Role::Main,
                "Menu" => Role::Menu,
                "MenuBar" => Role::MenuBar,
                "MenuItem" => Role::MenuItem,
                "MenuItemCheckBox" => Role::MenuItemCheckBox,
                "MenuItemRadio" => Role::MenuItemRadio,
                "MenuListOption" => Role::MenuListOption,
                "MultilineTextInput" => Role::MultilineTextInput,
                "Navigation" => Role::Navigation,
                "Note" => Role::Note,
                "NumberInput" => Role::NumberInput,
                "PasswordInput" => Role::PasswordInput,
                "ProgressIndicator" => Role::ProgressIndicator,
                "RadioButton" => Role::RadioButton,
                "Region" => Role::Region,
                "ScrollBar" => Role::ScrollBar,
                "Search" => Role::Search,
                "SearchInput" => Role::SearchInput,
                "Section" => Role::Section,
                "Slider" => Role::Slider,
                "SpinButton" => Role::SpinButton,
                "Splitter" => Role::Splitter,
                "Status" => Role::Status,
                "Switch" => Role::Switch,
                "Tab" => Role::Tab,
                "TabList" => Role::TabList,
                "TabPanel" => Role::TabPanel,
                "Table" => Role::Table,
                "Terminal" => Role::Terminal,
                "TextInput" => Role::TextInput,
                "Toolbar" => Role::Toolbar,
                "Tooltip" => Role::Tooltip,
                "Tree" => Role::Tree,
                "TreeGrid" => Role::TreeGrid,
                "TreeItem" => Role::TreeItem,
                "Window" => Role::Window,
                _ => return ::std::option::Option::None,
            })
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_role(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::Role> {
            v.as_hot().and_then(to_role_hot)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_role_hot(h: &hot_ui::HotVal) -> ::std::option::Option<#gpui::Role> {
            if let ::std::option::Option::Some(r) = h.downcast_opaque::<#gpui::Role>() {
                return ::std::option::Option::Some(*r);
            }
            if let hot_ui::HotVal::Enum { variant, .. } = h {
                return role_by_name(variant);
            }
            ::std::option::Option::None
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_mouse_button(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::MouseButton> {
            v.as_hot().and_then(to_mouse_button_hot)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_mouse_button_hot(h: &hot_ui::HotVal) -> ::std::option::Option<#gpui::MouseButton> {
            if let ::std::option::Option::Some(b) = h.downcast_opaque::<#gpui::MouseButton>() {
                return ::std::option::Option::Some(*b);
            }
            if let hot_ui::HotVal::Enum { variant, .. } = h {
                return match &**variant {
                    "Left" => ::std::option::Option::Some(#gpui::MouseButton::Left),
                    "Right" => ::std::option::Option::Some(#gpui::MouseButton::Right),
                    "Middle" => ::std::option::Option::Some(#gpui::MouseButton::Middle),
                    _ => ::std::option::Option::None,
                };
            }
            ::std::option::Option::None
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn rt_to_any_element(
            val: hot_ui::RtVal<GpuiBackend>,
        ) -> ::std::result::Result<#gpui::AnyElement, ::std::string::String> {
            use #gpui::IntoElement as _;
            match val {
                hot_ui::RtVal::Node(n) => ::std::result::Result::Ok(n.into_any_element()),
                hot_ui::RtVal::Element(e) => ::std::result::Result::Ok(e),
                hot_ui::RtVal::Data(hot_ui::HotVal::Unit) => {
                    ::std::result::Result::Ok(#gpui::div().into_any_element())
                }
                hot_ui::RtVal::Data(hot_ui::HotVal::Opt(::std::option::Option::None))
                | hot_ui::RtVal::Opt(::std::option::Option::None) => {
                    ::std::result::Result::Ok(#gpui::div().into_any_element())
                }
                hot_ui::RtVal::Data(hot_ui::HotVal::Opt(::std::option::Option::Some(inner))) => {
                    rt_to_any_element(hot_ui::RtVal::Data(*inner))
                }
                hot_ui::RtVal::Opt(::std::option::Option::Some(inner)) => rt_to_any_element(*inner),
                hot_ui::RtVal::Data(other) => {
                    // A string or any other data. The text is refused before it is built when
                    // it would pass the run's string limit (a value with shared references can
                    // be huge as text), or the text the run may hand over in all (its heap
                    // limit: one string shown once per operation would otherwise be copied
                    // tens of thousands of times).
                    let text = hot_ui::value::spec::display_within_limit(&other)?;
                    ::std::result::Result::Ok(#gpui::SharedString::from(text).into_any_element())
                }
                other => ::std::result::Result::Err(format!(
                    "cannot convert {} into AnyElement",
                    other.kind_name()
                )),
            }
        }
    }
}

/// The style methods that are `el.<name>()`, without arguments.
const PLAIN_STYLES: &[&str] = &[
    "flex",
    "flex_1",
    "flex_auto",
    "flex_initial",
    "flex_none",
    "flex_col",
    "flex_row",
    "flex_col_reverse",
    "flex_row_reverse",
    "flex_wrap",
    "flex_nowrap",
    "flex_shrink_0",
    "flex_shrink_1",
    "flex_grow_0",
    "flex_grow_1",
    "block",
    "hidden",
    "visible",
    "invisible",
    "relative",
    "absolute",
    "items_start",
    "items_end",
    "items_center",
    "items_baseline",
    "items_stretch",
    "justify_start",
    "justify_end",
    "justify_center",
    "justify_between",
    "justify_around",
    "justify_evenly",
    "content_start",
    "content_end",
    "content_center",
    "content_between",
    "size_full",
    "w_full",
    "h_full",
    "w_auto",
    "h_auto",
    "min_w_0",
    "min_h_0",
    "min_w_full",
    "min_h_full",
    "max_w_full",
    "max_h_full",
    "inset_0",
    "top_0",
    "top_0p5",
    "top_1",
    "top_1p5",
    "top_2",
    "top_2p5",
    "top_3",
    "top_3p5",
    "top_4",
    "top_5",
    "top_6",
    "top_8",
    "bottom_0",
    "bottom_0p5",
    "bottom_1",
    "bottom_1p5",
    "bottom_2",
    "bottom_2p5",
    "bottom_3",
    "bottom_3p5",
    "bottom_4",
    "bottom_5",
    "bottom_6",
    "bottom_8",
    "left_0",
    "left_0p5",
    "left_1",
    "left_1p5",
    "left_2",
    "left_2p5",
    "left_3",
    "left_3p5",
    "left_4",
    "left_5",
    "left_6",
    "left_8",
    "right_0",
    "right_0p5",
    "right_1",
    "right_1p5",
    "right_2",
    "right_2p5",
    "right_3",
    "right_3p5",
    "right_4",
    "right_5",
    "right_6",
    "right_8",
    "mx_auto",
    "my_auto",
    "m_auto",
    "ml_auto",
    "mr_auto",
    "gap_0",
    "gap_0p5",
    "gap_1",
    "gap_1p5",
    "gap_2",
    "gap_2p5",
    "gap_3",
    "gap_3p5",
    "gap_4",
    "gap_5",
    "gap_6",
    "gap_8",
    "gap_10",
    "gap_12",
    "gap_x_0",
    "gap_x_0p5",
    "gap_x_1",
    "gap_x_1p5",
    "gap_x_2",
    "gap_x_2p5",
    "gap_x_3",
    "gap_x_3p5",
    "gap_x_4",
    "gap_x_5",
    "gap_x_6",
    "gap_x_8",
    "gap_y_0",
    "gap_y_0p5",
    "gap_y_1",
    "gap_y_1p5",
    "gap_y_2",
    "gap_y_2p5",
    "gap_y_3",
    "gap_y_3p5",
    "gap_y_4",
    "gap_y_5",
    "gap_y_6",
    "gap_y_8",
    "p_0",
    "p_0p5",
    "p_1",
    "p_1p5",
    "p_2",
    "p_2p5",
    "p_3",
    "p_3p5",
    "p_4",
    "p_5",
    "p_6",
    "p_8",
    "p_10",
    "p_12",
    "px_0",
    "px_0p5",
    "px_1",
    "px_1p5",
    "px_2",
    "px_2p5",
    "px_3",
    "px_3p5",
    "px_4",
    "px_5",
    "px_6",
    "px_8",
    "py_0",
    "py_0p5",
    "py_1",
    "py_1p5",
    "py_2",
    "py_2p5",
    "py_3",
    "py_3p5",
    "py_4",
    "py_5",
    "py_6",
    "py_8",
    "pt_0",
    "pt_0p5",
    "pt_1",
    "pt_1p5",
    "pt_2",
    "pt_2p5",
    "pt_3",
    "pt_3p5",
    "pt_4",
    "pt_5",
    "pt_6",
    "pt_8",
    "pb_0",
    "pb_0p5",
    "pb_1",
    "pb_1p5",
    "pb_2",
    "pb_2p5",
    "pb_3",
    "pb_3p5",
    "pb_4",
    "pb_5",
    "pb_6",
    "pb_8",
    "pl_0",
    "pl_0p5",
    "pl_1",
    "pl_1p5",
    "pl_2",
    "pl_2p5",
    "pl_3",
    "pl_3p5",
    "pl_4",
    "pl_5",
    "pl_6",
    "pl_8",
    "pr_0",
    "pr_0p5",
    "pr_1",
    "pr_1p5",
    "pr_2",
    "pr_2p5",
    "pr_3",
    "pr_3p5",
    "pr_4",
    "pr_5",
    "pr_6",
    "pr_8",
    "m_0",
    "m_0p5",
    "m_1",
    "m_1p5",
    "m_2",
    "m_2p5",
    "m_3",
    "m_4",
    "m_6",
    "m_8",
    "mx_0",
    "mx_0p5",
    "mx_1",
    "mx_1p5",
    "mx_2",
    "mx_2p5",
    "mx_3",
    "mx_4",
    "mx_6",
    "mx_8",
    "my_0",
    "my_0p5",
    "my_1",
    "my_1p5",
    "my_2",
    "my_2p5",
    "my_3",
    "my_4",
    "my_6",
    "my_8",
    "mt_0",
    "mt_0p5",
    "mt_1",
    "mt_1p5",
    "mt_2",
    "mt_3",
    "mt_4",
    "mt_6",
    "mb_0",
    "mb_0p5",
    "mb_1",
    "mb_1p5",
    "mb_2",
    "mb_3",
    "mb_4",
    "mb_6",
    "ml_0",
    "ml_0p5",
    "ml_1",
    "ml_1p5",
    "ml_2",
    "ml_3",
    "ml_4",
    "mr_0",
    "mr_0p5",
    "mr_1",
    "mr_1p5",
    "mr_2",
    "mr_3",
    "mr_4",
    "rounded_none",
    "rounded_sm",
    "rounded_md",
    "rounded_lg",
    "rounded_xl",
    "rounded_2xl",
    "rounded_full",
    "border_0",
    "border_1",
    "border_2",
    "border_4",
    "border_t_1",
    "border_b_1",
    "border_l_1",
    "border_r_1",
    "border_t_2",
    "border_b_2",
    "border_l_2",
    "border_r_2",
    "border_dashed",
    "shadow_none",
    "shadow_2xs",
    "shadow_xs",
    "shadow_sm",
    "shadow_md",
    "shadow_lg",
    "shadow_xl",
    "shadow_2xl",
    "text_xs",
    "text_sm",
    "text_base",
    "text_lg",
    "text_xl",
    "text_2xl",
    "text_3xl",
    "text_left",
    "text_center",
    "text_right",
    "italic",
    "underline",
    "line_through",
    "overflow_hidden",
    "overflow_x_hidden",
    "overflow_y_hidden",
    "truncate",
    "text_ellipsis",
    "whitespace_nowrap",
    "whitespace_normal",
    "cursor_pointer",
    "cursor_default",
    "cursor_text",
    "cursor_not_allowed",
    "cursor_grab",
    "cursor_grabbing",
    "cursor_col_resize",
    "cursor_row_resize",
];

/// Every style method the bridge applies, with the expression that applies it to `el` (its
/// first argument is `first: Option<&HotVal>`), sorted by name: a method's index is its id.
pub(super) fn style_methods(gpui: &Path) -> Vec<(&'static str, TokenStream2)> {
    let mut all: Vec<(&'static str, TokenStream2)> = PLAIN_STYLES
        .iter()
        .map(|name| {
            let m = format_ident!("{}", name);
            (*name, quote!(el.#m()))
        })
        .collect();
    all.extend([
        ("v_flex", quote!(el.flex().flex_col())),
        ("h_flex", quote!(el.flex().flex_row().items_center())),
        (
            "flex_shrink",
            quote!({
                let v = first.and_then(hot_ui::HotVal::as_float).unwrap_or(1.0) as f32;
                el.flex_shrink(v)
            }),
        ),
        (
            "flex_grow",
            quote!({
                let v = first.and_then(hot_ui::HotVal::as_float).unwrap_or(1.0) as f32;
                el.flex_grow(v)
            }),
        ),
        ("w", quote!(el.w(need_len()?))),
        ("h", quote!(el.h(need_len()?))),
        ("size", quote!(el.size(need_len()?))),
        ("min_w", quote!(el.min_w(need_len()?))),
        ("max_w", quote!(el.max_w(need_len()?))),
        ("min_h", quote!(el.min_h(need_len()?))),
        ("max_h", quote!(el.max_h(need_len()?))),
        ("flex_basis", quote!(el.flex_basis(need_len()?))),
        ("top", quote!(el.top(need_def()?))),
        ("bottom", quote!(el.bottom(need_def()?))),
        ("left", quote!(el.left(need_def()?))),
        ("right", quote!(el.right(need_def()?))),
        ("p", quote!(el.p(need_def()?))),
        ("px", quote!(el.px(need_def()?))),
        ("py", quote!(el.py(need_def()?))),
        ("pt", quote!(el.pt(need_def()?))),
        ("pb", quote!(el.pb(need_def()?))),
        ("pl", quote!(el.pl(need_def()?))),
        ("pr", quote!(el.pr(need_def()?))),
        ("m", quote!(el.m(need_def()?))),
        ("mx", quote!(el.mx(need_def()?))),
        ("my", quote!(el.my(need_def()?))),
        ("mt", quote!(el.mt(need_def()?))),
        ("mb", quote!(el.mb(need_def()?))),
        ("ml", quote!(el.ml(need_def()?))),
        ("mr", quote!(el.mr(need_def()?))),
        ("gap", quote!(el.gap(need_def()?))),
        ("gap_x", quote!(el.gap_x(need_def()?))),
        ("gap_y", quote!(el.gap_y(need_def()?))),
        ("rounded", quote!(el.rounded(need_abs()?))),
        ("rounded_t", quote!(el.rounded_t(need_abs()?))),
        ("rounded_b", quote!(el.rounded_b(need_abs()?))),
        ("rounded_l", quote!(el.rounded_l(need_abs()?))),
        ("rounded_r", quote!(el.rounded_r(need_abs()?))),
        ("rounded_tl", quote!(el.rounded_tl(need_abs()?))),
        ("rounded_tr", quote!(el.rounded_tr(need_abs()?))),
        ("rounded_bl", quote!(el.rounded_bl(need_abs()?))),
        ("rounded_br", quote!(el.rounded_br(need_abs()?))),
        ("border", quote!(el.border(need_abs()?))),
        ("border_t", quote!(el.border_t(need_abs()?))),
        ("border_b", quote!(el.border_b(need_abs()?))),
        ("border_l", quote!(el.border_l(need_abs()?))),
        ("border_r", quote!(el.border_r(need_abs()?))),
        ("text_size", quote!(el.text_size(need_abs()?))),
        ("line_height", quote!(el.line_height(need_def()?))),
        ("border_t_0", quote!(el.border_t(#gpui::px(0.)))),
        ("border_b_0", quote!(el.border_b(#gpui::px(0.)))),
        ("border_l_0", quote!(el.border_l(#gpui::px(0.)))),
        ("border_r_0", quote!(el.border_r(#gpui::px(0.)))),
        ("bg", quote!(el.bg(need_color()?))),
        ("border_color", quote!(el.border_color(need_color()?))),
        ("text_color", quote!(el.text_color(need_color()?))),
        ("text_bg", quote!(el.text_bg(need_color()?))),
        (
            "text_decoration_color",
            quote!(el.text_decoration_color(need_color()?)),
        ),
        (
            "opacity",
            quote!({
                let v = first
                    .and_then(hot_ui::HotVal::as_float)
                    .ok_or_else(|| "`.opacity()` expects f32".to_string())?;
                el.opacity(v as f32)
            }),
        ),
        (
            "font_family",
            quote!({
                let fam = first.and_then(hot_ui::HotVal::as_str)
                    .ok_or_else(|| "`.font_family()` expects string".to_string())?;
                el.font_family(#gpui::SharedString::from(fam.to_string()))
            }),
        ),
        (
            "font_weight",
            quote!({
                let w = first
                    .and_then(to_font_weight_hot)
                    .ok_or_else(|| "`.font_weight()` expects FontWeight".to_string())?;
                el.font_weight(w)
            }),
        ),
        ("font_thin", quote!(el.font_weight(#gpui::FontWeight::THIN))),
        (
            "font_extralight",
            quote!(el.font_weight(#gpui::FontWeight::EXTRA_LIGHT)),
        ),
        (
            "font_light",
            quote!(el.font_weight(#gpui::FontWeight::LIGHT)),
        ),
        (
            "font_normal",
            quote!(el.font_weight(#gpui::FontWeight::NORMAL)),
        ),
        (
            "font_medium",
            quote!(el.font_weight(#gpui::FontWeight::MEDIUM)),
        ),
        (
            "font_semibold",
            quote!(el.font_weight(#gpui::FontWeight::SEMIBOLD)),
        ),
        ("font_bold", quote!(el.font_weight(#gpui::FontWeight::BOLD))),
        (
            "font_extrabold",
            quote!(el.font_weight(#gpui::FontWeight::EXTRA_BOLD)),
        ),
        (
            "font_black",
            quote!(el.font_weight(#gpui::FontWeight::BLACK)),
        ),
    ]);
    all.sort_by_key(|(name, _)| *name);
    all
}

/// The shared `Styled` dispatcher: by id (the fast interface) and by name.
pub(super) fn styled_dispatch(gpui: &Path) -> TokenStream2 {
    let styles = style_methods(gpui);
    let names = styles.iter().map(|(name, _)| *name);
    let ids = (0..styles.len() as u32).map(proc_macro2::Literal::u32_suffixed);
    let bodies = styles.iter().map(|(_, body)| body);
    quote! {
        /// Every style method the bridge applies, sorted: a method's index is its id.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub const HOT_STYLE_METHODS: &[&str] = &[#(#names),*];

        /// The element methods with an id after the style methods' (`HOT_M_CHILD` is the first).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub const HOT_ELEMENT_METHODS: &[&str] = &[
            "child", "children", "id", "into_any_element", "into_element",
            // `InteractiveElement` (ids from `HOT_M_INTERACTIVE`)
            "occlude", "hover", "on_mouse_down", "on_mouse_up", "on_mouse_up_out",
            "capture_any_mouse_down", "on_key_down", "on_scroll",
            // `StatefulInteractiveElement` (ids from `HOT_M_STATEFUL`)
            "role", "aria_label", "aria_selected", "aria_description", "aria_expanded",
            "aria_level", "on_hover", "overflow_y_scroll", "overflow_x_scroll", "overflow_scroll",
            "active", "on_click",
        ];

        /// The first id of the `InteractiveElement` methods in `HOT_ELEMENT_METHODS`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub const HOT_M_INTERACTIVE: u32 = HOT_M_CHILD + 5;

        /// The first id of the `StatefulInteractiveElement` methods in `HOT_ELEMENT_METHODS`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub const HOT_M_STATEFUL: u32 = HOT_M_INTERACTIVE + 8;

        /// One past the last id.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub const HOT_M_END: u32 = HOT_M_CHILD + HOT_ELEMENT_METHODS.len() as u32;

        /// The id of `.child(..)`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub const HOT_M_CHILD: u32 = HOT_STYLE_METHODS.len() as u32;

        /// The core constructors `GpuiBackend::fn_call` serves, by id.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub const HOT_CORE_FNS: &[&str] = &["div", "v_flex", "h_flex", "px", "rems", "relative"];

        /// `GpuiBackend::method_id`: a style method's index in `HOT_STYLE_METHODS`, or
        /// `HOT_M_CHILD` plus the index in `HOT_ELEMENT_METHODS`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_method_id(name: &str) -> ::std::option::Option<u32> {
            hot_style_id(name).or_else(|| {
                HOT_ELEMENT_METHODS
                    .iter()
                    .position(|m| *m == name)
                    .map(|i| HOT_M_CHILD + i as u32)
            })
        }

        /// The id of style method `method`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_style_id(method: &str) -> ::std::option::Option<u32> {
            HOT_STYLE_METHODS.binary_search(&method).ok().map(|i| i as u32)
        }

        /// Applies style method `id` (named `method`, for messages) to `el`, with `first` its
        /// first argument; `Ok(Err(el))` for an id that is not a style method.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_style_by_id<T: #gpui::Styled>(
            el: T,
            id: u32,
            method: &str,
            first: ::std::option::Option<&hot_ui::HotVal>,
        ) -> ::std::result::Result<::std::result::Result<T, T>, ::std::string::String> {
            let need_len = || {
                first
                    .and_then(to_length_hot)
                    .ok_or_else(|| format!("`.{method}()` expects a length (e.g. `px(8.)`)"))
            };
            let need_def = || {
                first
                    .and_then(to_definite_length_hot)
                    .ok_or_else(|| format!("`.{method}()` expects a definite length (e.g. `px(8.)`)"))
            };
            let need_abs = || {
                first
                    .and_then(to_absolute_length_hot)
                    .ok_or_else(|| format!("`.{method}()` expects an absolute length (e.g. `px(8.)`)"))
            };
            let need_color = || {
                first
                    .and_then(to_hsla_hot)
                    .ok_or_else(|| format!("`.{method}()` expects an Hsla/Rgba color"))
            };
            let out = match id {
                #(#ids => #bodies,)*
                _ => return ::std::result::Result::Ok(::std::result::Result::Err(el)),
            };
            ::std::result::Result::Ok(::std::result::Result::Ok(out))
        }

        /// Uniform `Styled` method dispatcher shared across `Div`, `Stateful<Div>`,
        /// `ObservedElement<Stateful<Div>>`, `Scrollable<...>`, `StyleRefinement`, `Button`, `Icon`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn apply_styled_method<T: #gpui::Styled>(
            el: T,
            method: &str,
            args: &[hot_ui::RtVal<GpuiBackend>],
        ) -> ::std::result::Result<::std::result::Result<T, T>, ::std::string::String> {
            match hot_style_id(method) {
                ::std::option::Option::Some(id) => {
                    hot_style_by_id(el, id, method, args.first().and_then(hot_ui::RtVal::as_hot))
                }
                ::std::option::Option::None => ::std::result::Result::Ok(::std::result::Result::Err(el)),
            }
        }
    }
}

/// The shared `ParentElement`, `InteractiveElement` and `StatefulInteractiveElement` dispatchers and event payload converters.
pub(super) fn element_dispatch(gpui: &Path) -> TokenStream2 {
    quote! {
        /// Uniform `ParentElement` dispatcher (`.child`, `.children`).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn apply_parent_method<T: #gpui::ParentElement>(
            el: T,
            method: &str,
            mut args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
        ) -> ::std::result::Result<
            ::std::result::Result<T, (T, ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>)>,
            ::std::string::String,
        > {
            match method {
                "child" => {
                    let arg = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| "`.child()` expects 1 argument".to_string())?;
                    let child = rt_to_any_element(arg)?;
                    ::std::result::Result::Ok(::std::result::Result::Ok(el.child(child)))
                }
                "children" => {
                    let arg = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| "`.children()` expects an iterable".to_string())?;
                    let mut elems = ::std::vec::Vec::new();
                    match arg {
                        hot_ui::RtVal::List(items) => {
                            for it in items {
                                elems.push(rt_to_any_element(it)?);
                            }
                        }
                        hot_ui::RtVal::Data(hot_ui::HotVal::List(items)) => {
                            for it in items.iter() {
                                elems.push(rt_to_any_element(hot_ui::RtVal::Data(it.clone()))?);
                            }
                        }
                        hot_ui::RtVal::Opt(::std::option::Option::Some(inner)) => {
                            elems.push(rt_to_any_element(*inner)?);
                        }
                        hot_ui::RtVal::Opt(::std::option::Option::None)
                        | hot_ui::RtVal::Data(hot_ui::HotVal::Opt(::std::option::Option::None)) => {}
                        hot_ui::RtVal::Data(hot_ui::HotVal::Opt(::std::option::Option::Some(inner))) => {
                            elems.push(rt_to_any_element(hot_ui::RtVal::Data(*inner))?);
                        }
                        other => {
                            return ::std::result::Result::Err(format!(
                                "`.children()` expects a list or Option, got {}",
                                other.kind_name()
                            ));
                        }
                    }
                    ::std::result::Result::Ok(::std::result::Result::Ok(el.children(elems)))
                }
                _ => ::std::result::Result::Ok(::std::result::Result::Err((el, args))),
            }
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn modifiers_to_hot(m: &#gpui::Modifiers) -> hot_ui::HotVal {
            hot_ui::HotVal::new_struct(
                "Modifiers",
                vec![
                    (::std::rc::Rc::from("shift"), hot_ui::HotVal::Bool(m.shift)),
                    (::std::rc::Rc::from("control"), hot_ui::HotVal::Bool(m.control)),
                    (::std::rc::Rc::from("alt"), hot_ui::HotVal::Bool(m.alt)),
                    (::std::rc::Rc::from("platform"), hot_ui::HotVal::Bool(m.platform)),
                    (::std::rc::Rc::from("function"), hot_ui::HotVal::Bool(m.function)),
                ],
            )
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn point_to_hot(p: #gpui::Point<#gpui::Pixels>) -> hot_ui::HotVal {
            hot_ui::HotVal::new_struct(
                "Point",
                vec![
                    (::std::rc::Rc::from("x"), hot_ui::HotVal::opaque(p.x)),
                    (::std::rc::Rc::from("y"), hot_ui::HotVal::opaque(p.y)),
                ],
            )
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn mouse_down_to_hot(ev: &#gpui::MouseDownEvent) -> hot_ui::HotVal {
            hot_ui::HotVal::new_struct(
                "MouseDownEvent",
                vec![
                    (::std::rc::Rc::from("click_count"), hot_ui::HotVal::Int(ev.click_count as i64)),
                    (::std::rc::Rc::from("position"), point_to_hot(ev.position)),
                    (::std::rc::Rc::from("modifiers"), modifiers_to_hot(&ev.modifiers)),
                    (::std::rc::Rc::from("button"), hot_ui::HotVal::opaque(ev.button)),
                ],
            )
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn mouse_up_to_hot(ev: &#gpui::MouseUpEvent) -> hot_ui::HotVal {
            hot_ui::HotVal::new_struct(
                "MouseUpEvent",
                vec![
                    (::std::rc::Rc::from("click_count"), hot_ui::HotVal::Int(ev.click_count as i64)),
                    (::std::rc::Rc::from("position"), point_to_hot(ev.position)),
                    (::std::rc::Rc::from("modifiers"), modifiers_to_hot(&ev.modifiers)),
                    (::std::rc::Rc::from("button"), hot_ui::HotVal::opaque(ev.button)),
                ],
            )
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn key_down_to_hot(ev: &#gpui::KeyDownEvent) -> hot_ui::HotVal {
            hot_ui::HotVal::new_struct(
                "KeyDownEvent",
                vec![
                    (
                        ::std::rc::Rc::from("keystroke"),
                        hot_ui::HotVal::new_struct(
                            "Keystroke",
                            vec![
                                (::std::rc::Rc::from("key"), hot_ui::HotVal::str(ev.keystroke.key.as_str())),
                                (
                                    ::std::rc::Rc::from("key_char"),
                                    match &ev.keystroke.key_char {
                                        ::std::option::Option::Some(c) => {
                                            hot_ui::HotVal::some(hot_ui::HotVal::str(c.as_str()))
                                        }
                                        ::std::option::Option::None => hot_ui::HotVal::none(),
                                    },
                                ),
                                (
                                    ::std::rc::Rc::from("modifiers"),
                                    modifiers_to_hot(&ev.keystroke.modifiers),
                                ),
                            ],
                        ),
                    ),
                    (::std::rc::Rc::from("is_held"), hot_ui::HotVal::Bool(ev.is_held)),
                ],
            )
        }

        /// Uniform `InteractiveElement` dispatcher (`.occlude`, `.hover`, `.on_mouse_down`,
        /// `.on_mouse_up`, `.on_mouse_up_out`, `.capture_any_mouse_down`, `.on_key_down`,
        /// `.on_scroll`).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn apply_interactive_method<T: #gpui::InteractiveElement>(
            el: T,
            method: &str,
            mut args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<
            ::std::result::Result<T, (T, ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>)>,
            ::std::string::String,
        > {
            let out = apply_interactive_method_args(
                el,
                method,
                &mut hot_ui::Args::from_vals(&mut args),
                ctx,
            )?;
            ::std::result::Result::Ok(out.map_err(|el| (el, args)))
        }

        /// `apply_interactive_method` with the arguments read where they stand: the element back
        /// in `Err` when the method is not one of these.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn apply_interactive_method_args<T: #gpui::InteractiveElement>(
            el: T,
            method: &str,
            args: &mut hot_ui::Args<'_, GpuiBackend>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<::std::result::Result<T, T>, ::std::string::String> {
            match method {
                "occlude" => ::std::result::Result::Ok(::std::result::Result::Ok(el.occlude())),
                "hover" => {
                    let cl = match args.closure(0) {
                        ::std::option::Option::Some(cl) => cl,
                        ::std::option::Option::None if args.is_empty() => {
                            return ::std::result::Result::Err("`.hover(|s| ...)` expects a closure".to_string());
                        }
                        ::std::option::Option::None => return ::std::result::Result::Err("`.hover` expects a closure".to_string()),
                    };
                    let mut err_slot: ::std::option::Option<::std::string::String> =
                        ::std::option::Option::None;
                    let out = el.hover(|style| {
                        match ctx.call_closure(&cl, vec![hot_ui::RtVal::Node(BuiltNode::Style(style))]) {
                            ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Style(next))) => next,
                            ::std::result::Result::Ok(_) => {
                                err_slot = ::std::option::Option::Some(
                                    "`.hover` closure must return a StyleRefinement".to_string(),
                                );
                                #gpui::StyleRefinement::default()
                            }
                            ::std::result::Result::Err(e) => {
                                err_slot = ::std::option::Option::Some(e);
                                #gpui::StyleRefinement::default()
                            }
                        }
                    });
                    if let ::std::option::Option::Some(e) = err_slot {
                        return ::std::result::Result::Err(e);
                    }
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                "on_mouse_down" => {
                    if args.len() != 2 {
                        return ::std::result::Result::Err(
                            "`.on_mouse_down(button, |ev, win, cx| ...)` expects 2 arguments"
                                .to_string(),
                        );
                    }
                    let ::std::option::Option::Some(cl) = args.closure(1) else {
                        return ::std::result::Result::Err(
                            "`.on_mouse_down` second argument must be a closure".to_string(),
                        );
                    };
                    let btn = args.hot(0).and_then(to_mouse_button_hot).unwrap_or(#gpui::MouseButton::Left);
                    let backend = ctx.backend.clone();
                    let out = el.on_mouse_down(btn, move |ev, window, cx| {
                        let ev_val = mouse_down_to_hot(ev);
                        let call_args = match cl.arity() {
                            0 => ::std::vec::Vec::new(),
                            1 => vec![hot_ui::RtVal::Data(ev_val)],
                            2 => vec![hot_ui::RtVal::Window, hot_ui::RtVal::Cx],
                            _ => vec![
                                hot_ui::RtVal::Data(ev_val),
                                hot_ui::RtVal::Window,
                                hot_ui::RtVal::Cx,
                            ],
                        };
                        let _ = hot_ui::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        );
                    });
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                "on_mouse_up" => {
                    if args.len() != 2 {
                        return ::std::result::Result::Err(
                            "`.on_mouse_up(button, |ev, win, cx| ...)` expects 2 arguments"
                                .to_string(),
                        );
                    }
                    let ::std::option::Option::Some(cl) = args.closure(1) else {
                        return ::std::result::Result::Err(
                            "`.on_mouse_up` second argument must be a closure".to_string(),
                        );
                    };
                    let btn = args.hot(0).and_then(to_mouse_button_hot).unwrap_or(#gpui::MouseButton::Left);
                    let backend = ctx.backend.clone();
                    let out = el.on_mouse_up(btn, move |ev, window, cx| {
                        let ev_val = mouse_up_to_hot(ev);
                        let call_args = match cl.arity() {
                            0 => ::std::vec::Vec::new(),
                            1 => vec![hot_ui::RtVal::Data(ev_val)],
                            2 => vec![hot_ui::RtVal::Window, hot_ui::RtVal::Cx],
                            _ => vec![
                                hot_ui::RtVal::Data(ev_val),
                                hot_ui::RtVal::Window,
                                hot_ui::RtVal::Cx,
                            ],
                        };
                        let _ = hot_ui::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        );
                    });
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                "on_mouse_up_out" => {
                    if args.len() != 2 {
                        return ::std::result::Result::Err(
                            "`.on_mouse_up_out(button, |ev, win, cx| ...)` expects 2 arguments"
                                .to_string(),
                        );
                    }
                    let ::std::option::Option::Some(cl) = args.closure(1) else {
                        return ::std::result::Result::Err(
                            "`.on_mouse_up_out` second argument must be a closure".to_string(),
                        );
                    };
                    let btn = args.hot(0).and_then(to_mouse_button_hot).unwrap_or(#gpui::MouseButton::Left);
                    let backend = ctx.backend.clone();
                    let out = el.on_mouse_up_out(btn, move |ev, window, cx| {
                        let ev_val = mouse_up_to_hot(ev);
                        let call_args = match cl.arity() {
                            0 => ::std::vec::Vec::new(),
                            1 => vec![hot_ui::RtVal::Data(ev_val)],
                            2 => vec![hot_ui::RtVal::Window, hot_ui::RtVal::Cx],
                            _ => vec![
                                hot_ui::RtVal::Data(ev_val),
                                hot_ui::RtVal::Window,
                                hot_ui::RtVal::Cx,
                            ],
                        };
                        let _ = hot_ui::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        );
                    });
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                "capture_any_mouse_down" => {
                    let cl = match args.closure(0) {
                        ::std::option::Option::Some(cl) => cl,
                        ::std::option::Option::None if args.is_empty() => {
                            return ::std::result::Result::Err("`.capture_any_mouse_down(|ev, win, cx| ...)` expects a closure".to_string());
                        }
                        ::std::option::Option::None => return ::std::result::Result::Err("`.capture_any_mouse_down` expects a closure".to_string()),
                    };
                    let backend = ctx.backend.clone();
                    let out = el.capture_any_mouse_down(move |ev, window, cx| {
                        let ev_val = mouse_down_to_hot(ev);
                        let call_args = match cl.arity() {
                            0 => ::std::vec::Vec::new(),
                            1 => vec![hot_ui::RtVal::Data(ev_val)],
                            2 => vec![hot_ui::RtVal::Window, hot_ui::RtVal::Cx],
                            _ => vec![
                                hot_ui::RtVal::Data(ev_val),
                                hot_ui::RtVal::Window,
                                hot_ui::RtVal::Cx,
                            ],
                        };
                        let _ = hot_ui::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        );
                    });
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                "on_key_down" => {
                    let cl = match args.closure(0) {
                        ::std::option::Option::Some(cl) => cl,
                        ::std::option::Option::None if args.is_empty() => {
                            return ::std::result::Result::Err("`.on_key_down(|ev, win, cx| ...)` expects a closure".to_string());
                        }
                        ::std::option::Option::None => return ::std::result::Result::Err("`.on_key_down` expects a closure".to_string()),
                    };
                    let backend = ctx.backend.clone();
                    let out = el.on_key_down(move |ev, window, cx| {
                        let ev_val = key_down_to_hot(ev);
                        let call_args = match cl.arity() {
                            0 => ::std::vec::Vec::new(),
                            1 => vec![hot_ui::RtVal::Data(ev_val)],
                            2 => vec![hot_ui::RtVal::Window, hot_ui::RtVal::Cx],
                            _ => vec![
                                hot_ui::RtVal::Data(ev_val),
                                hot_ui::RtVal::Window,
                                hot_ui::RtVal::Cx,
                            ],
                        };
                        let _ = hot_ui::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        );
                    });
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                "on_scroll" => {
                    let cl = match args.closure(0) {
                        ::std::option::Option::Some(cl) => cl,
                        ::std::option::Option::None if args.is_empty() => {
                            return ::std::result::Result::Err("`.on_scroll(|ev, win, cx| ...)` expects a closure".to_string());
                        }
                        ::std::option::Option::None => return ::std::result::Result::Err("`.on_scroll` expects a closure".to_string()),
                    };
                    let backend = ctx.backend.clone();
                    let out = el.on_scroll(move |ev, window, cx| {
                        let ev_val = hot_ui::HotVal::new_struct(
                            "ScrollEvent",
                            vec![
                                (::std::rc::Rc::from("position"), point_to_hot(ev.position)),
                                (::std::rc::Rc::from("modifiers"), modifiers_to_hot(&ev.modifiers)),
                            ],
                        );
                        let call_args = match cl.arity() {
                            0 => ::std::vec::Vec::new(),
                            1 => vec![hot_ui::RtVal::Data(ev_val)],
                            2 => vec![hot_ui::RtVal::Window, hot_ui::RtVal::Cx],
                            _ => vec![
                                hot_ui::RtVal::Data(ev_val),
                                hot_ui::RtVal::Window,
                                hot_ui::RtVal::Cx,
                            ],
                        };
                        let _ = hot_ui::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        );
                    });
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                _ => ::std::result::Result::Ok(::std::result::Result::Err(el)),
            }
        }

        /// Uniform `StatefulInteractiveElement` dispatcher (`.role`, `.aria_label`,
        /// `.aria_selected`, `.aria_description`, `.aria_expanded`, `.aria_level`, `.active`,
        /// `.on_click`, `.on_hover`, `.overflow_y_scroll`, `.overflow_x_scroll`,
        /// `.overflow_scroll`).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn apply_stateful_method<T: #gpui::StatefulInteractiveElement>(
            el: T,
            method: &str,
            mut args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<
            ::std::result::Result<T, (T, ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>)>,
            ::std::string::String,
        > {
            let out = apply_stateful_method_args(
                el,
                method,
                &mut hot_ui::Args::from_vals(&mut args),
                ctx,
            )?;
            ::std::result::Result::Ok(out.map_err(|el| (el, args)))
        }

        /// `apply_stateful_method` with the arguments read where they stand: the element back in
        /// `Err` when the method is not one of these.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn apply_stateful_method_args<T: #gpui::StatefulInteractiveElement>(
            el: T,
            method: &str,
            args: &mut hot_ui::Args<'_, GpuiBackend>,
            ctx: &mut hot_ui::Ctx<'_, GpuiBackend>,
        ) -> ::std::result::Result<::std::result::Result<T, T>, ::std::string::String> {
            match method {
                "role" => {
                    let r = args
                        .hot(0)
                        .and_then(to_role_hot)
                        .ok_or_else(|| "`.role()` expects a `Role` variant".to_string())?;
                    ::std::result::Result::Ok(::std::result::Result::Ok(el.role(r)))
                }
                "aria_label" => {
                    let s = args
                        .str(0)
                        .ok_or_else(|| "`.aria_label()` expects a string".to_string())?;
                    ::std::result::Result::Ok(::std::result::Result::Ok(
                        el.aria_label(#gpui::SharedString::from(s.to_string())),
                    ))
                }
                "aria_selected" => {
                    let b = args
                        .bool(0)
                        .ok_or_else(|| "`.aria_selected()` expects a bool".to_string())?;
                    ::std::result::Result::Ok(::std::result::Result::Ok(el.aria_selected(b)))
                }
                "aria_description" => {
                    let s = args
                        .str(0)
                        .ok_or_else(|| "`.aria_description()` expects a string".to_string())?;
                    ::std::result::Result::Ok(::std::result::Result::Ok(
                        el.aria_description(#gpui::SharedString::from(s.to_string())),
                    ))
                }
                "aria_expanded" => {
                    let b = args
                        .bool(0)
                        .ok_or_else(|| "`.aria_expanded()` expects a bool".to_string())?;
                    ::std::result::Result::Ok(::std::result::Result::Ok(el.aria_expanded(b)))
                }
                "aria_level" => {
                    let n = args
                        .hot(0)
                        .and_then(hot_ui::HotVal::as_int)
                        .ok_or_else(|| "`.aria_level()` expects a usize".to_string())?;
                    ::std::result::Result::Ok(::std::result::Result::Ok(
                        el.aria_level(n.max(0) as usize),
                    ))
                }
                "on_hover" => {
                    let cl = match args.closure(0) {
                        ::std::option::Option::Some(cl) => cl,
                        ::std::option::Option::None if args.is_empty() => {
                            return ::std::result::Result::Err("`.on_hover(|hovered, win, cx| ...)` expects a closure".to_string());
                        }
                        ::std::option::Option::None => return ::std::result::Result::Err("`.on_hover` expects a closure".to_string()),
                    };
                    let backend = ctx.backend.clone();
                    let out = el.on_hover(move |hovered, window, cx| {
                        let call_args = match cl.arity() {
                            0 => ::std::vec::Vec::new(),
                            1 => vec![hot_ui::RtVal::Data(hot_ui::HotVal::Bool(*hovered))],
                            2 => vec![
                                hot_ui::RtVal::Data(hot_ui::HotVal::Bool(*hovered)),
                                hot_ui::RtVal::Cx,
                            ],
                            _ => vec![
                                hot_ui::RtVal::Data(hot_ui::HotVal::Bool(*hovered)),
                                hot_ui::RtVal::Window,
                                hot_ui::RtVal::Cx,
                            ],
                        };
                        let _ = hot_ui::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        );
                    });
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                "overflow_y_scroll" => {
                    ::std::result::Result::Ok(::std::result::Result::Ok(el.overflow_y_scroll()))
                }
                "overflow_x_scroll" => {
                    ::std::result::Result::Ok(::std::result::Result::Ok(el.overflow_x_scroll()))
                }
                "overflow_scroll" => {
                    ::std::result::Result::Ok(::std::result::Result::Ok(el.overflow_scroll()))
                }
                "active" => {
                    let cl = match args.closure(0) {
                        ::std::option::Option::Some(cl) => cl,
                        ::std::option::Option::None if args.is_empty() => {
                            return ::std::result::Result::Err("`.active(|s| ...)` expects a closure".to_string());
                        }
                        ::std::option::Option::None => return ::std::result::Result::Err("`.active` expects a closure".to_string()),
                    };
                    let mut err_slot: ::std::option::Option<::std::string::String> =
                        ::std::option::Option::None;
                    let out = el.active(|style| {
                        match ctx.call_closure(&cl, vec![hot_ui::RtVal::Node(BuiltNode::Style(style))]) {
                            ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Style(next))) => next,
                            ::std::result::Result::Ok(_) => {
                                err_slot = ::std::option::Option::Some(
                                    "`.active` closure must return a StyleRefinement".to_string(),
                                );
                                #gpui::StyleRefinement::default()
                            }
                            ::std::result::Result::Err(e) => {
                                err_slot = ::std::option::Option::Some(e);
                                #gpui::StyleRefinement::default()
                            }
                        }
                    });
                    if let ::std::option::Option::Some(e) = err_slot {
                        return ::std::result::Result::Err(e);
                    }
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                "on_click" => {
                    let cl = match args.closure(0) {
                        ::std::option::Option::Some(cl) => cl,
                        ::std::option::Option::None if args.is_empty() => {
                            return ::std::result::Result::Err("`.on_click(|ev, win, cx| ...)` expects a closure".to_string());
                        }
                        ::std::option::Option::None => return ::std::result::Result::Err("`.on_click` expects a closure".to_string()),
                    };
                    let backend = ctx.backend.clone();
                    let out = el.on_click(move |_ev, window, cx| {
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
                        let _ = hot_ui::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        );
                    });
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                _ => ::std::result::Result::Ok(::std::result::Result::Err(el)),
            }
        }
    }
}

/// `impl UiBackend for GpuiBackend`.
pub(super) fn backend_impl(gpui: &Path) -> TokenStream2 {
    quote! {
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl hot_ui::UiBackend for GpuiBackend {
            type Window = #gpui::Window;
            type Cx = #gpui::App;
            type Node = BuiltNode;
            type Element = #gpui::AnyElement;
            type State = #gpui::Entity<hot_ui::HotVal>;

            fn host(&self) -> &hot_ui::HostTable<Self> {
                &self.host
            }

            fn call_fn(
                &self,
                path: &[::std::string::String],
                args: ::std::vec::Vec<hot_ui::RtVal<Self>>,
                _ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<Self>>, ::std::string::String> {
                use #gpui::Styled as _;
                let last = path.last().map(::std::string::String::as_str).unwrap_or("");
                let joined = path.join("::");
                match (joined.as_str(), last) {
                    ("Duration::from_millis" | "Duration::from_secs", _) => {
                        let n = args
                            .first()
                            .and_then(hot_ui::RtVal::as_hot)
                            .and_then(hot_ui::HotVal::as_int)
                            .and_then(|i| u64::try_from(i).ok())
                            .ok_or_else(|| format!("`{joined}` expects a u64"))?;
                        let d = if last == "from_secs" {
                            ::std::time::Duration::from_secs(n)
                        } else {
                            ::std::time::Duration::from_millis(n)
                        };
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Data(
                            hot_ui::HotVal::opaque(d),
                        )))
                    }
                    (_, "div") if path.len() == 1 || joined.ends_with("::div") => {
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Node(
                            BuiltNode::Div(#gpui::div()),
                        )))
                    }
                    (_, "v_flex") if path.len() == 1 || joined.ends_with("::v_flex") => {
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Node(
                            BuiltNode::Div(#gpui::div().flex().flex_col()),
                        )))
                    }
                    (_, "h_flex") if path.len() == 1 || joined.ends_with("::h_flex") => {
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Node(
                            BuiltNode::Div(#gpui::div().flex().flex_row().items_center()),
                        )))
                    }
                    (_, "px") if path.len() == 1 || joined.ends_with("::px") => {
                        let v = args
                            .first()
                            .and_then(hot_ui::RtVal::as_f64)
                            .ok_or_else(|| "`px(n)` expects a number".to_string())?;
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Data(
                            hot_ui::HotVal::opaque(#gpui::px(v as f32)),
                        )))
                    }
                    (_, "rems") if path.len() == 1 || joined.ends_with("::rems") => {
                        let v = args
                            .first()
                            .and_then(hot_ui::RtVal::as_f64)
                            .ok_or_else(|| "`rems(n)` expects a number".to_string())?;
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Data(
                            hot_ui::HotVal::opaque(#gpui::rems(v as f32)),
                        )))
                    }
                    (_, "relative") if path.len() == 1 || joined.ends_with("::relative") => {
                        let v = args
                            .first()
                            .and_then(hot_ui::RtVal::as_f64)
                            .ok_or_else(|| "`relative(n)` expects a number".to_string())?;
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Data(
                            hot_ui::HotVal::opaque(#gpui::relative(v as f32)),
                        )))
                    }
                    ("SharedString::from" | "SharedString::new", _) => {
                        let s = args
                            .first()
                            .and_then(hot_ui::RtVal::as_str)
                            .unwrap_or("")
                            .to_string();
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Data(
                            hot_ui::HotVal::str(s),
                        )))
                    }
                    ("ElementId::from" | "ElementId::Name" | "ElementId::Integer", _) => {
                        let id = args
                            .first()
                            .and_then(to_element_id)
                            .ok_or_else(|| "`ElementId::from` expects string, integer, or (str, usize)".to_string())?;
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Data(
                            hot_ui::HotVal::opaque(id),
                        )))
                    }
                    ("ElementId::NamedInteger", _) => {
                        let pair = hot_ui::HotVal::tuple(
                            args.iter()
                                .take(2)
                                .map(|a| a.as_hot().cloned().unwrap_or_default())
                                .collect(),
                        );
                        let id = to_element_id(&hot_ui::RtVal::Data(pair)).ok_or_else(|| {
                            "`ElementId::NamedInteger(name, index)` expects a string and a usize".to_string()
                        })?;
                        ::std::result::Result::Ok(::std::option::Option::Some(hot_ui::RtVal::Data(
                            hot_ui::HotVal::opaque(id),
                        )))
                    }
                    _ => ::std::result::Result::Ok(::std::option::Option::None),
                }
            }

            fn path_value(&self, path: &[::std::string::String]) -> ::std::option::Option<hot_ui::RtVal<Self>> {
                if path.len() >= 2 {
                    let ty = path[path.len() - 2].as_str();
                    let member = path[path.len() - 1].as_str();
                    if ty == "Role" {
                        return role_by_name(member)
                            .map(|r| hot_ui::RtVal::Data(hot_ui::HotVal::opaque(r)));
                    }
                    if ty == "FontWeight" {
                        let w = match member {
                            "THIN" => #gpui::FontWeight::THIN,
                            "EXTRA_LIGHT" => #gpui::FontWeight::EXTRA_LIGHT,
                            "LIGHT" => #gpui::FontWeight::LIGHT,
                            "NORMAL" => #gpui::FontWeight::NORMAL,
                            "MEDIUM" => #gpui::FontWeight::MEDIUM,
                            "SEMIBOLD" => #gpui::FontWeight::SEMIBOLD,
                            "BOLD" => #gpui::FontWeight::BOLD,
                            "EXTRA_BOLD" => #gpui::FontWeight::EXTRA_BOLD,
                            "BLACK" => #gpui::FontWeight::BLACK,
                            _ => return ::std::option::Option::None,
                        };
                        return ::std::option::Option::Some(hot_ui::RtVal::Data(
                            hot_ui::HotVal::opaque(w),
                        ));
                    }
                    if ty == "MouseButton" {
                        let b = match member {
                            "Left" => #gpui::MouseButton::Left,
                            "Right" => #gpui::MouseButton::Right,
                            "Middle" => #gpui::MouseButton::Middle,
                            _ => return ::std::option::Option::None,
                        };
                        return ::std::option::Option::Some(hot_ui::RtVal::Data(
                            hot_ui::HotVal::opaque(b),
                        ));
                    }
                }
                ::std::option::Option::None
            }

            fn node_method_in_place(
                &self,
                node: &mut Self::Node,
                method: &str,
                args: &mut ::std::vec::Vec<hot_ui::RtVal<Self>>,
                ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<bool, ::std::string::String> {
                if method == "id" || method == "into_any_element" || method == "into_element" {
                    return ::std::result::Result::Ok(false);
                }
                let intercepted = self
                    .transitions
                    .iter()
                    .any(|(only, _)| only.is_none_or(|m| m.contains(&method)));
                match node {
                    BuiltNode::Div(d) if !intercepted => hot_apply_in_place(d, method, args),
                    BuiltNode::StatefulDiv(s) if !intercepted => hot_apply_in_place(s, method, args),
                    BuiltNode::Style(st) => {
                        ::std::result::Result::Ok(apply_styled_method(HotStyleMut(st), method, args)?.is_ok())
                    }
                    BuiltNode::Custom(c) => c.apply_method_in_place(method, args, ctx),
                    _ => ::std::result::Result::Ok(false),
                }
            }

            fn method_id(&self, name: &str) -> ::std::option::Option<u32> {
                hot_method_id(name)
            }

            fn style_op(&self, method: &str, args: &[hot_ui::HotVal]) -> ::std::option::Option<u32> {
                let id = hot_style_id(method)?;
                // Only arguments the method accepts: it must apply to a scratch style.
                let mut scratch = #gpui::StyleRefinement::default();
                match hot_style_by_id(HotStyleMut(&mut scratch), id, method, args.first()) {
                    ::std::result::Result::Ok(::std::result::Result::Ok(_)) => ::std::option::Option::Some(id),
                    _ => ::std::option::Option::None,
                }
            }

            fn apply_style_batch(
                &self,
                node: &mut Self::Node,
                batch: &hot_ui::StyleBatch,
                ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<bool, ::std::string::String> {
                use #gpui::Styled as _;
                if matches!(node, BuiltNode::Div(_) | BuiltNode::StatefulDiv(_))
                    && batch
                        .ops()
                        .iter()
                        .any(|op| self.intercepts(op.name(), ::std::option::Option::Some(op.id())))
                {
                    return ::std::result::Result::Ok(false);
                }
                let style = match node {
                    BuiltNode::Div(d) => d.style(),
                    BuiltNode::StatefulDiv(s) => s.style(),
                    BuiltNode::Style(st) => st,
                    BuiltNode::Custom(c) => match c.style_mut() {
                        ::std::option::Option::Some(st) => st,
                        ::std::option::Option::None => return ::std::result::Result::Ok(false),
                    },
                    BuiltNode::Any(_) => return ::std::result::Result::Ok(false),
                };
                for op in batch.ops() {
                    // `style_op` declared only style methods, so none is left unapplied.
                    let _ = hot_style_by_id(HotStyleMut(&mut *style), op.id(), op.name(), op.args().first())?;
                }
                ::std::result::Result::Ok(true)
            }

            fn fn_id(&self, path: &[::std::string::String]) -> ::std::option::Option<u32> {
                match path {
                    [one] => HOT_CORE_FNS.iter().position(|f| f == one).map(|i| i as u32),
                    _ => ::std::option::Option::None,
                }
            }

            fn node_call(
                &self,
                node: &mut Self::Node,
                method: &str,
                id: ::std::option::Option<u32>,
                args: &mut hot_ui::Args<'_, Self>,
                ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<hot_ui::NodeCall<Self>, ::std::string::String> {
                // A method a node transition intercepts goes to the transition (through
                // `node_method` below) on a `Div` or `Stateful<Div>`.
                let intercepted = matches!(node, BuiltNode::Div(_) | BuiltNode::StatefulDiv(_))
                    && self.intercepts(method, id);
                if !intercepted {
                    let applied = match node {
                        BuiltNode::Div(d) => hot_interactive_in_place(d, method, id, args, ctx)?,
                        BuiltNode::StatefulDiv(s) => hot_stateful_in_place(s, method, id, args, ctx)?,
                        BuiltNode::Style(st) => hot_style_in_place_args(st, method, id, args)?,
                        BuiltNode::Custom(c) => c.apply_method_args(method, id, args, ctx)?,
                        BuiltNode::Any(_) => false,
                    };
                    if applied {
                        return ::std::result::Result::Ok(hot_ui::NodeCall::Applied);
                    }
                }
                // Everything else (a transition, `.id(..)`, `.into_any_element()`, a custom
                // node's own methods, an unknown method) is `node_method` on the node taken out
                // of its place, and what it returns goes back there.
                let taken = ::std::mem::replace(node, BuiltNode::Style(::std::default::Default::default()));
                match self.node_method(taken, method, args.take_vec(), ctx)? {
                    hot_ui::RtVal::Node(next) => {
                        *node = next;
                        ::std::result::Result::Ok(hot_ui::NodeCall::Applied)
                    }
                    other => ::std::result::Result::Ok(hot_ui::NodeCall::Value(other)),
                }
            }

            fn fn_call(
                &self,
                path: &[::std::string::String],
                id: ::std::option::Option<u32>,
                args: &mut hot_ui::Args<'_, Self>,
                ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<Self>>, ::std::string::String> {
                use #gpui::Styled as _;
                let number = |what: &str| {
                    args.f64(0)
                        .map(|v| v as f32)
                        .ok_or_else(|| format!("`{what}(n)` expects a number"))
                };
                // Ids index `HOT_CORE_FNS`.
                let v = match id {
                    ::std::option::Option::Some(0) => hot_ui::RtVal::Node(BuiltNode::Div(#gpui::div())),
                    ::std::option::Option::Some(1) => {
                        hot_ui::RtVal::Node(BuiltNode::Div(#gpui::div().flex().flex_col()))
                    }
                    ::std::option::Option::Some(2) => hot_ui::RtVal::Node(BuiltNode::Div(
                        #gpui::div().flex().flex_row().items_center(),
                    )),
                    ::std::option::Option::Some(3) => {
                        hot_ui::RtVal::Data(hot_ui::HotVal::opaque(#gpui::px(number("px")?)))
                    }
                    ::std::option::Option::Some(4) => {
                        hot_ui::RtVal::Data(hot_ui::HotVal::opaque(#gpui::rems(number("rems")?)))
                    }
                    ::std::option::Option::Some(5) => {
                        hot_ui::RtVal::Data(hot_ui::HotVal::opaque(#gpui::relative(number("relative")?)))
                    }
                    _ => return self.call_fn(path, args.take_vec(), ctx),
                };
                ::std::result::Result::Ok(::std::option::Option::Some(v))
            }

            fn node_method(
                &self,
                node: Self::Node,
                method: &str,
                args: ::std::vec::Vec<hot_ui::RtVal<Self>>,
                ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<hot_ui::RtVal<Self>, ::std::string::String> {
                use #gpui::{InteractiveElement as _, IntoElement as _};

                if method == "into_any_element" || method == "into_element" {
                    return ::std::result::Result::Ok(hot_ui::RtVal::Element(node.into_any_element()));
                }

                // Allow registered transition hooks (e.g. `bind_gpui_kit!`'s `.test_support()`
                // and `.overflow_y_scrollbar()`) to intercept `Div` / `StatefulDiv` without
                // acquiring a global lock or cloning hooks per method call.
                let (node, args) = if !matches!(node, BuiltNode::Custom(_)) && !self.transitions.is_empty() {
                    let mut cur_node = node;
                    let mut cur_args = args;
                    for (only, hook) in self.transitions.iter() {
                        if only.is_some_and(|m| !m.contains(&method)) {
                            continue;
                        }
                        match hook(cur_node, method, cur_args, ctx)? {
                            ::std::result::Result::Ok(res) => return ::std::result::Result::Ok(res),
                            ::std::result::Result::Err((n, a)) => {
                                cur_node = n;
                                cur_args = a;
                            }
                        }
                    }
                    (cur_node, cur_args)
                } else {
                    (node, args)
                };

                match node {
                    BuiltNode::Div(d) => {
                        if method == "id" {
                            let id = args
                                .first()
                                .and_then(to_element_id)
                                .ok_or_else(|| "`.id()` expects &str, usize, or (&str, usize)".to_string())?;
                            return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                BuiltNode::StatefulDiv(d.id(id)),
                            ));
                        }
                        let d = match apply_styled_method(d, method, &args)? {
                            ::std::result::Result::Ok(d) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Div(d)))
                            }
                            ::std::result::Result::Err(d) => d,
                        };
                        let (d, args) = match apply_parent_method(d, method, args)? {
                            ::std::result::Result::Ok(d) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Div(d)))
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        match apply_interactive_method(d, method, args, ctx)? {
                            ::std::result::Result::Ok(d) => {
                                ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Div(d)))
                            }
                            ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                                "unknown method `.{method}()` on Div"
                            )),
                        }
                    }
                    BuiltNode::StatefulDiv(s) => {
                        let s = match apply_styled_method(s, method, &args)? {
                            ::std::result::Result::Ok(s) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::StatefulDiv(s),
                                ))
                            }
                            ::std::result::Result::Err(s) => s,
                        };
                        let (s, args) = match apply_parent_method(s, method, args)? {
                            ::std::result::Result::Ok(s) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::StatefulDiv(s),
                                ))
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        let (s, args) = match apply_interactive_method(s, method, args, ctx)? {
                            ::std::result::Result::Ok(s) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::StatefulDiv(s),
                                ))
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        match apply_stateful_method(s, method, args, ctx)? {
                            ::std::result::Result::Ok(s) => ::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::StatefulDiv(s)),
                            ),
                            ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                                "unknown method `.{method}()` on Stateful<Div>"
                            )),
                        }
                    }
                    BuiltNode::Style(st) => match apply_styled_method(st, method, &args)? {
                        ::std::result::Result::Ok(st) => {
                            ::std::result::Result::Ok(hot_ui::RtVal::Node(BuiltNode::Style(st)))
                        }
                        ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                            "unknown method `.{method}()` on StyleRefinement"
                        )),
                    },
                    BuiltNode::Custom(custom) => custom.apply_method(method, args, ctx),
                    BuiltNode::Any(_) => ::std::result::Result::Err(format!(
                        "unknown method `.{method}()` on AnyElement"
                    )),
                }
            }

            fn window_method(
                &self,
                method: &str,
                args: ::std::vec::Vec<hot_ui::RtVal<Self>>,
                ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<Self>>, ::std::string::String> {
                if let ::std::option::Option::Some(f) =
                    self.host.exact_function(&[format!("__window::{method}")])
                {
                    return f(args, ctx).map(::std::option::Option::Some);
                }
                ::std::result::Result::Ok(::std::option::Option::None)
            }

            fn cx_method(
                &self,
                method: &str,
                args: ::std::vec::Vec<hot_ui::RtVal<Self>>,
                ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<Self>>, ::std::string::String> {
                if method == "stop_propagation" {
                    ctx.cx.stop_propagation();
                    return ::std::result::Result::Ok(::std::option::Option::Some(
                        hot_ui::RtVal::Data(hot_ui::HotVal::Unit),
                    ));
                }
                if method == "background_executor" {
                    return ::std::result::Result::Ok(::std::option::Option::Some(
                        hot_ui::RtVal::Data(hot_ui::HotVal::opaque(
                            ctx.cx.background_executor().clone(),
                        )),
                    ));
                }
                if let ::std::option::Option::Some(f) =
                    self.host.exact_function(&[format!("__cx::{method}")])
                {
                    return f(args, ctx).map(::std::option::Option::Some);
                }
                ::std::result::Result::Ok(::std::option::Option::None)
            }

            fn binop(
                &self,
                op: hot_ui::ir::BinOp,
                lhs: &hot_ui::HotVal,
                rhs: &hot_ui::HotVal,
            ) -> ::std::result::Result<::std::option::Option<hot_ui::HotVal>, ::std::string::String> {
                use hot_ui::ir::BinOp;
                if let (
                    ::std::option::Option::Some(a),
                    ::std::option::Option::Some(b),
                ) = (
                    lhs.downcast_opaque::<#gpui::Pixels>(),
                    rhs.downcast_opaque::<#gpui::Pixels>(),
                ) {
                    return ::std::result::Result::Ok(::std::option::Option::Some(match op {
                        BinOp::Add => hot_ui::HotVal::opaque(*a + *b),
                        BinOp::Sub => hot_ui::HotVal::opaque(*a - *b),
                        BinOp::Div => hot_ui::HotVal::Float(f64::from(*a / *b)),
                        BinOp::Eq => hot_ui::HotVal::Bool(*a == *b),
                        BinOp::Ne => hot_ui::HotVal::Bool(*a != *b),
                        BinOp::Lt => hot_ui::HotVal::Bool(*a < *b),
                        BinOp::Le => hot_ui::HotVal::Bool(*a <= *b),
                        BinOp::Gt => hot_ui::HotVal::Bool(*a > *b),
                        BinOp::Ge => hot_ui::HotVal::Bool(*a >= *b),
                        _ => return ::std::result::Result::Ok(::std::option::Option::None),
                    }));
                }
                if let (
                    ::std::option::Option::Some(a),
                    ::std::option::Option::Some(f),
                ) = (lhs.downcast_opaque::<#gpui::Pixels>(), rhs.as_float())
                {
                    return ::std::result::Result::Ok(::std::option::Option::Some(match op {
                        BinOp::Mul => hot_ui::HotVal::opaque(*a * (f as f32)),
                        BinOp::Div => hot_ui::HotVal::opaque(*a / (f as f32)),
                        _ => return ::std::result::Result::Ok(::std::option::Option::None),
                    }));
                }
                if let (
                    ::std::option::Option::Some(f),
                    ::std::option::Option::Some(b),
                ) = (lhs.as_float(), rhs.downcast_opaque::<#gpui::Pixels>())
                {
                    if op == BinOp::Mul {
                        return ::std::result::Result::Ok(::std::option::Option::Some(
                            hot_ui::HotVal::opaque(*b * (f as f32)),
                        ));
                    }
                }
                ::std::result::Result::Ok(::std::option::Option::None)
            }

            fn value_method(
                &self,
                recv: &hot_ui::HotVal,
                method: &str,
                args: ::std::vec::Vec<hot_ui::RtVal<Self>>,
                _ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<Self>>, ::std::string::String> {
                if let ::std::option::Option::Some(exec) =
                    recv.downcast_opaque::<#gpui::BackgroundExecutor>()
                {
                    if method == "timer" {
                        let d = args
                            .first()
                            .and_then(hot_ui::RtVal::as_hot)
                            .and_then(|v| v.downcast_opaque::<::std::time::Duration>())
                            .copied()
                            .ok_or_else(|| {
                                "`timer` expects a Duration (e.g. `Duration::from_millis(300)`)"
                                    .to_string()
                            })?;
                        let timer = exec.timer(d);
                        return ::std::result::Result::Ok(::std::option::Option::Some(
                            hot_ui::RtVal::Data(hot_ui::host_future(async move {
                                timer.await;
                                ::std::result::Result::Ok(hot_ui::HotVal::Unit)
                            })),
                        ));
                    }
                }
                if let ::std::option::Option::Some(p) = recv.downcast_opaque::<#gpui::Pixels>() {
                    match method {
                        "as_f32" => {
                            return ::std::result::Result::Ok(::std::option::Option::Some(
                                hot_ui::RtVal::Data(hot_ui::HotVal::Float(f64::from(p.as_f32()))),
                            ));
                        }
                        "min" => {
                            let other = args.first().and_then(to_pixels).unwrap_or(*p);
                            return ::std::result::Result::Ok(::std::option::Option::Some(
                                hot_ui::RtVal::Data(hot_ui::HotVal::opaque((*p).min(other))),
                            ));
                        }
                        "max" => {
                            let other = args.first().and_then(to_pixels).unwrap_or(*p);
                            return ::std::result::Result::Ok(::std::option::Option::Some(
                                hot_ui::RtVal::Data(hot_ui::HotVal::opaque((*p).max(other))),
                            ));
                        }
                        _ => {}
                    }
                }
                if let ::std::option::Option::Some(color) = recv.downcast_opaque::<#gpui::Hsla>() {
                    match method {
                        "opacity" => {
                            let f = args
                                .first()
                                .and_then(hot_ui::RtVal::as_f64)
                                .ok_or_else(|| "`Hsla::opacity(f)` expects f32".to_string())?;
                            return ::std::result::Result::Ok(::std::option::Option::Some(
                                hot_ui::RtVal::Data(hot_ui::HotVal::opaque(color.opacity(f as f32))),
                            ));
                        }
                        "alpha" => {
                            let f = args
                                .first()
                                .and_then(hot_ui::RtVal::as_f64)
                                .ok_or_else(|| "`Hsla::alpha(f)` expects f32".to_string())?;
                            return ::std::result::Result::Ok(::std::option::Option::Some(
                                hot_ui::RtVal::Data(hot_ui::HotVal::opaque(color.alpha(f as f32))),
                            ));
                        }
                        "blend" => {
                            let other = args
                                .first()
                                .and_then(to_hsla)
                                .ok_or_else(|| "`Hsla::blend(color)` expects Hsla".to_string())?;
                            return ::std::result::Result::Ok(::std::option::Option::Some(
                                hot_ui::RtVal::Data(hot_ui::HotVal::opaque(color.blend(other))),
                            ));
                        }
                        _ => {}
                    }
                }
                ::std::result::Result::Ok(::std::option::Option::None)
            }

            fn into_element(
                &self,
                value: hot_ui::RtVal<Self>,
                _ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<Self::Element, ::std::string::String> {
                rt_to_any_element(value)
            }

            fn empty_element(&self, _ctx: &mut hot_ui::Ctx<'_, Self>) -> Self::Element {
                use #gpui::IntoElement as _;
                #gpui::div().into_any_element()
            }

            fn use_keyed_state(
                &self,
                key: &hot_ui::LocalStateHandle,
                init: hot_ui::HotVal,
                ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> Self::State {
                let storage_key = #gpui::SharedString::from(key.storage_key());
                if let ::std::option::Option::Some(window) = ctx.window.as_deref_mut() {
                    window.use_keyed_state(storage_key, ctx.cx, |_, _| init)
                } else {
                    use #gpui::AppContext as _;
                    ctx.cx.new(|_| init)
                }
            }

            fn read_state(&self, state: &Self::State, ctx: &mut hot_ui::Ctx<'_, Self>) -> hot_ui::HotVal {
                state.read(ctx.cx).clone()
            }

            fn write_state(
                &self,
                state: &Self::State,
                value: hot_ui::HotVal,
                notify: bool,
                ctx: &mut hot_ui::Ctx<'_, Self>,
            ) {
                state.update(ctx.cx, |slot, cx| {
                    *slot = value;
                    if notify {
                        cx.notify();
                    }
                });
            }

            fn error_element(
                &self,
                diag: &hot_ui::HotDiagnostic,
                _ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> Self::Element {
                use #gpui::{IntoElement as _, ParentElement as _, Styled as _};
                #gpui::div()
                    .p_2()
                    .border_1()
                    .rounded_md()
                    .text_xs()
                    .child(#gpui::SharedString::from(format!("hot-ui error — {}", diag.one_line())))
                    .into_any_element()
            }

            fn known_methods(&self) -> ::std::vec::Vec<&'static str> {
                let mut names = vec![
                    "id", "test_support", "role", "aria_label", "aria_selected", "aria_description",
                    "aria_expanded", "aria_level", "occlude", "hover", "active", "on_click",
                    "on_hover", "on_mouse_down", "on_mouse_up", "on_mouse_up_out",
                    "capture_any_mouse_down", "on_key_down", "on_scroll", "stop_propagation",
                    "theme", "child", "children", "into_any_element",
                    "flex", "v_flex", "h_flex", "flex_1", "flex_none", "flex_col", "flex_row",
                    "flex_wrap", "flex_shrink_0", "items_start", "items_end", "items_center",
                    "items_stretch", "justify_start", "justify_end", "justify_center",
                    "justify_between", "relative", "absolute", "size_full", "w_full", "h_full",
                    "w", "h", "size", "min_w", "max_w", "min_h", "max_h", "min_w_0", "min_h_0",
                    "p", "px", "py", "pt", "pb", "pl", "pr", "m", "mx", "my", "mt", "mb", "ml", "mr",
                    "mx_auto", "gap", "gap_0", "gap_1", "gap_1p5", "gap_2", "gap_2p5", "gap_3", "gap_4",
                    "gap_x_0", "gap_x_1", "gap_x_2", "gap_x_3", "gap_x_4",
                    "gap_y_0", "gap_y_1", "gap_y_2", "gap_y_3", "gap_y_4",
                    "p_1", "p_2", "p_3", "p_4", "px_1", "px_2", "px_2p5", "px_3", "px_4",
                    "py_1", "py_1p5", "py_2", "py_3", "py_4",
                    "rounded", "rounded_sm", "rounded_md", "rounded_lg", "rounded_full",
                    "bg", "border_0", "border_1", "border_2", "border_t_0", "border_b_0",
                    "border_l_0", "border_r_0", "border_t_1", "border_b_1", "border_l_1", "border_r_1",
                    "border_color", "text_color", "text_size", "text_xs", "text_sm", "text_base",
                    "text_lg", "text_xl", "text_2xl", "font_family", "font_weight",
                    "font_normal", "font_medium", "font_semibold", "font_bold",
                    "truncate", "overflow_hidden", "overflow_y_scroll", "overflow_y_scrollbar",
                    "overflow_x_scrollbar", "overflow_scrollbar",
                    "cursor_pointer", "opacity", "shadow_sm", "shadow_md", "shadow_lg",
                    "primary", "secondary", "ghost", "danger", "outline", "link",
                    "xsmall", "small", "medium", "large", "with_size", "disabled", "loading",
                    "compact", "selected", "checked", "label", "icon", "tooltip", "left", "right",
                    "accessibility_label", "accessibility_id", "build",
                    "spawn", "detach", "update", "background_executor", "timer",
                ];
                for (methods, _) in self.known.iter() {
                    names.extend_from_slice(methods);
                }
                names
            }

            fn node_type_name(&self, node: &Self::Node) -> ::std::option::Option<::std::string::String> {
                let name = match node {
                    BuiltNode::Div(_) => "Div",
                    BuiltNode::StatefulDiv(_) => "Stateful<Div>",
                    BuiltNode::Style(_) => "StyleRefinement",
                    BuiltNode::Any(_) => "AnyElement",
                    BuiltNode::Custom(c) => return c.type_name(),
                };
                ::std::option::Option::Some(name.to_string())
            }

            fn known_fns(&self) -> ::std::vec::Vec<&'static str> {
                let mut names = vec![
                    "div", "v_flex", "h_flex", "px", "rems", "relative",
                    "SharedString::from", "ElementId::from", "ElementId::Name", "ElementId::Integer",
                    "Duration::from_millis", "Duration::from_secs",
                    "ElementId::NamedInteger", "Button::new", "Checkbox::new",
                    "DialogFooter::new", "StatusBar::new", "Alert::info", "Tooltip::new",
                ];
                for (_, fns) in self.known.iter() {
                    names.extend_from_slice(fns);
                }
                names
            }

            /// Runs the task on GPUI's foreground executor: each step inside `update`, each
            /// host future awaited between steps. A window task whose window is gone is
            /// cancelled.
            fn spawn(
                &self,
                mut task: hot_ui::HotTask<Self>,
                ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<(), ::std::string::String> {
                let backend = self.clone();
                if task.needs_window() {
                    let window = ctx
                        .window
                        .as_deref_mut()
                        .ok_or_else(|| "`window.spawn` needs the window".to_string())?;
                    window
                        .spawn(ctx.cx, async move |acx: &mut #gpui::AsyncWindowContext| {
                            let mut input = ::std::option::Option::None;
                            loop {
                                let step = acx.update(|window, cx| {
                                    task.resume(&backend, ::std::option::Option::Some(window), cx, input.take())
                                });
                                match step {
                                    ::std::result::Result::Ok(hot_ui::TaskStep::Wait(fut)) => {
                                        input = ::std::option::Option::Some(fut.await);
                                    }
                                    ::std::result::Result::Ok(_) => break,
                                    ::std::result::Result::Err(_) => {
                                        task.cancel();
                                        break;
                                    }
                                }
                            }
                        })
                        .detach();
                } else {
                    ctx.cx
                        .spawn(async move |acx: &mut #gpui::AsyncApp| {
                            let mut input = ::std::option::Option::None;
                            loop {
                                let step = acx.update(|cx| {
                                    task.resume(&backend, ::std::option::Option::None, cx, input.take())
                                });
                                match step {
                                    hot_ui::TaskStep::Wait(fut) => {
                                        input = ::std::option::Option::Some(fut.await);
                                    }
                                    _ => break,
                                }
                            }
                        })
                        .detach();
                }
                ::std::result::Result::Ok(())
            }
        }
    }
}

/// Helpers shared by every widget binding: argument readers that fail with a message naming
/// the method, and the adapters that run an interpreted closure for a typed event payload.
pub(super) fn arg_and_callback_helpers(gpui: &Path) -> TokenStream2 {
    quote! {
        /// Runs an interpreted event closure for a handler that receives a value (`&bool`,
        /// `&usize`, `&Vec<usize>`, `&Vec<bool>`): `|value, window, cx|`, `|value, cx|`,
        /// `|value|` and `||` are all accepted.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_emit_payload(
            backend: &GpuiBackend,
            closure: &hot_ui::HotClosure<GpuiBackend>,
            payload: hot_ui::HotVal,
            window: &mut #gpui::Window,
            cx: &mut #gpui::App,
        ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String> {
            let call_args = match closure.arity() {
                0 => ::std::vec::Vec::new(),
                1 => vec![hot_ui::RtVal::Data(payload)],
                2 => vec![hot_ui::RtVal::Data(payload), hot_ui::RtVal::Cx],
                _ => vec![hot_ui::RtVal::Data(payload), hot_ui::RtVal::Window, hot_ui::RtVal::Cx],
            };
            hot_ui::invoke_event_closure(
                backend,
                closure,
                call_args,
                ::std::option::Option::Some(window),
                cx,
            )
        }

        /// Runs an interpreted closure for a `&ClickEvent` handler (the event is passed as `()`).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_emit_click(
            backend: &GpuiBackend,
            closure: &hot_ui::HotClosure<GpuiBackend>,
            window: &mut #gpui::Window,
            cx: &mut #gpui::App,
        ) -> ::std::result::Result<hot_ui::RtVal<GpuiBackend>, ::std::string::String> {
            let call_args = match closure.arity() {
                0 => ::std::vec::Vec::new(),
                1 => vec![hot_ui::RtVal::Data(hot_ui::HotVal::Unit)],
                2 => vec![hot_ui::RtVal::Window, hot_ui::RtVal::Cx],
                _ => vec![
                    hot_ui::RtVal::Data(hot_ui::HotVal::Unit),
                    hot_ui::RtVal::Window,
                    hot_ui::RtVal::Cx,
                ],
            };
            hot_ui::invoke_event_closure(
                backend,
                closure,
                call_args,
                ::std::option::Option::Some(window),
                cx,
            )
        }

        /// The `&bool` payload of a checked / open handler.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_payload_bool(v: &bool) -> hot_ui::HotVal {
            hot_ui::HotVal::Bool(*v)
        }

        /// The `&usize` payload of an index handler.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_payload_usize(v: &usize) -> hot_ui::HotVal {
            hot_ui::HotVal::from_u64(*v as u64)
        }

        /// The `&Vec<usize>` payload of a multi-index handler.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_payload_usizes(v: &::std::vec::Vec<usize>) -> hot_ui::HotVal {
            hot_ui::HotVal::list(v.iter().map(|i| hot_ui::HotVal::from_u64(*i as u64)).collect())
        }

        /// The `&Vec<bool>` payload of a multi-toggle handler.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_payload_bools(v: &::std::vec::Vec<bool>) -> hot_ui::HotVal {
            hot_ui::HotVal::list(v.iter().map(|b| hot_ui::HotVal::Bool(*b)).collect())
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_str(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<#gpui::SharedString, ::std::string::String> {
            match args.first().and_then(hot_ui::RtVal::as_hot) {
                ::std::option::Option::Some(hot_ui::HotVal::Str(s)) => {
                    ::std::result::Result::Ok(#gpui::SharedString::from(s.to_string()))
                }
                ::std::option::Option::Some(hot_ui::HotVal::Opaque(o)) => o
                    .downcast::<#gpui::SharedString>()
                    .ok_or_else(|| format!("`{what}` expects a string")),
                _ => ::std::result::Result::Err(format!("`{what}` expects a string")),
            }
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_bool(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<bool, ::std::string::String> {
            args.first()
                .and_then(hot_ui::RtVal::as_bool)
                .ok_or_else(|| format!("`{what}` expects a bool"))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_usize(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<usize, ::std::string::String> {
            args.first()
                .and_then(hot_ui::RtVal::as_hot)
                .and_then(hot_ui::HotVal::as_int)
                .and_then(|i| usize::try_from(i).ok())
                .ok_or_else(|| format!("`{what}` expects a usize"))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_isize(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<isize, ::std::string::String> {
            args.first()
                .and_then(hot_ui::RtVal::as_hot)
                .and_then(hot_ui::HotVal::as_int)
                .and_then(|i| isize::try_from(i).ok())
                .ok_or_else(|| format!("`{what}` expects an isize"))
        }

        /// `Some(usize)` / `None` (a bare integer is read as `Some`).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_opt_usize(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<::std::option::Option<usize>, ::std::string::String> {
            let bad = || format!("`{what}` expects an Option<usize>");
            match args.first() {
                ::std::option::Option::Some(hot_ui::RtVal::Data(hot_ui::HotVal::Opt(::std::option::Option::None)))
                | ::std::option::Option::Some(hot_ui::RtVal::Opt(::std::option::Option::None)) => {
                    ::std::result::Result::Ok(::std::option::Option::None)
                }
                ::std::option::Option::Some(hot_ui::RtVal::Data(hot_ui::HotVal::Opt(::std::option::Option::Some(inner)))) => inner
                    .as_int()
                    .and_then(|i| usize::try_from(i).ok())
                    .map(::std::option::Option::Some)
                    .ok_or_else(bad),
                ::std::option::Option::Some(hot_ui::RtVal::Opt(::std::option::Option::Some(inner))) => inner
                    .as_hot()
                    .and_then(hot_ui::HotVal::as_int)
                    .and_then(|i| usize::try_from(i).ok())
                    .map(::std::option::Option::Some)
                    .ok_or_else(bad),
                ::std::option::Option::Some(hot_ui::RtVal::Data(hot_ui::HotVal::Int(i))) => usize::try_from(*i)
                    .map(::std::option::Option::Some)
                    .map_err(|_| bad()),
                _ => ::std::result::Result::Err(bad()),
            }
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_f32(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<f32, ::std::string::String> {
            args.first()
                .and_then(hot_ui::RtVal::as_f64)
                .map(|f| f as f32)
                .ok_or_else(|| format!("`{what}` expects a number"))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_color(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<#gpui::Hsla, ::std::string::String> {
            args.first()
                .and_then(to_hsla)
                .ok_or_else(|| format!("`{what}` expects an Hsla/Rgba color"))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_pixels(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<#gpui::Pixels, ::std::string::String> {
            args.first()
                .and_then(to_pixels)
                .ok_or_else(|| format!("`{what}` expects pixels (e.g. `px(8.)`)"))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_abs_length(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<#gpui::AbsoluteLength, ::std::string::String> {
            args.first()
                .and_then(to_absolute_length)
                .ok_or_else(|| format!("`{what}` expects an absolute length (e.g. `px(8.)`)"))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_id(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<#gpui::ElementId, ::std::string::String> {
            args.first().and_then(to_element_id).ok_or_else(|| {
                format!("`{what}` expects an element id: a string, a usize or a (name, index) tuple")
            })
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_duration(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<::std::time::Duration, ::std::string::String> {
            args.first()
                .and_then(|a| a.downcast::<::std::time::Duration>())
                .ok_or_else(|| format!("`{what}` expects a Duration (e.g. `Duration::from_millis(300)`)"))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_mouse_button(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<#gpui::MouseButton, ::std::string::String> {
            args.first()
                .and_then(to_mouse_button)
                .ok_or_else(|| format!("`{what}` expects a MouseButton"))
        }

        /// `Axis::Horizontal` / `Axis::Vertical`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_axis(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<#gpui::Axis, ::std::string::String> {
            let bad = || format!("`{what}` expects `Axis::Horizontal` or `Axis::Vertical`");
            let h = args.first().and_then(hot_ui::RtVal::as_hot).ok_or_else(bad)?;
            if let ::std::option::Option::Some(a) = h.downcast_opaque::<#gpui::Axis>() {
                return ::std::result::Result::Ok(*a);
            }
            match h {
                hot_ui::HotVal::Enum { variant, .. } => match &**variant {
                    "Horizontal" => ::std::result::Result::Ok(#gpui::Axis::Horizontal),
                    "Vertical" => ::std::result::Result::Ok(#gpui::Axis::Vertical),
                    _ => ::std::result::Result::Err(bad()),
                },
                _ => ::std::result::Result::Err(bad()),
            }
        }

        /// `Anchor::TopLeft`, `Anchor::BottomCenter`, ...
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_anchor(
            args: &[hot_ui::RtVal<GpuiBackend>],
            what: &str,
        ) -> ::std::result::Result<#gpui::Anchor, ::std::string::String> {
            let bad = || format!("`{what}` expects an `Anchor` variant");
            let h = args.first().and_then(hot_ui::RtVal::as_hot).ok_or_else(bad)?;
            if let ::std::option::Option::Some(a) = h.downcast_opaque::<#gpui::Anchor>() {
                return ::std::result::Result::Ok(*a);
            }
            let hot_ui::HotVal::Enum { variant, .. } = h else {
                return ::std::result::Result::Err(bad());
            };
            ::std::result::Result::Ok(match &**variant {
                "TopLeft" => #gpui::Anchor::TopLeft,
                "TopRight" => #gpui::Anchor::TopRight,
                "BottomLeft" => #gpui::Anchor::BottomLeft,
                "BottomRight" => #gpui::Anchor::BottomRight,
                "TopCenter" => #gpui::Anchor::TopCenter,
                "BottomCenter" => #gpui::Anchor::BottomCenter,
                "LeftCenter" => #gpui::Anchor::LeftCenter,
                "RightCenter" => #gpui::Anchor::RightCenter,
                _ => return ::std::result::Result::Err(bad()),
            })
        }

        /// The first argument as an interpreted closure.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_closure(
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            what: &str,
        ) -> ::std::result::Result<::std::rc::Rc<hot_ui::HotClosure<GpuiBackend>>, ::std::string::String> {
            match args.into_iter().next() {
                ::std::option::Option::Some(hot_ui::RtVal::Closure(cl)) => ::std::result::Result::Ok(cl),
                _ => ::std::result::Result::Err(format!("`{what}` expects a closure")),
            }
        }

        /// The last argument as an interpreted closure (`window.open_dialog(cx, |..| ..)`).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_last_closure(
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            what: &str,
        ) -> ::std::result::Result<::std::rc::Rc<hot_ui::HotClosure<GpuiBackend>>, ::std::string::String> {
            match args.into_iter().last() {
                ::std::option::Option::Some(hot_ui::RtVal::Closure(cl)) => ::std::result::Result::Ok(cl),
                _ => ::std::result::Result::Err(format!("`{what}` expects a closure")),
            }
        }

        /// The first argument as a finished element (a node, an element, a string).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_element(
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            what: &str,
        ) -> ::std::result::Result<#gpui::AnyElement, ::std::string::String> {
            let arg = args
                .into_iter()
                .next()
                .ok_or_else(|| format!("`{what}` expects an element"))?;
            rt_to_any_element(arg)
        }

        /// The items of a list argument (`vec![..]`, a `.collect()`ed iterator, an `Option`).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn hot_arg_items(
            args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>,
            what: &str,
        ) -> ::std::result::Result<::std::vec::Vec<hot_ui::RtVal<GpuiBackend>>, ::std::string::String> {
            match args.into_iter().next() {
                ::std::option::Option::Some(hot_ui::RtVal::List(items)) => ::std::result::Result::Ok(items),
                ::std::option::Option::Some(hot_ui::RtVal::Data(hot_ui::HotVal::List(items))) => {
                    ::std::result::Result::Ok(items.iter().cloned().map(hot_ui::RtVal::Data).collect())
                }
                ::std::option::Option::Some(hot_ui::RtVal::Opt(opt)) => {
                    ::std::result::Result::Ok(opt.map(|b| *b).into_iter().collect())
                }
                ::std::option::Option::Some(hot_ui::RtVal::Data(hot_ui::HotVal::Opt(opt))) => {
                    ::std::result::Result::Ok(opt.map(|b| hot_ui::RtVal::Data(*b)).into_iter().collect())
                }
                ::std::option::Option::Some(other) => ::std::result::Result::Err(format!(
                    "`{what}` expects a list, got {}",
                    other.kind_name()
                )),
                ::std::option::Option::None => ::std::result::Result::Err(format!("`{what}` expects a list")),
            }
        }
    }
}
