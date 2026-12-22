// What a failed run of a reloaded view leaves behind, and undoing it.
//
// egui shows the frame again when a view fails (`EguiBackend::run_failed`), but a discarded
// pass has already stored state: a scroll area that saw only the first rows keeps a short
// content height and scrolls back, a window keeps its new size, a text field that was not
// shown loses the focus. So the bridge copies egui's memory at the first call of a view in
// each pass, and when a view failed in the pass, the next pass of that viewport starts from the
// copy. That covers all `egui::Memory` holds (scroll offsets and content sizes, window, area,
// panel and grid sizes and positions, collapsing headers, open popups, focus, text cursors, the
// app's own `ctx.data`) and the values of `hot_state`.
//
// Not covered, as egui gives no access to it: running animations, the state of plugins
// (text selected in labels), and which widgets the pointer was over in the failed pass (hover
// is computed from the pass before). Commands and copied text of the failed pass are still
// sent. And the copy covers everything in the pass after it was taken: what the user did in that
// one frame to a widget of the host's drawn after the view (opened a header, scrolled) is
// undone with the rest. `Memory::options` (the style, the theme) and the caches are not rolled back: the host
// sets those.
//
// `EguiBackend::run_view` (an embedder running an engine itself) has no fallback version and
// does not roll back: the embedder decides what a failed frame shows.

/// egui's memory and the bridge's values as they were when a pass first ran a view.
struct HotSnapshot {
    ctx: __egui::Context,
    viewport: __egui::ViewportId,
    memory: __egui::Memory,
    values: ::std::collections::HashMap<__egui::Id, hot_ui::HotVal>,
    /// A view failed in the pass: the next one starts from this snapshot.
    failed: bool,
}

::std::thread_local! {
    static HOT_SNAPSHOTS: ::std::cell::RefCell<::std::vec::Vec<HotSnapshot>> =
        const { ::std::cell::RefCell::new(::std::vec::Vec::new()) };
    /// How many `run_view`s are running: their calls take no snapshot.
    static HOT_DIRECT_RUNS: ::std::cell::Cell<usize> = const { ::std::cell::Cell::new(0) };
}

/// Marks an [`EguiBackend::run_view`] as running until dropped.
struct HotDirectRun;

impl HotDirectRun {
    fn enter() -> HotDirectRun {
        HOT_DIRECT_RUNS.with(|n| n.set(n.get() + 1));
        HotDirectRun
    }
}

impl ::std::ops::Drop for HotDirectRun {
    fn drop(&mut self) {
        HOT_DIRECT_RUNS.with(|n| n.set(n.get() - 1));
    }
}

/// The values `hot_state` keeps for `ectx` on this thread, without making it a store.
fn hot_state_values(
    ectx: &__egui::Context,
) -> ::std::collections::HashMap<__egui::Id, hot_ui::HotVal> {
    let scope: ::std::option::Option<HotStateScope> =
        ectx.data(|d| d.get_temp(hot_state_scope_id()));
    match scope {
        ::std::option::Option::Some(_) => hot_state_in(ectx, |m| m.clone()),
        ::std::option::Option::None => ::std::collections::HashMap::new(),
    }
}

/// Takes the snapshot of the pass a call runs in, unless it has one.
fn hot_snapshot(ctx: &hot_ui::Ctx<'_, EguiBackend>) {
    if HOT_DIRECT_RUNS.with(::std::cell::Cell::get) > 0 {
        return;
    }
    let in_pass;
    let ectx = match ctx.window.as_deref() {
        ::std::option::Option::Some(ui) => ui.ctx(),
        ::std::option::Option::None => match hot_context_in_pass() {
            ::std::option::Option::Some(c) => {
                in_pass = c;
                &in_pass
            }
            ::std::option::Option::None => return,
        },
    };
    if HOT_SNAPSHOTS.with(|s| s.borrow().iter().any(|s| s.ctx == *ectx)) {
        return;
    }
    // The plugin's hooks drop the snapshot at the end of the pass, or restore it.
    hot_track_context(ectx);
    let snapshot = HotSnapshot {
        ctx: ectx.clone(),
        viewport: ectx.viewport_id(),
        memory: ectx.memory(::std::clone::Clone::clone),
        values: hot_state_values(ectx),
        failed: false,
    };
    HOT_SNAPSHOTS.with(|s| s.borrow_mut().push(snapshot));
}

/// A view failed in the current pass of `ectx`: puts the kept values back at once (the version
/// that runs in its place reads them), and has the next pass start from the snapshot.
fn hot_roll_back(ectx: &__egui::Context) {
    HOT_SNAPSHOTS.with(|s| {
        let mut s = s.borrow_mut();
        let ::std::option::Option::Some(s) = s.iter_mut().find(|s| s.ctx == *ectx) else {
            return;
        };
        s.failed = true;
        // (Without a value in either, there is nothing to put back, and no store to make.)
        if !s.values.is_empty() || !hot_state_values(ectx).is_empty() {
            hot_state_in(ectx, |m| m.clone_from(&s.values));
        }
    });
}

/// Before a pass of `viewport` begins: starts it from the snapshot of the pass before, when a
/// view failed in that one.
fn hot_restore_snapshot(ectx: &__egui::Context, viewport: __egui::ViewportId) {
    let snapshot = HOT_SNAPSHOTS.with(|s| {
        let mut s = s.borrow_mut();
        let at = s.iter().position(|s| s.ctx == *ectx && s.viewport == viewport);
        at.map(|at| s.remove(at))
    });
    let ::std::option::Option::Some(snapshot) = snapshot else {
        return;
    };
    if !snapshot.failed {
        return;
    }
    ectx.memory_mut(|m| {
        let scope: ::std::option::Option<HotStateScope> = m.data.get_temp(hot_state_scope_id());
        let mut before = snapshot.memory;
        ::std::mem::swap(&mut before.options, &mut m.options);
        ::std::mem::swap(&mut before.caches, &mut m.caches);
        *m = before;
        // The values of `hot_state` hang on this token.
        if let ::std::option::Option::Some(scope) = scope {
            m.data.insert_temp(hot_state_scope_id(), scope);
        }
    });
}

/// After a pass of `ectx`: its snapshot goes, unless a view failed.
fn hot_drop_snapshot(ectx: &__egui::Context) {
    HOT_SNAPSHOTS.with(|s| s.borrow_mut().retain(|s| s.failed || s.ctx != *ectx));
}
