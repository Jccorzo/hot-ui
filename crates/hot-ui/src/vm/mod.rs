//! The bytecode VM: a stack machine with explicit call frames.
//!
//! A run executes compiled prototypes ([`crate::compiler`]) over one value stack. Locals live in
//! the stack slots of their frame; a call to an interpreted function or closure pushes a frame
//! instead of recursing natively. Builtin methods that take a closure (`.map(|x| ..)`) and
//! backend callbacks re-enter the VM for that closure, inside the same call-depth budget.
//!
//! Fuel is counted at every interpreted call and at every loop back-edge; call depth, collection
//! length, string length and an approximate heap budget come from [`EvalLimits`]. Division by
//! zero, integer overflow, a bad index or cast, `unwrap` on `None`, and reading a value that was
//! moved away are diagnostics with the line and column of the instruction, never panics.
//!
//! Values are [`RtVal`]s, the values every backend uses.
//! Elements under construction can only move: reading one moves it out of its slot, and reading
//! the slot again is a "use of moved value" diagnostic.

pub mod coro;
mod edit;
pub(crate) use edit::ELEMS_PER_OP;
pub(crate) mod link;
pub(crate) mod nested;
#[doc(hidden)]
pub mod op;
pub(crate) mod slot;
pub mod stats;

use slot::Slot;

use std::any::{Any, TypeId as AnyTypeId};
use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::args::{Args, NodeCall};
use crate::backend::{Ctx, HostLookup, HotClosure, HotPlace, RtVal, UiBackend};
use crate::compiler::codegen::{compile_const, compile_fn, ModuleCtx, BINOPS};
use crate::compiler::{FormatDesc, MutTo, NameRef, Pat, PlaceDesc, PlaceStep, Proto};
use crate::deep;
use crate::diag::{HotDiagnostic, Span};
use crate::engine::{ContextKind, OutputStream, OutsideItem};
use crate::fmtspec::{FmtPiece, FmtRef};
use crate::ir::{ExprIr, ExprKind, HotFnIr, LitIr};
use crate::limits::{EvalLimits, FuelKind, HotEvalError};
use crate::nest;
use crate::rt::{self, EResult, Flow, Runtime};
use crate::scope::{FileScope, NotLowerable, ScopeConst};
use crate::slots::HotSlots;
use crate::text::{self, Bounded, Sink, Stop};
use crate::types::TypeRegistry;
use crate::value::{EnumFields, HotVal, StructVal};
use nested::HostCtx;
use op::{a_of, bx_of, op_of, Op};

/// How much native stack nested runs (closures called by builtin methods) may use.
const STACK_BUDGET_BYTES: usize = 1024 * 1024;

#[inline(never)]
fn stack_position() -> usize {
    let probe = 0u8;
    std::hint::black_box(&probe) as *const u8 as usize
}

/// What the modules of one engine share.
pub(crate) struct EngineShared {
    /// The current version of each module, by name (a watched file's name is its path).
    pub modules: RefCell<FxHashMap<Rc<str>, Rc<VmModule>>>,
    /// Older versions of watched files that the registry still keeps (a view's last-known-good
    /// version), by the address of their scope. An entry holds its scope, so the address stays
    /// unique while it is here; it is dropped once the registry lets go of the scope.
    #[cfg(feature = "dev")]
    pub versions: RefCell<FxHashMap<usize, Rc<VmModule>>>,
    pub limits: std::cell::Cell<EvalLimits>,
    pub types: RefCell<TypeRegistry>,
    pub errors: RefCell<Vec<HotDiagnostic>>,
    /// This is the engine of the `#[hot_ui]` registry on this thread: limits, runtime errors and
    /// calls to other watched files go through [`crate::HotRegistry`].
    #[cfg(feature = "dev")]
    pub registry: bool,
    /// Counts the changes to the set of modules (a module installed, replaced or removed):
    /// what a call site remembers about another module is good for one value of it.
    pub link_epoch: std::cell::Cell<u64>,
    /// Modules compile sandboxed: guest output needs a sink.
    pub sandboxed: std::cell::Cell<bool>,
    /// Where `println!` and its kin write, when the embedder gave a place.
    pub output: RefCell<Option<crate::engine::OutputSink>>,
    /// Which methods of `window` and `cx` guest code may call (all when unset).
    pub context_filter: RefCell<Option<crate::engine::ContextFilter>>,
    /// Which items outside the engine guest code may reach (all when unset); each module of
    /// the engine holds it too.
    pub outside: Rc<Outside>,
    /// Tasks of this engine made and not yet ended (see [`coro::HotTask`]).
    pub live_tasks: Rc<std::cell::Cell<u32>>,
}

impl EngineShared {
    pub(crate) fn new(limits: EvalLimits) -> Self {
        EngineShared {
            modules: Default::default(),
            #[cfg(feature = "dev")]
            versions: Default::default(),
            limits: std::cell::Cell::new(limits),
            types: Default::default(),
            errors: Default::default(),
            #[cfg(feature = "dev")]
            registry: false,
            link_epoch: std::cell::Cell::new(0),
            sandboxed: std::cell::Cell::new(false),
            output: RefCell::new(None),
            context_filter: RefCell::new(None),
            outside: Rc::default(),
            live_tasks: Rc::default(),
        }
    }

    #[cfg(feature = "dev")]
    fn is_registry(&self) -> bool {
        self.registry
    }
}

/// An engine's outside filter (see [`crate::HotEngine::set_outside_filter`]) and its
/// generation: 0 while there is none, and a number no other filter has had once one is set,
/// which call sites compare to know that an answer they remember still holds.
#[derive(Default)]
pub(crate) struct Outside {
    gen: std::cell::Cell<u64>,
    filter: RefCell<Option<crate::engine::OutsideFilter>>,
}

impl Outside {
    /// The generation of the filter: 0 when there is none.
    #[inline]
    pub(crate) fn gen(&self) -> u64 {
        self.gen.get()
    }

    pub(crate) fn set(&self, filter: crate::engine::OutsideFilter) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        *self.filter.borrow_mut() = Some(filter);
        self.gen
            .set(NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed));
    }

    /// Whether guest code may reach `item` (always without a filter).
    pub(crate) fn allows(&self, item: OutsideItem<'_>) -> bool {
        if self.gen() == 0 {
            return true;
        }
        // The filter is called without the cell borrowed.
        let filter = self.filter.borrow().clone();
        filter.is_none_or(|allow| allow(item))
    }

    /// Whether the host table's function registered at `path` (joined with `::`) is allowed.
    pub(crate) fn allows_host_fn(&self, path: &str) -> bool {
        let segs = split_path(path);
        self.allows(OutsideItem::Function {
            path: &segs,
            host_table: true,
        })
    }

    /// Whether the host table's constant registered at `path` (joined with `::`) is allowed.
    pub(crate) fn allows_host_const(&self, path: &str) -> bool {
        let segs = split_path(path);
        self.allows(OutsideItem::Value {
            path: &segs,
            host_table: true,
        })
    }

    /// The host table's lookup filter: `None` without a filter, so the lookup is unchanged.
    pub(crate) fn host_fns(&self) -> Option<impl Fn(&str) -> bool + '_> {
        (self.gen() != 0).then_some(|p: &str| self.allows_host_fn(p))
    }

    /// As [`Outside::host_fns`], for constants.
    pub(crate) fn host_consts(&self) -> Option<impl Fn(&str) -> bool + '_> {
        (self.gen() != 0).then_some(|p: &str| self.allows_host_const(p))
    }
}

fn split_path(path: &str) -> Vec<String> {
    path.split("::").map(str::to_string).collect()
}

/// The host table's lookup filter of [`Outside::host_fns`] or [`Outside::host_consts`].
fn visible<F: Fn(&str) -> bool>(allow: &Option<F>) -> crate::backend::Visible<'_> {
    allow.as_ref().map(|f| f as &dyn Fn(&str) -> bool)
}

/// Writes guest output (`println!`, `dbg!`, ..) of `module` to its engine's sink, else to the
/// process's stdout or stderr; a sandboxed engine without a sink has no output at all.
fn write_out(module: &VmModule, stream: OutputStream, text: &str) -> Result<(), String> {
    if let Some(shared) = module.engine() {
        let sink = shared.output.borrow().clone();
        match sink {
            Some(sink) => {
                sink(stream, text);
                return Ok(());
            }
            None if shared.sandboxed.get() => {
                return Err("a sandboxed engine has no output: give it one with \
                            `HotEngine::set_output`"
                    .to_string())
            }
            None => {}
        }
    }
    match stream {
        OutputStream::Stdout => print!("{text}"),
        _ => eprint!("{text}"),
    }
    Ok(())
}

/// One version of one module (a watched file or an engine module), with its functions compiled
/// on first call.
pub(crate) struct VmModule {
    pub name: Rc<str>,
    pub scope: Arc<FileScope>,
    pub file: Arc<Path>,
    /// The engine the module belongs to (weak: a closure that outlives its engine fails cleanly).
    engine: std::rc::Weak<EngineShared>,
    /// The engine's outside filter, read where the module's code runs.
    pub outside: Rc<Outside>,
    pub has_types: bool,
    fns: RefCell<FxHashMap<usize, Result<Rc<Proto>, HotDiagnostic>>>,
    consts: RefCell<FxHashMap<String, Result<Rc<Proto>, HotDiagnostic>>>,
    /// The method names the compiled code depends on, each with whether some module of the
    /// engine declared it: a built-in's name is compiled otherwise when a type has it too.
    asked: RefCell<FxHashMap<String, bool>>,
    /// [`crate::resolve::Names::assoc_epoch`] of the engine, and its value `asked` is good for.
    names_epoch: Rc<std::cell::Cell<u64>>,
    asked_at: std::cell::Cell<u64>,
}

impl VmModule {
    pub(crate) fn new(name: Rc<str>, scope: Arc<FileScope>, engine: &Rc<EngineShared>) -> Self {
        let file: Arc<Path> = Arc::from(scope.path());
        let has_types = !scope.types().is_empty() || !scope.aliases().is_empty();
        VmModule {
            name,
            scope,
            file,
            engine: Rc::downgrade(engine),
            outside: engine.outside.clone(),
            has_types,
            fns: RefCell::new(FxHashMap::default()),
            consts: RefCell::new(FxHashMap::default()),
            asked: RefCell::new(FxHashMap::default()),
            names_epoch: engine.types.borrow().names().assoc_epoch(),
            asked_at: std::cell::Cell::new(0),
        }
    }

    pub(crate) fn engine(&self) -> Option<Rc<EngineShared>> {
        self.engine.upgrade()
    }

    fn with_ctx<T>(&self, f: impl FnOnce(&ModuleCtx<'_>) -> T) -> T {
        let shared = self.engine();
        let types = shared.as_ref().map(|s| s.types.borrow());
        let declared = |m: &str| {
            let is = self.declares(types.as_deref(), m);
            self.asked.borrow_mut().insert(m.to_string(), is);
            is
        };
        f(&ModuleCtx {
            scope: &self.scope,
            file: &self.file,
            types: types
                .as_deref()
                .filter(|_| self.has_types)
                .map(|t| (t, &*self.name)),
            declared: &declared,
        })
    }

    /// Whether this module, or another of the engine (whose types are `types`), declares an
    /// associated function `m`.
    fn declares(&self, types: Option<&TypeRegistry>, m: &str) -> bool {
        self.scope.has_assoc_named(m) || types.is_some_and(|t| t.names().any_assoc_named(m))
    }

    /// Drops the compiled code when a method name it depends on was declared, or stopped being,
    /// since.
    fn check_names(&self) {
        let now = self.names_epoch.get();
        if self.asked_at.replace(now) == now {
            return;
        }
        let shared = self.engine();
        let types = shared.as_ref().map(|s| s.types.borrow());
        let same = self
            .asked
            .borrow()
            .iter()
            .all(|(m, was)| self.declares(types.as_deref(), m) == *was);
        if !same {
            self.asked.borrow_mut().clear();
            self.fns.borrow_mut().clear();
            self.consts.borrow_mut().clear();
        }
    }

    /// The compiled form of `ir`, a function of this module.
    pub(crate) fn proto(&self, ir: &Arc<HotFnIr>) -> Result<Rc<Proto>, HotDiagnostic> {
        self.check_names();
        let key = Arc::as_ptr(ir) as usize;
        if let Some(p) = self.fns.borrow().get(&key) {
            return p.clone();
        }
        let compiled = self.with_ctx(|ctx| compile_fn(ctx, ir)).map(Rc::new);
        self.fns.borrow_mut().insert(key, compiled.clone());
        compiled
    }

    fn const_proto(&self, key: &str, expr: &ExprIr) -> Result<Rc<Proto>, HotDiagnostic> {
        self.check_names();
        if let Some(p) = self.consts.borrow().get(key) {
            return p.clone();
        }
        let compiled = self
            .with_ctx(|ctx| compile_const(ctx, key, expr))
            .map(Rc::new);
        self.consts
            .borrow_mut()
            .insert(key.to_string(), compiled.clone());
        compiled
    }

    /// The disassembly of function `name`.
    pub(crate) fn disassemble(&self, name: &str) -> Option<Result<String, HotDiagnostic>> {
        let segs: Vec<String> = name.split("::").map(str::to_string).collect();
        match self.scope.resolve_fn(&segs)? {
            Ok(ir) => Some(self.proto(ir).map(|p| p.disassemble())),
            Err(n) => Some(Err(HotDiagnostic {
                file: self.file.to_path_buf(),
                line: n.span.line,
                col: n.span.col,
                message: n.reason.clone(),
                hint: None,
            })),
        }
    }

    fn limits(&self) -> EvalLimits {
        match self.engine() {
            #[cfg(feature = "dev")]
            Some(s) if s.is_registry() => crate::registry::HotRegistry::global().limits(),
            Some(s) => s.limits.get(),
            None => EvalLimits::DEFAULT,
        }
    }

    fn record_error(&self, d: &HotDiagnostic) {
        match self.engine() {
            #[cfg(feature = "dev")]
            Some(s) if s.is_registry() => {
                crate::registry::HotRegistry::global().record_runtime_error(d.clone())
            }
            Some(s) => s.errors.borrow_mut().push(d.clone()),
            None => {}
        }
    }
}

/// A closure of the VM: its compiled body, the module version it was created in, and its
/// captured values.
pub(crate) struct VmClosure<B: UiBackend> {
    pub(crate) proto: Rc<Proto>,
    pub(crate) module: Rc<VmModule>,
    captured: RefCell<Vec<Slot<B>>>,
    /// The slots of its captures that are a place (see [`FrameExtra::given`]).
    given: Box<[u16]>,
    /// A future (an `async` block): it has been awaited, and cannot run again.
    awaited: Cell<bool>,
    /// A reference to a closure (`&mut a`): reads of it as a value give the reference.
    by_ref: bool,
    /// How deep the closure nests: one more than its deepest captured value (which it never
    /// changes; see [`nest::rt_depth`]).
    depth: u32,
}

impl<B: UiBackend> VmClosure<B> {
    pub(crate) fn arity(&self) -> usize {
        self.proto.nparams as usize
    }

    /// A copy of the closure (`by_ref`: a reference to it): its own variables are copied (shared),
    /// those it shares with a function stay shared. `None` when it holds what cannot be copied.
    fn copy(&self, by_ref: bool) -> Option<VmClosure<B>> {
        let captured = self.captured.borrow();
        let mut out = Vec::with_capacity(captured.len());
        for (k, cap) in captured.iter().enumerate() {
            let shared = by_ref
                || self.proto.capture_shared.get(k).copied().unwrap_or(false)
                || self.given.contains(&(self.proto.nparams + k as u16));
            out.push(match cap {
                cap if shared => cap.try_clone()?,
                Slot::Cell(c) => Slot::new_cell(Slot::from_rt(own_copy(&c.borrow())?)),
                Slot::Other(v) => Slot::Other(Box::new(own_copy(v)?)),
                cap => cap.try_clone()?,
            });
        }
        Some(VmClosure {
            proto: self.proto.clone(),
            module: self.module.clone(),
            captured: RefCell::new(out),
            given: self.given.clone(),
            awaited: Cell::new(false),
            by_ref,
            depth: self.depth,
        })
    }

    /// How deep the closure nests.
    pub(crate) fn depth(&self) -> u32 {
        self.depth
    }
}

/// `v`, which an instruction read, as its operand `how` says ([`crate::compiler::codegen::Taken`]):
/// a `move` closure read as a value is a copy with its own copy of what it captured, as a `Copy`
/// closure is in Rust (any other closure read as a value is moved, and its state with it).
#[inline]
fn taken<B: UiBackend>(v: &mut RtVal<B>, how: u8) {
    #[inline(never)]
    fn closure<B: UiBackend>(v: &mut RtVal<B>, how: u8) {
        if how != crate::compiler::codegen::Taken::Ref as u8 {
            if let Some(c) = own_copy(v) {
                *v = c;
            }
            return;
        }
        if let RtVal::Closure(c) = v {
            if c.inner.proto.moves && !c.inner.by_ref {
                if let Some(r) = c.inner.copy(true) {
                    *c = Rc::new(HotClosure { inner: r });
                }
            }
        }
    }
    if how != crate::compiler::codegen::Taken::Place as u8
        && matches!(
            v,
            RtVal::Closure(_) | RtVal::Tuple(_) | RtVal::List(_) | RtVal::Opt(Some(_))
        )
    {
        closure(v, how);
    }
}

/// A copy of `v` in which each `move` closure has its own copy of what it captured. `None` when
/// something in it cannot be copied.
fn own_copy<B: UiBackend>(v: &RtVal<B>) -> Option<RtVal<B>> {
    let all = |items: &[RtVal<B>]| {
        items
            .iter()
            .map(|i| own_copy(i))
            .collect::<Option<Vec<_>>>()
    };
    match v {
        RtVal::Closure(c) if c.inner.proto.moves && !c.inner.by_ref => {
            Some(RtVal::Closure(Rc::new(HotClosure {
                inner: c.inner.copy(false)?,
            })))
        }
        RtVal::Tuple(items) => Some(RtVal::Tuple(all(items)?)),
        RtVal::List(items) => Some(RtVal::List(all(items)?)),
        RtVal::Opt(Some(v)) => Some(RtVal::Opt(Some(Box::new(own_copy(v)?)))),
        v => v.try_clone(),
    }
}

/// What a method call on a value of a declared type runs (see `Vm::declared_method`).
enum Declared {
    /// No method of that name is declared for the type: the built-in one.
    Builtin,
    /// The declared method.
    Method(Rc<VmModule>, Rc<Proto>),
    /// Declared, but it cannot run interpreted, for this reason.
    CannotRun(String),
}

/// `e`, or when it says there is no such method, why the declared one cannot run (`cannot`).
fn declared_instead(e: Flow, cannot: Option<String>) -> Flow {
    match (e, cannot) {
        (Flow::Err(mut d), Some(why)) if d.message.starts_with("unknown method") => {
            d.message = why;
            d.hint = None;
            Flow::Err(d)
        }
        (e, _) => e,
    }
}

struct Frame {
    proto: Rc<Proto>,
    module: Rc<VmModule>,
    base: usize,
    pc: usize,
    iter_base: usize,
    /// `(caller slot, callee slot)` pairs written back on return (`&mut` parameters).
    writeback: Vec<(u16, u16)>,
    /// Returning from this frame ends the current (possibly nested) run.
    boundary: bool,
    /// This frame was counted against the call depth.
    counted: bool,
    /// Places handed to host calls and parameters that are places (`None` for most frames).
    extra: Option<Box<FrameExtra>>,
}

/// What few frames have: places they handed to host calls, and parameters that are places.
#[derive(Default)]
struct FrameExtra {
    /// Places this frame handed to host calls that a host may still write: each is written to
    /// its place in this frame at [`Op::Flush`] (after a call) and when the frame returns.
    pending: Vec<Pending>,
    /// Parameters passed as places ([`RtVal::MutRef`]): each place gets its parameter's value
    /// when the frame returns.
    params: Vec<(u16, HotPlace)>,
    /// Untyped closure parameters (and captures of one) that are a place this call: given a
    /// local of the caller (`f(&mut x)`), written back when the frame returns.
    given: Vec<u16>,
}

/// A place a frame handed to a host call, and where in the frame it points.
struct Pending {
    place: HotPlace,
    /// The local the place is in (relative to the frame's base).
    root: u16,
    /// The way down from the local, as it was when the place was handed over.
    steps: Box<[Step]>,
}

/// One step of a [`Pending`] place.
enum Step {
    Field(Rc<str>),
    /// An element, and the length of its list when the place was handed over (`usize::MAX`
    /// when unknown): a list that has changed length since (Rust forbids it while the place
    /// lives) is not written, rather than the element now at that index.
    Index(usize, usize),
}

/// The lengths of the lists along `steps` from the value in `slot`, as they are now.
fn note_lens<B: UiBackend>(slot: &Slot<B>, steps: &mut [Step]) {
    fn walk(mut cur: Option<&HotVal>, steps: &mut [Step]) {
        for step in steps {
            cur = match step {
                Step::Field(name) => cur.and_then(|v| v.field(name)),
                Step::Index(i, len) => match cur {
                    Some(HotVal::List(items)) => {
                        *len = items.len();
                        items.get(*i)
                    }
                    _ => None,
                },
            };
        }
    }
    match slot {
        Slot::Data(h) => walk(Some(h), steps),
        Slot::Cell(c) => {
            if let Ok(b) = c.try_borrow() {
                walk(b.as_hot(), steps)
            }
        }
        _ => {}
    }
}

/// Whether the value at `path` below the one in `slot` is plain data of a built-in type (a list,
/// an `Option`, ..): its methods are the built-in ones. Not a declared type's value, nor one of
/// the host's. A step `[]` is any element of a list; a path that ends early (an empty list, a
/// `None`) answers yes: what follows then fails as in Rust.
fn is_builtin_at<B: UiBackend>(slot: &Slot<B>, path: &[Rc<str>]) -> bool {
    fn data(mut v: &HotVal, path: &[Rc<str>]) -> bool {
        for step in path {
            let next = match v {
                HotVal::List(items) if &**step == "[]" => items.first(),
                _ => v.field(step),
            };
            match next {
                Some(n) => v = n,
                None => return true,
            }
        }
        !matches!(
            v,
            HotVal::Struct(_) | HotVal::Enum { .. } | HotVal::Opaque(_)
        )
    }
    fn any<B: UiBackend>(v: &RtVal<B>, path: &[Rc<str>]) -> bool {
        match (v, path) {
            (RtVal::Data(h), _) => data(h, path),
            (RtVal::List(items), [_, rest @ ..]) => items.first().is_none_or(|v| any(v, rest)),
            (RtVal::Opt(o), [_, rest @ ..]) => o.as_ref().is_none_or(|v| any(v, rest)),
            (RtVal::List(_) | RtVal::Opt(_) | RtVal::Tuple(_), []) => true,
            _ => false,
        }
    }
    match slot {
        Slot::Data(h) => data(h, path),
        Slot::Other(v) => any(v, path),
        Slot::Cell(c) => any(&*c.borrow(), path),
        Slot::Node(_) | Slot::Moved => false,
    }
}

/// Why place `pd`, below the value in `slot`, is not there: an index out of bounds or the payload
/// of `None`. `at` gives the index in a slot. `None` for a place that is there, or that this
/// cannot see into (a host's value).
fn missing_at<B: UiBackend>(
    slot: &Slot<B>,
    pd: &PlaceDesc,
    at: impl Fn(u16) -> Option<i128>,
) -> Option<String> {
    type Next<'v, V> = Result<Option<&'v V>, String>;
    fn elem<'v, V>(items: &'v [V], ix: Option<i128>) -> Next<'v, V> {
        let Some(raw) = ix else {
            return Ok(None);
        };
        match usize::try_from(raw).ok().and_then(|i| items.get(i)) {
            Some(v) => Ok(Some(v)),
            None => Err(format!("index {raw} out of bounds (len {})", items.len())),
        }
    }
    let none = || Err("called `Option::unwrap()` on a `None` value".to_string());
    let data = |mut v: &HotVal, steps: &[PlaceStep]| -> Result<(), String> {
        for step in steps {
            let next = match (v, step) {
                (HotVal::List(items), PlaceStep::Index(s)) => elem(items, at(*s))?,
                (HotVal::Opt(None), PlaceStep::Field(n, _))
                    if &**n == crate::value::SOME_PAYLOAD =>
                {
                    return none()
                }
                (v, PlaceStep::Field(n, _)) => v.field(n),
                _ => None,
            };
            let Some(next) = next else { break };
            v = next;
        }
        Ok(())
    };
    let any = |mut v: &RtVal<B>| -> Result<(), String> {
        for (k, step) in pd.steps.iter().enumerate() {
            let next = match (v, step) {
                (RtVal::Data(h), _) => return data(h, &pd.steps[k..]),
                (RtVal::List(items), PlaceStep::Index(s)) => elem(items, at(*s))?,
                (RtVal::Opt(None), PlaceStep::Field(..)) => return none(),
                (RtVal::Opt(Some(v)), PlaceStep::Field(..)) => Some(&**v),
                (RtVal::Tuple(items), PlaceStep::Field(n, _)) => {
                    n.parse::<usize>().ok().and_then(|i| items.get(i))
                }
                _ => None,
            };
            let Some(next) = next else { break };
            v = next;
        }
        Ok(())
    };
    match slot {
        Slot::Data(h) => data(h, &pd.steps),
        Slot::Other(v) => any(v),
        Slot::Cell(c) => any(&c.borrow()),
        Slot::Node(_) | Slot::Moved => Ok(()),
    }
    .err()
}

/// Writes `v` at `steps` below the value of a local held in `slot` (through its cell when it
/// has one).
fn write_local<B: UiBackend>(slot: &mut Slot<B>, steps: &[Step], v: HotVal) -> Result<(), String> {
    if let Slot::Cell(c) = slot {
        let c = c.clone();
        let mut inner = Slot::from_rt(std::mem::replace(&mut *c.borrow_mut(), RtVal::Moved));
        let res = write_local(&mut inner, steps, v);
        *c.borrow_mut() = inner.into_rt();
        return res;
    }
    if steps.is_empty() {
        *slot = Slot::Data(v);
        return Ok(());
    }
    let mut cur = match slot {
        Slot::Data(h) => h,
        other => {
            return Err(format!(
                "a host wrote through a place in {}, which holds no data",
                other.kind_name()
            ))
        }
    };
    for step in steps {
        cur = match step {
            Step::Field(name) => {
                let ty = cur.type_name();
                cur.field_mut(name)
                    .ok_or_else(|| format!("unknown field `.{name}` on {ty}"))?
            }
            Step::Index(i, was) => match cur {
                HotVal::List(items) => {
                    let len = items.len();
                    if *was != usize::MAX && *was != len {
                        return Err(format!(
                            "a `&mut` place into a list (element {i}) was written after the \
                             list changed length ({was} to {len} elements): Rust forbids \
                             changing a list while a place into it lives"
                        ));
                    }
                    nest::list_mut(items)
                        .get_mut(*i)
                        .ok_or_else(|| format!("index {i} out of bounds (len {len})"))?
                }
                other => return Err(format!("cannot index into {}", other.type_name())),
            },
        };
    }
    *cur = v;
    Ok(())
}

enum Iter<B: UiBackend> {
    List(std::vec::IntoIter<RtVal<B>>),
    Range(i128, i128),
}

/// The reusable buffers of a run.
struct Scratch<B: UiBackend> {
    stack: Vec<Slot<B>>,
    frames: Vec<Frame>,
    iters: Vec<Iter<B>>,
}

thread_local! {
    static SCRATCH: RefCell<FxHashMap<AnyTypeId, Box<dyn Any>>> = RefCell::new(FxHashMap::default());
}

fn take_scratch<B: UiBackend>() -> Scratch<B> {
    SCRATCH
        .with(|s| s.borrow_mut().remove(&AnyTypeId::of::<B>()))
        .and_then(|b| b.downcast::<Scratch<B>>().ok())
        .map(|b| *b)
        .unwrap_or_else(|| Scratch {
            stack: Vec::with_capacity(256),
            frames: Vec::with_capacity(16),
            iters: Vec::new(),
        })
}

fn put_scratch<B: UiBackend>(mut s: Scratch<B>) {
    s.stack.clear();
    s.frames.clear();
    s.iters.clear();
    SCRATCH.with(|c| {
        c.borrow_mut().insert(AnyTypeId::of::<B>(), Box::new(s));
    });
}

/// One run of the VM: a render pass or a callback.
pub(crate) struct Vm<'a, B: UiBackend> {
    backend: &'a B,
    window: Option<&'a mut B::Window>,
    cx: &'a mut B::Cx,
    slots: Option<&'a mut HotSlots<B::Element>>,
    stack: Vec<Slot<B>>,
    frames: Vec<Frame>,
    iters: Vec<Iter<B>>,
    limits: EvalLimits,
    fuel: u32,
    kind: FuelKind,
    depth: usize,
    notified: bool,
    heap: u128,
    stack_base: usize,
    tracked: Option<RtVal<B>>,
    file: Arc<Path>,
    /// Element methods applied in place during this run.
    in_place_hits: u64,
    /// Element methods made by value, and field reads with and without a cached slot.
    node_calls: u64,
    field_hits: u64,
    field_misses: u64,
    fused: u64,
    batches: u64,
    /// This run is a step of a spawned task: `.await` of a host future suspends it.
    task: bool,
    /// In a task step: where in its chain a task spawned by this step is
    /// ([`EvalLimits::max_task_chain`]), as the running task decided.
    task_chain: u32,
    /// This run's string limit, for code that shows a value without being handed the limits
    /// (put back to the enclosing run's when the run ends).
    _preview: text::PreviewLimit,
    /// The text this run may hand to the host as elements in all (its `max_heap_bytes`, within
    /// what the enclosing run has left, charged to it when the run ends).
    _host_text: text::HostTextBudget,
    /// Counts the parts of values this run copies (put back to the enclosing run's count when
    /// the run ends).
    _copies: nest::CopyCount,
    /// Shared locals moved out of their cells for one instruction ([`Op::CellOut`]): the slot
    /// and the cell (`None` for a local that has none).
    cell_stash: Vec<(usize, Option<slot::Cell<B>>)>,
    /// Whether the arguments on top of the stack are, or may hold, places.
    arg_places: ArgPlaces,
    /// A run nested in one of this run's host calls failed with this: the run fails with it.
    nested_fail: Cell<Option<Box<HotDiagnostic>>>,
}

/// What the arguments of the call about to be made have to do with places.
#[derive(Clone, Copy, PartialEq, Eq)]
enum ArgPlaces {
    /// Nothing.
    None,
    /// Argument set `.0` of the frame's code names `&mut` places among them ([`Op::MutWrap`]):
    /// a host callee gets them as places; an interpreted callee as values, written back as
    /// before.
    Wrap(u32),
    /// They may hold places ([`RtVal::MutRef`], handed over or from a host calling a closure):
    /// the next frame pushed takes them as parameters that are places.
    Adopt,
}

impl<'a, B: UiBackend> Vm<'a, B> {
    fn new(
        backend: &'a B,
        limits: EvalLimits,
        kind: FuelKind,
        file: Arc<Path>,
        slots: Option<&'a mut HotSlots<B::Element>>,
        window: Option<&'a mut B::Window>,
        cx: &'a mut B::Cx,
    ) -> Self {
        let s = take_scratch::<B>();
        Vm {
            backend,
            window,
            cx,
            slots,
            stack: s.stack,
            frames: s.frames,
            iters: s.iters,
            limits,
            fuel: match kind {
                FuelKind::Render => limits.max_render_ops,
                FuelKind::Callback => limits.max_callback_ops,
            },
            kind,
            depth: 0,
            notified: false,
            heap: 0,
            stack_base: stack_position(),
            tracked: None,
            file,
            in_place_hits: 0,
            node_calls: 0,
            field_hits: 0,
            field_misses: 0,
            fused: 0,
            batches: 0,
            task: false,
            task_chain: 0,
            _preview: text::PreviewLimit::set(limits.max_string_bytes),
            _host_text: text::HostTextBudget::set(limits.max_heap_bytes as u64),
            _copies: nest::CopyCount::start(),
            cell_stash: Vec::new(),
            arg_places: ArgPlaces::None,
            nested_fail: Cell::new(None),
        }
    }

    fn finish(mut self) {
        // A run that failed between `CellOut` and `CellIn`: the values go back to their cells.
        while let Some((at, cell)) = self.cell_stash.pop() {
            if let (Some(c), Some(slot)) = (cell, self.stack.get_mut(at)) {
                *c.borrow_mut() = std::mem::replace(slot, Slot::Moved).into_rt();
                *slot = Slot::Cell(c);
            }
        }
        let stack = std::mem::take(&mut self.stack);
        let frames = std::mem::take(&mut self.frames);
        let iters = std::mem::take(&mut self.iters);
        stats::add_in_place(self.in_place_hits);
        stats::add_run(
            self.node_calls,
            self.field_hits,
            self.field_misses,
            self.fused,
            self.batches,
        );
        put_scratch(Scratch {
            stack,
            frames,
            iters,
        });
    }

    /// The refusal of `method` of the window (`window`) or app context by the context filter,
    /// naming the receiver as the guest wrote it (`who`), else by its type.
    #[cold]
    fn refused_context_method(
        &self,
        span: Span,
        window: bool,
        who: Option<&str>,
        method: &str,
    ) -> Flow {
        let ty = if window {
            self.backend.window_type_name()
        } else {
            self.backend.cx_type_name()
        };
        let call = match who {
            Some(w) => format!("`{w}.{method}()`"),
            None => format!("`.{method}()` of `{ty}`"),
        };
        Flow::Err(self.mk_diag(
            span,
            format!("{call} is not allowed: this engine does not let guest code reach it"),
            None,
        ))
    }

    /// Whether the engine running the current frame lets guest code call `method` of the window
    /// (`window`) or app context.
    fn context_allows(&self, window: bool, method: &str) -> bool {
        let Some(shared) = self.frames.last().and_then(|f| f.module.engine()) else {
            return true;
        };
        let filter = shared.context_filter.borrow().clone();
        match filter {
            Some(allow) => {
                let kind = if window {
                    ContextKind::Window
                } else {
                    ContextKind::App
                };
                allow(kind, method)
            }
            None => true,
        }
    }

    fn cur_file(&self) -> Arc<Path> {
        self.frames
            .last()
            .map(|f| f.module.file.clone())
            .unwrap_or_else(|| self.file.clone())
    }

    fn mk_diag(&self, span: Span, msg: impl Into<String>, hint: Option<String>) -> HotDiagnostic {
        if let Some(d) = self.nested_fail.take() {
            return *d;
        }
        HotDiagnostic {
            file: self.cur_file().to_path_buf(),
            line: span.line,
            col: span.col,
            message: msg.into(),
            hint,
        }
    }

    fn fail<T>(&self, span: Span, msg: impl Into<String>) -> EResult<T> {
        Err(Flow::Err(self.mk_diag(span, msg, None)))
    }

    fn limit(&self, e: HotEvalError) -> Flow {
        if let Some(d) = self.nested_fail.take() {
            return Flow::Err(*d);
        }
        Flow::Err(e.to_diagnostic(&self.cur_file()))
    }

    #[inline]
    fn tick(&mut self, span: Span) -> EResult<()> {
        self.spend(1, span)
    }

    /// Counts `ops` operations, and the parts of values copied since the last count (see
    /// [`nest::take_copies`]); the run's fuel diagnostic at `span` when that is more than it
    /// has left.
    #[inline]
    fn spend(&mut self, ops: u64, span: Span) -> EResult<()> {
        let cost = ops.saturating_add(nest::take_copies());
        if cost > u64::from(self.fuel) {
            self.fuel = 0;
            let budget = match self.kind {
                FuelKind::Render => self.limits.max_render_ops,
                FuelKind::Callback => self.limits.max_callback_ops,
            };
            return Err(self.limit(HotEvalError::FuelExhausted {
                span,
                kind: self.kind,
                budget,
            }));
        }
        self.fuel -= cost as u32;
        Ok(())
    }

    /// How deep `v` nests, refused when it is deeper than the run's `max_value_depth` less
    /// `above` (the levels of the value it is about to be put in), at `span`. The parts a walk
    /// visits are counted against the run's fuel (none for the parts of a list, tuple or struct
    /// just built from them: `fresh`; see [`nest::depth`]).
    fn nest_rt(&mut self, v: &RtVal<B>, above: u32, fresh: bool, span: Span) -> EResult<u32> {
        self.nested(above, span, |limit, budget| {
            nest::rt_depth(v, limit, fresh, budget)
        })
    }

    /// [`Vm::nest_rt`] of plain data.
    fn nest_hot(&mut self, v: &HotVal, above: u32, fresh: bool, span: Span) -> EResult<u32> {
        self.nested(above, span, |limit, budget| {
            nest::depth(v, limit, fresh, budget)
        })
    }

    fn nested(
        &mut self,
        above: u32,
        span: Span,
        walk: impl FnOnce(u32, &mut u64) -> Result<u32, nest::Stop>,
    ) -> EResult<u32> {
        let max = self.limits.max_value_depth;
        let limit = u32::from(max).saturating_sub(above);
        let mut budget = u64::from(self.fuel);
        let res = walk(limit, &mut budget);
        self.fuel = u32::try_from(budget).unwrap_or(u32::MAX).min(self.fuel);
        match res {
            Ok(d) => Ok(d),
            Err(nest::Stop::OutOfOps) => {
                self.fuel = 0;
                self.tick(span)?;
                unreachable!("a run with no fuel left fails its next operation")
            }
            Err(nest::Stop::TooDeep(at)) => {
                let max = if at == limit {
                    max
                } else {
                    u16::try_from(at).unwrap_or(max)
                };
                Err(self.limit(HotEvalError::ValueDepthExceeded { span, max }))
            }
        }
    }

    fn enter_call(&mut self, span: Span) -> EResult<()> {
        self.tick(span)?;
        let max = self.limits.max_call_depth;
        if self.depth >= usize::from(max) {
            return Err(self.limit(HotEvalError::CallDepthExceeded { span, max }));
        }
        self.depth += 1;
        Ok(())
    }

    fn alloc(&mut self, bytes: usize, span: Span) -> EResult<()> {
        self.heap += bytes as u128;
        let max = self.limits.max_heap_bytes;
        if self.heap > max as u128 {
            return Err(self.limit(HotEvalError::HeapLimitExceeded {
                span,
                requested: self.heap,
                max,
            }));
        }
        Ok(())
    }

    fn vm_check_len(&self, len: u128, span: Span) -> EResult<()> {
        let max = self.limits.max_collection_len;
        if len > max as u128 {
            return Err(self.limit(HotEvalError::CollectionLimitExceeded {
                span,
                requested: len,
                max,
            }));
        }
        Ok(())
    }

    fn vm_check_str(&self, len: u128, span: Span) -> EResult<()> {
        let max = self.limits.max_string_bytes;
        if len > max as u128 {
            return Err(self.limit(HotEvalError::StringLimitExceeded {
                span,
                requested: len,
                max,
            }));
        }
        Ok(())
    }

    /// A text that becomes a string value of this run: at most the string limit, and at most
    /// the heap the run has left; its walks may visit as many values as there are operations
    /// left.
    fn text_value(&self) -> Bounded {
        let heap_left = (self.limits.max_heap_bytes as u128).saturating_sub(self.heap);
        let max = (self.limits.max_string_bytes as u128).min(heap_left) as usize;
        Bounded::new(max, u64::from(self.fuel))
    }

    /// Charges the values `out`'s walks visited, and gives its text or the diagnostic of the
    /// limit that stopped it (see [`Runtime::text_finish`]).
    fn text_finish(
        &mut self,
        out: Bounded,
        stopped: Result<(), Stop>,
        span: Span,
    ) -> EResult<String> {
        // The values the text visited, and its bytes written.
        let bytes = (out.len() / deep::STR_BYTES_PER_OP) as u64;
        let spent = u32::try_from(out.spent().saturating_add(bytes)).unwrap_or(u32::MAX);
        self.fuel = self.fuel.saturating_sub(spent);
        match stopped {
            Ok(()) => Ok(out.into_string()),
            Err(Stop::Long { .. }) if out.is_preview() => {
                let mut shown = out.into_string();
                shown.push('…');
                Ok(shown)
            }
            Err(Stop::Long { requested }) => {
                let max = self.limits.max_string_bytes;
                if requested > max as u128 {
                    Err(self.limit(HotEvalError::StringLimitExceeded {
                        span,
                        requested,
                        max,
                    }))
                } else {
                    // Within the string limit, past the heap the run has left.
                    Err(self.limit(HotEvalError::HeapLimitExceeded {
                        span,
                        requested: self.heap.saturating_add(requested),
                        max: self.limits.max_heap_bytes,
                    }))
                }
            }
            Err(Stop::Ops) => {
                self.fuel = 0;
                self.tick(span).map(|()| String::new())
            }
            Err(Stop::Fmt) => self.fail(span, "a value could not be written as text"),
        }
    }

    /// Runs a walk of `deep` with the operations the run has left, and charges what it visited
    /// (each value inside a list, tuple, option, struct or enum is one); a walk that runs out
    /// is the run's fuel diagnostic at `span`.
    fn walk_counted<T>(
        &mut self,
        span: Span,
        walk: impl FnOnce(&mut u64) -> Result<T, deep::OutOfOps>,
    ) -> EResult<T> {
        let mut budget = u64::from(self.fuel);
        let res = walk(&mut budget);
        self.fuel = u32::try_from(budget).unwrap_or(u32::MAX).min(self.fuel);
        match res {
            Ok(v) => Ok(v),
            Err(deep::OutOfOps) => {
                self.fuel = 0;
                self.tick(span)?;
                unreachable!("a run with no fuel left fails its next operation")
            }
        }
    }

    /// `x op y` for a comparison of which one side has parts (a list, tuple, option, struct or
    /// enum), compared part by part and counted; `None` for anything else, which the plain
    /// path decides (an opaque side may be the backend's to compare).
    fn compare_parts(
        &mut self,
        op: crate::diag::BinOp,
        x: &HotVal,
        y: &HotVal,
        span: Span,
    ) -> EResult<Option<bool>> {
        use crate::diag::BinOp;
        use std::cmp::Ordering::{Equal, Greater, Less};
        let has_parts = |v: &HotVal| {
            matches!(
                v,
                HotVal::List(_)
                    | HotVal::Tuple(_)
                    | HotVal::Opt(Some(_))
                    | HotVal::Struct(_)
                    | HotVal::Enum { .. }
            )
        };
        let opaque = |v: &HotVal| matches!(v, HotVal::Opaque(_));
        if !(has_parts(x) || has_parts(y)) || opaque(x) || opaque(y) {
            return Ok(None);
        }
        let ord = |o: Option<std::cmp::Ordering>, want: &[std::cmp::Ordering]| {
            o.is_some_and(|o| want.contains(&o))
        };
        Ok(Some(match op {
            BinOp::Eq => self.walk_counted(span, |b| deep::eq(x, y, b))?,
            BinOp::Ne => !self.walk_counted(span, |b| deep::eq(x, y, b))?,
            BinOp::Lt => ord(
                self.walk_counted(span, |b| deep::partial_cmp(x, y, b))?,
                &[Less],
            ),
            BinOp::Le => ord(
                self.walk_counted(span, |b| deep::partial_cmp(x, y, b))?,
                &[Less, Equal],
            ),
            BinOp::Gt => ord(
                self.walk_counted(span, |b| deep::partial_cmp(x, y, b))?,
                &[Greater],
            ),
            BinOp::Ge => ord(
                self.walk_counted(span, |b| deep::partial_cmp(x, y, b))?,
                &[Greater, Equal],
            ),
            _ => return Ok(None),
        }))
    }

    // ---- frames ----

    /// Pushes a frame for an interpreted function whose arguments are on top of the stack.
    fn push_fn_frame(
        &mut self,
        module: Rc<VmModule>,
        proto: Rc<Proto>,
        argc: usize,
        arg_locals: &[Option<u16>],
        span: Span,
        boundary: bool,
    ) -> EResult<()> {
        if argc != proto.nparams as usize {
            return Err(Flow::Err(self.mk_diag(
                span,
                format!(
                    "hot function signature changed: compiled caller passed {} args, source now has {}",
                    argc, proto.nparams
                ),
                Some("Recompile once after changing a #[hot_ui] function's parameters.".into()),
            )));
        }
        self.enter_call(span)?;
        let base = self.stack.len() - argc;
        let extra = self.adopt(base, argc);
        self.stack
            .resize_with(base + proto.nslots as usize, || Slot::Data(HotVal::Unit));
        let writeback = proto
            .param_mut_ref
            .iter()
            .enumerate()
            .filter(|(_, m)| **m)
            .filter_map(|(i, _)| self.arg_local(arg_locals, i).map(|c| (c, i as u16)))
            .collect();
        self.frames.push(Frame {
            proto,
            module,
            base,
            pc: 0,
            iter_base: self.iters.len(),
            writeback,
            boundary,
            counted: true,
            extra,
        });
        Ok(())
    }

    /// For a frame about to be pushed over the `argc` arguments at `base`: when they may hold
    /// places ([`ArgPlaces::Adopt`]), each place becomes its value, and a parameter whose place
    /// gets the final value when the frame returns. An interpreted callee takes `&mut` places
    /// not yet handed over ([`ArgPlaces::Wrap`]) as values.
    #[inline]
    fn adopt(&mut self, base: usize, argc: usize) -> Option<Box<FrameExtra>> {
        match std::mem::replace(&mut self.arg_places, ArgPlaces::None) {
            ArgPlaces::Adopt => self.adopt_slow(base, argc),
            ArgPlaces::None | ArgPlaces::Wrap(_) => None,
        }
    }

    /// Hands the `&mut` places among the `argc` arguments on top of the stack over as places,
    /// when [`Op::MutWrap`] named some: the call goes to the host (or to code that takes them
    /// as parameters that are places).
    #[inline]
    fn wrap_args(&mut self, proto: &Proto, base: usize, argc: usize) {
        if let ArgPlaces::Wrap(set) = self.arg_places {
            self.mut_wrap(proto, base, argc, set as usize);
        }
    }

    #[cold]
    #[inline(never)]
    fn adopt_slow(&mut self, base: usize, argc: usize) -> Option<Box<FrameExtra>> {
        let mut params = Vec::new();
        for i in 0..argc {
            let slot = &mut self.stack[base + i];
            if let Slot::Other(b) = slot {
                if let RtVal::MutRef(p) = &**b {
                    let p = p.clone();
                    *slot = Slot::Data(p.get());
                    params.push((i as u16, p));
                }
            }
        }
        (!params.is_empty()).then(|| {
            Box::new(FrameExtra {
                pending: Vec::new(),
                params,
                given: Vec::new(),
            })
        })
    }

    /// Pushes a frame for a closure whose arguments are on top of the stack.
    /// The caller's local argument `i` names for write-back, if it was a place on this call (see
    /// [`crate::compiler::IF_PLACE`]); called before the callee's frame is pushed.
    fn arg_local(&self, arg_locals: &[Option<u16>], i: usize) -> Option<u16> {
        use crate::compiler::IF_PLACE;
        let raw = arg_locals.get(i).copied().flatten()?;
        if raw & IF_PLACE == 0 {
            return Some(raw);
        }
        let s = raw & !IF_PLACE;
        let given = self
            .frames
            .last()?
            .extra
            .as_ref()
            .is_some_and(|e| e.given.contains(&s) || e.params.iter().any(|(p, _)| *p == s));
        given.then_some(s)
    }

    fn push_closure_frame(
        &mut self,
        closure: &HotClosure<B>,
        argc: usize,
        span: Span,
        boundary: bool,
        arg_locals: &[Option<u16>],
    ) -> EResult<()> {
        if closure.inner.proto.is_async {
            return self.fail(
                span,
                "a future cannot be called: `.await` it inside `async` code",
            );
        }
        self.push_code_frame(closure, argc, span, boundary, arg_locals)
    }

    /// Pushes a frame for the body of a future (an `async` block) being awaited.
    fn push_future_frame(
        &mut self,
        future: &HotClosure<B>,
        span: Span,
        boundary: bool,
    ) -> EResult<()> {
        if future.inner.awaited.replace(true) {
            return self.fail(span, "this future was already awaited");
        }
        self.push_code_frame(future, 0, span, boundary, &[])
    }

    /// Awaits `v` from a frame whose position is saved: an interpreted future gets a frame
    /// (whose value is the await's), a host future suspends the task.
    fn await_value(&mut self, v: RtVal<B>, span: Span, boundary: bool) -> EResult<()> {
        match v {
            RtVal::Closure(c) if c.inner.proto.is_async => {
                self.push_future_frame(&c, span, boundary)
            }
            RtVal::Data(HotVal::Opaque(o)) => {
                if let Some(cell) = o.downcast_ref::<coro::PendingFuture>() {
                    if !self.task {
                        return self
                            .fail(span, "a host future can only be awaited in a spawned task");
                    }
                    let Some(fut) = cell.0.borrow_mut().take() else {
                        return self.fail(span, "this future was already awaited");
                    };
                    return Err(Flow::Suspend(fut));
                }
                if o.downcast_ref::<coro::TaskHandle<B>>().is_some() {
                    return self.fail(
                        span,
                        "awaiting a spawned task is not supported in a hot view: `.detach()` it",
                    );
                }
                self.fail(
                    span,
                    format!("`.await` expects a future, got {}", o.short_type_name()),
                )
            }
            other => self.fail(
                span,
                format!("`.await` expects a future, got {}", other.kind_name()),
            ),
        }
    }

    /// Pushes a frame for compiled code with its arguments on top of the stack: a closure's
    /// body, or a future's.
    fn push_code_frame(
        &mut self,
        closure: &HotClosure<B>,
        argc: usize,
        span: Span,
        boundary: bool,
        arg_locals: &[Option<u16>],
    ) -> EResult<()> {
        let c = &closure.inner;
        if c.proto.nparams as usize != argc {
            return self.fail(
                span,
                format!(
                    "closure expects {} argument(s), got {}",
                    c.proto.nparams, argc
                ),
            );
        }
        self.enter_call(span)?;
        let base = self.stack.len() - argc;
        let extra = self.adopt(base, argc);
        {
            let mut caps = c.captured.borrow_mut();
            for v in caps.iter_mut() {
                let val = match v.try_clone() {
                    Some(cl) => cl,
                    None => std::mem::replace(v, Slot::Moved),
                };
                self.stack.push(val);
            }
        }
        self.stack
            .resize_with(base + c.proto.nslots as usize, || Slot::Data(HotVal::Unit));
        // A parameter given a local of the caller (`f(&mut x)`) writes it back on return, and
        // is a place while the closure runs, typed `x: &mut T` or not. A parameter destructured
        // in its pattern cannot be one.
        let mut writeback = Vec::new();
        let mut given: Vec<u16> = c.given.to_vec();
        for i in 0..argc {
            let local = self.arg_local(arg_locals, i);
            let place = extra
                .as_ref()
                .is_some_and(|e| e.params.iter().any(|(s, _)| usize::from(*s) == i));
            if local.is_none() && !place {
                continue;
            }
            if c.proto
                .slot_names
                .get(i)
                .is_some_and(|n| n.starts_with("<arg"))
            {
                return self.fail(
                    span,
                    "a closure parameter given a `&mut` place cannot be destructured in a hot \
                     view: name it and use its fields (`|p| p.0 += 1`)",
                );
            }
            if let Some(l) = local {
                writeback.push((l, i as u16));
                given.push(i as u16);
            }
        }
        let extra = if given.is_empty() {
            extra
        } else {
            let mut e = extra.unwrap_or_default();
            e.given = given;
            Some(e)
        };
        self.frames.push(Frame {
            proto: c.proto.clone(),
            module: c.module.clone(),
            base,
            pc: 0,
            iter_base: self.iters.len(),
            writeback,
            boundary,
            counted: true,
            extra,
        });
        Ok(())
    }

    /// The end of a run: a run nested in one of its host calls that failed while the host went
    /// on fails the run, with its own diagnostic.
    fn settle(&self, res: EResult<RtVal<B>>) -> EResult<RtVal<B>> {
        match (res, self.nested_fail.take()) {
            (Err(Flow::Suspend(f)), None) => Err(Flow::Suspend(f)),
            (res, None) => res,
            (_, Some(d)) => Err(Flow::Err(*d)),
        }
    }

    /// Runs a closure to completion from native code (a builtin method or a backend callback).
    fn run_closure_nested(
        &mut self,
        closure: &HotClosure<B>,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<(RtVal<B>, Option<RtVal<B>>)> {
        if stack_position().abs_diff(self.stack_base) > STACK_BUDGET_BYTES {
            let max = self.limits.max_call_depth;
            return Err(self.limit(HotEvalError::CallDepthExceeded { span, max }));
        }
        let argc = args.len();
        let mark = self.stack.len();
        self.push_all(args);
        if let Err(e) = self.push_closure_frame(closure, argc, span, true, &[]) {
            self.stack.truncate(mark);
            return Err(e);
        }
        let v = match self.run() {
            Err(Flow::Suspend(_)) => {
                return self.fail(span, "`.await` cannot suspend inside a closure called here")
            }
            other => other?,
        };
        Ok((v, self.tracked.take()))
    }

    // ---- tasks ----

    /// The first step of a task: calls `entry` with the async context and awaits the future it
    /// returns, at the bottom of this run's frames.
    fn start_task(&mut self, entry: &HotClosure<B>, span: Span) -> EResult<RtVal<B>> {
        let (fut, _) = self.run_closure_nested(entry, vec![RtVal::Cx], span)?;
        if !coro::is_future(&fut) {
            return self.fail(
                span,
                format!(
                    "the spawned closure returned {}, not a future: spawn an async closure \
                     (`async move |cx| ..`)",
                    fut.kind_name()
                ),
            );
        }
        self.await_value(fut, span, true)?;
        self.run()
    }

    /// A later step of a task: the host future's output becomes the value of the `.await` the
    /// task is suspended at.
    fn resume_task(&mut self, input: Result<HotVal, String>, span: Span) -> EResult<RtVal<B>> {
        let Some(frame) = self.frames.last() else {
            // The spawned closure's future was itself the host future.
            return input
                .map(RtVal::Data)
                .map_err(|m| Flow::Err(self.mk_diag(span, m, None)));
        };
        let span = frame.proto.span_at(frame.pc - 1);
        match input {
            Ok(v) => self.push(RtVal::Data(v)),
            Err(m) => return self.fail(span, m),
        }
        self.run()
    }

    // ---- the interpreter loop ----

    fn run(&mut self) -> EResult<RtVal<B>> {
        'frames: loop {
            let fi = self.frames.len() - 1;
            let proto = self.frames[fi].proto.clone();
            let module = self.frames[fi].module.clone();
            // The outside filter cannot change while the engine runs (setting it takes the
            // engine mutably), so its generation is read once per frame.
            let outside_gen = module.outside.gen();
            let base = self.frames[fi].base;
            let mut pc = self.frames[fi].pc;
            let code = &proto.code[..];
            let mut ext: u32 = 0;
            loop {
                let w = code[pc];
                pc += 1;
                let a = a_of(w);
                let bx = (bx_of(w) | ext) as usize;
                let target = op::jump_target(w, ext);
                ext = 0;
                let Some(op) = Op::from_u8(op_of(w)) else {
                    return self.fail(proto.span_at(pc - 1), "invalid instruction");
                };
                match op {
                    Op::Nop => {}
                    Op::Ext => ext = (bx_of(w)) << 16,
                    Op::Const => self.push(RtVal::Data(proto.consts[bx].clone())),
                    Op::Unit => self.push(RtVal::Data(HotVal::Unit)),
                    Op::LoadLocal => {
                        let slot = &mut self.stack[base + bx];
                        let mut v = match slot {
                            Slot::Data(h @ (HotVal::Opt(Some(_)) | HotVal::Enum { .. })) => {
                                let v = Slot::Data(h.clone());
                                self.spend(0, proto.span_at(pc - 1))?;
                                v
                            }
                            Slot::Data(h) => Slot::Data(h.clone()),
                            Slot::Other(_) => match slot.try_clone() {
                                Some(v) => {
                                    self.spend(0, proto.span_at(pc - 1))?;
                                    v
                                }
                                None => std::mem::replace(slot, Slot::Moved),
                            },
                            Slot::Cell(_) => self.load_cell(&proto, base, bx, pc)?,
                            _ => match slot.try_clone() {
                                Some(v) => v,
                                None if matches!(slot, Slot::Moved) => {
                                    let name = proto.slot_names[bx].clone();
                                    return self.fail(
                                        proto.span_at(pc - 1),
                                        format!("use of moved value `{name}`"),
                                    );
                                }
                                None => std::mem::replace(slot, Slot::Moved),
                            },
                        };
                        if let Slot::Other(v) = &mut v {
                            taken(v, a);
                        }
                        self.stack.push(v);
                    }
                    Op::StoreLocal => {
                        let v = self.stack.pop().expect("operand on the stack");
                        self.stack[base + bx] = v;
                    }
                    Op::Pop => {
                        self.stack.pop();
                    }
                    Op::Squash => {
                        let top = self.stack.pop().expect("operand on the stack");
                        let len = self.stack.len();
                        self.stack.truncate(len - bx);
                        self.stack.push(top);
                    }
                    Op::Jump => pc = target,
                    Op::JumpIfFalse => {
                        let c = self.stack.pop().expect("operand on the stack");
                        let b = match c.as_bool() {
                            Some(b) => b,
                            None if a & 1 == 1 => false,
                            None => {
                                return self.fail(
                                    proto.span_at(pc - 1),
                                    format!("`if` expects bool, got {}", c.kind_name()),
                                )
                            }
                        };
                        if !b {
                            pc = target;
                        }
                    }
                    Op::ShortCircuit | Op::ExpectBool => {
                        let or = a & 1 == 1;
                        let sym = if or { "||" } else { "&&" };
                        let top = self.stack.last().expect("operand");
                        let Some(b) = top.as_bool() else {
                            let kind = top.kind_name();
                            return self.fail(
                                proto.span_at(pc - 1),
                                format!("`{sym}` expects bool, got {kind}"),
                            );
                        };
                        if op == Op::ExpectBool {
                            *self.stack.last_mut().unwrap() = Slot::Data(HotVal::Bool(b));
                        } else if b == or {
                            *self.stack.last_mut().unwrap() = Slot::Data(HotVal::Bool(b));
                            pc = target;
                        } else {
                            self.stack.pop();
                        }
                    }
                    Op::CheckFuel => {
                        self.spend(1, proto.span_at(pc - 1))?;
                    }
                    Op::Binary => {
                        let (l, r) = if bx == 1 {
                            let l = self.pop();
                            let r = self.pop();
                            (l, r)
                        } else {
                            let r = self.pop();
                            let l = self.pop();
                            (l, r)
                        };
                        let bop = BINOPS[a as usize];
                        if let (RtVal::Data(HotVal::Int(x)), RtVal::Data(HotVal::Int(y))) = (&l, &r)
                        {
                            if let Some(res) = rt::int_binop(bop, *x, *y) {
                                match res {
                                    Ok(v) => self.push(RtVal::Data(v)),
                                    Err(m) => return self.fail(proto.span_at(pc - 1), m),
                                }
                                continue;
                            }
                        }
                        let span = proto.span_at(pc - 1);
                        if let (Some(x), Some(y)) = (l.as_hot(), r.as_hot()) {
                            if let Some(v) = self.compare_parts(bop, x, y, span)? {
                                self.push(RtVal::Data(HotVal::Bool(v)));
                                continue;
                            }
                        }
                        if let (Some(HotVal::Str(x)), Some(HotVal::Str(y))) =
                            (l.as_hot(), r.as_hot())
                        {
                            // Concatenation and comparison read (and write) the bytes.
                            let n = x.len() as u128 + y.len() as u128;
                            if bop == crate::diag::BinOp::Add {
                                self.vm_check_str(n, span)?;
                                self.alloc(n as usize, span)?;
                            }
                            self.spend((n / deep::STR_BYTES_PER_OP as u128) as u64, span)?;
                        }
                        let v = rt::apply_binop(self.backend, bop, l, r, |item| {
                            module.outside.allows(item)
                        })
                        .map_err(|m| Flow::Err(self.mk_diag(span, m, None)))?;
                        self.push(v);
                    }
                    Op::Not | Op::Neg => {
                        let span = proto.span_at(pc - 1);
                        let v = self.pop();
                        let out = rt::apply_unary(op == Op::Neg, &v)
                            .map_err(|m| Flow::Err(self.mk_diag(span, m, None)))?;
                        self.push(out);
                    }
                    Op::ExpectInt => {
                        let ok = self
                            .stack
                            .last()
                            .is_some_and(|v| matches!(v, Slot::Data(h) if h.is_int()));
                        if !ok {
                            let msg = match a {
                                0 => "range start must be an integer",
                                1 => "range end must be an integer",
                                2 => "slice start must be an integer",
                                3 => "slice end must be an integer",
                                4 => "repeat count must be an integer",
                                _ => "index must be an integer",
                            };
                            return self.fail(proto.span_at(pc - 1), msg);
                        }
                    }
                    Op::Path => {
                        let span = proto.span_at(pc - 1);
                        match self.path_value(
                            &module,
                            &proto.paths[bx],
                            &proto.path_routes[bx],
                            span,
                        )? {
                            PathOut::Value(v) => self.push(v),
                            PathOut::Frame(m, p) => {
                                self.frames[fi].pc = pc;
                                self.push_fn_frame(m, p, 0, &[], span, false)?;
                                continue 'frames;
                            }
                        }
                    }
                    Op::Call => {
                        let span = proto.span_at(pc - 1);
                        let desc = &proto.calls[bx];
                        let argc = a as usize;
                        // A closure in a local or a function of this module: the arguments stay
                        // where they are and become the callee's first locals.
                        if desc.direct && self.host_lacks(desc, false, &module.outside) {
                            if let Some(slot) = desc.local {
                                if let Some(c) = closure_in(&self.stack[base + slot as usize]) {
                                    self.frames[fi].pc = pc;
                                    self.push_closure_frame(
                                        &c,
                                        argc,
                                        span,
                                        false,
                                        &desc.arg_locals,
                                    )?;
                                    continue 'frames;
                                }
                            }
                            let cached = desc.target.borrow().upgrade();
                            let target = match cached {
                                Some(p) => Some(p),
                                None => match module.scope.resolve_fn(&desc.path) {
                                    Some(Ok(ir)) => {
                                        let p = module.proto(ir).map_err(Flow::Err)?;
                                        *desc.target.borrow_mut() = Rc::downgrade(&p);
                                        Some(p)
                                    }
                                    Some(Err(why)) => {
                                        return Err(self.not_lowerable(&desc.path, why, span))
                                    }
                                    None => None,
                                },
                            };
                            if let Some(p) = target {
                                self.frames[fi].pc = pc;
                                self.push_fn_frame(
                                    module.clone(),
                                    p,
                                    argc,
                                    &desc.arg_locals,
                                    span,
                                    false,
                                )?;
                                continue 'frames;
                            }
                        }
                        self.wrap_args(&proto, base, argc);
                        // A core constructor the host table does not define: the backend reads
                        // the arguments where they stand.
                        if desc.core_ctor && self.host_lacks(desc, true, &module.outside) {
                            let gen = outside_gen;
                            if gen != 0 && desc.outside_ok.get() != gen {
                                if !module.outside.allows(OutsideItem::Function {
                                    path: &desc.path,
                                    host_table: false,
                                }) {
                                    return Err(self.unknown_backend_fn(span, &desc.path));
                                }
                                desc.outside_ok.set(gen);
                            }
                            let at = self.stack.len() - argc;
                            let Vm {
                                stack,
                                window,
                                cx,
                                backend,
                                fuel,
                                heap,
                                kind,
                                depth,
                                stack_base,
                                nested_fail,
                                ..
                            } = self;
                            let mut ctx = HostCtx::new(
                                Ctx {
                                    window: window.as_deref_mut(),
                                    cx: &mut **cx,
                                    backend: *backend,
                                },
                                fuel,
                                heap,
                                *kind,
                                *depth,
                                *stack_base,
                                nested_fail,
                            );
                            let id = desc.id.get::<B>(|| backend.fn_id(&desc.path));
                            let out = backend.fn_call(
                                &desc.path,
                                id,
                                &mut Args::slots(&mut stack[at..]),
                                &mut ctx,
                            );
                            drop(ctx);
                            self.stack.truncate(at);
                            match out {
                                Ok(Some(v)) => {
                                    self.nest_rt(&v, 0, false, span)?;
                                    self.push(v);
                                    continue;
                                }
                                Ok(None) => return Err(self.unknown_backend_fn(span, &desc.path)),
                                Err(m) => return self.fail(span, m),
                            }
                        }
                        let mut args = self.pop_n(argc);
                        if crate::compiler::codegen::builtin_path(&desc.path) {
                            args = self.unrange(args, span)?;
                        }
                        let args = match rt::eval_builtin_call(self, &desc.path, args, span)? {
                            Ok(v) => {
                                self.nest_rt(&v, 0, false, span)?;
                                self.push(v);
                                continue;
                            }
                            Err(args) => args,
                        };
                        match self.resolve_call(&module, base, desc, args, span)? {
                            CallOut::Value(v) => {
                                self.nest_rt(&v, 0, false, span)?;
                                self.push(v);
                            }
                            CallOut::Fn(m, p, args) => {
                                self.frames[fi].pc = pc;
                                let n = args.len();
                                self.push_all(args);
                                self.push_fn_frame(m, p, n, &desc.arg_locals, span, false)?;
                                continue 'frames;
                            }
                            CallOut::Closure(c, args) => {
                                self.frames[fi].pc = pc;
                                let n = args.len();
                                self.push_all(args);
                                self.push_closure_frame(&c, n, span, false, &desc.arg_locals)?;
                                continue 'frames;
                            }
                        }
                    }
                    Op::CallValue => {
                        let span = proto.span_at(pc - 1);
                        let callee = self.pop();
                        let RtVal::Closure(c) = callee else {
                            return self.fail(span, format!("cannot call {}", callee.kind_name()));
                        };
                        self.frames[fi].pc = pc;
                        let back = proto.value_calls.get(bx).map_or(&[][..], |b| &b[..]);
                        self.push_closure_frame(&c, a as usize, span, false, back)?;
                        continue 'frames;
                    }
                    Op::CallMethod => {
                        let span = proto.span_at(pc - 1);
                        let desc = &proto.methods[bx];
                        let argc = a as usize;
                        self.wrap_args(&proto, base, argc);
                        // An element method applied where the element stands on the stack: no
                        // copy of the element in or out (see `UiBackend::node_method_in_place`).
                        let recv_ix = self.stack.len() - argc - 1;
                        if desc.mut_local.is_none()
                            && desc.node_in_place
                            && matches!(self.stack[recv_ix], Slot::Node(_))
                        {
                            let gen = outside_gen;
                            if gen != 0 && desc.outside_ok.get() != gen {
                                if !module
                                    .outside
                                    .allows(OutsideItem::ElementMethod(&desc.name))
                                {
                                    let Slot::Node(node) = &self.stack[recv_ix] else {
                                        unreachable!("checked above")
                                    };
                                    return Err(self.refused_element_method(span, &desc.name, node));
                                }
                                desc.outside_ok.set(gen);
                            }
                            let Vm {
                                stack,
                                window,
                                cx,
                                backend,
                                fuel,
                                heap,
                                kind,
                                depth,
                                stack_base,
                                nested_fail,
                                ..
                            } = self;
                            let (recv, rest) = stack.split_at_mut(recv_ix + 1);
                            let Slot::Node(node) = &mut recv[recv_ix] else {
                                unreachable!("checked above")
                            };
                            let mut ctx = HostCtx::new(
                                Ctx {
                                    window: window.as_deref_mut(),
                                    cx: &mut **cx,
                                    backend: *backend,
                                },
                                fuel,
                                heap,
                                *kind,
                                *depth,
                                *stack_base,
                                nested_fail,
                            );
                            let id = desc.id.get::<B>(|| backend.method_id(&desc.name));
                            let out = backend.node_call(
                                node,
                                &desc.name,
                                id,
                                &mut Args::slots(rest),
                                &mut ctx,
                            );
                            drop(ctx);
                            match out {
                                Ok(NodeCall::Applied) => {
                                    self.stack.truncate(recv_ix + 1);
                                    self.in_place_hits += 1;
                                    continue;
                                }
                                Ok(NodeCall::Value(v)) => {
                                    self.stack.truncate(recv_ix);
                                    self.nest_rt(&v, 0, false, span)?;
                                    self.push(v);
                                    self.in_place_hits += 1;
                                    continue;
                                }
                                Ok(NodeCall::Declined) => {}
                                Err(msg) => {
                                    return Err(self.node_method_error(span, &desc.name, msg));
                                }
                            }
                        }
                        // A method declared in interpreted code for the receiver's type wins
                        // over a built-in method of the same name, as an inherent method does.
                        let recv_at = match desc.mut_local {
                            Some(slot) => base + slot as usize,
                            None => recv_ix,
                        };
                        // Why the declared method cannot run, for when there is no other.
                        let mut cannot = None;
                        if let Slot::Data(h) = &self.stack[recv_at] {
                            match self.declared_method(&module, h, &desc.name)? {
                                Declared::Builtin => {}
                                Declared::Method(m, p) => {
                                    let back = desc.mut_local.or(desc.recv_local);
                                    if back.is_none()
                                        && !desc.recv_temp
                                        && p.param_mut_ref.first() == Some(&true)
                                    {
                                        let ty = h.type_name_declared().unwrap_or_default();
                                        return self.fail(
                                            span,
                                            format!(
                                                "`{ty}::{}` takes `&mut self`: call it on a \
                                                 variable, field or list element, so the \
                                                 change is kept",
                                                desc.name
                                            ),
                                        );
                                    }
                                    let args = self.pop_n(argc);
                                    let recv = match desc.mut_local {
                                        Some(_) => match &self.stack[recv_at] {
                                            Slot::Data(h) => RtVal::Data(h.clone()),
                                            _ => unreachable!("checked above"),
                                        },
                                        None => self.pop(),
                                    };
                                    self.frames[fi].pc = pc;
                                    let n = args.len() + 1;
                                    self.push(recv);
                                    self.push_all(args);
                                    self.push_fn_frame(m, p, n, &desc.back, span, false)?;
                                    continue 'frames;
                                }
                                Declared::CannotRun(why) => {
                                    if rt::UNIVERSAL_METHODS.contains(&&*desc.name) {
                                        let ty = h.type_name_declared().unwrap_or_default();
                                        return self.fail(
                                            span,
                                            format!(
                                                "`{ty}::{}` cannot run here: {why}; the \
                                                 built-in `.{}()` is not called in its place",
                                                desc.name, desc.name
                                            ),
                                        );
                                    }
                                    let ty = h.type_name_declared().unwrap_or_default();
                                    cannot = Some(format!(
                                        "`{ty}::{}` cannot run here: {why}",
                                        desc.name
                                    ));
                                }
                            }
                        }
                        // `.clone()` of plain data on the stack (already a copy of its own): the
                        // value as it stands.
                        if argc == 0
                            && desc.mut_local.is_none()
                            && &*desc.name == "clone"
                            && matches!(self.stack.last(), Some(Slot::Data(h)) if !matches!(h, HotVal::Opt(_)))
                        {
                            continue;
                        }
                        let args = self.pop_n(argc);
                        if let Some(slot) = desc.mut_local {
                            if matches!(self.stack[base + slot as usize], Slot::Moved) {
                                let name = proto.slot_names[slot as usize].clone();
                                return self.fail(span, format!("use of moved value `{name}`"));
                            }
                            let v = self
                                .mut_method(base + slot as usize, &desc.name, args, span)
                                .map_err(|e| declared_instead(e, cannot))?;
                            self.nest_rt(&v, 0, false, span)?;
                            self.push(v);
                            continue;
                        }
                        let recv = self.pop();
                        if desc.option_edit
                            && matches!(&recv, RtVal::Data(HotVal::Opt(_)) | RtVal::Opt(_))
                        {
                            let v = self.option_edit(recv, desc, args, base, span)?;
                            self.push(v);
                            continue;
                        }
                        if let RtVal::Cx | RtVal::Window = &recv {
                            let window = matches!(recv, RtVal::Window);
                            if !self.context_allows(window, &desc.name) {
                                // Named as the guest wrote the receiver (`ui.label()`).
                                let who = desc
                                    .recv_local
                                    .and_then(|s| proto.slot_names.get(s as usize).cloned());
                                return Err(self.refused_context_method(
                                    span,
                                    window,
                                    who.as_deref(),
                                    &desc.name,
                                ));
                            }
                        }
                        let v = self.method_at(
                            recv,
                            &desc.name,
                            args,
                            desc.turbofish.as_deref(),
                            Some(&desc.outside_ok),
                            span,
                        );
                        let v = v.map_err(|e| declared_instead(e, cannot))?;
                        self.nest_rt(&v, 0, false, span)?;
                        self.push(v);
                    }
                    Op::GetField => {
                        // A field of plain data, read where the value stands.
                        if let Some(Slot::Data(h)) = self.stack.last() {
                            let fd = &proto.fields[bx];
                            if let Some(f) = data_field(
                                self.backend,
                                fd,
                                h,
                                &module.outside,
                                &mut self.field_hits,
                            ) {
                                *self.stack.last_mut().expect("checked above") = Slot::Data(f);
                                continue;
                            }
                        }
                        let span = proto.span_at(pc - 1);
                        let v = self.pop();
                        let mut out = self.get_field(&proto, bx, v, span)?;
                        taken(&mut out, a);
                        self.push(out);
                    }
                    Op::GetIndex => {
                        let span = proto.span_at(pc - 1);
                        let b = self.pop();
                        let ix = self.pop();
                        let mut out = self.get_index(b, ix, span)?;
                        taken(&mut out, a);
                        self.push(out);
                    }
                    Op::Slice => {
                        let span = proto.span_at(pc - 1);
                        let b = self.pop();
                        let to = if a & 2 != 0 {
                            Some(self.pop_int())
                        } else {
                            None
                        };
                        let from = if a & 1 != 0 {
                            Some(self.pop_int())
                        } else {
                            None
                        };
                        let out = self.slice(b, from, to, a & 4 != 0, span)?;
                        self.push(out);
                    }
                    Op::MakeTuple | Op::MakeList => {
                        let span = proto.span_at(pc - 1);
                        if op == Op::MakeList {
                            self.vm_check_len(bx as u128, span)?;
                        }
                        self.alloc(bx * 16 + 16, span)?;
                        let items = self.pop_n(bx);
                        let v = if op == Op::MakeTuple {
                            rt::pack_tuple(items)
                        } else {
                            rt::pack_list(items)
                        };
                        self.nest_rt(&v, 0, true, span)?;
                        self.push(v);
                    }
                    Op::MakeRepeat => {
                        let span = proto.span_at(pc - 1);
                        let n = self.pop_int().max(0);
                        let val = self.pop();
                        self.vm_check_len(n as u128, span)?;
                        self.alloc(n as usize * 16, span)?;
                        let inner = self.nest_rt(&val, 1, false, span)?;
                        let mut out = Vec::with_capacity(n as usize);
                        for _ in 0..n {
                            let Some(c) = own_copy(&val) else {
                                return self.fail(span, "cannot repeat non-cloneable value");
                            };
                            out.push(c);
                        }
                        let list = rt::pack_list(out);
                        match &list {
                            RtVal::Data(h) => nest::remember(h, inner + 1),
                            other => {
                                self.nest_rt(other, 0, true, span)?;
                            }
                        }
                        self.push(list);
                    }
                    Op::MakeStruct => {
                        let span = proto.span_at(pc - 1);
                        let v = self.make_struct(&module, &proto, bx, span)?;
                        self.nest_rt(&v, 0, true, span)?;
                        self.push(v);
                    }
                    Op::MakeRange => {
                        // A range is its bounds: what guest code iterates or collects is made
                        // from them there, and a host reads them.
                        let span = proto.span_at(pc - 1);
                        let end = self.pop();
                        let start = if a & 1 != 0 { Some(self.pop()) } else { None };
                        let v = self.range_value(start, end, a & 4 != 0, span)?;
                        self.push(RtVal::Data(v));
                    }
                    Op::Cast => {
                        let span = proto.span_at(pc - 1);
                        let v = self.pop();
                        let out = rt::cast_val(v, &proto.strs[bx])
                            .map_err(|m| Flow::Err(self.mk_diag(span, m, None)))?;
                        self.push(out);
                    }
                    Op::Format => {
                        let span = proto.span_at(pc - 1);
                        let v = self.format(&module, base, &proto.formats[bx], span)?;
                        self.push(v);
                    }
                    Op::Dbg => {
                        let span = proto.span_at(pc - 1);
                        let text = match self.stack.last() {
                            Some(Slot::Data(h)) => {
                                let h = h.clone();
                                let mut out = self.text_value();
                                let stopped = text::write_debug(&h, &mut out);
                                self.text_finish(out, stopped, span)?
                            }
                            Some(other) => format!("<{}>", other.kind_name()),
                            None => String::new(),
                        };
                        let file = self.cur_file();
                        let line = format!(
                            "[{}:{}:{}] = {text}\n",
                            file.file_name().and_then(|n| n.to_str()).unwrap_or("hot"),
                            span.line,
                            span.col
                        );
                        if let Err(msg) = write_out(&module, OutputStream::Stderr, &line) {
                            return self.fail(span, msg);
                        }
                    }
                    Op::Try => {
                        let span = proto.span_at(pc - 1);
                        let v = self.pop();
                        match try_value(v) {
                            Ok(Ok(inner)) => {
                                self.push(inner);
                                if a == 1 {
                                    self.push(RtVal::Data(HotVal::Bool(true)));
                                }
                            }
                            // `a == 1`: the code after puts places back, then returns.
                            Ok(Err(ret)) if a == 1 => {
                                self.push(ret);
                                self.push(RtVal::Data(HotVal::Bool(false)));
                            }
                            Ok(Err(ret)) => {
                                self.push(ret);
                                if let Some(v) = self.do_return()? {
                                    return Ok(v);
                                }
                                continue 'frames;
                            }
                            Err(kind) => {
                                return self.fail(
                                    span,
                                    format!("`?` expects Option or Result, got {kind}"),
                                )
                            }
                        }
                    }
                    Op::MakeClosure => {
                        let span = proto.span_at(pc - 1);
                        let child = proto.protos[bx].clone();
                        let mut caps = Vec::with_capacity(child.captures.len());
                        let mut given = Vec::new();
                        for (k, &s) in child.captures.iter().enumerate() {
                            let maybe = child.capture_maybe.get(k).copied().unwrap_or(false)
                                && self.frames[fi].extra.as_ref().is_some_and(|e| {
                                    e.given.contains(&s) || e.params.iter().any(|(p, _)| *p == s)
                                });
                            if maybe {
                                given.push(child.nparams + k as u16);
                            }
                            let slot = &mut self.stack[base + s as usize];
                            let shared = child.capture_shared.get(k).copied().unwrap_or(false);
                            let owned = child.capture_owned.get(k).copied().unwrap_or(false);
                            let cap = match slot {
                                // The closure and this frame share the local (a capture of a
                                // parameter that is a place this call too).
                                Slot::Cell(c) if shared || maybe => {
                                    caps.push(Slot::Cell(c.clone()));
                                    continue;
                                }
                                // A copy of it.
                                Slot::Cell(c) => Slot::read(c),
                                _ => match slot.try_clone() {
                                    Some(v) => v,
                                    None => std::mem::replace(slot, Slot::Moved),
                                },
                            };
                            // A `move` closure's copy of a closure has its own state.
                            let mut cap = cap;
                            if let (true, Slot::Other(v)) = (child.moves, &mut cap) {
                                taken(v, crate::compiler::codegen::Taken::Value as u8);
                            }
                            // A copy the closure changes: in a cell of the closure's own.
                            caps.push(if owned { Slot::new_cell(cap) } else { cap });
                        }
                        self.alloc(64 + caps.len() * 16, span)?;
                        let mut deepest = 0;
                        for cap in &caps {
                            let d = match cap {
                                Slot::Data(h) => self.nest_hot(h, 1, false, span)?,
                                Slot::Other(v) => self.nest_rt(v, 1, false, span)?,
                                // What a shared local holds can change: checked where it is
                                // stored.
                                Slot::Node(_) | Slot::Moved | Slot::Cell(_) => 0,
                            };
                            deepest = deepest.max(d);
                        }
                        let depth = deepest + 1;
                        self.push(RtVal::Closure(Rc::new(HotClosure {
                            inner: VmClosure {
                                proto: child,
                                module: module.clone(),
                                captured: RefCell::new(caps),
                                given: given.into_boxed_slice(),
                                awaited: Cell::new(false),
                                by_ref: false,
                                depth,
                            },
                        })));
                    }
                    Op::Match => {
                        let span = proto.span_at(pc - 1);
                        let v = self.pop();
                        let ok = self.bind_pat(span, &module, base, &proto.pats[bx], v)?;
                        self.push(RtVal::Data(HotVal::Bool(ok)));
                    }
                    Op::MatchProbe => {
                        let span = proto.span_at(pc - 1);
                        let pat = &proto.pats[bx];
                        let top = self.stack.last_mut().expect("scrutinee");
                        let ok = match top.try_clone() {
                            Some(probe) => {
                                self.bind_pat(span, &module, base, pat, probe.into_rt())?
                            }
                            None if pat_matches_ref(pat, top.rt_mut()) => {
                                let v = std::mem::replace(top, Slot::Moved).into_rt();
                                self.bind_pat(span, &module, base, pat, v)?
                            }
                            None => false,
                        };
                        self.push(RtVal::Data(HotVal::Bool(ok)));
                    }
                    Op::IterStart => {
                        let span = proto.span_at(pc - 1);
                        if a == 0 {
                            let v = self.pop();
                            if let Some((start, end, inclusive)) =
                                v.as_hot().and_then(HotVal::as_range)
                            {
                                let (Some(s), Some(e)) = (start.int_value(), end.int_value())
                                else {
                                    return self
                                        .fail(span, "`for` cannot step through a float range");
                                };
                                self.iters.push(Iter::Range(s, e + i128::from(inclusive)));
                                continue;
                            }
                            let Some(items) = rt::into_rt_vec(v) else {
                                return self.fail(span, "`for` expects a list or range");
                            };
                            self.iters.push(Iter::List(items.into_iter()));
                        } else {
                            let end = self.pop_i128() + i128::from(a == 2);
                            let start = self.pop_i128();
                            self.iters.push(Iter::Range(start, end));
                        }
                    }
                    Op::IterNext => {
                        let next = match self.iters.last_mut() {
                            Some(Iter::List(it)) => it.next(),
                            Some(Iter::Range(i, end)) => {
                                if *i < *end {
                                    let v = *i;
                                    *i += 1;
                                    Some(RtVal::Data(rt::int_val(v)))
                                } else {
                                    None
                                }
                            }
                            None => None,
                        };
                        match next {
                            Some(v) => {
                                self.spend(1, proto.span_at(pc - 1))?;
                                self.push(v);
                            }
                            None => pc = target,
                        }
                    }
                    Op::IterEnd => {
                        self.iters.pop();
                    }
                    Op::StoreField => {
                        let span = proto.span_at(pc - 1);
                        let fd = &proto.fields[bx];
                        let slot = fd.local.expect("field store names a local") as usize;
                        let v = self.pop();
                        let hv = v.into_hot().map_err(|o| {
                            Flow::Err(self.mk_diag(
                                span,
                                format!("field assignment expects data, got {}", o.kind_name()),
                                None,
                            ))
                        })?;
                        self.nest_hot(&hv, 1, false, span)?;
                        let stored = match &mut self.stack[base + slot] {
                            Slot::Data(t) => match t.field_mut(&fd.name) {
                                Some(f) => {
                                    *f = hv;
                                    true
                                }
                                None => false,
                            },
                            _ => false,
                        };
                        if !stored {
                            let var = proto.slot_names[slot].clone();
                            return self.fail(
                                span,
                                format!("cannot assign field `.{}` on `{var}`", fd.name),
                            );
                        }
                    }
                    Op::Return => {
                        if let Some(v) = self.do_return()? {
                            return Ok(v);
                        }
                        continue 'frames;
                    }
                    Op::StyleRun => {
                        let Some(Slot::Node(_)) = self.stack.last() else {
                            continue;
                        };
                        if !stats::style_fusion() {
                            continue;
                        }
                        let run = &proto.style_runs[bx];
                        let ty = AnyTypeId::of::<B>();
                        let gen = outside_gen;
                        if !matches!(&*run.folded.borrow(), Some((t, g, _)) if *t == ty && *g == gen)
                        {
                            let folded = self.fold_run(&proto, run, &module.outside);
                            *run.folded.borrow_mut() = Some((ty, gen, folded));
                        }
                        let folded = run.folded.borrow();
                        let Some((_, _, Some(f))) = &*folded else {
                            continue;
                        };
                        let Vm {
                            stack,
                            window,
                            cx,
                            backend,
                            fuel,
                            heap,
                            kind,
                            depth,
                            stack_base,
                            nested_fail,
                            ..
                        } = self;
                        let Some(Slot::Node(node)) = stack.last_mut() else {
                            unreachable!("checked above")
                        };
                        let mut ctx = HostCtx::new(
                            Ctx {
                                window: window.as_deref_mut(),
                                cx: &mut **cx,
                                backend: *backend,
                            },
                            fuel,
                            heap,
                            *kind,
                            *depth,
                            *stack_base,
                            nested_fail,
                        );
                        let out = backend.apply_style_batch(node, &f.batch, &mut ctx);
                        drop(ctx);
                        match out {
                            Ok(true) => {
                                self.fused += u64::from(f.calls);
                                self.batches += 1;
                                pc = f.end as usize;
                            }
                            Ok(false) => {}
                            Err(msg) => {
                                let name = f.batch.ops()[0].name().to_string();
                                drop(folded);
                                let span = proto.span_at(pc - 1);
                                return Err(self.node_method_error(span, &name, msg));
                            }
                        }
                    }
                    Op::Fail => {
                        let msg = proto.strs[bx].to_string();
                        return self.fail(proto.span_at(pc - 1), msg);
                    }
                    Op::Await => {
                        let span = proto.span_at(pc - 1);
                        let v = self.pop();
                        self.frames[fi].pc = pc;
                        self.await_value(v, span, false)?;
                        continue 'frames;
                    }
                    Op::TakePlace => {
                        let span = proto.span_at(pc - 1);
                        let pd = &proto.places[bx];
                        if a == 1 {
                            // A reference passed to a call: the place read as any read is, kept
                            // in `orig` to tell afterwards whether the callee changed it.
                            let mut v = self.read_place(&proto, base, pd, span)?;
                            taken(&mut v, crate::compiler::codegen::Taken::Ref as u8);
                            let kept = match v.try_clone() {
                                Some(c) => Slot::from_rt(c),
                                None => Slot::Moved,
                            };
                            self.stack[base + pd.orig as usize] = kept;
                            self.stack[base + pd.held as usize] = Slot::from_rt(v);
                            continue;
                        }
                        let v = match self
                            .with_place(&proto, base, pd, |at| std::mem::replace(at, HotVal::Unit))
                        {
                            Ok(v) => v,
                            Err(msg) => return self.fail(span, msg),
                        };
                        self.stack[base + pd.held as usize] = Slot::Data(v);
                    }
                    Op::StoreCell | Op::MakeCell | Op::CellOut | Op::CellIn => {
                        self.cell_op(op, base + bx)
                    }
                    Op::MutWrap => self.arg_places = ArgPlaces::Wrap(bx as u32),
                    Op::IsBuiltin => {
                        let (slot, path) = &proto.probes[bx];
                        let is = is_builtin_at(&self.stack[base + *slot as usize], path);
                        self.push(RtVal::Data(HotVal::Bool(is)));
                    }
                    Op::NoteBuiltin => {
                        let is = self.stack.last().is_some_and(|v| is_builtin_at(v, &[]));
                        self.stack[base + bx] = Slot::Data(HotVal::Bool(is));
                    }
                    Op::CheckUsize => {
                        let below = matches!(
                            self.stack.last(),
                            Some(Slot::Data(HotVal::Int(n))) if *n < 0
                        );
                        if below && self.stack[base + bx].as_bool() == Some(true) {
                            return self.fail(
                                proto.span_at(pc - 1),
                                "this subtraction from a length goes below zero: Rust panics here \
                                 (`usize` underflow); use `.saturating_sub(..)` or check \
                                 `.is_empty()` first",
                            );
                        }
                    }
                    Op::CheckPlace => {
                        let pd = &proto.places[bx];
                        let at = |slot: u16| match &self.stack[base + slot as usize] {
                            Slot::Data(h) => h.int_value(),
                            _ => None,
                        };
                        let missing = missing_at(&self.stack[base + pd.root as usize], pd, at);
                        if let Some(m) = missing {
                            return self.fail(proto.span_at(pc - 1), m);
                        }
                    }
                    Op::FailIfPlace => {
                        let s = bx as u16;
                        let given = self.frames[fi].extra.as_ref().is_some_and(|e| {
                            e.given.contains(&s) || e.params.iter().any(|(p, _)| *p == s)
                        });
                        if !given {
                            pc += 1;
                        }
                    }
                    Op::Flush => {
                        self.arg_places = ArgPlaces::None;
                        if self.frames[fi].extra.is_some() {
                            self.flush(proto.span_at(pc - 1))?;
                        }
                    }
                    Op::PutPlace => {
                        let pd = &proto.places[bx];
                        let held = std::mem::replace(
                            &mut self.stack[base + pd.held as usize],
                            Slot::Moved,
                        );
                        let orig = if a == 1 {
                            std::mem::replace(&mut self.stack[base + pd.orig as usize], Slot::Moved)
                        } else {
                            Slot::Moved
                        };
                        let v = match held {
                            Slot::Data(h) => h,
                            // A reference to a value that is not data (an element) was passed
                            // as before: a callee cannot write one back into data.
                            _ if a == 1 => continue,
                            other => match other.into_rt().into_hot() {
                                Ok(h) => h,
                                Err(o) => {
                                    return self.fail(
                                        proto.span_at(pc - 1),
                                        format!(
                                            "cannot keep {} in `{}`: a field or list element \
                                             holds data only",
                                            o.kind_name(),
                                            pd.text
                                        ),
                                    )
                                }
                            },
                        };
                        // After a call that took a copy (`a` = 1), a place the callee did not
                        // change is left as it is.
                        if a == 1 && matches!(&orig, Slot::Data(o) if o.same_as(&v)) {
                            continue;
                        }
                        let span = proto.span_at(pc - 1);
                        self.nest_hot(&v, pd.steps.len() as u32, false, span)?;
                        if let Err(msg) = self.with_place(&proto, base, pd, |at| *at = v) {
                            return self.fail(proto.span_at(pc - 1), msg);
                        }
                    }
                }
            }
        }
    }

    /// The value at place `pd` of the frame at `base`, or why there is none; `ixs` gets the
    /// list indexes on the way down.
    fn place_ref<'s>(
        &'s self,
        proto: &Proto,
        base: usize,
        pd: &PlaceDesc,
        ixs: &mut Vec<usize>,
    ) -> Result<&'s HotVal, String> {
        let name = &proto.slot_names[pd.root as usize];
        let mut cur = match &self.stack[base + pd.root as usize] {
            Slot::Data(h) => h,
            Slot::Moved => return Err(format!("use of moved value `{name}`")),
            Slot::Node(_) => {
                return Err(format!(
                    "cannot change `{}` in place: `{name}` holds an element",
                    pd.text
                ))
            }
            Slot::Other(_) | Slot::Cell(_) => {
                return Err(format!(
                    "cannot change `{}` in place: `{name}` holds a value that is not data",
                    pd.text
                ))
            }
        };
        for step in pd.steps.iter() {
            cur = match step {
                PlaceStep::Field(member, _) => match cur.field(member) {
                    Some(f) => f,
                    None => {
                        return Err(match cur {
                            HotVal::Struct(s) => {
                                format!("unknown field `.{member}` on `{}`", s.name)
                            }
                            h => format!("unknown field `.{member}` on {}", h.type_name()),
                        })
                    }
                },
                PlaceStep::Index(slot) => {
                    let raw = match &self.stack[base + *slot as usize] {
                        Slot::Data(h) => h.int_value(),
                        _ => None,
                    };
                    let Some(raw) = raw else {
                        return Err("a list index must be an integer".to_string());
                    };
                    let HotVal::List(items) = cur else {
                        return Err(format!("cannot index into {}", cur.type_name()));
                    };
                    match usize::try_from(raw) {
                        Ok(i) if i < items.len() => {
                            ixs.push(i);
                            &items[i]
                        }
                        _ => {
                            return Err(format!("index {raw} out of bounds (len {})", items.len()))
                        }
                    }
                }
            };
        }
        Ok(cur)
    }

    /// The value at place `pd` of the frame at `base`, read as `o.lines[i].tags` reads it.
    fn read_place(
        &mut self,
        proto: &Proto,
        base: usize,
        pd: &PlaceDesc,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let mut v = match self.stack[base + pd.root as usize].try_clone() {
            Some(v) => v.into_rt(),
            None => {
                let name = proto.slot_names[pd.root as usize].clone();
                return self.fail(span, format!("use of moved value `{name}`"));
            }
        };
        for step in pd.steps.iter() {
            v = match step {
                PlaceStep::Field(_, fd) => self.get_field(proto, *fd as usize, v, span)?,
                PlaceStep::Index(slot) => {
                    let ix = match &self.stack[base + *slot as usize] {
                        Slot::Data(h) => RtVal::Data(h.clone()),
                        _ => RtVal::Data(HotVal::Unit),
                    };
                    self.get_index(v, ix, span)?
                }
            };
        }
        Ok(v)
    }

    /// Runs `f` on the value at place `pd` of the frame at `base`, or says why there is none.
    fn with_place<T>(
        &mut self,
        proto: &Proto,
        base: usize,
        pd: &PlaceDesc,
        f: impl FnOnce(&mut HotVal) -> T,
    ) -> Result<T, String> {
        let mut ixs = Vec::new();
        self.place_ref(proto, base, pd, &mut ixs)?;
        // The way down exists: follow it again for writing.
        let Slot::Data(root) = &mut self.stack[base + pd.root as usize] else {
            unreachable!("checked by place_ref")
        };
        let mut cur = root;
        let mut ixs = ixs.into_iter();
        for step in pd.steps.iter() {
            cur = match step {
                PlaceStep::Field(member, _) => cur.field_mut(member).expect("checked by place_ref"),
                PlaceStep::Index(_) => {
                    let HotVal::List(items) = cur else {
                        unreachable!("checked by place_ref")
                    };
                    let i = ixs.next().expect("checked by place_ref");
                    &mut nest::list_mut(items)[i]
                }
            };
        }
        Ok(f(cur))
    }

    /// Returns from the top frame with the value on top of the stack. `Some` when the frame
    /// ended the current run.
    fn do_return(&mut self) -> EResult<Option<RtVal<B>>> {
        if self.frames.last().is_some_and(|f| f.extra.is_some()) {
            self.return_places()?;
        }
        let v = self.pop();
        let frame = self.frames.pop().expect("frame");
        if frame.counted {
            self.depth = self.depth.saturating_sub(1);
        }
        if frame.boundary {
            self.tracked = frame
                .proto
                .first_param_slot
                .map(|s| self.stack[frame.base + s as usize].take_value().into_rt());
        }
        if !frame.writeback.is_empty() {
            if let Some(caller) = self.frames.last() {
                let cbase = caller.base;
                for (c, s) in &frame.writeback {
                    let val = self.stack[frame.base + *s as usize].take_value();
                    // The reference to a closure the parameter was given.
                    if matches!(&val, Slot::Other(v)
                        if matches!(&**v, RtVal::Closure(c) if c.inner.by_ref))
                    {
                        continue;
                    }
                    self.stack[cbase + *c as usize].store_value(val);
                }
            }
        }
        self.stack.truncate(frame.base);
        self.iters.truncate(frame.iter_base);
        if frame.boundary {
            return Ok(Some(v));
        }
        self.push(v);
        Ok(None)
    }

    /// Before the top frame returns: what host calls wrote through the places it handed over
    /// goes to those places, and each parameter that is a place gets its final value.
    #[cold]
    #[inline(never)]
    fn return_places(&mut self) -> EResult<()> {
        let fi = self.frames.len() - 1;
        let span = {
            let f = &self.frames[fi];
            f.proto.span_at(f.pc.saturating_sub(1))
        };
        self.flush(span)?;
        let base = self.frames[fi].base;
        let Some(extra) = self.frames[fi].extra.as_mut() else {
            return Ok(());
        };
        let held = std::mem::take(&mut extra.pending);
        if !held.is_empty() {
            self.outlive_frame(fi, held);
        }
        let Some(extra) = self.frames[fi].extra.as_mut() else {
            return Ok(());
        };
        for (slot, place) in std::mem::take(&mut extra.params) {
            let v = match &self.stack[base + slot as usize] {
                Slot::Cell(c) => c.borrow().try_clone(),
                other => other.try_clone().map(Slot::into_rt),
            };
            if let Some(Ok(h)) = v.map(RtVal::into_hot) {
                place.set(h);
            }
        }
        Ok(())
    }

    /// Places frame `fi` handed out that a host still holds as the frame returns (a widget built
    /// in a helper, `Knob::new(&mut s.v)`, added by the caller): a later write goes where the
    /// place is still there. Below a `&mut` parameter the caller passed a local for, the place
    /// moves to the caller's frame, on that local; below a parameter passed as a place, or a
    /// variable shared with a closure (a cell), a write goes to that place or cell when the host
    /// makes it. Below a local of the frame alone, the place is gone with it (in Rust it could
    /// not outlive the frame), and a write goes nowhere.
    #[cold]
    fn outlive_frame(&mut self, fi: usize, held: Vec<Pending>) {
        let base = self.frames[fi].base;
        for p in held {
            if let Some(&(c, _)) = self.frames[fi].writeback.iter().find(|(_, s)| *s == p.root) {
                if fi > 0 {
                    // The caller passed a place below one of its locals (`knob(&mut s.v)`)
                    // through a slot that holds it for the call: the place is that one.
                    let caller = &self.frames[fi - 1];
                    let proto = caller.proto.clone();
                    let moved = match proto.places.iter().find(|pd| pd.held == c) {
                        Some(pd) => Pending {
                            root: pd.root,
                            steps: self.place_steps(pd, caller.base, p.steps.into_vec()),
                            place: p.place,
                        },
                        None => Pending { root: c, ..p },
                    };
                    self.frames[fi - 1]
                        .extra
                        .get_or_insert_with(Box::default)
                        .pending
                        .push(moved);
                }
                continue;
            }
            let param = self.frames[fi].extra.as_ref().and_then(|e| {
                e.params
                    .iter()
                    .find(|(s, _)| *s == p.root)
                    .map(|(_, place)| place.clone())
            });
            let steps: Rc<[Step]> = Rc::from(p.steps);
            if let Some(outer) = param {
                p.place.forward(Box::new(move |v: &HotVal| {
                    let mut at: Slot<B> = Slot::Data(outer.get());
                    if write_local(&mut at, &steps, v.clone()).is_ok() {
                        if let Ok(h) = at.into_rt().into_hot() {
                            outer.set(h);
                        }
                    }
                }));
                continue;
            }
            if let Slot::Cell(c) = &self.stack[base + p.root as usize] {
                let c = c.clone();
                p.place.forward(Box::new(move |v: &HotVal| {
                    // A cell the run is changing right now is left as it is.
                    if c.try_borrow_mut().is_ok() {
                        let _ = write_local(&mut Slot::<B>::Cell(c.clone()), &steps, v.clone());
                    }
                }));
            }
        }
    }

    /// [`Op::Flush`]: what host calls wrote through the places the top frame handed over goes to
    /// those places; a place no host holds any more is forgotten.
    #[inline(never)]
    fn flush(&mut self, span: Span) -> EResult<()> {
        let fi = self.frames.len() - 1;
        let base = self.frames[fi].base;
        let mut pending = match self.frames[fi].extra.as_mut() {
            Some(e) if !e.pending.is_empty() => std::mem::take(&mut e.pending),
            _ => return Ok(()),
        };
        let mut failed = None;
        for p in &pending {
            if let Some(v) = p.place.take_written() {
                if failed.is_some() {
                    continue;
                }
                if let Err(e) = self.nest_hot(&v, p.steps.len() as u32, false, span) {
                    failed = Some(e);
                    continue;
                }
                if let Err(msg) = write_local(&mut self.stack[base + p.root as usize], &p.steps, v)
                {
                    failed = Some(Flow::Err(self.mk_diag(span, msg, None)));
                }
            }
        }
        pending.retain(|p| !p.place.is_unique());
        if let Some(e) = self.frames[fi].extra.as_mut() {
            e.pending = pending;
        }
        match failed {
            Some(e) => Err(e),
            None => Ok(()),
        }
    }

    /// [`Op::LoadLocal`] of local `bx`, kept in a cell.
    #[inline(never)]
    fn load_cell(&mut self, proto: &Proto, base: usize, bx: usize, pc: usize) -> EResult<Slot<B>> {
        let Slot::Cell(c) = &self.stack[base + bx] else {
            unreachable!("checked by the caller")
        };
        let v = Slot::read(c);
        if matches!(v, Slot::Moved) {
            let name = proto.slot_names[bx].clone();
            return self.fail(
                proto.span_at(pc - 1),
                format!("use of moved value `{name}`"),
            );
        }
        self.spend(0, proto.span_at(pc - 1))?;
        Ok(v)
    }

    /// The instructions on locals kept in cells, on the local at `at`: [`Op::StoreCell`],
    /// [`Op::MakeCell`], [`Op::CellOut`] and [`Op::CellIn`].
    #[inline(never)]
    fn cell_op(&mut self, op: Op, at: usize) {
        match op {
            Op::StoreCell => {
                let v = self.stack.pop().expect("operand on the stack");
                self.stack[at].store_value(v);
            }
            Op::MakeCell => {
                let slot = &mut self.stack[at];
                let v = slot.take_value();
                *slot = Slot::new_cell(v);
            }
            Op::CellOut => {
                let cell = match &mut self.stack[at] {
                    Slot::Cell(c) => {
                        let c = c.clone();
                        let v = std::mem::replace(&mut *c.borrow_mut(), RtVal::Moved);
                        self.stack[at] = Slot::from_rt(v);
                        Some(c)
                    }
                    _ => None,
                };
                self.cell_stash.push((at, cell));
            }
            Op::CellIn => {
                if let Some((at, Some(c))) = self.cell_stash.pop() {
                    let v = std::mem::replace(&mut self.stack[at], Slot::Moved);
                    *c.borrow_mut() = v.into_rt();
                    self.stack[at] = Slot::Cell(c);
                }
            }
            _ => unreachable!("not an instruction on a cell"),
        }
    }

    /// [`Op::MutWrap`]: the arguments of argument set `set` among the `argc` on top of the
    /// stack are handed over as places, each remembered by the frame until no host holds it.
    #[inline(never)]
    fn mut_wrap(&mut self, proto: &Proto, base: usize, argc: usize, set: usize) {
        let at = self.stack.len() - argc;
        for m in proto.mut_args[set].iter() {
            let Some(slot) = self.stack.get_mut(at + m.at as usize) else {
                continue;
            };
            // A reference to something that is not data (an element) is passed as it is.
            let Slot::Data(_) = slot else {
                continue;
            };
            if let MutTo::IfPlace(p) = m.to {
                let fi = self.frames.len() - 1;
                let given = self.frames[fi]
                    .extra
                    .as_ref()
                    .is_some_and(|e| e.params.iter().any(|(s, _)| *s == p) || e.given.contains(&p));
                if !given {
                    continue;
                }
            }
            let Some(slot) = self.stack.get_mut(at + m.at as usize) else {
                continue;
            };
            let Slot::Data(v) = slot else {
                continue;
            };
            let place = HotPlace::new(std::mem::replace(v, HotVal::Unit));
            *slot = Slot::Other(Box::new(RtVal::MutRef(place.clone())));
            let (root, steps) = match &m.to {
                MutTo::Local(s) | MutTo::IfPlace(s) => (*s, Box::default()),
                MutTo::Place(ix) => {
                    let pd = &proto.places[*ix as usize];
                    (pd.root, self.place_steps(pd, base, Vec::new()))
                }
                MutTo::Temp => continue,
            };
            let fi = self.frames.len() - 1;
            self.frames[fi]
                .extra
                .get_or_insert_with(Box::default)
                .pending
                .push(Pending { place, root, steps });
        }
        self.arg_places = ArgPlaces::Adopt;
    }

    /// The steps of place `pd` of the frame at `base` as they are now (its indexes read from
    /// their slots), then `then`.
    fn place_steps(&self, pd: &PlaceDesc, base: usize, then: Vec<Step>) -> Box<[Step]> {
        let mut steps = Vec::with_capacity(pd.steps.len() + then.len());
        let own = pd.steps.len();
        for step in pd.steps.iter() {
            steps.push(match step {
                PlaceStep::Field(name, _) => Step::Field(name.clone()),
                PlaceStep::Index(s) => {
                    let ix = match &self.stack[base + *s as usize] {
                        Slot::Data(h) => h.int_value(),
                        _ => None,
                    };
                    Step::Index(
                        ix.and_then(|i| usize::try_from(i).ok())
                            .unwrap_or(usize::MAX),
                        usize::MAX,
                    )
                }
            });
        }
        if let Some(slot) = self.stack.get(base + pd.root as usize) {
            note_lens(slot, &mut steps[..own]);
        }
        steps.extend(then);
        steps.into_boxed_slice()
    }

    #[inline]
    fn pop(&mut self) -> RtVal<B> {
        self.stack.pop().expect("operand on the stack").into_rt()
    }

    #[inline]
    fn push(&mut self, v: RtVal<B>) {
        self.stack.push(Slot::from_rt(v));
    }

    /// The top `n` values, in order.
    fn pop_n(&mut self, n: usize) -> Vec<RtVal<B>> {
        let at = self.stack.len() - n;
        self.stack.drain(at..).map(Slot::into_rt).collect()
    }

    fn push_all(&mut self, vals: Vec<RtVal<B>>) {
        self.stack.extend(vals.into_iter().map(Slot::from_rt));
    }

    /// The integer on top of the stack (an `ExpectInt` checked it), saturated to `i64` (a
    /// slice bound or a repeat count above `i64::MAX` is out of range anyway).
    fn pop_int(&mut self) -> i64 {
        self.pop()
            .as_hot()
            .and_then(rt::saturating_int)
            .unwrap_or_default()
    }

    /// The integer on top of the stack (an `ExpectInt` checked it), at its full value.
    /// A range value ([`HotVal::range`]): what a range with a float bound, or a range a host may
    /// read, evaluates to.
    #[cold]
    #[inline(never)]
    fn range_value(
        &mut self,
        start: Option<RtVal<B>>,
        end: RtVal<B>,
        inclusive: bool,
        span: Span,
    ) -> EResult<HotVal> {
        let num = |v: &RtVal<B>| {
            v.as_hot()
                .filter(|h| h.int_value().is_some() || matches!(h, HotVal::Float(_)))
                .cloned()
        };
        let Some(end_v) = num(&end) else {
            return self.fail(span, "range end must be a number");
        };
        let start_v = match &start {
            Some(s) => match num(s) {
                Some(v) => v,
                None => return self.fail(span, "range start must be a number"),
            },
            None if matches!(end_v, HotVal::Float(_)) => {
                return self.fail(span, "a float range needs a start (`0.0..x`)")
            }
            None => HotVal::Int(0),
        };
        if matches!(start_v, HotVal::Float(_)) != matches!(end_v, HotVal::Float(_)) {
            return self.fail(
                span,
                "range bounds must be the same type: both integers or both floats",
            );
        }
        self.alloc(64, span)?;
        Ok(HotVal::range(start_v, end_v, inclusive))
    }

    fn pop_i128(&mut self) -> i128 {
        self.pop()
            .as_hot()
            .and_then(HotVal::int_value)
            .unwrap_or_default()
    }

    // ---- paths and calls ----

    /// The const `segs` names in `module` itself, as a local path (`NAME`, `self::NAME`,
    /// `Type::NAME`).
    fn scope_const(
        &mut self,
        module: &Rc<VmModule>,
        segs: &[String],
        span: Span,
    ) -> EResult<Option<PathOut<B>>> {
        let Some((key, item)) = module.scope.resolve_const_local(segs) else {
            return Ok(None);
        };
        self.const_item(module, key, item, span)
    }

    /// The const a longer path names in `module`, read without the leading segments
    /// (`a::Type::NAME` as `Type::NAME`), as earlier versions did: what a path that name
    /// resolution does not reach falls back to.
    fn scope_const_by_suffix(
        &mut self,
        module: &Rc<VmModule>,
        segs: &[String],
        span: Span,
    ) -> EResult<Option<PathOut<B>>> {
        let Some((key, item)) = module.scope.resolve_const(segs) else {
            return Ok(None);
        };
        self.const_item(module, key, item, span)
    }

    /// The const `segs` names: one of `module` itself, or one of another module that name
    /// resolution reaches (`use theme::GAP;`, `crate::theme::GAP`, `Order::LIMIT` of an
    /// imported `Order`). `Err` when the path goes into the engine and does not resolve.
    fn linked_const(
        &mut self,
        module: &Rc<VmModule>,
        segs: &[String],
        span: Span,
    ) -> EResult<ConstOut<B>> {
        if let Some(out) = self.scope_const(module, segs, span)? {
            return Ok(ConstOut::Found(out));
        }
        Ok(match link::value(module, segs) {
            link::ValueLink::Const(owner, path) => match self.scope_const(&owner, &path, span)? {
                Some(out) => ConstOut::Found(out),
                None => ConstOut::Failed(format!("no const `{}`", segs.join("::"))),
            },
            link::ValueLink::Value(v) => ConstOut::Found(PathOut::Value(RtVal::Data(v))),
            link::ValueLink::Failed(why) => ConstOut::Failed(why),
            link::ValueLink::Unknown(out) => ConstOut::Unknown(out),
        })
    }

    fn const_item(
        &mut self,
        module: &Rc<VmModule>,
        key: String,
        item: &ScopeConst,
        span: Span,
    ) -> EResult<Option<PathOut<B>>> {
        match item {
            ScopeConst::Ready(ExprIr {
                kind: ExprKind::Lit(lit),
                ..
            }) => Ok(Some(PathOut::Value(RtVal::Data(lit_value(lit))))),
            ScopeConst::Ready(expr) => {
                let p = module.const_proto(&key, expr).map_err(Flow::Err)?;
                Ok(Some(PathOut::Frame(module.clone(), p)))
            }
            ScopeConst::NotLowerable(n) => self.fail(
                span,
                format!(
                    "`const {key}` cannot be used in a hot view: {} (line {}, column {})",
                    n.reason, n.span.line, n.span.col
                ),
            ),
        }
    }

    fn path_value(
        &mut self,
        module: &Rc<VmModule>,
        segs: &[String],
        routes: &crate::compiler::RouteCache,
        span: Span,
    ) -> EResult<PathOut<B>> {
        let key = self.route_key(module);
        if let Some(route) = key.and_then(|k| routes.get(k)) {
            match route.downcast_ref::<ValueRoute>() {
                Some(ValueRoute::Value(v)) => return Ok(PathOut::Value(RtVal::Data(v.clone()))),
                Some(ValueRoute::Backend(path)) => {
                    if let Some(v) = self.backend.path_value(path) {
                        return Ok(PathOut::Value(v));
                    }
                }
                None => {}
            }
        }
        let (out, route) = self.path_value_slow(module, segs, span)?;
        if let (Some(k), Some(route)) = (key, route) {
            routes.set(k, Rc::new(route));
        }
        Ok(out)
    }

    /// What a link epoch, host table, outside filter and backend type keep the host's answer
    /// for (see [`crate::compiler::RouteCache`]); `None` for a watched file, whose names the
    /// registry resolves.
    #[inline]
    fn route_key(&self, module: &VmModule) -> Option<crate::compiler::RouteKey> {
        let shared = module.engine();
        #[cfg(feature = "dev")]
        if shared.as_ref().is_some_and(|s| s.is_registry()) {
            return None;
        }
        Some((
            shared.map_or(0, |s| s.link_epoch.get()) + 1,
            self.backend.host().stamp(),
            module.outside.gen(),
            std::any::TypeId::of::<B>(),
        ))
    }

    /// [`Vm::path_value`], and how the host answered it when nothing in the engine did.
    fn path_value_slow(
        &mut self,
        module: &Rc<VmModule>,
        segs: &[String],
        span: Span,
    ) -> EResult<(PathOut<B>, Option<ValueRoute>)> {
        if (segs.len() == 1 && segs[0] == "None")
            || (segs.len() == 2 && segs[0] == "Option" && segs[1] == "None")
        {
            return Ok((PathOut::Value(RtVal::Data(HotVal::none())), None));
        }
        if let Some(out) = self.scope_const(module, segs, span)? {
            return Ok((out, None));
        }
        if let Some(v) = edit::ordering_const(segs) {
            return Ok((PathOut::Value(RtVal::Data(v)), None));
        }
        if let Some(v) = prim_const(module, segs) {
            return match v {
                Ok(v) => Ok((PathOut::Value(RtVal::Data(v)), None)),
                Err(m) => self.fail(span, m),
            };
        }
        // As for calls: what the engine names first, then the host, for a path nothing in the
        // engine names, at a registered path that agrees with it (see `HostTable::register_fn`).
        let (outside, failed) = match self.linked_const(module, segs, span)? {
            ConstOut::Found(out) => return Ok((out, None)),
            ConstOut::Failed(why) => (None, Some(why)),
            ConstOut::Unknown(out) => (Some(out), None),
        };
        let allow = module.outside.host_consts();
        let vis = visible(&allow);
        if let Some(v) = self.backend.host().exact_const(segs, vis) {
            return Ok((
                PathOut::Value(RtVal::Data(v.clone())),
                Some(ValueRoute::Value(v)),
            ));
        }
        if let Some(why) = failed {
            return self.fail(span, format!("cannot resolve `{}`: {why}", segs.join("::")));
        }
        let outside = outside.unwrap_or_else(|| link::Outside::written(segs));
        let import = outside.import.clone();
        let near = match self
            .backend
            .host()
            .lookup_const(&outside.path, import.is_none(), vis)
        {
            HostLookup::Found(v) => {
                return Ok((
                    PathOut::Value(RtVal::Data(v.clone())),
                    Some(ValueRoute::Value(v)),
                ))
            }
            HostLookup::Ambiguous(paths) => {
                return self.fail(span, ambiguous_host("const", &outside.path, &paths))
            }
            HostLookup::Missing(near) => near,
        };
        #[cfg(feature = "dev")]
        if let Some(path) = self.reexported(module, segs, &outside) {
            match self.backend.host().lookup_const(&path, false, vis) {
                HostLookup::Found(v) => return Ok((PathOut::Value(RtVal::Data(v)), None)),
                HostLookup::Ambiguous(paths) => {
                    return self.fail(span, ambiguous_host("const", &path, &paths))
                }
                HostLookup::Missing(_) => {}
            }
        }
        if import.is_none() && Self::backend_value_allowed(&module.outside, segs) {
            if let Some(v) = self.backend.path_value(segs) {
                return Ok((PathOut::Value(v), Some(ValueRoute::Backend(Rc::from(segs)))));
            }
        }
        // An imported name: the backend's own paths, at the path it stands for, then without its
        // leading segments, down to as many as were written.
        if import.is_some() {
            for cand in backend_candidates(module, &outside.path, segs.len()) {
                if Self::backend_value_allowed(&module.outside, cand) {
                    if let Some(v) = self.backend.path_value(cand) {
                        return Ok((PathOut::Value(v), Some(ValueRoute::Backend(Rc::from(cand)))));
                    }
                }
            }
        }
        if let Some(out) = self.scope_const_by_suffix(module, segs, span)? {
            return Ok((out, None));
        }
        let upper = |s: &str| s.chars().next().is_some_and(|c| c.is_ascii_uppercase());
        // A capitalized name read as a unit variant of a type the engine does not know, unless
        // a `use` says where it comes from.
        if import.is_none() {
            let ty = match segs {
                [.., ty, v] if upper(v) => Some(ty.as_str()),
                [v] if upper(v) => Some(""),
                _ => None,
            };
            if let Some(ty) = ty {
                let v = HotVal::unit_variant(ty, &segs[segs.len() - 1]);
                return Ok((
                    PathOut::Value(RtVal::Data(v.clone())),
                    Some(ValueRoute::Value(v)),
                ));
            }
        }
        let shown = segs.join("::");
        let (message, hint) = unknown_item("variable or path", &shown, &near);
        let hint = match import {
            Some((written, path)) => Some(self.import_hint(module, &written, &path, false)),
            None => join_hints(hint, link::glob_note(module, segs)),
        };
        Err(Flow::Err(self.mk_diag(span, message, hint)))
    }

    /// The hint for an imported name that nothing answers: when the backend or the host has
    /// other items under the import's first segment (a host crate, not a module to upsert), the
    /// nearest of them (`function`: among functions), else that the module is not loaded.
    fn import_hint(&self, module: &VmModule, written: &str, path: &str, function: bool) -> String {
        let root = path.split("::").next().unwrap_or(path);
        let under = format!("{root}::");
        let host_crate = !engine_root(module, root)
            && (self
                .backend
                .known_fns()
                .iter()
                .any(|p| p.starts_with(&under))
                || self
                    .backend
                    .host()
                    .function_names()
                    .iter()
                    .any(|p| p.starts_with(&under)));
        if !host_crate {
            return import_hint(written, path);
        }
        let near = if function {
            rt::fn_hint(self, path)
        } else {
            None
        };
        near.unwrap_or_else(|| {
            format!("`{written}` stands for `{path}`, which the host does not have")
        })
    }

    /// For a watched file (whose names the registry resolves, not the engine's names): the
    /// path outside the watched files that `segs` stands for, when a `use` is involved and it
    /// differs from what the host was already asked for.
    #[cfg(feature = "dev")]
    fn reexported(
        &self,
        module: &Rc<VmModule>,
        segs: &[String],
        asked: &link::Outside,
    ) -> Option<Vec<String>> {
        if asked.import.is_some() || !module.engine().is_some_and(|s| s.is_registry()) {
            return None;
        }
        crate::registry::HotRegistry::global()
            .reexported_path(&module.file, segs)
            .filter(|p| *p != asked.path)
    }

    fn resolve_call(
        &mut self,
        module: &Rc<VmModule>,
        base: usize,
        desc: &crate::compiler::CallDesc,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<CallOut<B>> {
        let segs = &desc.path[..];
        // Names resolve as in Rust: a local closure, an item of the module, what its imports
        // and the module tree name; the host answers only a path nothing in the engine names,
        // at a registered path that agrees with its qualifier (see `HostTable::register_fn`).
        if let Some(slot) = desc.local {
            if let Some(c) = closure_in(&self.stack[base + slot as usize]) {
                return Ok(CallOut::Closure(c, args));
            }
        }
        // Where the host answered this call last, while nothing it depends on changed.
        let key = self.route_key(module);
        if let Some(route) = key.and_then(|k| desc.route.get(k)) {
            match route.downcast_ref::<CallRoute<B>>() {
                Some(CallRoute::Host(f)) => {
                    let f = f.clone();
                    return self.call_host_fn(&f, args, span);
                }
                Some(CallRoute::Backend(path)) => {
                    let path = path.clone();
                    return rt::ctor_call(self, &path, args, span).map(CallOut::Value);
                }
                None => {}
            }
        }
        let is_core_ctor = crate::compiler::is_core_ctor(segs);
        let epoch = module.engine().map_or(0, |s| s.link_epoch.get()) + 1;
        let mut outside = None;
        let mut failed = None;
        let allow = module.outside.host_fns();
        let vis = visible(&allow);
        if !is_core_ctor && desc.engine_absent.get() != epoch {
            // A function the engine cannot run may be answered by the host under its exact
            // path (a compiled helper registered for the interpreter).
            let host_exact = |vm: &Self| vm.backend.host().exact_function_in(segs, vis).is_some();
            match module.scope.resolve_fn_local(segs) {
                Some(Ok(ir)) => {
                    let p = module.proto(ir).map_err(Flow::Err)?;
                    return Ok(CallOut::Fn(module.clone(), p, args));
                }
                Some(Err(why)) if !host_exact(self) => {
                    return Err(self.not_lowerable(segs, why, span))
                }
                _ => {}
            }
            match link::call(module, segs) {
                link::CallLink::Fn(m, Ok(ir)) => {
                    let p = m.proto(&ir).map_err(Flow::Err)?;
                    return Ok(CallOut::Fn(m, p, args));
                }
                link::CallLink::Fn(_, Err(why)) if !host_exact(self) => {
                    return Err(self.not_lowerable(segs, &why, span))
                }
                link::CallLink::Fn(..) => {}
                link::CallLink::Ctor(path) => {
                    return rt::ctor_call(self, &path, args, span).map(CallOut::Value)
                }
                link::CallLink::Value(v) if args.is_empty() => {
                    return Ok(CallOut::Value(RtVal::Data(v)))
                }
                link::CallLink::Value(_) => {
                    return self.fail(span, "`default()` takes no arguments");
                }
                link::CallLink::Failed(why) => failed = Some(why),
                link::CallLink::Unknown(out) => {
                    // Nothing in the engine, and the path is asked of the host as written.
                    if out.import.is_none() && out.path[..] == *segs {
                        desc.engine_absent.set(epoch);
                    }
                    outside = Some(out);
                }
            }
        }
        if let Some(f) = self.backend.host().exact_function_in(segs, vis) {
            if let Some(k) = key {
                desc.route.set(k, Rc::new(CallRoute::Host(f.clone())));
            }
            return self.call_host_fn(&f, args, span);
        }
        if let Some(why) = failed {
            return self.fail(span, format!("cannot resolve `{}`: {why}", segs.join("::")));
        }
        // The host, at a registered path that agrees with the path once `use` and aliases are
        // followed. A one-segment name the module imported (from a module that is not loaded
        // yet) is not answered by an alias.
        let outside = outside.unwrap_or_else(|| link::Outside::written(segs));
        let import = outside.import.clone();
        let near = match self
            .backend
            .host()
            .lookup_fn(&outside.path, import.is_none(), vis)
        {
            HostLookup::Found(f) => {
                if let Some(k) = key {
                    desc.route.set(k, Rc::new(CallRoute::Host(f.clone())));
                }
                return self.call_host_fn(&f, args, span);
            }
            HostLookup::Ambiguous(paths) => {
                return self.fail(span, ambiguous_host("function", &outside.path, &paths))
            }
            HostLookup::Missing(near) => near,
        };
        // A watched file's name that a `use` (its own, or another watched file's re-export)
        // brings in from outside: the host is asked for that path when the written one misses.
        #[cfg(feature = "dev")]
        if let Some(path) = self.reexported(module, segs, &outside) {
            match self.backend.host().lookup_fn(&path, false, vis) {
                HostLookup::Found(f) => {
                    let mut ctx = self.ctx_now();
                    let out = f(args, &mut ctx);
                    drop(ctx);
                    return out
                        .map(CallOut::Value)
                        .map_err(|m| Flow::Err(self.mk_diag(span, m, None)));
                }
                HostLookup::Ambiguous(paths) => {
                    return self.fail(span, ambiguous_host("function", &path, &paths))
                }
                HostLookup::Missing(_) => {}
            }
        }
        if !is_core_ctor {
            // A longer path read without its leading segments, as earlier versions did.
            match module.scope.resolve_fn(segs) {
                Some(Ok(ir)) => {
                    let p = module.proto(ir).map_err(Flow::Err)?;
                    return Ok(CallOut::Fn(module.clone(), p, args));
                }
                Some(Err(why)) => return Err(self.not_lowerable(segs, why, span)),
                None => {}
            }
            #[cfg(feature = "dev")]
            if let Some(shared) = module.engine().filter(|s| s.is_registry()) {
                match crate::registry::HotRegistry::global().sibling_target(&module.file, segs) {
                    Ok(Some((scope, ir))) => {
                        let m = crate::engine::module_for_scope(&shared, &scope);
                        let p = m.proto(&ir).map_err(Flow::Err)?;
                        return Ok(CallOut::Fn(m, p, args));
                    }
                    Ok(None) => {}
                    Err(why) => return self.fail(span, why),
                }
            }
            if let (Some(shared), [ty, f]) = (module.engine(), segs) {
                if f == "default" && args.is_empty() && module.has_types {
                    let types = shared.types.borrow();
                    if let Some(v) = types
                        .lookup_declared(&module.name, ty)
                        .and_then(|id| types.default_value(id))
                    {
                        return Ok(CallOut::Value(RtVal::Data(v)));
                    }
                }
            }
        }
        // An imported name: the backend's function at the path it stands for, or without its
        // leading segments (down to as many as were written), the first the backend lists.
        let mut chosen = None;
        if import.is_some() {
            let key = (epoch, std::any::TypeId::of::<B>());
            let cached = match &*desc.backend_path.borrow() {
                Some((e, t, p)) if (*e, *t) == key => Some(p.clone()),
                _ => None,
            };
            chosen = match cached {
                Some(p) => p,
                None => {
                    let known = self.backend.known_fns();
                    let p = backend_candidates(module, &outside.path, segs.len())
                        .find(|c| known.iter().any(|k| path_is(k, c)))
                        .map(Rc::from);
                    *desc.backend_path.borrow_mut() = Some((key.0, key.1, p.clone()));
                    p
                }
            };
        }
        let asked: Rc<[String]> = chosen.unwrap_or_else(|| desc.path.clone());
        let res = rt::ctor_call(self, &asked, args, span);
        if let (Some(k), Ok(_)) = (key, &res) {
            desc.route.set(k, Rc::new(CallRoute::<B>::Backend(asked)));
        }
        match res {
            Err(Flow::Err(mut d)) if d.message.starts_with("unknown function") => {
                let (message, hint) = unknown_item("function", &segs.join("::"), &near);
                d.message = message;
                d.hint = match import {
                    Some((written, path)) => Some(self.import_hint(module, &written, &path, true)),
                    None => join_hints(hint.or(d.hint), link::glob_note(module, segs)),
                };
                Err(Flow::Err(d))
            }
            other => other.map(CallOut::Value),
        }
    }

    /// Calls the host table function `f`.
    fn call_host_fn(
        &mut self,
        f: &crate::backend::HostFn<B>,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<CallOut<B>> {
        let mut ctx = self.ctx_now();
        let out = f(args, &mut ctx);
        drop(ctx);
        out.map(CallOut::Value)
            .map_err(|m| Flow::Err(self.mk_diag(span, m, None)))
    }

    /// The calls at the start of `run` the backend folds, when there are at least two.
    /// The fold stops before a method the outside filter refuses: that call then runs alone,
    /// and fails as a method the element does not have.
    fn fold_run(
        &self,
        proto: &Proto,
        run: &crate::compiler::StyleRun,
        outside: &Outside,
    ) -> Option<crate::compiler::FoldedRun> {
        let mut ops = Vec::new();
        let mut end = 0;
        for call in &run.calls {
            let name = &proto.methods[call.method as usize].name;
            if !outside.allows(OutsideItem::ElementMethod(name)) {
                break;
            }
            let Some(id) = self.backend.style_op(name, &call.args) else {
                break;
            };
            ops.push(crate::args::StyleOp::new(
                id,
                name.clone(),
                call.args.clone(),
            ));
            end = call.end;
        }
        (ops.len() >= 2).then(|| crate::compiler::FoldedRun {
            calls: ops.len() as u32,
            batch: crate::args::StyleBatch::new(ops),
            end,
        })
    }

    /// The diagnostic for a builder method the backend refused: an unknown one gets a "did you
    /// mean" hint.
    fn node_method_error(&self, span: Span, method: &str, msg: String) -> Flow {
        let hint = if msg.starts_with("unknown method") {
            self.method_hint_on(method, rt::HintOn::Element)
        } else {
            None
        };
        Flow::Err(self.mk_diag(span, msg, hint))
    }

    /// The diagnostic for a builder method the outside filter refuses: the one for a method the
    /// element does not have (see [`UiBackend::node_type_name`]).
    fn refused_element_method(&self, span: Span, method: &str, node: &B::Node) -> Flow {
        let msg = match self.backend.node_type_name(node) {
            Some(ty) => format!("unknown method `.{method}()` on {ty}"),
            None => format!("unknown method `.{method}()`"),
        };
        self.node_method_error(span, method, msg)
    }

    /// The diagnostic for a call of a backend function that is not there (or that the outside
    /// filter refuses).
    fn unknown_backend_fn(&self, span: Span, path: &[String]) -> Flow {
        let joined = path.join("::");
        let hint = rt::fn_hint(self, &joined);
        Flow::Err(self.mk_diag(span, format!("unknown function `{joined}`"), hint))
    }

    /// Whether the outside filter of the running engine lets guest code reach `item`.
    fn outside_allows(&self, item: OutsideItem<'_>) -> bool {
        self.frames
            .last()
            .is_none_or(|f| f.module.outside.allows(item))
    }

    /// Whether the backend may be asked for the value at `segs`.
    fn backend_value_allowed(outside: &Outside, segs: &[String]) -> bool {
        outside.allows(OutsideItem::Value {
            path: segs,
            host_table: false,
        })
    }

    /// Whether the host table has no function for the call's path (by
    /// [`crate::HostTable::function`] when `any_match`, else by exact path), remembered at the
    /// call site until the table changes.
    ///
    /// For a core constructor (`any_match`), which the backend answers when the host does not,
    /// functions the outside filter refuses are not there. Otherwise the answer only decides
    /// whether the call may skip [`Vm::resolve_call`], where the engine's names come first and
    /// the filter is asked only when the host would answer, so it is not asked here.
    #[inline]
    fn host_lacks(
        &self,
        desc: &crate::compiler::CallDesc,
        any_match: bool,
        outside: &Outside,
    ) -> bool {
        let host = self.backend.host();
        let key = (host.stamp(), if any_match { outside.gen() } else { 0 });
        if desc.host_absent.get() == key {
            return true;
        }
        let found = if any_match {
            let allow = outside.host_fns();
            host.function_in(&desc.path, visible(&allow)).is_some()
        } else {
            host.exact_function(&desc.path).is_some()
        };
        if !found {
            desc.host_absent.set(key);
        }
        !found
    }

    fn not_lowerable(&self, segs: &[String], why: &NotLowerable, span: Span) -> Flow {
        Flow::Err(
            self.mk_diag(
                span,
                format!(
                    "`{}` cannot run in a hot view: {} (line {}, column {})",
                    segs.join("::"),
                    why.reason,
                    why.span.line,
                    why.span.col
                ),
                Some(
                    "unannotated helpers are interpreted when they use the supported subset; move \
                 this call into compiled code or simplify the helper"
                        .into(),
                ),
            ),
        )
    }

    /// A method a module declares for the receiver's type (`impl Card { fn title(&self) }`).
    /// What `recv.method(..)` runs when `recv` is a value of a type declared in interpreted
    /// code: the one place that decides between a declared method and a built-in one.
    fn declared_method(
        &self,
        module: &Rc<VmModule>,
        recv: &HotVal,
        method: &str,
    ) -> EResult<Declared> {
        let Some(ty) = recv.type_name_declared() else {
            return Ok(Declared::Builtin);
        };
        let local = module.scope.has_assoc_named(method);
        if !local
            && !module
                .engine()
                .is_some_and(|e| e.types.borrow().names().any_assoc_named(method))
        {
            return Ok(Declared::Builtin);
        }
        let segs = [ty.to_string(), method.to_string()];
        let found = if local {
            module.scope.resolve_fn(&segs)
        } else {
            None
        };
        let (module, found) = match found {
            Some(f) => (module.clone(), Some(f.cloned().map_err(Clone::clone))),
            // Declared with the type, in the module that declares it.
            None => match link::method_owner(module, recv, ty) {
                Some(owner) => {
                    let f = owner
                        .scope
                        .resolve_fn(&segs)
                        .map(|f| f.cloned().map_err(Clone::clone));
                    (owner, f)
                }
                None => (module.clone(), None),
            },
        };
        let module = &module;
        match found.as_ref().map(|f| f.as_ref()) {
            None => Ok(Declared::Builtin),
            Some(Err(not)) => Ok(Declared::CannotRun(not.reason.clone())),
            // An associated function without `self` is not a method.
            Some(Ok(ir)) if ir.params.first().map(|p| p.name.as_str()) != Some("self") => {
                Ok(Declared::Builtin)
            }
            Some(Ok(ir)) => {
                let proto = module.proto(ir).map_err(Flow::Err)?;
                Ok(Declared::Method(module.clone(), proto))
            }
        }
    }

    /// The context of a host call (see [`nested::HostCtx`]).
    #[inline]
    fn ctx_now(&mut self) -> HostCtx<'_, B> {
        let Vm {
            window,
            cx,
            backend,
            fuel,
            heap,
            kind,
            depth,
            stack_base,
            nested_fail,
            ..
        } = self;
        HostCtx::new(
            Ctx {
                window: window.as_deref_mut(),
                cx: &mut **cx,
                backend: *backend,
            },
            fuel,
            heap,
            *kind,
            *depth,
            *stack_base,
            nested_fail,
        )
    }

    // ---- values ----

    fn get_field(
        &mut self,
        proto: &Proto,
        ix: usize,
        v: RtVal<B>,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let fd = &proto.fields[ix];
        let member = &*fd.name;
        match v {
            RtVal::Data(HotVal::Struct(s)) => {
                if let Some((shape, i)) = &fd.known {
                    if let Some(f) = s.field_at(shape, *i) {
                        self.field_hits += 1;
                        return Ok(RtVal::Data(f.clone()));
                    }
                }
                if let Some((shape, i)) = &*fd.ic.borrow() {
                    if let Some(f) = s.field_at(shape, *i) {
                        self.field_hits += 1;
                        return Ok(RtVal::Data(f.clone()));
                    }
                }
                self.field_misses += 1;
                match s.fields.iter().position(|(n, _)| &**n == member) {
                    Some(i) => {
                        if let Some(shape) = s.layout() {
                            *fd.ic.borrow_mut() = Some((shape.clone(), i));
                        }
                        Ok(RtVal::Data(s.fields[i].1.clone()))
                    }
                    None if s.shape().is_none() => Err(Flow::Err(self.mk_diag(
                        span,
                        format!(
                            "`{}` has no field `.{member}` in the layout the compiled code built",
                            s.name
                        ),
                        Some(format!(
                            "If `{member}` was added to `{}` in source, recompile: values the \
                             compiled app passes in keep the layout they were compiled with.",
                            s.name
                        )),
                    ))),
                    None => self.fail(span, format!("unknown field `.{member}` on `{}`", s.name)),
                }
            }
            RtVal::Data(HotVal::Opaque(o)) => match self
                .outside_allows(OutsideItem::Field {
                    type_name: o.short_type_name(),
                    field: member,
                })
                .then(|| self.backend.opaque_field(&o, member))
                .flatten()
            {
                Some(f) => Ok(RtVal::Data(f)),
                None => self.fail(
                    span,
                    format!("unknown field `.{member}` on `{}`", o.short_type_name()),
                ),
            },
            RtVal::Data(h) => match h.field(member) {
                Some(f) => Ok(RtVal::Data(f.clone())),
                None => self.fail(
                    span,
                    format!("unknown field `.{member}` on {}", h.type_name()),
                ),
            },
            RtVal::Tuple(mut items) => {
                let Ok(i) = member.parse::<usize>() else {
                    return self.fail(span, format!("invalid tuple index `.{member}`"));
                };
                if i < items.len() {
                    Ok(items.swap_remove(i))
                } else {
                    self.fail(span, format!("tuple index `.{i}` out of bounds"))
                }
            }
            RtVal::Opt(Some(v)) if member == crate::value::SOME_PAYLOAD => Ok(*v),
            other => self.fail(
                span,
                format!("cannot read field `.{member}` on {}", other.kind_name()),
            ),
        }
    }

    fn get_index(&mut self, b: RtVal<B>, ix: RtVal<B>, span: Span) -> EResult<RtVal<B>> {
        let raw = ix.as_hot().and_then(HotVal::int_value).unwrap_or_default();
        // A negative index, or one past `usize`, is out of bounds of anything.
        let ix = usize::try_from(raw).unwrap_or(usize::MAX);
        match b {
            RtVal::Data(HotVal::List(items)) => match items.get(ix) {
                Some(v) => Ok(RtVal::Data(v.clone())),
                None => self.fail(
                    span,
                    format!("index {raw} out of bounds (len {})", items.len()),
                ),
            },
            RtVal::List(mut items) => {
                if ix < items.len() {
                    Ok(items.remove(ix))
                } else {
                    self.fail(
                        span,
                        format!("index {raw} out of bounds (len {})", items.len()),
                    )
                }
            }
            other => self.fail(span, format!("cannot index into {}", other.kind_name())),
        }
    }

    fn slice(
        &mut self,
        b: RtVal<B>,
        from: Option<i64>,
        to: Option<i64>,
        inclusive: bool,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let start_opt = from.map(|v| v.max(0) as usize);
        let end_opt = to.map(|v| v.max(0) as usize);
        let bounds = |len: usize| -> Result<(usize, usize), String> {
            let start = start_opt.unwrap_or(0);
            let end = match end_opt {
                Some(e) if inclusive => e.saturating_add(1),
                Some(e) => e,
                None => len,
            };
            if start <= end && end <= len {
                Ok((start, end))
            } else {
                Err(format!(
                    "slice range {start}..{end} out of bounds (len {len})"
                ))
            }
        };
        match b {
            RtVal::Data(HotVal::List(items)) => {
                let (lo, hi) =
                    bounds(items.len()).map_err(|m| Flow::Err(self.mk_diag(span, m, None)))?;
                nest::count_copies(hi - lo);
                Ok(RtVal::Data(HotVal::list(items[lo..hi].to_vec())))
            }
            RtVal::List(items) => {
                let (lo, hi) =
                    bounds(items.len()).map_err(|m| Flow::Err(self.mk_diag(span, m, None)))?;
                let mut out = Vec::with_capacity(hi - lo);
                for item in &items[lo..hi] {
                    let Some(c) = item.try_clone() else {
                        return self.fail(span, "cannot slice list of non-cloneable elements");
                    };
                    out.push(c);
                }
                Ok(rt::pack_list(out))
            }
            RtVal::Data(HotVal::Str(s)) => {
                let (lo, hi) =
                    bounds(s.len()).map_err(|m| Flow::Err(self.mk_diag(span, m, None)))?;
                match s.get(lo..hi) {
                    Some(sub) => Ok(RtVal::Data(HotVal::str(sub))),
                    None => self.fail(
                        span,
                        format!("string slice {lo}..{hi} is not on char boundary"),
                    ),
                }
            }
            other => self.fail(span, format!("cannot slice {}", other.kind_name())),
        }
    }

    fn make_struct(
        &mut self,
        module: &Rc<VmModule>,
        proto: &Proto,
        ix: usize,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let desc = &proto.structs[ix];
        // What the path names: a struct of this module (its shape is known at compile time),
        // or one name resolution reaches in another module (re-linked when modules change).
        let linked = if desc.shape.is_none() || desc.has_rest {
            link::struct_link(module, desc)
        } else {
            None
        };
        let (shape, type_default, canonical) = match &linked {
            Some(link::TypeLink::Struct { shape, default, .. }) => {
                (shape.clone(), default.clone(), None)
            }
            Some(link::TypeLink::Variant { ty, variant }) => {
                (None, None, Some((ty.clone(), variant.clone())))
            }
            Some(link::TypeLink::Failed(why)) => {
                return self.fail(
                    span,
                    format!("cannot resolve `{}`: {why}", desc.path.join("::")),
                )
            }
            Some(link::TypeLink::Unknown) | None => {
                (desc.shape.clone(), desc.type_default.clone(), None)
            }
        };
        let rest = if desc.has_rest {
            Some(self.pop())
        } else {
            None
        };
        let vals = self.pop_n(desc.fields.len());
        self.alloc(32 + desc.fields.len() * 32, span)?;
        let mut map: Vec<(Rc<str>, HotVal)> = Vec::with_capacity(vals.len());
        for ((name, fspan), v) in desc.fields.iter().zip(vals) {
            let h = v.into_hot().map_err(|o| {
                Flow::Err(self.mk_diag(
                    *fspan,
                    format!(
                        "struct field `{name}` expects plain data, got {}",
                        o.kind_name()
                    ),
                    None,
                ))
            })?;
            map.push((name.clone(), h));
        }
        let rest_struct = match rest.as_ref().and_then(RtVal::as_hot) {
            Some(HotVal::Struct(rs)) => Some(rs.clone()),
            _ => None,
        };
        if let Some(shape) = &shape {
            let default = match &type_default {
                Some(HotVal::Struct(d)) => Some(d.clone()),
                _ => None,
            };
            let mut out = Vec::with_capacity(shape.names.len());
            for n in shape.names.iter() {
                let v = map
                    .iter()
                    .find(|(k, _)| k == n)
                    .map(|(_, v)| v.clone())
                    .or_else(|| {
                        rest_struct.as_ref().and_then(|r| {
                            r.fields
                                .iter()
                                .find(|(k, _)| k == n)
                                .map(|(_, v)| v.clone())
                        })
                    })
                    .or_else(|| {
                        if rest.is_some() {
                            default.as_ref().and_then(|d| {
                                d.fields
                                    .iter()
                                    .find(|(k, _)| k == n)
                                    .map(|(_, v)| v.clone())
                            })
                        } else {
                            None
                        }
                    });
                match v {
                    Some(v) => out.push(v),
                    None => {
                        return self.fail(
                            span,
                            format!("missing field `{n}` in `{}`", shape.type_name),
                        )
                    }
                }
            }
            for (k, _) in &map {
                if shape.index_of(k).is_none() {
                    return self.fail(span, format!("`{}` has no field `{k}`", shape.type_name));
                }
            }
            return Ok(RtVal::Data(HotVal::Struct(Rc::new(StructVal::with_shape(
                shape.clone(),
                out,
            )))));
        }
        if let Some(rs) = rest_struct {
            for (k, v) in &rs.fields {
                if !map.iter().any(|(ek, _)| ek == k) {
                    map.push((k.clone(), v.clone()));
                }
            }
        }
        if let Some((ty, variant)) = canonical {
            return Ok(RtVal::Data(HotVal::Enum {
                ty,
                variant,
                fields: EnumFields::Named(map),
            }));
        }
        let path = &desc.path;
        if path.len() >= 2 {
            Ok(RtVal::Data(HotVal::Enum {
                ty: Rc::from(path[path.len() - 2].as_str()),
                variant: Rc::from(path[path.len() - 1].as_str()),
                fields: EnumFields::Named(map),
            }))
        } else {
            let name = path.last().map(String::as_str).unwrap_or("");
            Ok(RtVal::Data(HotVal::new_struct(name, map)))
        }
    }

    fn global_value(
        &mut self,
        module: &Rc<VmModule>,
        segs: &[String],
    ) -> EResult<Option<RtVal<B>>> {
        match self.linked_const(module, segs, Span::default())? {
            ConstOut::Found(PathOut::Value(v)) => Ok(Some(v)),
            ConstOut::Found(PathOut::Frame(m, p)) => {
                Ok(Some(self.run_fn_nested(m, p, Span::default())?))
            }
            _ => {
                let allow = module.outside.host_consts();
                Ok(self
                    .backend
                    .host()
                    .const_value_in(segs, visible(&allow))
                    .map(RtVal::Data))
            }
        }
    }

    fn run_fn_nested(&mut self, m: Rc<VmModule>, p: Rc<Proto>, span: Span) -> EResult<RtVal<B>> {
        self.push_fn_frame(m, p, 0, &[], span, true)?;
        self.run()
    }

    fn format(
        &mut self,
        module: &Rc<VmModule>,
        base: usize,
        fd: &FormatDesc,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let named = self.pop_n(fd.nnamed);
        let pos = self.pop_n(fd.npos);
        let mut text = self.text_value();
        let mut stopped = Ok(());
        let mut next_pos = 0usize;
        let mut name_ix = 0usize;
        for piece in &fd.pieces {
            match piece {
                FmtPiece::Text(t) => stopped = text.put(t),
                FmtPiece::Arg(arg) => {
                    let val = match &arg.arg {
                        FmtRef::Next => {
                            let i = next_pos;
                            next_pos += 1;
                            pos.get(i).and_then(RtVal::try_clone)
                        }
                        FmtRef::Index(i) => pos.get(*i).and_then(RtVal::try_clone),
                        FmtRef::Name(_) => {
                            let r = &fd.names[name_ix];
                            name_ix += 1;
                            match r {
                                NameRef::Named(i) => named.get(*i).and_then(RtVal::try_clone),
                                NameRef::Local(s) => self.stack[base + *s as usize]
                                    .try_clone()
                                    .map(Slot::into_rt),
                                NameRef::Global(segs) => self.global_value(module, segs)?,
                            }
                        }
                    };
                    let Some(val) = val else {
                        return self.fail(span, format!("missing format argument {:?}", arg.arg));
                    };
                    if let Some(width) = arg.width {
                        self.vm_check_str(text.len() as u128 + width as u128, span)?;
                    }
                    stopped = rt::write_fmt_arg(&mut text, &val, arg);
                }
            }
            if stopped.is_err() {
                break;
            }
        }
        let mut out = self.text_finish(text, stopped, span)?;
        self.alloc(out.len(), span)?;
        match &*fd.mac {
            "format" => Ok(RtVal::Data(HotVal::str(out))),
            mac @ ("println" | "eprintln" | "print" | "eprint") => {
                let stream = if mac.starts_with('e') {
                    OutputStream::Stderr
                } else {
                    OutputStream::Stdout
                };
                if mac.ends_with("ln") {
                    out.push('\n');
                }
                match write_out(module, stream, &out) {
                    Ok(()) => Ok(RtVal::Data(HotVal::Unit)),
                    Err(msg) => self.fail(span, msg),
                }
            }
            mac @ ("panic" | "unreachable" | "todo") => self.fail(span, format!("{mac}!: {out}")),
            mac => self.fail(span, format!("unsupported format macro `{mac}!`")),
        }
    }

    fn method(
        &mut self,
        recv: RtVal<B>,
        method: &str,
        args: Vec<RtVal<B>>,
        turbofish: Option<&str>,
        span: Span,
    ) -> EResult<RtVal<B>> {
        self.method_at(recv, method, args, turbofish, None, span)
    }

    /// [`Vm::method`] at a call site that remembers, in `outside_ok`, the generation of the
    /// outside filter that allowed the name as an element method.
    fn method_at(
        &mut self,
        recv: RtVal<B>,
        method: &str,
        mut args: Vec<RtVal<B>>,
        turbofish: Option<&str>,
        outside_ok: Option<&Cell<u64>>,
        span: Span,
    ) -> EResult<RtVal<B>> {
        if let RtVal::Cx | RtVal::Window = &recv {
            let window = matches!(recv, RtVal::Window);
            if !self.context_allows(window, method) {
                return Err(self.refused_context_method(span, window, None, method));
            }
        }
        match (&recv, method) {
            (RtVal::Cx, "spawn") => return self.spawn_task(args, false, span),
            (RtVal::Window, "spawn") => return self.spawn_task(args, true, span),
            (RtVal::Cx, "update") if args.len() == 1 => return self.cx_update(args, span),
            (RtVal::Data(HotVal::Opaque(o)), "detach")
                if o.downcast_ref::<coro::TaskHandle<B>>().is_some() =>
            {
                let handle = o.downcast::<coro::TaskHandle<B>>().expect("checked above");
                return self.detach_task(&handle, span);
            }
            (RtVal::Node(_), "when") => {
                if args.len() != 2 {
                    return self.fail(span, "`.when(cond, |el| ...)` expects 2 arguments");
                }
                let cl = args.pop().unwrap();
                let Some(cond) = args[0].as_bool() else {
                    return self.fail(span, "`.when` condition must be bool");
                };
                return if cond {
                    self.call_rt_closure(cl, vec![recv], span)
                } else {
                    Ok(recv)
                };
            }
            (RtVal::Node(_), "when_some") => {
                if args.len() != 2 {
                    return self.fail(span, "`.when_some(opt, |el, v| ...)` expects 2 arguments");
                }
                let cl = args.pop().unwrap();
                let Some(opt) = rt::into_rt_opt(args.pop().unwrap()) else {
                    return self.fail(span, "`.when_some` expects Option");
                };
                return match opt {
                    Some(v) => self.call_rt_closure(cl, vec![recv, v], span),
                    None => Ok(recv),
                };
            }
            (RtVal::Node(_), "when_none") => {
                if args.len() != 2 {
                    return self.fail(span, "`.when_none(opt, |el| ...)` expects 2 arguments");
                }
                let cl = args.pop().unwrap();
                let Some(opt) = rt::into_rt_opt(args.pop().unwrap()) else {
                    return self.fail(span, "`.when_none` expects Option");
                };
                return if opt.is_none() {
                    self.call_rt_closure(cl, vec![recv], span)
                } else {
                    Ok(recv)
                };
            }
            (RtVal::Node(_), "map") => {
                if args.len() != 1 {
                    return self.fail(span, "`.map(|el| ...)` expects 1 argument");
                }
                let cl = args.pop().unwrap();
                return self.call_rt_closure(cl, vec![recv], span);
            }
            (RtVal::Data(h), "__hot_default") if args.is_empty() => {
                return self.default_like(h, span).map(RtVal::Data);
            }
            (RtVal::Data(HotVal::Float(a)), "total_cmp") if args.len() == 1 => {
                if let Some(HotVal::Float(b)) = args[0].as_hot() {
                    return Ok(RtVal::Data(edit::ordering_val(a.total_cmp(b))));
                }
            }
            (RtVal::Data(a), "cmp" | "partial_cmp") if args.len() == 1 => {
                if let Some(b) = args[0].as_hot() {
                    let a = a.clone();
                    let b = b.clone();
                    return self
                        .compare(&a, &b, method == "partial_cmp", span)
                        .map(RtVal::Data);
                }
            }
            (RtVal::Data(h), _) if edit::as_ordering(h).is_some() => {
                let o = edit::as_ordering(h).expect("checked above");
                let plain: Option<Vec<HotVal>> = args.iter().map(|a| a.as_hot().cloned()).collect();
                if let Some(v) = plain.and_then(|a| edit::ordering_method(o, method, &a)) {
                    return Ok(RtVal::Data(v));
                }
            }
            (RtVal::Data(HotVal::List(_)) | RtVal::List(_), "iter_mut") => {
                return self.fail(
                    span,
                    "`.iter_mut()` changes the elements of a list only as what a `for` loop goes \
                     through (`for x in v.iter_mut()`, `.iter_mut().enumerate()`)",
                );
            }
            (RtVal::Data(HotVal::Bool(b)), "then") => {
                if args.len() != 1 {
                    return self.fail(span, "`.then(|| ...)` expects 1 argument");
                }
                let b = *b;
                let cl = args.pop().unwrap();
                return if b {
                    let v = self.call_rt_closure(cl, Vec::new(), span)?;
                    Ok(rt::pack_opt(Some(v)))
                } else {
                    Ok(RtVal::Data(HotVal::none()))
                };
            }
            _ => {}
        }
        if let RtVal::Data(h) = &recv {
            if h.as_range().is_some() {
                return self.range_method(recv, method, args, turbofish, outside_ok, span);
            }
        }
        match recv {
            RtVal::Node(node) => {
                let gen = self.frames.last().map_or(0, |f| f.module.outside.gen());
                if gen != 0 && outside_ok.is_none_or(|ok| ok.get() != gen) {
                    if !self.outside_allows(OutsideItem::ElementMethod(method)) {
                        return Err(self.refused_element_method(span, method, &node));
                    }
                    if let Some(ok) = outside_ok {
                        ok.set(gen);
                    }
                }
                self.node_calls += 1;
                let backend = self.backend;
                let mut ctx = self.ctx_now();
                let out = backend.node_method(node, method, args, &mut ctx);
                drop(ctx);
                out.map_err(|msg| self.node_method_error(span, method, msg))
            }
            RtVal::Element(_) if method == "into_any_element" || method == "into" => Ok(recv),
            RtVal::Element(_) => Err(Flow::Err(self.mk_diag(
                span,
                format!("unknown method `.{method}()` on finished Element"),
                self.method_hint_on(method, rt::HintOn::Element),
            ))),
            RtVal::Slots => rt::eval_slots_method(self, method, args, span),
            RtVal::Callback(cb) => match method {
                "emit" => {
                    let Some(action) = args.into_iter().next() else {
                        return self.fail(span, "`.emit(action, window, cx)` expects action");
                    };
                    let action = action.into_hot().map_err(|o| {
                        Flow::Err(self.mk_diag(
                            span,
                            format!("action must be data, got {}", o.kind_name()),
                            None,
                        ))
                    })?;
                    let Some(window) = self.window.as_deref_mut() else {
                        return self.fail(
                            span,
                            "cannot call `on_action.emit(...)` without a `&mut Window`",
                        );
                    };
                    let res = cb.emit(&action, window, self.cx);
                    res.map_err(|m| Flow::Err(self.mk_diag(span, m, None)))?;
                    Ok(RtVal::Data(HotVal::Unit))
                }
                "clone" => Ok(RtVal::Callback(cb)),
                _ => self.fail(span, format!("unknown method `.{method}()` on HotCallback")),
            },
            RtVal::Closure(_) | RtVal::Tuple(_) if method == "clone" && args.is_empty() => {
                Ok(own_copy(&recv).unwrap_or(recv))
            }
            RtVal::Window => rt::eval_window_method(self, method, args, span),
            RtVal::Cx => rt::eval_cx_method(self, method, args, span),
            RtVal::State(state) => rt::eval_state_method(self, state, method, args, span),
            RtVal::Opt(opt) => {
                let args = self.unrange(args, span)?;
                let opt = match (opt, method) {
                    (Some(v), "clone" | "cloned" | "copied") => {
                        Some(own_copy(&v).map_or(v, Box::new))
                    }
                    (opt, _) => opt,
                };
                rt::eval_opt_method(self, opt.map(|b| *b), method, args, span)
            }
            RtVal::List(items) => {
                let args = self.unrange(args, span)?;
                let items = match method {
                    "clone" | "cloned" | "copied" => items
                        .into_iter()
                        .map(|v| own_copy(&v).unwrap_or(v))
                        .collect(),
                    _ => items,
                };
                rt::eval_list_method(self, items, method, args, turbofish, span)
            }
            RtVal::Data(val) => {
                // A built-in method takes a range as the list of its numbers; a host value's
                // method reads its bounds.
                let args = if matches!(val, HotVal::Opaque(_)) {
                    args
                } else {
                    self.unrange(args, span)?
                };
                rt::eval_data_method(self, val, method, args, turbofish, span)
            }
            RtVal::Tuple(_) => self.fail(span, format!("unknown method `.{method}()` on tuple")),
            RtVal::Closure(_) => {
                self.fail(span, format!("unknown method `.{method}()` on closure"))
            }
            RtVal::Moved => self.fail(span, format!("cannot call `.{method}()` on moved value")),
            RtVal::MutRef(p) => self.method_at(
                RtVal::Data(p.get()),
                method,
                args,
                turbofish,
                outside_ok,
                span,
            ),
        }
    }

    /// `args` with each integer range made the list of its numbers (for a built-in function or
    /// method, which takes lists).
    fn unrange(&mut self, mut args: Vec<RtVal<B>>, span: Span) -> EResult<Vec<RtVal<B>>> {
        for a in args.iter_mut() {
            let Some((s, e, inclusive)) = a.as_hot().and_then(HotVal::as_range) else {
                continue;
            };
            let (Some(s), Some(e)) = (s.int_value(), e.int_value()) else {
                continue;
            };
            *a = RtVal::Data(self.range_list(s, e + i128::from(inclusive), span)?);
        }
        Ok(args)
    }

    /// The list of the numbers from `s` up to `e` (not included), within the run's limits.
    fn range_list(&mut self, s: i128, e: i128, span: Span) -> EResult<HotVal> {
        let count = (e - s).max(0);
        self.vm_check_len(count as u128, span)?;
        self.alloc(count as usize * 16, span)?;
        Ok(HotVal::list((s..e).map(rt::int_val).collect()))
    }

    /// A method of a range value ([`HotVal::range`]): `start`, `end`, `contains`, `is_empty`
    /// answer from the bounds; any other method runs on the range's items, for an integer range
    /// (`(0..n).map(..)`), and fails for a float range.
    #[cold]
    #[inline(never)]
    fn range_method(
        &mut self,
        recv: RtVal<B>,
        method: &str,
        args: Vec<RtVal<B>>,
        turbofish: Option<&str>,
        outside_ok: Option<&Cell<u64>>,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let h = recv.as_hot().expect("a range is data");
        let (start, end, inclusive) = h.as_range().expect("a range");
        let (start, end) = (start.clone(), end.clone());
        // `a < b` and `a <= b` as `PartialOrd` answers them: a NaN is neither.
        let cmp = |a: &HotVal, b: &HotVal| -> Option<std::cmp::Ordering> {
            match (a.int_value(), b.int_value()) {
                (Some(x), Some(y)) => Some(x.cmp(&y)),
                _ => a.as_float()?.partial_cmp(&b.as_float()?),
            }
        };
        let lt = |a: &HotVal, b: &HotVal| cmp(a, b) == Some(std::cmp::Ordering::Less);
        let le = |a: &HotVal, b: &HotVal| {
            matches!(
                cmp(a, b),
                Some(std::cmp::Ordering::Less | std::cmp::Ordering::Equal)
            )
        };
        let float = matches!(start, HotVal::Float(_));
        match method {
            "start" if args.is_empty() => return Ok(RtVal::Data(start)),
            "end" if args.is_empty() => return Ok(RtVal::Data(end)),
            "clone" if args.is_empty() => return Ok(recv),
            "is_empty" if args.is_empty() => {
                let empty = if inclusive {
                    !le(&start, &end)
                } else {
                    !lt(&start, &end)
                };
                return Ok(RtVal::Data(HotVal::Bool(empty)));
            }
            "contains" if args.len() == 1 => {
                let x = match args[0].as_hot() {
                    Some(x @ HotVal::Float(_)) if float => x,
                    Some(x) if !float && x.int_value().is_some() => x,
                    _ => {
                        let want = if float { "a float" } else { "an integer" };
                        return self
                            .fail(span, format!("`.contains()` of this range expects {want}"));
                    }
                };
                let inside = le(&start, x) && if inclusive { le(x, &end) } else { lt(x, &end) };
                return Ok(RtVal::Data(HotVal::Bool(inside)));
            }
            _ => {}
        }
        let (Some(s), Some(e)) = (start.int_value(), end.int_value()) else {
            return self.fail(
                span,
                format!("unknown method `.{method}()` on a float range"),
            );
        };
        let e = e + i128::from(inclusive);
        // `count()` of a range is its length (as Rust's is), without stepping through it.
        if matches!(method, "len" | "count") && args.is_empty() {
            return match HotVal::from_i128((e - s).max(0)) {
                Some(n) => Ok(RtVal::Data(n)),
                None => self.fail(span, "the range is too long for its length to be a number"),
            };
        }
        let list = self.range_list(s, e, span)?;
        self.method_at(RtVal::Data(list), method, args, turbofish, outside_ok, span)
    }

    /// `cx.spawn(async move |cx| ..)` (`window` false) or `window.spawn(cx, async move |cx| ..)`:
    /// a task, not yet running (`.detach()` hands it to the backend).
    fn spawn_task(
        &mut self,
        mut args: Vec<RtVal<B>>,
        window: bool,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let usage = if window {
            "`window.spawn(cx, async move |cx| ..)`"
        } else {
            "`cx.spawn(async move |cx| ..)`"
        };
        let want = if window { 2 } else { 1 };
        if args.len() != want {
            return self.fail(span, format!("{usage} expects {want} argument(s)"));
        }
        let entry = args.pop().expect("checked above");
        let RtVal::Closure(c) = entry else {
            return self.fail(
                span,
                format!(
                    "{usage} expects an async closure, got {}",
                    entry.kind_name()
                ),
            );
        };
        if c.inner.proto.is_async {
            return self.fail(
                span,
                format!("{usage} takes an async closure, not a future: write `async move |cx| ..`"),
            );
        }
        match c.arity() {
            1 => {}
            2 => {
                return self.fail(
                    span,
                    "a spawn closure that takes the view's handle (`async move |this, cx| ..`, \
                     from `Context<T>`) is not supported in a hot view: spawn from `&mut App` \
                     with `async move |cx| ..` and update keyed state inside",
                )
            }
            n => {
                return self.fail(
                    span,
                    format!("{usage}: the closure takes the async context only, not {n} arguments"),
                )
            }
        }
        if window && self.window.is_none() {
            return self.fail(
                span,
                "`window.spawn` needs the window: call it where `window` is",
            );
        }
        // The one place a task is made: its engine's live count and its chain are checked here.
        let chain = if self.task { self.task_chain } else { 0 };
        if chain >= self.limits.max_task_chain {
            return Err(self.limit(HotEvalError::TaskChainExceeded {
                span,
                max: self.limits.max_task_chain,
            }));
        }
        let live = c.inner.module.engine().map(|s| s.live_tasks.clone());
        if live
            .as_ref()
            .is_some_and(|n| n.get() >= self.limits.max_live_tasks)
        {
            return Err(self.limit(HotEvalError::LiveTaskLimitExceeded {
                span,
                max: self.limits.max_live_tasks,
            }));
        }
        let task = coro::HotTask::new(c, window, span, chain, live);
        self.alloc(128, span)?;
        Ok(RtVal::Data(HotVal::opaque(coro::TaskHandle(Rc::new(
            RefCell::new(Some(task)),
        )))))
    }

    /// `task.detach()`: hands the task to the backend's executor.
    fn detach_task(&mut self, handle: &coro::TaskHandle<B>, span: Span) -> EResult<RtVal<B>> {
        let Some(task) = handle.0.borrow_mut().take() else {
            return self.fail(span, "this task was already detached");
        };
        let mut ctx = self.ctx_now();
        let backend = ctx.backend;
        let out = backend.spawn(task, &mut ctx);
        drop(ctx);
        out.map_err(|m| Flow::Err(self.mk_diag(span, m, None)))?;
        Ok(RtVal::Data(HotVal::Unit))
    }

    /// `cx.update(|cx| ..)` (an async app context) or `cx.update(|window, cx| ..)` (an async
    /// window context, whose answer is a `Result`): runs the closure in this run's context.
    fn cx_update(&mut self, mut args: Vec<RtVal<B>>, span: Span) -> EResult<RtVal<B>> {
        let f = args.pop().expect("one argument");
        let RtVal::Closure(c) = &f else {
            return self.fail(
                span,
                format!("`cx.update` expects a closure, got {}", f.kind_name()),
            );
        };
        match c.arity() {
            1 => self.call_rt_closure(f, vec![RtVal::Cx], span),
            2 => {
                if self.window.is_none() {
                    return self.fail(
                        span,
                        "`cx.update(|window, cx| ..)` needs a window context (`window.spawn`)",
                    );
                }
                let v = self.call_rt_closure(f, vec![RtVal::Window, RtVal::Cx], span)?;
                Ok(rt_ok(v))
            }
            n => self.fail(
                span,
                format!("`cx.update` takes a closure of 1 or 2 arguments, not {n}"),
            ),
        }
    }

    /// `Option::take`, `replace` and `insert` on the option `old`, a copy of the one in the
    /// frame's local `desc.recv_local`, where the changed one goes. (`insert` gives the value:
    /// uses of the place it returns are rewritten, see `compiler::alias`.)
    fn option_edit(
        &mut self,
        old: RtVal<B>,
        desc: &crate::compiler::MethodDesc,
        args: Vec<RtVal<B>>,
        base: usize,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let slot = desc.recv_local;
        if slot.is_none() && !desc.recv_temp {
            return self.fail(
                span,
                format!(
                    "`.{}()` changes an `Option`: call it on a variable, field or list element, \
                     so the change is kept",
                    desc.name
                ),
            );
        }
        // Filled only when empty: the value there otherwise.
        let filling = matches!(&*desc.name, "get_or_insert" | "get_or_insert_with");
        if filling && !matches!(&old, RtVal::Data(HotVal::Opt(None)) | RtVal::Opt(None)) {
            return Ok(match old {
                RtVal::Data(HotVal::Opt(Some(v))) => RtVal::Data(*v),
                RtVal::Opt(Some(v)) => *v,
                other => other,
            });
        }
        let mut arg = args.into_iter().next();
        if &*desc.name == "get_or_insert_with" {
            let Some(f) = arg.take() else {
                return self.fail(span, "`.get_or_insert_with()` expects a closure");
            };
            arg = Some(self.call_rt_closure(f, Vec::new(), span)?);
        }
        let out = match &arg {
            // An element cannot be copied out: it is in the option.
            Some(v) if filling || &*desc.name == "insert" => {
                v.try_clone().unwrap_or(RtVal::Data(HotVal::Unit))
            }
            _ => old,
        };
        let new = rt::pack_opt(arg);
        self.nest_rt(&new, 0, false, span)?;
        if let Some(slot) = slot {
            match &mut self.stack[base + slot as usize] {
                Slot::Cell(c) => *c.borrow_mut() = new,
                at => *at = Slot::from_rt(new),
            }
        }
        Ok(out)
    }

    /// A mutating method (`push`, `pop`, `extend`, `push_str`, `retain`, `sort_by_key`) on a
    /// local, updated in place.
    fn mut_method(
        &mut self,
        at: usize,
        method: &str,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let args = if method == "drain" {
            args
        } else {
            self.unrange(args, span)?
        };
        // The local is changed as an `RtVal` where it stands, then put back in its plain form.
        self.stack[at].rt_mut();
        let out = self.mut_method_rt(at, method, args, span);
        self.stack[at].normalize();
        out
    }

    /// Before `items` go into the list in local `at` (a push or an extend; none for a pop):
    /// refuses an item that would make the list deeper than the limit, and returns how deep the
    /// list will be when it is plain data, so [`Vm::remember_receiver`] can keep its depth known
    /// after it changes (the change moves it to a new allocation when its depth was known).
    fn nest_receiver(&mut self, at: usize, items: &[RtVal<B>], span: Span) -> EResult<Option<u32>> {
        let mut deepest = 0;
        for item in items {
            deepest = deepest.max(self.nest_rt(item, 1, false, span)? + 1);
        }
        let list = match self.stack[at].other() {
            Some(RtVal::Data(h @ HotVal::List(_))) => h.clone(),
            _ => return Ok(None),
        };
        let now = self.nest_hot(&list, 0, false, span)?;
        Ok(Some(now.max(deepest)))
    }

    /// Remembers the depth [`Vm::nest_receiver`] worked out for the list in local `at`.
    fn remember_receiver(&mut self, at: usize, depth: Option<u32>) {
        if let (Some(d), Some(RtVal::Data(h))) = (depth, self.stack[at].other()) {
            nest::remember(h, d);
        }
    }

    fn mut_method_rt(
        &mut self,
        at: usize,
        method: &str,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<RtVal<B>> {
        let grow = |vm: &Self, items: usize, bytes: usize| -> EResult<()> {
            match vm.stack[at].other().expect("boxed") {
                RtVal::Data(HotVal::List(v)) => {
                    vm.vm_check_len(v.len() as u128 + items as u128, span)
                }
                RtVal::List(v) => vm.vm_check_len(v.len() as u128 + items as u128, span),
                RtVal::Data(HotVal::Str(s)) => {
                    vm.vm_check_str(s.len() as u128 + bytes as u128, span)
                }
                _ => Ok(()),
            }
        };
        let unit = RtVal::Data(HotVal::Unit);
        match method {
            "len" | "is_empty" => {
                if let Some(RtVal::List(items)) = self.stack[at].other() {
                    let n = items.len();
                    return Ok(RtVal::Data(if method == "len" {
                        HotVal::Int(n as i64)
                    } else {
                        HotVal::Bool(n == 0)
                    }));
                }
                let v = match self.stack[at].try_clone() {
                    Some(v) => v.into_rt(),
                    None => std::mem::replace(self.stack[at].rt_mut(), RtVal::Moved),
                };
                self.method(v, method, args, None, span)
            }
            "push" => {
                let Some(item) = args.into_iter().next() else {
                    return self.fail(span, "`.push()` expects 1 argument");
                };
                let added = match item.as_hot() {
                    Some(HotVal::Char(c)) => c.len_utf8(),
                    Some(HotVal::Str(a)) => a.len(),
                    _ => 0,
                };
                grow(self, 1, added)?;
                self.alloc(16 + added, span)?;
                let kept = self.nest_receiver(at, std::slice::from_ref(&item), span)?;
                let slot = self.stack[at].rt_mut();
                let bad = match slot {
                    RtVal::Data(HotVal::List(v)) => {
                        match item.into_hot() {
                            Ok(h) => nest::list_mut(v).push(h),
                            Err(r) => {
                                let mut mixed: Vec<RtVal<B>> = nest::list_items(std::mem::take(v))
                                    .into_iter()
                                    .map(RtVal::Data)
                                    .collect();
                                mixed.push(r);
                                *slot = RtVal::List(mixed);
                            }
                        }
                        None
                    }
                    RtVal::List(v) => {
                        v.push(item);
                        None
                    }
                    RtVal::Data(HotVal::Str(s)) => {
                        let mut next = s.to_string();
                        match item.as_hot() {
                            Some(HotVal::Char(c)) => next.push(*c),
                            Some(HotVal::Str(a)) => next.push_str(a),
                            _ => return self.fail(span, "`.push()` on string expects char"),
                        }
                        *s = Rc::from(next);
                        None
                    }
                    other => Some(other.kind_name()),
                };
                match bad {
                    Some(kind) => self.fail(
                        span,
                        format!("`.push()` expects a list or string, got {kind}"),
                    ),
                    None => {
                        self.remember_receiver(at, kept);
                        Ok(unit)
                    }
                }
            }
            "push_str" => {
                let Some(suffix) = args.first().and_then(RtVal::as_str).map(str::to_string) else {
                    return self.fail(span, "`.push_str()` expects &str");
                };
                grow(self, 0, suffix.len())?;
                self.alloc(suffix.len(), span)?;
                match self.stack[at].rt_mut() {
                    RtVal::Data(HotVal::Str(s)) => {
                        let mut next = String::with_capacity(s.len() + suffix.len());
                        next.push_str(s);
                        next.push_str(&suffix);
                        *s = Rc::from(next);
                        Ok(unit)
                    }
                    other => {
                        let kind = other.kind_name();
                        self.fail(span, format!("`.push_str()` expects a string, got {kind}"))
                    }
                }
            }
            "extend" => {
                let Some(extra) = args.into_iter().next().and_then(rt::into_rt_vec) else {
                    return self.fail(span, "`.extend()` expects an iterable");
                };
                grow(self, extra.len(), 0)?;
                self.alloc(extra.len() * 16, span)?;
                let kept = self.nest_receiver(at, &extra, span)?;
                let slot = self.stack[at].rt_mut();
                let bad = match slot {
                    RtVal::Data(HotVal::List(v)) => {
                        if extra.iter().all(RtVal::is_data) {
                            let m = nest::list_mut(v);
                            m.extend(extra.into_iter().filter_map(|x| x.into_hot().ok()));
                        } else {
                            let mut mixed: Vec<RtVal<B>> = nest::list_items(std::mem::take(v))
                                .into_iter()
                                .map(RtVal::Data)
                                .collect();
                            mixed.extend(extra);
                            *slot = RtVal::List(mixed);
                        }
                        None
                    }
                    RtVal::List(v) => {
                        v.extend(extra);
                        None
                    }
                    other => Some(other.kind_name()),
                };
                match bad {
                    Some(kind) => {
                        self.fail(span, format!("`.extend()` expects a list, got {kind}"))
                    }
                    None => {
                        self.remember_receiver(at, kept);
                        Ok(unit)
                    }
                }
            }
            "pop" => {
                let kept = self.nest_receiver(at, &[], span)?;
                let res = match self.stack[at].rt_mut() {
                    RtVal::Data(HotVal::List(v)) => Ok(nest::list_mut(v).pop().map(RtVal::Data)),
                    RtVal::List(v) => Ok(v.pop()),
                    RtVal::Data(HotVal::Str(s)) => {
                        let mut owned = s.to_string();
                        let popped = owned.pop().map(|c| RtVal::Data(HotVal::Char(c)));
                        *s = Rc::from(owned);
                        Ok(popped)
                    }
                    other => Err(other.kind_name()),
                };
                match res {
                    Ok(p) => {
                        self.remember_receiver(at, kept);
                        Ok(rt::pack_opt(p))
                    }
                    Err(kind) => self.fail(
                        span,
                        format!("`.pop()` expects a list or string, got {kind}"),
                    ),
                }
            }
            "retain" | "sort_by_key" => {
                let Some(cl) = args.into_iter().next() else {
                    return self.fail(span, format!("`.{method}()` expects closure"));
                };
                let cur = match self.stack[at].try_clone() {
                    Some(v) => v.into_rt(),
                    None => std::mem::replace(self.stack[at].rt_mut(), RtVal::Moved),
                };
                let Some(items) = rt::into_rt_vec(cur) else {
                    return self.fail(span, format!("`.{method}()` expects a list"));
                };
                let mut keyed: Vec<(HotVal, RtVal<B>)> = Vec::with_capacity(items.len());
                let mut kept = Vec::with_capacity(items.len());
                for item in items {
                    let Some(probe) = item.try_clone() else {
                        return self.fail(span, format!("`.{method}()` items must be cloneable"));
                    };
                    let Some(c) = cl.try_clone() else {
                        return self.fail(
                            span,
                            format!("`.{method}()` closure must be callable repeatedly"),
                        );
                    };
                    let r = self.call_rt_closure(c, vec![probe], span)?;
                    if method == "retain" {
                        if r.as_bool().unwrap_or(false) {
                            kept.push(item);
                        }
                    } else {
                        let key = r.into_hot().map_err(|o| {
                            Flow::Err(self.mk_diag(
                                span,
                                format!("`.sort_by_key()` key must be data, got {}", o.kind_name()),
                                None,
                            ))
                        })?;
                        keyed.push((key, item));
                    }
                }
                if method == "sort_by_key" {
                    let (keys, items): (Vec<HotVal>, Vec<RtVal<B>>) = keyed.into_iter().unzip();
                    let order = self.order_of(&keys, "sort_by_key", span)?;
                    kept = edit::permute(items, &order);
                }
                let list = rt::pack_list(kept);
                self.nest_rt(&list, 0, true, span)?;
                self.stack[at] = Slot::from_rt(list);
                Ok(unit)
            }
            _ if edit::EDIT_METHODS.contains(&method) && self.editable(at) => {
                self.edit_method(at, method, args, span)
            }
            // Anything else that is not a list or string takes the method as any value does
            // (an `Ordering`'s `.reverse()`, a host value's `.clear()`).
            _ if edit::EDIT_METHODS.contains(&method) => {
                let v = match self.stack[at].try_clone() {
                    Some(v) => v.into_rt(),
                    None => std::mem::replace(self.stack[at].rt_mut(), RtVal::Moved),
                };
                self.method(v, method, args, None, span)
            }
            _ => self.fail(span, format!("unknown method `.{method}()`")),
        }
    }

    // ---- patterns ----

    fn const_pattern_value(
        &mut self,
        module: &Rc<VmModule>,
        segs: &[String],
    ) -> EResult<Option<HotVal>> {
        if let Some(v) = edit::ordering_const(segs) {
            return Ok(Some(v));
        }
        if let Some(v) = prim_const(module, segs) {
            return Ok(v.ok());
        }
        let v = match self.linked_const(module, segs, Span::default()) {
            Ok(ConstOut::Found(PathOut::Value(v))) => Some(v),
            Ok(ConstOut::Found(PathOut::Frame(m, p))) => {
                self.run_fn_nested(m, p, Span::default()).ok()
            }
            _ => None,
        };
        Ok(v.and_then(|v| v.into_hot().ok()))
    }

    /// Whether `val` matches `pat`, binding what it names; `span` is the `match`'s, for a limit
    /// a comparison with a constant trips.
    fn bind_pat(
        &mut self,
        span: Span,
        module: &Rc<VmModule>,
        base: usize,
        pat: &Pat,
        val: RtVal<B>,
    ) -> EResult<bool> {
        Ok(match pat {
            Pat::Wild | Pat::Rest => true,
            Pat::Const(segs) => {
                let cv = self.const_pattern_value(module, segs)?;
                cv.is_some_and(|cv| val.as_hot().is_some_and(|b| &cv == b))
            }
            Pat::BindOrPath(slot, segs) => {
                let named = match link::value(module, segs) {
                    link::ValueLink::Value(v) => Some(v),
                    link::ValueLink::Const(owner, path) => {
                        self.const_pattern_value(&owner, &path)?
                    }
                    _ => None,
                };
                match named {
                    Some(HotVal::Enum {
                        ty,
                        variant,
                        fields: EnumFields::Unit,
                    }) => matches!(
                        val.as_hot(),
                        Some(HotVal::Enum { ty: t, variant: v, fields: EnumFields::Unit })
                            if **v == *variant && (t.is_empty() || ty.is_empty() || **t == *ty)
                    ),
                    Some(cv) => match val.as_hot() {
                        Some(b) => self.walk_counted(span, |n| deep::eq(&cv, b, n))?,
                        None => false,
                    },
                    // A bare `None` that no import names is `Option::None`, never a binding.
                    None if segs.len() == 1 && segs[0] == "None" => {
                        matches!(val, RtVal::Opt(None) | RtVal::Data(HotVal::Opt(None)))
                    }
                    None => {
                        self.stack[base + *slot as usize] = Slot::from_rt(val);
                        true
                    }
                }
            }
            Pat::Bind(slot, sub) => {
                if let Some(sub) = sub {
                    let Some(probe) = val.try_clone() else {
                        return Ok(false);
                    };
                    if !self.bind_pat(span, module, base, sub, probe)? {
                        return Ok(false);
                    }
                }
                self.stack[base + *slot as usize] = Slot::from_rt(val);
                true
            }
            Pat::Lit(l) => val.as_hot().is_some_and(|h| h == l),
            Pat::Or(cases) => {
                for c in cases {
                    let Some(probe) = val.try_clone() else {
                        return Ok(false);
                    };
                    if self.bind_pat(span, module, base, c, probe)? {
                        return Ok(true);
                    }
                }
                false
            }
            Pat::Range(lo, hi, inclusive) => {
                let Some(h) = val.as_hot() else {
                    return Ok(false);
                };
                let lo_ok = lo.as_ref().is_none_or(|l| h >= l);
                let hi_ok = hi
                    .as_ref()
                    .is_none_or(|u| if *inclusive { h <= u } else { h < u });
                lo_ok && hi_ok
            }
            Pat::Tuple(ps) => match rt::into_rt_tuple(val) {
                Some(items) => self.bind_seq(span, module, base, ps, items)?,
                None => false,
            },
            Pat::Slice(ps) => match rt::into_rt_vec(val) {
                Some(items) => self.bind_seq(span, module, base, ps, items)?,
                None => false,
            },
            Pat::Path(segs) => {
                let last = segs.last().map(String::as_str).unwrap_or("");
                if last == "None" && (segs.len() == 1 || segs[segs.len() - 2] == "Option") {
                    return Ok(matches!(
                        val,
                        RtVal::Opt(None) | RtVal::Data(HotVal::Opt(None))
                    ));
                }
                if let Some(HotVal::Enum {
                    ty,
                    variant,
                    fields: EnumFields::Unit,
                }) = val.as_hot()
                {
                    return Ok(self.variant_pat_matches(module, segs, ty, variant));
                }
                if let Some(cv) = self.const_pattern_value(module, segs)? {
                    return match val.as_hot() {
                        Some(b) => self.walk_counted(span, |n| deep::eq(&cv, b, n)),
                        None => Ok(false),
                    };
                }
                let allow = module.outside.host_consts();
                if let Some(cv) = self.backend.host().const_value_in(segs, visible(&allow)) {
                    return match val.as_hot() {
                        Some(b) => self.walk_counted(span, |n| deep::eq(&cv, b, n)),
                        None => Ok(false),
                    };
                }
                if !Self::backend_value_allowed(&module.outside, segs) {
                    return Ok(false);
                }
                if let Some(pv) = self.backend.path_value(segs) {
                    return match (pv.as_hot(), val.as_hot()) {
                        (Some(a), Some(b)) => self.walk_counted(span, |n| deep::eq(a, b, n)),
                        _ => Ok(false),
                    };
                }
                false
            }
            Pat::TupleStruct(path, elems) => {
                if is_option_some(path) {
                    return Ok(match rt::into_rt_opt(val) {
                        Some(Some(inner)) if elems.len() == 1 => {
                            self.bind_pat(span, module, base, &elems[0], inner)?
                        }
                        _ => false,
                    });
                }
                if let RtVal::Data(HotVal::Enum {
                    ty,
                    variant,
                    fields: EnumFields::Tuple(items),
                }) = val
                {
                    if self.variant_pat_matches(module, path, &ty, &variant) {
                        let items = items.into_iter().map(RtVal::Data).collect();
                        return self.bind_seq(span, module, base, elems, items);
                    }
                }
                false
            }
            Pat::Struct(path, fields) => {
                let last = path.last().map(String::as_str).unwrap_or("");
                let found: Option<Vec<(Rc<str>, HotVal)>> = match val {
                    RtVal::Data(HotVal::Struct(st)) => {
                        if !st.name.is_empty() && &*st.name != last {
                            // A struct imported under another name (`use a::Order as O;`).
                            let renamed = matches!(
                                link::type_path(module, path),
                                link::TypeLink::Struct { name, .. } if name == st.name
                            );
                            if !renamed {
                                return Ok(false);
                            }
                        }
                        Some(st.fields.clone())
                    }
                    RtVal::Data(HotVal::Enum {
                        ty,
                        variant,
                        fields: EnumFields::Named(sf),
                    }) => {
                        if !self.variant_pat_matches(module, path, &ty, &variant) {
                            return Ok(false);
                        }
                        Some(sf)
                    }
                    _ => None,
                };
                let Some(sf) = found else {
                    return Ok(false);
                };
                for (fname, fpat) in fields {
                    let Some((_, fv)) = sf.iter().find(|(k, _)| k == fname) else {
                        return Ok(false);
                    };
                    if !self.bind_pat(span, module, base, fpat, RtVal::Data(fv.clone()))? {
                        return Ok(false);
                    }
                }
                true
            }
        })
    }

    /// Whether the pattern path `path` names variant `variant` of enum `ty`. The path's own
    /// names decide when they match; an imported name (`use Status as State;`,
    /// `use Status::Ready as R;`) is resolved.
    fn variant_pat_matches(
        &self,
        module: &Rc<VmModule>,
        path: &[String],
        ty: &str,
        variant: &str,
    ) -> bool {
        let last = path.last().map(String::as_str).unwrap_or("");
        let written_ty = (path.len() >= 2).then(|| path[path.len() - 2].as_str());
        let names_match = last == variant && written_ty.is_none_or(|t| ty.is_empty() || t == ty);
        if names_match {
            return true;
        }
        // Another variant of the same enum, written plainly: no need to resolve.
        if written_ty == Some(ty)
            || (written_ty.is_none() && last != variant && !self.imports(module, last))
        {
            return false;
        }
        matches!(
            link::type_path(module, path),
            link::TypeLink::Variant { ty: t, variant: v } if (ty.is_empty() || *t == *ty) && *v == *variant
        )
    }

    /// Whether `module` brings `name` in with a `use` (not a glob).
    fn imports(&self, module: &Rc<VmModule>, name: &str) -> bool {
        module.scope.uses().contains_key(name)
    }

    fn bind_seq(
        &mut self,
        span: Span,
        module: &Rc<VmModule>,
        base: usize,
        pats: &[Pat],
        items: Vec<RtVal<B>>,
    ) -> EResult<bool> {
        let rest = pats.iter().position(|p| matches!(p, Pat::Rest));
        match rest {
            None => {
                if pats.len() != items.len() {
                    return Ok(false);
                }
                for (p, it) in pats.iter().zip(items) {
                    if !self.bind_pat(span, module, base, p, it)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Some(pos) => {
                let (prefix, suffix) = (&pats[..pos], &pats[pos + 1..]);
                if items.len() < prefix.len() + suffix.len() {
                    return Ok(false);
                }
                let mut it = items.into_iter();
                for p in prefix {
                    let v = it.next().expect("length checked");
                    if !self.bind_pat(span, module, base, p, v)? {
                        return Ok(false);
                    }
                }
                let skip = it.len() - suffix.len();
                for _ in 0..skip {
                    it.next();
                }
                for p in suffix {
                    let v = it.next().expect("length checked");
                    if !self.bind_pat(span, module, base, p, v)? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
        }
    }
}

/// The hint for a path whose first segment `name` a `use` imports from `path`, which names
/// nothing loaded.
/// The message and hint for a path nothing answered: when the host has items with the same last
/// segment under another qualifier, the message names them.
fn unknown_item(what: &str, shown: &str, near: &[String]) -> (String, Option<String>) {
    if near.is_empty() {
        return (format!("unknown {what} `{shown}`"), None);
    }
    let has = near
        .iter()
        .map(|p| format!("`{p}`"))
        .collect::<Vec<_>>()
        .join(", ");
    (
        format!("unknown {what} `{shown}`; the host has {has}"),
        Some(format!(
            "a host item answers a qualified path only under its own qualifier: write its \
             path, or register `{shown}`"
        )),
    )
}

/// The diagnostic for a path several host items agree with.
fn ambiguous_host(what: &str, path: &[String], paths: &[String]) -> String {
    let all = paths
        .iter()
        .map(|p| format!("`{p}`"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "`{}` is ambiguous: the host has a {what} at each of {all}; write more of its path",
        path.join("::")
    )
}

fn join_hints(a: Option<String>, b: Option<String>) -> Option<String> {
    match (a, b) {
        (Some(a), Some(b)) => Some(format!("{a}; {b}")),
        (a, b) => a.or(b),
    }
}

/// The hint for a path that stands for `path` outside the engine (`written` is the part of
/// the path as written that a `use` brought in: a name the module imports, or a path through a
/// module that re-exports it).
/// The paths the backend is asked for an imported name that stands for `path` (written with
/// `written` segments): `path`, then without its leading segments, down to `written` segments.
/// For a path into an engine module (one that is loaded, or `crate`, `self`, `super`), `path`
/// alone.
fn backend_candidates<'p>(
    module: &VmModule,
    path: &'p [String],
    written: usize,
) -> impl Iterator<Item = &'p [String]> {
    let into_engine = path.first().is_some_and(|root| engine_root(module, root));
    let shortest = if into_engine {
        path.len()
    } else {
        written.clamp(1, path.len().max(1))
    };
    (0..=path.len().saturating_sub(shortest)).map(move |skip| &path[skip..])
}

/// Whether `root` names a module of the engine (loaded now), or is `crate`, `self` or `super`.
fn engine_root(module: &VmModule, root: &str) -> bool {
    matches!(root, "crate" | "self" | "super")
        || module
            .engine()
            .is_some_and(|s| s.modules.borrow().contains_key(root))
}

/// Whether the `::`-joined `joined` is `segs`.
fn path_is(joined: &str, segs: &[String]) -> bool {
    let mut parts = joined.split("::");
    segs.iter().all(|s| parts.next() == Some(s.as_str())) && parts.next().is_none()
}

fn import_hint(written: &str, path: &str) -> String {
    let root = path.split("::").next().unwrap_or(path);
    let what = if written.contains("::") {
        "stands for"
    } else {
        "is imported from"
    };
    format!(
        "`{written}` {what} `{path}`, and no module `{root}` is loaded: upsert it (or register \
         the host item)"
    )
}

/// How the host answered a path ([`Vm::path_value`]), kept at the path's site.
enum ValueRoute {
    /// A host table const or a unit variant: the value itself.
    Value(HotVal),
    /// The backend's own path, asked again each time.
    Backend(Rc<[String]>),
}

/// How the host answered a call nothing in the engine answers ([`Vm::resolve_call`]), kept at
/// the call site.
enum CallRoute<B: UiBackend> {
    /// A host table function.
    Host(crate::backend::HostFn<B>),
    /// The backend's function (or an enum variant) at this path.
    Backend(Rc<[String]>),
}

/// What a const path names (see `Vm::linked_const`).
enum ConstOut<B: UiBackend> {
    Found(PathOut<B>),
    /// The path goes into the engine and does not resolve: why.
    Failed(String),
    /// Nothing in the engine: how the host is asked for it.
    Unknown(link::Outside),
}

enum PathOut<B: UiBackend> {
    Value(RtVal<B>),
    Frame(Rc<VmModule>, Rc<Proto>),
}

enum CallOut<B: UiBackend> {
    Value(RtVal<B>),
    Fn(Rc<VmModule>, Rc<Proto>, Vec<RtVal<B>>),
    Closure(Rc<HotClosure<B>>, Vec<RtVal<B>>),
}

impl<'a, B: UiBackend> Runtime<'a, B> for Vm<'a, B> {
    fn backend(&self) -> &'a B {
        self.backend
    }

    fn ctx(&mut self) -> HostCtx<'_, B> {
        self.ctx_now()
    }

    fn slots(&mut self) -> Option<&mut HotSlots<B::Element>> {
        self.slots.as_deref_mut()
    }

    fn notified(&mut self) -> &mut bool {
        &mut self.notified
    }

    fn diag(&self, span: Span, msg: impl Into<String>, hint: Option<String>) -> HotDiagnostic {
        self.mk_diag(span, msg, hint)
    }

    fn check_len(&self, len: u128, span: Span) -> EResult<()> {
        self.vm_check_len(len, span)
    }

    fn check_str(&self, len: u128, span: Span) -> EResult<()> {
        self.vm_check_str(len, span)
    }

    fn text_value(&self) -> Bounded {
        Vm::text_value(self)
    }

    fn text_preview(&self) -> Bounded {
        Bounded::preview(self.limits.max_string_bytes, u64::from(self.fuel))
    }

    fn text_finish(
        &mut self,
        out: Bounded,
        stopped: Result<(), Stop>,
        span: Span,
    ) -> EResult<String> {
        Vm::text_finish(self, out, stopped, span)
    }

    fn alloc_bytes(&mut self, bytes: usize, span: Span) -> EResult<()> {
        self.alloc(bytes, span)
    }

    fn eq_counted(&mut self, a: &HotVal, b: &HotVal, span: Span) -> EResult<bool> {
        self.walk_counted(span, |n| deep::eq(a, b, n))
    }

    fn charge(&mut self, ops: u64, span: Span) -> EResult<()> {
        self.spend(ops, span)
    }

    fn invoke_closure_tracking_first(
        &mut self,
        closure: &HotClosure<B>,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<(RtVal<B>, Option<RtVal<B>>)> {
        self.run_closure_nested(closure, args, span)
    }

    fn migrate_state(&self, value: &HotVal) -> Result<Option<HotVal>, String> {
        let Some(shared) = self.frames.last().and_then(|f| f.module.engine()) else {
            return Ok(None);
        };
        let types = shared.types.borrow();
        types.migrate_checked(value)
    }

    fn report(&self, diag: HotDiagnostic) {
        if let Some(f) = self.frames.last() {
            f.module.record_error(&diag);
        }
    }

    fn outside_allows(&self, item: OutsideItem<'_>) -> bool {
        Vm::outside_allows(self, item)
    }

    fn context_allows(&self, window: bool, method: &str) -> bool {
        Vm::context_allows(self, window, method)
    }

    fn outside_filtered(&self) -> bool {
        self.frames
            .last()
            .is_some_and(|f| f.module.outside.gen() != 0)
    }
}

fn lit_value(l: &LitIr) -> HotVal {
    l.value()
}

/// `?`: `Ok(Ok(inner))` continues, `Ok(Err(value))` returns `value`, `Err(kind)` is a type error.
/// A constant of a primitive type (`u8::MAX`, `f64::NAN`, `std::f64::consts::PI`), written
/// out or through a `use` of the module (`use std::f64::consts::PI;`, `use std::f64::consts;`).
fn prim_const(module: &VmModule, segs: &[String]) -> Option<Result<HotVal, String>> {
    let direct = |segs: &[String]| rt::int_type_const(segs).or_else(|| rt::float_type_const(segs));
    if let Some(v) = direct(segs) {
        return Some(v);
    }
    let full = module.scope.uses().get(segs.first()?)?;
    let mut path = full.clone();
    path.extend(segs[1..].iter().cloned());
    direct(&path)
}

fn try_value<B: UiBackend>(v: RtVal<B>) -> Result<Result<RtVal<B>, RtVal<B>>, &'static str> {
    match v {
        RtVal::Opt(Some(v)) => Ok(Ok(*v)),
        RtVal::Opt(None) | RtVal::Data(HotVal::Opt(None)) => Ok(Err(RtVal::Data(HotVal::none()))),
        RtVal::Data(HotVal::Opt(Some(v))) => Ok(Ok(RtVal::Data(*v))),
        RtVal::Data(HotVal::Enum {
            variant,
            fields: EnumFields::Tuple(mut items),
            ..
        }) if &*variant == "Ok" && items.len() == 1 => Ok(Ok(RtVal::Data(items.remove(0)))),
        RtVal::Data(HotVal::Enum {
            ty,
            variant,
            fields,
        }) if &*variant == "Err" => Ok(Err(RtVal::Data(HotVal::Enum {
            ty,
            variant,
            fields,
        }))),
        other => Err(other.kind_name()),
    }
}

/// `Ok(v)`, for plain data (anything else is returned as it is: it cannot sit in a `Result`).
fn rt_ok<B: UiBackend>(v: RtVal<B>) -> RtVal<B> {
    match v.into_hot() {
        Ok(h) => RtVal::Data(HotVal::Enum {
            ty: Rc::from("Result"),
            variant: Rc::from("Ok"),
            fields: EnumFields::Tuple(vec![h]),
        }),
        Err(other) => other,
    }
}

/// Whether a pattern's path is `Option`'s `Some` (`Some`, `Option::Some`,
/// `std::option::Option::Some`), not a variant of the module's own enum named so (`E::Some`).
fn is_option_some(path: &[String]) -> bool {
    let p: Vec<&str> = path.iter().map(String::as_str).collect();
    matches!(
        p.as_slice(),
        ["Some"] | ["Option", "Some"] | ["std" | "core", "option", "Option", "Some"]
    )
}

fn pat_matches_ref<B: UiBackend>(pat: &Pat, val: &RtVal<B>) -> bool {
    match pat {
        Pat::Wild | Pat::Rest | Pat::Bind(_, None) => true,
        Pat::TupleStruct(path, _) if is_option_some(path) => {
            matches!(val, RtVal::Opt(Some(_)) | RtVal::Data(HotVal::Opt(Some(_))))
        }
        Pat::Path(segs)
            if segs.last().map(String::as_str) == Some("None")
                && (segs.len() == 1 || segs[segs.len() - 2] == "Option") =>
        {
            matches!(val, RtVal::Opt(None) | RtVal::Data(HotVal::Opt(None)))
        }
        _ => false,
    }
}

/// The closure a local holds (through its cell when it has one).
fn closure_in<B: UiBackend>(slot: &Slot<B>) -> Option<Rc<HotClosure<B>>> {
    match slot {
        Slot::Other(b) => match &**b {
            RtVal::Closure(c) => Some(c.clone()),
            _ => None,
        },
        Slot::Cell(c) => match &*c.borrow() {
            RtVal::Closure(c) => Some(c.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// Runs function `ir` of `module` as one render pass and returns its value.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_fn<B: UiBackend>(
    backend: &B,
    module: &Rc<VmModule>,
    ir: &Arc<HotFnIr>,
    args: Vec<RtVal<B>>,
    slots: Option<&mut HotSlots<B::Element>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<RtVal<B>, HotDiagnostic> {
    let proto = module.proto(ir)?;
    let mut vm = Vm::new(
        backend,
        module.limits(),
        FuelKind::Render,
        module.file.clone(),
        slots,
        window,
        cx,
    );
    let argc = args.len();
    if argc != proto.nparams as usize {
        let d = vm.mk_diag(
            ir.span,
            format!(
                "hot function signature changed: compiled caller passed {} args, source now has {}",
                argc, proto.nparams
            ),
            Some("Recompile once after changing a #[hot_ui] function's parameters.".into()),
        );
        vm.finish();
        return Err(d);
    }
    if args.iter().any(|a| matches!(a, RtVal::MutRef(_))) {
        vm.arg_places = ArgPlaces::Adopt;
    }
    vm.push_all(args);
    let base = 0;
    let extra = vm.adopt(base, argc);
    vm.stack
        .resize_with(base + proto.nslots as usize, || Slot::Data(HotVal::Unit));
    vm.frames.push(Frame {
        proto,
        module: module.clone(),
        base,
        pc: 0,
        iter_base: 0,
        writeback: Vec::new(),
        boundary: true,
        counted: false,
        extra,
    });
    let res = vm.run();
    let res = vm.settle(res);
    let span = vm
        .frames
        .last()
        .map_or(ir.span, |f| f.proto.span_at(f.pc.saturating_sub(1)));
    let file = vm.cur_file();
    vm.finish();
    match res {
        Ok(v) => Ok(v),
        Err(Flow::Err(d)) => Err(user_named(d)),
        Err(Flow::Suspend(_)) => Err(suspended_outside_task(&file, span)),
    }
}

/// `d` with each binding the `&mut` alias pass renamed named as the user wrote it.
fn user_named(mut d: HotDiagnostic) -> HotDiagnostic {
    use crate::compiler::alias::user_names;
    if let std::borrow::Cow::Owned(m) = user_names(&d.message) {
        d.message = m;
    }
    if let Some(std::borrow::Cow::Owned(h)) = d.hint.as_deref().map(user_names) {
        d.hint = Some(h);
    }
    d
}

/// The diagnostic of a host future awaited outside a spawned task (which the VM refuses before
/// it suspends; kept for completeness).
fn suspended_outside_task(file: &Path, span: Span) -> HotDiagnostic {
    HotDiagnostic {
        file: file.to_path_buf(),
        line: span.line,
        col: span.col,
        message: "a host future can only be awaited in a spawned task".into(),
        hint: None,
    }
}

/// Calls a VM closure a host runs (an event handler, or a closure a host call runs at once),
/// as [`closure_run`] describes. A failure not the run's is recorded where the closure's module
/// reports errors and returned as one line.
pub(crate) fn call_closure<B: UiBackend>(
    backend: &B,
    closure: &HotClosure<B>,
    args: Vec<RtVal<B>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<RtVal<B>, String> {
    closure_run(backend, closure, args, window, cx, false)
}

/// Calls a VM closure from a host call of a run, as part of that run (see
/// [`crate::Ctx::call_closure_in_run`]); outside a host call, as [`call_closure`] does.
pub(crate) fn call_closure_in_run<B: UiBackend>(
    backend: &B,
    closure: &HotClosure<B>,
    args: Vec<RtVal<B>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<RtVal<B>, String> {
    closure_run(backend, closure, args, window, cx, true)
}

/// Runs a closure a host calls. Outside a run's host call it has a callback budget of its own,
/// and its failure is recorded as a callback error. Inside one (a container's `|ui| ..`, a
/// `show_index` text closure), it draws on that run's fuel and heap, from its call depth and
/// native stack, so a frame is bounded as a whole however many closures the host runs; running
/// out of either fails the run with its limit diagnostic. Its other failures are the run's
/// failure with `in_run`, and recorded as a callback error (the host gets the message and
/// decides) without.
fn closure_run<B: UiBackend>(
    backend: &B,
    closure: &HotClosure<B>,
    args: Vec<RtVal<B>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
    in_run: bool,
) -> Result<RtVal<B>, String> {
    let c = &closure.inner;
    let module = c.module.clone();
    let span = c.proto.span;
    let link = nested::current();
    let mut vm = Vm::new(
        backend,
        module.limits(),
        link.map_or(FuelKind::Callback, |l| l.kind),
        module.file.clone(),
        None,
        window,
        cx,
    );
    if let Some(l) = link {
        vm.fuel = l.fuel;
        vm.heap = l.heap;
        vm.depth = l.depth;
        vm.stack_base = l.stack_base;
    }
    if args.iter().any(|a| matches!(a, RtVal::MutRef(_))) {
        vm.arg_places = ArgPlaces::Adopt;
    }
    let res = vm.run_closure_nested(closure, args, span).map(|(v, _)| v);
    let res = vm.settle(res);
    let (fuel, heap) = (vm.fuel, vm.heap);
    let over = fuel == 0 || heap > vm.limits.max_heap_bytes as u128;
    vm.finish();
    let d = match res {
        Ok(v) => {
            if let Some(l) = link {
                nested::nested_done(l, fuel, heap, None);
            }
            return Ok(v);
        }
        Err(Flow::Err(d)) => user_named(d),
        Err(Flow::Suspend(_)) => suspended_outside_task(&module.file, span),
    };
    let line = d.one_line();
    match link {
        Some(l) if in_run || over => nested::nested_done(l, fuel, heap, Some(d)),
        Some(l) => {
            module.record_error(&d);
            nested::nested_done(l, fuel, heap, None);
        }
        None => module.record_error(&d),
    }
    Err(line)
}

/// The stacks of a suspended task (see [`coro::HotTask`]).
pub(crate) struct Coroutine<B: UiBackend> {
    stack: Vec<Slot<B>>,
    frames: Vec<Frame>,
    iters: Vec<Iter<B>>,
    depth: usize,
}

impl<B: UiBackend> Coroutine<B> {
    fn empty() -> Self {
        Coroutine {
            stack: Vec::new(),
            frames: Vec::new(),
            iters: Vec::new(),
            depth: 0,
        }
    }

    /// Trades stacks with the run `vm`.
    fn swap(&mut self, vm: &mut Vm<'_, B>) {
        std::mem::swap(&mut self.stack, &mut vm.stack);
        std::mem::swap(&mut self.frames, &mut vm.frames);
        std::mem::swap(&mut self.iters, &mut vm.iters);
        std::mem::swap(&mut self.depth, &mut vm.depth);
    }
}

/// How a step of a task begins.
pub(crate) enum StepIn<B: UiBackend> {
    /// Call the spawned closure with the async context, then await the future it returns.
    Start(Rc<HotClosure<B>>),
    /// Go on from the `.await` the task is suspended at, with the host future's output.
    Resume(Box<Coroutine<B>>, Result<HotVal, String>),
}

/// How a step of a task ended.
pub(crate) enum StepOut<B: UiBackend> {
    /// Suspended on this host future.
    Wait(Box<Coroutine<B>>, coro::HostFuture),
    /// Finished with this value.
    Done(RtVal<B>),
    /// Failed.
    Failed(HotDiagnostic),
}

/// Runs one step of a spawned task as one callback run (see [`coro::HotTask::resume`]).
pub(crate) fn run_task_step<B: UiBackend>(
    backend: &B,
    module: &Rc<VmModule>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
    step: StepIn<B>,
    span: Span,
    child_chain: u32,
) -> StepOut<B> {
    let mut vm = Vm::new(
        backend,
        module.limits(),
        FuelKind::Callback,
        module.file.clone(),
        None,
        window,
        cx,
    );
    vm.task = true;
    vm.task_chain = child_chain;
    let res = match step {
        StepIn::Start(entry) => vm.start_task(&entry, span),
        StepIn::Resume(mut co, input) => {
            co.swap(&mut vm);
            vm.resume_task(input, span)
        }
    };
    let res = vm.settle(res);
    let out = match res {
        Ok(v) => StepOut::Done(v),
        Err(Flow::Err(d)) => StepOut::Failed(user_named(d)),
        Err(Flow::Suspend(fut)) => {
            let mut co = Box::new(Coroutine::empty());
            co.swap(&mut vm);
            StepOut::Wait(co, fut)
        }
    };
    vm.finish();
    out
}

/// The field `fd` names of plain data, when it has one: a struct's field through its slot when
/// the struct has the cached shape (counted in `hits`), or an opaque host value's field. `None`
/// leaves the read, and its error, to [`Vm::get_field`].
#[inline]
fn data_field<B: UiBackend>(
    backend: &B,
    fd: &crate::compiler::FieldDesc,
    h: &HotVal,
    outside: &Outside,
    hits: &mut u64,
) -> Option<HotVal> {
    match h {
        HotVal::Struct(s) => {
            let f = match &fd.known {
                Some((shape, i)) => s.field_at(shape, *i).cloned(),
                None => None,
            };
            let f = f.or_else(|| {
                let ic = fd.ic.borrow();
                let (shape, i) = ic.as_ref()?;
                s.field_at(shape, *i).cloned()
            })?;
            *hits += 1;
            Some(f)
        }
        // Under an outside filter, [`Vm::get_field`] asks it first.
        HotVal::Opaque(o) if outside.gen() == 0 => backend.opaque_field(o, &fd.name),
        _ => None,
    }
}
