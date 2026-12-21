//! **hot-ui**: Bring-Your-Own-Toolkit dual-mode Rust UI interpreter, for GPUI and egui.
//!
//! Mark a view function with `#[hot_ui::hot_ui]`, a declarative GPUI view or an immediate-mode
//! egui view (`fn view(ui: &mut egui::Ui, state: &mut State) -> R`):
//! - In **release / non-dev builds** (`not(feature = "dev")`), the macro expands to the original
//!   compiled Rust function untouched (zero runtime overhead).
//! - In **dev builds** (`feature = "dev"`), saving the `.rs` file reparses the function body
//!   with `syn` in `< 5 ms`, updates the global [`HotRegistry`], wakes the app (unfocused GPUI
//!   windows; an egui repaint), and runs the updated function live. GPUI views keep their
//!   stateful child entities ([`HotSlots`]) and keyed local state (`window.use_keyed_state`);
//!   egui views get their `&mut` state copied back after each successful run and keep keyed
//!   state (`hot_state`); when a reloaded egui view fails partway, the bridge asks egui to
//!   discard the pass, which is then drawn by the last good version.
//!
//! This crate has **zero GPUI and egui dependencies**. Consumer crates bind their own toolkit
//! crate once: `hot_ui::bind_gpui!(gpui);` (plus `hot_ui::bind_gpui_kit!(gpui_kit);` for the
//! kit's widgets), or `hot_ui::bind_egui!(egui);`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod callback;
mod deep;
pub mod slots;
mod text;
pub mod value;

#[cfg(feature = "vm")]
pub mod args;
#[cfg(feature = "vm")]
pub mod backend;
#[cfg(feature = "vm")]
pub mod compiler;
#[cfg(feature = "vm")]
pub mod diag;
#[cfg(feature = "dev")]
pub mod dispatch;
#[cfg(feature = "vm")]
pub mod engine;
#[cfg(feature = "vm")]
mod fmtspec;
#[cfg(feature = "vm")]
pub mod ir;
#[cfg(feature = "vm")]
mod items;
#[cfg(feature = "vm")]
pub mod limits;
#[cfg(feature = "vm")]
pub mod lower;
#[cfg(feature = "vm")]
pub(crate) mod nest;
#[cfg(feature = "dev")]
pub mod registry;
#[cfg(feature = "vm")]
pub(crate) mod resolve;
#[cfg(feature = "vm")]
pub(crate) mod rt;
#[cfg(feature = "vm")]
pub mod scope;
#[cfg(feature = "vm")]
mod serde_attrs;
#[cfg(feature = "vm")]
pub mod types;
#[cfg(feature = "vm")]
pub mod vm;
#[cfg(feature = "dev")]
pub mod watcher;
#[cfg(feature = "wire")]
pub mod wire;

pub use callback::{ErasedCallback, HotCallback};
pub use hot_ui_macros::*;
pub use slots::HotSlots;
pub use value::{
    EnumFields, HotAction, HotVal, HotValue, LocalStateHandle, OpaqueVal, StructShape, StructVal,
};

#[cfg(feature = "vm")]
pub use args::{Args, NodeCall, StyleBatch, StyleOp};
#[cfg(feature = "vm")]
pub use backend::{
    call_closure_in_run, invoke_event_closure, Ctx, HostTable, HotClosure, HotPlace, HotWidget,
    RtVal, UiBackend, WidgetPlugin,
};
#[cfg(feature = "vm")]
pub use compiler::{CompileConfig, CompileDiag};
#[cfg(feature = "vm")]
pub use diag::{closest_match, levenshtein, BinOp, HotDiagnostic, Span};
#[cfg(feature = "dev")]
pub use dispatch::{register_backend_runner, register_pure_runner, run_with_backend, HotArg};
#[cfg(feature = "vm")]
pub use engine::{ContextKind, HotEngine, ModuleId, OutputStream, OutsideItem};
#[cfg(feature = "vm")]
pub use limits::{EvalLimits, FuelKind, HotEvalError};
#[cfg(feature = "dev")]
pub use registry::{
    all_diagnostics, latest_diagnostic, resolve_source_path, status, wake_channel, HotFnMeta,
    HotRegistry, HotStatus, HotWakeEvent, WakeHandler, WakeNext, WakeReceiver, WakeSender,
};
#[cfg(feature = "vm")]
pub use scope::FileScope;
#[cfg(feature = "vm")]
pub use vm::coro::{host_future, HostFuture, HotTask, TaskStep};
#[cfg(feature = "dev")]
pub use watcher::{start_watching, watch_extra_file, WatchConfig};
#[cfg(feature = "wire")]
pub use wire::{
    decode_json, decode_postcard, encode_json, encode_postcard, WireError, WireLimits, WireType,
};

/// Whether the interpreter and file watcher are compiled into this build.
pub const IS_DEV: bool = cfg!(feature = "dev");
