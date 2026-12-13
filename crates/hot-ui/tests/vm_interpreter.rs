//! The interpreter integration suite, run again with the bytecode VM selected: every
//! assertion is the same, only the engine differs (see `common::reset_registry`).

#[path = "interpreter.rs"]
mod suite;
