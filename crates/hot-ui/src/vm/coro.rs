//! Interpreted async code: futures, spawned tasks and the coroutines that run them.
//!
//! An `async` block (and the body of an `async fn` or an `async` closure) compiles to a function
//! of its own; its value is a future that runs that function when it is `.await`ed, as a frame
//! on the awaiting coroutine's own stack. `cx.spawn(async move |cx| ..)` makes a [`HotTask`],
//! which `.detach()` hands to the backend ([`crate::UiBackend::spawn`]); the backend's executor
//! drives it with [`HotTask::resume`]. A task suspends only on a future from the host (a
//! function registered with [`crate::HostTable::register_async_fn`], or a value made with
//! [`host_future`]); the executor polls that future and resumes the task with its output.
//!
//! A task owns its value stack and frame stack, and its frames hold the version of the module
//! they were made from: a reload while it is suspended never changes the code it resumes in.
//! Each step (start, or resume after a host future) is one callback run with its own
//! [`crate::EvalLimits::max_callback_ops`] fuel; a step that trips a limit ends the task with a
//! diagnostic.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::task::{Context, Poll, Waker};

use super::{run_task_step, Coroutine, StepIn, StepOut, VmModule};
use crate::backend::{HotClosure, RtVal, UiBackend};
use crate::diag::{HotDiagnostic, Span};
use crate::value::HotVal;

/// A future from the host that an interpreted task awaits: it ends with a plain value, or with a
/// message that becomes a diagnostic at the `.await`.
pub type HostFuture = Pin<Box<dyn Future<Output = Result<HotVal, String>>>>;

/// The value interpreted code holds for a host future (see [`host_future`]).
#[derive(Clone)]
pub(crate) struct PendingFuture(pub(crate) Rc<RefCell<Option<HostFuture>>>);

/// A host future as a value interpreted code can `.await` inside a spawned task: what a host
/// function returns to make `fetch(id).await` work (see also
/// [`crate::HostTable::register_async_fn`]). Awaiting it suspends the task until the backend's
/// executor has its output; it can be awaited once.
pub fn host_future(fut: impl Future<Output = Result<HotVal, String>> + 'static) -> HotVal {
    HotVal::opaque(PendingFuture(Rc::new(RefCell::new(Some(Box::pin(fut))))))
}

/// The value interpreted code holds for a task made by `cx.spawn(..)` and not yet detached.
pub(crate) struct TaskHandle<B: UiBackend>(pub(crate) Rc<RefCell<Option<HotTask<B>>>>);

impl<B: UiBackend> Clone for TaskHandle<B> {
    fn clone(&self) -> Self {
        TaskHandle(self.0.clone())
    }
}

/// Where a task is in its life. The one place that moves it on is [`HotTask::resume`] (and
/// [`HotTask::cancel`]).
enum TaskState<B: UiBackend> {
    /// Made by `cx.spawn(f)`: `f` has not been called yet.
    Created(Rc<HotClosure<B>>),
    /// Waiting for the host future its last step returned; resumed with that future's output.
    Suspended(Box<Coroutine<B>>),
    /// A step is running (the coroutine is out on the VM).
    Running,
    /// Ran to the end.
    Finished,
    /// Ended with this diagnostic (recorded where the module reports errors).
    Failed(HotDiagnostic),
    /// Cancelled before it finished.
    Cancelled,
}

/// What [`HotTask::resume`] did.
#[non_exhaustive]
pub enum TaskStep {
    /// The task waits for this host future: poll it to completion, then call
    /// [`HotTask::resume`] again with its output.
    Wait(HostFuture),
    /// The task ran to the end, with this value (`()` for a value that is not plain data).
    Done(HotVal),
    /// The task ended with this diagnostic; it is already recorded where the module reports
    /// runtime errors.
    Failed(HotDiagnostic),
    /// The task was cancelled.
    Cancelled,
}

/// An interpreted task: `cx.spawn(async move |cx| ..)` (or `window.spawn(cx, ..)`), handed to
/// [`crate::UiBackend::spawn`] by `.detach()`.
///
/// A backend's executor drives it: call [`HotTask::resume`] with `None` to start it; on
/// [`TaskStep::Wait`] poll the future, then resume with `Some(output)`; stop on any other step.
/// Drop it (or call [`HotTask::cancel`]) to cancel it.
pub struct HotTask<B: UiBackend> {
    state: TaskState<B>,
    module: Rc<VmModule>,
    needs_window: bool,
    span: Span,
    /// Where this task is in a chain of tasks spawned one from another without yielding to the
    /// host ([`crate::EvalLimits::max_task_chain`]): 0 for a task spawned outside a task or by
    /// a task that has yielded.
    chain: u32,
    /// Whether the task has suspended on a host future that was not ready yet: it waited for
    /// the host (a timer, I/O), so the tasks it spawns from then on start a new chain.
    yielded: bool,
    /// Counts this task among its engine's live tasks until it ends or is dropped.
    live: Option<LiveTask>,
}

/// One live task in its engine's count ([`crate::EvalLimits::max_live_tasks`]).
struct LiveTask(Rc<Cell<u32>>);

impl LiveTask {
    fn new(count: Rc<Cell<u32>>) -> Self {
        count.set(count.get().saturating_add(1));
        LiveTask(count)
    }
}

impl Drop for LiveTask {
    fn drop(&mut self) {
        self.0.set(self.0.get().saturating_sub(1));
    }
}

impl<B: UiBackend> HotTask<B> {
    pub(crate) fn new(
        entry: Rc<HotClosure<B>>,
        needs_window: bool,
        span: Span,
        chain: u32,
        live: Option<Rc<Cell<u32>>>,
    ) -> Self {
        let module = entry.inner.module.clone();
        HotTask {
            state: TaskState::Created(entry),
            module,
            needs_window,
            span,
            chain,
            yielded: false,
            live: live.map(LiveTask::new),
        }
    }

    /// Whether the task was made by `window.spawn(cx, ..)`: every step needs that window. An
    /// executor that cannot reach the window any more resumes the task without it (or calls
    /// [`HotTask::cancel`]); either way the task ends cancelled, and nothing is reported.
    pub fn needs_window(&self) -> bool {
        self.needs_window
    }

    /// Whether the task has ended (finished, failed or cancelled).
    pub fn is_done(&self) -> bool {
        matches!(
            self.state,
            TaskState::Finished | TaskState::Failed(_) | TaskState::Cancelled
        )
    }

    /// Runs the task's next step: from its start when `input` is `None` and it has not started,
    /// or from the `.await` it is suspended at, with `input` as the host future's output (an
    /// `Err` fails the task at that `.await`). The step is one callback run, in `window` (when
    /// the task needs one) and `cx`.
    ///
    /// A task made by `window.spawn` resumed with no `window` (the window is gone) is cancelled:
    /// the step does not run and no diagnostic is recorded, since a closed window is not an
    /// error in the file. Resuming a task that has ended returns how it ended. Starting a task
    /// that already started, or resuming a suspended one without the output it waits for,
    /// fails it.
    pub fn resume(
        &mut self,
        backend: &B,
        window: Option<&mut B::Window>,
        cx: &mut B::Cx,
        input: Option<Result<HotVal, String>>,
    ) -> TaskStep {
        let step = self.step(backend, window, cx, input);
        if self.is_done() {
            // An ended task is no longer live.
            self.live = None;
        }
        step
    }

    fn step(
        &mut self,
        backend: &B,
        window: Option<&mut B::Window>,
        cx: &mut B::Cx,
        input: Option<Result<HotVal, String>>,
    ) -> TaskStep {
        let step = match (
            std::mem::replace(&mut self.state, TaskState::Running),
            input,
        ) {
            (TaskState::Created(entry), None) => StepIn::Start(entry),
            (TaskState::Suspended(co), Some(out)) => StepIn::Resume(co, out),
            (TaskState::Finished, _) => {
                self.state = TaskState::Finished;
                return TaskStep::Done(HotVal::Unit);
            }
            (TaskState::Failed(d), _) => {
                self.state = TaskState::Failed(d.clone());
                return TaskStep::Failed(d);
            }
            (TaskState::Cancelled, _) => {
                self.state = TaskState::Cancelled;
                return TaskStep::Cancelled;
            }
            (TaskState::Created(_), Some(_)) => {
                return self.fail("the task was resumed with a value before it started")
            }
            (TaskState::Suspended(_), None) => {
                return self.fail("the task was resumed without the output of the future it awaits")
            }
            (TaskState::Running, _) => return self.fail("the task was resumed while it ran"),
        };
        if self.needs_window && window.is_none() {
            // Its window is gone: the task can never run another step.
            self.state = TaskState::Cancelled;
            return TaskStep::Cancelled;
        }
        // The chain a task spawned in this step joins.
        let child_chain = if self.yielded {
            0
        } else {
            self.chain.saturating_add(1)
        };
        match run_task_step(
            backend,
            &self.module,
            window,
            cx,
            step,
            self.span,
            child_chain,
        ) {
            StepOut::Wait(co, mut fut) => {
                // Poll once: a future that is ready already did not make the task wait for the
                // host. The executor polls it again either way (a future may be polled with a
                // new waker), so it drives the task exactly as before.
                let poll = fut.as_mut().poll(&mut Context::from_waker(Waker::noop()));
                let fut = match poll {
                    Poll::Pending => {
                        self.yielded = true;
                        fut
                    }
                    Poll::Ready(out) => Box::pin(std::future::ready(out)) as HostFuture,
                };
                self.state = TaskState::Suspended(co);
                TaskStep::Wait(fut)
            }
            StepOut::Done(v) => {
                self.state = TaskState::Finished;
                TaskStep::Done(v.into_hot().unwrap_or(HotVal::Unit))
            }
            StepOut::Failed(d) => {
                self.module.record_error(&d);
                self.state = TaskState::Failed(d.clone());
                TaskStep::Failed(d)
            }
        }
    }

    /// Cancels the task: a task that has not ended will not run again.
    pub fn cancel(&mut self) {
        if !self.is_done() {
            self.state = TaskState::Cancelled;
        }
        self.live = None;
    }

    fn fail(&mut self, msg: &str) -> TaskStep {
        let d = HotDiagnostic {
            file: self.module.file.to_path_buf(),
            line: self.span.line,
            col: self.span.col,
            message: msg.to_string(),
            hint: None,
        };
        self.module.record_error(&d);
        self.state = TaskState::Failed(d.clone());
        TaskStep::Failed(d)
    }
}

/// Whether `v` is a value `.await` can wait on: an interpreted future or a host future.
pub(crate) fn is_future<B: UiBackend>(v: &RtVal<B>) -> bool {
    match v {
        RtVal::Closure(c) => c.inner.proto.is_async,
        RtVal::Data(HotVal::Opaque(o)) => o.downcast_ref::<PendingFuture>().is_some(),
        _ => false,
    }
}
