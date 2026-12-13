//! Counters of what the VM did on this thread, for measuring the engine (not a stable API).

use std::cell::Cell;

/// What the VM did on this thread since the counters were last taken.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VmStats {
    /// Element methods applied in place (no copy of the element).
    pub in_place: u64,
    /// Element methods made by value through `UiBackend::node_method`.
    pub node_calls: u64,
    /// Field reads served by the compiled shape or the inline cache.
    pub field_hits: u64,
    /// Field reads that looked the field up by name.
    pub field_misses: u64,
}

thread_local! {
    static STATS: Cell<VmStats> = const { Cell::new(VmStats { in_place: 0, node_calls: 0, field_hits: 0, field_misses: 0 }) };
}

fn bump(f: impl FnOnce(&mut VmStats)) {
    STATS.with(|s| {
        let mut v = s.get();
        f(&mut v);
        s.set(v);
    });
}

pub(crate) fn add_in_place(n: u64) {
    if n > 0 {
        bump(|s| s.in_place += n);
    }
}

pub(crate) fn add_run(node_calls: u64, field_hits: u64, field_misses: u64) {
    bump(|s| {
        s.node_calls += node_calls;
        s.field_hits += field_hits;
        s.field_misses += field_misses;
    });
}

/// Returns the counters of this thread and resets them.
#[doc(hidden)]
pub fn take() -> VmStats {
    STATS.with(|s| s.replace(VmStats::default()))
}
