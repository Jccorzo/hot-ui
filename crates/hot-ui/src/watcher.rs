//! Recursive directory file watcher with 20 ms per-path debounce.
//!
//! Watches parent `src/` and `examples/` directories (never individual file inodes, which go
//! stale after atomic temp-file + `rename()` saves on macOS and Linux). Coalesces rapid
//! double-writes from editors and `rustfmt`-on-save in a 20 ms window before reading disk,
//! reparsing `#[hot_ui]` functions, and firing [`HotWakeEvent`]s to wake unfocused UI windows.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::limits::EvalLimits;
use crate::registry::{HotRegistry, HotWakeEvent};

/// Per-path debounce window (coalesces atomic temp-rename + rustfmt double writes).
const DEBOUNCE_WINDOW: Duration = Duration::from_millis(20);

/// Configuration for the background file watcher started by [`start_watching`].
#[derive(Clone, Debug, Default)]
pub struct WatchConfig {
    /// Directories to watch recursively for `.rs` source edits (typically `src/` and `examples/`).
    pub source_dirs: Vec<PathBuf>,
    /// Auxiliary non-Rust files to watch via their parent directories (e.g. `hot-theme.json`).
    pub extra_files: Vec<PathBuf>,
}

impl WatchConfig {
    /// Adds a directory to watch recursively for `.rs` changes.
    pub fn watch_dir(mut self, dir: impl Into<PathBuf>) -> Self {
        self.source_dirs.push(dir.into());
        self
    }

    /// Adds a specific non-Rust file to watch (its parent directory is watched so atomic renames
    /// are caught cleanly).
    pub fn watch_extra_file(mut self, file: impl Into<PathBuf>) -> Self {
        self.extra_files.push(file.into());
        self
    }

    /// Sets the limits interpreted runs use (operations per render pass and per callback, call
    /// depth, collection and string sizes).
    ///
    /// The limits live in one place, the [`HotRegistry`](crate::HotRegistry): this forwards to
    /// [`HotRegistry::set_limits`](crate::HotRegistry::set_limits) at once, and every render pass
    /// and callback that starts afterwards reads them.
    ///
    /// ```
    /// # #[cfg(feature = "dev")] {
    /// use hot_ui::{EvalLimits, WatchConfig};
    ///
    /// let config = WatchConfig::default().limits(EvalLimits {
    ///     max_render_ops: 400_000,
    ///     ..EvalLimits::DEFAULT
    /// });
    /// # let _ = config;
    /// assert_eq!(hot_ui::HotRegistry::global().limits().max_render_ops, 400_000);
    /// # hot_ui::HotRegistry::global().set_limits(EvalLimits::DEFAULT);
    /// # }
    /// ```
    pub fn limits(self, limits: EvalLimits) -> Self {
        HotRegistry::global().set_limits(limits);
        self
    }

    /// Discovers `src/` and `examples/` directories under `manifest_dir` (and optionally workspace
    /// crate roots if `manifest_dir` is a member crate).
    pub fn for_crate(manifest_dir: impl AsRef<Path>) -> Self {
        let root = manifest_dir.as_ref();
        let mut cfg = Self::default();
        for sub in ["src", "examples", "tests"] {
            let p = root.join(sub);
            if p.is_dir() {
                cfg.source_dirs.push(p);
            }
        }
        cfg
    }
}

struct ExtraFiles {
    paths: HashSet<PathBuf>,
    file_names: HashSet<OsString>,
}

struct WatcherState {
    watcher: RecommendedWatcher,
    watched_dirs: HashSet<(PathBuf, bool)>,
    extra_files: std::sync::Arc<Mutex<ExtraFiles>>,
}

static WATCHER: OnceLock<Mutex<Option<WatcherState>>> = OnceLock::new();

/// Starts (or extends) the process-wide background directory watcher.
///
/// Safe to call more than once: additional directories and extra files are merged into the
/// existing watcher without spawning duplicate threads.
pub fn start_watching(config: WatchConfig) -> Result<(), String> {
    let lock = WATCHER.get_or_init(|| Mutex::new(None));
    let mut guard = lock
        .lock()
        .map_err(|_| "hot-ui watcher lock poisoned".to_string())?;

    if guard.is_none() {
        let (tx, rx) = mpsc::channel::<Vec<PathBuf>>();
        let extra_files = std::sync::Arc::new(Mutex::new(ExtraFiles {
            paths: HashSet::new(),
            file_names: HashSet::new(),
        }));
        let extra_for_thread = extra_files.clone();

        let watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
            let Ok(event) = res else {
                return;
            };
            // Atomic save editors emit Create, Modify(Data|Name), or Any.
            let relevant = matches!(
                event.kind,
                EventKind::Create(_) | EventKind::Modify(_) | EventKind::Any
            );
            if !relevant || event.paths.is_empty() {
                return;
            }
            let _ = tx.send(event.paths);
        })
        .map_err(|e| format!("hot-ui: could not create file watcher: {e}"))?;

        std::thread::Builder::new()
            .name("hot-ui-watcher".into())
            .spawn(move || debounce_loop(rx, extra_for_thread))
            .map_err(|e| format!("hot-ui: could not spawn watcher thread: {e}"))?;

        *guard = Some(WatcherState {
            watcher,
            watched_dirs: HashSet::new(),
            extra_files,
        });
    }

    let state = guard.as_mut().expect("watcher initialized");

    for dir in config.source_dirs {
        let canonical = std::fs::canonicalize(&dir).unwrap_or(dir);
        if canonical.is_dir() && state.watched_dirs.insert((canonical.clone(), true)) {
            let _ = state.watcher.watch(&canonical, RecursiveMode::Recursive);
        }
    }

    for file in config.extra_files {
        let normalized = normalize_watch_target(&file);
        if let Ok(mut extras) = state.extra_files.lock() {
            if let Some(name) = normalized.file_name() {
                extras.file_names.insert(name.to_os_string());
            }
            extras.paths.insert(normalized.clone());
        }
        // Watch the nearest existing ancestor directory non-recursively so atomic renames are
        // caught cleanly without recursively watching tool state directories or repo `target/` trees.
        if let Some(dir) = nearest_existing_dir(&normalized) {
            let canonical_dir = std::fs::canonicalize(&dir).unwrap_or(dir);
            if !state.watched_dirs.contains(&(canonical_dir.clone(), true))
                && state.watched_dirs.insert((canonical_dir.clone(), false))
            {
                let _ = state
                    .watcher
                    .watch(&canonical_dir, RecursiveMode::NonRecursive);
            }
        }
    }

    Ok(())
}

/// Registers an extra non-Rust file (such as `hot-theme.json`) to be watched.
pub fn watch_extra_file(file: impl Into<PathBuf>) -> Result<(), String> {
    start_watching(WatchConfig::default().watch_extra_file(file))
}

fn normalize_watch_target(path: &Path) -> PathBuf {
    if let Ok(canon) = std::fs::canonicalize(path) {
        return canon;
    }
    if let (Some(parent), Some(name)) = (path.parent(), path.file_name()) {
        if let Ok(canon_parent) = std::fs::canonicalize(parent) {
            return canon_parent.join(name);
        }
    }
    path.to_path_buf()
}

fn nearest_existing_dir(path: &Path) -> Option<PathBuf> {
    let mut cur = path.parent();
    while let Some(dir) = cur {
        if dir.is_dir() {
            return Some(dir.to_path_buf());
        }
        cur = dir.parent();
    }
    None
}

fn debounce_loop(rx: mpsc::Receiver<Vec<PathBuf>>, extra_files: std::sync::Arc<Mutex<ExtraFiles>>) {
    let mut pending: HashMap<PathBuf, Instant> = HashMap::new();
    let tick = Duration::from_millis(5);

    loop {
        if pending.is_empty() {
            match rx.recv() {
                Ok(paths) => enqueue_paths(&mut pending, paths, &extra_files),
                Err(_) => return,
            }
        } else {
            match rx.recv_timeout(tick) {
                Ok(paths) => enqueue_paths(&mut pending, paths, &extra_files),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            }
        }

        let now = Instant::now();
        let ready: Vec<PathBuf> = pending
            .iter()
            .filter(|(_, ts)| now.duration_since(**ts) >= DEBOUNCE_WINDOW)
            .map(|(p, _)| p.clone())
            .collect();

        for path in ready {
            pending.remove(&path);
            process_changed_path(&path, &extra_files);
        }
    }
}

fn enqueue_paths(
    pending: &mut HashMap<PathBuf, Instant>,
    paths: Vec<PathBuf>,
    extra_files: &std::sync::Arc<Mutex<ExtraFiles>>,
) {
    let now = Instant::now();
    let extras = extra_files.lock().ok();
    for raw in paths {
        if is_ignored_subpath(&raw) {
            continue;
        }
        let is_rs = raw.extension().and_then(|e| e.to_str()) == Some("rs");
        let maybe_extra = extras.as_ref().is_some_and(|set| {
            raw.file_name()
                .is_some_and(|name| set.file_names.contains(name))
        });
        if !is_rs && !maybe_extra {
            continue;
        }
        let norm = normalize_watch_target(&raw);
        let is_extra = maybe_extra
            && extras.as_ref().is_some_and(|set| {
                set.paths
                    .iter()
                    .any(|target| paths_match_watch(target, &norm))
            });
        if is_rs || is_extra {
            pending.insert(norm, now);
        }
    }
}

fn is_ignored_subpath(path: &Path) -> bool {
    path.components().any(|c| {
        let s = c.as_os_str();
        s == "target" || s == ".git" || s == "node_modules"
    })
}

fn paths_match_watch(a: &Path, b: &Path) -> bool {
    a == b || same_after_private_prefix(a, b)
}

/// macOS reports paths under `/private/var/...` for files opened as `/var/...`.
#[cfg(target_os = "macos")]
fn same_after_private_prefix(a: &Path, b: &Path) -> bool {
    let strip = |p: &Path| {
        p.strip_prefix("/private")
            .map(|rest| Path::new("/").join(rest))
            .unwrap_or_else(|_| p.to_path_buf())
    };
    strip(a) == strip(b)
}

#[cfg(not(target_os = "macos"))]
fn same_after_private_prefix(_a: &Path, _b: &Path) -> bool {
    false
}

fn process_changed_path(path: &Path, extra_files: &std::sync::Arc<Mutex<ExtraFiles>>) {
    if !path.is_file() {
        return;
    }
    let is_extra = extra_files.lock().ok().is_some_and(|set| {
        set.paths
            .iter()
            .any(|target| paths_match_watch(target, path))
    });
    if is_extra {
        HotRegistry::global().notify_wake(HotWakeEvent::ExtraFileChanged {
            path: path.to_path_buf(),
        });
        return;
    }
    if path.extension().and_then(|e| e.to_str()) == Some("rs") {
        // Reload ignores files with no #[hot_ui] functions cleanly (returns Ok with unchanged gen).
        let _ = HotRegistry::global().reload_file(path);
    }
}
