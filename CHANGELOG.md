# Changelog

## Unreleased

hot-ui drives egui as well as GPUI: `bind_egui!(egui)` generates an egui backend in your crate, and `#[hot_ui]` works on immediate-mode views (`fn view(ui: &mut egui::Ui, state: &mut State) -> R`). Breaking for code that matches `RtVal` exhaustively or destructures `ExprKind::Closure` (see Breaking), and it changes what non-`move` closures capture (see Behaviour changes).

### Added

- `bind_egui!(egui)`: until now hot-ui could only drive GPUI. The macro generates a module `hot_egui` in your crate, against the `egui` crate you name, and re-exports its public items where it is called. With `vm`: `EguiBackend`, a `UiBackend` whose `Window` is `egui::Ui`, whose `Cx` is `()` and whose `Element` is `()` (a view draws as it runs); `EguiBackend::current()` (this thread's backend) and `EguiBackend::with_host(table)`; `EguiBackend::run_view(&engine, module, function, ui, args)` and `run_view_with` (arguments as `RtVal`s, so a `&mut` parameter can be a `HotPlace`); `register_host_setup`; `HOT_EGUI_ENGINE_MODULE`, the source of an engine module `hot_egui` a standalone `HotEngine` upserts so that `crate::hot_egui::hot_state(..)` resolves. With `dev`: `install_hot_ui_backend()`, which registers the backend for `#[hot_ui]` dispatch, and `start_hot_ui_watcher(ctx, config)`, which also starts the watcher and calls `Context::request_repaint` after each reload. In every build: `hot_state(ui, key, init)` and `set_hot_state(ui, key, value)`, state kept by key in one store that compiled and interpreted runs share, so a value survives a reload in both directions (without `vm` they keep the value in egui's memory, and `install_hot_ui_backend` does nothing). The bridge answers the egui names listed in the README under "Supported egui surface": text, buttons, layout closures, widgets that write through `&mut` (`checkbox`, `radio_value`, `selectable_value`, text edits, `Slider`, `DragValue`, color and angle editors, `ComboBox`), `Frame`, `ScrollArea`, `CollapsingHeader`, `Grid`, `Window`, `Panel`, `CentralPanel`, `Area`, `Modal`, `MenuBar`, `Popup`, responses and value types. It is written against egui 0.38.1.
- `#[hot_ui]` functions return their declared type. Before, an interpreted run could only produce the backend's element type, and a function returning anything else always ran its compiled body. Now a function returning `()`, a `HotValue` type, a host value (by downcast, such as `egui::Response`) or an `Option` of a host value runs interpreted after a reload, and its value is converted to that type. A function returning `impl Trait`, or a type with a reference or lifetime in it, dispatches as before.
- `#[hot_ui]` copies `&mut T` value parameters back. Before, the run got a copy of each `&mut` parameter and what it changed was lost. Now each is passed as a place, and after a run that succeeds its final value is converted back with `HotValue::from_hot` and assigned to the caller's variable. A value that does not convert back fails the run with a diagnostic naming the parameter; a failed run keeps nothing it left there, and the fallback starts from the values the call began with. A parameter whose type is not `HotValue`, or has a reference or lifetime in it, is passed in as a value as before.
- `#[hot_ui]` accepts a `&mut Ui` (a type named `Ui`) as the window parameter, without a context parameter, and functions that take neither a window nor a context: they run on a backend whose `Cx` is `()`. `ParamKind::classify("Ui", true)` is `ParamKind::Window`. `register_backend_runner` registers the backend for these call shapes when its `Cx` is `()` (the last such backend registered serves the functions that take neither), and `register_pure_runner` for the last one.
- `HotPlace`, `RtVal::MutRef(HotPlace)`, `RtVal::as_place` and `Args::place`: a `&mut place` argument of guest code reaches a host function, widget or method as the place itself. `HotPlace::get` reads it, `HotPlace::set` writes it, and the write lands in the guest's variable, field or list element when the host call returns; a handle the host keeps in a value it returns (`Slider::new(&mut v)`) still writes through when a later host call of the same function writes it. `HotPlace::new(value)` makes a place of its own to pass for a `&mut` parameter of a function run with `HotEngine::call` (or a closure run through `Ctx::call_closure`): it holds the parameter's final value when the run ends without an error.
- `UiBackend::run_failed(diag, ctx)` (default: nothing): called once per failed run of a `#[hot_ui]` function, after the diagnostic is recorded and before the fallback runs, so an immediate-mode backend can throw away what the failed run drew. The egui bridge asks egui to discard the pass (`Context::request_discard`).
- `UiBackend::retry_failed_version()` (default `true`): with `false`, a version of a `#[hot_ui]` function that failed at run time is skipped until its file is reloaded, and the runs after it go straight to the last version that ran cleanly, or to the compiled function. The egui bridge answers `false`, so the pass egui reruns after a discard, and the frames after it, show the last good version.
- `.for_each(|x| ..)` on lists and iterators.
- `dispatch::RunnerAny` and `dispatch::RetConv`, the runner and conversion types behind the new return types, and `HotArg::AnySlots` and `HotArg::Out`, the arguments the `#[hot_ui]` wrapper builds for them.
- IR: `ExprKind::RefMut` for `&mut expr` (lowered as `ExprKind::Ref` before), and the field `moves` of `ExprKind::Closure` (`true` for a `move` closure).
- `examples/egui-demo`: egui views compiled as Rust and run on the engine from the same files, with headless tests comparing what egui paints both ways and the state each leaves, reload tests through the `#[hot_ui]` registry, and an `eframe` app behind the `app` feature. It needs Rust 1.95, as egui 0.38 does, and has its own workspace and lockfile.

### Fixed

- A closure without `move` shares the variables it changes with the function that made it, as in Rust. Before, every closure copied the variables it captured, so `let mut n = 0; let mut bump = || n += 1; bump();` left `n` at 0, and a change made in `ui.horizontal(|ui| ..)`, in a closure run by `.retain(..)` or in a nested closure was lost without a diagnostic. Now the change is the function's, in both directions (a change the function makes after the closure was made is seen inside it), closures made in a loop each get that iteration's variables, and a `&mut` parameter changed by a closure is written back when the function returns. A `move` closure keeps copies.
- A `&mut` argument to a host function or method (`bump(&mut state.count)` with `bump` registered in a `HostTable`, a bridge's widget) gave the host a copy of the value, so nothing it did reached the guest's variable. Now the host receives the place, and its writes land there.

### Behaviour changes

- Non-`move` closures share what they change with their function (see Fixed). A GPUI view that relied on a closure working on its own copy (a closure that changes a captured variable that the function reads afterwards) now sees the closure's changes; to keep a copy, write `move`.
- A `&mut place` argument reaches the backend and host functions as `RtVal::MutRef` where it used to be `RtVal::Data`. `RtVal::as_hot`, `RtVal::into_hot`, `Args::hot` and the other accessors that read data read the place's value, so a host function that reads its arguments through them is unchanged; one that matches `RtVal::Data(..)` directly no longer matches such an argument.
- A `#[hot_ui]` function returning a type other than the backend's element type (`-> bool`, `-> String`, `-> Option<T>`) runs interpreted after a reload, where it always ran compiled. A run whose value does not convert to the return type fails with a diagnostic, and the fallback runs.
- A `#[hot_ui]` function with a `&mut T` parameter of a `HotValue` type gets the interpreted run's final value written back to the caller's variable, where the change was lost before. A run that leaves a value that does not convert back fails, where it used to succeed.
- After a failed run, the backend's `run_failed` is called before the fallback runs (a no-op for backends that do not implement it, including the GPUI bridges).
- A `#[hot_ui]` function that takes `&mut Window` without a context parameter is still a compile error, with a new message; a `&mut Ui` may come without one when the function's return type can be named.

### Breaking

- `RtVal` has a new variant, `MutRef(HotPlace)`. `RtVal` is not `#[non_exhaustive]`, so a `match` on it without a `_` arm no longer compiles; add an arm for `MutRef` (its value is `place.get()`) or a `_` arm.
- `ExprKind::Closure` has a new field, `moves`: a pattern that names its fields without `..` no longer compiles. `&mut expr` lowers to the new `ExprKind::RefMut` instead of `ExprKind::Ref`, so code that walks the IR and handles `Ref` must handle `RefMut` too (`ExprKind` was already `#[non_exhaustive]`, so a `match` on it compiles).
- `HotArg` has two new variants, `AnySlots` and `Out`: a `match` on it without a `_` arm no longer compiles.

## 0.2.5 (2026-12-20)

### Fixed

- Turning a value into text can no longer allocate past `EvalLimits::max_string_bytes`. A value with shared references is small in memory and can be huge as text (a list of 512 references to one list of 512 references to one 1 KiB string is a few KiB and 256 MiB of text; one level more is 8 TiB), and `format!`, `.join(..)` and the other routes built the whole text before checking the limit, so a guest could make the process abort on the allocation. Now every route writes into one bounded text that refuses the piece that would pass the limit before copying it, and fails with the string-limit diagnostic at the guest's call: `format!`, `print!`, `println!`, `eprint!`, `eprintln!`, `panic!`, `unreachable!` and `todo!` messages, `dbg!`, `.to_string()`, `.join(..)`, `.collect::<String>()`, a keyed state's key that is not a string, and the text a bridge made by `bind_gpui!` shows for a child that is data. `.to_uppercase()` and `.to_lowercase()`, which can grow a string, are checked before they build it.
- A diagnostic that shows a value (`.unwrap()` and `.expect(..)` of an `Err`, a `HotCallback` action that does not convert, a kept field that no longer fits its type after a reload) shows at most `max_string_bytes` of it, ending in `…` when cut; before, it built the value's whole text.
- Writing a value as text visits its parts without recursing on the native stack: `{:?}` of a value nested thousands deep (a `Some(Some(..))` chain, lists in lists) no longer overflows the stack. `HotVal`'s `Debug` (without `#`) and `HotVal::display` write the same way.
- A precision past 65,535 (`{:.100000}`) no longer panics inside Rust's formatter: it is written as Rust writes a precision (the exact digits, then zeros), within the string limit.
- Comparing values is counted and walks without recursing on the native stack. `==`, `!=`, `<`, `<=`, `>`, `>=` of lists, tuples, options, structs and enums, `.contains(..)` and `.sort_by_key(..)` visited every part of both values without counting them, so two values that share their parts (a few hundred KiB that are four million strings, or eight billion one level up) took seconds or minutes in one comparison; now each part visited is one operation of the run, and the comparison stops at the run's fuel with its diagnostic at the guest's call. A value nested thousands deep compares without overflowing the stack, in the engine and through `HotVal`'s `PartialEq` and `PartialOrd`. A comparison with a constant in a `match` pattern is counted the same way.
- A bare `None` in a pattern (`match x { None => .., Some(v) => .. }`, `if let None = x`, `matches!(x, None)`) is `Option::None`. It compiled as a new binding named `None`, which matched anything, so the arm after it never ran. A `None` the file imports by name (`use modes::Mode::None;`) is still what it imports.
- Carrying a kept value over to the types declared after a reload (`TypeRegistry::migrate_checked`, `TypeRegistry::is_stale`, `HotEngine::migrate_value`) visits a list, tuple or struct the value shares once and shares the migrated copy. It copied each reference separately, so a kept value of three shared lists could become billions of copies and abort the process on the next reload that changed one of its types.
- A value nested tens of thousands of levels deep can no longer abort the process with a stack overflow. Dropping, copying, comparing, migrating and converting a value recurse once per level, and a guest could nest a value one level per loop iteration up to its fuel (49,999 levels in one render at 50,000 operations; a few hundred to tens of thousands of levels overflow a 2 MiB stack, depending on the route, the build and the size of the backend's element). Every way of nesting one (`Some`, `Ok`, `Err`, tuples, `vec![..]`, `vec![x; n]`, `push`, `extend`, a field or a place below a local, structs, tuple structs, enum variants, closures capturing closures, lists, tuples and options of closures, a host function's result, `fold`) is refused at the new `EvalLimits::max_value_depth` (default 128) with a diagnostic at the guest's line. The depth of a shared list, tuple or struct is remembered, so checking it does not walk the value again. Carrying a kept value over after a reload (`TypeRegistry::is_stale`, `migrate_checked`, `migrate_value`) refuses or leaves alone a value nested more than 256 levels deep instead of recursing into it.
- Copying values is counted. `Option` and enum values hold their payload inline, so reading one copies it: nesting `Some` n deep and reading it in a loop copied n² parts, uncounted (4,000 deep took seconds, a render at its fuel minutes), and a value that doubles each step (`Node(t.clone(), t)`) copied 2ⁿ. Taking the items out of a list something else still holds (`a.iter().skip(..)`, `a.iter().rev()`, a slice `&a[..]`, `push` of a closure onto a copy of a list, a list of closures read in a loop) copied the whole list per call, uncounted: at 50,000 operations one render could allocate 6 GB and run for seconds. Each part copied now counts as one operation of the run, and the run stops at its fuel with the fuel diagnostic.
- `.collect()` builds the type written for it. Any turbofish whose text contained `String` joined the items into one string, so `collect::<Vec<String>>()` and `collect::<Vec<(String, i64)>>()` returned a string; and with no turbofish it always built a list, so `let s: String = it.collect();` and a function `-> String` ending in `it.collect()` returned a list. The outermost type decides now: `String` joins the items' text, `Vec<..>` builds a list whatever its items, `_` or no known type builds a list, and an alias of either (`type Names = Vec<String>;`) is followed. The type comes from the turbofish, else the type of the `let` the call initializes, else the return type of the function whose value it is.
- The text one run hands to the host as child elements is bounded per run. A bridge made by `bind_gpui!` refused one child text longer than the string limit, but copied a string child (`.child(s)`, `.children(rows)`) whole each time, so a render could hand over a 16 KiB string once per operation: 800 MB at 50,000 operations, outside the run's heap count. All the text a run hands over this way (strings and other data, through `hot_ui::value::spec::display_within_limit`) now counts against the run's `max_heap_bytes`, and the child that would pass it is refused with the string-limit diagnostic at the guest's call.

### Behaviour changes

- Writing a value as text counts each value visited inside a list, tuple, struct or enum as one operation of the run (`max_render_ops` or `max_callback_ops`): formatting a value with many parts can now exhaust the run's fuel, at the call that formats it. A scalar costs nothing more than before.
- Comparing values with parts counts each part visited (see Fixed): a comparison of large values can now exhaust the run's fuel at the comparison. A migrated value shares what the kept value shared, where it used to hold separate copies.
- A text refused at the string limit reports how long it would have been with the piece that did not fit (at least the limit plus one byte), not its whole length, which is no longer computed.
- The strings `.to_string()`, `.join(..)`, `.collect::<String>()`, `.to_uppercase()` and `.to_lowercase()` build count against `max_heap_bytes`, as `format!`'s did.
- New limit `EvalLimits::max_value_depth` (default 128, set with `with_max_value_depth`) and new error `HotEvalError::ValueDepthExceeded`. A value nested more than 128 levels deep, or a list, tuple or option of closures or elements nested more than 16, is refused where the guest builds it. A host function that returns a value deeper than the limit is refused at the guest's call.
- Copying the payload of an option or an enum value that holds another option or enum, taking items out of a list another value holds, and the first look at how deep a shared value is each count as operations of the run (see Fixed): a guest that copies large values in a loop can now exhaust its fuel there.
- Lists, tuples and structs the engine has measured are remembered by a weak reference, so `Rc::get_mut` on one returns `None` while the engine remembers it (`Rc::make_mut` and `Rc::try_unwrap` behave as before).
- `.collect()` into a type the engine cannot build (`Option<..>`, `Result<..>`, `HashSet`, `BTreeMap`, a tuple, a struct), named by a turbofish, a `let` type or the function's return type, is a compile error at the call (reported by `compile_all` or when the function is first called). It used to build a list, or a string when the type mentioned `String`.
- A run that shows more text as child elements than its `max_heap_bytes` (64 MiB by default) is refused at the child that passes it. The bridge `bind_gpui!` generates shows a string child through `display_within_limit` now, as it showed other data.

## 0.2.4 (2026-12-13)

### Added

- `HotEngine::set_outside_filter` and `OutsideItem`: the embedder decides which items outside the engine guest code reaches. Until now only the methods of `window` and `cx` could be limited (`set_context_filter`); everything else the backend and its host table answer was reachable by any guest module, and an embedder could not wrap the backend to stop it. The filter is asked about each function (`Function { path, host_table }`: host functions, async functions and widget constructors, and the backend's own, such as `div`, `px`, `Duration::from_secs`), value (`Value`: host constants, `Role::Button`, `FontWeight::BOLD`, in expressions, patterns and `format!` names), element method (`ElementMethod`: applied in place, by value, or folded into a style batch), host method (`HostMethod`), backend value method (`ValueMethod`), opaque field (`Field`) and operator on a host value (`BinOp`). A host table item is named by the path it was registered at, whatever spelling the guest wrote. A refused item is absent: guest code gets the diagnostic of an item that does not exist, at the same place, "did you mean" hints and near misses offer only allowed items, ambiguities count only allowed items, and the backend is never asked for it. Names a module of the engine declares are resolved first and never asked about. The filter applies from the next call on to views, event handlers and other closures handed to the backend, and spawned tasks, including those made before it was set. Without a filter nothing changes.
- `UiBackend::node_type_name` (default `None`): the element type a backend's "unknown method" messages name, so a refused element method reads as a missing one ("unknown method `.hover()` on Stateful<Div>"). The GPUI bridges implement it, and the `HotCustomNode` trait `bind_gpui!` generates has `type_name` (default `None`) for custom nodes; `bind_gpui_kit!`'s nodes give theirs.

## 0.2.3 (2026-12-13)

### Fixed

- A name a loaded module brings in from outside the engine with a `use` can be reached through that module, as a re-exported engine item can. With `pub use kit::Button;` in module `ui` (`kit` being a host crate), `use ui::Button;`, `use ui::Button as B;` and `ui::Button::new()` failed with "unresolved import `ui::Button`: module `ui` has no `Button`", and `use ui::*; Button::new()` worked only because the name was dropped and the call asked of the host as written. Now each of them, and a chain of modules re-exporting the name, and a path through a re-exported module (`ui::theme::accent()` after `pub use kit::theme;`), stands for the external path (`kit::Button`, `kit::theme::accent`): that path, followed by the rest, is what the host is asked for, under the same rules as a direct `use kit::Button;` (an item registered with `register_fn_exact` at `kit::Button::new` answers). Functions, consts, types and type hints alike. Changing or removing the re-export re-links the modules that import through it.
- Two globs that bring one name in from two different external paths make it ambiguous where it is used; the same external path through both is one name.
- A name reached through a module that has a glob of a path outside the engine (`pub use kit::*;`), and that the module neither declares nor imports by name nor through an engine glob, stands for `kit::<name>`; with two or more such globs it is a diagnostic at the import naming them.
- A diagnostic for a path that stands for an external path names both: "`ui::Button` stands for `kit::Button`, and no module `kit` is loaded: upsert it (or register the host item)".
- In dev mode, a host item a watched file re-exports can be reached from another watched file through it (`use crate::a::Badge;`, `use crate::a::*;`, `crate::a::Badge::new()`), and a name a file imports under another name (`use kit::Badge as Tag;`) can be called by that name: when the path as written reaches no host item, the host is asked for the path it stands for.

### Behaviour changes

- `use ui::*;` reaching a name that `ui` brings in from outside the engine now treats it as a direct `use kit::Button;` does, where before the name was not seen at all: the host is asked for `kit::Button::new` rather than `Button::new` (so a host item registered under another qualifier, such as `widgets::Button::new`, which answered the written path, no longer does), a one-segment name (`make()` after `pub use kit::make;`) is not answered by the last-segment alias, and a capitalized path through such a name (`Status::Open` after `pub use kit::Status;`) is not read as a unit variant nor asked of the backend's own paths. To migrate, register the item under the path it is re-exported from (`kit::Button::new`), or under a shorter path it ends with (`Button::new`).

## 0.2.2 (2026-12-13)

### Fixed

- A `use` that does not resolve no longer changes how the module's other imports resolve. Before, a glob into the engine that did not resolve (`use lib::prelude::*;` when the loaded module `lib` has no `prelude`) made every later lookup through the module fail with the glob's reason: `use helpers::twice;` was reported as an unresolved import, and `twice()` failed. Now `compile_all` reports one diagnostic, at the glob, written as the glob is ("unresolved import `lib::prelude::*`: module `lib` has no `prelude`"); every other import and the names it brings in resolve, in the module and in the modules that import from it. A name found nowhere else carries a note naming the glob that could have brought it in and why it does not resolve.
- A glob of a module that is not loaded (`use missing::*;`) is still not reported (it may name a host module or one not upserted yet), and a name found nowhere else now carries a note saying it may come from that glob and that no module `missing` is loaded.
- A qualified call or const path is no longer answered by a host item registered under a different qualifier. Before, a path nothing in the engine named fell back to any host function whose path ended with its last segment, so with only `Camera::default` registered, `Vault::default()` ran it and returned a value of the wrong type, and `AnyType::new()` ran whichever host `X::new` was registered first. Now such a call is a diagnostic that names what the host does have ("unknown function `Vault::default`; the host has `Camera::default`").
- A host item is asked for the path a name stands for: `use kit::Button as B; B::new()` and `type O = scene::Orbit; O::new()` reach `Button::new` and `Orbit::new` registered on the host. Before, a renamed import was not answered by the host at all, and a type alias reached whichever host `new` was registered first.
- A path that ends a longer registered path reaches it, for consts too: `Color::RED` finds a const registered as `ui::Color::RED`, and `Button::new()` finds `kit::button::Button::new` without relying on the last-segment alias. When several registered paths end with the path, the call is a diagnostic naming them instead of the first one registered.

### Added

- `HostTable::register_fn_exact` and `HostTable::register_const_exact`: a host function or const answered only at its exact path (after `use` and aliases are followed), never by a shorter, longer or differently qualified spelling or a one-segment alias, and never offered as a near miss in diagnostics. For items guest code must reach only by their full name, such as a capability type's constructor.

### Behaviour changes

- A host function or const answers a path of two or more segments only when its registered path agrees with what was written: the same path, a registered path that ends with it, or a registered path it ends with (a one-segment registration such as `rgb` answers any qualifier, as `gpui::rgb`). Written `A::f`, an item registered as `B::f` no longer answers. One-segment names (`accent()`) keep their alias. To migrate, call the item by the path it is registered at (the diagnostic names it), or register it under the path guest code writes; nothing in the bundled GPUI bridges, the showcase or the tests relied on the old fallback.
- `HostTable::function` and `HostTable::const_value` follow the same rule, and return `None` when several registered paths agree with the path.
- The diagnostic for a glob `use` that does not resolve names the glob as written (`lib::prelude::*`, not `lib::prelude`) and gives its own reason.

## 0.2.1 (2026-12-13)

### Fixed

- Integer literals above `i64::MAX` compile. Integers hold every value from `i64::MIN` to `u64::MAX`, so `u64::MAX`, `usize::MAX`, `18446744073709551615` and `0xFFFF_FFFF_FFFF_FFFFu64` keep their value through arithmetic, comparisons, `as` casts, formatting, const folding, the integer methods and the wire codec. Before, such a literal did not compile, `u64::MAX` was read as an enum variant, and a host `u64` above `i64::MAX` arrived as a negative number.
- A literal that does not fit its type (`256u8`, `-129i8`, `-5u64`, `1e400`, an `i128` beyond 64 bits) is a diagnostic at the literal; before, most were accepted silently. Hex, octal and binary literals, `_` separators and `i64::MIN` (`-9223372036854775808`) are read as Rust reads them.
- `MIN`, `MAX` and `BITS` of every integer type (`u64::MAX`, `i8::MIN`, `std::u32::MAX`) are their values in code and in patterns.
- `i64::MIN.abs()` and a sum that overflows are diagnostics instead of a panic or a wrapped value; `float as u64` saturates at `u64::MAX`, not `i64::MAX`.
- Byte literals (`b'a'`, `b"hi"`) work.
- The wire codec decodes a `u64` above `i64::MAX` to its value instead of its bit pattern, and refuses to encode a negative value into an unsigned field (`WireError::OutOfRange`) instead of writing its bits.
- Names imported with `use` resolve everywhere: calls, consts, struct literals, enum variants, patterns, associated functions and consts, `Type::default()`, and methods declared with a type in another module. Before, methods on an imported type were "unknown method", and `TypeRegistry::lookup`, `TypeRegistry::alias`, `Default` values, migration and the wire codec (`WireType::Hint`, field types) only saw types the module declared itself.
- Paths across modules resolve as Rust resolves them, over a module tree named like a crate's (`crate`, `models`, `models::order`; see [Modules and paths](docs/GUIDE.md#modules-and-paths)): `crate::`, `self::`, `super::`, `use` groups, `self` in groups, renames, `pub use` re-exports, globs of modules and of enum variants, and `use` inside function bodies. A path into the engine that does not resolve is a diagnostic at its place that names the path; `compile_all` reports every `use` that does not resolve; an import cycle is an error that names it.
- Links between modules follow the modules as they are: a module upserted before the module it imports from works once that module arrives, without being upserted again, modules may import from each other, and replacing a module re-links the modules that import from it (struct literals of an imported type check against the new declaration).
- `push`, `pop`, `extend`, `push_str`, `retain` and `sort_by_key` called on a field of a local, a nested field or a list element (`acc.seen.push(i)`, `order.lines[i].tags.push(t)`, `self.blocks.push(b)` in a `&mut self` or `mut self` method, `o.lines.push(l)` through a `&mut` parameter) change it where it is. Before, they failed with "unknown method `.push()` on list/iterator".
- A `&mut` reference to a field or list element passed to a function or method (`bump(&mut v[i])`, `fill(&mut order.notes)`) is written back to it, and a method declared in interpreted code writes back its `&mut` arguments (`o.move_to(&mut out)`). Before, the change was lost without a diagnostic.
- A method declared in one module's `impl` runs on a value of that type in another module (`use a::Counter; Counter::new().bump()`).
- Names resolve in the engine before the host table: a function, const or associated function a module declares or imports is no longer answered by a host item registered under a path that ends with the same name (`use a::make; make()` with a host `Other::make`), nor by one registered under the same exact name. The host answers only paths nothing in the engine names, by registered path first, then by its last-segment alias; a path into a loaded engine module that lacks the item is a diagnostic. The order is in the guide under "Host items".
- A capitalized name imported from a module that is not loaded yet is a diagnostic naming the import, not a unit variant of an unknown type.
- A sandboxed engine no longer writes guest output to the host's stdout and stderr: `println!`, `eprintln!`, `print!`, `eprint!` and `dbg!` are refused at their place unless the engine has an output sink (`HotEngine::set_output`). The sandbox also refuses paths into `std::io`, `std::os`, `std::thread` and `std::time` (except `Duration`). An engine that is not sandboxed, and `#[hot_ui]` views, print as before.
- The number of live tasks and the length of a busy chain of tasks spawning tasks are bounded (`max_live_tasks`, `max_task_chain`): before, a task that spawned its successor without ever waiting ran forever, each step within its fuel. A loop paced by the host (a task that waits on a timer or I/O before spawning the next) is not counted, and the defaults leave ordinary apps unchanged.
- A capitalized name a `use` brings in (`use Status::*;` then `Open =>`) is matched as the variant or const it names, not bound as a new variable.
- A view's call to a `#[hot_ui]` function of another watched file reaches the file its path names (`rows_a::rows()`, `super::rows_b::rows()`) or the file its `use` imports it from (`use super::rows_b::rows;`, globs, renames). Before, the call was matched by its last segment and went to whichever file defining that name had been reloaded first, so with two files defining `rows` a reload (on another thread, or a save) could make a view render the other file's function: a click then updated state the frame did not show, with no diagnostic. A bare name that two watched files define and nothing tells apart is a diagnostic at the call naming both files.
- A reload that read a file before another reload of the same file never replaces it, however the two interleave across threads: the newest read is the version every thread runs.

### Added

- `HotVal::from_u64`, `HotVal::from_i128`, `HotVal::as_u64` and `HotVal::as_i128`, to build and read integers above `i64::MAX`.
- `LitIr::UInt`, a literal above `i64::MAX` (`LitIr` is `#[non_exhaustive]`).
- `HotEngine::remove_module`.
- `HotEngine::set_output` and `OutputStream`: route guest output to the embedder.
- `EvalLimits::max_live_tasks` (default 1,024) and `EvalLimits::max_task_chain` (default 10,000; only tasks spawned one from another without any of them waiting on a pending host future count, so a loop paced by a timer or I/O is never stopped), with `with_max_live_tasks` and `with_max_task_chain`, and `HotEvalError::LiveTaskLimitExceeded` and `HotEvalError::TaskChainExceeded`: a spawn beyond either is a diagnostic at the `spawn`, on every backend.
- `HotEngine::set_context_filter` and `ContextKind`: decide which `window` and `cx` methods guest code may call (for example refuse `cx.background_executor()` in a sandboxed engine, so guest code cannot start host timers). Without a filter every method is allowed, as in 0.2.0.
- `TypeRegistry::lookup` and `TypeRegistry::alias` take a path (`"models::Order"`) as well as a name.

### Changed

- `u64::from_hot` and `usize::from_hot` return `None` for a negative `Int` instead of its bit pattern.
- Integer methods (`min`, `max`, `clamp`, `saturating_sub`, ..) refuse an argument that is not an integer instead of using a default, and `clamp` with a minimum above its maximum is a diagnostic instead of a panic. `checked_add`, `checked_mul`, `checked_div` and `checked_rem` are available.

## 0.2.0 (2026-12-13)

`#[hot_ui]` views now run on a bytecode VM that can also be embedded on its own (`vm`), values of declared types travel as postcard or JSON (`wire`), and interpreted callbacks can be `async`. See [Moving from 0.1](#moving-from-01) below.

### Breaking

- The tree-walking interpreter and its `eval` module (`eval::eval_fn`, `eval::call_closure`) are gone; `#[hot_ui]` functions run on the VM. `dispatch::invoke_event_closure` (same signature) is now a re-export of `backend::invoke_event_closure`.
- `StructVal` has a private field (its shape), so it can no longer be written as a struct literal or destructured exhaustively. Build one with `StructVal::new` or `HotVal::new_struct`; `name` and `fields` are still public.
- `bind_gpui!`, `bind_gpui_kit!` and `#[derive(HotWidget)]` are exported by `hot-ui-macros` only with its `vm` feature. `hot-ui/vm` and `hot-ui/dev` turn it on, so an app that enables `hot-ui/dev` (as 0.1 required for the bridge) changes nothing; a crate that depends on `hot-ui-macros` directly must enable `vm`.
- IR changes in `hot_ui::ir`: `ParamIr` gained `by_mut_ref`, and `ExprKind` gained `Async` and `Await`. `ExprKind`, `StmtIr`, `PatIr`, `LitIr`, `CondIr`, `HotFnIr`, `ParamIr` and `LoweredFile` are now `#[non_exhaustive]`, so later additions are not breaking: a `match` on them needs a `_` arm, and the structs cannot be written as literals outside the crate.
- Integer overflow in `+`, `-`, `*`, `/`, `%`, `<<`, `>>` and unary `-` (including `-i64::MIN`) is a diagnostic at its `file:line:col`, as a debug build of Rust panics; 0.1 wrapped silently.
- Integer `as` casts truncate to the target width (`300 as u8` is 44, `-1i64 as u8` is 255) and float-to-integer casts saturate; 0.1 kept the value unchanged.
- A method declared in the source on a struct or enum now takes precedence over the built-in method of the same name (`clone`, `to_string`, `len`, `push`, ..). In a watched file, where methods that take `self` are not interpreted, such a call is a diagnostic naming the method instead of silently running the built-in.

### Added

- **The `vm` feature**: a bytecode compiler and VM, with `HotEngine` to embed it in any app, without the watcher. A module is given as source text: free functions, `const`s, structs, enums, type aliases, inherent and trait `impl` blocks, cross-module `use`. `CompileConfig::sandboxed` refuses code that reaches outside the interpreter. Types are versioned (`TypeRegistry`, `migrate_value`), and `disassemble` prints a function's bytecode. The engine has no file, thread or clock access and builds for `wasm32-unknown-unknown`, `aarch64-apple-ios` and `aarch64-linux-android`. `dev` now includes `vm`; the default build is unchanged and depends only on `hot-ui-macros`.
- **Run limits**: `EvalLimits` bounds every run: operations per render pass and per callback, call depth, list length, string size, and bytes allocated (`max_heap_bytes`, default 64 MiB). A run that trips a limit stops with a `HotEvalError`, reported as a diagnostic with its location, and the view keeps its last good frame. Set the limits with `HotRegistry::set_limits`, `WatchConfig::limits` or `HotEngine::set_limits`, starting from `EvalLimits::DEFAULT` and its `with_*` methods.
- **The `wire` feature**: `encode_postcard`, `decode_postcard`, `encode_json` and `decode_json` turn values of types declared in interpreted code into the bytes or JSON that a compiled `#[derive(Serialize, Deserialize)]` type with the same declaration produces, and back. They take a `WireType`: a declared type, or any type as written. Decoding is bounded by `WireLimits` and fails with a `WireError`, never a panic. Supported `#[serde(..)]` attributes are honoured (`TypeDecl::serde`, `TypeDef::serde`, `SerdeAttrs`); any other attribute makes the type refuse to encode, and `wire::declaration_diagnostics` reports it with its place in the source. Changing a type's serde attributes gives it a new type version. `TypeHint::Result` describes `Result<T, E>`.
- **Async callbacks**: interpreted code can write `async fn`, `async` blocks, `async` closures and `.await`.
  - `cx.spawn(async move |cx| ..).detach()` and `window.spawn(cx, async move |cx| ..).detach()` hand a `HotTask` to the backend through the new `UiBackend::spawn` hook. Its default reports that the backend does not support async, as a diagnostic at the `.detach()`.
  - A task keeps its own stacks and the module version it started in, and each step between two host futures gets `max_callback_ops` of fuel.
  - Host futures come from `HostTable::register_async_fn` or `host_future`.
  - Inside a task, `cx.update(|cx| ..)` and, in a window task, `cx.update(|window, cx| ..)` run a closure in the app (and window) context.
  - The generated GPUI bridge runs tasks on GPUI's foreground executor and adds `cx.background_executor().timer(duration)`, `Duration::from_millis` and `Duration::from_secs`.
- `hot-ui-macros` has features of its own: `vm` (the GPUI bridge macros and `HotWidget`) and `dev` (adds `#[hot_ui]` registry dispatch and the watcher glue). `hot-ui/vm` and `hot-ui/dev` turn them on.
- Keyed state survives a reload that changes its struct: it is migrated field by field by name on its first read, or reset to its initializer with a diagnostic when it cannot follow the new type.
- Upserts and file reloads parse and lower only the top-level items whose text changed (or whose line moved).
- A faster host-call interface for backends, every method of it defaulted:
  - `UiBackend::method_id` and `fn_id` name a method or function by an integer id once per call site.
  - `node_call` and `fn_call` read the arguments where the VM holds them (`Args`, `NodeCall`).
  - `node_method_in_place` applies element methods without moving the element, and `HotCustomNode::apply_method_in_place` does the same for custom nodes.
  - `HostTable` functions keep their `Vec<RtVal>` signatures, and `HostTable::stamp` tells call sites when the table changed.
  - The generated GPUI bridge implements all of this for the builder methods of `div`s and stateful `div`s and for the core constructors.
- Style fusion: a run of builder calls with literal arguments is applied in one backend call when the backend folds it (`UiBackend::style_op`, `UiBackend::apply_style_batch`, `StyleBatch`, `StyleOp`; `HotCustomNode::style_mut` for custom nodes). The GPUI bridge folds every `Styled` method. `register_node_transition_for` scopes a node transition to the methods it intercepts (`HotScopedTransition`).
- `vm::stats` counts in-place element calls, by-value element calls, field cache hits and fused style calls per thread, for benchmarks (`VmStats`).
- Interpreted views call the unannotated functions, the associated functions of inherent `impl` blocks (`Type::name(..)`, `Self::name(..)`) and the consts (`NAME`, `Type::NAME`, `Self::NAME`) of their own file. A save swaps the whole file in at once (`FileScope`, which also records the file's types, aliases and `use` paths). A helper the interpreter cannot run fails only where it is called, with a diagnostic that names it and the reason.
- Helper parameters take `&`, `&mut` and patterns; a `&mut` argument writes back to the caller's variable.
- In engine modules, methods declared on a type run when called on its values, and a `&mut self` method called on a local keeps its change to the receiver (`counter.bump()`); called on anything else it is a diagnostic instead of a change that is silently lost.
- Watched files declare their structs, enums and type aliases to the engine, so a view can build a struct declared in its own file.
- `bind_gpui_kit!` binds many more `gpui-kit` widgets: `Switch`, `Radio`, `RadioGroup`, `Toggle`, `ToggleGroup`, `ButtonGroup`, `TabBar`, `Tab`, `Badge`, `Tag`, `Spinner`, `Skeleton`, `Kbd` (with `Keystroke::parse`), `Label`, `Separator`, `Progress`, `ProgressCircle`, `Avatar`, `Popover`, context menus (`PopupMenuItem`), `Dialog`, `AlertDialog`, `Notification`. It also binds the window helpers `open_dialog`, `open_alert_dialog`, `push_notification`, `close_dialog`, `close_all_dialogs`, `has_active_dialog` and `clear_notifications`.
- Every kit widget takes the methods of the traits it implements (`Styled`, `ParentElement`, `Sizable`, `Disableable`, `Selectable`, the variant traits). Typed callback payloads (`&bool`, `&usize`, `&Vec<usize>`, `&Vec<bool>`) reach interpreted closures, written as `|value, ..| *value` or `|&value, ..|`.
- Element ids accept runtime strings and `ElementId::Integer` / `ElementId::NamedInteger`.
- `String::repeat`; `str::split` also takes a `char` pattern.

### Changed

- Interpreting all 14 views of the MERIDIAN showcase costs about 0.37 ms per 1440x900 frame over the compiled build (2.85 ms against 2.49 ms), down from 2.0 ms with the 0.1 interpreter.
- `HotDiagnostic`, `Span`, `BinOp`, `levenshtein` and `closest_match` live in the `diag` module and are re-exported where they were.
- `HotClosure` holds a VM closure (its contents stay private).
- Reading a variable whose value was moved (an element under construction used twice) is reported as "use of moved value" instead of an unknown variable.
- Reading a field that compiled props do not have asks for a recompile instead of reporting an unknown field.
- An endless `loop` reports the fuel limit at the `loop` keyword. The fixed loop and call-depth caps of 0.1, which silently truncated long ranges, are replaced by `EvalLimits`.
- "Did you mean" hints include the kit's method and function names.
- Consts fold literal arithmetic on save. A `match` arm that names a const compares against it instead of binding a new variable.
- `bind_gpui!` and `bind_gpui_kit!` are generated from smaller parts; the call sites do not change.

### Fixed

- A negative integer element id is a diagnostic instead of a wrapped id.
- A boolean argument such as `.disabled(..)` or `.checked(..)` that is not a bool is a diagnostic instead of a silent default.
- A const cycle is a diagnostic at the use instead of a stack overflow.
- Deep recursion in a debug build is reported as the call-depth limit instead of overflowing the thread's stack.
- A window task resumed without its window (the window closed while it waited) is cancelled without a diagnostic, the same outcome as the GPUI bridge's; it used to fail and report an error against the `window.spawn` line.

### Moving from 0.1

1. Bump both versions: `hot-ui = "0.2"`. If you name `hot-ui-macros` yourself, use `0.2` and enable its `vm` feature where you use `bind_gpui!`.
2. Keep `hot-ui = ["hot-ui/dev"]` in your app's features; nothing else in `Cargo.toml` changes. To embed the engine in a release build without the watcher, enable `hot-ui/vm` instead (see the guide's "Embedding the engine").
3. Replace any `StructVal { name, fields }` literal with `StructVal::new(name, fields)` (or `HotVal::new_struct`). Code that only reads `.name` and `.fields` is unchanged.
4. Replace calls into `hot_ui::eval` with `HotEngine` (to run source you hold) or `invoke_event_closure` (to run a closure a view handed you).
5. If your code matches on `hot_ui::ir` types, add a `_` arm.
6. Look for interpreted code that relied on wrapping arithmetic or on `as` keeping a value: it now reports an overflow, or truncates like compiled Rust. Use `wrapping_add` and friends where wrapping is wanted.
7. A watched file that declares `fn clone(&self)` (or another built-in name) on one of its types now reports a diagnostic where the built-in used to run; rename the method or make it an associated function.

## 0.1.0

First release.

- `#[hot_ui]`: compiled as written without the `dev` feature; with it, reparsed and interpreted after each save.
- `#[derive(HotValue)]`, `#[derive(HotAction)]`, `#[derive(HotWidget)]`, `bind_gpui!` and `bind_gpui_kit!`.
- `HotSlots` for stateful child elements, `window.use_keyed_state` for view-local state.
- Last-known-good recovery with `file:line:col` diagnostics and typo suggestions.
- A debounced file watcher that wakes unfocused windows.
