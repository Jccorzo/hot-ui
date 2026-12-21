//! Runs nested in a run: a closure a host calls while the run waits on the host call
//! ([`crate::Ctx::call_closure_in_run`]) runs as part of that run. It goes on from the run's
//! call depth and native stack, draws on the run's fuel, and its failure is the run's failure.
//!
//! Every host call publishes the run's budget here for the time of the call ([`HostCtx`]); a
//! nested run takes it, and leaves what it did not spend, and whether it failed, for the run to
//! take back when the host call returns.

use std::cell::{Cell, RefCell};
use std::ops::{Deref, DerefMut};

use crate::backend::{Ctx, UiBackend};
use crate::diag::HotDiagnostic;
use crate::limits::FuelKind;

/// The budget of the run whose host call is in progress on this thread.
#[derive(Clone, Copy)]
pub(crate) struct RunLink {
    /// A run is in a host call.
    pub live: bool,
    /// The fuel it has left.
    pub fuel: u32,
    /// The heap it has counted.
    pub heap: u128,
    /// Its budget.
    pub kind: FuelKind,
    /// Its call depth.
    pub depth: usize,
    /// Where its native stack starts.
    pub stack_base: usize,
    /// A run nested in the host call failed (its diagnostic is in [`NESTED_FAIL`]).
    pub failed: bool,
}

impl RunLink {
    const NONE: RunLink = RunLink {
        live: false,
        fuel: 0,
        heap: 0,
        kind: FuelKind::Callback,
        depth: 0,
        stack_base: 0,
        failed: false,
    };
}

thread_local! {
    static LINK: Cell<RunLink> = const { Cell::new(RunLink::NONE) };
    static NESTED_FAIL: RefCell<Option<HotDiagnostic>> = const { RefCell::new(None) };
}

/// The run in a host call on this thread, if any.
pub(crate) fn current() -> Option<RunLink> {
    let l = LINK.with(Cell::get);
    l.live.then_some(l)
}

/// A nested run ended: it left `fuel`, counted the heap to `heap`, and failed with `failed` if
/// it did. What the host call hands back to its run.
pub(crate) fn nested_done(link: RunLink, fuel: u32, heap: u128, failed: Option<HotDiagnostic>) {
    let failed_now = failed.is_some();
    if let Some(d) = failed {
        NESTED_FAIL.with(|f| *f.borrow_mut() = Some(d));
    }
    LINK.with(|l| {
        l.set(RunLink {
            fuel,
            heap,
            failed: link.failed || failed_now,
            ..link
        })
    });
}

/// A run's [`Ctx`] for one host call: publishes the run's budget while it lives, and takes back
/// what runs nested in the call spent, and their failure.
pub(crate) struct HostCtx<'c, B: UiBackend> {
    pub ctx: Ctx<'c, B>,
    fuel: &'c mut u32,
    heap: &'c mut u128,
    failed: &'c Cell<Option<Box<HotDiagnostic>>>,
    prev: RunLink,
}

impl<'c, B: UiBackend> HostCtx<'c, B> {
    pub(crate) fn new(
        ctx: Ctx<'c, B>,
        fuel: &'c mut u32,
        heap: &'c mut u128,
        kind: FuelKind,
        depth: usize,
        stack_base: usize,
        failed: &'c Cell<Option<Box<HotDiagnostic>>>,
    ) -> Self {
        let link = RunLink {
            live: true,
            fuel: *fuel,
            heap: *heap,
            kind,
            depth,
            stack_base,
            failed: false,
        };
        let prev = LINK.with(|l| l.replace(link));
        HostCtx {
            ctx,
            fuel,
            heap,
            failed,
            prev,
        }
    }
}

impl<B: UiBackend> Drop for HostCtx<'_, B> {
    fn drop(&mut self) {
        let now = LINK.with(|l| l.replace(self.prev));
        *self.fuel = now.fuel.min(*self.fuel);
        *self.heap = now.heap.max(*self.heap);
        if now.failed {
            if let Some(d) = NESTED_FAIL.with(|f| f.borrow_mut().take()) {
                let first = self.failed.take();
                self.failed.set(Some(first.unwrap_or_else(|| Box::new(d))));
            }
            // The run stops at its next step, with the nested run's diagnostic.
            *self.fuel = 0;
        }
    }
}

impl<'c, B: UiBackend> Deref for HostCtx<'c, B> {
    type Target = Ctx<'c, B>;
    fn deref(&self) -> &Ctx<'c, B> {
        &self.ctx
    }
}

impl<B: UiBackend> DerefMut for HostCtx<'_, B> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.ctx
    }
}
