//! Global hot-reload registry: Cargo-workspace source path resolution, Last-Known-Good (LKG)
//! IR storage, diagnostics with Levenshtein typo hints, and watcher wake dispatch.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::task::{Context as TaskContext, Poll, Waker};
use std::time::Instant;

use crate::ir::{ExprIr, HotFileConsts, HotFnIr};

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

/// A parse, lowering, or runtime evaluation error from an interpreted hot view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotDiagnostic {
    /// Source file where the error occurred.
    pub file: PathBuf,
    /// 1-based line number.
    pub line: u32,
    /// 1-based column number.
    pub col: u32,
    /// Human-readable error message.
    pub message: String,
    /// Optional suggestion (for example `"Did you mean '.gap_2()'?"`).
    pub hint: Option<String>,
}

impl HotDiagnostic {
    /// Short `basename:line:col` location for compact status badges.
    pub fn short_location(&self) -> String {
        let file = self
            .file
            .file_name()
            .and_then(|n| n.to_str())
            .map(str::to_string)
            .unwrap_or_else(|| self.file.display().to_string());
        format!("{file}:{}:{}", self.line, self.col)
    }

    /// Single-line summary suitable for stderr logs and UI status badges.
    pub fn one_line(&self) -> String {
        match &self.hint {
            Some(hint) => format!("{}: {} ({hint})", self.short_location(), self.message),
            None => format!("{}: {}", self.short_location(), self.message),
        }
    }
}

impl fmt::Display for HotDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: {}",
            self.file.display(),
            self.line,
            self.col,
            self.message
        )?;
        if let Some(hint) = &self.hint {
            write!(f, " — {hint}")?;
        }
        Ok(())
    }
}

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

/// Computes the Levenshtein edit distance between two ASCII/UTF-8 identifiers.
pub fn levenshtein(a: &str, b: &str) -> usize {
    let a_chars: Vec<char> = a.chars().collect();
    let b_chars: Vec<char> = b.chars().collect();
    let m = a_chars.len();
    let n = b_chars.len();
    if m == 0 {
        return n;
    }
    if n == 0 {
        return m;
    }
    let mut prev: Vec<usize> = (0..=n).collect();
    let mut curr = vec![0usize; n + 1];
    for (i, &ac) in a_chars.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[n]
}

/// Finds the closest candidate to `typo` within a small edit distance, for error hints.
pub fn closest_match<'a>(
    typo: &str,
    candidates: impl IntoIterator<Item = &'a str>,
) -> Option<&'a str> {
    let max_dist = match typo.len() {
        0..=2 => 1,
        3..=5 => 2,
        _ => 3,
    };
    let mut best: Option<(&'a str, usize)> = None;
    for cand in candidates {
        if cand == typo {
            continue;
        }
        let dist = levenshtein(typo, cand);
        if dist <= max_dist && best.is_none_or(|(_, d)| dist < d) {
            best = Some((cand, dist));
        }
    }
    best.map(|(s, _)| s)
}

#[derive(Default)]
struct RegistryInner {
    generation: u64,
    last_reload_ms: f64,
    /// Current IR per `(canonical_path, fn_name)`.
    active: HashMap<(PathBuf, String), Arc<HotFnIr>>,
    /// Previous valid IR per `(canonical_path, fn_name)` for runtime LKG rollback.
    previous_lkg: HashMap<(PathBuf, String), Arc<HotFnIr>>,
    /// Index by bare function name for dynamic sibling `#[hot_ui]` calls.
    by_name: HashMap<String, Vec<(PathBuf, Arc<HotFnIr>)>>,
    /// Best-effort lowered same-file private/pure helper functions per `(canonical_path, fn_name)`.
    helpers: HashMap<(PathBuf, String), Arc<HotFnIr>>,
    /// Per-file lowered module-level `const` items.
    file_consts: HashMap<PathBuf, Arc<HotFileConsts>>,
    /// Known resolved source paths registered by `#[hot_ui]` wrappers at runtime.
    registered_paths: HashMap<(&'static str, &'static str), PathBuf>,
    /// Index from `#[hot_ui]` function name to defining source path(s) for lazy cross-file load.
    registered_fns_by_name: HashMap<String, Vec<PathBuf>>,
    /// All canonical files that have ever been registered or loaded.
    known_files: HashSet<PathBuf>,
    /// Canonical files that currently hold at least one active `#[hot_ui]` function.
    active_files: HashSet<PathBuf>,
    /// Monotonic sequence counter for ordering diagnostics across files and functions.
    diag_seq: u64,
    /// Syntax and lowering diagnostics per file (cleared only when that file reloads cleanly).
    file_diagnostics: BTreeMap<PathBuf, Vec<(u64, HotDiagnostic)>>,
    /// Runtime evaluation diagnostics per `(file, fn_name)` (cleared on clean render or reload).
    runtime_diagnostics: BTreeMap<(PathBuf, String), (u64, HotDiagnostic)>,
    /// Last stderr diagnostic key printed, so 60fps repaints don't spam the console.
    last_logged_error: Option<(u64, String)>,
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
    /// Returns the process-wide [`HotRegistry`].
    pub fn global() -> &'static HotRegistry {
        GLOBAL.get_or_init(|| HotRegistry {
            generation_fast: AtomicU64::new(0),
            cache_epoch: AtomicU64::new(1),
            has_runtime_errors: AtomicBool::new(false),
            inner: RwLock::new(RegistryInner::default()),
        })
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

    /// Current status snapshot for HUD pills and diagnostics.
    pub fn status(&self) -> HotStatus {
        let g = self.inner.read().expect("hot-ui registry lock poisoned");
        HotStatus {
            generation: g.generation,
            last_reload_ms: g.last_reload_ms,
            active_fns: g.active.len(),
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

    /// Looks up a module-level `const` initializer expression lowered from `file`.
    pub fn lookup_const(&self, file: &Path, name: &str) -> Option<ExprIr> {
        let g = self.inner.read().ok()?;
        g.file_consts.get(file)?.items.get(name).cloned()
    }

    /// Looks up a same-file `#[hot_ui]` function or lowered private pure helper in `caller_file`.
    pub fn lookup_same_file_fn(&self, caller_file: &Path, name: &str) -> Option<Arc<HotFnIr>> {
        if self.generation() == 0 {
            return None;
        }
        let g = self.inner.read().ok()?;
        let key = (caller_file.to_path_buf(), name.to_string());
        if let Some(ir) = g.active.get(&key) {
            return Some(ir.clone());
        }
        g.helpers.get(&key).cloned()
    }

    /// Looks up the active interpreted IR for `meta`, if that function has been hot-reloaded.
    ///
    /// Returns `None` while `generation == 0` or before `meta`'s file has been reloaded, letting
    /// the caller run the compiled `__hot_cold_<fn>` body at native speed.
    pub fn lookup(&self, meta: &HotFnMeta) -> Option<Arc<HotFnIr>> {
        self.lookup_with_lkg(meta).map(|(ir, _)| ir)
    }

    /// Looks up both the active IR and optional previous Last-Known-Good IR for `meta` in a
    /// single read lock when `meta`'s path is already resolved.
    pub fn lookup_with_lkg(
        &self,
        meta: &HotFnMeta,
    ) -> Option<(Arc<HotFnIr>, Option<Arc<HotFnIr>>)> {
        if self.generation() == 0 {
            return None;
        }
        let cache_key = (meta.manifest_dir, meta.file_macro);
        {
            let g = self.inner.read().ok()?;
            if let Some(path) = g.registered_paths.get(&cache_key) {
                if !g.active_files.contains(path) {
                    return None;
                }
                let list = g.by_name.get(meta.name)?;
                let active = list
                    .iter()
                    .find(|(p, _)| p == path)
                    .map(|(_, ir)| ir.clone())?;
                let prev = if g.previous_lkg.is_empty() {
                    None
                } else {
                    g.previous_lkg
                        .get(&(path.clone(), meta.name.to_string()))
                        .cloned()
                };
                return Some((active, prev));
            }
        }
        let path = self.resolve_meta(meta)?;
        let g = self.inner.read().ok()?;
        if !g.active_files.contains(&path) {
            return None;
        }
        let list = g.by_name.get(meta.name)?;
        let active = list
            .iter()
            .find(|(p, _)| p == &path)
            .map(|(_, ir)| ir.clone())?;
        let prev = if g.previous_lkg.is_empty() {
            None
        } else {
            g.previous_lkg.get(&(path, meta.name.to_string())).cloned()
        };
        Some((active, prev))
    }

    /// Looks up the previous Last-Known-Good IR for `meta` (used if the newest IR fails at
    /// runtime evaluation).
    pub fn lookup_previous_lkg(&self, meta: &HotFnMeta) -> Option<Arc<HotFnIr>> {
        let path = self.resolve_meta(meta)?;
        let g = self.inner.read().ok()?;
        g.previous_lkg.get(&(path, meta.name.to_string())).cloned()
    }

    /// Looks up a sibling `#[hot_ui]` function or same-file pure helper by name (preferring
    /// `caller_file`), lazily loading defining files registered via `#[hot_ui]` metadata on first
    /// cross-file call.
    pub fn lookup_sibling(&self, caller_file: &Path, name: &str) -> Option<Arc<HotFnIr>> {
        if self.generation() == 0 {
            return None;
        }
        let lazy_candidates: Vec<PathBuf> = {
            let g = self.inner.read().ok()?;
            let key = (caller_file.to_path_buf(), name.to_string());
            if let Some(ir) = g.active.get(&key) {
                return Some(ir.clone());
            }
            if let Some(ir) = g.helpers.get(&key) {
                return Some(ir.clone());
            }
            if let Some(list) = g.by_name.get(name) {
                if let Some((_, ir)) = list.iter().find(|(p, _)| p == caller_file).or(list.first())
                {
                    return Some(ir.clone());
                }
            }
            g.registered_fns_by_name
                .get(name)
                .map(|paths| {
                    paths
                        .iter()
                        .filter(|p| !g.active_files.contains(*p))
                        .cloned()
                        .collect()
                })
                .unwrap_or_default()
        };

        for candidate in lazy_candidates {
            if self.lazy_load_file(&candidate) {
                if let Ok(g) = self.inner.read() {
                    if let Some(ir) = g.active.get(&(candidate.clone(), name.to_string())) {
                        return Some(ir.clone());
                    }
                    if let Some(ir) = g.helpers.get(&(candidate, name.to_string())) {
                        return Some(ir.clone());
                    }
                }
            }
        }
        None
    }

    /// Looks up a qualified sibling call (`mod_name::fn_name`), falling back to lazy-loading an
    /// adjacent `<mod_name>.rs` or `<mod_name>/mod.rs` file if not yet registered.
    pub fn lookup_sibling_path(&self, caller_file: &Path, segs: &[String]) -> Option<Arc<HotFnIr>> {
        let name = segs.last()?.as_str();
        if let Some(ir) = self.lookup_sibling(caller_file, name) {
            return Some(ir);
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
                    if let Ok(g) = self.inner.read() {
                        if let Some(ir) = g.active.get(&(canon.clone(), name.to_string())) {
                            return Some(ir.clone());
                        }
                        if let Some(ir) = g.helpers.get(&(canon, name.to_string())) {
                            return Some(ir.clone());
                        }
                    }
                }
            }
        }
        None
    }

    /// Lazily loads a file from disk into `active`/`helpers`/`file_consts` without emitting wake
    /// events or bumping the user-visible reload generation.
    fn lazy_load_file(&self, path: &Path) -> bool {
        if !path.is_file() {
            return false;
        }
        let Ok(source) = std::fs::read_to_string(path) else {
            return false;
        };
        if !source.contains("hot_ui") {
            return false;
        }
        let Ok(bundle) = crate::lower::lower_file_bundle(path, &source) else {
            return false;
        };
        if bundle.fns.is_empty() && bundle.helpers.is_empty() {
            return false;
        }
        let Ok(mut g) = self.inner.write() else {
            return false;
        };
        g.known_files.insert(path.to_path_buf());
        if !bundle.fns.is_empty() {
            g.active_files.insert(path.to_path_buf());
        }
        for ir in bundle.fns {
            let name = ir.name.clone();
            let key = (path.to_path_buf(), name.clone());
            let arc = Arc::new(ir);
            g.active.entry(key).or_insert_with(|| arc.clone());
            let entry = g.by_name.entry(name).or_default();
            if !entry.iter().any(|(p, _)| p == path) {
                entry.push((path.to_path_buf(), arc));
            }
        }
        for ir in bundle.helpers {
            let key = (path.to_path_buf(), ir.name.clone());
            g.helpers.entry(key).or_insert_with(|| Arc::new(ir));
        }
        if !bundle.consts.items.is_empty() {
            g.file_consts
                .entry(path.to_path_buf())
                .or_insert_with(|| Arc::new(bundle.consts));
        }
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

    /// Records a runtime evaluation error scoped to `(file, fn_name)`, printing it once per
    /// generation to stderr while keeping LKG active.
    pub fn record_runtime_error_for(&self, file: &Path, fn_name: &str, diag: HotDiagnostic) {
        let msg = diag.one_line();
        if let Ok(mut g) = self.inner.write() {
            let log_key = (g.generation, msg.clone());
            if g.last_logged_error.as_ref() != Some(&log_key) {
                eprintln!("[hot-ui] {msg}");
                g.last_logged_error = Some(log_key);
            }
            let seq = g.next_seq();
            g.runtime_diagnostics
                .insert((file.to_path_buf(), fn_name.to_string()), (seq, diag));
            self.has_runtime_errors.store(true, Ordering::Release);
        }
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
            g.last_logged_error = None;
            self.has_runtime_errors.store(false, Ordering::Release);
        }
    }

    /// Reloads a `.rs` file from disk, parsing and lowering every `#[hot_ui]` function in it.
    pub fn reload_file(&self, path: &Path) -> Result<u64, HotDiagnostic> {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let source = std::fs::read_to_string(&canonical).map_err(|e| HotDiagnostic {
            file: canonical.clone(),
            line: 1,
            col: 1,
            message: format!("could not read source file: {e}"),
            hint: None,
        })?;
        self.reload_source_inner(&canonical, &source, true)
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

    /// Resets all hot-reloaded IR and diagnostics (intended for isolated unit tests).
    pub fn reset_for_test(&self) {
        self.generation_fast.store(0, Ordering::Release);
        self.has_runtime_errors.store(false, Ordering::Release);
        if let Ok(mut g) = self.inner.write() {
            g.generation = 0;
            g.last_reload_ms = 0.0;
            g.active.clear();
            g.active_files.clear();
            g.previous_lkg.clear();
            g.by_name.clear();
            g.helpers.clear();
            g.file_consts.clear();
            g.file_diagnostics.clear();
            g.runtime_diagnostics.clear();
            g.last_logged_error = None;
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
        // Fast skip for regular `.rs` files that contain no `#[hot_ui]` attribute and have no
        // previously loaded hot functions (avoids running `syn::parse_file` on multi-thousand-line
        // non-hot files on save).
        if !source.contains("hot_ui") {
            let had_active = self
                .inner
                .read()
                .ok()
                .is_some_and(|g| g.active_files.contains(path));
            if !had_active {
                return Ok(self.generation());
            }
        }

        let started = Instant::now();
        let bundle = match crate::lower::lower_file_bundle(path, source) {
            Ok(b) => b,
            Err(diag) => {
                // Syntax error: keep every previous LKG IR intact and record diagnostic for this
                // file only (leaving other files' diagnostics untouched).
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
        let first_err = bundle.errors.first().cloned();
        let new_gen = {
            let mut g = self.inner.write().expect("hot-ui registry lock poisoned");
            g.known_files.insert(path.to_path_buf());
            if !bundle.fns.is_empty() {
                g.active_files.insert(path.to_path_buf());
                g.generation = g.generation.wrapping_add(1);
                g.last_reload_ms = elapsed_ms;
                self.generation_fast.store(g.generation, Ordering::Release);
            }
            for ir in bundle.fns {
                let name = ir.name.clone();
                let key = (path.to_path_buf(), name.clone());
                let arc = Arc::new(ir);
                if let Some(old) = g.active.insert(key.clone(), arc.clone()) {
                    g.previous_lkg.insert(key.clone(), old);
                }
                g.runtime_diagnostics.remove(&key);
                let entry = g.by_name.entry(name).or_default();
                if let Some(slot) = entry.iter_mut().find(|(p, _)| p == path) {
                    slot.1 = arc;
                } else {
                    entry.push((path.to_path_buf(), arc));
                }
            }
            // Refresh same-file private helpers and module-level consts for `path`.
            g.helpers.retain(|(p, _), _| p != path);
            for ir in bundle.helpers {
                g.helpers
                    .insert((path.to_path_buf(), ir.name.clone()), Arc::new(ir));
            }
            if bundle.consts.items.is_empty() {
                g.file_consts.remove(path);
            } else {
                g.file_consts
                    .insert(path.to_path_buf(), Arc::new(bundle.consts));
            }
            g.warned_unused_slots.retain(|(p, _, _)| p != path);

            if !bundle.errors.is_empty() {
                let mut entries = Vec::with_capacity(bundle.errors.len());
                for err in &bundle.errors {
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
                g.last_logged_error = None;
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
    fn lkg_survives_syntax_error_and_reports_diagnostic() {
        let reg = HotRegistry {
            generation_fast: AtomicU64::new(0),
            cache_epoch: AtomicU64::new(1),
            has_runtime_errors: AtomicBool::new(false),
            inner: RwLock::new(RegistryInner::default()),
        };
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
            "#[hot_ui] fn b1() { async {}; }\n#[hot_ui] fn b2() { async {}; }",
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
        assert!(g.active.contains_key(&(path_a, "demo".to_string())));
    }
}
