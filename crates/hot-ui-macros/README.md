# `hot-ui-macros`

Procedural macros for [`hot-ui`](https://crates.io/crates/hot-ui): `#[hot_ui]`, `#[derive(HotValue)]`, `#[derive(HotAction)]`, `#[derive(HotWidget)]`, `bind_gpui!`, `bind_gpui_kit!` and `bind_egui!`.

Depend on `hot-ui`, not on this crate: `hot-ui` re-exports every macro here, and the code they generate refers to `hot_ui::…` paths. See the [`hot-ui` README](https://github.com/Jccorzo/hot-ui#readme).

Licensed under either of Apache License, Version 2.0 or MIT license at your option.
