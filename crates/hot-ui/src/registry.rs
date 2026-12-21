//! Global hot-reload registry: Cargo-workspace source path resolution, Last-Known-Good (LKG)
//! IR storage, diagnostics with Levenshtein typo hints, and watcher wake dispatch.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::task::{Context as TaskContext, Poll, Waker};
use std::time::Instant;

use crate::ir::{ExprIr, HotFnIr};
use crate::limits::EvalLimits;
use crate::scope::{FileScope, ScopeConst};

/// Compile-time location metadata captured by `#[hot_ui]` for every hot function.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct HotFnMeta {
    /// Function identifier (without module path).
    pub name: &'static str,
    /// `env!("CARGO_MANIFEST_DIR")` of the crate defining the function.
    pub manifest_dir: &'static str,
    /// `file!()` captured at the function definition site.
    pub file_macro: &'static str,
    /// `module_path!()` captured at the function definition site.
    pub module_path: &'static str,
}

pub use crate::diag::HotDiagnostic;

/// Snapshot of the hot-reload engine's live status (for corner HUD badges and diagnostics).
#[derive(Clone, Debug)]
pub struct HotStatus {
    /// Global hot-reload generation (`0` before any source file has been reloaded).
    pub generation: u64,
    /// Wall-clock duration of the latest source reload, in milliseconds.
    pub last_reload_ms: f64,
    /// Number of hot functions currently holding interpreted IR.
    pub active_fns: usize,
    /// Total number of active syntax, lowering, and runtime diagnostics across all files.
    pub error_count: usize,
    /// Most recent syntax, lowering, or runtime error, if any (LKG remains active).
    pub diagnostic: Option<HotDiagnostic>,
}

/// Event pushed from the background file watcher (or test reload) to the UI thread.
#[derive(Clone, Debug)]
pub enum HotWakeEvent {
    /// One Rust source file parsed and lowered cleanly.
    SourceReloaded {
        /// New global reload generation.
        generation: u64,
        /// Canonical path of the reloaded source file.
        path: PathBuf,
        /// Parse + lower time in milliseconds.
        elapsed_ms: f64,
    },
    /// A syntax or lowering error occurred while reloading a source file (LKG retained).
    SourceError {
        /// Error details with file, line, and column.
        diagnostic: HotDiagnostic,
    },
    /// A registered non-Rust auxiliary file changed (for example `hot-theme.json`).
    ExtraFileChanged {
        /// Path of the changed auxiliary file.
        path: PathBuf,
    },
}

/// Callback invoked whenever the watcher or a reload produces a [`HotWakeEvent`].
pub type WakeHandler = Arc<dyn Fn(HotWakeEvent) + Send + Sync>;

struct WakeChannelInner {
    queue: VecDeque<HotWakeEvent>,
    waker: Option<Waker>,
    closed: bool,
}

/// Sender half of a zero-dependency unbounded async wake channel (safe to call from the OS
/// watcher thread to wake a GPUI foreground `cx.spawn` task).
#[derive(Clone)]
pub struct WakeSender {
    inner: Arc<Mutex<WakeChannelInner>>,
}

impl WakeSender {
    /// Enqueues an event and immediately wakes the receiving task, if any.
    pub fn send(&self, event: HotWakeEvent) {
        if let Ok(mut g) = self.inner.lock() {
            if g.closed {
                return;
            }
            g.queue.push_back(event);
            if let Some(w) = g.waker.take() {
                w.wake();
            }
        }
    }
}

/// Receiver half of a zero-dependency unbounded async wake channel.
pub struct WakeReceiver {
    inner: Arc<Mutex<WakeChannelInner>>,
}

impl WakeReceiver {
    /// Awaits the next [`HotWakeEvent`], returning `None` if closed.
    pub fn next(&self) -> WakeNext<'_> {
        WakeNext { inner: &self.inner }
    }
}

impl Drop for WakeReceiver {
    fn drop(&mut self) {
        if let Ok(mut g) = self.inner.lock() {
            g.closed = true;
            g.waker = None;
        }
    }
}

/// Future returned by [`WakeReceiver::next`].
pub struct WakeNext<'a> {
    inner: &'a Arc<Mutex<WakeChannelInner>>,
}

impl Future for WakeNext<'_> {
    type Output = Option<HotWakeEvent>;

    fn poll(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<Self::Output> {
        let Ok(mut g) = self.inner.lock() else {
            return Poll::Ready(None);
        };
        if let Some(evt) = g.queue.pop_front() {
            return Poll::Ready(Some(evt));
        }
        if g.closed {
            return Poll::Ready(None);
        }
        g.waker = Some(cx.waker().clone());
        Poll::Pending
    }
}

/// Creates a zero-dependency unbounded async wake channel for waking unfocused GPUI windows.
pub fn wake_channel() -> (WakeSender, WakeReceiver) {
    let inner = Arc::new(Mutex::new(WakeChannelInner {
        queue: VecDeque::new(),
        waker: None,
        closed: false,
    }));
    (
        WakeSender {
            inner: inner.clone(),
        },
        WakeReceiver { inner },
    )
}

/// Resolves a `#[hot_ui]` function's real source path on disk, handling Cargo workspaces where
/// `file!()` is relative to the workspace root while `CARGO_MANIFEST_DIR` is the member crate.
pub fn resolve_source_path(manifest_dir: &str, file_macro: &str) -> Option<PathBuf> {
    let rel = Path::new(file_macro);
    if rel.is_absolute() && rel.is_file() {
        return Some(std::fs::canonicalize(rel).unwrap_or_else(|_| rel.to_path_buf()));
    }
    for ancestor in Path::new(manifest_dir).ancestors() {
        let candidate = ancestor.join(rel);
        if candidate.is_file() {
            return Some(std::fs::canonicalize(&candidate).unwrap_or(candidate));
        }
    }
    None
}

pub use crate::diag::{closest_match, levenshtein};

thread_local! {
    /// The engine this thread runs watched files on: one module per file, installed from the
    /// file's newest version the first time this thread runs it.
    static ENGINE: crate::engine::HotEngine = crate::engine::HotEngine::for_registry();
}

/// Runs `f` with this thread's registry engine.
pub(crate) fn with_engine<T>(f: impl FnOnce(&crate::engine::HotEngine) -> T) -> T {
    ENGINE.with(f)
}

/// The scopes of one `#[hot_ui]` function that it last rendered cleanly in, newest first.
#[derive(Clone, Default)]
struct GoodScopes {
    newest: Option<Arc<FileScope>>,
    older: Option<Arc<FileScope>>,
}

impl GoodScopes {
    /// The scope to fall back to when a run in `active` fails: the newest good one that is not
    /// `active` itself.
    fn fallback_for(&self, active: &Arc<FileScope>) -> Option<Arc<FileScope>> {
        match &self.newest {
            Some(n) if !Arc::ptr_eq(n, active) => Some(n.clone()),
            _ => self.older.clone(),
        }
    }

    fn is_newest(&self, scope: &Arc<FileScope>) -> bool {
        self.newest.as_ref().is_some_and(|n| Arc::ptr_eq(n, scope))
    }

    fn record(&mut self, scope: &Arc<FileScope>) {
        if !self.is_newest(scope) {
            self.older = self.newest.replace(scope.clone());
        }
    }
}

/// One loaded source file: its current scope, and per `#[hot_ui]` function the scopes it last
/// rendered cleanly in (its last-known-good versions).
struct FileSlot {
    scope: Arc<FileScope>,
    good: HashMap<String, GoodScopes>,
    /// The versions of `#[hot_ui]` functions that failed at run time on a backend that does
    /// not try a failed version again ([`crate::UiBackend::retry_failed_version`]): by name, the
    /// scopes they failed in. Cleared when any file is loaded or reloaded: a run can fail
    /// because of what it calls in another file, so a save anywhere tries each again (at the
    /// cost of one more failed run when it still fails).
    failed: Vec<(String, Arc<FileScope>)>,
}

impl FileSlot {
    fn failed(&self, name: &str, scope: &Arc<FileScope>) -> bool {
        self.failed
            .iter()
            .any(|(n, s)| n == name && Arc::ptr_eq(s, scope))
    }
}

/// A `#[hot_ui]` function resolved for one render: the scope and IR to run, and the
/// last-known-good scope and IR to fall back to.
pub(crate) struct ResolvedFn {
    pub(crate) scope: Arc<FileScope>,
    pub(crate) ir: Arc<HotFnIr>,
    /// `scope` is the file's current scope (not a fallback used because the current version of
    /// the function did not lower).
    pub(crate) current: bool,
    pub(crate) fallback: Option<(Arc<FileScope>, Arc<HotFnIr>)>,
    /// A newer version was passed over because it failed at run time
    /// ([`HotRegistry::mark_failed`]): its diagnostic stays while `scope` runs in its place.
    pub(crate) past_failed: bool,
}

#[derive(Default)]
struct RegistryInner {
    generation: u64,
    last_reload_ms: f64,
    /// The limits every render pass and callback run reads when it starts.
    limits: EvalLimits,
    /// Every loaded file: its current [`FileScope`] and last-known-good scopes. A reload
    /// replaces a file's scope as a whole, under the write lock.
    files: HashMap<PathBuf, FileSlot>,
    /// Derived from `files` (rebuilt when a file's scope is swapped): `#[hot_ui]` function name
    /// to the loaded files that define it, for cross-file sibling calls.
    entry_index: HashMap<String, Vec<PathBuf>>,
    /// Known resolved source paths registered by `#[hot_ui]` wrappers at runtime.
    registered_paths: HashMap<(&'static str, &'static str), PathBuf>,
    /// Index from `#[hot_ui]` function name to defining source path(s) for lazy cross-file load.
    registered_fns_by_name: HashMap<String, Vec<PathBuf>>,
    /// `module_path!()` of each file a `#[hot_ui]` function was registered from: what a
    /// cross-file call path is matched against.
    module_paths: HashMap<PathBuf, &'static str>,
    /// All canonical files that have ever been registered or loaded.
    known_files: HashSet<PathBuf>,
    /// Monotonic sequence counter for ordering diagnostics across files and functions.
    diag_seq: u64,
    /// Syntax and lowering diagnostics per file (cleared only when that file reloads cleanly).
    file_diagnostics: BTreeMap<PathBuf, Vec<(u64, HotDiagnostic)>>,
    /// Runtime evaluation diagnostics per `(file, fn_name)` (cleared on clean render or reload).
    runtime_diagnostics: BTreeMap<(PathBuf, String), (u64, HotDiagnostic)>,
    /// `(file, fn_name, generation)` whose runtime error was already printed, so a failing view
    /// logs one line per version instead of one per frame.
    logged_runtime: HashSet<(PathBuf, String, u64)>,
    /// Deduplication set for dev-only unused-slot warnings.
    warned_unused_slots: HashSet<(PathBuf, String, Vec<String>)>,
    /// Registered wake handlers (usually one per GPUI app).
    wake_handlers: Vec<WakeHandler>,
}

impl RegistryInner {
    fn next_seq(&mut self) -> u64 {
        self.diag_seq = self.diag_seq.wrapping_add(1);
        self.diag_seq
    }

    fn all_diagnostics(&self) -> Vec<HotDiagnostic> {
        let mut out = Vec::new();
        for diags in self.file_diagnostics.values() {
            for (_, d) in diags {
                out.push(d.clone());
            }
        }
        for (_, d) in self.runtime_diagnostics.values() {
            out.push(d.clone());
        }
        out
    }

    fn latest_diagnostic(&self) -> Option<HotDiagnostic> {
        let mut best: Option<(u64, &HotDiagnostic)> = None;
        for diags in self.file_diagnostics.values() {
            for (seq, d) in diags {
                if best.is_none_or(|(bseq, _)| *seq >= bseq) {
                    best = Some((*seq, d));
                }
            }
        }
        for (seq, d) in self.runtime_diagnostics.values() {
            if best.is_none_or(|(bseq, _)| *seq >= bseq) {
                best = Some((*seq, d));
            }
        }
        best.map(|(_, d)| d.clone())
    }

    fn error_count(&self) -> usize {
        let file_errs: usize = self.file_diagnostics.values().map(Vec::len).sum();
        file_errs + self.runtime_diagnostics.len()
    }

    fn scope(&self, path: &Path) -> Option<&Arc<FileScope>> {
        self.files.get(path).map(|slot| &slot.scope)
    }

    /// The one loaded file that is module `module` (by its `module_path!()` or its name).
    fn watched_module(&self, module: &[String]) -> Option<PathBuf> {
        if module.is_empty() {
            return None;
        }
        let mut found = self
            .files
            .keys()
            .filter(|p| module_matches(self, p, module) == module.len());
        let one = found.next()?;
        found.next().is_none().then(|| one.clone())
    }

    /// The `#[hot_ui]` function `name` of the loaded file `path`, with its fallback.
    ///
    /// A version marked failed ([`HotRegistry::mark_failed`]) is passed over: the function
    /// resolves to its fallback, or to nothing (the compiled body) when it has none.
    fn resolve(&self, path: &Path, name: &str) -> Option<ResolvedFn> {
        let slot = self.files.get(path)?;
        let good = slot.good.get(name);
        if let Some(ir) = slot.scope.entry_fn(name) {
            let fallback = good
                .and_then(|g| g.fallback_for(&slot.scope))
                .filter(|s| !slot.failed(name, s))
                .and_then(|s| s.entry_fn(name).cloned().map(|ir| (s, ir)));
            if slot.failed(name, &slot.scope) {
                let (scope, ir) = fallback?;
                return Some(ResolvedFn {
                    scope,
                    ir,
                    current: false,
                    fallback: None,
                    past_failed: true,
                });
            }
            return Some(ResolvedFn {
                scope: slot.scope.clone(),
                ir: ir.clone(),
                current: true,
                fallback,
                past_failed: false,
            });
        }
        // The current version did not lower: run the last version that rendered.
        let newest = good.and_then(|g| g.newest.as_ref());
        let scope = good.and_then(|g| {
            [&g.newest, &g.older]
                .into_iter()
                .flatten()
                .find(|s| !slot.failed(name, s))
                .cloned()
        })?;
        let ir = scope.entry_fn(name)?.clone();
        Some(ResolvedFn {
            past_failed: newest.is_some_and(|n| !Arc::ptr_eq(n, &scope)),
            scope,
            ir,
            current: false,
            fallback: None,
        })
    }

    /// Swaps in `scope` as the current scope of `path` and rebuilds the derived name index.
    fn install(&mut self, path: &Path, scope: Arc<FileScope>) {
        for paths in self.entry_index.values_mut() {
            paths.retain(|p| p != path);
        }
        self.entry_index.retain(|_, paths| !paths.is_empty());
        for name in scope.entry_names() {
            self.entry_index
                .entry(name.to_string())
                .or_default()
                .push(path.to_path_buf());
        }
        self.known_files.insert(path.to_path_buf());
        self.logged_runtime.retain(|(p, _, _)| p != path);
        // A failure may have come from code in any file: every failed version is tried again.
        for slot in self.files.values_mut() {
            slot.failed.clear();
        }
        match self.files.get_mut(path) {
            Some(slot) => {
                slot.scope = scope;
            }
            None => {
                self.files.insert(
                    path.to_path_buf(),
                    FileSlot {
                        scope,
                        good: HashMap::new(),
                        failed: Vec::new(),
                    },
                );
            }
        }
    }

    /// The generation of the version of `file` that is running now.
    fn generation_of(&self, file: &Path) -> u64 {
        self.scope(file)
            .map_or(self.generation, |scope| scope.generation())
    }

    /// Records a runtime diagnostic for `(file, fn_name)`. Returns whether this is the first
    /// one for that function at its current generation (so the caller prints it).
    fn record_runtime(&mut self, file: &Path, fn_name: &str, diag: HotDiagnostic) -> bool {
        let gen = self.generation_of(file);
        let first = self
            .logged_runtime
            .insert((file.to_path_buf(), fn_name.to_string(), gen));
        let seq = self.next_seq();
        self.runtime_diagnostics
            .insert((file.to_path_buf(), fn_name.to_string()), (seq, diag));
        first
    }
}

/// Process-wide store of parsed `#[hot_ui]` IRs, LKG backups, and diagnostics.
pub struct HotRegistry {
    generation_fast: AtomicU64,
    cache_epoch: AtomicU64,
    has_runtime_errors: AtomicBool,
    inner: RwLock<RegistryInner>,
}

static GLOBAL: OnceLock<HotRegistry> = OnceLock::new();

impl HotRegistry {
    fn new() -> HotRegistry {
        HotRegistry {
            generation_fast: AtomicU64::new(0),
            cache_epoch: AtomicU64::new(1),
            has_runtime_errors: AtomicBool::new(false),
            inner: RwLock::new(RegistryInner::default()),
        }
    }

    /// Returns the process-wide [`HotRegistry`].
    pub fn global() -> &'static HotRegistry {
        GLOBAL.get_or_init(HotRegistry::new)
    }

    /// Current global reload generation (`0` until a file is reloaded).
    #[inline]
    pub fn generation(&self) -> u64 {
        self.generation_fast.load(Ordering::Relaxed)
    }

    /// Monotonically increasing cache epoch (bumped on every reload and `reset_for_test`,
    /// never reset to zero), used by per-callsite TLS caches to avoid stale hits across resets.
    #[inline]
    #[doc(hidden)]
    pub fn cache_epoch(&self) -> u64 {
        self.cache_epoch.load(Ordering::Acquire)
    }

    /// The limits interpreted runs use ([`EvalLimits::default`] until changed).
    pub fn limits(&self) -> EvalLimits {
        self.inner
            .read()
            .map(|g| g.limits)
            .unwrap_or(EvalLimits::DEFAULT)
    }

    /// Sets the limits for every render pass and callback run that starts from now on.
    pub fn set_limits(&self, limits: EvalLimits) {
        if let Ok(mut g) = self.inner.write() {
            g.limits = limits;
        }
    }

    /// Current status snapshot for HUD pills and diagnostics.
    pub fn status(&self) -> HotStatus {
        let g = self.inner.read().expect("hot-ui registry lock poisoned");
        HotStatus {
            generation: g.generation,
            last_reload_ms: g.last_reload_ms,
            active_fns: g.files.values().map(|slot| slot.scope.entry_count()).sum(),
            error_count: g.error_count(),
            diagnostic: g.latest_diagnostic(),
        }
    }

    /// Latest active syntax, lowering, or runtime diagnostic, if any.
    pub fn latest_diagnostic(&self) -> Option<HotDiagnostic> {
        self.inner.read().ok().and_then(|g| g.latest_diagnostic())
    }

    /// Every currently active syntax, lowering, and runtime diagnostic across all files.
    pub fn all_diagnostics(&self) -> Vec<HotDiagnostic> {
        self.inner
            .read()
            .ok()
            .map(|g| g.all_diagnostics())
            .unwrap_or_default()
    }

    /// Registers a wake handler called from the watcher thread or test reloads.
    pub fn add_wake_handler(&self, handler: WakeHandler) {
        if let Ok(mut g) = self.inner.write() {
            g.wake_handlers.push(handler);
        }
    }

    /// Dispatches a [`HotWakeEvent`] to all registered wake handlers.
    pub fn notify_wake(&self, event: HotWakeEvent) {
        let handlers: Vec<WakeHandler> = self
            .inner
            .read()
            .map(|g| g.wake_handlers.clone())
            .unwrap_or_default();
        for h in handlers {
            h(event.clone());
        }
    }

    /// Resolves and caches the canonical path for `meta`, also recording `meta.name` for lazy
    /// cross-file sibling loading.
    pub fn resolve_meta(&self, meta: &HotFnMeta) -> Option<PathBuf> {
        let cache_key = (meta.manifest_dir, meta.file_macro);
        if let Ok(g) = self.inner.read() {
            if let Some(p) = g.registered_paths.get(&cache_key) {
                let fn_recorded = g
                    .registered_fns_by_name
                    .get(meta.name)
                    .is_some_and(|paths| paths.iter().any(|existing| existing == p));
                if fn_recorded {
                    return Some(p.clone());
                }
            }
        }
        let resolved = resolve_source_path(meta.manifest_dir, meta.file_macro)?;
        if let Ok(mut g) = self.inner.write() {
            g.registered_paths.insert(cache_key, resolved.clone());
            g.known_files.insert(resolved.clone());
            g.module_paths.insert(resolved.clone(), meta.module_path);
            let entry = g
                .registered_fns_by_name
                .entry(meta.name.to_string())
                .or_default();
            if !entry.iter().any(|existing| existing == &resolved) {
                entry.push(resolved.clone());
            }
        }
        Some(resolved)
    }

    /// The current [`FileScope`] of `file`, if it has been loaded.
    pub fn file_scope(&self, file: &Path) -> Option<Arc<FileScope>> {
        self.inner.read().ok()?.scope(file).cloned()
    }

    /// Looks up a module-level `const` initializer expression lowered from `file` (folded to a
    /// literal when it is literal arithmetic).
    pub fn lookup_const(&self, file: &Path, name: &str) -> Option<ExprIr> {
        let g = self.inner.read().ok()?;
        match g.scope(file)?.const_item(name)? {
            ScopeConst::Ready(expr) => Some(expr.clone()),
            ScopeConst::NotLowerable(_) => None,
        }
    }

    /// Looks up a same-file `#[hot_ui]` function or lowered private pure helper in `caller_file`.
    pub fn lookup_same_file_fn(&self, caller_file: &Path, name: &str) -> Option<Arc<HotFnIr>> {
        if self.generation() == 0 {
            return None;
        }
        let g = self.inner.read().ok()?;
        g.scope(caller_file)?
            .resolve_fn(&[name.to_string()])?
            .ok()
            .cloned()
    }

    /// Looks up the active interpreted IR for `meta`, if that function has been hot-reloaded.
    ///
    /// Returns `None` while `generation == 0` or before `meta`'s file has been reloaded, letting
    /// the caller run the compiled `__hot_cold_<fn>` body at native speed.
    pub fn lookup(&self, meta: &HotFnMeta) -> Option<Arc<HotFnIr>> {
        self.lookup_with_lkg(meta).map(|(ir, _)| ir)
    }

    /// Looks up both the IR to run for `meta` and the Last-Known-Good IR to fall back to if it
    /// fails at run time.
    pub fn lookup_with_lkg(
        &self,
        meta: &HotFnMeta,
    ) -> Option<(Arc<HotFnIr>, Option<Arc<HotFnIr>>)> {
        self.resolve_fn(meta)
            .map(|r| (r.ir, r.fallback.map(|(_, ir)| ir)))
    }

    /// The function `meta` resolved for one render (`None` runs the compiled body).
    pub(crate) fn resolve_fn(&self, meta: &HotFnMeta) -> Option<ResolvedFn> {
        if self.generation() == 0 {
            return None;
        }
        let cache_key = (meta.manifest_dir, meta.file_macro);
        {
            let g = self.inner.read().ok()?;
            if let Some(path) = g.registered_paths.get(&cache_key) {
                return g.resolve(path, meta.name);
            }
        }
        let path = self.resolve_meta(meta)?;
        self.inner.read().ok()?.resolve(&path, meta.name)
    }

    /// Looks up the previous Last-Known-Good IR for `meta` (used if the newest IR fails at
    /// runtime evaluation).
    pub fn lookup_previous_lkg(&self, meta: &HotFnMeta) -> Option<Arc<HotFnIr>> {
        self.resolve_fn(meta)?.fallback.map(|(_, ir)| ir)
    }

    /// Records that the `#[hot_ui]` function `name` rendered cleanly in `scope`, the current
    /// scope of its file: that scope becomes its newest last-known-good version.
    pub(crate) fn mark_good(&self, scope: &Arc<FileScope>, name: &str) {
        let known = self.inner.read().ok().is_some_and(|g| {
            g.files
                .get(scope.path())
                .and_then(|slot| slot.good.get(name))
                .is_some_and(|good| good.is_newest(scope))
        });
        if known {
            return;
        }
        if let Ok(mut g) = self.inner.write() {
            if let Some(slot) = g.files.get_mut(scope.path()) {
                if Arc::ptr_eq(&slot.scope, scope) {
                    slot.good.entry(name.to_string()).or_default().record(scope);
                }
            }
        }
        self.cache_epoch.fetch_add(1, Ordering::Release);
    }

    /// Records that the `#[hot_ui]` function `name` failed at run time in `scope` (a version of
    /// its file) on a backend that does not try a failed version again: until a file is
    /// reloaded, the function resolves past that version to its fallback, or to the compiled
    /// body.
    pub(crate) fn mark_failed(&self, scope: &Arc<FileScope>, name: &str) {
        let Ok(mut g) = self.inner.write() else {
            return;
        };
        let Some(slot) = g.files.get_mut(scope.path()) else {
            return;
        };
        if slot.failed(name, scope) {
            return;
        }
        slot.failed.push((name.to_string(), scope.clone()));
        drop(g);
        self.cache_epoch.fetch_add(1, Ordering::Release);
    }

    /// Looks up a sibling `#[hot_ui]` function or same-file pure helper by name (preferring
    /// `caller_file`), lazily loading defining files registered via `#[hot_ui]` metadata on first
    /// cross-file call.
    pub fn lookup_sibling(&self, caller_file: &Path, name: &str) -> Option<Arc<HotFnIr>> {
        if let Some(ir) = self.lookup_same_file_fn(caller_file, name) {
            return Some(ir);
        }
        self.sibling_scoped(caller_file, &[name.to_string()])
            .map(|(_, ir)| ir)
    }

    /// Looks up a qualified sibling call (`mod_name::fn_name`), falling back to lazy-loading an
    /// adjacent `<mod_name>.rs` or `<mod_name>/mod.rs` file if not yet registered.
    pub fn lookup_sibling_path(&self, caller_file: &Path, segs: &[String]) -> Option<Arc<HotFnIr>> {
        if let [name] = segs {
            if let Some(ir) = self.lookup_same_file_fn(caller_file, name) {
                return Some(ir);
            }
        }
        self.sibling_scoped(caller_file, segs).map(|(_, ir)| ir)
    }

    /// A `#[hot_ui]` function of another file (by bare name, or `mod_name::name` for an adjacent
    /// module file), with the scope it runs in. Loads the defining file on first use.
    pub(crate) fn sibling_scoped(&self, caller_file: &Path, segs: &[String]) -> Option<ScopedFn> {
        self.sibling_target(caller_file, segs).ok().flatten()
    }

    /// The `#[hot_ui]` function of another file that the call path `segs` in `caller_file`
    /// names, with the scope it runs in, loading the defining file on first use. The file is
    /// chosen by the path (`rows_a::rows`, `super::rows_a::rows`) or by the caller's `use` of
    /// the name, never by which file was loaded last: `Err` when several loaded files define the
    /// name and nothing tells them apart.
    pub(crate) fn sibling_target(
        &self,
        caller_file: &Path,
        segs: &[String],
    ) -> Result<Option<ScopedFn>, String> {
        if self.generation() == 0 {
            return Ok(None);
        }
        if segs.is_empty() {
            return Ok(None);
        }
        let (target, lazy_candidates) = {
            let Ok(g) = self.inner.read() else {
                return Ok(None);
            };
            // The name as the defining file declares it (`use b::label as shout`: `label`).
            let target = CallTarget::new(g.scope(caller_file).map(Arc::as_ref), segs);
            let name = target.name.as_str();
            if let Some(paths) = g.entry_index.get(name) {
                if let Some(path) = target.pick(&g, caller_file, paths)? {
                    if let Some(scope) = g.scope(&path) {
                        if let Some(ir) = scope.entry_fn(name) {
                            return Ok(Some((scope.clone(), ir.clone())));
                        }
                    }
                }
            }
            let unloaded: Vec<PathBuf> = g
                .registered_fns_by_name
                .get(name)
                .map(|paths| {
                    paths
                        .iter()
                        .filter(|p| !g.files.contains_key(*p))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default();
            // The files the path names first; any file defining the name when none is.
            let named: Vec<PathBuf> = unloaded
                .iter()
                .filter(|p| target.names(&g, p))
                .cloned()
                .collect();
            let lazy = if named.is_empty() { unloaded } else { named };
            (target, lazy)
        };
        let name = target.name.as_str();
        let from_file = |path: &Path| -> Option<ScopedFn> {
            let scope = self.file_scope(path)?;
            let ir = scope.resolve_fn(&[name.to_string()])?.ok()?.clone();
            Some((scope, ir))
        };
        Ok(self.lazy_sibling(caller_file, segs, lazy_candidates, from_file))
    }

    /// The path outside the watched files that `segs`, written in `caller_file`, stands for
    /// when a `use` brought part of it in: a name the file imports (`use kit::Button as B;`
    /// makes `B::new` `kit::Button::new`), or a name another watched file brings in and the path
    /// reaches through it (`a.rs` has `pub use kit::Badge;`, so `crate::a::Badge::new`, and
    /// `Badge::new` after `use crate::a::Badge;` or `use crate::a::*;`, are
    /// `kit::Badge::new`). `None` when no `use` is involved.
    pub(crate) fn reexported_path(
        &self,
        caller_file: &Path,
        segs: &[String],
    ) -> Option<Vec<String>> {
        let g = self.inner.read().ok()?;
        let mut file = caller_file.to_path_buf();
        let mut path = segs.to_vec();
        let mut changed = false;
        for _ in 0..16 {
            let scope = g.scope(&file)?;
            let first = path.first()?.clone();
            let named = |i: &&crate::resolve::Import| i.local.as_deref() == Some(first.as_str());
            if let Some(imp) = scope.file_uses().iter().find(named) {
                path = imp.path.iter().chain(&path[1..]).cloned().collect();
                changed = true;
            } else if path.len() > 1 {
                // A glob of another watched file that imports the name.
                let via_glob = scope
                    .file_uses()
                    .iter()
                    .filter(|i| i.local.is_none())
                    .find_map(|i| {
                        let from = g.watched_module(&strip_relative(&i.path))?;
                        let imp = g.scope(&from)?.file_uses().iter().find(named)?.clone();
                        Some((from, imp))
                    });
                if let Some((from, imp)) = via_glob {
                    path = imp.path.iter().chain(&path[1..]).cloned().collect();
                    file = from;
                    changed = true;
                    continue;
                }
            }
            // A module path naming another watched file, then a name that file imports.
            let rel = strip_relative(&path);
            let mut moved = false;
            for k in (1..rel.len()).rev() {
                let Some(from) = g.watched_module(&rel[..k]) else {
                    continue;
                };
                let imported = g.scope(&from).and_then(|s| {
                    s.file_uses()
                        .iter()
                        .find(|i| i.local.as_deref() == Some(rel[k].as_str()))
                        .cloned()
                });
                if let Some(imp) = imported {
                    path = imp.path.iter().chain(&rel[k + 1..]).cloned().collect();
                    file = from;
                    changed = true;
                    moved = true;
                }
                break;
            }
            if !moved {
                break;
            }
        }
        changed.then_some(path)
    }

    /// The defining file of a cross-file call that is not loaded yet: one of `candidates`, or
    /// the module file next to the caller that a qualified path names.
    fn lazy_sibling(
        &self,
        caller_file: &Path,
        segs: &[String],
        candidates: Vec<PathBuf>,
        from_file: impl Fn(&Path) -> Option<ScopedFn>,
    ) -> Option<ScopedFn> {
        let lazy_candidates = candidates;
        for candidate in lazy_candidates {
            if self.lazy_load_file(&candidate) {
                if let Some(found) = from_file(&candidate) {
                    return Some(found);
                }
            }
        }
        if segs.len() < 2 {
            return None;
        }
        let mod_name = segs[segs.len() - 2].as_str();
        if matches!(mod_name, "self" | "super" | "crate") {
            return None;
        }
        let dir = caller_file.parent()?;
        for candidate in [
            dir.join(format!("{mod_name}.rs")),
            dir.join(mod_name).join("mod.rs"),
        ] {
            if candidate.is_file() {
                let canon = std::fs::canonicalize(&candidate).unwrap_or(candidate);
                if self.lazy_load_file(&canon) {
                    if let Some(found) = from_file(&canon) {
                        return Some(found);
                    }
                }
            }
        }
        None
    }

    /// Lazily loads a file from disk (its scope, if it is not loaded yet) without emitting wake
    /// events or bumping the user-visible reload generation.
    fn lazy_load_file(&self, path: &Path) -> bool {
        if self
            .inner
            .read()
            .ok()
            .is_some_and(|g| g.files.contains_key(path))
        {
            return true;
        }
        if !path.is_file() {
            return false;
        }
        let Ok(source) = std::fs::read_to_string(path) else {
            return false;
        };
        if !source.contains("hot_ui") {
            return false;
        }
        let Ok((mut scope, _)) = crate::lower::lower_file_scope(path, &source) else {
            return false;
        };
        let Ok(mut g) = self.inner.write() else {
            return false;
        };
        if g.files.contains_key(path) {
            return true;
        }
        scope.set_generation(g.generation);
        g.install(path, Arc::new(scope));
        drop(g);
        self.cache_epoch.fetch_add(1, Ordering::Release);
        true
    }

    /// Records a runtime evaluation error (without a specific function name), prints it once per
    /// generation to stderr, and keeps LKG active.
    pub fn record_runtime_error(&self, diag: HotDiagnostic) {
        let file = diag.file.clone();
        self.record_runtime_error_for(&file, "", diag);
    }

    /// Records a runtime evaluation error scoped to `(file, fn_name)`, printing it to stderr once
    /// per version of that function (not once per frame) while keeping LKG active.
    pub fn record_runtime_error_for(&self, file: &Path, fn_name: &str, diag: HotDiagnostic) {
        let line = diag.one_line();
        if self.record_quietly(file, fn_name, diag) {
            eprintln!("[hot-ui] {line}");
        }
    }

    /// Records a runtime diagnostic without printing it; returns whether it is the first for
    /// this function at its current generation (the caller prints that one).
    pub(crate) fn record_quietly(&self, file: &Path, fn_name: &str, diag: HotDiagnostic) -> bool {
        let Ok(mut g) = self.inner.write() else {
            return false;
        };
        let first = g.record_runtime(file, fn_name, diag);
        self.has_runtime_errors.store(true, Ordering::Release);
        first
    }

    /// Clears the runtime diagnostic for `(file, fn_name)` after a clean render frame.
    #[inline]
    pub fn clear_runtime_error(&self, file: &Path, fn_name: &str) {
        if !self.has_runtime_errors.load(Ordering::Relaxed) {
            return;
        }
        if let Ok(mut g) = self.inner.write() {
            g.runtime_diagnostics
                .remove(&(file.to_path_buf(), fn_name.to_string()));
            if g.runtime_diagnostics.is_empty() {
                self.has_runtime_errors.store(false, Ordering::Release);
            }
        }
    }

    /// Logs a dev-only warning once per `(file, fn_name, remaining_slots)` when an interpreted
    /// view returns without taking every slot provided in `HotSlots`.
    pub(crate) fn warn_unused_slots(&self, file: &Path, fn_name: &str, remaining: Vec<String>) {
        if remaining.is_empty() {
            return;
        }
        if let Ok(mut g) = self.inner.write() {
            let key = (file.to_path_buf(), fn_name.to_string(), remaining.clone());
            if g.warned_unused_slots.insert(key) {
                eprintln!(
                    "[hot-ui] warning: unused slot(s) in `{fn_name}` ({}): {}",
                    file.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("unknown"),
                    remaining.join(", ")
                );
            }
        }
    }

    /// Clears all active diagnostics.
    pub fn clear_diagnostic(&self) {
        if let Ok(mut g) = self.inner.write() {
            g.file_diagnostics.clear();
            g.runtime_diagnostics.clear();
            g.logged_runtime.clear();
            self.has_runtime_errors.store(false, Ordering::Release);
        }
    }

    /// Reloads a `.rs` file from disk, parsing and lowering every `#[hot_ui]` function in it.
    pub fn reload_file(&self, path: &Path) -> Result<u64, HotDiagnostic> {
        // Taken before reading: a reload that read the file earlier never replaces one that
        // read it later, however the two interleave across threads.
        let read_at = crate::scope::next_scope_version();
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let source = std::fs::read_to_string(&canonical).map_err(|e| HotDiagnostic {
            file: canonical.clone(),
            line: 1,
            col: 1,
            message: format!("could not read source file: {e}"),
            hint: None,
        })?;
        self.reload_read_at(&canonical, &source, true, read_at)
    }

    /// Parses `source` as if `path` were saved on disk, updating every `#[hot_ui]` function in
    /// `source`, incrementing `generation`, and preserving LKG on syntax/lowering errors.
    ///
    /// Intended for deterministic headless tests without touching disk or waiting on OS file
    /// system watchers. `path` may be an absolute path, a workspace-relative `file!()` path, or
    /// any suffix matching a registered source path.
    pub fn reload_source_for_test(
        path: impl AsRef<Path>,
        source: &str,
    ) -> Result<u64, HotDiagnostic> {
        let reg = Self::global();
        let resolved = reg.resolve_test_path(path.as_ref());
        reg.reload_source_inner(&resolved, source, false)
    }

    /// Variant of [`Self::reload_source_for_test`] taking `(manifest_dir, file_macro)` directly
    /// (for example `env!("CARGO_MANIFEST_DIR"), file!()`).
    pub fn reload_file_for_test(
        manifest_dir: &str,
        file_macro: &str,
        source: &str,
    ) -> Result<u64, HotDiagnostic> {
        let reg = Self::global();
        let resolved = resolve_source_path(manifest_dir, file_macro)
            .unwrap_or_else(|| PathBuf::from(file_macro));
        reg.reload_source_inner(&resolved, source, false)
    }

    /// Resets all hot-reloaded IR and diagnostics, and the limits to their defaults (intended
    /// for isolated unit tests).
    pub fn reset_for_test(&self) {
        self.generation_fast.store(0, Ordering::Release);
        self.has_runtime_errors.store(false, Ordering::Release);
        if let Ok(mut g) = self.inner.write() {
            g.generation = 0;
            g.last_reload_ms = 0.0;
            g.limits = EvalLimits::DEFAULT;
            g.files.clear();
            g.entry_index.clear();
            g.file_diagnostics.clear();
            g.runtime_diagnostics.clear();
            g.logged_runtime.clear();
            g.warned_unused_slots.clear();
        }
        self.cache_epoch.fetch_add(1, Ordering::Release);
    }

    fn resolve_test_path(&self, raw: &Path) -> PathBuf {
        if raw.is_file() {
            return std::fs::canonicalize(raw).unwrap_or_else(|_| raw.to_path_buf());
        }
        if let Ok(cwd) = std::env::current_dir() {
            if let Some(p) = resolve_source_path(&cwd.to_string_lossy(), &raw.to_string_lossy()) {
                return p;
            }
        }
        if let Ok(g) = self.inner.read() {
            for known in &g.known_files {
                if known == raw || known.ends_with(raw) {
                    return known.clone();
                }
            }
        }
        raw.to_path_buf()
    }

    fn reload_source_inner(
        &self,
        path: &Path,
        source: &str,
        emit_wake: bool,
    ) -> Result<u64, HotDiagnostic> {
        self.reload_read_at(path, source, emit_wake, crate::scope::next_scope_version())
    }

    /// Whether a newer read of `path` than `read_at` is installed already.
    fn superseded(&self, path: &Path, read_at: u64) -> bool {
        self.inner
            .read()
            .ok()
            .is_some_and(|g| g.scope(path).is_some_and(|s| s.version() > read_at))
    }

    /// Reloads `path` from `source`, read at `read_at`: one installs only if no later read of
    /// the file is installed (an earlier read finishing last leaves the newer text in place).
    fn reload_read_at(
        &self,
        path: &Path,
        source: &str,
        emit_wake: bool,
        read_at: u64,
    ) -> Result<u64, HotDiagnostic> {
        // Fast skip for regular `.rs` files that contain no `#[hot_ui]` attribute and have no
        // previously loaded hot functions (avoids running `syn::parse_file` on multi-thousand-line
        // non-hot files on save).
        if !source.contains("hot_ui") {
            let loaded = self
                .inner
                .read()
                .ok()
                .is_some_and(|g| g.files.contains_key(path));
            if !loaded {
                return Ok(self.generation());
            }
        }

        let started = Instant::now();
        let (mut scope, errors) = match crate::lower::lower_file_scope(path, source) {
            Ok(lowered) => lowered,
            Err(diag) => {
                if self.superseded(path, read_at) {
                    return Ok(self.generation());
                }
                // Syntax error: the file's current scope stays as it is, and the diagnostic is
                // recorded for this file only (leaving other files' diagnostics untouched).
                eprintln!("[hot-ui] {}", diag.one_line());
                if let Ok(mut g) = self.inner.write() {
                    let seq = g.next_seq();
                    g.file_diagnostics
                        .insert(path.to_path_buf(), vec![(seq, diag.clone())]);
                }
                if emit_wake {
                    self.notify_wake(HotWakeEvent::SourceError {
                        diagnostic: diag.clone(),
                    });
                }
                return Err(diag);
            }
        };

        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let first_err = errors.first().cloned();
        scope.set_version(read_at);
        let new_gen = {
            let mut g = self.inner.write().expect("hot-ui registry lock poisoned");
            if g.scope(path).is_some_and(|s| s.version() > read_at) {
                // A later read of this file is installed: this older text changes nothing.
                return Ok(g.generation);
            }
            if scope.entry_count() > 0 {
                g.generation = g.generation.wrapping_add(1);
                g.last_reload_ms = elapsed_ms;
                self.generation_fast.store(g.generation, Ordering::Release);
            }
            scope.set_generation(g.generation);
            let entry_names: Vec<String> = scope.entry_names().map(str::to_string).collect();
            g.install(path, Arc::new(scope));
            for name in entry_names {
                g.runtime_diagnostics.remove(&(path.to_path_buf(), name));
            }
            g.warned_unused_slots.retain(|(p, _, _)| p != path);

            if !errors.is_empty() {
                let mut entries = Vec::with_capacity(errors.len());
                for err in &errors {
                    eprintln!("[hot-ui] {}", err.one_line());
                    let seq = g.next_seq();
                    entries.push((seq, err.clone()));
                }
                g.file_diagnostics.insert(path.to_path_buf(), entries);
            } else {
                // Clean reload of THIS file clears only THIS file's diagnostics.
                g.file_diagnostics.remove(path);
                g.runtime_diagnostics.retain(|(p, _), _| p != path);
                if g.runtime_diagnostics.is_empty() {
                    self.has_runtime_errors.store(false, Ordering::Release);
                }
            }
            let current_gen = g.generation;
            drop(g);
            self.cache_epoch.fetch_add(1, Ordering::Release);
            current_gen
        };

        if let Some(err) = first_err {
            if emit_wake {
                self.notify_wake(HotWakeEvent::SourceError {
                    diagnostic: err.clone(),
                });
            }
            return Err(err);
        }

        if emit_wake {
            self.notify_wake(HotWakeEvent::SourceReloaded {
                generation: new_gen,
                path: path.to_path_buf(),
                elapsed_ms,
            });
        }
        Ok(new_gen)
    }
}

/// A function together with the file scope it was read from.
type ScopedFn = (Arc<FileScope>, Arc<HotFnIr>);

/// The module a cross-file call path names, as far as the path and the caller's `use`s tell.
struct CallTarget {
    /// The function's name.
    name: String,
    /// The module segments before the name, after the caller's imports are applied, without
    /// leading `crate`, `self` and `super` (`["ui", "rows_a"]` for `crate::ui::rows_a::rows`).
    module: Vec<String>,
    /// `self::name`: the caller's own file.
    own_file: bool,
    /// For a bare name the caller does not import by name: the modules its glob imports name.
    globs: Vec<Vec<String>>,
}

impl CallTarget {
    fn new(caller: Option<&FileScope>, segs: &[String]) -> Self {
        let mut full = segs.to_vec();
        if let (Some(scope), Some(first)) = (caller, segs.first()) {
            let named = |i: &&crate::resolve::Import| i.local.as_ref() == Some(first);
            if let Some(imported) = scope.file_uses().iter().find(named) {
                full = imported.path.clone();
                full.extend(segs[1..].iter().cloned());
            }
        }
        let name = full.pop().unwrap_or_default();
        let own_file = full.len() == 1 && full[0] == "self";
        let module = strip_relative(&full);
        let globs = match caller {
            Some(scope) if segs.len() == 1 && module.is_empty() => scope
                .file_uses()
                .iter()
                .filter(|i| i.local.is_none())
                .map(|i| strip_relative(&i.path))
                .filter(|m| !m.is_empty())
                .collect(),
            _ => Vec::new(),
        };
        CallTarget {
            name,
            module,
            own_file,
            globs,
        }
    }

    /// Whether the file at `path` can be the module the call names.
    fn names(&self, g: &RegistryInner, path: &Path) -> bool {
        if !self.module.is_empty() {
            return module_matches(g, path, &self.module) > 0;
        }
        self.globs.is_empty() || self.globs.iter().any(|m| module_matches(g, path, m) > 0)
    }

    /// The one file of `paths` (the loaded files defining the name) that the call names: the
    /// caller's own file when it is one of them, else the one the module path or a glob import
    /// matches best (a file in the caller's directory winning a tie). `Err` when several remain.
    fn pick(
        &self,
        g: &RegistryInner,
        caller_file: &Path,
        paths: &[PathBuf],
    ) -> Result<Option<PathBuf>, String> {
        if self.own_file || (self.module.is_empty() && paths.iter().any(|p| p == caller_file)) {
            return Ok(paths.iter().find(|p| *p == caller_file).cloned());
        }
        let score = |p: &PathBuf| -> usize {
            if !self.module.is_empty() {
                module_matches(g, p, &self.module)
            } else if self.globs.is_empty() {
                1
            } else {
                self.globs
                    .iter()
                    .map(|m| module_matches(g, p, m))
                    .max()
                    .unwrap_or(0)
            }
        };
        let best = paths.iter().map(score).max().unwrap_or(0);
        if best == 0 {
            // No file is the module the path names (a re-export, say): the one file that
            // defines the name, as before; several are ambiguous.
            return match paths {
                [one] => Ok(Some(one.clone())),
                _ => Err(self.ambiguous(paths.iter())),
            };
        }
        let mut found: Vec<&PathBuf> = paths.iter().filter(|p| score(p) == best).collect();
        if found.len() > 1 {
            let near: Vec<&PathBuf> = found
                .iter()
                .copied()
                .filter(|p| p.parent() == caller_file.parent())
                .collect();
            if !near.is_empty() {
                found = near;
            }
        }
        match found.as_slice() {
            [one] => Ok(Some((*one).clone())),
            many => Err(self.ambiguous(many.iter().copied())),
        }
    }

    fn ambiguous<'p>(&self, paths: impl Iterator<Item = &'p PathBuf>) -> String {
        let mut files: Vec<String> = paths.map(|p| p.display().to_string()).collect();
        files.sort();
        format!(
            "`{}` is defined in several watched files ({}); call it by its module path",
            self.name,
            files.join(", ")
        )
    }
}

/// `path` without its leading `crate`, `self` and `super` segments.
fn strip_relative(path: &[String]) -> Vec<String> {
    path.iter()
        .skip_while(|s| matches!(s.as_str(), "crate" | "self" | "super"))
        .cloned()
        .collect()
}

/// How many trailing segments of `module` the module of the file at `path` ends with (0 when
/// it is not that module): by the `module_path!()` its `#[hot_ui]` functions registered, else
/// by its file name (`rows_a.rs`, or `rows_a/mod.rs`).
fn module_matches(g: &RegistryInner, path: &Path, module: &[String]) -> usize {
    let own: Vec<String> = match g.module_paths.get(path) {
        Some(mp) => mp.split("::").map(str::to_string).collect(),
        None => file_module(path).into_iter().collect(),
    };
    own.iter()
        .rev()
        .zip(module.iter().rev())
        .take_while(|(a, b)| a == b)
        .count()
}

/// The module name a file declares by its name: its stem, or its directory for `mod.rs`.
fn file_module(path: &Path) -> Option<String> {
    let stem = path.file_stem()?.to_str()?;
    if matches!(stem, "mod" | "lib" | "main") {
        return path.parent()?.file_name()?.to_str().map(str::to_string);
    }
    Some(stem.to_string())
}

/// Convenience helper returning the latest hot-reload diagnostic from the global registry.
pub fn latest_diagnostic() -> Option<HotDiagnostic> {
    HotRegistry::global().latest_diagnostic()
}

/// Convenience helper returning every active hot-reload diagnostic across all files.
pub fn all_diagnostics() -> Vec<HotDiagnostic> {
    HotRegistry::global().all_diagnostics()
}

/// Convenience helper returning the current [`HotStatus`] snapshot from the global registry.
pub fn status() -> HotStatus {
    HotRegistry::global().status()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_workspace_relative_file_macro_paths() {
        // Simulates Cargo workspace: manifest_dir = `<ws>/crates/hot-ui`,
        // file_macro = `crates/hot-ui/src/registry.rs`.
        let manifest = env!("CARGO_MANIFEST_DIR");
        let file_macro = file!();
        let resolved = resolve_source_path(manifest, file_macro)
            .expect("should resolve registry.rs across workspace ancestors");
        assert!(resolved.is_file());
        assert!(resolved.ends_with("src/registry.rs"), "{resolved:?}");
    }

    #[test]
    fn levenshtein_finds_method_typos() {
        let methods = ["gap_1", "gap_2", "gap_4", "px_2", "rounded_md", "bg"];
        assert_eq!(closest_match("gap_22", methods), Some("gap_2"));
        assert_eq!(closest_match("roundd_md", methods), Some("rounded_md"));
        assert_eq!(closest_match("completely_unrelated_xyz", methods), None);
    }

    #[test]
    fn a_reload_that_read_the_file_earlier_never_replaces_a_later_one() {
        let reg = HotRegistry::new();
        let path = PathBuf::from("/virtual/read_order.rs");
        let body = |reg: &HotRegistry| {
            let scope = reg.file_scope(&path).expect("loaded");
            format!("{:?}", scope.entry_fn("demo").expect("demo").body)
        };
        // Two reloads of one file interleave: the first reads the old text, the second the new
        // one, and the second finishes first.
        let old_read = crate::scope::next_scope_version();
        let new_read = crate::scope::next_scope_version();
        reg.reload_read_at(&path, "#[hot_ui] fn demo() -> i64 { 2 }", false, new_read)
            .unwrap();
        let installed = body(&reg);
        let gen = reg.generation();
        assert_eq!(
            reg.reload_read_at(&path, "#[hot_ui] fn demo() -> i64 { 1 }", false, old_read),
            Ok(gen),
            "the older read changes nothing"
        );
        assert_eq!(body(&reg), installed);
        assert_eq!(reg.generation(), gen);
        // Its syntax errors are stale too.
        assert_eq!(
            reg.reload_read_at(&path, "#[hot_ui] fn demo( {", false, old_read),
            Ok(gen)
        );
        assert!(reg.all_diagnostics().is_empty());
        // A later read replaces it as usual.
        reg.reload_source_inner(&path, "#[hot_ui] fn demo() -> i64 { 3 }", false)
            .unwrap();
        assert_ne!(body(&reg), installed);
    }

    #[test]
    fn a_failing_view_is_printed_once_per_version() {
        let reg = HotRegistry::new();
        let path = PathBuf::from("/virtual/log_once.rs");
        let diag = |line| HotDiagnostic {
            file: path.clone(),
            line,
            col: 1,
            message: "limit exceeded: render fuel".into(),
            hint: None,
        };
        reg.reload_source_inner(&path, "#[hot_ui] fn demo() -> i64 { 1 }", false)
            .unwrap();
        assert!(
            reg.record_quietly(&path, "demo", diag(1)),
            "first failure prints"
        );
        assert!(
            !reg.record_quietly(&path, "demo", diag(1)),
            "the next frame does not"
        );
        assert!(
            reg.record_quietly(&path, "other", diag(2)),
            "another function prints"
        );
        assert_eq!(reg.latest_diagnostic().map(|d| d.line), Some(2));

        // A new version of the file prints again, once.
        reg.reload_source_inner(&path, "#[hot_ui] fn demo() -> i64 { 2 }", false)
            .unwrap();
        assert!(
            reg.all_diagnostics().is_empty(),
            "a clean reload clears them"
        );
        assert!(reg.record_quietly(&path, "demo", diag(3)));
        assert!(!reg.record_quietly(&path, "demo", diag(3)));
    }

    #[test]
    fn lkg_survives_syntax_error_and_reports_diagnostic() {
        let reg = HotRegistry::new();
        let path_a = PathBuf::from("/virtual/lkg_test_a.rs");
        let path_b = PathBuf::from("/virtual/lkg_test_b.rs");
        let g1 = reg
            .reload_source_inner(&path_a, "#[hot_ui] fn demo() -> i64 { 42 }", false)
            .expect("valid v1");
        assert_eq!(g1, 1);
        assert!(reg.latest_diagnostic().is_none());
        assert!(reg.all_diagnostics().is_empty());

        let err = reg
            .reload_source_inner(
                &path_a,
                "#[hot_ui] fn demo() -> i64 { div().gap_2( }",
                false,
            )
            .expect_err("broken v2 must fail");
        assert!(err.line >= 1);
        assert!(reg.latest_diagnostic().is_some());
        assert_eq!(reg.all_diagnostics().len(), 1);

        // Saving healthy File B MUST NOT wipe File A's active LKG diagnostic!
        reg.reload_source_inner(&path_b, "#[hot_ui] fn other() -> i64 { 7 }", false)
            .expect("healthy file B reloads cleanly");
        assert_eq!(reg.all_diagnostics().len(), 1);
        assert_eq!(
            reg.latest_diagnostic().as_ref().map(|d| d.file.as_path()),
            Some(path_a.as_path())
        );

        // Multi-function lowering errors in one file are all retained.
        let _ = reg.reload_source_inner(
            &path_b,
            "#[hot_ui] fn b1() { unsafe {}; }\n#[hot_ui] fn b2() { unsafe {}; }",
            false,
        );
        assert_eq!(reg.all_diagnostics().len(), 3);

        // Fixing File B clears only File B's diagnostics; File A's stays.
        reg.reload_source_inner(&path_b, "#[hot_ui] fn b1() -> i64 { 1 }", false)
            .expect("fixed B");
        assert_eq!(reg.all_diagnostics().len(), 1);

        // Fixing File A clears everything.
        reg.reload_source_inner(&path_a, "#[hot_ui] fn demo() -> i64 { 99 }", false)
            .expect("fixed A");
        assert!(reg.all_diagnostics().is_empty());
        assert!(reg.latest_diagnostic().is_none());

        // LKG is still active!
        let g = reg.inner.read().unwrap();
        assert!(g.scope(&path_a).unwrap().entry_fn("demo").is_some());
    }
}
