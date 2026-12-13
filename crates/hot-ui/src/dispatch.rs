//! Type-erased runtime dispatch connecting `#[hot_ui]` functions in any module to the
//! consumer's `UiBackend` (installed by `bind_gpui!()`), safely across threads with zero
//! `unsafe`.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use crate::backend::{Ctx, RtVal, UiBackend};
use crate::callback::ErasedCallback;
use crate::diag::HotDiagnostic;
use crate::ir::HotFnIr;
use crate::registry::{HotFnMeta, HotRegistry, ResolvedFn};
use crate::scope::FileScope;
use crate::slots::HotSlots;
use crate::value::HotVal;

/// Cached resolution of one `#[hot_ui]` function: the scope and IR to run, and the
/// last-known-good scope and IR to fall back to.
#[doc(hidden)]
#[derive(Clone)]
pub struct HotFnEntry {
    scope: Arc<FileScope>,
    ir: Arc<HotFnIr>,
    current: bool,
    fallback: Option<(Arc<FileScope>, Arc<HotFnIr>)>,
}

impl HotFnEntry {
    fn new(r: ResolvedFn) -> Self {
        HotFnEntry {
            scope: r.scope,
            ir: r.ir,
            current: r.current,
            fallback: r.fallback,
        }
    }
}

/// Per-callsite thread-local cache keyed by [`HotRegistry::cache_epoch`].
///
/// Eliminates registry read locks, path lookups, and prop serialization on non-reloaded functions
/// even after other files in the workspace have been hot-reloaded.
#[doc(hidden)]
pub struct HotFnCache {
    inner: RefCell<(u64, Option<HotFnEntry>)>,
}

impl Default for HotFnCache {
    fn default() -> Self {
        Self::new()
    }
}

impl HotFnCache {
    /// Creates an empty per-callsite cache.
    pub const fn new() -> Self {
        Self {
            inner: RefCell::new((0, None)),
        }
    }

    /// Returns the cached active IR for `meta`, refreshing from [`HotRegistry`] only when
    /// `cache_epoch` changes.
    #[inline]
    pub fn lookup(&self, meta: &HotFnMeta) -> Option<HotFnEntry> {
        let reg = HotRegistry::global();
        if reg.generation() == 0 {
            return None;
        }
        let epoch = reg.cache_epoch();
        {
            let guard = self.inner.borrow();
            if guard.0 == epoch {
                return guard.1.clone();
            }
        }
        let entry = reg.resolve_fn(meta).map(HotFnEntry::new);
        *self.inner.borrow_mut() = (epoch, entry.clone());
        entry
    }
}

/// One argument passed from a `#[hot_ui]` wrapper into the registered backend runner.
pub enum HotArg<'a, E> {
    /// A plain or opaque value converted via `HotValue` / autoref specialization.
    Value(HotVal),
    /// Named live child elements (`&mut HotSlots<E>`).
    Slots(&'a mut HotSlots<E>),
    /// A type-erased [`crate::HotCallback`] (`Box<ErasedCallback<W, C>>`).
    Callback(Box<dyn Any>),
    /// Placeholder for the `&mut Window` parameter.
    Window,
    /// Placeholder for the `&mut App` / `&mut Cx` parameter.
    Cx,
}

/// Type-erased runner for `(W, C, E)` when a `#[hot_ui]` function takes both `&mut W` and `&mut C`.
pub type RunnerWithWindow<W, C, E> = Arc<
    dyn Fn(&HotFnMeta, Option<HotFnEntry>, Vec<HotArg<'_, E>>, &mut W, &mut C) -> Option<E>
        + Send
        + Sync,
>;

/// Type-erased runner for `(C, E)` when a `#[hot_ui]` function takes `&mut C` without `&mut W`.
pub type RunnerCxOnly<C, E> = Arc<
    dyn Fn(&HotFnMeta, Option<HotFnEntry>, Vec<HotArg<'_, E>>, &mut C) -> Option<E> + Send + Sync,
>;

/// Type-erased runner for pure `(E)` functions taking neither window nor context (unit tests).
pub type RunnerPure<E> =
    Arc<dyn Fn(&HotFnMeta, Option<HotFnEntry>, Vec<HotArg<'_, E>>) -> Option<E> + Send + Sync>;

type RunnerKey = (TypeId, TypeId, TypeId);
type ErasedRunner = Arc<dyn Any + Send + Sync>;
type LocalRunnerCache = (u64, Vec<(RunnerKey, ErasedRunner)>);

static RUNNERS: OnceLock<RwLock<HashMap<RunnerKey, ErasedRunner>>> = OnceLock::new();
static RUNNERS_VER: AtomicU64 = AtomicU64::new(1);

fn runners() -> &'static RwLock<HashMap<RunnerKey, ErasedRunner>> {
    RUNNERS.get_or_init(|| RwLock::new(HashMap::new()))
}

fn lookup_runner_cached<T: 'static + Clone>(key: RunnerKey) -> Option<T> {
    thread_local! {
        static LOCAL_RUNNERS: RefCell<LocalRunnerCache> =
            const { RefCell::new((0, Vec::new())) };
    }
    let ver = RUNNERS_VER.load(Ordering::Acquire);
    LOCAL_RUNNERS.with(|cell| {
        let mut guard = cell.borrow_mut();
        if guard.0 != ver {
            guard.1.clear();
            if let Ok(map) = runners().read() {
                for (&k, v) in map.iter() {
                    guard.1.push((k, v.clone()));
                }
            }
            guard.0 = ver;
        }
        guard
            .1
            .iter()
            .find(|(k, _)| *k == key)
            .and_then(|(_, v)| v.downcast_ref::<T>())
            .cloned()
    })
}

/// Registers the backend runner for `(W, C, E)` (both with-window and cx-only call shapes).
pub fn register_backend_runner<B: UiBackend>(make_backend: impl Fn() -> B + Send + Sync + 'static) {
    let factory = Arc::new(make_backend);

    // 1. Runner with (&mut W, &mut C).
    let f1 = factory.clone();
    let with_win: RunnerWithWindow<B::Window, B::Cx, B::Element> =
        Arc::new(move |meta, entry, args, window, cx| {
            let backend = f1();
            run_with_backend_entry(&backend, meta, entry, args, Some(window), cx)
        });
    let key1 = (
        TypeId::of::<B::Window>(),
        TypeId::of::<B::Cx>(),
        TypeId::of::<B::Element>(),
    );

    // 2. Runner with (&mut C) only (no &mut Window parameter in the #[hot_ui] fn).
    let f2 = factory;
    let cx_only: RunnerCxOnly<B::Cx, B::Element> = Arc::new(move |meta, entry, args, cx| {
        let backend = f2();
        run_with_backend_entry(&backend, meta, entry, args, None, cx)
    });
    let key2 = (
        TypeId::of::<()>(),
        TypeId::of::<B::Cx>(),
        TypeId::of::<B::Element>(),
    );

    if let Ok(mut map) = runners().write() {
        map.insert(key1, Arc::new(with_win));
        map.insert(key2, Arc::new(cx_only));
        RUNNERS_VER.fetch_add(1, Ordering::Release);
    }
}

/// Registers a pure runner for backends whose `Window = ()` and `Cx = ()` (useful in tests).
pub fn register_pure_runner<B: UiBackend<Window = (), Cx = ()>>(
    make_backend: impl Fn() -> B + Send + Sync + 'static,
) {
    let factory = Arc::new(make_backend);
    let pure: RunnerPure<B::Element> = Arc::new(move |meta, entry, args| {
        let backend = factory();
        let mut cx = ();
        run_with_backend_entry(&backend, meta, entry, args, None, &mut cx)
    });
    let key = (
        TypeId::of::<()>(),
        TypeId::of::<()>(),
        TypeId::of::<B::Element>(),
    );
    if let Ok(mut map) = runners().write() {
        map.insert(key, Arc::new(pure));
        RUNNERS_VER.fetch_add(1, Ordering::Release);
    }
}

/// Entry point emitted by `#[hot_ui]` for functions taking `&mut W` and `&mut C`.
#[doc(hidden)]
pub fn try_eval_with_window<W: 'static, C: 'static, E: 'static>(
    meta: &HotFnMeta,
    args: Vec<HotArg<'_, E>>,
    window: &mut W,
    cx: &mut C,
) -> Option<E> {
    if HotRegistry::global().generation() == 0 {
        let _ = HotRegistry::global().resolve_meta(meta);
        return None;
    }
    let key = (TypeId::of::<W>(), TypeId::of::<C>(), TypeId::of::<E>());
    let runner = lookup_runner_cached::<RunnerWithWindow<W, C, E>>(key)?;
    runner(meta, None, args, window, cx)
}

/// Cached entry point emitted by `#[hot_ui]` when the active IR was resolved via [`HotFnCache`].
#[doc(hidden)]
pub fn try_eval_with_window_cached<W: 'static, C: 'static, E: 'static>(
    meta: &HotFnMeta,
    entry: HotFnEntry,
    args: Vec<HotArg<'_, E>>,
    window: &mut W,
    cx: &mut C,
) -> Option<E> {
    let key = (TypeId::of::<W>(), TypeId::of::<C>(), TypeId::of::<E>());
    let runner = lookup_runner_cached::<RunnerWithWindow<W, C, E>>(key)?;
    runner(meta, Some(entry), args, window, cx)
}

/// Entry point emitted by `#[hot_ui]` for functions taking `&mut C` (without `&mut W`).
#[doc(hidden)]
pub fn try_eval_cx_only<C: 'static, E: 'static>(
    meta: &HotFnMeta,
    args: Vec<HotArg<'_, E>>,
    cx: &mut C,
) -> Option<E> {
    if HotRegistry::global().generation() == 0 {
        let _ = HotRegistry::global().resolve_meta(meta);
        return None;
    }
    let key = (TypeId::of::<()>(), TypeId::of::<C>(), TypeId::of::<E>());
    let runner = lookup_runner_cached::<RunnerCxOnly<C, E>>(key)?;
    runner(meta, None, args, cx)
}

/// Cached entry point emitted by `#[hot_ui]` for functions taking `&mut C` only.
#[doc(hidden)]
pub fn try_eval_cx_only_cached<C: 'static, E: 'static>(
    meta: &HotFnMeta,
    entry: HotFnEntry,
    args: Vec<HotArg<'_, E>>,
    cx: &mut C,
) -> Option<E> {
    let key = (TypeId::of::<()>(), TypeId::of::<C>(), TypeId::of::<E>());
    let runner = lookup_runner_cached::<RunnerCxOnly<C, E>>(key)?;
    runner(meta, Some(entry), args, cx)
}

/// Entry point emitted by `#[hot_ui]` for pure functions taking neither window nor context.
#[doc(hidden)]
pub fn try_eval_pure<E: 'static>(meta: &HotFnMeta, args: Vec<HotArg<'_, E>>) -> Option<E> {
    if HotRegistry::global().generation() == 0 {
        let _ = HotRegistry::global().resolve_meta(meta);
        return None;
    }
    let key = (TypeId::of::<()>(), TypeId::of::<()>(), TypeId::of::<E>());
    let runner = lookup_runner_cached::<RunnerPure<E>>(key)?;
    runner(meta, None, args)
}

/// Cached entry point emitted by `#[hot_ui]` for pure functions.
#[doc(hidden)]
pub fn try_eval_pure_cached<E: 'static>(
    meta: &HotFnMeta,
    entry: HotFnEntry,
    args: Vec<HotArg<'_, E>>,
) -> Option<E> {
    let key = (TypeId::of::<()>(), TypeId::of::<()>(), TypeId::of::<E>());
    let runner = lookup_runner_cached::<RunnerPure<E>>(key)?;
    runner(meta, Some(entry), args)
}

/// Executes a `#[hot_ui]` function through `backend` with Last-Known-Good fault recovery.
pub fn run_with_backend<B: UiBackend>(
    backend: &B,
    meta: &HotFnMeta,
    args: Vec<HotArg<'_, B::Element>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Option<B::Element> {
    run_with_backend_entry(backend, meta, None, args, window, cx)
}

fn run_with_backend_entry<B: UiBackend>(
    backend: &B,
    meta: &HotFnMeta,
    entry: Option<HotFnEntry>,
    args: Vec<HotArg<'_, B::Element>>,
    mut window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Option<B::Element> {
    let reg = HotRegistry::global();
    let entry = match entry {
        Some(e) => e,
        None => reg.resolve_fn(meta).map(HotFnEntry::new)?,
    };

    let mut slots_ref: Option<&mut HotSlots<B::Element>> = None;
    let mut rt_args: Vec<RtVal<B>> = Vec::with_capacity(args.len());
    for arg in args {
        match arg {
            HotArg::Value(v) => rt_args.push(RtVal::Data(v)),
            HotArg::Slots(s) => {
                slots_ref = Some(s);
                rt_args.push(RtVal::Slots);
            }
            HotArg::Callback(boxed) => {
                if let Ok(cb) = boxed.downcast::<ErasedCallback<B::Window, B::Cx>>() {
                    rt_args.push(RtVal::Callback(*cb));
                } else {
                    rt_args.push(RtVal::Data(HotVal::Unit));
                }
            }
            HotArg::Window => rt_args.push(RtVal::Window),
            HotArg::Cx => rt_args.push(RtVal::Cx),
        }
    }

    // Only clone args upfront when a last-known-good version exists to retry with.
    let retry_args: Option<Vec<RtVal<B>>> = if entry.fallback.is_some() {
        rt_args.iter().map(RtVal::try_clone).collect()
    } else {
        None
    };
    let slots_before = slots_ref.as_deref().map_or(0, HotSlots::taken_count);
    let file = entry.ir.file.clone();
    let name = entry.ir.name.clone();

    match eval_entry(
        backend,
        &entry.scope,
        &entry.ir,
        rt_args,
        slots_ref.as_deref_mut(),
        window.as_deref_mut(),
        cx,
    ) {
        Ok(el) => {
            reg.clear_runtime_error(&file, &name);
            if entry.current {
                reg.mark_good(&entry.scope, &name);
            }
            Some(el)
        }
        Err(diag) => {
            // Any failure, a limit included, takes this one path: record the diagnostic (printed
            // once per version of the function), then show the last version that rendered, or
            // the compiled function if none did.
            let first = reg.record_quietly(&file, &name, diag.clone());
            let slots_after = slots_ref.as_deref().map_or(0, HotSlots::taken_count);
            // Rendering the last-known-good version is safe even if slots were touched, because
            // the interpreter's `slots.take` never panics.
            let mut shown = None;
            if let (Some((lkg_scope, lkg_ir)), Some(args_copy)) = (entry.fallback, retry_args) {
                if let Ok(el) = eval_entry(
                    backend,
                    &lkg_scope,
                    &lkg_ir,
                    args_copy,
                    slots_ref,
                    window.as_deref_mut(),
                    cx,
                ) {
                    shown = Some(el);
                }
            }
            if first {
                let showing = if shown.is_some() {
                    "showing the last version that rendered"
                } else if slots_before == slots_after {
                    "showing the compiled version"
                } else {
                    "showing the error in place of the view"
                };
                eprintln!("[hot-ui] {} ({showing})", diag.one_line());
            }
            if shown.is_some() {
                return shown;
            }
            // If slots were untouched, return `None` so the caller falls back to the compiled
            // `__hot_cold_<fn>` body with full live slots intact!
            if slots_before == slots_after {
                return None;
            }
            let mut ctx = Ctx {
                window,
                cx,
                backend,
            };
            Some(backend.error_element(&diag, &mut ctx))
        }
    }
}

/// Runs a `#[hot_ui]` function as one render pass on the selected engine (see
/// [`crate::registry::engine`]).
fn eval_entry<B: UiBackend>(
    backend: &B,
    scope: &Arc<FileScope>,
    ir: &Arc<HotFnIr>,
    args: Vec<RtVal<B>>,
    slots: Option<&mut HotSlots<B::Element>>,
    mut window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<B::Element, HotDiagnostic> {
    if crate::registry::engine() == crate::registry::EngineKind::TreeWalker {
        return crate::eval::eval_fn_in_scope(backend, scope, ir, args, slots, window, cx);
    }
    let module = crate::vm::registry_module(scope);
    let mut slots = slots;
    let val = crate::vm::run_fn(
        backend,
        &module,
        ir,
        args,
        slots.as_deref_mut(),
        window.as_deref_mut(),
        cx,
    )?;
    if let Some(slots) = slots.as_deref() {
        let remaining = slots.remaining();
        if !remaining.is_empty() {
            HotRegistry::global().warn_unused_slots(&ir.file, &ir.name, remaining);
        }
    }
    let mut ctx = crate::backend::Ctx {
        window,
        cx,
        backend,
    };
    backend
        .into_element(val, &mut ctx)
        .map_err(|msg| HotDiagnostic {
            file: ir.file.clone(),
            line: ir.span.line,
            col: ir.span.col,
            message: msg,
            hint: None,
        })
}

/// Invokes a captured event handler closure (e.g. `.on_click`) from a backend listener.
pub fn invoke_event_closure<B: UiBackend>(
    backend: &B,
    closure: &crate::backend::HotClosure<B>,
    args: Vec<RtVal<B>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<RtVal<B>, String> {
    crate::rt::call_closure_any(backend, closure, args, window, cx)
}
