# Writing `#[hot_ui]` views

This guide covers the choices you make once `hot-ui` is wired in (see the [README](../README.md) for setup). The sections up to [Async callbacks](#async-callbacks) are about GPUI, and [`examples/meridian`](../examples/meridian) uses every pattern in them; [egui views](#egui-views) is about egui, with [`examples/egui-demo`](../examples/egui-demo) as its example. The rest applies to both.

## Keep the build modes apart

Put the interpreter behind a feature of your own, so default and release builds never compile it:

```toml
[dependencies]
hot-ui = "0.3"

[features]
hot-ui = ["hot-ui/dev"]
```

Keep all GPUI glue in one module (by convention `hot_bridge.rs`). It always exports `UiCallback<A>` and `UiSlots`, and only under the feature does it call `bind_gpui!`, register host items, and start the watcher. With egui, call `bind_egui!(egui)` unconditionally (without `vm` it emits only the keyed-state helpers and an empty `install_hot_ui_backend`) and start the watcher under the feature. Test your UI in both modes: with the feature off, `#[hot_ui]` functions are the compiled code you ship.

## Props and actions, or keyed state

- **Props (`#[derive(HotValue)]`) and actions (`#[derive(HotAction)]`)** carry state your app or the parent view owns: data, form submission, navigation, settings. Build the `UiCallback` from `cx.weak_entity()` inside `Render::render`, so the closure is `'static` and never re-borrows the view that is rendering.
- **`window.use_keyed_state("key", cx, |_, _| init)`** holds state that belongs to the view alone: a collapsed section, a hover disclosure, a selected preview tab. Values survive reloads, and you can add a new `use_keyed_state` while the app runs.

## Keep stateful controls in slots

Inputs, editors, terminals and child `Entity<V>` views must stay owned by the parent view, or their focus, cursor and text reset on every reload. Pass them in through `UiSlots`:

```rust
let mut slots = UiSlots::new()
    .with("url_input", Input::new(&self.url_input).into_any_element())
    .with("name_input", Input::new(&self.name_input).into_any_element());
render_signup_card(&props, &mut slots, on_action, window, cx)
```

Place each slot anywhere in the view with `slots.take("url_input")` or `.when_some(slots.try_take("url_input"), |el, s| el.child(s))`. Moving a slot to another container and saving keeps the control's live state.

## Helpers in the same file

A view can call the plain functions, the associated functions and the consts of its own file, and after a save the interpreter runs the new versions of those too:

```rust
const GAP: i64 = 4;

fn pill(label: &str, count: usize) -> Div {
    div().id(label).child(format!("{label}: {count}"))
}

struct Card;

impl Card {
    const PAD: i64 = GAP * 2;

    fn header(title: &str) -> Div {
        div().child(title.to_string())
    }
}

#[hot_ui]
fn render_orders(props: &OrdersProps, window: &mut Window, cx: &mut App) -> AnyElement {
    v_flex()
        .child(Card::header(&props.title))
        .child(pill("open", props.open.len()))
        .into_any_element()
}
```

- Each save reads the whole file at once: the `#[hot_ui]` functions, the functions without the attribute, the associated functions of inherent `impl` blocks (called as `Type::name(..)`, or `Self::name(..)` inside the `impl`), and `const` items at the top level and in `impl` blocks (`NAME`, `Type::NAME`, `Self::NAME`). They are swapped in together, so a view never calls a helper from an older save.
- A helper can return any value (an element under construction, a `String`, a number, an `Option`, a tuple, a list) and the caller keeps chaining on it. Only the `#[hot_ui]` function's own result becomes an element.
- Arguments are passed as Rust would: `&x`, `&mut x` and plain values; parameters typed `&str`, `&T` or `&[T]` take them. A `&mut` parameter writes back to the caller's variable (`bump(&mut total)`), or to a field or list element of it (`bump(&mut order.lines[i].qty)`), in a call of a function or of a method. A `&mut` parameter can be passed on as it is (`helper(state)`, `ui.checkbox(open, ..)`). A `&mut` argument to something outside the file (a host function, a widget of a bridge) is handed over as the place itself (`RtVal::MutRef`), and what the host writes there lands in the variable, field or list element; before 0.3 the host got a copy of the value.
- `let r = &mut place` makes `r` stand for the place (aliases of aliases too, and closures that capture them), and so do patterns over a `&mut` place in `if let`, `while let`, `match`, `let` and `let .. else` (`if let Some(sel) = &mut s.selected`, `match &mut s.mode`, `ref mut`, nested patterns, slice elements), `get_mut(i)`, `first_mut()`, `last_mut()` and `Option::as_mut()` when matched or unwrapped, `Option`'s `take`, `replace`, `insert`, `get_or_insert` and `get_or_insert_with`, and `std::mem::swap`, `replace` and `take`. Two rules: every `&mut` form either writes through to its place or is a diagnostic, and a value argument is never changed by a callee, whatever the parameter looks like. The forms refused are listed under [egui limits](../README.md#egui-limits) (they are the same in GPUI views).
- A closure without `move` shares the variables it changes with the function that made it (`let mut n = 0; let mut bump = || n += 1; bump();` leaves `n` at 1), however deep it is nested, whether it is called directly or by a builtin such as `.for_each(..)`, and a captured variable it hands to a call (`|| bump(&mut n)`) is the shared one. A `move` closure keeps its own copies of plain variables (changes to them last from call to call, and copying or cloning the closure copies them) and shares the `&mut` parameters it captures. Before 0.3 every closure copied what it captured.
- `push`, `pop`, `extend`, `push_str`, `retain`, `sort_by_key`, and on a list `remove`, `insert`, `clear`, `truncate`, `swap`, `drain`, `dedup`, `sort`, `sort_by` and `reverse`, on a string `clear`, `truncate`, `insert`, `insert_str` and `remove`, change their receiver where it is: a local, a field or a nested field of one (`order.lines[i].tags.push(t)`), `self` and its fields in a `&mut self` or `mut self` method, and a `&mut` parameter. What Rust panics on (`v.remove(5)` on a shorter list, `drain(..=usize::MAX)`, `x.clamp(2.0, 0.0)`) is a diagnostic. Sorts are stable and run in the engine, so a comparator cannot make them panic; `sort` and `sort_by_key` over floats are a diagnostic that points at `sort_by(|a, b| a.total_cmp(b))`. Other mutating methods (`sort_unstable`, `append`, `split_off`, ..) are unknown methods, never a change that is lost. The call on a temporary (`make().tags.push(t)`) is a diagnostic too. Parameters can be patterns, such as `(w, h): (i64, i64)` or `Theme { accent, .. }: &Theme`.
- A const whose value is literal arithmetic is folded on save. One const that depends on itself (`A = B + 1`, `B = A`) is a diagnostic where it is used.
- A helper that uses something the interpreter does not run (an `unsafe` block, a syntax it does not support) does not fail the save. It fails only when a view calls it, with a diagnostic at the call that names the helper and the reason. Methods that take `self` are not interpreted; give the view an associated function instead.
- Helpers can recurse, up to the call-depth limit (see below).

- A view calls a `#[hot_ui]` function of another watched file as Rust does: by its module path (`rows_a::rows(..)`, `super::rows_b::rows(..)`, `crate::ui::rows_b::rows(..)`) or by a name its `use` brings in (`use super::rows_b::rows;`, a glob, a rename). The file is the one that path names, whatever order the files were reloaded in. A bare name that several watched files define and nothing tells apart is a diagnostic at the call.
- A host item a watched file re-exports (`pub use kit::Badge;` in `a.rs`) can be reached from another watched file through it (`use crate::a::Badge;`, `use crate::a::*;`, `crate::a::Badge::new()`), and a name a file imports under another name (`use kit::Badge as Tag;`) can be called by that name. When the path as written reaches no host item, the host is asked for the path it stands for (`kit::Badge::new`). Only files with a `#[hot_ui]` function are read in dev mode, so a re-export in a file without one is not seen.

## Expose your own helpers

Anything a view calls from other files besides GPUI builders (theme tokens, icon enums, shared helper functions, custom widgets) has to be registered with the interpreter in `register_host_setup`. Use `#[derive(HotWidget)]` plus `register_widget::<W>(table)` for widgets, and the `HostTable` registration methods for constants and functions. An unregistered call fails as a diagnostic, never as a panic.

## Kit widgets in interpreted views

With `bind_gpui_kit!`, an interpreted view builds `gpui-kit` widgets with the kit's own constructors and builder methods. The README lists the bound widgets. Each widget also takes the methods of the traits it implements, so `.small()`, `.disabled(..)`, `.selected(..)`, `.outline()`, `.child(..)` and the `Styled` methods work wherever the compiled code accepts them.

Callbacks receive the same payload types as compiled code, and both closure forms work:

```rust
Switch::new("armed")
    .checked(props.armed)
    .on_click(move |checked, window, cx| on_action.emit(Action::Armed(*checked), window, cx))

TabBar::new("tabs")
    .selected_index(props.tab)
    .children(tabs)
    .on_click(move |&ix, window, cx| on_tab.emit(Action::Tab(ix), window, cx))
```

`RadioGroup` and `TabBar` pass `&usize`, `ButtonGroup` passes `&Vec<usize>` and `ToggleGroup` passes `&Vec<bool>`. `Switch`, `Radio`, `Checkbox` and `Toggle` pass `&bool`.

Ids work as they do in compiled code: `"name"`, a runtime `String`, a `usize`, or `("name", ix)`. A negative number is an error, not an id.

Some things work differently when interpreted:

- `.context_menu(..)` needs an id on the element first (`div().id("rows").context_menu(..)`). Without one, the kit would key the menu by source location, which an interpreted view does not have, so the call is a diagnostic.
- Inside a context menu, `PopupMenu` takes `label`, `separator`, `link`, `item(PopupMenuItem::..)`, `min_w`, `max_w`, `max_h`, `scrollable` and `external_link_icon`. Menu items that dispatch GPUI actions or open submenus are not available; use `PopupMenuItem::new(..).on_click(..)`.
- `window.open_dialog`, `window.open_alert_dialog` and `window.push_notification` need the window to be opened through `gpui_kit::open_window`, which wraps it in the kit's `Root`. Without the `Root` the call is a diagnostic rather than a panic. Inside `Popover::content`, the state argument is `()`.
- A widget used as a value that is not an element (a `PopupMenu`, a `Notification`) renders as a bordered box that names the problem.

## Async callbacks

An interpreted callback can start async work the way compiled GPUI code does, and the async part is interpreted too:

```rust
use std::time::Duration;

#[hot_ui]
pub fn render_sync_button(window: &mut Window, cx: &mut App) -> AnyElement {
    let syncs = window.use_keyed_state("syncs", cx, |_, _| 0usize);
    let count = *syncs.read(cx);
    Button::new("sync")
        .child(format!("Synced {count}"))
        .on_click(move |_, _, cx| {
            let syncs = syncs.clone();
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_millis(250)).await;
                syncs.update(cx, |n, cx| {
                    *n += 1;
                    cx.notify();
                });
            })
            .detach();
        })
        .into_any_element()
}
```

- `cx.spawn(async move |cx| ..)` (from `&mut App`) and `window.spawn(cx, async move |cx| ..)` make a task; `.detach()` hands it to the backend, which runs it. A task that is never detached never runs, as in GPUI.
- `async fn` helpers, `async { .. }` blocks and `async` closures work anywhere in the file, and `.await` works inside them. Awaiting interpreted async code runs it on the spot; awaiting a host future (a timer, a request) suspends the task until the future is ready.
- Inside a task, `cx.update(|cx| ..)` runs a closure in the app context, and in a window task `cx.update(|window, cx| ..)` returns `Ok(value)`, as `AsyncWindowContext::update` does. Keyed state updates (`state.update(cx, ..)`) take the task's `cx` directly.
- A task keeps the version of the file it started in until it ends: saving the file while a task waits does not change the code it resumes in. The next task runs the new code.
- A window task needs its window for every step. If the window closes while the task waits, the task is cancelled: the rest of it never runs, and nothing is reported, since a closed window is not an error in the file. (A compiled task would instead get `Err` from `cx.update(|window, cx| ..)`; write the task so that doing nothing is the right outcome, as `let _ = cx.update(..)` does.)
- Each step of a task (from its start, or from one host future to the next) is one callback run with its own `max_callback_ops` of fuel. A step that trips a limit, or a host future that fails, ends the task with a diagnostic at the line where it happened, recorded like any callback error. What earlier steps did stays done.

What is not supported, each reported as a diagnostic with its `file:line:col`:

- `cx.spawn(async move |this, cx| ..)` from a `Context<T>` (the view's handle is compiled code the interpreter cannot hold). Spawn from `&mut App` and update keyed state instead.
- Awaiting a spawned task (`cx.spawn(..).await`); detach it.
- Awaiting the same future twice, calling a future as a function, and `.await` outside `async` code (a compile error, as in Rust).
- `#[hot_ui]` functions themselves cannot be `async`: render synchronously and spawn from a callback.

Your own async functions become awaitable with `HostTable::register_async_fn("api::fetch_order", |args, ctx| Ok(async move { .. }))`, or by returning `hot_ui::host_future(..)` from any host function. The future resolves to a `HotVal`, or to an error message that fails the task at its `.await`. The GPUI bridge provides `cx.background_executor().timer(duration)`; backends other than GPUI run tasks through `UiBackend::spawn`, whose default refuses with a diagnostic at the `.detach()` (see `HotTask::resume` for the executor's side: an executor that has lost a task's window resumes it without one, and the task ends cancelled).

## egui views

`hot_ui::bind_egui!(egui);` generates `EguiBackend`, a backend whose window type is `egui::Ui` and whose context type is `()`. egui is immediate mode: a view draws while it runs, and an interpreted run draws into the same `Ui` the compiled function would. [`examples/egui-demo`](../examples/egui-demo) has views of every kind below, compiled and interpreted from the same files, and tests that compare the two.

### View shapes and parameter roles

```rust
#[hot_ui::hot_ui]
pub fn form(ui: &mut egui::Ui, form: &mut Form) -> i64 { .. }

#[hot_ui::hot_ui]
pub fn titled_button(ui: &mut egui::Ui, title: &str) -> egui::Response { .. }

#[hot_ui::hot_ui]
pub fn settings_window(ctx: &egui::Context, open: &mut bool) { .. }
```

Each parameter has a role, read from its type:

- `&mut Ui` (a type named `Ui`, taken by `&mut`) is the `ui` guest code draws into. An egui view takes no context parameter: the backend's context is `()`.
- `&mut T` is state: copied into the run as a place, and its final value copied back after a run that succeeds (see below). `T` needs `HotValue` to be copied back, and must be a type the macro can name (no references, lifetimes or `impl Trait` in it); otherwise it is passed in as a value and never written back.
- `&T` and `T` are copied in as values: `HotValue` types as data, `&str` and `String` as text, anything else that is `Clone + 'static` (such as `&egui::Context`) as a host value.
- The function returns its declared type: `()`, a `HotValue` type (`bool`, `i64`, `String`, your own structs and enums), a host value such as `egui::Response`, or an `Option` of one. A run whose value does not convert to it fails like any other run: a diagnostic ("`toolbar` returned ..., which does not convert to its return type ..."), then the fallback.
- The return type must be one the macro can name. A function taking `&mut Ui` that returns `impl Trait` or a type with a lifetime is a compile error, because that shape needs a context parameter.

A view does not need a `ui`: `settings_window` above shows an `egui::Window` on the context it is given (`settings_window(ui.ctx(), &mut open)`), and is dispatched like the others. Functions that take neither a window nor a context run on the backend registered last with a `()` context, which in an egui app is `EguiBackend`. A view calls other `#[hot_ui]` views as plain functions (`counter(ui, 7)` inside `toolbar`); after a reload they run interpreted too.

Before the first reload of its file, and in every build without `dev`, a `#[hot_ui]` function is the compiled function.

### State through `&mut` parameters

The app owns the state and passes it by `&mut`, as compiled egui code does: `form::form(ui, &mut self.form)`.

- **A run that succeeds:** each `&mut` parameter's final value is converted back with `HotValue::from_hot` and assigned to the caller's variable, after the run. A value that does not convert back (a field the edited view set to another type) fails the run with a diagnostic that names the parameter and the first part that differs ("`form` left a value in `state` that does not convert back to `State`: `state.items[0]` is a value of type `integer` where it was a value of struct `Item`"), and nothing is written.
- **A run that fails** (an error, a limit, a value that does not convert): nothing it did to the `&mut` parameters is kept, whatever it wrote before failing. The fallback starts from the values the call began with.
- **The fallback** is the last version of the function that ran cleanly, or the compiled function when none has. What it writes is kept, as if it had been called directly.

Arrays convert back at their length (`[u8; 3]`, `[f32; 4]`), and a tuple only from a tuple of its own length. A `&mut [T]`, `&mut str` or other unsized parameter is copied in and never written back.

### `&mut` to widgets

A widget that edits a value takes `&mut place`, as in compiled egui code, and the place can be a local, a field, a field of a `&mut` parameter, a list element or a field of one, a `&mut` parameter or loop variable passed as it is, or a `&mut` binding:

```rust
ui.checkbox(&mut form.enabled, "Enabled");
ui.radio_value(&mut form.mode, Mode::Safe, "Safe");
ui.text_edit_multiline(&mut form.notes);
ui.checkbox(&mut rows[i].on, format!("row {i}"));
for row in rows.iter_mut() {
    ui.checkbox(&mut row.on, "Done");
}
```

The widget receives the place itself, not a copy (`RtVal::MutRef`). Showing it reads the place into a Rust value of the type egui wants, shows the egui widget over that value, and writes the place back only when egui changed the value: a disabled or invisible widget, one clipped out of a scroll area, one in the body of a collapsed header, or a click that changes nothing writes nothing (`examples/egui-demo/tests/writes.rs`). The widget's response (`.changed()`, `.clicked()`) is egui's.

Builders that borrow their value keep the place until they are shown: `Slider::new`, `DragValue::new`, `Checkbox::new`, `TextEdit::singleline` and `TextEdit::multiline`, `Window::open(&mut open)` and `Panel::show_collapsible(ui, &mut open, ..)`. The builder calls made in between are recorded and applied when the widget is shown, and a wrong argument fails at the call that passed it:

```rust
let slider = Slider::new(&mut form.level, 0..=100).show_value(false).text("Level");
if ui.add(slider).changed() {
    changed += 1;
}
```

A widget built in a helper or a closure over a place and added later (`ui.add(knob(&mut n))` with `fn knob(v: &mut i64) -> Slider`) writes that place too, and so does one built over a `&mut` loop element and added after the loop. When the list changed length in between, which rustc refuses to compile, the write is a diagnostic. What is not written back:

- `&mut` of a temporary (`&mut x.clone()`, `&mut 5`): the widget edits a value nobody reads, as in Rust.
- A place of the wrong kind is a diagnostic: `ui.checkbox(&mut count, ..)` over an integer says "`checkbox` edits `&mut bool`, but the place holds an integer".
- `Some(&mut x)` and the other `&mut` forms the engine refuses are diagnostics (see [egui limits](../README.md#egui-limits)).

A host function you register with `register_host_setup` receives a `&mut` argument the same way: `RtVal::as_place` on the argument (`Args::place(i)` in a backend's `node_call`) gives the `HotPlace`, `get` reads it and `set` writes it, also after the guest function that handed it out has returned. Code that reads the argument as data (`Args::hot`, `RtVal::as_hot`, `RtVal::into_hot`) gets its value and keeps working.

### Closures and captured variables

A closure without `move` shares the variables it changes with the function that made it, as in Rust. That is what makes the usual egui pattern work:

```rust
let mut changed = 0;
ui.horizontal(|ui| {
    ui.group(|ui| {
        if ui.add(Checkbox::new(&mut form.deep, "Deep")).changed() {
            changed += 1;
        }
    });
});
```

`changed` is the function's variable, two closures deep. The same holds for closures called directly, for closures run by `.for_each(..)`, `.retain(..)` and the other builtins, and for nested closures; a closure made in a loop gets that iteration's variables. The closure's value is the container's `.inner` (`ui.horizontal(|ui| ui.button("x").clicked()).inner`).

A `move` closure keeps copies of plain variables, as in Rust, and shares the `&mut` parameters and `&mut` bindings it captures, as the moved reference does in Rust (one that holds `&mut s.xs` shares that field and copies the rest). Changes a `move` closure makes to its copies last from call to call (`let mut next = move || { c += 1; c };` counts 1, 2, ..), and `next.clone()` counts on its own from there. A closure parameter given `&mut x` is the caller's place, with a type (`|v: &mut i64|`) or without (`|v|`), whether the closure is called by name or through a value (`(handlers[i])(&mut x)`). Without a type, that place cannot be destructured, bound to another name (`let w = v`) or kept in data: each is a diagnostic, and only in a call that passed a place.

A container's `|ui| ..` closure runs as part of the view's run: on its fuel, and on its call depth, so nested containers and helpers count against `EvalLimits::max_call_depth` (64 by default). An error inside the closure stops it; egui finishes the container it is in, and the run fails with the closure's own diagnostic, reported once.

### Keyed state with `hot_state`

State that belongs to the view alone (a counter, a collapsed flag) is kept by key:

```rust
#[hot_ui::hot_ui]
pub fn kept_counter(ui: &mut egui::Ui) -> i64 {
    let mut count: i64 = crate::hot_egui::hot_state(ui, "count", 0);
    if ui.button("Add one").clicked() {
        count += 1;
        crate::hot_egui::set_hot_state(ui, "count", count);
    }
    ui.label(format!("Kept: {count}"));
    count
}
```

- `hot_state(ui, key, init)` returns a copy of the value kept under `key`, or keeps and returns `init`. `set_hot_state(ui, key, value)` replaces it. The key is a string, an integer, a bool, a char, an `egui::Id` or a tuple of those, made into an id with `ui.make_persistent_id(key)`, so the same key under another `push_id` is another value.
- Compiled and interpreted runs share one store: a count made by the compiled view is there when the reloaded view reads it, and the other way round when the file goes back to compiled. With `vm` the store holds `HotVal`s that the compiled function reads and writes through `HotValue`; a stored value of another type than the one asked for reads as absent, and `init` replaces it. Without `vm`, the same two functions keep the `T` itself in egui's memory.
- Each `egui::Context` has its own values, as with egui's memory, and they are freed when the context's memory is dropped or cleared. A context used from two threads has a store on each (a `HotVal` cannot cross threads): on the second thread its values start from `init`, and the bridge prints a note to stderr the first time.
- `bind_egui!` emits the two functions in module `hot_egui` and re-exports them where it is called; [`examples/egui-demo`](../examples/egui-demo/src/views/buttons.rs) calls them by path.
- `ui.data_mut(..)` and `ctx.data_mut(..)` are not available to interpreted views. egui's `IdTypeMap` stores `Send + Sync` values, and an interpreted value is `Rc`-based; and a turbofish such as `get_temp::<i64>` does not reach the backend, so an interpreted call cannot name the Rust type to store either.

### What a failed frame looks like

A reloaded view that fails at run time has already drawn some of its widgets in this frame. The bridge implements `UiBackend::run_failed`: it asks egui to throw the pass away (`Context::request_discard`), and the registry runs the last version that ran cleanly, or the compiled function, in its place. The bridge also answers `false` to `UiBackend::retry_failed_version`, so the version that failed is skipped until a watched file is saved again (any file: the failure may come from code it calls in another one). From `examples/egui-demo/tests/reload.rs`:

- **egui grants the discard** (the usual case: `Options::max_passes` is 2 by default and nothing else used the second pass): the frame takes two passes, and what it shows is exactly the frame of the last good version alone. The failed version's widgets never reach the screen. The next pass also starts from egui's memory as it was before the view ran: scroll positions, sizes and positions of windows, panels and grids, open headers and popups, focus, text cursors and `hot_state` values are those from before the failed run.
- **The frames after it** skip the failed version: one pass each, the last good version, and no further discards. The diagnostic is printed once and stays in `hot_ui::all_diagnostics()` until a save fixes it; the next save that runs renders the new version and clears it. A save that does not fix it costs one more failed run, discarded the same way.
- **egui refuses the discard** (the frame has no pass left: something else already requested one, or `max_passes` is 1): that one frame shows both, the failed run's widgets followed by the last good version's. The next frame skips the failed version and is clean.

Restoring egui's memory does not cover running animations, text selected in labels, or commands the failed pass already sent (a copied text, an opened link). A widget the host draws after the view loses what the user did to it in that one frame, since the memory goes back to before it. `run_view` has no fallback and restores nothing.

The `&mut` state is never left half-written by the failed run (see above). A view without a `ui` asks for the discard on its own context, the one whose pass is running on this thread, when the bridge knows that context: it was given to `start_hot_ui_watcher`, or a view has used it before (its `ui`, or a `&egui::Context` handed to `Window::show`, `Area::show` or `Modal::show`). Other contexts are left alone; a context the bridge has not seen gets no discard.

What the bridge promises about arguments, with egui's debug assertions off (the profile block in the [README](../README.md#quickstart-egui)): nothing a view does through it panics, aborts or stalls the app, and it refuses only what would, or what would make egui lose a floating container for good. The README lists [the refusals](../README.md#supported-egui-surface); every other number, `f32::INFINITY` and negative sizes included, does what it does compiled. With the assertions on, an interpreted view that trips one panics where the compiled one would. Tests in `examples/egui-demo/tests` hold both sides: `contract.rs` shows that each refusal is needed, `accepts.rs` and `maxima.rs` that legitimate values draw what compiled egui draws, `sweep.rs` feeds every method and function of the bridge NaN, the infinities, -1, 0, `f32::MAX` and the integer extremes, and `egui_assertions.rs` runs with the assertions on.

A panic in compiled code a view calls (a host function you registered) unwinds the frame as it would without hot-ui. egui then refuses that context, whose root `Ui` stayed borrowed, compiled or not; the bridge holds nothing across the panic, so other contexts, their `hot_state` values, windows and the backend keep working on the same thread (`examples/egui-demo/tests/contexts.rs`).

### Numbers in places

An interpreted integer place is edited as an `i64` and stays an integer; a float place is edited as an `f64` and stays a float. The interpreter does not know the compiled field type, so a widget over a `u8` or `f32` field works at the wider type when interpreted:

- A `DragValue` over a `u8` without a range stops at 0 compiled; interpreted, it goes below 0, and the value then does not convert back to the `u8` field (the run fails and falls back). Give such widgets a range that fits the type.
- An `f32` slider rounds its value to `f32` compiled, and works on `f64` interpreted until the value is copied back into the `f32` field.

Where compiled and interpreted runs must agree bit for bit, as in the demo's parity tests, keep the state in `i64` and `f64`.

### Embedding the engine with egui

With `vm` and without `dev`, run modules given as source text on the egui backend yourself. `EguiBackend::current()` is this thread's backend with every `register_host_setup` applied (`EguiBackend::with_host(table)` makes one with a table of your own), and `run_view` calls a function with the `ui` as its first argument and returns its value as data:

```rust
let mut engine = hot_ui::HotEngine::new(hot_ui::EvalLimits::DEFAULT);
// `crate::hot_egui::hot_state(..)` in the views resolves among the engine's modules.
engine.upsert_module("hot_egui", hot_egui::HOT_EGUI_ENGINE_MODULE)?;
engine.upsert_module("views::form", include_str!("views/form.rs"))?;

let backend = EguiBackend::current();
let place = hot_ui::HotPlace::new(state.to_hot());
// In a frame:
backend.run_view_with(&engine, "views::form", "form", ui, vec![hot_ui::RtVal::MutRef(place.clone())])?;
// After a run that succeeded, the place holds the parameter's final value:
state = Form::from_hot(&place.get()).expect("a Form");
```

- `run_view(&engine, module, function, ui, args)` takes the other arguments as `HotVal`s; `run_view_with` takes `RtVal`s, so a `&mut` parameter can be a `HotPlace`. Both are `HotEngine::call` with `RtVal::Window` as the first argument and `Some(ui)` as the window.
- A standalone engine resolves `crate::hot_egui::..` among its own modules, so upsert `HOT_EGUI_ENGINE_MODULE` under the name `hot_egui`: it forwards `hot_state` and `set_hot_state` to the bridge. The `#[hot_ui]` registry needs no such module.
- `run_failed` and the last-known-good fallback belong to the `#[hot_ui]` registry: `HotEngine::call` and `run_view` return the error, and whatever the failed run drew stays in the frame unless the caller discards it (`ui.ctx().request_discard(..)`) and draws something else.

### Sandboxing egui views

An embedder that runs views it does not trust sets the engine's filters. `HotEngine::set_context_filter(|kind, name| ..)` is asked about every `ui.` method, on the view's `ui` and on the child `ui` of a closure (`kind` is `ContextKind::Window`, `name` the method); `HotEngine::set_outside_filter(|item| ..)` is asked about the bridge's functions, value methods, builder methods and `hot_state`. A refused call is a diagnostic at the call. A refused method is never offered as a "did you mean" hint, and the refusal names the receiver as written (`ui.label()`). What reaches outside the UI, and which filter refuses it (from `examples/egui-demo/tests/filters.rs`):

| Effect | Reached by | Refused by |
|---|---|---|
| open a URL when the user clicks | `ui.hyperlink`, `ui.hyperlink_to` | context filter: the method |
| open a URL when the user clicks | `Hyperlink::new`, `Hyperlink::from_label_and_url` | outside filter: `OutsideItem::Function` |
| ask for a repaint | `ctx.request_repaint()` | outside filter: `OutsideItem::ValueMethod` on `Context`; or refuse `ui.ctx` with the context filter |
| change the mouse cursor | `response.on_hover_cursor(..)` | outside filter: `ValueMethod` on `Response` |
| move keyboard focus, scroll | `response.request_focus()`, `.surrender_focus()`, `.scroll_to_me(..)` | outside filter: `ValueMethod` on `Response` |
| keep values in the context's memory | `hot_state`, `set_hot_state` | outside filter: `Function` |
| show windows and areas on the context | `Window::new`, `Area::new`, `Modal::new`, `Panel::*` | outside filter: `Function` |

The bridge binds no clipboard write, no viewport command, no `ctx.memory_mut` or `data_mut`, no `open_url` or `copy_text` and no style change on the context: guest code reaches the clipboard only as the user does, by copying from a selectable label or a text edit. Limits (`EvalLimits`) bound the work and memory of each run as for any view.

### What not to annotate in egui

Custom painting (`ui.painter()`, `Painter`, `Shape`) is not bound, and a painting call in a reloaded view says so: keep it in compiled functions that the app calls beside its views, or register one with `register_host_setup` and call it from the view. `ui.columns`, `Tooltip::for_widget` and anything else the [README](../README.md#supported-egui-surface) does not list is a diagnostic at its line.

## When a save does not parse

If you save half-typed code (`div().gap_2(`) or a misspelled method (`.gap_22()`):

- The window keeps the last frame that rendered, with no panic and no blank frame.
- stderr prints one line with `file:line:col` and, for typos, a suggestion (`Did you mean '.gap_2()'?`).
- `hot_ui::latest_diagnostic()` and `hot_ui::status()` return the same information, for an on-screen indicator like MERIDIAN's corner pill.

Fixing the code and saving again clears the error.

## When a save loops forever

An interpreted run is counted and bounded, so an endless `loop`, a runaway recursion or a billion-item `collect()` cannot freeze the window or exhaust memory. The limits live in `EvalLimits`:

| Limit | Default | Bounds |
|---|---|---|
| `max_render_ops` | 100,000 | operations in one render pass of a view (expressions, loop iterations, calls) |
| `max_callback_ops` | 250,000 | operations in one run of an interpreted callback, including the closures it calls |
| `max_call_depth` | 64 | nested calls of helpers, views and closures |
| `max_collection_len` | 16,384 | items in one list (`(a..b).collect()`, `vec![x; n]`, `push`, `extend`, `chain`, `flat_map`) |
| `max_string_bytes` | 262,144 | bytes in one string (`format!`, `repeat`, `push_str`, `+`, `join`) |
| `max_value_depth` | 128 | levels of a value nested in another (`Some(Some(..))`, lists in lists, a struct holding one, closures capturing closures); lists, tuples and options of closures or elements nest at most 16 |
| `max_heap_bytes` | 64 MiB | bytes of lists, strings, structs and closures one run allocates in all |
| `max_live_tasks` | 1,024 | spawned tasks of one engine alive at once (made and not yet ended) |
| `max_task_chain` | 10,000 | tasks spawned one from another without waiting for the host: a busy loop that spawns its successor stops there. A task that has suspended on a host future that was not ready (a timer, I/O) starts a new chain, so a loop paced by the host is never stopped; awaiting a ready future or an `async` block does not count as waiting |

Sizes are checked before anything is allocated, so `(0..1_000_000_000).collect()` fails at once. A `for i in 0..n` loop counts without building the range. No limit reads a clock: the same code trips at the same place every time.

Text made from a value (`format!` and its relatives, `dbg!`, `.to_string()`, `.join(..)`, `.collect::<String>()`, a keyed state's key) is written piece by piece and stops before it would pass `max_string_bytes`, however long the whole text would be: a list that holds 512 references to one list of 512 references to one 1 KiB string takes a few KiB of memory but would be 256 MiB of text, and is refused after at most the limit. Each value visited inside a list, tuple, struct or enum while writing it counts as one operation, and so does each part compared by `==`, `<` and the other comparisons, `.contains(..)` and the sorts. A long string costs one more operation per 64 bytes compared or searched, and a list edit that moves elements (`insert`, `remove`, `drain`) one per 16 elements moved. A diagnostic that shows a value (`called Result::unwrap() on Err(..)`) shows at most `max_string_bytes` of it, ending in `…` when cut. A bridge made by `bind_gpui!` shows a child that is a string or other data as text: all the text one run hands over that way counts against the run's `max_heap_bytes`, and the child that would pass it is refused with the string-limit diagnostic at the guest's call.

Dropping, copying and comparing a value walk it one level at a time, and the process has a fixed native stack, so a value is refused at the expression that would nest it deeper than `max_value_depth`, with the value-depth diagnostic at the guest's line: `x = Some(x)` in a loop stops after 128 iterations instead of building a chain that overflows the stack when it is dropped. Copying an option or an enum value copies what it holds, and taking items out of a list another value still holds copies them, so each part copied counts as one operation: reading a deep `Some(..)` chain or a list of closures in a loop runs out of fuel instead of copying for minutes.

To change them, set them on the registry, or with the watcher configuration that forwards to it:

```rust
hot_ui::start_watching(
    WatchConfig::for_crate(env!("CARGO_MANIFEST_DIR"))
        .limits(EvalLimits::DEFAULT.with_max_render_ops(400_000)),
);
// or: HotRegistry::global().set_limits(..)
```

Every render pass and callback that starts afterwards uses the new values. `EvalLimits` may gain limits in later versions, so it cannot be written as a struct literal: start from `EvalLimits::DEFAULT` and use the `with_*` methods or assign fields.

When a render trips a limit, the same thing happens as for any other run-time error:

- The window shows the last version of that view that rendered, or the compiled view if no interpreted version has rendered yet. (In egui, see [What a failed frame looks like](#what-a-failed-frame-looks-like) for what that frame shows.)
- stderr prints one line with `file:line:col`, the limit and its value (`limit exceeded: render fuel (100000 operations) exhausted; an endless loop?`), once per version of the view rather than once per frame.
- `hot_ui::latest_diagnostic()` and `hot_ui::all_diagnostics()` return it.

Saving a fixed version clears the diagnostic and renders the new version.

A callback that trips a limit records the diagnostic and stops; nothing else happens. What it finished before that point stays done: an `on_action.emit(..)` already sent, a `state.update(..)` that already returned, a host function already called. A `state.update(cx, |value, cx| ..)` whose closure trips writes nothing, so the state keeps its old value.

Unoptimized builds use much more native stack per interpreted call than optimized ones. The interpreter keeps each run within 1 MiB of stack and reports a deeper recursion as the call-depth limit (at the depth it reached) instead of overflowing, so in a debug build a recursion can stop before `max_call_depth`.

## How interpreted views run

With `dev`, each watched file is one module of a bytecode engine. A save upserts the file's module: the new source is parsed and lowered, and its functions are compiled to bytecode the first time they are called. When the new source does not parse, the previous version stays live and the error is reported as described above. Only the top-level items whose text changed are parsed again; an item whose text is the same but whose line moved is lowered again so its diagnostics point at the right line.

Integer overflow, `-i64::MIN`, division by zero and `as` casts behave as in a debug build of Rust: the first three are diagnostics, and a cast truncates to the target width. `max_heap_bytes` (default 64 MiB) bounds the bytes one run allocates.

The backend can apply element methods where the element stands instead of moving it through every call. The generated GPUI bridge does this for every builder method of `div`s and stateful `div`s (styles, children, ids, event handlers and accessibility methods), skipping any method that a node transition (such as the kit's `tooltip` or `context_menu`) intercepts. The calls happen in source order with the same arguments, so the element is the same as the one the method chain would build; only the copies are gone.

A run of two or more consecutive builder calls whose arguments are all literals (`.flex().gap_2().opacity(0.5)`, but not `.bg(theme.accent)` or `.w(px(40.))`) is a candidate for style fusion: the first time the run is reached, the backend says which of its calls are pure style methods, and the longest such prefix is applied in one backend call from then on. Anything that is not a literal ends the run, and a backend that declines runs the calls one by one, so fused and unfused views build the same element and report the same errors.

A `#[hot_ui]` function returns its declared type. When that type is the backend's element type (`AnyElement` with the GPUI bridge, `()` with the egui bridge), the run's value becomes an element through `UiBackend::into_element`, as before. Any other type the macro can name is converted from the run's value: with `HotValue::from_hot` for data (`bool`, `String`, your structs), by downcast for a host value (`egui::Response`), and either inside an `Option`. A value that does not convert fails the run with a diagnostic. A function returning `impl Trait`, or a type with a reference or lifetime in it, keeps the element-only dispatch.

Each `&mut T` value parameter (not the window, context, slots or callbacks) is handed to the run as a place holding a copy of its value. When the run succeeds, the place's final value is converted back with `HotValue::from_hot` and assigned to the caller's variable; when it does not convert, the run fails with a diagnostic that names the first part that differs. A parameter of an unsized type (`&mut [T]`, `&mut str`) is copied in only. When a run fails, nothing it left in the places is kept, and the fallback (the last version that ran cleanly, or the compiled function) starts from the values the call began with. This applies to GPUI views with `&mut` props as much as to egui state.

For backend writers: `UiBackend::node_call` and `UiBackend::fn_call` receive the arguments where the VM holds them, as `Args`, and the method or function as an integer id the backend assigned once per call site (`method_id`, `fn_id`); `style_op` and `apply_style_batch` are the two hooks of style fusion. Each has a default that falls back to the `Vec<RtVal>` methods (`node_method_in_place`, `call_fn`), so a backend written against those keeps working, and functions and methods registered in a `HostTable` are still called with a `Vec<RtVal>`, only when they are actually called.

More for backend writers:

- A `&mut place` argument reaches the backend and its host functions as `RtVal::MutRef(HotPlace)` where it used to be `RtVal::Data`. `HotPlace::get` reads the place and `HotPlace::set` writes it; the write lands in the guest's variable when the host call returns, and a handle the host keeps inside a value it returns (a widget built over the place) still writes through when a later host call writes it, also after the function that handed the place out has returned (a widget built in a helper and added by its caller). `RtVal::as_hot`, `RtVal::into_hot` and `Args::hot` read a place's value, so a backend that takes the argument as data keeps working; `RtVal::as_place` and `Args::place` give the place. `HotPlace::new(value)` makes a place of its own: pass it for a `&mut` parameter of a function run with `HotEngine::call` (or a closure run through `Ctx::call_closure`), and it holds the parameter's final value when the run ends without an error.
- `UiBackend::run_failed(diag, ctx)` is called once per failed run of a `#[hot_ui]` function (an error, a limit, or a value that does not convert), after the diagnostic is recorded and before the fallback runs; a fallback that fails too is a second call. The default does nothing. An immediate-mode backend uses it to throw away what the failed run drew (the egui bridge calls `Context::request_discard`).
- `UiBackend::retry_failed_version()` (default `true`): with `false`, a version that failed at run time is skipped by the next runs, which go straight to the last version that ran cleanly or to the compiled function, until any file is loaded or reloaded. The egui bridge answers `false`; the GPUI bridges keep the default and try the newest version on every render.
- `call_closure_in_run(backend, closure, args, window, cx)` (and `Ctx::call_closure_in_run`) runs an interpreted closure handed to a host call (a container's `|ui| ..` body) as part of the run that made the call: on its fuel, heap, call depth and native stack. A limit inside fails the whole run; when the closure fails, the host gets an `Err` (one line), and the run fails with the closure's own diagnostic, reported once. A closure kept from an earlier run and called this way inside a later run's host call draws on the later run's budget. Called outside a host call of a run, it is `invoke_event_closure`: a callback with a budget of its own, whose limit fails that call only.
- `UiBackend::window_type_name` and `cx_type_name` name the window and context types in diagnostics (the egui bridge: "on Ui"); `known_window_methods` and `known_cx_methods` limit the "did you mean" hint of a window or context method to those names.
- `OpaqueVal::with_debug` and `OpaqueVal::with_display` (`HotVal::opaque_debug`, `opaque_display`) wrap a host value that guest code prints with its own `Debug` and `Display`; an `OpaqueVal::new` value prints as `<type name>`.
- `HotVal::range(start, end, inclusive)` is the value of `a..b` and `a..=b`, integer or float, and `HotVal::as_range` reads one: a host that takes a range reads its bounds there.
- `register_backend_runner(make_backend)` registers the backend for every call shape it can run: `&mut Window` with `&mut Cx`, and `&mut Cx` alone; and when `Cx` is `()`, also `&mut Window` alone and neither (the last backend registered with a `()` context serves the functions that take neither).

### Values that outlive a reload

Keyed state and props built by compiled code can be older than the source that reads them.

- A value stored with `window.use_keyed_state` whose struct gained or lost fields is carried over field by field by name on its first read after the reload. New fields take their `Default` value, removed fields are dropped.
- A stored value that cannot follow its type (a field whose type changed) is reset to the initializer, with a diagnostic naming the key.
- Props come from compiled code, so a field added to a props struct in source does not exist in them yet. Reading it is a diagnostic that asks for a recompile, at the line and column of the read.
- A closure handed to an element before a reload keeps running the version it came from until the element is rebuilt.

## Embedding the engine

The `vm` feature, without `dev`, is the compiler and VM on their own: no file watcher, no threads, no clock and no file access, so it also builds for `wasm32-unknown-unknown`, `aarch64-apple-ios` and `aarch64-linux-android`. Add `wire` to move values of declared types in and out (see below). A `HotEngine` holds named modules given as source text and runs their functions on any `UiBackend`:

```rust
use hot_ui::{CompileConfig, EvalLimits, HotEngine};

let mut engine = HotEngine::with_config(EvalLimits::DEFAULT, CompileConfig::sandboxed());
engine.upsert_module("theme", "pub const GAP: i64 = 4;")?;
engine.upsert_module("cards", r#"
    use theme::GAP;

    #[derive(Clone, Default)]
    pub struct Card { pub title: String, pub done: bool }

    impl Card {
        pub fn label(&self) -> String {
            if self.done { format!("{} (done)", self.title) } else { self.title.clone() }
        }
    }

    pub fn view(cards: Vec<Card>) -> impl IntoElement {
        v_flex().gap(px(GAP as f32)).children(cards.iter().map(|c| div().child(c.label())))
    }
"#)?;
let element = engine.render(&backend, "cards", "view", args, None, Some(window), cx)?;
```

- A module declares free functions, `const`s, structs and enums (`#[derive(Default)]` and `#[default]` give `Type::default()` and `..Default::default()`), type aliases, inherent `impl` blocks and trait `impl` blocks, whose methods are called like inherent ones. Modules call each other by path (`theme::accent()`) or through `use` (see [Modules and paths](#modules-and-paths)).
- `upsert_module` replaces a module as a whole. When the new source does not parse, or breaks the sandbox, the previous version stays live and every error comes back as a `CompileDiag` (module, line, column, message, hint). A function the engine cannot run fails only when it is called; `compile_all` reports all of them at once, and every `use` that does not resolve. `remove_module` takes a module out.
- A changed struct or enum gets a new type id (`TypeRegistry`, through `with_types`); the old one records what superseded it, and `migrate_value` carries an old value over field by field by name. Field reads of declared structs go straight to the field's slot when the value has the shape the code was compiled for, and by name otherwise, so a value built before a change never reads the wrong field.
- `call` runs a function and returns its value, `render` also turns it into the backend's element. Both borrow the engine immutably. A closure handed to the backend (an event handler) keeps the version of the module it was made in and runs later through `Ctx::call_closure`; `take_callback_errors` returns the errors of closures that failed.
- `EvalLimits` bound every run as for `#[hot_ui]` functions, plus `max_heap_bytes`. Change them with `set_limits`.
- `CompileConfig::sandboxed()` rejects `unsafe`, `extern` blocks and functions, raw pointers, `env!`, `option_env!`, `include!`, `include_str!`, `include_bytes!`, and paths into `std::fs`, `std::process`, `std::net`, `std::env`, `std::io`, `std::os`, `std::thread` and `std::time` (except `std::time::Duration`), each with its location. What a module can reach is what the backend and its `HostTable` register.
- Context methods: by default guest code calls every method of `window` and `cx` that the engine or the backend answers (the GPUI bridge answers `cx.background_executor()` and its `.timer(..)`, `cx.spawn(..)`, `window.spawn(..)`, `cx.stop_propagation()`, and what is registered as `__cx::name` / `__window::name`). `engine.set_context_filter(|kind, method| ..)` decides which: a method it refuses (`ContextKind::App` for `cx`, `ContextKind::Window` for `window`) is a diagnostic at the call. A sandboxed engine that should not start host timers or tasks refuses `background_executor` and `spawn`.
- Outside items: by default guest code reaches everything the backend and its `HostTable` answer: with the GPUI bridge every style and element method (`.p_2()`, `.hover(..)`, `.on_mouse_down(..)`, `.on_key_down(..)`, `.role(..)`), `px`, `rems`, `Duration::from_secs`, `SharedString::from`, `ElementId::*`, `FontWeight::BOLD`, `Role::*`, value methods such as `color.opacity(..)`, and with `bind_gpui_kit!` every widget constructor and wrapper method (`Button::new`, `.tooltip(..)`, `.context_menu(..)`, `.test_support()`). `engine.set_outside_filter(|item| ..)` decides which, by `OutsideItem`: `Function { path, host_table }`, `Value { path, host_table }`, `ElementMethod(name)`, `HostMethod { type_name, method }`, `ValueMethod { type_name, method }`, `Field { type_name, field }` and `BinOp { op, lhs, rhs }`. A host table item is named by the path it was registered at, whatever spelling the guest wrote; a backend item by the path the backend is asked for. A refused item is absent: guest code gets the diagnostic of an item that does not exist ("unknown function `px`", "unknown method `.hover()` on Stateful<Div>"), hints and near misses offer only allowed items, the backend is never asked for it, and a style method it refuses is never folded into a batch. Names the engine's modules declare are resolved first and never asked about, and the engine's own builtins (`Some`, `format!`, `.len()`, `.when(..)`) are not outside items. The filter applies from the next call to every run of the engine's code: views, event handlers and other closures handed to the backend, and spawned tasks, including those made before it was set. Call sites remember its answers until it is set again, so it must answer the same way each time, be cheap, and not call back into the engine. A backend whose "unknown method" messages name the element's type implements `UiBackend::node_type_name`, so a refused method's message names it too (the GPUI bridges do). The filter belongs to `HotEngine`; the `#[hot_ui]` registry's dev loop has none.
- A closed profile needs all three: `CompileConfig::sandboxed()` keeps a module from naming the files, processes, network, environment and clock of the host process, and from `unsafe`; `set_context_filter` limits the methods of `window` and `cx`; `set_outside_filter` limits everything else the backend and its host table answer. Values guest code builds itself (strings, numbers, enum variants such as `Role::Button` read as a plain variant when the backend's own `Role::Button` is refused) can still be passed to the items that are allowed, and what they mean there is the backend's business.
- Guest output: `println!`, `eprintln!`, `print!`, `eprint!` and `dbg!` write to the process's stdout and stderr in an engine that is not sandboxed (and in `#[hot_ui]` views). A sandboxed engine has no output: those macros are refused at their place, unless the engine has a sink, `engine.set_output(|stream, text| ..)`, set before the modules that print are upserted; the sink then gets each call's text (`OutputStream::Stdout` or `Stderr`). `panic!`, `unreachable!`, `todo!` and `unimplemented!` stop the run with a diagnostic at their place; the `assert!` family is not run and is a diagnostic at its place too. Nothing a module does panics or exits the host.
- `disassemble(module, function)` prints the bytecode of a function, one instruction per line with its source line and column.
- `upsert_module` keeps the parsed and lowered form of each top-level item, so re-upserting after a one-function edit parses and lowers only that function (and items whose line moved).

### Modules and paths

Module names map onto a crate's module tree. The root module is named `crate`; any other module is named by its path below the root, segments joined by `::`, as Rust writes it:

| Rust file | Engine module | Its parent |
| --- | --- | --- |
| `src/lib.rs` (or `main.rs`) | `crate` | none |
| `src/models.rs` | `models` | `crate` |
| `src/models/order.rs` | `models::order` | `models` |

```rust
engine.upsert_module("crate", "pub const VERSION: i64 = 2;")?;
engine.upsert_module("models", r#"
    pub const BASE: i64 = 100;
    pub fn base() -> i64 { order::line_total(1) + super::VERSION }
"#)?;
engine.upsert_module("models::order", r#"
    use super::BASE;
    use crate::VERSION as V;
    pub fn line_total(n: i64) -> i64 { n * BASE + V }
"#)?;
```

You do not need a `crate` module: the top-level modules are the root's children whether or not it exists. Paths resolve as in Rust:

- `crate::a::b` starts at the root, `self::b` at the module itself, `super::b` at its parent (`super::super::b` at the grandparent). A `super` above the root is an error.
- Any other path starts with a name in scope in the module: an item it declares, a child module, a name a `use` brings in, or a name a glob brings in. Failing those, the first segment may name a top-level module, as an external crate's name does (`theme::GAP` from `cards`).
- `use` takes every form: `use a::b;`, `use a::b as c;`, groups (`use a::{b, c::{self, d}};`), `pub use` re-exports, globs of a module (`use crate::prelude::*;`) and of an enum's variants (`use Status::*;`), and `use ::a::b;`. A `use` written inside a function body applies to the whole module; it may not shadow an item the module declares. Visibility (`pub`) is not checked.
- What a path can reach: functions, consts, structs, enums and their variants, aliases, and associated items (`Order::new()`, `Order::LIMIT`, `Status::Ready(1)`, `O::default()` for `use models::Order as O;`). Struct literals (`O { id: 1, ..Default::default() }`) and patterns (`State::Ready(n) =>`, `O { id, .. } =>`) resolve the same way, and a method call on a value runs the method declared with the value's type, in the module that declares it.
- Types resolve the same way for `TypeRegistry::lookup` (which also takes a path, `"models::Order"`) and `alias`, for `Default` values and migration, and for the wire codec's `WireType::Hint`. An alias's target is resolved in the module that declares the alias.
- A path whose first segment names nothing in the engine (`std::mem::take`, a host function) is left to the backend and its `HostTable` (see [Host items](#host-items)).
- A name a module brings in from outside the engine with a `use` (`pub use kit::Button;` in `ui`, where `kit` is a host crate) is a name of that module, as a re-exported engine item is. Whoever reaches it through the module, by `use ui::Button;`, `use ui::Button as B;`, `use ui::*;`, a chain of modules re-exporting it, or a full path (`ui::Button::new()`, or `ui::theme::accent()` after `pub use kit::theme;`), reaches `kit::Button` (`kit::theme::accent`): that external path, followed by the rest of the path, is what the host is asked for. This holds for functions, consts and types alike, and for type hints (`b: Button`). Visibility is not checked here either: a private `use kit::Button;` is reachable as `ui::Button` too. Two globs that bring one name in from two different external paths make it ambiguous where it is used. When a module has a glob of a path outside the engine (`pub use kit::*;`) and a name reached through the module is found nowhere else in it (not declared, not imported by name, not brought in by an engine glob), it stands for `kit::<name>`, since the engine cannot know what the external glob holds; with two or more such globs it is a diagnostic naming them (import it by its path instead). A module's own names (`Button::new()` written in `ui`) never take this guess.

Links follow the modules as they are now. A module may be upserted before the modules it imports from: a path into a module that is not loaded yet fails when it runs, with a diagnostic whose hint names the missing module, and works as soon as that module is upserted, without upserting the importing module again. Modules may import from each other (`a` uses `b`, `b` uses `a`). Replacing a module re-links every module that imports from it: the next call, struct literal or pattern resolves against the new version, and a removed item is a diagnostic again until it comes back. An import cycle (`pub use b::x;` in `a`, `pub use a::x;` in `b`) is an error that names the cycle.

A path that goes into the engine and does not resolve (`crate::nowhere::f()`, a module without that item, a `super` above the root, an ambiguous glob) is a diagnostic at its `file:line:col` that names the path and why; `compile_all` reports each `use` that does not resolve at the `use`, once. A `use` that does not resolve affects nothing else: the module's other imports, and the names they bring in, resolve as they would without it. A glob into the engine that does not resolve (`use lib::prelude::*;` when `lib` has no `prelude`) brings nothing in; a name found nowhere else is then a diagnostic of its own whose note names that glob and why it fails. A glob of a module that is not loaded (`use missing::*;`) is not reported: it may name a host module, or one not upserted yet, and it brings the module's names in once the module arrives. Until then a name found nowhere else is a diagnostic whose note says it may come from that glob. What is not supported:

- Inline `mod name { .. }` blocks: their items belong to the enclosing module (as in earlier versions), so a path through one (`inner::f()`) is a diagnostic that says so. Upsert `M::inner` as its own module instead. Inside an inline module, `self` and `super` are those of the enclosing module.
- A `use` inside a function that shadows an item of the module: `compile_all` reports it at the `use`.

### Host items

The engine's names come first. A call, a const or an associated function (`X::new()`) is looked up in this order, and the first that answers wins:

1. a local variable holding a closure (calls only);
2. what the module names: an item it declares, what its `use` imports bring in, the module tree (see [Modules and paths](#modules-and-paths));
3. the `HostTable` function or const registered at exactly that path, or, for a path of three or more segments, at its last two (`app::theme::accent` finds `theme::accent`);
4. only when the path names nothing in the engine: a host item whose registered path agrees with the path. The path is first read through the module's `use` items, the re-exports of the modules it goes through, and type aliases (`use kit::Button as B; B::new()` asks for `kit::Button::new`; with `pub use kit::Button;` in `ui`, `ui::Button::new()` and `use ui::Button; Button::new()` ask for `kit::Button::new`; `type O = scene::Orbit; O::new()` asks for `scene::Orbit::new`). A path of two or more segments is never answered under another qualifier: it finds the item registered at that path, at a longer path that ends with it (`Button::new` finds `kit::button::Button::new`; `theme::accent` finds `app::theme::accent`), or at a shorter path it ends with, the longest first (`app::theme::accent` finds `theme::accent`; `gpui::rgb` finds an item registered as `rgb` alone, since a one-segment registration is meant to answer any qualifier). Written `A::f`, an item registered as `B::f` never answers, whether `A` names a type or a module: `Vault::default()` does not reach `Camera::default`, and its diagnostic ("unknown function `Vault::default`; the host has `Camera::default`") names what the host does have. When several longer registered paths end with the path (`a::Button::new` and `b::Button::new` for `Button::new()`), the call is a diagnostic naming them. A one-segment name (`accent()`) finds the item registered under that name, or else the first one registered whose path ends with it (`theme::accent`), unless the name was imported from a module that is not loaded;
5. the backend's own paths (`UiBackend::path_value`, the core constructors).

An item registered with `HostTable::register_fn_exact` or `register_const_exact` answers only its exact path (after `use` and aliases are followed): never a shorter, longer or other spelling, nor a one-segment alias, and diagnostics do not offer it as a near miss. Use it for anything guest code must reach only by its full name, such as the constructor of a capability type.

So guest code is never redirected to a host function by how a name is spelled: `use orders::make; make()` runs `orders::make` even when the host registered `Other::make`, and a path into an engine module that lacks the item (`orders::nothing()`) is a diagnostic, not an alias. A name imported from a module that is not loaded yet is not answered by an alias either: it fails, naming the import, until the module arrives (a host item registered at exactly the imported path still answers). A function the engine cannot run is answered by a host function registered at its exact path, so a compiled helper can stand in for it.

### Integers and floats

Interpreted integers hold every value from `i64::MIN` to `u64::MAX`, so every `i8` to `i64`, `isize`, `u8` to `u64` and `usize` value is exact. A literal is checked against its suffix (`256u8` is an error) and, unsuffixed, against that range, at its place; hex, octal, binary and `_` separators are read as Rust reads them. Arithmetic on two values that fit in `i64` is checked as `i64`; a value above `i64::MAX` is unsigned, so arithmetic with one is checked as `u64` (a negative operand there overflows). Comparisons, `as` casts, formatting, the integer methods, const folding and the wire codec all use the same value. `i128` and `u128` values must lie in that range: a larger literal, `u128::MAX` or `i128::MIN`, or a negative value cast to `u128`, is a diagnostic. Values carry no integer type, so an operation on two values that both fit in `i64` follows `i64` even when the code means `u64`: `u64::MAX / 2 + 1` overflows, and `1u64 << 63` is `i64::MIN`. On the host side, `HotVal::from_u64`, `from_i128`, `as_u64` and `as_i128` read and build these values (`HotVal::Int` holds those that fit in `i64`).

Because values carry no type, these run and differ from compiled Rust without a diagnostic:

- **Widths narrower than 64 bits.** `255u8 + 1` is 256 and `0u32 - 1` is -1, where Rust panics in a debug build; `200u8 << 1` is 400 and `255u8.wrapping_add(1)` is 256, where Rust wraps. An `as u8` cast does truncate. One case is caught: a subtraction from a length (`v.len() - 1`, also through a local set from a length) that goes below zero is a diagnostic.
- **`checked_sub` and `saturating_sub` on two non-negative numbers** subtract as unsigned (`None` or 0 below zero), so that `len.checked_sub(1)` works, unless the source shows a signed type at the call: a suffix or cast on the receiver or the argument (`3i64`, `x as i64`), or a variable or parameter declared with one (`let n: i64`, `|n: i64|`). A field or a list element shows none: `self.n.checked_sub(7)` with `n` at 3 is `None` for an `i64` field. Write `(self.n as i64).checked_sub(7)`.
- **`f32`.** `x as f32` keeps the `f64` value (`0.1f64 as f32 as f64` is 0.1), and an `f32` constant is the `f64` of its shortest decimal form, so `f32::EPSILON as f64` differs from rustc in the low digits.

`pow` and the other operators that leave the 64-bit range are an overflow diagnostic, for `u128` too.

### A GPUI app embedding the engine

`bind_gpui!` and `bind_gpui_kit!` only need `vm`, so a release build can embed the engine without the watcher or the `#[hot_ui]` dispatch of `dev`:

```toml
[features]
scripting = ["hot-ui/vm"]       # the engine and the GPUI bridge
hot-ui = ["scripting", "hot-ui/dev"]  # plus the watcher and #[hot_ui] dispatch
```

Under `vm` alone, `#[hot_ui]` functions stay compiled. The bridge's `GpuiBackend::current()` is the backend to pass to `HotEngine::render`; register your host functions and widgets first, as for `dev`. Inside `Render::render`, pass the window and context as `RtVal::Window` and `RtVal::Cx` arguments. MERIDIAN's `tests/embedded_engine.rs` renders a module this way, clicks it, and upserts an edited version.

### How the engine is checked against rustc

`crates/hot-ui/tests/differential.rs` runs 17,881 small programs on the engine and compares each result with what rustc gave, committed in `tests/differential/corpus.txt`. They combine borrows, binders, closures, loops and exits, values passed by value, random nested programs and hand-written ones. At the last count 17,605 gave the same result, 146 were diagnostics on valid Rust, 130 were cases of the typeless numbers described above (listed in `documented.txt`), and none was wrong otherwise. A wrong result that is not listed, or a panic of the host, fails the test. It runs with `cargo test -p hot-ui --all-features`, and:

- `DIFF_REPORT=<file>` writes the verdict of every program;
- `DIFF_PROBE=<file> cargo test -p hot-ui --all-features --test differential -- --ignored --nocapture probe` runs your own `pub fn case_<name>() -> String` functions through rustc and the engine and prints both;
- `DIFF_FUZZ=<seed>:<count> cargo test -p hot-ui --all-features --test differential -- --ignored fuzz` tries new random programs;
- `cargo test -p hot-ui --all-features --test differential -- --ignored regenerate_corpus` rebuilds the corpus after a change to its generator. This one, the probe and the fuzzer need `rustc` on the `PATH`.

### Limits of the engine

- Only the subset of Rust listed in the README runs. A function that uses anything else fails when it is called, with a diagnostic at the unsupported code; `compile_all` reports every such function at once.
- An engine and its modules live on one thread (`HotEngine` is neither `Send` nor `Sync`).
- Every run is bounded by `EvalLimits`; nothing reads a clock, so a run that trips a limit trips at the same place every time.
- A function has at most 32,768 local variables.

## The wire codec (`wire` feature)

With `wire`, values of structs and enums declared in interpreted code convert to and from [postcard](https://docs.rs/postcard) bytes and JSON. The output is exactly what a compiled `#[derive(Serialize, Deserialize)]` type of the same declaration produces, so a compiled server and a module running on the VM can exchange values without either side knowing the other is interpreted:

```rust
use hot_ui::wire::{decode_postcard, encode_json, WireLimits};

engine.upsert_module("orders", r#"
    #[derive(Serialize, Deserialize)]
    #[serde(rename_all = "camelCase")]
    pub struct Line { pub sku: String, pub unit_price: u32, pub qty: u16 }
"#)?;
engine.with_types(|reg| {
    let id = reg.lookup("orders", "Line").unwrap();
    let line = decode_postcard(reg, id, &bytes, &WireLimits::default())?;
    let json = encode_json(reg, id, &line)?; // {"sku":"abc","unitPrice":120,"qty":3}
    Ok::<_, hot_ui::WireError>(())
})?;
```

- Each field is encoded as its declared type says: `u8` is one byte, `u16` a varint, `i32` a zig-zag varint, `f32` four little-endian bytes, a variant its index. Maps are lists of `(key, value)` tuples on the interpreted side, `Box`, `Rc` and `Arc` are the value itself, and `Result` is `Ok(..)` / `Err(..)`. Integers are decoded to their value (a `u64` above `i64::MAX` included, see [Integers and floats](#integers-and-floats)); a `u128` or `i128` outside `i64::MIN..=u64::MAX` is an error, and so is a value that does not fit the field it is encoded into (a negative value in a `u64`), never a wrapped value.
- `WireType` names the type to encode: a declared struct or enum (`TypeId`), or any type as written (`Vec<Line>`, `Option<u8>`) resolved in a module, as the module resolves names: types it declares, types it imports with `use`, and paths (`models::Line`).
- Decoding treats its input as untrusted. Every failure is a `WireError` with the path inside the value (`Order.lines[2].qty`), never a panic. `WireLimits` bounds the input size (16 MiB), the nesting depth (64), each collection's length (65,536, checked against the length prefix before anything is allocated) and the values built in all (1,048,576).
- `#[serde(..)]` attributes are honoured where the codec reproduces them exactly:
  - on a container: `rename`, `rename_all`, `rename_all_fields`, `deny_unknown_fields`, `default` (with `#[derive(Default)]`) and `transparent`;
  - on a field: `rename`, `alias`, `default`, `skip`, `skip_serializing` and `skip_deserializing`;
  - on a variant: `rename`, `alias` and `rename_all`;
  - `bound`, `borrow`, `crate` and `expecting` do not change the encoding and are ignored.
- Other `serde` attributes make the type refuse to encode or decode, and `wire::declaration_diagnostics(reg, module)` lists each one with its `file:line:col`. These are `tag`, `content`, `untagged`, `flatten`, `with`, `serialize_with`, `deserialize_with`, `skip_serializing_if`, `default = "path"`, `from`, `try_from`, `into`, `remote`, and `skip` or `other` on a variant. Declaring such a type never fails the upsert.
- Changing a type's serde attributes is a new version of the type, like changing its fields.
- The codec is pure computation, like `vm`, and builds for `wasm32-unknown-unknown`.

## Live theme files

`WatchConfig::watch_extra_file` (or `hot_ui::watch_extra_file`) watches a non-Rust file, such as a JSON theme, next to your sources. Your wake handler receives the change event; parse the file on the GPUI main thread, apply it, and refresh the windows. Leave the old theme in place when the new file does not parse.

## What not to annotate

Use `#[hot_ui]` on declarative containers: panels, cards, headers, sidebars, modals, screens. Leave imperative `Element::paint` code, canvas painters and text layout compiled, and pass those surfaces in through slots. In egui, leave custom painting (`ui.painter()`, `Painter`, `Shape`) in compiled functions (see [What not to annotate in egui](#what-not-to-annotate-in-egui)).
