//! Type-erased runtime dispatch connecting `#[hot_ui]` functions in any module to the
//! consumer's `UiBackend` (installed by `bind_gpui!()`), safely across threads with zero
//! `unsafe`.

use std::any::{Any, TypeId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use crate::backend::{Ctx, HotPlace, RtVal, UiBackend};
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
    past_failed: bool,
}

impl HotFnEntry {
    fn new(r: ResolvedFn) -> Self {
        HotFnEntry {
            scope: r.scope,
            ir: r.ir,
            current: r.current,
            fallback: r.fallback,
            past_failed: r.past_failed,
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
    /// Named live child elements whose element type the caller does not know: a
    /// `&mut HotSlots<E>`, which the runner uses when `E` is its backend's element type.
    AnySlots(&'a mut (dyn Any + 'static)),
    /// A `&mut T` value parameter whose final value is copied back: its value now, and where
    /// the run's final value goes ([`HotOutSlot`]). The run gets it as a place
    /// ([`RtVal::MutRef`]).
    Out(HotVal, &'a mut (dyn HotOutParam + 'a)),
    /// A type-erased [`crate::HotCallback`] (`Box<ErasedCallback<W, C>>`).
    Callback(Box<dyn Any>),
    /// Placeholder for the `&mut Window` parameter.
    Window,
    /// Placeholder for the `&mut App` / `&mut Cx` parameter.
    Cx,
}

/// The element type of the [`HotArg`]s a `#[hot_ui]` wrapper builds: it passes its slots as
/// [`HotArg::AnySlots`], so the arguments name no element type.
#[doc(hidden)]
pub enum NoElement {}

/// Stands for the window or the context parameter of a `#[hot_ui]` function that does not take
/// one, in [`try_eval_ret`] and in the key of a [`RunnerAny`].
#[doc(hidden)]
pub enum Absent {}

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

/// Type-erased runner for a `#[hot_ui]` function of any return type, by the window and context
/// types it takes ([`Absent`] for one it does not take): what [`try_eval_ret`] calls. The run's
/// value goes into the [`HotReturn`]; the runner returns whether it holds one.
pub type RunnerAny<W, C> = Arc<
    dyn Fn(
            &HotFnMeta,
            Option<HotFnEntry>,
            Vec<HotArg<'_, NoElement>>,
            Option<&mut W>,
            Option<&mut C>,
            &mut dyn HotReturn,
        ) -> bool
        + Send
        + Sync,
>;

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

/// The key of the [`RunnerAny`] for window type `W` and context type `C`.
fn any_key<W: 'static, C: 'static>() -> RunnerKey {
    (
        TypeId::of::<W>(),
        TypeId::of::<C>(),
        TypeId::of::<dyn HotReturn>(),
    )
}

/// The [`RunnerAny`] of backend `B` for a function taking a window of type `W` (`B::Window`, or
/// [`Absent`]) and a context of type `C` (`B::Cx`, or [`Absent`] when `B::Cx` is `()`).
fn any_runner<B: UiBackend, W: 'static, C: 'static>(
    factory: Arc<dyn Fn() -> B + Send + Sync>,
) -> RunnerAny<W, C> {
    Arc::new(move |meta, entry, args, window, cx, ret| {
        let window = window.and_then(|w| (w as &mut dyn Any).downcast_mut::<B::Window>());
        let mut unit = ();
        let cx = match cx {
            Some(c) => (c as &mut dyn Any).downcast_mut::<B::Cx>(),
            None => (&mut unit as &mut dyn Any).downcast_mut::<B::Cx>(),
        };
        let Some(cx) = cx else {
            return false;
        };
        let backend = factory();
        run_entry(&backend, meta, entry, args, window, cx, ret)
    })
}

/// Registers `B`'s runners for every call shape `B` can run (see [`register_backend_runner`]).
fn register_any_runners<B: UiBackend>(
    map: &mut HashMap<RunnerKey, ErasedRunner>,
    factory: Arc<dyn Fn() -> B + Send + Sync>,
) {
    map.insert(
        any_key::<B::Window, B::Cx>(),
        Arc::new(any_runner::<B, B::Window, B::Cx>(factory.clone())),
    );
    map.insert(
        any_key::<Absent, B::Cx>(),
        Arc::new(any_runner::<B, Absent, B::Cx>(factory.clone())),
    );
    if TypeId::of::<B::Cx>() == TypeId::of::<()>() {
        map.insert(
            any_key::<B::Window, Absent>(),
            Arc::new(any_runner::<B, B::Window, Absent>(factory.clone())),
        );
        map.insert(
            any_key::<Absent, Absent>(),
            Arc::new(any_runner::<B, Absent, Absent>(factory)),
        );
    }
}

/// Registers backend `B` as the one that runs `#[hot_ui]` functions taking its window and
/// context types: a bridge calls this once, with a function that makes the backend for a run.
///
/// The call shapes it serves, by the parameters a function takes:
///
/// - `&mut B::Window` and `&mut B::Cx`, and `&mut B::Cx` alone;
/// - when `B::Cx` is `()`: `&mut B::Window` alone (a `&mut Ui`), and neither, the run getting
///   no window and a `&mut ()` context. One backend serves the functions that take neither: the
///   last one registered with a `()` context.
///
/// A function returns its element type through [`UiBackend::into_element`] when that type is
/// `B::Element`, and any other type it can be converted to from the run's value (see
/// [`try_eval_ret`]).
pub fn register_backend_runner<B: UiBackend>(make_backend: impl Fn() -> B + Send + Sync + 'static) {
    let factory: Arc<dyn Fn() -> B + Send + Sync> = Arc::new(make_backend);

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
    let f2 = factory.clone();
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
        register_any_runners(&mut map, factory);
        RUNNERS_VER.fetch_add(1, Ordering::Release);
    }
}

/// Registers a pure runner for backends whose `Window = ()` and `Cx = ()` (useful in tests).
pub fn register_pure_runner<B: UiBackend<Window = (), Cx = ()>>(
    make_backend: impl Fn() -> B + Send + Sync + 'static,
) {
    let factory: Arc<dyn Fn() -> B + Send + Sync> = Arc::new(make_backend);
    let f1 = factory.clone();
    let pure: RunnerPure<B::Element> = Arc::new(move |meta, entry, args| {
        let backend = f1();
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
        map.insert(
            any_key::<Absent, Absent>(),
            Arc::new(any_runner::<B, Absent, Absent>(factory)),
        );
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

/// Entry point emitted by `#[hot_ui]` for a function whose return type it can name: runs
/// `entry` on the backend registered for window type `W` and context type `C` ([`Absent`] for
/// a parameter the function does not take) and returns the run's value as an `R`.
///
/// The value becomes an `R` through [`UiBackend::into_element`] when `R` is the backend's
/// element type, and otherwise through `conv` (chosen by the wrapper: [`HotValue::from_hot`]
/// for data, a downcast for a host value). A value `conv` refuses fails the run like any other
/// failure: a diagnostic, then the last-known-good version, then `None` (the compiled body).
/// With no `conv` and a type other than the element type, the function is not run at all.
///
/// [`HotValue::from_hot`]: crate::HotValue::from_hot
#[doc(hidden)]
pub fn try_eval_ret<W: 'static, C: 'static, R: 'static>(
    meta: &HotFnMeta,
    entry: HotFnEntry,
    args: Vec<HotArg<'_, NoElement>>,
    window: Option<&mut W>,
    cx: Option<&mut C>,
    conv: RetConv<R>,
) -> Option<R> {
    let runner = lookup_runner_cached::<RunnerAny<W, C>>(any_key::<W, C>())?;
    let mut ret = HotRet { conv, value: None };
    if runner(meta, Some(entry), args, window, cx, &mut ret) {
        ret.value
    } else {
        None
    }
}

/// How the value of a run becomes the Rust value a `#[hot_ui]` function returns.
pub type RetConv<R> = Option<fn(&HotVal) -> Option<R>>;

/// Where a run puts its value, as the type-erased runner sees it.
#[doc(hidden)]
pub trait HotReturn {
    /// The type the function returns.
    fn return_type(&self) -> TypeId;
    /// Its name, for diagnostics.
    fn return_type_name(&self) -> &'static str;
    /// Whether a value of a type other than the backend's element type can become one.
    fn convertible(&self) -> bool;
    /// Takes the value out of `value` when it is an `Option` of the return type holding one.
    fn put_any(&mut self, value: &mut dyn Any) -> bool;
    /// Converts plain data; `false` when it does not convert.
    fn put_hot(&mut self, value: &HotVal) -> bool;
}

/// The return value of one run of a `#[hot_ui]` function.
#[doc(hidden)]
pub struct HotRet<R> {
    conv: RetConv<R>,
    value: Option<R>,
}

impl<R: 'static> HotReturn for HotRet<R> {
    fn return_type(&self) -> TypeId {
        TypeId::of::<R>()
    }

    fn return_type_name(&self) -> &'static str {
        std::any::type_name::<R>()
    }

    fn convertible(&self) -> bool {
        self.conv.is_some()
    }

    fn put_any(&mut self, value: &mut dyn Any) -> bool {
        match value.downcast_mut::<Option<R>>().and_then(Option::take) {
            Some(v) => {
                self.value = Some(v);
                true
            }
            None => false,
        }
    }

    fn put_hot(&mut self, value: &HotVal) -> bool {
        match self.conv.and_then(|conv| conv(value)) {
            Some(v) => {
                self.value = Some(v);
                true
            }
            None => false,
        }
    }
}

pub use ret_spec::HotRetTy;

/// Picks the conversion of a run's value into a `#[hot_ui]` function's return type by autoref
/// specialization: `(&&&&HotRetTy::<R>::new()).__hot_ret()` is, in order of preference,
/// [`crate::HotValue::from_hot`], an `Option` of a host value, a host value (a downcast of the
/// opaque value), or none.
#[doc(hidden)]
pub mod ret_spec {
    use super::RetConv;
    use crate::value::{HotVal, HotValue};
    use std::any::Any;
    use std::marker::PhantomData;

    /// Names the return type `R`.
    pub struct HotRetTy<R>(PhantomData<fn() -> R>);

    impl<R> HotRetTy<R> {
        /// The marker for `R`.
        pub fn new() -> Self {
            HotRetTy(PhantomData)
        }
    }

    impl<R> Default for HotRetTy<R> {
        fn default() -> Self {
            Self::new()
        }
    }

    /// First choice: the type implements [`HotValue`].
    pub trait RetViaHotValue<R> {
        /// The conversion.
        fn __hot_ret(&self) -> RetConv<R>;
    }
    impl<R: HotValue> RetViaHotValue<R> for &&&HotRetTy<R> {
        fn __hot_ret(&self) -> RetConv<R> {
            Some(R::from_hot)
        }
    }

    /// Second choice: an `Option` of a host value.
    pub trait RetViaOptionOpaque<R> {
        /// The conversion.
        fn __hot_ret(&self) -> RetConv<R>;
    }
    impl<T: Any + Clone> RetViaOptionOpaque<Option<T>> for &&HotRetTy<Option<T>> {
        fn __hot_ret(&self) -> RetConv<Option<T>> {
            Some(option_opaque::<T>)
        }
    }

    /// Third choice: a host value.
    pub trait RetViaOpaque<R> {
        /// The conversion.
        fn __hot_ret(&self) -> RetConv<R>;
    }
    impl<R: Any + Clone> RetViaOpaque<R> for &HotRetTy<R> {
        fn __hot_ret(&self) -> RetConv<R> {
            Some(opaque::<R>)
        }
    }

    /// Last choice: no conversion (an element type, which only the backend makes).
    pub trait RetViaNothing<R> {
        /// The conversion.
        fn __hot_ret(&self) -> RetConv<R>;
    }
    impl<R> RetViaNothing<R> for HotRetTy<R> {
        fn __hot_ret(&self) -> RetConv<R> {
            None
        }
    }

    pub(super) fn opaque<R: Any + Clone>(v: &HotVal) -> Option<R> {
        v.downcast_opaque::<R>().cloned()
    }

    pub(super) fn option_opaque<T: Any + Clone>(v: &HotVal) -> Option<Option<T>> {
        match v {
            HotVal::Opt(None) => Some(None),
            HotVal::Opt(Some(inner)) => opaque::<T>(inner).map(Some),
            // A host value of type `Option<T>` itself.
            other => opaque::<Option<T>>(other),
        }
    }
}

/// A `&mut T` value parameter of a `#[hot_ui]` function as the run sees it: the run's final
/// value of the parameter, converted back to a `T`, waits here until the wrapper assigns it.
#[doc(hidden)]
pub trait HotOutParam {
    /// Converts the run's final value of the parameter and keeps it; `false` when it does not
    /// convert.
    fn stage(&mut self, value: &HotVal) -> bool;
    /// Whether `value` converts, without keeping it.
    fn converts(&self, value: &HotVal) -> bool;
    /// Forgets a value kept by [`HotOutParam::stage`] (the run that made it did not count).
    fn discard(&mut self);
    /// Takes the kept value, boxed.
    fn take_any(&mut self) -> Option<Box<dyn Any>>;
    /// The parameter's name, for diagnostics.
    fn param_name(&self) -> &'static str;
    /// Its type's name, for diagnostics.
    fn param_type_name(&self) -> &'static str;
}

/// The copy-out of one `&mut T` value parameter: converts the run's final value back with
/// its conversion and keeps it until the wrapper takes it (see [`HotOutSlot`]).
#[doc(hidden)]
pub struct HotOut<T> {
    name: &'static str,
    conv: fn(&HotVal) -> Option<T>,
    pending: Option<T>,
}

impl<T: 'static> HotOut<T> {
    /// The copy-out of parameter `name`, converting back with `conv`.
    pub fn slot(name: &'static str, conv: fn(&HotVal) -> Option<T>) -> HotOutSlot {
        HotOutSlot {
            out: Some(Box::new(HotOut {
                name,
                conv,
                pending: None,
            })),
        }
    }
}

impl<T: 'static> HotOutParam for HotOut<T> {
    fn stage(&mut self, value: &HotVal) -> bool {
        self.pending = (self.conv)(value);
        self.pending.is_some()
    }

    fn converts(&self, value: &HotVal) -> bool {
        (self.conv)(value).is_some()
    }

    fn discard(&mut self) {
        self.pending = None;
    }

    fn take_any(&mut self) -> Option<Box<dyn Any>> {
        self.pending.take().map(|v| Box::new(v) as Box<dyn Any>)
    }

    fn param_name(&self) -> &'static str {
        self.name
    }

    fn param_type_name(&self) -> &'static str {
        std::any::type_name::<T>()
    }
}

/// The copy-out of one `&mut T` value parameter as the `#[hot_ui]` wrapper holds it: made by
/// [`out_spec`] (empty when `T` has no conversion back, is unsized, or is not `'static`),
/// passed to the run with [`HotOutSlot::arg`], and written to the parameter by
/// [`out_spec`]'s `__hot_write` when the run returned a value.
#[doc(hidden)]
pub struct HotOutSlot {
    out: Option<Box<dyn HotOutParam>>,
}

impl HotOutSlot {
    /// A copy-out that never writes back: the parameter is passed in as a value only.
    pub fn none() -> Self {
        HotOutSlot { out: None }
    }

    /// The argument for the run: the parameter's value `now` as a place, or as a plain value
    /// when there is no copy-out.
    pub fn arg<'a, E>(&'a mut self, now: HotVal) -> HotArg<'a, E> {
        match &mut self.out {
            Some(out) => HotArg::Out(now, &mut **out),
            None => HotArg::Value(now),
        }
    }

    /// The final value of the run that counted, when there is one.
    pub fn take<T: 'static>(&mut self) -> Option<T> {
        let v = self.out.as_mut()?.take_any()?;
        v.downcast::<T>().ok().map(|b| *b)
    }
}

/// Picks the copy-out of a `&mut T` parameter by autoref specialization, as [`ret_spec`] picks
/// the conversion of a return value: `(&&&&HotOutTy::<T>::new()).__hot_out("name")` makes the
/// [`HotOutSlot`], and `(&&HotOutTy::<T>::new()).__hot_write(&mut slot, param)` assigns its
/// value. `T` need not be `Sized`: a slice, `str` or trait object is copied in only.
#[doc(hidden)]
pub mod out_spec {
    use super::{ret_spec, HotOut, HotOutSlot};
    use crate::value::HotValue;
    use std::any::Any;
    use std::marker::PhantomData;

    /// Names the parameter type `T`.
    pub struct HotOutTy<T: ?Sized>(PhantomData<*const T>);

    impl<T: ?Sized> HotOutTy<T> {
        /// The marker for `T`.
        pub fn new() -> Self {
            HotOutTy(PhantomData)
        }
    }

    impl<T: ?Sized> Default for HotOutTy<T> {
        fn default() -> Self {
            Self::new()
        }
    }

    /// First choice: the type implements [`HotValue`].
    pub trait OutViaHotValue {
        /// The copy-out.
        fn __hot_out(&self, name: &'static str) -> HotOutSlot;
    }
    impl<T: HotValue + 'static> OutViaHotValue for &&&HotOutTy<T> {
        fn __hot_out(&self, name: &'static str) -> HotOutSlot {
            HotOut::<T>::slot(name, T::from_hot)
        }
    }

    /// Second choice: an `Option` of a host value.
    pub trait OutViaOptionOpaque {
        /// The copy-out.
        fn __hot_out(&self, name: &'static str) -> HotOutSlot;
    }
    impl<T: Any + Clone> OutViaOptionOpaque for &&HotOutTy<Option<T>> {
        fn __hot_out(&self, name: &'static str) -> HotOutSlot {
            HotOut::<Option<T>>::slot(name, ret_spec::option_opaque::<T>)
        }
    }

    /// Third choice: a host value.
    pub trait OutViaOpaque {
        /// The copy-out.
        fn __hot_out(&self, name: &'static str) -> HotOutSlot;
    }
    impl<T: Any + Clone> OutViaOpaque for &HotOutTy<T> {
        fn __hot_out(&self, name: &'static str) -> HotOutSlot {
            HotOut::<T>::slot(name, ret_spec::opaque::<T>)
        }
    }

    /// Last choice: no copy-out (copied in only).
    pub trait OutViaNothing {
        /// The copy-out.
        fn __hot_out(&self, name: &'static str) -> HotOutSlot;
    }
    impl<T: ?Sized> OutViaNothing for HotOutTy<T> {
        fn __hot_out(&self, _name: &'static str) -> HotOutSlot {
            HotOutSlot::none()
        }
    }

    /// Assigns the copied-out value to a sized `'static` parameter.
    pub trait OutWrite<T> {
        /// Writes the value of `slot`, when the run left one, to `param`.
        fn __hot_write(&self, slot: &mut HotOutSlot, param: &mut T);
    }
    impl<T: 'static> OutWrite<T> for &HotOutTy<T> {
        fn __hot_write(&self, slot: &mut HotOutSlot, param: &mut T) {
            if let Some(v) = slot.take::<T>() {
                *param = v;
            }
        }
    }

    /// Any other parameter: nothing to write (its slot is empty).
    pub trait OutWriteNothing<T: ?Sized> {
        /// Does nothing.
        fn __hot_write(&self, slot: &mut HotOutSlot, param: &mut T);
    }
    impl<T: ?Sized> OutWriteNothing<T> for HotOutTy<T> {
        fn __hot_write(&self, _slot: &mut HotOutSlot, _param: &mut T) {}
    }
}

/// The copied-out parameters of one run: each one's copy-out, the place the run writes, and
/// the value it had when the call began.
type Outs<'o, 'a> = Vec<(&'o mut (dyn HotOutParam + 'a), HotPlace, HotVal)>;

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
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Option<B::Element> {
    let mut ret = HotRet::<B::Element> {
        conv: None,
        value: None,
    };
    if run_entry(backend, meta, entry, args, window, cx, &mut ret) {
        ret.value
    } else {
        None
    }
}

/// Runs `meta` (or the resolved `entry`) through `backend`, putting its value into `ret`, with
/// Last-Known-Good fault recovery. Returns whether `ret` holds a value; `false` sends the caller
/// to the compiled body.
fn run_entry<B: UiBackend, X: 'static>(
    backend: &B,
    meta: &HotFnMeta,
    entry: Option<HotFnEntry>,
    args: Vec<HotArg<'_, X>>,
    mut window: Option<&mut B::Window>,
    cx: &mut B::Cx,
    ret: &mut dyn HotReturn,
) -> bool {
    let wants_element = ret.return_type() == TypeId::of::<B::Element>();
    if !wants_element && !ret.convertible() {
        // Nothing a run makes could become the return type: the compiled body runs, as it
        // did before functions could return anything but the element type.
        return false;
    }
    let reg = HotRegistry::global();
    let entry = match entry {
        Some(e) => e,
        None => match reg.resolve_fn(meta) {
            Some(r) => HotFnEntry::new(r),
            None => return false,
        },
    };

    let mut slots_ref: Option<&mut HotSlots<B::Element>> = None;
    let mut rt_args: Vec<RtVal<B>> = Vec::with_capacity(args.len());
    let mut outs: Outs<'_, '_> = Vec::new();
    for arg in args {
        match arg {
            HotArg::Value(v) => rt_args.push(RtVal::Data(v)),
            HotArg::Out(v, out) => {
                let place = HotPlace::new(v.clone());
                rt_args.push(RtVal::MutRef(place.clone()));
                outs.push((out, place, v));
            }
            HotArg::Slots(s) => {
                slots_ref = (s as &mut dyn Any).downcast_mut::<HotSlots<B::Element>>();
                rt_args.push(RtVal::Slots);
            }
            HotArg::AnySlots(s) => {
                slots_ref = s.downcast_mut::<HotSlots<B::Element>>();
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
        &mut outs,
        ret,
    ) {
        Ok(()) => {
            // A version passed over because it failed keeps its diagnostic on record.
            if !entry.past_failed {
                reg.clear_runtime_error(&file, &name);
            }
            if entry.current {
                reg.mark_good(&entry.scope, &name);
            }
            true
        }
        Err(diag) => {
            // Any failure, a limit included, takes this one path: record the diagnostic (printed
            // once per version of the function), tell the backend, then show the last version
            // that rendered, or the compiled function if none did.
            let first = reg.record_quietly(&file, &name, diag.clone());
            // Nothing the failed run left in a `&mut` parameter is kept: the fallback starts
            // from the values the call began with.
            reset_outs(&mut outs);
            let retry = backend.retry_failed_version();
            failed_run(backend, &diag, window.as_deref_mut(), cx);
            if !retry {
                reg.mark_failed(&entry.scope, &name);
            }
            let slots_after = slots_ref.as_deref().map_or(0, HotSlots::taken_count);
            // Rendering the last-known-good version is safe even if slots were touched, because
            // the interpreter's `slots.take` never panics.
            let mut shown = false;
            if let (Some((lkg_scope, lkg_ir)), Some(args_copy)) = (entry.fallback, retry_args) {
                match eval_entry(
                    backend,
                    &lkg_scope,
                    &lkg_ir,
                    args_copy,
                    slots_ref,
                    window.as_deref_mut(),
                    cx,
                    &mut outs,
                    ret,
                ) {
                    Ok(()) => shown = true,
                    Err(lkg_diag) => {
                        reset_outs(&mut outs);
                        failed_run(backend, &lkg_diag, window.as_deref_mut(), cx);
                        if !retry {
                            reg.mark_failed(&lkg_scope, &name);
                        }
                    }
                }
            }
            let error_in_place = !shown && slots_before != slots_after && wants_element;
            if first {
                let showing = if shown {
                    "showing the last version that rendered"
                } else if error_in_place {
                    "showing the error in place of the view"
                } else {
                    "showing the compiled version"
                };
                eprintln!("[hot-ui] {} ({showing})", diag.one_line());
            }
            if shown {
                return true;
            }
            // If slots were untouched, return `false` so the caller falls back to the compiled
            // `__hot_cold_<fn>` body with full live slots intact!
            if !error_in_place {
                return false;
            }
            let mut ctx = Ctx {
                window,
                cx,
                backend,
            };
            ret.put_any(&mut Some(backend.error_element(&diag, &mut ctx)))
        }
    }
}

/// Puts every copied-out parameter back to the value the call began with, forgetting what a
/// failed run left.
fn reset_outs(outs: &mut Outs<'_, '_>) {
    for (out, place, now) in outs.iter_mut() {
        out.discard();
        place.set(now.clone());
    }
}

/// Tells `backend` an interpreted run failed with `diag` ([`UiBackend::run_failed`]).
fn failed_run<B: UiBackend>(
    backend: &B,
    diag: &HotDiagnostic,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) {
    let mut ctx = Ctx {
        window,
        cx,
        backend,
    };
    backend.run_failed(diag, &mut ctx);
}

/// Runs a `#[hot_ui]` function as one render pass on this thread's registry engine, putting its
/// value into `ret`.
#[allow(clippy::too_many_arguments)]
fn eval_entry<B: UiBackend>(
    backend: &B,
    scope: &Arc<FileScope>,
    ir: &Arc<HotFnIr>,
    args: Vec<RtVal<B>>,
    slots: Option<&mut HotSlots<B::Element>>,
    mut window: Option<&mut B::Window>,
    cx: &mut B::Cx,
    outs: &mut Outs<'_, '_>,
    ret: &mut dyn HotReturn,
) -> Result<(), HotDiagnostic> {
    let mut slots = slots;
    let val = crate::registry::with_engine(|engine| {
        engine.run_scoped(
            backend,
            scope,
            ir,
            args,
            slots.as_deref_mut(),
            window.as_deref_mut(),
            cx,
        )
    })?;
    if let Some(slots) = slots.as_deref() {
        let remaining = slots.remaining();
        if !remaining.is_empty() {
            HotRegistry::global().warn_unused_slots(&ir.file, &ir.name, remaining);
        }
    }
    let diag = |message: String| HotDiagnostic {
        file: ir.file.clone(),
        line: ir.span.line,
        col: ir.span.col,
        message,
        hint: None,
    };
    // The `&mut` parameters convert back first: one that does not fails the run.
    for (out, place, now) in outs.iter_mut() {
        let value = place.get();
        if !out.stage(&value) {
            let param = out.param_name();
            let ty = out.param_type_name();
            let why = if !out.converts(now) {
                // Not even the value the call began with converts back: the type itself does
                // not (its `HotValue::from_hot` is missing or refuses its own values).
                format!(
                    "`{ty}` has no conversion back from an interpreted value (not even the \
                     value passed in converts back), so a `&mut {ty}` parameter cannot be \
                     written by a reloaded version"
                )
            } else if let Some(diff) = first_difference(now, &value, param) {
                diff
            } else {
                format!("it is {}", describe(&value))
            };
            return Err(diag(format!(
                "`{}` left a value in `{param}` that does not convert back to `{ty}`: {why}",
                ir.name
            )));
        }
    }
    if ret.return_type() == TypeId::of::<B::Element>() {
        let mut ctx = crate::backend::Ctx {
            window,
            cx,
            backend,
        };
        let el = backend.into_element(val, &mut ctx).map_err(diag)?;
        ret.put_any(&mut Some(el));
        return Ok(());
    }
    let found = match val.into_hot() {
        Ok(v) => {
            if ret.put_hot(&v) {
                return Ok(());
            }
            describe(&v)
        }
        Err(v) => format!("a value of kind `{}`", v.kind_name()),
    };
    Err(diag(format!(
        "`{}` returned {found}, which does not convert to its return type `{}`",
        ir.name,
        ret.return_type_name()
    )))
}

pub use crate::backend::invoke_event_closure;

/// A value as a diagnostic names it.
fn describe(v: &HotVal) -> String {
    match v {
        HotVal::Opaque(o) => format!("a host value of type `{}`", o.type_name()),
        HotVal::Struct(s) => format!("a value of struct `{}`", s.name),
        other => format!("a value of type `{}`", other.type_name()),
    }
}

/// Where `after` (a value a run left in a `&mut` parameter) first differs in shape from
/// `before` (the value passed in, which converts back): the path to it and the two shapes.
/// `None` when no difference of shape is found.
fn first_difference(before: &HotVal, after: &HotVal, path: &str) -> Option<String> {
    let differs = || {
        Some(format!(
            "`{path}` is {} where it was {}",
            describe(after),
            describe(before)
        ))
    };
    match (before, after) {
        (HotVal::Struct(b), HotVal::Struct(a)) => {
            if b.name != a.name {
                return differs();
            }
            for (name, bv) in &b.fields {
                let field = format!("{path}.{name}");
                match a.fields.iter().find(|(n, _)| n == name) {
                    Some((_, av)) => {
                        if let Some(d) = first_difference(bv, av, &field) {
                            return Some(d);
                        }
                    }
                    None => return Some(format!("`{field}` is missing")),
                }
            }
            a.fields
                .iter()
                .find(|(n, _)| !b.fields.iter().any(|(bn, _)| bn == n))
                .map(|(n, _)| format!("`{path}.{n}` is not a field of `{}`", b.name))
        }
        (HotVal::List(b), HotVal::List(a)) => {
            // Each item is compared with the item at its index, or with the first item when
            // the list grew.
            let model = b.first()?;
            a.iter().enumerate().find_map(|(i, av)| {
                first_difference(b.get(i).unwrap_or(model), av, &format!("{path}[{i}]"))
            })
        }
        (HotVal::Tuple(b), HotVal::Tuple(a)) => {
            if b.len() != a.len() {
                return differs();
            }
            b.iter()
                .zip(a.iter())
                .enumerate()
                .find_map(|(i, (bv, av))| first_difference(bv, av, &format!("{path}.{i}")))
        }
        (HotVal::Opt(Some(b)), HotVal::Opt(Some(a))) => first_difference(b, a, path),
        (HotVal::Opt(_), HotVal::Opt(_)) => None,
        (HotVal::Enum { ty: bt, .. }, HotVal::Enum { ty: at, .. }) => (bt != at).then(differs)?,
        (HotVal::Int(_), HotVal::Int(_))
        | (HotVal::Float(_), HotVal::Float(_) | HotVal::Int(_))
        | (HotVal::Bool(_), HotVal::Bool(_))
        | (HotVal::Char(_), HotVal::Char(_))
        | (HotVal::Str(_), HotVal::Str(_))
        | (HotVal::Unit, HotVal::Unit) => None,
        (HotVal::Opaque(b), HotVal::Opaque(a)) => {
            (b.value_type_id() != a.value_type_id()).then(differs)?
        }
        _ => differs(),
    }
}
