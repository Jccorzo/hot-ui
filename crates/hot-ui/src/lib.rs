//! **hot-ui**: Bring-Your-Own-GPUI dual-mode Rust UI interpreter.
//!
//! Mark any declarative GPUI view function with `#[hot_ui::hot_ui]`:
//! - In **release / non-dev builds** (`not(feature = "dev")`), the macro expands to the original
//!   compiled Rust function untouched (zero runtime overhead).
//! - In **dev builds** (`feature = "dev"`), saving the `.rs` file reparses the function body
//!   with `syn` in `< 5 ms`, updates the global [`HotRegistry`], wakes unfocused GPUI windows,
//!   and evaluates the updated UI tree live while preserving stateful child entities
//!   ([`HotSlots`]) and keyed local state (`window.use_keyed_state`).
//!
//! This crate has **zero GPUI dependencies**. Consumer crates bind their own `gpui` or
//! `gpui-kit` crate once via `hot_ui::bind_gpui!(gpui);`.

#![forbid(unsafe_code)]
#![deny(missing_docs)]

pub mod callback;
pub mod slots;
pub mod value;

#[cfg(feature = "dev")]
pub mod backend;
#[cfg(feature = "dev")]
pub mod dispatch;
#[cfg(feature = "dev")]
pub mod eval;
#[cfg(feature = "dev")]
pub mod ir;
#[cfg(feature = "dev")]
pub mod limits;
#[cfg(feature = "dev")]
pub mod lower;
#[cfg(feature = "dev")]
pub mod registry;
#[cfg(feature = "dev")]
pub mod scope;
#[cfg(feature = "dev")]
pub mod watcher;

pub use callback::{ErasedCallback, HotCallback};
pub use hot_ui_macros::*;
pub use slots::HotSlots;
pub use value::{EnumFields, HotAction, HotVal, HotValue, LocalStateHandle, OpaqueVal, StructVal};

#[cfg(feature = "dev")]
pub use backend::{Ctx, HostTable, HotClosure, HotWidget, RtVal, UiBackend, WidgetPlugin};
#[cfg(feature = "dev")]
pub use dispatch::{register_backend_runner, register_pure_runner, run_with_backend, HotArg};
#[cfg(feature = "dev")]
pub use limits::{EvalLimits, FuelKind, HotEvalError};
#[cfg(feature = "dev")]
pub use registry::{
    all_diagnostics, closest_match, latest_diagnostic, levenshtein, resolve_source_path, status,
    wake_channel, HotDiagnostic, HotFnMeta, HotRegistry, HotStatus, HotWakeEvent, WakeHandler,
    WakeNext, WakeReceiver, WakeSender,
};
#[cfg(feature = "dev")]
pub use scope::FileScope;
#[cfg(feature = "dev")]
pub use watcher::{start_watching, watch_extra_file, WatchConfig};

/// Whether the interpreter and file watcher are compiled into this build.
pub const IS_DEV: bool = cfg!(feature = "dev");
