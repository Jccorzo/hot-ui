# Changelog

## 0.1.0

First release.

- `#[hot_ui]`: compiled as written without the `dev` feature; with it, reparsed and interpreted after each save.
- `#[derive(HotValue)]`, `#[derive(HotAction)]`, `#[derive(HotWidget)]`, `bind_gpui!` and `bind_gpui_kit!`.
- `HotSlots` for stateful child elements, `window.use_keyed_state` for view-local state.
- Last-known-good recovery with `file:line:col` diagnostics and typo suggestions.
- A debounced file watcher that wakes unfocused windows.
