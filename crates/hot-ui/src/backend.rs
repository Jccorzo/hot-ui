//! What a UI toolkit provides the interpreter: [`UiBackend`]. `hot_ui::bind_gpui!` writes one
//! for GPUI in the consumer crate; tests use a small fake.
//!
//! The interpreter itself knows only data, closures, control flow and a few universal builder
//! combinators (`when`, `when_some`, `map`); every element constructor, builder method, host
//! function and conversion comes from the backend.

use std::any::TypeId;
use std::collections::HashMap;
use std::rc::Rc;

use crate::args::{Args, NodeCall, StyleBatch};
use crate::callback::ErasedCallback;
use crate::diag::HotDiagnostic;
use crate::value::{HotVal, LocalStateHandle, OpaqueVal};

/// A UI toolkit as the interpreter drives it.
pub trait UiBackend: Clone + 'static {
    /// The toolkit's window (`gpui::Window`).
    type Window: 'static;
    /// The toolkit's app context (`gpui::App`).
    type Cx: 'static;
    /// An element under construction (`Div`, `Stateful<Div>`, a style refinement, a button).
    type Node: 'static;
    /// A finished element (`gpui::AnyElement`).
    type Element: 'static;
    /// A handle to a piece of keyed local state (`gpui::Entity<HotVal>`).
    type State: Clone + 'static;

    /// The host functions, methods and fields registered at run time (theme getters, icon
    /// helpers): consulted before the backend's own tables.
    fn host(&self) -> &HostTable<Self>;

    /// Calls the function at `path` (`div`, `px`, `Button::new`, `SharedString::from`).
    /// `Ok(None)` when the backend has no such function.
    fn call_fn(
        &self,
        path: &[String],
        args: Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String>;

    /// Calls `method` on an element under construction. An unknown method fails with a message
    /// starting `unknown method`.
    fn node_method(
        &self,
        node: Self::Node,
        method: &str,
        args: Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<RtVal<Self>, String>;

    /// Applies `method` to an element under construction where it stands, without moving it,
    /// when the backend can (a style or a child, say). Returns `Ok(true)` when it did; `Ok(false)`
    /// leaves `node` and `args` as they were, and the call goes to [`UiBackend::node_method`].
    ///
    /// Elements can be large, so a backend whose builders work through `&mut` access saves a
    /// copy of the element per call by implementing this. The default does nothing in place.
    fn node_method_in_place(
        &self,
        node: &mut Self::Node,
        method: &str,
        args: &mut Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<bool, String> {
        let _ = (node, method, args, ctx);
        Ok(false)
    }

    /// The backend's number for method `name`, which [`UiBackend::node_call`] then receives
    /// with the name: a call site asks once and keeps the answer, so the backend can dispatch on
    /// an integer instead of comparing strings on every call. `None` (the default) when the
    /// backend has none for the name; the call still arrives, by name.
    ///
    /// The answer must depend on `name` alone: the same for every value of the backend type and
    /// for the whole run of the program.
    fn method_id(&self, name: &str) -> Option<u32> {
        let _ = name;
        None
    }

    /// The backend's number for the function at `path`, which [`UiBackend::fn_call`] then
    /// receives with the path; as [`UiBackend::method_id`].
    fn fn_id(&self, path: &[String]) -> Option<u32> {
        let _ = path;
        None
    }

    /// Applies `method` to an element under construction where it stands, reading the arguments
    /// where the caller holds them (see [`Args`]): the interface the VM calls first for every
    /// builder method. `id` is [`UiBackend::method_id`] of `method`.
    ///
    /// [`NodeCall::Declined`] leaves `node` and `args` as they were and sends the call to
    /// [`UiBackend::node_method`]. The default takes the arguments into a vector for
    /// [`UiBackend::node_method_in_place`], so a backend that implements only the `Vec`
    /// interface keeps working unchanged.
    fn node_call(
        &self,
        node: &mut Self::Node,
        method: &str,
        id: Option<u32>,
        args: &mut Args<'_, Self>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<NodeCall<Self>, String> {
        let _ = id;
        let mut vals = args.take_vec();
        match self.node_method_in_place(node, method, &mut vals, ctx) {
            Ok(true) => Ok(NodeCall::Applied),
            Ok(false) => {
                args.restore(vals);
                Ok(NodeCall::Declined)
            }
            Err(e) => Err(e),
        }
    }

    /// Calls the backend function at `path` (`div`, `px`) with the arguments where the caller
    /// holds them (see [`Args`]): the interface the VM calls for the core constructors. `id` is
    /// [`UiBackend::fn_id`] of `path`.
    /// `Ok(None)` when the backend has no such function (the arguments are not read again).
    ///
    /// The default takes the arguments into a vector for [`UiBackend::call_fn`].
    fn fn_call(
        &self,
        path: &[String],
        id: Option<u32>,
        args: &mut Args<'_, Self>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        let _ = id;
        self.call_fn(path, args.take_vec(), ctx)
    }

    /// Whether a call of builder method `method` with the constant arguments `args` may be
    /// applied as part of a [`StyleBatch`], and under which id: the first of the two hooks of
    /// style fusion. `None` (the default) keeps every call of the method separate.
    ///
    /// The compiler finds runs of consecutive builder calls whose arguments are literals; the
    /// first time a run is reached on an element, the VM asks this for each call, and folds the
    /// longest prefix of at least two calls the backend declares. Declare only methods whose
    /// effect on the element depends on nothing but `args`, and only arguments they accept, so
    /// applying the batch does what the calls one by one would. The answer must depend on
    /// `method` and `args` alone: the VM keeps it for the backend type.
    fn style_op(&self, method: &str, args: &[HotVal]) -> Option<u32> {
        let _ = (method, args);
        None
    }

    /// Applies the calls of `batch`, in order, to an element under construction where it
    /// stands: the second hook of style fusion (see [`UiBackend::style_op`]). `Ok(false)` (the
    /// default) when it cannot for this element: the element must then be as it was, and the
    /// calls run one by one.
    fn apply_style_batch(
        &self,
        node: &mut Self::Node,
        batch: &StyleBatch,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<bool, String> {
        let _ = (node, batch, ctx);
        Ok(false)
    }

    /// Calls `method` on a host value (an opaque value or an enum the host knows, such as an
    /// icon). `Ok(None)` when the backend has no such method for the value.
    fn value_method(
        &self,
        recv: &HotVal,
        method: &str,
        args: Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String>;

    /// Calls `method` on the window (`Ok(None)`: unknown).
    fn window_method(
        &self,
        method: &str,
        args: Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        let _ = (method, args, ctx);
        Ok(None)
    }

    /// Calls `method` on the app context (`Ok(None)`: unknown).
    fn cx_method(
        &self,
        method: &str,
        args: Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        let _ = (method, args, ctx);
        Ok(None)
    }

    /// A field of an opaque host value.
    fn opaque_field(&self, value: &OpaqueVal, field: &str) -> Option<HotVal> {
        self.host().field(value, field)
    }

    /// Evaluates a binary operator on host values (e.g. `Pixels` `+ - * /` and comparisons).
    /// `Ok(None)` falls back to the interpreter's built-in operators.
    fn binop(
        &self,
        op: crate::diag::BinOp,
        lhs: &HotVal,
        rhs: &HotVal,
    ) -> Result<Option<HotVal>, String> {
        let _ = (op, lhs, rhs);
        Ok(None)
    }

    /// The value of a path the backend defines (`Role::Button`, a constant). `None`: the path is
    /// taken as an enum variant (`Mode::Hub`) by the interpreter.
    fn path_value(&self, path: &[String]) -> Option<RtVal<Self>> {
        let _ = path;
        None
    }

    /// Turns a value into a finished element: a node, an element, a string, `Option` of one.
    #[allow(clippy::wrong_self_convention)]
    fn into_element(
        &self,
        value: RtVal<Self>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<Self::Element, String>;

    /// An element that shows nothing.
    fn empty_element(&self, ctx: &mut Ctx<'_, Self>) -> Self::Element;

    /// The keyed state for `key`, created with `init` the first time.
    fn use_keyed_state(
        &self,
        key: &LocalStateHandle,
        init: HotVal,
        ctx: &mut Ctx<'_, Self>,
    ) -> Self::State;

    /// The current value of a keyed state.
    fn read_state(&self, state: &Self::State, ctx: &mut Ctx<'_, Self>) -> HotVal;

    /// Stores a keyed state's new value; `notify` repaints what shows it.
    fn write_state(
        &self,
        state: &Self::State,
        value: HotVal,
        notify: bool,
        ctx: &mut Ctx<'_, Self>,
    );

    /// The element shown in place of a view whose interpreted run failed.
    fn error_element(&self, diag: &HotDiagnostic, ctx: &mut Ctx<'_, Self>) -> Self::Element;

    /// Called when an interpreted run of a `#[hot_ui]` function failed (an error, a limit, or
    /// a value that does not convert to the function's return type), after the diagnostic is
    /// recorded and before anything runs in its place (the last version that ran cleanly, the
    /// compiled function, or the error element). Called once per failed run: a last-known-good
    /// version that then fails too is a second call.
    ///
    /// For an immediate-mode toolkit, the failed run has already drawn part of the view this
    /// frame; this is where the backend can ask the toolkit to throw the frame away. The
    /// default does nothing.
    fn run_failed(&self, diag: &HotDiagnostic, ctx: &mut Ctx<'_, Self>) {
        let _ = (diag, ctx);
    }

    /// Whether a version of a `#[hot_ui]` function that failed at run time is tried again on
    /// the next run. `true` (the default): every run tries the newest version first. `false`:
    /// once a version failed, the runs that follow go straight to the last version that ran
    /// cleanly, or to the compiled function, until the file is reloaded.
    fn retry_failed_version(&self) -> bool {
        true
    }

    /// Every method name the backend knows on nodes and values (for "did you mean" hints and to
    /// check a reloaded file before it is used).
    fn known_methods(&self) -> Vec<&'static str>;

    /// The name of the window type in diagnostics ("unknown method `.foo()` on Window"):
    /// `"Ui"` for a toolkit whose window parameter is its `Ui`. The default is `"Window"`.
    fn window_type_name(&self) -> &'static str {
        "Window"
    }

    /// The name of the app context type in diagnostics. The default is `"App context"`.
    fn cx_type_name(&self) -> &'static str {
        "App context"
    }

    /// The methods of the window, for the "did you mean" hint of a window method the backend
    /// does not have: only these are offered. `None` (the default) offers
    /// [`UiBackend::known_methods`] and the built-in methods, as before.
    fn known_window_methods(&self) -> Option<Vec<&'static str>> {
        None
    }

    /// The methods of the app context, as [`UiBackend::known_window_methods`].
    fn known_cx_methods(&self) -> Option<Vec<&'static str>> {
        None
    }

    /// Every function path the backend knows, joined with `::` (`div`, `Button::new`).
    fn known_fns(&self) -> Vec<&'static str> {
        Vec::new()
    }

    /// The name of an element's type as the backend's own "unknown method" messages give it
    /// (`Div` in "unknown method `.foo()` on Div"). A builder method the outside filter
    /// refuses (see [`crate::HotEngine::set_outside_filter`]) fails with
    /// "unknown method `.name()` on" followed by this name, the message of a method the element
    /// does not have; `None` (the default) leaves the type out of it.
    fn node_type_name(&self, node: &Self::Node) -> Option<String> {
        let _ = node;
        None
    }

    /// Runs an interpreted task (`cx.spawn(async move |cx| ..).detach()`) to its end on the
    /// toolkit's executor: start it with [`crate::HotTask::resume`], poll each host future it
    /// waits on, and resume it with the future's output, in the window the task needs (see
    /// [`crate::HotTask::needs_window`]) and an app context. `ctx` is the context of the
    /// `.detach()`.
    ///
    /// The default refuses: an `Err` becomes a diagnostic at the `.detach()`.
    fn spawn(
        &self,
        task: crate::vm::coro::HotTask<Self>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<(), String> {
        let _ = (task, ctx);
        Err(
            "this backend does not support async: `.detach()` needs a backend that runs \
             spawned tasks (`UiBackend::spawn`)"
                .to_string(),
        )
    }
}

/// The window and app context of the run, borrowed for its duration.
pub struct Ctx<'a, B: UiBackend> {
    /// The window (present whenever the `#[hot_ui]` function takes `&mut Window` or inside a
    /// window event callback).
    pub window: Option<&'a mut B::Window>,
    /// The app context.
    pub cx: &'a mut B::Cx,
    /// The backend.
    pub backend: &'a B,
}

impl<'a, B: UiBackend> Ctx<'a, B> {
    /// Calls an interpreted closure (a `.hover(|s| ..)` style closure, or an event handler) with
    /// `args`, in this window and context.
    ///
    /// The closure runs on the engine that created it, in the version of the code it was created
    /// from, as one callback run ([`crate::EvalLimits::max_callback_ops`]).
    pub fn call_closure(
        &mut self,
        closure: &HotClosure<B>,
        args: Vec<RtVal<B>>,
    ) -> Result<RtVal<B>, String> {
        crate::rt::call_closure_any(
            self.backend,
            closure,
            args,
            self.window.as_deref_mut(),
            self.cx,
        )
    }
}

impl<'a, B: UiBackend> Ctx<'a, B> {
    /// Calls an interpreted closure at once, as part of the run that made this host call (a
    /// container's `|ui| ..` body): see [`call_closure_in_run`].
    pub fn call_closure_in_run(
        &mut self,
        closure: &HotClosure<B>,
        args: Vec<RtVal<B>>,
    ) -> Result<RtVal<B>, String> {
        call_closure_in_run(
            self.backend,
            closure,
            args,
            self.window.as_deref_mut(),
            self.cx,
        )
    }
}

/// Calls an interpreted closure at once, as part of the run whose host call is running it (the
/// body of a container, `ui.horizontal(|ui| ..)`), with `window` and `cx`.
///
/// The closure goes on from the run: from its call depth and the native stack it has used
/// ([`crate::EvalLimits::max_call_depth`]), and it draws on the run's fuel. When it fails, the
/// `Err` is the diagnostic as one line, and nothing is recorded: the host returns an error
/// (any `Err`; or it goes on, and the run stops at its next fuel check, a call or a loop
/// iteration, or at its end) and the run fails with the
/// closure's own diagnostic (its file, line, column, message and hint), reported once, as the
/// run's failure.
///
/// Called outside a host call of a run (from a listener after the run), it is
/// [`invoke_event_closure`]: one callback run, whose failure is recorded.
pub fn call_closure_in_run<B: UiBackend>(
    backend: &B,
    closure: &HotClosure<B>,
    args: Vec<RtVal<B>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<RtVal<B>, String> {
    crate::vm::call_closure_in_run(backend, closure, args, window, cx)
}

/// An interpreted closure: its compiled body, the version of the module it was created in, and
/// its captured values.
pub struct HotClosure<B: UiBackend> {
    pub(crate) inner: crate::vm::VmClosure<B>,
}

impl<B: UiBackend> HotClosure<B> {
    /// How many parameters the closure takes.
    pub fn arity(&self) -> usize {
        self.inner.arity()
    }
}

/// Invokes a captured event handler closure (e.g. `.on_click`) from a backend listener, as one
/// callback run on the version of the module the closure was created in. A failure is recorded
/// (in the registry for a watched file, in [`crate::HotEngine::take_callback_errors`] for an
/// engine module) and returned as one line.
pub fn invoke_event_closure<B: UiBackend>(
    backend: &B,
    closure: &HotClosure<B>,
    args: Vec<RtVal<B>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<RtVal<B>, String> {
    crate::rt::call_closure_any(backend, closure, args, window, cx)
}

/// A value during an interpreted run: plain data, or something only the backend can hold
/// (an element under construction, a finished element, a state handle), or a closure.
pub enum RtVal<B: UiBackend> {
    /// Plain data.
    Data(HotVal),
    /// A list whose items are not all plain data (elements built in a `.map`).
    List(Vec<RtVal<B>>),
    /// A tuple whose items are not all plain data.
    Tuple(Vec<RtVal<B>>),
    /// An `Option` holding something that is not plain data (`slots.try_take`).
    Opt(Option<Box<RtVal<B>>>),
    /// An element under construction.
    Node(B::Node),
    /// A finished element.
    Element(B::Element),
    /// A keyed state handle.
    State(B::State),
    /// An interpreted closure.
    Closure(Rc<HotClosure<B>>),
    /// A callback parameter.
    Callback(ErasedCallback<B::Window, B::Cx>),
    /// The window parameter.
    Window,
    /// The app context parameter.
    Cx,
    /// The slots parameter.
    Slots,
    /// A value moved out of its variable.
    Moved,
    /// A `&mut` place of guest code (`&mut state.on` passed to a host call): read it and write
    /// it through the [`HotPlace`]. Every accessor that reads data ([`RtVal::as_hot`],
    /// [`RtVal::into_hot`], [`Args::hot`], ..) reads the place's value, so a backend that takes
    /// such an argument as plain data keeps working.
    MutRef(HotPlace),
}

/// A `&mut` place of guest code as a host holds it: what a host callee receives for an argument
/// written `&mut place` ([`RtVal::MutRef`]).
///
/// Read it with [`HotPlace::get`] and write it with [`HotPlace::set`]. A write lands in the
/// guest's place when the host call returns; a handle the host keeps past the call (inside an
/// element it returns, `Slider::new(&mut v)`) is still written through when a later host call
/// of the same function writes it (`ui.add(slider)`), until the function returns. Handles are
/// cheap to clone, and every clone is the same place.
///
/// [`HotPlace::new`] makes a place of its own (no guest variable behind it): pass one as the
/// argument of a `&mut` parameter of a function run by [`crate::HotEngine::call`] (or to a
/// closure through [`Ctx::call_closure`]), and the parameter's final value is in it when the
/// run ends without an error.
#[derive(Clone)]
pub struct HotPlace {
    inner: Rc<PlaceCell>,
}

/// Where a write to a place also goes (see `PlaceCell::forward`).
type PlaceForward = Box<dyn Fn(&HotVal)>;

struct PlaceCell {
    /// The value when the place was made: what the accessors that lend plain data
    /// ([`RtVal::as_hot`], [`Args::hot`]) read.
    seen: HotVal,
    value: std::cell::RefCell<HotVal>,
    /// Written by [`HotPlace::set`] since the interpreter last took the value.
    dirty: std::cell::Cell<bool>,
    /// Where a write goes once the frame that handed the place out has returned while a host
    /// still holds it (a widget built in a helper or a closure, added later).
    forward: std::cell::RefCell<Option<PlaceForward>>,
}

impl HotPlace {
    /// A place of its own holding `value`.
    pub fn new(value: HotVal) -> Self {
        HotPlace {
            inner: Rc::new(PlaceCell {
                value: std::cell::RefCell::new(value.clone()),
                dirty: std::cell::Cell::new(false),
                forward: std::cell::RefCell::new(None),
                seen: value,
            }),
        }
    }

    /// The value in the place now.
    pub fn get(&self) -> HotVal {
        self.inner.value.borrow().clone()
    }

    /// Writes `value` to the place.
    pub fn set(&self, value: HotVal) {
        if let Some(f) = &*self.inner.forward.borrow() {
            f(&value);
        }
        *self.inner.value.borrow_mut() = value;
        self.inner.dirty.set(true);
    }

    /// From now on a write also goes to `to` (see `PlaceCell::forward`).
    pub(crate) fn forward(&self, to: PlaceForward) {
        *self.inner.forward.borrow_mut() = Some(to);
    }

    /// The value when the place was made (what [`RtVal::as_hot`] lends).
    pub(crate) fn seen(&self) -> &HotVal {
        &self.inner.seen
    }

    /// The value, when it was written since the last call; clears the mark.
    pub(crate) fn take_written(&self) -> Option<HotVal> {
        if self.inner.dirty.replace(false) {
            Some(self.get())
        } else {
            None
        }
    }

    /// Whether this is the only handle to the place.
    pub(crate) fn is_unique(&self) -> bool {
        Rc::strong_count(&self.inner) == 1
    }
}

impl std::fmt::Debug for HotPlace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("HotPlace")
            .field(&*self.inner.value.borrow())
            .finish()
    }
}

impl<B: UiBackend> RtVal<B> {
    /// A copy when the value can be copied (anything but nodes and elements).
    ///
    /// A list, tuple or option that is not plain data is copied part by part; the engine counts
    /// each part copied while it runs.
    pub fn try_clone(&self) -> Option<RtVal<B>> {
        Some(match self {
            RtVal::Data(v) => RtVal::Data(v.clone()),
            RtVal::List(items) => RtVal::List(clone_items(items)?),
            RtVal::Tuple(items) => RtVal::Tuple(clone_items(items)?),
            RtVal::Opt(None) => RtVal::Opt(None),
            RtVal::Opt(Some(v)) => {
                crate::nest::count_copies(1);
                RtVal::Opt(Some(Box::new(v.try_clone()?)))
            }
            RtVal::State(s) => RtVal::State(s.clone()),
            RtVal::Closure(c) => RtVal::Closure(c.clone()),
            RtVal::Callback(c) => RtVal::Callback(c.clone()),
            RtVal::Window => RtVal::Window,
            RtVal::Cx => RtVal::Cx,
            RtVal::Slots => RtVal::Slots,
            RtVal::MutRef(p) => RtVal::MutRef(p.clone()),
            RtVal::Node(_) | RtVal::Element(_) | RtVal::Moved => return None,
        })
    }

    /// The value as plain data, when it is plain data throughout.
    pub fn into_hot(self) -> Result<HotVal, RtVal<B>> {
        match self {
            RtVal::Data(v) => Ok(v),
            RtVal::List(items) => {
                if items.iter().all(RtVal::is_data) {
                    Ok(HotVal::list(
                        items
                            .into_iter()
                            .map(|i| i.into_hot().ok().unwrap())
                            .collect(),
                    ))
                } else {
                    Err(RtVal::List(items))
                }
            }
            RtVal::Tuple(items) => {
                if items.iter().all(RtVal::is_data) {
                    Ok(HotVal::tuple(
                        items
                            .into_iter()
                            .map(|i| i.into_hot().ok().unwrap())
                            .collect(),
                    ))
                } else {
                    Err(RtVal::Tuple(items))
                }
            }
            RtVal::Opt(None) => Ok(HotVal::Opt(None)),
            RtVal::Opt(Some(v)) => match v.into_hot() {
                Ok(h) => Ok(HotVal::some(h)),
                Err(v) => Err(RtVal::Opt(Some(Box::new(v)))),
            },
            RtVal::MutRef(p) => Ok(p.get()),
            other => Err(other),
        }
    }

    /// The value as plain data, by reference. For a [`RtVal::MutRef`], the value the place had
    /// when the handle was made (read the place itself with [`HotPlace::get`]).
    pub fn as_hot(&self) -> Option<&HotVal> {
        match self {
            RtVal::Data(v) => Some(v),
            RtVal::MutRef(p) => Some(p.seen()),
            _ => None,
        }
    }

    /// The place, when the value is a `&mut` place of guest code.
    pub fn as_place(&self) -> Option<&HotPlace> {
        match self {
            RtVal::MutRef(p) => Some(p),
            _ => None,
        }
    }

    /// Whether the value is plain data throughout.
    pub fn is_data(&self) -> bool {
        match self {
            RtVal::Data(_) => true,
            RtVal::List(items) | RtVal::Tuple(items) => items.iter().all(RtVal::is_data),
            RtVal::Opt(v) => v.as_ref().is_none_or(|v| v.is_data()),
            _ => false,
        }
    }

    /// A short name of the value's kind, for messages.
    pub fn kind_name(&self) -> &'static str {
        match self {
            RtVal::Data(v) => v.type_name(),
            RtVal::List(_) => "list",
            RtVal::Tuple(_) => "tuple",
            RtVal::Opt(_) => "Option",
            RtVal::Node(_) => "element builder",
            RtVal::Element(_) => "element",
            RtVal::State(_) => "keyed state",
            RtVal::Closure(c) if c.inner.proto.is_async => "future",
            RtVal::Closure(_) => "closure",
            RtVal::Callback(_) => "callback",
            RtVal::Window => "window",
            RtVal::Cx => "app context",
            RtVal::Slots => "slots",
            RtVal::Moved => "moved value",
            RtVal::MutRef(p) => p.seen().type_name(),
        }
    }

    /// A string argument (`"label"`, `format!(..)`, `SharedString::from(..)`).
    pub fn as_str(&self) -> Option<&str> {
        self.as_hot().and_then(HotVal::as_str)
    }

    /// A float argument (`4.`, `4`).
    pub fn as_f64(&self) -> Option<f64> {
        self.as_hot().and_then(HotVal::as_float)
    }

    /// A bool argument.
    pub fn as_bool(&self) -> Option<bool> {
        self.as_hot().and_then(HotVal::as_bool)
    }

    /// An opaque host value argument of type `T`.
    pub fn downcast<T: 'static + Clone>(&self) -> Option<T> {
        self.as_hot()
            .and_then(|v| v.downcast_opaque::<T>())
            .cloned()
    }
}

/// Copies of `items`, when all can be copied (counted as parts copied). A plain loop keeps the
/// frame of each level of a nested value small: a runtime value is as large as the backend's
/// element.
fn clone_items<B: UiBackend>(items: &[RtVal<B>]) -> Option<Vec<RtVal<B>>> {
    crate::nest::count_copies(items.len());
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        out.push(item.try_clone()?);
    }
    Some(out)
}

/// A host function registered at run time.
pub type HostFn<B> = Rc<dyn Fn(Vec<RtVal<B>>, &mut Ctx<'_, B>) -> Result<RtVal<B>, String>>;

/// A host method registered at run time for values of one type (by the type's short name):
/// `Ok(None)` when the method is not one of its methods.
pub type HostMethod<B> =
    Rc<dyn Fn(&HotVal, &str, Vec<RtVal<B>>, &mut Ctx<'_, B>) -> Result<Option<RtVal<B>>, String>>;

/// A field getter for opaque values of one Rust type.
pub type HostField = Rc<dyn Fn(&OpaqueVal, &str) -> Option<HotVal>>;

/// Functions, methods, constants and fields a consumer registers for its own types (theme
/// getters, icon helpers, brand constants), so interpreted views can call them.
///
/// A path guest code writes reaches a registered function or constant only when the two agree
/// on the qualifier that was written (see [`HostTable::register_fn`]): `TypeA::f` never reaches
/// an item registered as `TypeB::f`.
pub struct HostTable<B: UiBackend> {
    fns: HostPaths<HostFn<B>>,
    methods: HashMap<String, HostMethod<B>>,
    method_names: Vec<&'static str>,
    fields: HashMap<TypeId, HostField>,
    consts: HostPaths<HotVal>,
    stamp: u64,
}

/// What the host table has for a path.
pub(crate) enum HostLookup<T> {
    Found(T),
    /// Several registered paths agree with it, none exactly: these, sorted.
    Ambiguous(Vec<String>),
    /// Nothing agrees with it; the registered paths with the same last segment under another
    /// qualifier (not those registered exact-only), sorted.
    Missing(Vec<String>),
}

/// Host items of one kind by the path they were registered at.
struct HostPaths<T> {
    /// Each item, and whether it answers only its exact path.
    items: HashMap<String, (T, bool)>,
    /// The registered paths by their last segment, in the order they were first registered.
    by_last: HashMap<String, Vec<String>>,
}

impl<T> Default for HostPaths<T> {
    fn default() -> Self {
        HostPaths {
            items: HashMap::new(),
            by_last: HashMap::new(),
        }
    }
}

/// Which registered paths a lookup may answer with (the outside filter): `None`, all of them.
pub(crate) type Visible<'a> = Option<&'a dyn Fn(&str) -> bool>;

impl<T: Clone> HostPaths<T> {
    fn insert(&mut self, path: &str, value: T, exact_only: bool) {
        if !self.items.contains_key(path) {
            let last = path.rsplit("::").next().unwrap_or(path);
            self.by_last
                .entry(last.to_string())
                .or_default()
                .push(path.to_string());
        }
        self.items.insert(path.to_string(), (value, exact_only));
    }

    /// The item at `path`, when `vis` lets it answer.
    fn at(&self, path: &str, vis: Visible<'_>) -> Option<&(T, bool)> {
        self.items
            .get(path)
            .filter(|_| vis.is_none_or(|allow| allow(path)))
    }

    /// An item that may answer a path other than its own.
    fn loose(&self, path: &str, vis: Visible<'_>) -> Option<&T> {
        match self.at(path, vis) {
            Some((v, false)) => Some(v),
            _ => None,
        }
    }

    /// The item registered at exactly `path`, or (for three or more segments) one registered at
    /// its last two.
    fn exact(&self, path: &[String], vis: Visible<'_>) -> Option<T> {
        if let [single] = path {
            return self.at(single, vis).map(|(v, _)| v.clone());
        }
        if let Some((v, _)) = self.at(&path.join("::"), vis) {
            return Some(v.clone());
        }
        if path.len() > 2 {
            let tail2 = format!("{}::{}", path[path.len() - 2], path[path.len() - 1]);
            return self.loose(&tail2, vis).cloned();
        }
        None
    }

    /// The item `path` reaches (see [`HostTable::register_fn`]). A one-segment `path` also
    /// finds the first item registered with that last segment when `alias`. Items `vis`
    /// refuses are not there.
    fn lookup(&self, path: &[String], alias: bool, vis: Visible<'_>) -> HostLookup<T> {
        let Some(last) = path.last() else {
            return HostLookup::Missing(Vec::new());
        };
        let same_last = self.by_last.get(last).map(Vec::as_slice).unwrap_or(&[]);
        if let [single] = path {
            if let Some((v, _)) = self.at(single, vis) {
                return HostLookup::Found(v.clone());
            }
            if alias {
                if let Some(v) = same_last.iter().find_map(|p| self.loose(p, vis)) {
                    return HostLookup::Found(v.clone());
                }
            }
            return HostLookup::Missing(Vec::new());
        }
        let joined = path.join("::");
        if let Some((v, _)) = self.at(&joined, vis) {
            return HostLookup::Found(v.clone());
        }
        // A longer registered path that ends with the written one (`Button::new` finds
        // `kit::Button::new`).
        let tail = format!("::{joined}");
        let mut longer: Vec<(&String, &T)> = same_last
            .iter()
            .filter(|p| p.ends_with(&tail))
            .filter_map(|p| Some((p, self.loose(p, vis)?)))
            .collect();
        match longer.as_slice() {
            [(_, v)] => return HostLookup::Found((*v).clone()),
            [] => {}
            _ => {
                longer.sort_by(|a, b| a.0.cmp(b.0));
                return HostLookup::Ambiguous(longer.into_iter().map(|(p, _)| p.clone()).collect());
            }
        }
        // A shorter registered path the written one ends with, longest first
        // (`app::theme::accent` finds `theme::accent`, `gpui::rgb` finds `rgb`).
        for k in (1..path.len()).rev() {
            if let Some(v) = self.loose(&path[path.len() - k..].join("::"), vis) {
                return HostLookup::Found(v.clone());
            }
        }
        let mut near: Vec<String> = same_last
            .iter()
            .filter(|p| self.loose(p, vis).is_some())
            .cloned()
            .collect();
        near.sort();
        HostLookup::Missing(near)
    }

    fn found(&self, path: &[String], vis: Visible<'_>) -> Option<T> {
        match self.lookup(path, true, vis) {
            HostLookup::Found(v) => Some(v),
            _ => None,
        }
    }
}

/// A number no other host table state has had: see [`HostTable::stamp`].
fn next_stamp() -> u64 {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

impl<B: UiBackend> Default for HostTable<B> {
    fn default() -> Self {
        HostTable {
            fns: HostPaths::default(),
            methods: HashMap::new(),
            method_names: Vec::new(),
            fields: HashMap::new(),
            consts: HostPaths::default(),
            stamp: next_stamp(),
        }
    }
}

impl<B: UiBackend> HostTable<B> {
    /// An empty table.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a function under its path (`theme::palette`, `Button::new`). Names resolve in
    /// the engine first; the function answers a call whose path nothing in the engine names
    /// (after `use` and type aliases are followed: `use kit::Button as B; B::new()` asks for
    /// `kit::Button::new`) when the two paths agree on what was written:
    ///
    /// - the call's path is the registered path;
    /// - the registered path ends with the call's path: `Button::new()` finds
    ///   `kit::button::Button::new`, `theme::accent()` finds `app::theme::accent` (when several
    ///   registered paths end with it, the call is a diagnostic that names them);
    /// - the call's path ends with the registered path: `app::theme::accent()` finds
    ///   `theme::accent`, and `gpui::rgb()` finds a function registered as `rgb` alone (a
    ///   one-segment registration answers any qualifier);
    /// - a one-segment call (`palette()`) finds the function registered under that name, or
    ///   else the first one registered whose path ends with it (`theme::palette`).
    ///
    /// A qualified call under another qualifier is never answered: `Vault::default()` does
    /// not reach `Camera::default`, and its diagnostic names the function the host does
    /// have. To answer only one exact path, use [`HostTable::register_fn_exact`].
    pub fn register_fn(
        &mut self,
        path: &str,
        f: impl Fn(Vec<RtVal<B>>, &mut Ctx<'_, B>) -> Result<RtVal<B>, String> + 'static,
    ) {
        self.stamp = next_stamp();
        self.fns.insert(path, Rc::new(f), false);
    }

    /// Registers a function that answers only a call whose path is exactly `path` (after `use`
    /// and type aliases are followed, so `use caps::Http; Http::new()` reaches
    /// `caps::Http::new`): never a shorter, longer or differently qualified spelling, nor a
    /// one-segment alias, and it is not offered as a near miss in diagnostics. For an item that
    /// must not be reachable any other way, such as the constructor of a capability type.
    pub fn register_fn_exact(
        &mut self,
        path: &str,
        f: impl Fn(Vec<RtVal<B>>, &mut Ctx<'_, B>) -> Result<RtVal<B>, String> + 'static,
    ) {
        self.stamp = next_stamp();
        self.fns.insert(path, Rc::new(f), true);
    }

    /// Registers an async function under its path (`api::fetch_order`), as
    /// [`HostTable::register_fn`] does: a call returns a future that interpreted code awaits
    /// inside a spawned task (`fetch_order(id).await`). The future's output, or its error
    /// message, is the value of the `.await` (an error fails the task there).
    pub fn register_async_fn<F, Fut>(&mut self, path: &str, f: F)
    where
        F: Fn(Vec<RtVal<B>>, &mut Ctx<'_, B>) -> Result<Fut, String> + 'static,
        Fut: std::future::Future<Output = Result<HotVal, String>> + 'static,
    {
        self.register_fn(path, move |args, ctx| {
            Ok(RtVal::Data(crate::vm::coro::host_future(f(args, ctx)?)))
        });
    }

    /// Registers a constant value under its path (`brand::APP_NAME`). A path reaches it as a
    /// path reaches a function (see [`HostTable::register_fn`]): `APP_NAME` (when no local
    /// variable or file constant shadows it), `brand::APP_NAME`, `app::brand::APP_NAME`, but
    /// not `other::APP_NAME`.
    pub fn register_const(&mut self, path: &str, value: HotVal) {
        self.stamp = next_stamp();
        self.consts.insert(path, value, false);
    }

    /// Registers a constant that answers only its exact path, as
    /// [`HostTable::register_fn_exact`] does for functions.
    pub fn register_const_exact(&mut self, path: &str, value: HotVal) {
        self.stamp = next_stamp();
        self.consts.insert(path, value, true);
    }

    /// The registered constant `path` reaches (see [`HostTable::register_const`]).
    pub fn const_value(&self, path: &[String]) -> Option<HotVal> {
        self.consts.found(path, None)
    }

    /// [`HostTable::const_value`] among the constants `vis` lets answer.
    pub(crate) fn const_value_in(&self, path: &[String], vis: Visible<'_>) -> Option<HotVal> {
        self.consts.found(path, vis)
    }

    /// The constant registered at exactly `path` (or, for three or more segments, at its last
    /// two), without any other alias, among those `vis` lets answer.
    pub(crate) fn exact_const(&self, path: &[String], vis: Visible<'_>) -> Option<HotVal> {
        self.consts.exact(path, vis)
    }

    /// What the table has for the const path `path`; a one-segment path uses its alias only
    /// when `alias`. Constants `vis` refuses are not there.
    pub(crate) fn lookup_const(
        &self,
        path: &[String],
        alias: bool,
        vis: Visible<'_>,
    ) -> HostLookup<HotVal> {
        self.consts.lookup(path, alias, vis)
    }

    /// Registers the methods of values whose type (enum or opaque Rust type) is named
    /// `type_name` (short name: `AppIcon`, `Hsla`), listing the method names for hints.
    pub fn register_methods(
        &mut self,
        type_name: &str,
        names: &[&'static str],
        f: impl Fn(&HotVal, &str, Vec<RtVal<B>>, &mut Ctx<'_, B>) -> Result<Option<RtVal<B>>, String>
            + 'static,
    ) {
        self.stamp = next_stamp();
        self.methods.insert(type_name.to_string(), Rc::new(f));
        self.method_names.extend_from_slice(names);
    }

    /// Registers a field getter for opaque values of type `T`.
    pub fn register_fields<T: 'static>(
        &mut self,
        f: impl Fn(&T, &str) -> Option<HotVal> + 'static,
    ) {
        self.stamp = next_stamp();
        self.fields.insert(
            TypeId::of::<T>(),
            Rc::new(move |v: &OpaqueVal, name: &str| {
                v.downcast_ref::<T>().and_then(|t| f(t, name))
            }),
        );
    }

    /// The function registered at the exact `path` (or, for three or more segments, at its
    /// last two: `app::theme::accent` finds `theme::accent`).
    pub fn exact_function(&self, path: &[String]) -> Option<HostFn<B>> {
        self.fns.exact(path, None)
    }

    /// [`HostTable::exact_function`] among the functions `vis` lets answer.
    pub(crate) fn exact_function_in(&self, path: &[String], vis: Visible<'_>) -> Option<HostFn<B>> {
        self.fns.exact(path, vis)
    }

    /// The function `path` reaches (see [`HostTable::register_fn`]); `None` when none does, or
    /// when several do.
    pub fn function(&self, path: &[String]) -> Option<HostFn<B>> {
        self.fns.found(path, None)
    }

    /// [`HostTable::function`] among the functions `vis` lets answer.
    pub(crate) fn function_in(&self, path: &[String], vis: Visible<'_>) -> Option<HostFn<B>> {
        self.fns.found(path, vis)
    }

    /// What the table has for the call path `path`; a one-segment path uses its alias only
    /// when `alias`. Functions `vis` refuses are not there.
    pub(crate) fn lookup_fn(
        &self,
        path: &[String],
        alias: bool,
        vis: Visible<'_>,
    ) -> HostLookup<HostFn<B>> {
        self.fns.lookup(path, alias, vis)
    }

    /// Looks up the registered method dispatcher for `recv`'s type, if any.
    pub fn method_for(&self, recv: &HotVal) -> Option<HostMethod<B>> {
        let type_name: &str = match recv {
            HotVal::Enum { ty, .. } => ty,
            HotVal::Struct(s) => &s.name,
            HotVal::Opaque(o) => o.short_type_name(),
            _ => return None,
        };
        self.methods.get(type_name).cloned()
    }

    /// Calls a registered method on `recv`, when its type has registered methods.
    pub fn call_method(
        &self,
        recv: &HotVal,
        method: &str,
        args: Vec<RtVal<B>>,
        ctx: &mut Ctx<'_, B>,
    ) -> Result<Option<RtVal<B>>, String> {
        match self.method_for(recv) {
            Some(f) => f(recv, method, args, ctx),
            None => Ok(None),
        }
    }

    /// A registered field of an opaque value.
    pub fn field(&self, value: &OpaqueVal, field: &str) -> Option<HotVal> {
        self.fields
            .get(&value.value_type_id())
            .and_then(|f| f(value, field))
    }

    /// A number that changes whenever anything is registered, and that no other table has: what
    /// a call site that cached a lookup in this table compares to know the answer still holds.
    pub fn stamp(&self) -> u64 {
        self.stamp
    }

    /// The registered method names.
    pub fn method_names(&self) -> &[&'static str] {
        &self.method_names
    }

    /// The registered function paths.
    pub fn function_names(&self) -> Vec<String> {
        self.fns.items.keys().cloned().collect()
    }

    /// Registers a custom widget plugin (`Widget::new(...)` and its builder methods).
    pub fn register_widget(&mut self, plugin: impl WidgetPlugin<B> + 'static) {
        self.stamp = next_stamp();
        let plugin = Rc::new(plugin);
        let type_name = plugin.name();
        let ctor_path = format!("{type_name}::new");
        let p_ctor = plugin.clone();
        self.fns.insert(
            &ctor_path,
            Rc::new(move |args, ctx| p_ctor.construct(args, ctx)),
            false,
        );
        let p_meth = plugin.clone();
        let methods = plugin.methods();
        self.method_names.extend_from_slice(methods);
        self.methods.insert(
            type_name.to_string(),
            Rc::new(move |recv, method, args, ctx| p_meth.call_method(recv, method, args, ctx)),
        );
    }
}

/// A custom widget type that `#[derive(HotWidget)]` exposes to interpreted views.
///
/// The trait is toolkit-agnostic: a consumer's `bind_gpui!()` bridge wraps any
/// `HotWidget + IntoElement` into a [`WidgetPlugin`] so interpreted views can call
/// `MyWidget::new(..).field(..)` and pass the widget to `.child(..)`.
pub trait HotWidget: Sized + Clone + 'static {
    /// Short Rust type name (e.g. `"StatusBadge"`).
    fn widget_name() -> &'static str;

    /// Builder method names supported by [`Self::apply_hot_method`].
    fn widget_methods() -> &'static [&'static str];

    /// Constructs the widget from positional constructor arguments (matching field order, or
    /// `Default` values for omitted trailing fields when `#[hot_widget(default)]` is used).
    fn from_hot_args(args: &[HotVal]) -> Result<Self, String>;

    /// Applies one fluent builder method (`widget.foo(arg)`), mutating `self` in place.
    /// Returns `Ok(true)` if the method was handled, `Ok(false)` if unknown.
    fn apply_hot_method(&mut self, method: &str, args: &[HotVal]) -> Result<bool, String>;
}

/// Runtime bridge connecting a custom widget type to a [`UiBackend`].
pub trait WidgetPlugin<B: UiBackend> {
    /// Short widget type name (also used as the constructor prefix `Name::new`).
    fn name(&self) -> &'static str;

    /// Fluent method names exposed by this widget.
    fn methods(&self) -> &'static [&'static str];

    /// Handles `Name::new(args...)`.
    fn construct(&self, args: Vec<RtVal<B>>, ctx: &mut Ctx<'_, B>) -> Result<RtVal<B>, String>;

    /// Handles a builder method on a widget value (`Ok(None)` if not recognized).
    fn call_method(
        &self,
        recv: &HotVal,
        method: &str,
        args: Vec<RtVal<B>>,
        ctx: &mut Ctx<'_, B>,
    ) -> Result<Option<RtVal<B>>, String>;
}
