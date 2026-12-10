//! `bind_gpui!($gpui)` and `bind_gpui_kit!($gpui)` code generation.
//!
//! Generates a consumer-local GPUI [`hot_ui::UiBackend`] inside the host crate so `hot-ui`
//! itself stays 100% free of GPUI dependencies. Zero `unsafe`, `#[allow(missing_docs)]` on all
//! emitted items.

use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, Path};

pub fn expand_bind_gpui(input: TokenStream) -> TokenStream {
    let gpui = parse_macro_input!(input as Path);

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
    let watcher_fn = quote! {};

    let expanded = quote! {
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
            ::std::sync::RwLock<::std::vec::Vec<HotNodeTransition>>,
        > = ::std::sync::OnceLock::new();

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        static __HOT_GPUI_SETUP_VER: ::std::sync::atomic::AtomicU64 =
            ::std::sync::atomic::AtomicU64::new(1);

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
            let lock = __HOT_GPUI_TRANSITIONS
                .get_or_init(|| ::std::sync::RwLock::new(::std::vec::Vec::new()));
            if let ::std::result::Result::Ok(mut g) = lock.write() {
                g.push(transition);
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

        /// Consumer-local GPUI [`hot_ui::UiBackend`] bound to `#gpui`.
        #[derive(Clone)]
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub struct GpuiBackend {
            host: ::std::rc::Rc<hot_ui::HostTable<Self>>,
            transitions: ::std::rc::Rc<[HotNodeTransition]>,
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
                        let transitions: ::std::vec::Vec<HotNodeTransition> = __HOT_GPUI_TRANSITIONS
                            .get()
                            .and_then(|lock| lock.read().ok().map(|g| g.clone()))
                            .unwrap_or_default();
                        let backend = GpuiBackend {
                            host: ::std::rc::Rc::new(table),
                            transitions: ::std::rc::Rc::from(transitions.into_boxed_slice()),
                        };
                        *guard = (ver, ::std::option::Option::Some(backend.clone()));
                        backend
                    } else {
                        guard.1.clone().unwrap()
                    }
                })
            }
        }

        /// Registers the GPUI backend runner with `hot-ui` (safe to call repeatedly and from
        /// headless tests without starting an OS watcher thread).
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn install_hot_ui_backend() {
            static ONCE: ::std::sync::Once = ::std::sync::Once::new();
            ONCE.call_once(|| {
                hot_ui::register_backend_runner(GpuiBackend::current);
            });
        }

        #watcher_fn

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_element_id(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::ElementId> {
            let h = v.as_hot()?;
            match h {
                hot_ui::HotVal::Str(s) => {
                    ::std::option::Option::Some(#gpui::ElementId::Name(#gpui::SharedString::from(s.to_string())))
                }
                hot_ui::HotVal::Int(i) => ::std::option::Option::Some(#gpui::ElementId::Integer(*i as u64)),
                hot_ui::HotVal::Tuple(items) if items.len() == 2 => {
                    let tag = items[0].as_str()?;
                    let ix = items[1].as_int()? as usize;
                    ::std::option::Option::Some(#gpui::ElementId::from((
                        #gpui::SharedString::from(tag.to_string()),
                        ix,
                    )))
                }
                hot_ui::HotVal::Opaque(o) => o.downcast::<#gpui::ElementId>(),
                _ => ::std::option::Option::None,
            }
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_pixels(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::Pixels> {
            let h = v.as_hot()?;
            h.downcast_opaque::<#gpui::Pixels>()
                .copied()
                .or_else(|| h.as_float().map(|f| #gpui::px(f as f32)))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_absolute_length(
            v: &hot_ui::RtVal<GpuiBackend>,
        ) -> ::std::option::Option<#gpui::AbsoluteLength> {
            let h = v.as_hot()?;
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
        pub fn to_definite_length(
            v: &hot_ui::RtVal<GpuiBackend>,
        ) -> ::std::option::Option<#gpui::DefiniteLength> {
            let h = v.as_hot()?;
            if let ::std::option::Option::Some(d) = h.downcast_opaque::<#gpui::DefiniteLength>() {
                return ::std::option::Option::Some(*d);
            }
            to_absolute_length(v).map(#gpui::DefiniteLength::Absolute)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_length(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::Length> {
            let h = v.as_hot()?;
            if let ::std::option::Option::Some(l) = h.downcast_opaque::<#gpui::Length>() {
                return ::std::option::Option::Some(*l);
            }
            to_definite_length(v).map(#gpui::Length::Definite)
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_hsla(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::Hsla> {
            let h = v.as_hot()?;
            h.downcast_opaque::<#gpui::Hsla>()
                .copied()
                .or_else(|| h.downcast_opaque::<#gpui::Rgba>().map(|r| (*r).into()))
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_font_weight(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::FontWeight> {
            let h = v.as_hot()?;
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
                "CheckBox" => Role::CheckBox,
                "ComboBox" => Role::ComboBox,
                "Complementary" => Role::Complementary,
                "Dialog" => Role::Dialog,
                "DisclosureTriangle" => Role::DisclosureTriangle,
                "Document" => Role::Document,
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
                "Navigation" => Role::Navigation,
                "Note" => Role::Note,
                "ProgressIndicator" => Role::ProgressIndicator,
                "RadioButton" => Role::RadioButton,
                "Region" => Role::Region,
                "ScrollBar" => Role::ScrollBar,
                "Search" => Role::Search,
                "Section" => Role::Section,
                "Splitter" => Role::Splitter,
                "Slider" => Role::Slider,
                "Status" => Role::Status,
                "Switch" => Role::Switch,
                "Tab" => Role::Tab,
                "TabList" => Role::TabList,
                "TabPanel" => Role::TabPanel,
                "Table" => Role::Table,
                "TextInput" => Role::TextInput,
                "Toolbar" => Role::Toolbar,
                "Tooltip" => Role::Tooltip,
                "Tree" => Role::Tree,
                "TreeItem" => Role::TreeItem,
                "Window" => Role::Window,
                _ => return ::std::option::Option::None,
            })
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_role(v: &hot_ui::RtVal<GpuiBackend>) -> ::std::option::Option<#gpui::Role> {
            let h = v.as_hot()?;
            if let ::std::option::Option::Some(r) = h.downcast_opaque::<#gpui::Role>() {
                return ::std::option::Option::Some(*r);
            }
            if let hot_ui::HotVal::Enum { variant, .. } = h {
                return role_by_name(variant);
            }
            ::std::option::Option::None
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn to_mouse_button(
            v: &hot_ui::RtVal<GpuiBackend>,
        ) -> ::std::option::Option<#gpui::MouseButton> {
            let h = v.as_hot()?;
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
                hot_ui::RtVal::Data(hot_ui::HotVal::Str(s)) => {
                    ::std::result::Result::Ok(#gpui::SharedString::from(s.to_string()).into_any_element())
                }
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
                    ::std::result::Result::Ok(#gpui::SharedString::from(other.display()).into_any_element())
                }
                other => ::std::result::Result::Err(format!(
                    "cannot convert {} into AnyElement",
                    other.kind_name()
                )),
            }
        }

        /// Uniform `Styled` method dispatcher shared across `Div`, `Stateful<Div>`,
        /// `ObservedElement<Stateful<Div>>`, `Scrollable<...>`, `StyleRefinement`, `Button`, `Icon`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn apply_styled_method<T: #gpui::Styled>(
            el: T,
            method: &str,
            args: &[hot_ui::RtVal<GpuiBackend>],
        ) -> ::std::result::Result<::std::result::Result<T, T>, ::std::string::String> {
            let need_len = || {
                args.first()
                    .and_then(to_length)
                    .ok_or_else(|| format!("`.{method}()` expects a length (e.g. `px(8.)`)"))
            };
            let need_def = || {
                args.first()
                    .and_then(to_definite_length)
                    .ok_or_else(|| format!("`.{method}()` expects a definite length (e.g. `px(8.)`)"))
            };
            let need_abs = || {
                args.first()
                    .and_then(to_absolute_length)
                    .ok_or_else(|| format!("`.{method}()` expects an absolute length (e.g. `px(8.)`)"))
            };
            let need_color = || {
                args.first()
                    .and_then(to_hsla)
                    .ok_or_else(|| format!("`.{method}()` expects an Hsla/Rgba color"))
            };

            let out = match method {
                // Flex & layout
                "flex" => el.flex(),
                "v_flex" => el.flex().flex_col(),
                "h_flex" => el.flex().flex_row().items_center(),
                "flex_1" => el.flex_1(),
                "flex_auto" => el.flex_auto(),
                "flex_initial" => el.flex_initial(),
                "flex_none" => el.flex_none(),
                "flex_col" => el.flex_col(),
                "flex_row" => el.flex_row(),
                "flex_col_reverse" => el.flex_col_reverse(),
                "flex_row_reverse" => el.flex_row_reverse(),
                "flex_wrap" => el.flex_wrap(),
                "flex_nowrap" => el.flex_nowrap(),
                "flex_shrink_0" => el.flex_shrink_0(),
                "flex_shrink_1" => el.flex_shrink_1(),
                "flex_grow_0" => el.flex_grow_0(),
                "flex_grow_1" => el.flex_grow_1(),
                "flex_shrink" => {
                    let v = args.first().and_then(hot_ui::RtVal::as_f64).unwrap_or(1.0) as f32;
                    el.flex_shrink(v)
                }
                "flex_grow" => {
                    let v = args.first().and_then(hot_ui::RtVal::as_f64).unwrap_or(1.0) as f32;
                    el.flex_grow(v)
                }
                "block" => el.block(),
                "hidden" => el.hidden(),
                "visible" => el.visible(),
                "invisible" => el.invisible(),
                "relative" => el.relative(),
                "absolute" => el.absolute(),
                "items_start" => el.items_start(),
                "items_end" => el.items_end(),
                "items_center" => el.items_center(),
                "items_baseline" => el.items_baseline(),
                "items_stretch" => el.items_stretch(),
                "justify_start" => el.justify_start(),
                "justify_end" => el.justify_end(),
                "justify_center" => el.justify_center(),
                "justify_between" => el.justify_between(),
                "justify_around" => el.justify_around(),
                "justify_evenly" => el.justify_evenly(),
                "content_start" => el.content_start(),
                "content_end" => el.content_end(),
                "content_center" => el.content_center(),
                "content_between" => el.content_between(),
                "size_full" => el.size_full(),
                "w_full" => el.w_full(),
                "h_full" => el.h_full(),
                "w_auto" => el.w_auto(),
                "h_auto" => el.h_auto(),
                "min_w_0" => el.min_w_0(),
                "min_h_0" => el.min_h_0(),
                "min_w_full" => el.min_w_full(),
                "min_h_full" => el.min_h_full(),
                "max_w_full" => el.max_w_full(),
                "max_h_full" => el.max_h_full(),
                "inset_0" => el.inset_0(),
                "top_0" => el.top_0(),
                "bottom_0" => el.bottom_0(),
                "left_0" => el.left_0(),
                "right_0" => el.right_0(),
                "mx_auto" => el.mx_auto(),
                "my_auto" => el.my_auto(),
                "m_auto" => el.m_auto(),
                "ml_auto" => el.ml_auto(),
                "mr_auto" => el.mr_auto(),

                // Dynamic length methods
                "w" => el.w(need_len()?),
                "h" => el.h(need_len()?),
                "size" => el.size(need_len()?),
                "min_w" => el.min_w(need_len()?),
                "max_w" => el.max_w(need_len()?),
                "min_h" => el.min_h(need_len()?),
                "max_h" => el.max_h(need_len()?),
                "flex_basis" => el.flex_basis(need_len()?),
                "top" => el.top(need_def()?),
                "bottom" => el.bottom(need_def()?),
                "left" => el.left(need_def()?),
                "right" => el.right(need_def()?),
                "p" => el.p(need_def()?),
                "px" => el.px(need_def()?),
                "py" => el.py(need_def()?),
                "pt" => el.pt(need_def()?),
                "pb" => el.pb(need_def()?),
                "pl" => el.pl(need_def()?),
                "pr" => el.pr(need_def()?),
                "m" => el.m(need_def()?),
                "mx" => el.mx(need_def()?),
                "my" => el.my(need_def()?),
                "mt" => el.mt(need_def()?),
                "mb" => el.mb(need_def()?),
                "ml" => el.ml(need_def()?),
                "mr" => el.mr(need_def()?),
                "gap" => el.gap(need_def()?),
                "gap_x" => el.gap_x(need_def()?),
                "gap_y" => el.gap_y(need_def()?),
                "rounded" => el.rounded(need_abs()?),
                "rounded_t" => el.rounded_t(need_abs()?),
                "rounded_b" => el.rounded_b(need_abs()?),
                "rounded_l" => el.rounded_l(need_abs()?),
                "rounded_r" => el.rounded_r(need_abs()?),
                "rounded_tl" => el.rounded_tl(need_abs()?),
                "rounded_tr" => el.rounded_tr(need_abs()?),
                "rounded_bl" => el.rounded_bl(need_abs()?),
                "rounded_br" => el.rounded_br(need_abs()?),
                "border" => el.border(need_abs()?),
                "border_t" => el.border_t(need_abs()?),
                "border_b" => el.border_b(need_abs()?),
                "border_l" => el.border_l(need_abs()?),
                "border_r" => el.border_r(need_abs()?),
                "text_size" => el.text_size(need_abs()?),
                "line_height" => el.line_height(need_def()?),

                // Spacing scale shorthands
                "gap_0" => el.gap_0(),
                "gap_0p5" => el.gap_0p5(),
                "gap_1" => el.gap_1(),
                "gap_1p5" => el.gap_1p5(),
                "gap_2" => el.gap_2(),
                "gap_2p5" => el.gap_2p5(),
                "gap_3" => el.gap_3(),
                "gap_3p5" => el.gap_3p5(),
                "gap_4" => el.gap_4(),
                "gap_5" => el.gap_5(),
                "gap_6" => el.gap_6(),
                "gap_8" => el.gap_8(),
                "gap_10" => el.gap_10(),
                "gap_12" => el.gap_12(),

                "p_0" => el.p_0(),
                "p_0p5" => el.p_0p5(),
                "p_1" => el.p_1(),
                "p_1p5" => el.p_1p5(),
                "p_2" => el.p_2(),
                "p_2p5" => el.p_2p5(),
                "p_3" => el.p_3(),
                "p_3p5" => el.p_3p5(),
                "p_4" => el.p_4(),
                "p_5" => el.p_5(),
                "p_6" => el.p_6(),
                "p_8" => el.p_8(),
                "p_10" => el.p_10(),
                "p_12" => el.p_12(),

                "px_0" => el.px_0(),
                "px_0p5" => el.px_0p5(),
                "px_1" => el.px_1(),
                "px_1p5" => el.px_1p5(),
                "px_2" => el.px_2(),
                "px_2p5" => el.px_2p5(),
                "px_3" => el.px_3(),
                "px_3p5" => el.px_3p5(),
                "px_4" => el.px_4(),
                "px_5" => el.px_5(),
                "px_6" => el.px_6(),
                "px_8" => el.px_8(),

                "py_0" => el.py_0(),
                "py_0p5" => el.py_0p5(),
                "py_1" => el.py_1(),
                "py_1p5" => el.py_1p5(),
                "py_2" => el.py_2(),
                "py_2p5" => el.py_2p5(),
                "py_3" => el.py_3(),
                "py_3p5" => el.py_3p5(),
                "py_4" => el.py_4(),
                "py_5" => el.py_5(),
                "py_6" => el.py_6(),
                "py_8" => el.py_8(),

                "pt_0" => el.pt_0(),
                "pt_0p5" => el.pt_0p5(),
                "pt_1" => el.pt_1(),
                "pt_1p5" => el.pt_1p5(),
                "pt_2" => el.pt_2(),
                "pt_3" => el.pt_3(),
                "pt_4" => el.pt_4(),
                "pt_6" => el.pt_6(),
                "pt_8" => el.pt_8(),

                "pb_0" => el.pb_0(),
                "pb_0p5" => el.pb_0p5(),
                "pb_1" => el.pb_1(),
                "pb_1p5" => el.pb_1p5(),
                "pb_2" => el.pb_2(),
                "pb_3" => el.pb_3(),
                "pb_4" => el.pb_4(),
                "pb_6" => el.pb_6(),
                "pb_8" => el.pb_8(),

                "pl_0" => el.pl_0(),
                "pl_0p5" => el.pl_0p5(),
                "pl_1" => el.pl_1(),
                "pl_1p5" => el.pl_1p5(),
                "pl_2" => el.pl_2(),
                "pl_3" => el.pl_3(),
                "pl_4" => el.pl_4(),
                "pl_6" => el.pl_6(),
                "pl_8" => el.pl_8(),

                "pr_0" => el.pr_0(),
                "pr_0p5" => el.pr_0p5(),
                "pr_1" => el.pr_1(),
                "pr_1p5" => el.pr_1p5(),
                "pr_2" => el.pr_2(),
                "pr_3" => el.pr_3(),
                "pr_4" => el.pr_4(),
                "pr_6" => el.pr_6(),
                "pr_8" => el.pr_8(),

                "m_0" => el.m_0(),
                "m_0p5" => el.m_0p5(),
                "m_1" => el.m_1(),
                "m_1p5" => el.m_1p5(),
                "m_2" => el.m_2(),
                "m_3" => el.m_3(),
                "m_4" => el.m_4(),
                "m_6" => el.m_6(),
                "m_8" => el.m_8(),
                "mx_0" => el.mx_0(),
                "mx_1" => el.mx_1(),
                "mx_2" => el.mx_2(),
                "mx_3" => el.mx_3(),
                "mx_4" => el.mx_4(),
                "my_0" => el.my_0(),
                "my_1" => el.my_1(),
                "my_2" => el.my_2(),
                "my_3" => el.my_3(),
                "my_4" => el.my_4(),
                "mt_0" => el.mt_0(),
                "mt_0p5" => el.mt_0p5(),
                "mt_1" => el.mt_1(),
                "mt_1p5" => el.mt_1p5(),
                "mt_2" => el.mt_2(),
                "mt_3" => el.mt_3(),
                "mt_4" => el.mt_4(),
                "mt_6" => el.mt_6(),
                "mb_0" => el.mb_0(),
                "mb_0p5" => el.mb_0p5(),
                "mb_1" => el.mb_1(),
                "mb_1p5" => el.mb_1p5(),
                "mb_2" => el.mb_2(),
                "mb_3" => el.mb_3(),
                "mb_4" => el.mb_4(),
                "mb_6" => el.mb_6(),
                "ml_0" => el.ml_0(),
                "ml_0p5" => el.ml_0p5(),
                "ml_1" => el.ml_1(),
                "ml_1p5" => el.ml_1p5(),
                "ml_2" => el.ml_2(),
                "ml_3" => el.ml_3(),
                "ml_4" => el.ml_4(),
                "mr_0" => el.mr_0(),
                "mr_0p5" => el.mr_0p5(),
                "mr_1" => el.mr_1(),
                "mr_1p5" => el.mr_1p5(),
                "mr_2" => el.mr_2(),
                "mr_3" => el.mr_3(),
                "mr_4" => el.mr_4(),

                // Radius, borders, shadows
                "rounded_none" => el.rounded_none(),
                "rounded_sm" => el.rounded_sm(),
                "rounded_md" => el.rounded_md(),
                "rounded_lg" => el.rounded_lg(),
                "rounded_xl" => el.rounded_xl(),
                "rounded_2xl" => el.rounded_2xl(),
                "rounded_full" => el.rounded_full(),

                "border_0" => el.border_0(),
                "border_1" => el.border_1(),
                "border_2" => el.border_2(),
                "border_4" => el.border_4(),
                "border_t_1" => el.border_t_1(),
                "border_b_1" => el.border_b_1(),
                "border_l_1" => el.border_l_1(),
                "border_r_1" => el.border_r_1(),
                "border_t_2" => el.border_t_2(),
                "border_b_2" => el.border_b_2(),
                "border_l_2" => el.border_l_2(),
                "border_r_2" => el.border_r_2(),
                "border_dashed" => el.border_dashed(),

                "shadow_none" => el.shadow_none(),
                "shadow_2xs" => el.shadow_2xs(),
                "shadow_xs" => el.shadow_xs(),
                "shadow_sm" => el.shadow_sm(),
                "shadow_md" => el.shadow_md(),
                "shadow_lg" => el.shadow_lg(),
                "shadow_xl" => el.shadow_xl(),
                "shadow_2xl" => el.shadow_2xl(),

                // Colors & opacity
                "bg" => el.bg(need_color()?),
                "border_color" => el.border_color(need_color()?),
                "text_color" => el.text_color(need_color()?),
                "text_bg" => el.text_bg(need_color()?),
                "text_decoration_color" => el.text_decoration_color(need_color()?),
                "opacity" => {
                    let v = args
                        .first()
                        .and_then(hot_ui::RtVal::as_f64)
                        .ok_or_else(|| "`.opacity()` expects f32".to_string())?;
                    el.opacity(v as f32)
                }

                // Typography
                "text_xs" => el.text_xs(),
                "text_sm" => el.text_sm(),
                "text_base" => el.text_base(),
                "text_lg" => el.text_lg(),
                "text_xl" => el.text_xl(),
                "text_2xl" => el.text_2xl(),
                "text_3xl" => el.text_3xl(),
                "text_left" => el.text_left(),
                "text_center" => el.text_center(),
                "text_right" => el.text_right(),
                "italic" => el.italic(),
                "underline" => el.underline(),
                "line_through" => el.line_through(),
                "font_family" => {
                    let fam = args
                        .first()
                        .and_then(hot_ui::RtVal::as_str)
                        .ok_or_else(|| "`.font_family()` expects string".to_string())?;
                    el.font_family(#gpui::SharedString::from(fam.to_string()))
                }
                "font_weight" => {
                    let w = args
                        .first()
                        .and_then(to_font_weight)
                        .ok_or_else(|| "`.font_weight()` expects FontWeight".to_string())?;
                    el.font_weight(w)
                }
                "font_thin" => el.font_weight(#gpui::FontWeight::THIN),
                "font_extralight" => el.font_weight(#gpui::FontWeight::EXTRA_LIGHT),
                "font_light" => el.font_weight(#gpui::FontWeight::LIGHT),
                "font_normal" => el.font_weight(#gpui::FontWeight::NORMAL),
                "font_medium" => el.font_weight(#gpui::FontWeight::MEDIUM),
                "font_semibold" => el.font_weight(#gpui::FontWeight::SEMIBOLD),
                "font_bold" => el.font_weight(#gpui::FontWeight::BOLD),
                "font_extrabold" => el.font_weight(#gpui::FontWeight::EXTRA_BOLD),
                "font_black" => el.font_weight(#gpui::FontWeight::BLACK),

                // Overflow & truncation & cursor
                "overflow_hidden" => el.overflow_hidden(),
                "overflow_x_hidden" => el.overflow_x_hidden(),
                "overflow_y_hidden" => el.overflow_y_hidden(),
                "truncate" => el.truncate(),
                "text_ellipsis" => el.text_ellipsis(),
                "whitespace_nowrap" => el.whitespace_nowrap(),
                "whitespace_normal" => el.whitespace_normal(),
                "cursor_pointer" => el.cursor_pointer(),
                "cursor_default" => el.cursor_default(),
                "cursor_text" => el.cursor_text(),
                "cursor_not_allowed" => el.cursor_not_allowed(),
                "cursor_grab" => el.cursor_grab(),
                "cursor_grabbing" => el.cursor_grabbing(),
                "cursor_col_resize" => el.cursor_col_resize(),
                "cursor_row_resize" => el.cursor_row_resize(),

                _ => return ::std::result::Result::Ok(::std::result::Result::Err(el)),
            };
            ::std::result::Result::Ok(::std::result::Result::Ok(out))
        }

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
                            for it in items {
                                elems.push(rt_to_any_element(hot_ui::RtVal::Data(it))?);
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

        /// Uniform `InteractiveElement` dispatcher (`.occlude`, `.hover`, `.on_mouse_down`).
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
            match method {
                "occlude" => ::std::result::Result::Ok(::std::result::Result::Ok(el.occlude())),
                "hover" => {
                    let hot_ui::RtVal::Closure(cl) = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| "`.hover(|s| ...)` expects a closure".to_string())?
                    else {
                        return ::std::result::Result::Err("`.hover` expects a closure".to_string());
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
                    let hot_ui::RtVal::Closure(cl) = args.pop().unwrap() else {
                        return ::std::result::Result::Err(
                            "`.on_mouse_down` second argument must be a closure".to_string(),
                        );
                    };
                    let btn = to_mouse_button(&args[0]).unwrap_or(#gpui::MouseButton::Left);
                    let backend = ctx.backend.clone();
                    let out = el.on_mouse_down(btn, move |_ev, window, cx| {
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
                    });
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                _ => ::std::result::Result::Ok(::std::result::Result::Err((el, args))),
            }
        }

        /// Uniform `StatefulInteractiveElement` dispatcher (`.role`, `.aria_label`, `.active`,
        /// `.on_click`, `.overflow_y_scroll`, `.overflow_x_scroll`, `.overflow_scroll`).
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
            match method {
                "role" => {
                    let r = args
                        .first()
                        .and_then(to_role)
                        .ok_or_else(|| "`.role()` expects a `Role` variant".to_string())?;
                    ::std::result::Result::Ok(::std::result::Result::Ok(el.role(r)))
                }
                "aria_label" => {
                    let s = args
                        .first()
                        .and_then(hot_ui::RtVal::as_str)
                        .ok_or_else(|| "`.aria_label()` expects a string".to_string())?;
                    ::std::result::Result::Ok(::std::result::Result::Ok(
                        el.aria_label(#gpui::SharedString::from(s.to_string())),
                    ))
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
                    let hot_ui::RtVal::Closure(cl) = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| "`.active(|s| ...)` expects a closure".to_string())?
                    else {
                        return ::std::result::Result::Err("`.active` expects a closure".to_string());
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
                    let hot_ui::RtVal::Closure(cl) = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| "`.on_click(|ev, win, cx| ...)` expects a closure".to_string())?
                    else {
                        return ::std::result::Result::Err("`.on_click` expects a closure".to_string());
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
                        let _ = hot_ui::dispatch::invoke_event_closure(
                            &backend,
                            &cl,
                            call_args,
                            ::std::option::Option::Some(window),
                            cx,
                        );
                    });
                    ::std::result::Result::Ok(::std::result::Result::Ok(out))
                }
                _ => ::std::result::Result::Ok(::std::result::Result::Err((el, args))),
            }
        }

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
                    ("ElementId::from" | "ElementId::Name", _) => {
                        let id = args
                            .first()
                            .and_then(to_element_id)
                            .ok_or_else(|| "`ElementId::from` expects string, integer, or (str, usize)".to_string())?;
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
                    for hook in self.transitions.iter() {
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

            fn value_method(
                &self,
                recv: &hot_ui::HotVal,
                method: &str,
                args: ::std::vec::Vec<hot_ui::RtVal<Self>>,
                _ctx: &mut hot_ui::Ctx<'_, Self>,
            ) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<Self>>, ::std::string::String> {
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
                vec![
                    "id", "test_support", "role", "aria_label", "occlude", "hover", "active",
                    "on_click", "on_mouse_down", "child", "children", "into_any_element",
                    "flex", "v_flex", "h_flex", "flex_1", "flex_none", "flex_col", "flex_row",
                    "flex_wrap", "flex_shrink_0", "items_start", "items_end", "items_center",
                    "items_stretch", "justify_start", "justify_end", "justify_center",
                    "justify_between", "relative", "absolute", "size_full", "w_full", "h_full",
                    "w", "h", "size", "min_w", "max_w", "min_h", "max_h", "min_w_0", "min_h_0",
                    "p", "px", "py", "pt", "pb", "pl", "pr", "m", "mx", "my", "mt", "mb", "ml", "mr",
                    "mx_auto", "gap", "gap_0", "gap_1", "gap_1p5", "gap_2", "gap_2p5", "gap_3", "gap_4",
                    "p_1", "p_2", "p_3", "p_4", "px_1", "px_2", "px_2p5", "px_3", "px_4",
                    "py_1", "py_1p5", "py_2", "py_3", "py_4",
                    "rounded", "rounded_sm", "rounded_md", "rounded_lg", "rounded_full",
                    "bg", "border_1", "border_2", "border_t_1", "border_b_1", "border_l_1", "border_r_1",
                    "border_color", "text_color", "text_size", "text_xs", "text_sm", "text_base",
                    "text_lg", "text_xl", "text_2xl", "font_family", "font_weight",
                    "font_normal", "font_medium", "font_semibold", "font_bold",
                    "truncate", "overflow_hidden", "overflow_y_scroll", "overflow_y_scrollbar",
                    "cursor_pointer", "opacity", "shadow_sm", "shadow_md", "shadow_lg",
                    "primary", "secondary", "ghost", "danger", "outline", "link",
                    "xsmall", "small", "medium", "large", "disabled", "loading", "compact",
                    "label", "icon", "tooltip", "accessibility_label", "accessibility_id",
                ]
            }

            fn known_fns(&self) -> ::std::vec::Vec<&'static str> {
                vec![
                    "div", "v_flex", "h_flex", "px", "rems", "relative",
                    "SharedString::from", "ElementId::from", "Button::new",
                ]
            }
        }
    };
    expanded.into()
}

pub fn expand_bind_gpui_kit(input: TokenStream) -> TokenStream {
    let gpui = parse_macro_input!(input as Path);

    let expanded = quote! {
        /// `gpui-kit` custom nodes (`ObservedElement<Stateful<Div>>`, `Scrollable<...>`,
        /// `Button`, `Icon`) plugged into `BuiltNode::Custom`.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub enum KitNode {
            AccessibleStatefulDiv(#gpui::base::ObservedElement<#gpui::Stateful<#gpui::Div>>),
            ScrollableAccessible(
                #gpui::component::scroll::Scrollable<
                    #gpui::base::ObservedElement<#gpui::Stateful<#gpui::Div>>,
                >,
            ),
            ScrollableStateful(#gpui::component::scroll::Scrollable<#gpui::Stateful<#gpui::Div>>),
            ScrollableDiv(#gpui::component::scroll::Scrollable<#gpui::Div>),
            Button(#gpui::component::button::Button),
            Icon(#gpui::component::Icon),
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
        }

        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl HotCustomNode for KitNode {
            fn into_any_element(self: ::std::boxed::Box<Self>) -> #gpui::AnyElement {
                use #gpui::IntoElement as _;
                match *self {
                    KitNode::AccessibleStatefulDiv(e) => e.into_any_element(),
                    KitNode::ScrollableAccessible(e) => e.into_any_element(),
                    KitNode::ScrollableStateful(e) => e.into_any_element(),
                    KitNode::ScrollableDiv(e) => e.into_any_element(),
                    KitNode::Button(b) => b.into_any_element(),
                    KitNode::Icon(i) => i.into_any_element(),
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
                use #gpui::component::scroll::ScrollableElement as _;
                use #gpui::component::{Disableable as _, Sizable as _};
                use #gpui::TestSupportExt as _;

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
                            "overflow_y_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el.overflow_y_scrollbar()),
                                    )),
                                ));
                            }
                            "overflow_x_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el.overflow_x_scrollbar()),
                                    )),
                                ));
                            }
                            "overflow_scrollbar" => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el.overflow_scrollbar()),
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
                    KitNode::ScrollableAccessible(el) => {
                        let el = match apply_styled_method(el, method, &args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(el) => el,
                        };
                        let (el, args) = match apply_parent_method(el, method, args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableAccessible(el),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        match apply_interactive_method(el, method, args, ctx)? {
                            ::std::result::Result::Ok(el) => ::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableAccessible(el),
                                ))),
                            ),
                            ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                                "unknown method `.{method}()` on Scrollable"
                            )),
                        }
                    }
                    KitNode::ScrollableStateful(el) => {
                        let el = match apply_styled_method(el, method, &args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableStateful(el),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(el) => el,
                        };
                        let (el, args) = match apply_parent_method(el, method, args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableStateful(el),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        match apply_interactive_method(el, method, args, ctx)? {
                            ::std::result::Result::Ok(el) => ::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableStateful(el),
                                ))),
                            ),
                            ::std::result::Result::Err(_) => ::std::result::Result::Err(format!(
                                "unknown method `.{method}()` on Scrollable"
                            )),
                        }
                    }
                    KitNode::ScrollableDiv(el) => {
                        let el = match apply_styled_method(el, method, &args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableDiv(el),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(el) => el,
                        };
                        let (el, args) = match apply_parent_method(el, method, args)? {
                            ::std::result::Result::Ok(el) => {
                                return ::std::result::Result::Ok(hot_ui::RtVal::Node(
                                    BuiltNode::Custom(::std::boxed::Box::new(
                                        KitNode::ScrollableDiv(el),
                                    )),
                                ));
                            }
                            ::std::result::Result::Err(pair) => pair,
                        };
                        match apply_interactive_method(el, method, args, ctx)? {
                            ::std::result::Result::Ok(el) => ::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableDiv(el),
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
                            "compact" => btn.compact(),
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
                                            return ::std::result::Result::Err(
                                                "`Button::icon` expects an Icon".to_string(),
                                            );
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
                            _ => {
                                return ::std::result::Result::Err(format!(
                                    "unknown method `.{method}()` on Icon"
                                ));
                            }
                        };
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::icon_node(next)))
                    }
                }
            }
        }

        /// Installs `gpui-kit` node transitions (`.test_support()`, `.overflow_y_scrollbar()`)
        /// and constructors (`Button::new`, `h_flex`, `v_flex`) into `GpuiBackend`. Idempotent.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        pub fn install_gpui_kit_extensions() {
            static ONCE: ::std::sync::Once = ::std::sync::Once::new();
            ONCE.call_once(|| {
                use #gpui::component::scroll::ScrollableElement as _;
                use #gpui::TestSupportExt as _;

                register_node_transition(::std::sync::Arc::new(|node, method, args, _ctx| {
                    match (node, method) {
                        (BuiltNode::StatefulDiv(s), "test_support") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::AccessibleStatefulDiv(s.test_support()),
                                ))),
                            ))
                        }
                        (BuiltNode::StatefulDiv(s), "overflow_y_scrollbar") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableStateful(s.overflow_y_scrollbar()),
                                ))),
                            ))
                        }
                        (BuiltNode::StatefulDiv(s), "overflow_x_scrollbar") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableStateful(s.overflow_x_scrollbar()),
                                ))),
                            ))
                        }
                        (BuiltNode::StatefulDiv(s), "overflow_scrollbar") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableStateful(s.overflow_scrollbar()),
                                ))),
                            ))
                        }
                        (BuiltNode::Div(d), "overflow_y_scrollbar") => {
                            ::std::result::Result::Ok(::std::result::Result::Ok(
                                hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                                    KitNode::ScrollableDiv(d.overflow_y_scrollbar()),
                                ))),
                            ))
                        }
                        (other, _) => {
                            ::std::result::Result::Ok(::std::result::Result::Err((other, args)))
                        }
                    }
                }));

                register_host_setup(|table| {
                    table.register_fn("Button::new", |args, _ctx| {
                        let id = args
                            .first()
                            .and_then(to_element_id)
                            .ok_or_else(|| "`Button::new(id)` expects an ElementId".to_string())?;
                        ::std::result::Result::Ok(hot_ui::RtVal::Node(KitNode::button_node(
                            #gpui::component::button::Button::new(id),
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
    };
    expanded.into()
}
