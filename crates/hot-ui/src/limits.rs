//! Limits on one interpreted run, so a half-edited view (an endless `loop`, a runaway
//! recursion, a billion-item range) stops with a diagnostic instead of freezing the UI thread.
//!
//! Every limit is counted, never timed: evaluation reads no clock. The active limits live in the
//! [`crate::HotRegistry`] ([`crate::HotRegistry::set_limits`], or
//! [`crate::WatchConfig::limits`] when starting the watcher); each render pass and each
//! callback run reads them from there when it starts.

use std::fmt;

use crate::diag::{HotDiagnostic, Span};

/// The budgets of one interpreted run.
///
/// A *render pass* is one call of a `#[hot_ui]` function from compiled code, including the
/// sibling views and helpers it calls. A *callback run* is one invocation of an interpreted event
/// handler (`.on_click(..)`), including the closures it calls; each step of a spawned task is a
/// callback run of its own.
///
/// Start from [`EvalLimits::DEFAULT`] and change what you need, with the `with_*` methods or by
/// assigning fields: `EvalLimits::DEFAULT.with_max_render_ops(50_000)`. More limits may be added,
/// so the struct cannot be written as a literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct EvalLimits {
    /// Operations (expression evaluations, loop iterations, calls) in one render pass.
    /// Default: 100,000.
    pub max_render_ops: u32,
    /// Operations in one callback run. Default: 250,000.
    pub max_callback_ops: u32,
    /// Nested helper, view and closure calls. Default: 64.
    pub max_call_depth: u16,
    /// Items in one list built by a range, `vec![x; n]`, `.collect()`, `.push(..)` and the
    /// like, checked before the list is allocated. Default: 16,384.
    pub max_collection_len: usize,
    /// Bytes in one string built by `format!`, `.repeat(..)`, `.push_str(..)`, `+` and the
    /// like, checked before the string is allocated. Text made from a value (`format!`,
    /// `dbg!`, `.to_string()`, `.join(..)`, ...) is written piece by piece and stops before it
    /// passes this, however long the value's whole text would be; a diagnostic that shows a
    /// value shows at most this much of it. Default: 262,144.
    pub max_string_bytes: usize,
    /// Approximate bytes of lists, strings, structs and closures one run may allocate in all,
    /// counted as they are built. Default: 64 MiB.
    pub max_heap_bytes: usize,
    /// Tasks (`cx.spawn(..)`, `window.spawn(..)`) of one engine alive at once: made and not yet
    /// finished, failed or cancelled. Default: 1,024.
    pub max_live_tasks: u32,
    /// Tasks spawned one from another without waiting for the host: a task that spawns its
    /// successor without ever suspending on a host future that was not ready yet (a busy loop
    /// over tasks) stops with a diagnostic at this many generations. A task that has waited
    /// for the host (a timer, I/O) starts a new chain for the tasks it spawns, so a loop paced
    /// by the host runs for as long as the app does. Awaiting a future that is ready at once,
    /// or an `async` block that never reaches a pending host future, is not waiting. Default:
    /// 10,000: a busy loop gets there in milliseconds, and UI code has no reason to nest that
    /// many spawns without ever waiting.
    pub max_task_chain: u32,
    /// How deep one value may nest: `Some(Some(..))`, a list holding a list, a struct, tuple or
    /// enum value holding another, a closure that captured a closure. A value with no parts (a
    /// number, a string, `None`) is 0 deep, `Some(1)` and `vec![1]` are 1 deep, and
    /// `vec![Some(1)]` is 2. Building a value deeper than this is refused at the expression
    /// that would build it, before it is built. Dropping, copying, comparing and carrying a
    /// value over after a reload walk it on the native stack, so a value nested tens of
    /// thousands deep would overflow the stack and abort the process; this keeps every value
    /// the engine builds well within the smallest stack it runs on. A list, tuple or option
    /// holding elements or closures nests at most 16 deep, whatever this says (each such level
    /// can take kilobytes of stack, with a backend whose elements are large). Default: 128.
    pub max_value_depth: u16,
}

impl EvalLimits {
    /// The defaults: 100,000 render operations, 250,000 callback operations, call depth 64,
    /// 16,384 items per collection, 262,144 bytes per string, 64 MiB of heap per run, 1,024
    /// live tasks, chains of 10,000 tasks spawned without waiting for the host, and values
    /// nested at most 128 deep.
    pub const DEFAULT: EvalLimits = EvalLimits {
        max_render_ops: 100_000,
        max_callback_ops: 250_000,
        max_call_depth: 64,
        max_collection_len: 16_384,
        max_string_bytes: 262_144,
        max_heap_bytes: 64 * 1024 * 1024,
        max_live_tasks: 1_024,
        max_task_chain: 10_000,
        max_value_depth: 128,
    };

    /// These limits with [`EvalLimits::max_render_ops`] set to `n`.
    pub const fn with_max_render_ops(mut self, n: u32) -> Self {
        self.max_render_ops = n;
        self
    }

    /// These limits with [`EvalLimits::max_callback_ops`] set to `n`.
    pub const fn with_max_callback_ops(mut self, n: u32) -> Self {
        self.max_callback_ops = n;
        self
    }

    /// These limits with [`EvalLimits::max_call_depth`] set to `n`.
    pub const fn with_max_call_depth(mut self, n: u16) -> Self {
        self.max_call_depth = n;
        self
    }

    /// These limits with [`EvalLimits::max_collection_len`] set to `n`.
    pub const fn with_max_collection_len(mut self, n: usize) -> Self {
        self.max_collection_len = n;
        self
    }

    /// These limits with [`EvalLimits::max_string_bytes`] set to `n`.
    pub const fn with_max_string_bytes(mut self, n: usize) -> Self {
        self.max_string_bytes = n;
        self
    }

    /// These limits with [`EvalLimits::max_heap_bytes`] set to `n`.
    pub const fn with_max_heap_bytes(mut self, n: usize) -> Self {
        self.max_heap_bytes = n;
        self
    }

    /// These limits with [`EvalLimits::max_live_tasks`] set to `n`.
    pub const fn with_max_live_tasks(mut self, n: u32) -> Self {
        self.max_live_tasks = n;
        self
    }

    /// These limits with [`EvalLimits::max_task_chain`] set to `n`.
    pub const fn with_max_task_chain(mut self, n: u32) -> Self {
        self.max_task_chain = n;
        self
    }

    /// These limits with [`EvalLimits::max_value_depth`] set to `n`.
    pub const fn with_max_value_depth(mut self, n: u16) -> Self {
        self.max_value_depth = n;
        self
    }
}

impl Default for EvalLimits {
    fn default() -> Self {
        Self::DEFAULT
    }
}

/// Which budget a run draws its operations from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum FuelKind {
    /// A render pass ([`EvalLimits::max_render_ops`]).
    Render,
    /// A callback run ([`EvalLimits::max_callback_ops`]).
    Callback,
}

/// A limit that stopped an interpreted run. Each carries the source position where it tripped;
/// [`HotEvalError::to_diagnostic`] turns it into the [`HotDiagnostic`] the registry records.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum HotEvalError {
    /// The run used up its operation budget.
    FuelExhausted {
        /// Where the last operation was.
        span: Span,
        /// Which budget ran out.
        kind: FuelKind,
        /// The budget's size.
        budget: u32,
    },
    /// Calls nested deeper than [`EvalLimits::max_call_depth`] (or deeper than the
    /// interpreter's own stack allows, whichever comes first).
    CallDepthExceeded {
        /// The call that went too deep.
        span: Span,
        /// The depth allowed.
        max: u16,
    },
    /// A list would have held more than [`EvalLimits::max_collection_len`] items.
    CollectionLimitExceeded {
        /// The expression that would build it.
        span: Span,
        /// How many items it asked for (saturated at `u128::MAX`).
        requested: u128,
        /// The limit.
        max: usize,
    },
    /// A string would have been longer than [`EvalLimits::max_string_bytes`].
    StringLimitExceeded {
        /// The expression that would build it.
        span: Span,
        /// How many bytes it asked for (saturated at `u128::MAX`).
        requested: u128,
        /// The limit.
        max: usize,
    },
    /// A run of the bytecode VM allocated more than [`EvalLimits::max_heap_bytes`] in all.
    HeapLimitExceeded {
        /// The expression whose allocation went over.
        span: Span,
        /// The approximate bytes the run would have allocated (saturated at `u128::MAX`).
        requested: u128,
        /// The limit.
        max: usize,
    },
    /// A spawn would have made more than [`EvalLimits::max_live_tasks`] tasks alive at once.
    LiveTaskLimitExceeded {
        /// The `spawn`.
        span: Span,
        /// The limit.
        max: u32,
    },
    /// A task spawned by tasks, none of which waited for the host, more than
    /// [`EvalLimits::max_task_chain`] generations deep.
    TaskChainExceeded {
        /// The `spawn`.
        span: Span,
        /// The limit.
        max: u32,
    },
    /// A value would have nested deeper than [`EvalLimits::max_value_depth`] (or than 16
    /// lists, tuples and options holding elements or closures).
    ValueDepthExceeded {
        /// The expression that would build it.
        span: Span,
        /// The depth allowed.
        max: u16,
    },
}

impl HotEvalError {
    /// Where the limit tripped.
    pub fn span(&self) -> Span {
        match self {
            HotEvalError::FuelExhausted { span, .. }
            | HotEvalError::CallDepthExceeded { span, .. }
            | HotEvalError::CollectionLimitExceeded { span, .. }
            | HotEvalError::StringLimitExceeded { span, .. }
            | HotEvalError::HeapLimitExceeded { span, .. }
            | HotEvalError::LiveTaskLimitExceeded { span, .. }
            | HotEvalError::TaskChainExceeded { span, .. }
            | HotEvalError::ValueDepthExceeded { span, .. } => *span,
        }
    }

    /// The `EvalLimits` field that controls this limit.
    pub fn limit_name(&self) -> &'static str {
        match self {
            HotEvalError::FuelExhausted {
                kind: FuelKind::Render,
                ..
            } => "max_render_ops",
            HotEvalError::FuelExhausted {
                kind: FuelKind::Callback,
                ..
            } => "max_callback_ops",
            HotEvalError::CallDepthExceeded { .. } => "max_call_depth",
            HotEvalError::CollectionLimitExceeded { .. } => "max_collection_len",
            HotEvalError::StringLimitExceeded { .. } => "max_string_bytes",
            HotEvalError::HeapLimitExceeded { .. } => "max_heap_bytes",
            HotEvalError::LiveTaskLimitExceeded { .. } => "max_live_tasks",
            HotEvalError::TaskChainExceeded { .. } => "max_task_chain",
            HotEvalError::ValueDepthExceeded { .. } => "max_value_depth",
        }
    }

    /// The diagnostic for this error in `file`, at its span.
    pub fn to_diagnostic(&self, file: &std::path::Path) -> HotDiagnostic {
        let span = self.span();
        HotDiagnostic {
            file: file.to_path_buf(),
            line: span.line,
            col: span.col,
            message: self.to_string(),
            hint: Some(format!(
                "change `EvalLimits::{}` with `HotRegistry::set_limits` or `WatchConfig::limits` \
                 if this is not a mistake",
                self.limit_name()
            )),
        }
    }
}

impl fmt::Display for HotEvalError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HotEvalError::FuelExhausted {
                kind: FuelKind::Render,
                budget,
                ..
            } => write!(
                f,
                "limit exceeded: render fuel ({budget} operations) exhausted; an endless loop?"
            ),
            HotEvalError::FuelExhausted {
                kind: FuelKind::Callback,
                budget,
                ..
            } => write!(
                f,
                "limit exceeded: callback fuel ({budget} operations) exhausted; an endless loop?"
            ),
            HotEvalError::CallDepthExceeded { max, .. } => write!(
                f,
                "limit exceeded: call depth (more than {max} nested calls); runaway recursion?"
            ),
            HotEvalError::CollectionLimitExceeded { requested, max, .. } => write!(
                f,
                "limit exceeded: collection length ({requested} items requested, at most {max})"
            ),
            HotEvalError::StringLimitExceeded { requested, max, .. } => write!(
                f,
                "limit exceeded: string length ({requested} bytes requested, at most {max})"
            ),
            HotEvalError::HeapLimitExceeded { requested, max, .. } => write!(
                f,
                "limit exceeded: heap ({requested} bytes allocated in this run, at most {max})"
            ),
            HotEvalError::LiveTaskLimitExceeded { max, .. } => write!(
                f,
                "limit exceeded: live tasks (at most {max} spawned tasks alive at once)"
            ),
            HotEvalError::TaskChainExceeded { max, .. } => write!(
                f,
                "limit exceeded: task chain ({max} tasks spawned one from another without \
                 waiting for the host); a task that spawns itself forever?"
            ),
            HotEvalError::ValueDepthExceeded { max, .. } => write!(
                f,
                "limit exceeded: value depth (a value nested more than {max} levels deep); \
                 runaway recursion building data?"
            ),
        }
    }
}

impl std::error::Error for HotEvalError {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_the_documented_values() {
        let d = EvalLimits::default();
        assert_eq!(d.max_render_ops, 100_000);
        assert_eq!(d.max_callback_ops, 250_000);
        assert_eq!(d.max_call_depth, 64);
        assert_eq!(d.max_collection_len, 16_384);
        assert_eq!(d.max_string_bytes, 262_144);
        assert_eq!(d.max_live_tasks, 1_024);
        assert_eq!(d.max_task_chain, 10_000);
        assert_eq!(d.max_value_depth, 128);
    }

    #[test]
    fn errors_render_with_location_and_limit() {
        let e = HotEvalError::CollectionLimitExceeded {
            span: Span { line: 7, col: 3 },
            requested: 1_000_000_000,
            max: 16_384,
        };
        let d = e.to_diagnostic(std::path::Path::new("/src/view.rs"));
        assert_eq!(d.short_location(), "view.rs:7:3");
        assert!(d.message.contains("1000000000 items requested"), "{d:?}");
        assert!(d.hint.unwrap().contains("max_collection_len"));
    }
}
