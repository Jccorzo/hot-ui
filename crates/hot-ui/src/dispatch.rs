//! Type-erased runtime dispatch connecting `#[hot_ui]` functions in any module to the
//! consumer's `UiBackend` (installed by `bind_gpui!()`), safely across threads with zero
//! `unsafe`.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

#[cfg(feature = "dev")]
use crate::backend::Ctx;
use crate::backend::{RtVal, UiBackend};
#[cfg(feature = "dev")]
use crate::callback::ErasedCallback;
use crate::registry::{HotFnMeta, HotRegistry};
use crate::slots::HotSlots;
use crate::value::HotVal;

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
pub type RunnerWithWindow<W, C, E> =
    Arc<dyn Fn(&HotFnMeta, Vec<HotArg<'_, E>>, &mut W, &mut C) -> Option<E> + Send + Sync>;

/// Type-erased runner for `(C, E)` when a `#[hot_ui]` function takes `&mut C` without `&mut W`.
pub type RunnerCxOnly<C, E> =
    Arc<dyn Fn(&HotFnMeta, Vec<HotArg<'_, E>>, &mut C) -> Option<E> + Send + Sync>;

/// Type-erased runner for pure `(E)` functions taking neither window nor context (unit tests).
pub type RunnerPure<E> = Arc<dyn Fn(&HotFnMeta, Vec<HotArg<'_, E>>) -> Option<E> + Send + Sync>;

type RunnerKey = (TypeId, TypeId, TypeId);

static RUNNERS: OnceLock<RwLock<HashMap<RunnerKey, Arc<dyn Any + Send + Sync>>>> = OnceLock::new();

fn runners() -> &'static RwLock<HashMap<RunnerKey, Arc<dyn Any + Send + Sync>>> {
    RUNNERS.get_or_init(|| RwLock::new(HashMap::new()))
}

/// Registers the backend runner for `(W, C, E)` (both with-window and cx-only call shapes).
pub fn register_backend_runner<B: UiBackend>(make_backend: impl Fn() -> B + Send + Sync + 'static) {
    let factory = Arc::new(make_backend);

    // 1. Runner with (&mut W, &mut C).
    let f1 = factory.clone();
    let with_win: RunnerWithWindow<B::Window, B::Cx, B::Element> =
        Arc::new(move |meta, args, window, cx| {
            let backend = f1();
            run_with_backend(&backend, meta, args, Some(window), cx)
        });
    let key1 = (
        TypeId::of::<B::Window>(),
        TypeId::of::<B::Cx>(),
        TypeId::of::<B::Element>(),
    );

    // 2. Runner with (&mut C) only (no &mut Window parameter in the #[hot_ui] fn).
    let f2 = factory;
    let cx_only: RunnerCxOnly<B::Cx, B::Element> = Arc::new(move |meta, args, cx| {
        let backend = f2();
        run_with_backend(&backend, meta, args, None, cx)
    });
    let key2 = (
        TypeId::of::<()>(),
        TypeId::of::<B::Cx>(),
        TypeId::of::<B::Element>(),
    );

    if let Ok(mut map) = runners().write() {
        map.insert(key1, Arc::new(with_win));
        map.insert(key2, Arc::new(cx_only));
    }
}

/// Registers a pure runner for backends whose `Window = ()` and `Cx = ()` (useful in tests).
pub fn register_pure_runner<B: UiBackend<Window = (), Cx = ()>>(
    make_backend: impl Fn() -> B + Send + Sync + 'static,
) {
    let factory = Arc::new(make_backend);
    let pure: RunnerPure<B::Element> = Arc::new(move |meta, args| {
        let backend = factory();
        let mut cx = ();
        run_with_backend(&backend, meta, args, None, &mut cx)
    });
    let key = (
        TypeId::of::<()>(),
        TypeId::of::<()>(),
        TypeId::of::<B::Element>(),
    );
    if let Ok(mut map) = runners().write() {
        map.insert(key, Arc::new(pure));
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
    let runner = runners()
        .read()
        .ok()?
        .get(&key)?
        .downcast_ref::<RunnerWithWindow<W, C, E>>()?
        .clone();
    runner(meta, args, window, cx)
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
    let runner = runners()
        .read()
        .ok()?
        .get(&key)?
        .downcast_ref::<RunnerCxOnly<C, E>>()?
        .clone();
    runner(meta, args, cx)
}

/// Entry point emitted by `#[hot_ui]` for pure functions taking neither window nor context.
#[doc(hidden)]
pub fn try_eval_pure<E: 'static>(meta: &HotFnMeta, args: Vec<HotArg<'_, E>>) -> Option<E> {
    if HotRegistry::global().generation() == 0 {
        let _ = HotRegistry::global().resolve_meta(meta);
        return None;
    }
    let key = (TypeId::of::<()>(), TypeId::of::<()>(), TypeId::of::<E>());
    let runner = runners()
        .read()
        .ok()?
        .get(&key)?
        .downcast_ref::<RunnerPure<E>>()?
        .clone();
    runner(meta, args)
}

/// Executes a `#[hot_ui]` function through `backend` with Last-Known-Good fault recovery.
#[cfg(feature = "dev")]
pub fn run_with_backend<B: UiBackend>(
    backend: &B,
    meta: &HotFnMeta,
    args: Vec<HotArg<'_, B::Element>>,
    mut window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Option<B::Element> {
    let reg = HotRegistry::global();
    let ir = reg.lookup(meta)?;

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

    // Clone args beforehand so an LKG retry can reuse them if the active IR fails at runtime.
    let retry_args: Option<Vec<RtVal<B>>> = rt_args.iter().map(RtVal::try_clone).collect();
    let slots_before = slots_ref.as_deref().map_or(0, HotSlots::taken_count);

    match crate::eval::eval_fn(
        backend,
        &ir,
        rt_args,
        slots_ref.as_deref_mut(),
        window.as_deref_mut(),
        cx,
    ) {
        Ok(el) => Some(el),
        Err(diag) => {
            reg.record_runtime_error(diag.clone());
            let slots_after = slots_ref.as_deref().map_or(0, HotSlots::taken_count);
            // If a previous LKG IR exists, try rendering it (safe even if slots were touched,
            // because the interpreter's `slots.take` never panics).
            if let (Some(prev_ir), Some(args_copy)) = (reg.lookup_previous_lkg(meta), retry_args) {
                if let Ok(el) = crate::eval::eval_fn(
                    backend,
                    &prev_ir,
                    args_copy,
                    slots_ref,
                    window.as_deref_mut(),
                    cx,
                ) {
                    return Some(el);
                }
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

#[cfg(not(feature = "dev"))]
/// No-op fallback when `feature = "dev"` is disabled.
pub fn run_with_backend<B: UiBackend>(
    _backend: &B,
    _meta: &HotFnMeta,
    _args: Vec<HotArg<'_, B::Element>>,
    _window: Option<&mut B::Window>,
    _cx: &mut B::Cx,
) -> Option<B::Element> {
    None
}

/// Invokes a captured event handler closure (e.g. `.on_click`) from a backend listener.
pub fn invoke_event_closure<B: UiBackend>(
    backend: &B,
    closure: &crate::backend::HotClosure<B>,
    args: Vec<RtVal<B>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<RtVal<B>, String> {
    #[cfg(feature = "dev")]
    {
        crate::eval::call_closure(backend, closure, args, window, cx)
    }
    #[cfg(not(feature = "dev"))]
    {
        let _ = (backend, closure, args, window, cx);
        Ok(RtVal::Data(HotVal::Unit))
    }
}
