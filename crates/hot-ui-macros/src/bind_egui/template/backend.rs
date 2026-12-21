// `EguiBackend`: the `UiBackend` impl, which only routes each call to the file of its area
// (`ui_methods.rs`, `response.rs`, `values.rs`, `widgets.rs`, `containers.rs`), the
// thread-local instance, host setups, and the helper that runs an interpreted `|ui| ..` closure
// against a child `Ui`.

/// The egui backend of hot-ui: `Window` is `egui::Ui`, so guest code's `ui` is the `Ui` the
/// view was called with (or the child `Ui` of the closure it runs in).
#[derive(Clone)]
pub struct EguiBackend {
    host: ::std::rc::Rc<hot_ui::HostTable<EguiBackend>>,
    states: ::std::rc::Rc<
        ::std::cell::RefCell<
            ::std::collections::HashMap<
                ::std::string::String,
                ::std::rc::Rc<::std::cell::RefCell<hot_ui::HotVal>>,
            >,
        >,
    >,
}

/// Registers host functions, methods, constants or fields into every thread's backend.
pub type HotHostSetup = ::std::sync::Arc<dyn Fn(&mut hot_ui::HostTable<EguiBackend>) + Send + Sync>;

static HOT_EGUI_SETUPS: ::std::sync::RwLock<::std::vec::Vec<HotHostSetup>> =
    ::std::sync::RwLock::new(::std::vec::Vec::new());

static HOT_EGUI_SETUP_VER: ::std::sync::atomic::AtomicU64 = ::std::sync::atomic::AtomicU64::new(1);

/// Registers a setup that adds host items (theme getters, helpers) to the backend's
/// `HostTable`; `EguiBackend::current` rebuilds the table with it.
pub fn register_host_setup(
    setup: impl Fn(&mut hot_ui::HostTable<EguiBackend>) + Send + Sync + 'static,
) {
    if let ::std::result::Result::Ok(mut g) = HOT_EGUI_SETUPS.write() {
        g.push(::std::sync::Arc::new(setup));
        HOT_EGUI_SETUP_VER.fetch_add(1, ::std::sync::atomic::Ordering::Release);
    }
}

impl EguiBackend {
    /// This thread's backend (rebuilt when a host setup is registered).
    pub fn current() -> Self {
        ::std::thread_local! {
            static CELL: ::std::cell::RefCell<(u64, ::std::option::Option<EguiBackend>)> =
                const { ::std::cell::RefCell::new((0, ::std::option::Option::None)) };
            static BUILDING: ::std::cell::Cell<bool> = const { ::std::cell::Cell::new(false) };
        }
        let ver = HOT_EGUI_SETUP_VER.load(::std::sync::atomic::Ordering::Acquire);
        let cached = CELL.with(|cell| match &*cell.borrow() {
            (v, ::std::option::Option::Some(b)) if *v == ver => {
                ::std::option::Option::Some(b.clone())
            }
            _ => ::std::option::Option::None,
        });
        if let ::std::option::Option::Some(b) = cached {
            return b;
        }
        // A setup that asks for the backend while it is being built gets one without the
        // setups (no borrow or lock is held while they run, so asking does not panic).
        if BUILDING.with(|b| b.replace(true)) {
            return EguiBackend::with_host(hot_ui::HostTable::new());
        }
        struct Built;
        impl ::std::ops::Drop for Built {
            fn drop(&mut self) {
                BUILDING.with(|b| b.set(false));
            }
        }
        let built = Built;
        let setups = HOT_EGUI_SETUPS
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let mut table = hot_ui::HostTable::new();
        hot_register_paths(&mut table);
        for setup in setups.iter() {
            setup(&mut table);
        }
        drop(built);
        let backend = EguiBackend {
            host: ::std::rc::Rc::new(table),
            states: ::std::default::Default::default(),
        };
        CELL.with(|cell| *cell.borrow_mut() = (ver, ::std::option::Option::Some(backend.clone())));
        backend
    }

    /// A backend with the given host table (no registered setups).
    pub fn with_host(mut host: hot_ui::HostTable<EguiBackend>) -> Self {
        hot_register_paths(&mut host);
        EguiBackend {
            host: ::std::rc::Rc::new(host),
            states: ::std::default::Default::default(),
        }
    }

    /// Runs `module::function` of `engine` as an egui view: `ui` is its first argument, `args`
    /// the rest. Returns the function's value as data (`()` for a view).
    pub fn run_view(
        &self,
        engine: &hot_ui::HotEngine,
        module: &str,
        function: &str,
        ui: &mut __egui::Ui,
        args: ::std::vec::Vec<hot_ui::HotVal>,
    ) -> ::std::result::Result<hot_ui::HotVal, hot_ui::HotDiagnostic> {
        let args = args.into_iter().map(hot_ui::RtVal::Data).collect();
        self.run_view_with(engine, module, function, ui, args)
    }

    /// [`EguiBackend::run_view`] with arguments of any kind: pass a `&mut` parameter as
    /// `RtVal::MutRef(place)` (a `hot_ui::HotPlace::new(value)`), and its final value is in
    /// the place when the run succeeds.
    pub fn run_view_with(
        &self,
        engine: &hot_ui::HotEngine,
        module: &str,
        function: &str,
        ui: &mut __egui::Ui,
        args: ::std::vec::Vec<hot_ui::RtVal<EguiBackend>>,
    ) -> ::std::result::Result<hot_ui::HotVal, hot_ui::HotDiagnostic> {
        hot_track_context(ui.ctx());
        let mut all = ::std::vec::Vec::with_capacity(args.len() + 1);
        all.push(hot_ui::RtVal::Window);
        all.extend(args);
        let out = engine.call(
            self,
            module,
            function,
            all,
            None,
            ::std::option::Option::Some(ui),
            &mut (),
        )?;
        ::std::result::Result::Ok(out.into_hot().unwrap_or_default())
    }
}

/// The `ui`, the backend and the app context of a call, borrowed apart, so a closure run
/// against a child `Ui` can re-enter the interpreter while egui holds the parent.
pub fn hot_split_ctx<'c, 'a>(
    ctx: &'c mut hot_ui::Ctx<'a, EguiBackend>,
    call: &str,
) -> ::std::result::Result<(&'c mut __egui::Ui, &'a EguiBackend, &'c mut ()), ::std::string::String>
{
    let backend = ctx.backend;
    match ctx.window.as_deref_mut() {
        ::std::option::Option::Some(ui) => ::std::result::Result::Ok((ui, backend, &mut *ctx.cx)),
        ::std::option::Option::None => ::std::result::Result::Err(format!(
            "`{call}` needs the `ui`: call the view with `RtVal::Window` and `Some(ui)`"
        )),
    }
}

/// Runs the interpreted closure `closure` (`|ui| ..`) against `ui` (the child `Ui` egui hands
/// the Rust closure), as one callback run. Returns the closure's value as data; a failure is
/// kept in `err` (the first one) and gives `()`, so egui finishes the container it is in and
/// the caller reports the error after.
pub fn hot_run_ui_closure(
    backend: &EguiBackend,
    closure: &hot_ui::HotClosure<EguiBackend>,
    ui: &mut __egui::Ui,
    cx: &mut (),
    err: &mut ::std::option::Option<::std::string::String>,
) -> hot_ui::HotVal {
    if err.is_some() {
        return hot_ui::HotVal::Unit;
    }
    let _nest = match HotNestGuard::enter() {
        ::std::result::Result::Ok(g) => g,
        ::std::result::Result::Err(e) => {
            *err = ::std::option::Option::Some(e);
            return hot_ui::HotVal::Unit;
        }
    };
    let args = if closure.arity() == 0 {
        ::std::vec::Vec::new()
    } else {
        vec![hot_ui::RtVal::Window]
    };
    match hot_ui::invoke_event_closure(backend, closure, args, ::std::option::Option::Some(ui), cx)
    {
        ::std::result::Result::Ok(v) => match v.into_hot() {
            ::std::result::Result::Ok(h) => h,
            ::std::result::Result::Err(other) => {
                *err = ::std::option::Option::Some(format!(
                    "a `|ui| ..` closure must return data (or nothing), got {}",
                    other.kind_name()
                ));
                hot_ui::HotVal::Unit
            }
        },
        ::std::result::Result::Err(e) => {
            // A closure nested in this one failed first: its message, with its location, is the
            // one to report, not the chain of the calls it failed through.
            let msg = HOT_INNER_ERR.with(|m| m.take()).unwrap_or(e);
            if _nest.0 > 0 {
                HOT_INNER_ERR.with(|m| m.replace(::std::option::Option::Some(msg.clone())));
            }
            *err = ::std::option::Option::Some(msg);
            hot_ui::HotVal::Unit
        }
    }
}

/// The native stack nested `|ui| ..` closures may use, from the first one's entry, in bytes.
///
/// Each closure runs on a fresh interpreter run, and the engine bounds the stack of each run on
/// its own, so a view that nests closures deeply (a recursive tree of `ui.collapsing`) would
/// otherwise overflow the thread's stack. Past this, the closure fails with a diagnostic.
pub const HOT_CLOSURE_STACK_BYTES: usize = 1024 * 1024;

::std::thread_local! {
    /// (closures entered and not left, the stack address at the outermost one's entry).
    static HOT_NEST: ::std::cell::Cell<(usize, usize)> = const { ::std::cell::Cell::new((0, 0)) };
}

::std::thread_local! {
    /// The message of the innermost nested closure that failed, while the closures around it
    /// unwind.
    static HOT_INNER_ERR: ::std::cell::RefCell<::std::option::Option<::std::string::String>> =
        const { ::std::cell::RefCell::new(::std::option::Option::None) };
}

/// The address of a local of the caller's frame: where the stack is now.
#[inline(never)]
fn hot_stack_here() -> usize {
    let marker = 0u8;
    ::std::hint::black_box(&marker) as *const u8 as usize
}

/// One `|ui| ..` closure entered: counts the nesting, and refuses past
/// [`HOT_CLOSURE_STACK_BYTES`].
pub struct HotNestGuard(usize, usize);

impl HotNestGuard {
    /// Enters one closure, or explains why it cannot.
    pub fn enter() -> ::std::result::Result<Self, ::std::string::String> {
        let (depth, base) = HOT_NEST.with(::std::cell::Cell::get);
        let here = hot_stack_here();
        let start = if depth == 0 { here } else { base };
        let used = start.abs_diff(here);
        if used > HOT_CLOSURE_STACK_BYTES {
            return ::std::result::Result::Err(format!(
                "`|ui| ..` closures nest too deep: {depth} levels use {} KiB of stack, past \
                 the egui bridge's {} KiB (an unbounded recursion through `ui.scope`, \
                 `ui.collapsing` and the like?)",
                used / 1024,
                HOT_CLOSURE_STACK_BYTES / 1024
            ));
        }
        HOT_NEST.with(|n| n.set((depth + 1, start)));
        ::std::result::Result::Ok(HotNestGuard(depth, base))
    }
}

impl ::std::ops::Drop for HotNestGuard {
    fn drop(&mut self) {
        HOT_NEST.with(|n| n.set((self.0, self.1)));
    }
}

/// `Ok(value)` unless a closure failed (see `hot_run_ui_closure`).
pub fn hot_after_closure<T>(
    value: T,
    err: ::std::option::Option<::std::string::String>,
) -> ::std::result::Result<T, ::std::string::String> {
    match err {
        ::std::option::Option::Some(e) => ::std::result::Result::Err(e),
        ::std::option::Option::None => ::std::result::Result::Ok(value),
    }
}

impl hot_ui::UiBackend for EguiBackend {
    type Window = __egui::Ui;
    type Cx = ();
    type Node = EguiNode;
    type Element = ();
    type State = ::std::rc::Rc<::std::cell::RefCell<hot_ui::HotVal>>;

    fn host(&self) -> &hot_ui::HostTable<Self> {
        &self.host
    }

    fn call_fn(
        &self,
        path: &[::std::string::String],
        args: ::std::vec::Vec<hot_ui::RtVal<Self>>,
        ctx: &mut hot_ui::Ctx<'_, Self>,
    ) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<Self>>, ::std::string::String>
    {
        match FnM::lookup_path(path) {
            ::std::option::Option::Some(f) => {
                hot_call_fn(f, &args[..], ctx).map(::std::option::Option::Some)
            }
            ::std::option::Option::None => hot_painting_path(self, path),
        }
    }

    fn fn_id(&self, path: &[::std::string::String]) -> ::std::option::Option<u32> {
        FnM::lookup_path(path).map(|f| f as u32)
    }

    fn fn_call(
        &self,
        path: &[::std::string::String],
        id: ::std::option::Option<u32>,
        args: &mut hot_ui::Args<'_, Self>,
        ctx: &mut hot_ui::Ctx<'_, Self>,
    ) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<Self>>, ::std::string::String>
    {
        let f = match id.and_then(FnM::from_id).or_else(|| FnM::lookup_path(path)) {
            ::std::option::Option::Some(f) => f,
            ::std::option::Option::None => return hot_painting_path(self, path),
        };
        hot_call_fn(f, &*args, ctx).map(::std::option::Option::Some)
    }

    fn method_id(&self, name: &str) -> ::std::option::Option<u32> {
        NodeM::lookup(name).map(|m| m as u32)
    }

    fn node_call(
        &self,
        node: &mut Self::Node,
        method: &str,
        id: ::std::option::Option<u32>,
        args: &mut hot_ui::Args<'_, Self>,
        ctx: &mut hot_ui::Ctx<'_, Self>,
    ) -> ::std::result::Result<hot_ui::NodeCall<Self>, ::std::string::String> {
        let m = match id
            .and_then(NodeM::from_id)
            .or_else(|| NodeM::lookup(method))
        {
            ::std::option::Option::Some(m) => m,
            ::std::option::Option::None => {
                return ::std::result::Result::Err(format!(
                    "unknown method `.{method}()` on {}",
                    node.type_name()
                ))
            }
        };
        hot_node_call(node, m, method, args, ctx)
    }

    fn node_method(
        &self,
        mut node: Self::Node,
        method: &str,
        mut args: ::std::vec::Vec<hot_ui::RtVal<Self>>,
        ctx: &mut hot_ui::Ctx<'_, Self>,
    ) -> ::std::result::Result<hot_ui::RtVal<Self>, ::std::string::String> {
        let id = NodeM::lookup(method).map(|m| m as u32);
        let mut a = hot_ui::Args::from_vals(&mut args);
        match self.node_call(&mut node, method, id, &mut a, ctx)? {
            hot_ui::NodeCall::Value(v) => ::std::result::Result::Ok(v),
            _ => ::std::result::Result::Ok(hot_ui::RtVal::Node(node)),
        }
    }

    fn value_method(
        &self,
        recv: &hot_ui::HotVal,
        method: &str,
        args: ::std::vec::Vec<hot_ui::RtVal<Self>>,
        ctx: &mut hot_ui::Ctx<'_, Self>,
    ) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<Self>>, ::std::string::String>
    {
        let hot_ui::HotVal::Opaque(o) = recv else {
            return ::std::result::Result::Ok(::std::option::Option::None);
        };
        if let ::std::option::Option::Some(r) = hot_response_method(o, method, &args[..], ctx)? {
            return ::std::result::Result::Ok(::std::option::Option::Some(r));
        }
        let out = hot_value_method(o, method, &args[..], ctx)?;
        if out.is_none()
            && HOT_PAINTER_METHODS.contains(&method)
            && o.downcast_ref::<__egui::Context>().is_some()
        {
            return ::std::result::Result::Err(hot_no_painting(&format!("`ctx.{method}()`")));
        }
        ::std::result::Result::Ok(out)
    }

    fn window_method(
        &self,
        method: &str,
        args: ::std::vec::Vec<hot_ui::RtVal<Self>>,
        ctx: &mut hot_ui::Ctx<'_, Self>,
    ) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<Self>>, ::std::string::String>
    {
        match UiM::lookup(method) {
            ::std::option::Option::Some(m) => {
                hot_ui_method(m, args, ctx).map(::std::option::Option::Some)
            }
            ::std::option::Option::None if HOT_PAINTER_METHODS.contains(&method) => {
                ::std::result::Result::Err(hot_no_painting(&format!("`ui.{method}()`")))
            }
            ::std::option::Option::None => ::std::result::Result::Ok(::std::option::Option::None),
        }
    }

    fn opaque_field(
        &self,
        value: &hot_ui::OpaqueVal,
        field: &str,
    ) -> ::std::option::Option<hot_ui::HotVal> {
        hot_response_field(value, field)
            .or_else(|| hot_value_field(value, field))
            .or_else(|| self.host().field(value, field))
    }

    fn binop(
        &self,
        op: hot_ui::BinOp,
        lhs: &hot_ui::HotVal,
        rhs: &hot_ui::HotVal,
    ) -> ::std::result::Result<::std::option::Option<hot_ui::HotVal>, ::std::string::String> {
        hot_value_binop(op, lhs, rhs)
    }

    fn path_value(
        &self,
        path: &[::std::string::String],
    ) -> ::std::option::Option<hot_ui::RtVal<Self>> {
        hot_path_data(path).map(hot_ui::RtVal::Data)
    }

    fn into_element(
        &self,
        _value: hot_ui::RtVal<Self>,
        _ctx: &mut hot_ui::Ctx<'_, Self>,
    ) -> ::std::result::Result<Self::Element, ::std::string::String> {
        // An egui view draws as it runs; whatever it returns is not an element.
        ::std::result::Result::Ok(())
    }

    fn empty_element(&self, _ctx: &mut hot_ui::Ctx<'_, Self>) -> Self::Element {}

    fn use_keyed_state(
        &self,
        key: &hot_ui::LocalStateHandle,
        init: hot_ui::HotVal,
        _ctx: &mut hot_ui::Ctx<'_, Self>,
    ) -> Self::State {
        self.states
            .borrow_mut()
            .entry(key.storage_key())
            .or_insert_with(|| ::std::rc::Rc::new(::std::cell::RefCell::new(init)))
            .clone()
    }

    fn read_state(&self, state: &Self::State, _ctx: &mut hot_ui::Ctx<'_, Self>) -> hot_ui::HotVal {
        state.borrow().clone()
    }

    fn write_state(
        &self,
        state: &Self::State,
        value: hot_ui::HotVal,
        notify: bool,
        ctx: &mut hot_ui::Ctx<'_, Self>,
    ) {
        *state.borrow_mut() = value;
        if notify {
            if let ::std::option::Option::Some(ui) = ctx.window.as_deref() {
                ui.ctx().request_repaint();
            }
        }
    }

    fn error_element(
        &self,
        diag: &hot_ui::HotDiagnostic,
        ctx: &mut hot_ui::Ctx<'_, Self>,
    ) -> Self::Element {
        if let ::std::option::Option::Some(ui) = ctx.window.as_deref_mut() {
            ui.colored_label(
                __egui::Color32::RED,
                format!("hot-ui error — {}", diag.one_line()),
            );
        }
    }

    /// A reloaded view failed partway through a frame: what it drew is thrown away by asking
    /// egui for another pass (`Context::request_discard`), in which the registry runs the last
    /// version that ran cleanly (or the compiled function) instead, since a failed version is
    /// not tried again (`retry_failed_version`). egui grants the pass only while the frame has
    /// passes left (`Options::max_passes`, 2 by default); otherwise this frame shows both.
    ///
    /// The context asked is the run's: its `ui`'s, or, for a view without a `ui`, the context
    /// in a pass on this thread (see [`hot_track_context`]). A view without a `ui` that failed
    /// before it showed anything, on a context the bridge has not seen yet, asks no context:
    /// it drew nothing to throw away.
    fn run_failed(&self, diag: &hot_ui::HotDiagnostic, ctx: &mut hot_ui::Ctx<'_, Self>) {
        let _ = diag;
        let ectx = match ctx.window.as_deref() {
            ::std::option::Option::Some(ui) => {
                hot_track_context(ui.ctx());
                ::std::option::Option::Some(ui.ctx().clone())
            }
            ::std::option::Option::None => hot_context_in_pass(),
        };
        if let ::std::option::Option::Some(ectx) = ectx {
            ectx.request_discard("hot-ui: a reloaded view failed; showing the last good version");
        }
    }

    /// `false`: a version that failed at run time is skipped until its file is saved again,
    /// so the pass egui reruns after `run_failed` shows the last good version, and later
    /// frames do not fail (and discard) again.
    fn retry_failed_version(&self) -> bool {
        false
    }

    fn known_methods(&self) -> ::std::vec::Vec<&'static str> {
        hot_egui_known_methods()
    }

    fn known_fns(&self) -> ::std::vec::Vec<&'static str> {
        hot_egui_known_fns()
    }

    fn node_type_name(&self, node: &Self::Node) -> ::std::option::Option<::std::string::String> {
        ::std::option::Option::Some(node.type_name().to_string())
    }
}

::std::thread_local! {
    /// The contexts in a pass on this thread, innermost last (a context's pass runs inside
    /// another's only if the app nests them).
    static HOT_PASSES: ::std::cell::RefCell<::std::vec::Vec<__egui::Context>> =
        const { ::std::cell::RefCell::new(::std::vec::Vec::new()) };
}

/// Keeps [`hot_context_in_pass`] current for its context: pushes the context when a pass
/// begins (`input_hook`, called by `begin_pass` and so by `run`, `run_ui` and every rerun of a
/// discarded pass), and pops it when the pass ends (`output_hook`). It holds no `Context`.
pub struct HotPassPlugin;

impl __egui::plugin::Plugin for HotPassPlugin {
    fn debug_name(&self) -> &'static str {
        "hot-ui pass tracker"
    }

    fn input_hook(&mut self, ctx: &__egui::Context, _input: &mut __egui::RawInput) {
        HOT_PASSES.with(|p| {
            let mut p = p.borrow_mut();
            // A pass that panicked never ended: forget it.
            p.retain(|c| c != ctx);
            p.push(ctx.clone());
        });
    }

    fn output_hook(&mut self, ctx: &__egui::Context, _output: &mut __egui::FullOutput) {
        HOT_PASSES.with(|p| p.borrow_mut().retain(|c| c != ctx));
    }
}

/// Lets the bridge know which context a view without a `ui` runs in: installs
/// [`HotPassPlugin`] on `ctx` (once; egui keeps one plugin of a type) and, the first time, marks
/// `ctx` as in a pass now (every caller is inside one), until that pass ends.
///
/// Called with every context the bridge sees in a pass: the `ui` of `run_view` and of a failed
/// run, and a `&egui::Context` handed to `Window::show`, `Area::show` or `Modal::show`
/// (`start_hot_ui_watcher` installs the plugin alone, as it is called outside a pass).
pub fn hot_track_context(ctx: &__egui::Context) {
    if ctx.plugin_opt::<HotPassPlugin>().is_some() {
        return;
    }
    ctx.add_plugin(HotPassPlugin);
    // The plugins of this pass were read when it began; its end runs `output_hook`.
    HOT_PASSES.with(|p| {
        let mut p = p.borrow_mut();
        if !p.contains(ctx) {
            p.push(ctx.clone());
        }
    });
}

/// The context in a pass on this thread (the innermost), if the bridge knows of one.
pub fn hot_context_in_pass() -> ::std::option::Option<__egui::Context> {
    HOT_PASSES.with(|p| p.borrow().last().cloned())
}

/// The methods that hand out a `Painter` (on `ui`, and `layer_painter`/`debug_painter` on the
/// `Context`): not bound, with a diagnostic that says so.
pub const HOT_PAINTER_METHODS: &[&str] = &[
    "painter",
    "painter_at",
    "allocate_painter",
    "layer_painter",
    "debug_painter",
];

/// The types of painting: a path through one of them (`egui::Painter::new`,
/// `egui::Shape::circle_filled`, `epaint::...`) gets [`hot_no_painting`].
pub const HOT_PAINTING_TYPES: &[&str] = &[
    "Painter",
    "Shape",
    "epaint",
    "RectShape",
    "CircleShape",
    "PathShape",
    "TextShape",
];

/// The diagnostic of `what`, a part of egui's painting API.
pub fn hot_no_painting(what: &str) -> ::std::string::String {
    format!(
        "{what} is not available in interpreted views: hot-ui's egui bridge does not bind \
         painting (`Painter`, `Shape`). Keep the painting in compiled code: a function without \
         `#[hot_ui]`, called from a compiled view, or registered with `register_host_setup` \
         (`table.register_fn(..)`, which gets the `ui`) and called from the view"
    )
}

/// `Err` naming painting for a path through a painting type no host function answers;
/// `Ok(None)` (unknown) for any other.
fn hot_painting_path(
    backend: &EguiBackend,
    path: &[::std::string::String],
) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<EguiBackend>>, ::std::string::String>
{
    let painting = path
        .iter()
        .any(|seg| HOT_PAINTING_TYPES.contains(&seg.as_str()));
    if painting && hot_ui::UiBackend::host(backend).function(path).is_none() {
        return ::std::result::Result::Err(hot_no_painting(&format!("`{}`", path.join("::"))));
    }
    ::std::result::Result::Ok(::std::option::Option::None)
}

/// Calls function `f` (`Button::new`, `vec2`, ...): node constructors first, then values.
pub fn hot_call_fn<S: ArgSource + ?Sized>(
    f: FnM,
    args: &S,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<hot_ui::RtVal<EguiBackend>, ::std::string::String> {
    if matches!(f, FnM::HotState | FnM::SetHotState) {
        return hot_state_call(f, args, ctx);
    }
    if let ::std::option::Option::Some(node) = hot_widget_ctor(f, args)? {
        return ::std::result::Result::Ok(hot_ui::RtVal::Node(node));
    }
    if let ::std::option::Option::Some(node) = hot_container_ctor(f, args)? {
        return ::std::result::Result::Ok(hot_ui::RtVal::Node(node));
    }
    if let ::std::option::Option::Some(node) = hot_place_widget_ctor(f, args)? {
        return ::std::result::Result::Ok(hot_ui::RtVal::Node(node));
    }
    if let ::std::option::Option::Some(node) = hot_window_ctor(f, args)? {
        return ::std::result::Result::Ok(hot_ui::RtVal::Node(node));
    }
    hot_value_fn(f, args, ctx)
}
