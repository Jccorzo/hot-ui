//! [`HotEngine`]: the compiler and VM embedded in a host, running modules given as source text.
//!
//! An engine holds named modules. Each module is Rust source: free functions, `const`s, structs
//! and enums (with `#[derive(Default)]` and `#[default]`), inherent `impl` blocks and trait
//! `impl` blocks used as plain method bundles (`impl RenderOnce for Card { fn render(self, ..) }`).
//! Nothing needs a compiled counterpart. Modules call each other by path (`theme::accent()`) or
//! through `use` (`use theme::accent;`).
//!
//! [`HotEngine::upsert_module`] replaces a module atomically: when the new source does not parse
//! (or breaks the sandbox) the previous version stays live and the errors are returned. Changed
//! type declarations get new type ids; values built from the old version can be carried over with
//! [`HotEngine::migrate_value`].
//!
//! Running borrows the engine immutably: [`HotEngine::call`] runs a function and returns its
//! value, [`HotEngine::render`] also turns it into the backend's element. Closures a run hands to
//! the backend (event handlers) keep the module version they were created in, and run later
//! through [`crate::Ctx::call_closure`].
//!
//! ```
//! use hot_ui::{EvalLimits, HotEngine, HotVal};
//! # use hot_ui::{Ctx, HostTable, HotDiagnostic, LocalStateHandle, RtVal, UiBackend};
//! # #[derive(Clone)] struct NoUi(std::rc::Rc<HostTable<NoUi>>);
//! # impl UiBackend for NoUi {
//! #     type Window = (); type Cx = (); type Node = (); type Element = String; type State = ();
//! #     fn host(&self) -> &HostTable<Self> { &self.0 }
//! #     fn call_fn(&self, _: &[String], _: Vec<RtVal<Self>>, _: &mut Ctx<'_, Self>) -> Result<Option<RtVal<Self>>, String> { Ok(None) }
//! #     fn node_method(&self, _: (), m: &str, _: Vec<RtVal<Self>>, _: &mut Ctx<'_, Self>) -> Result<RtVal<Self>, String> { Err(format!("unknown method {m}")) }
//! #     fn into_element(&self, v: RtVal<Self>, _: &mut Ctx<'_, Self>) -> Result<String, String> { Ok(format!("{:?}", v.as_hot())) }
//! #     fn empty_element(&self, _: &mut Ctx<'_, Self>) -> String { String::new() }
//! #     fn use_keyed_state(&self, _: &LocalStateHandle, _: HotVal, _: &mut Ctx<'_, Self>) {}
//! #     fn read_state(&self, _: &(), _: &mut Ctx<'_, Self>) -> HotVal { HotVal::Unit }
//! #     fn write_state(&self, _: &(), _: HotVal, _: bool, _: &mut Ctx<'_, Self>) {}
//! #     fn error_element(&self, d: &HotDiagnostic, _: &mut Ctx<'_, Self>) -> String { d.one_line() }
//! #     fn value_method(&self, _: &HotVal, _: &str, _: Vec<RtVal<Self>>, _: &mut Ctx<'_, Self>) -> Result<Option<RtVal<Self>>, String> { Ok(None) }
//! #     fn known_methods(&self) -> Vec<&'static str> { Vec::new() }
//! # }
//! # let backend = NoUi(std::rc::Rc::new(HostTable::new()));
//! let mut engine = HotEngine::new(EvalLimits::DEFAULT);
//! engine
//!     .upsert_module("math", "pub fn total(xs: Vec<i64>) -> i64 { xs.iter().sum() }")
//!     .unwrap();
//! let v = engine
//!     .call(&backend, "math", "total", vec![RtVal::Data(HotVal::list(vec![HotVal::Int(2), HotVal::Int(3)]))], None, None, &mut ())
//!     .unwrap();
//! assert_eq!(v.as_hot(), Some(&HotVal::Int(5)));
//! ```

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use rustc_hash::FxHashMap;

use crate::items;

use crate::backend::{Ctx, RtVal, UiBackend};
use crate::compiler::{
    sandbox_item_violations, sandbox_output_violations, CompileConfig, CompileDiag,
};
use crate::diag::HotDiagnostic;
use crate::limits::EvalLimits;
use crate::scope::FileScope;
use crate::slots::HotSlots;
use crate::types::TypeRegistry;
use crate::value::HotVal;
use crate::vm::{EngineShared, VmModule};

/// The id of a module of a [`HotEngine`] (stable across upserts of the same name).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ModuleId(pub u32);

/// The stream a guest's output goes to: `println!` and `print!` write to `Stdout`,
/// `eprintln!`, `eprint!` and `dbg!` to `Stderr` (see [`HotEngine::set_output`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum OutputStream {
    /// `println!`, `print!`.
    Stdout,
    /// `eprintln!`, `eprint!`, `dbg!`.
    Stderr,
}

/// Where guest output goes: see [`HotEngine::set_output`].
pub(crate) type OutputSink = Rc<dyn Fn(OutputStream, &str)>;

/// The context a method is called on: `window.method(..)` or `cx.method(..)` (see
/// [`HotEngine::set_context_filter`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ContextKind {
    /// The window (`window.spawn(..)`, `window.use_keyed_state(..)`, ..).
    Window,
    /// The app context (`cx.notify()`, `cx.spawn(..)`, `cx.background_executor()`, ..).
    App,
}

/// Which context methods guest code may call: see [`HotEngine::set_context_filter`].
pub(crate) type ContextFilter = Rc<dyn Fn(ContextKind, &str) -> bool>;

/// Something guest code reaches outside the engine: an item the backend or its host table
/// answers, which [`HotEngine::set_outside_filter`] allows or refuses.
///
/// A `path` is in segments (`["theme", "accent"]`). For an item of the host table
/// (`host_table: true`) it is the path the item was registered at, whatever spelling the guest
/// wrote (`accent()`, `theme::accent()` and `app::theme::accent()` all ask for
/// `theme::accent`). For the backend's own items it is the path the backend is asked for: the
/// path as written, after `use` is followed (`div`, `gpui::div`, `Duration::from_secs`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum OutsideItem<'a> {
    /// A function: `theme::accent()`, `Button::new(..)` (host table: [`HostTable::register_fn`],
    /// [`HostTable::register_fn_exact`], [`HostTable::register_async_fn`], the constructor
    /// [`HostTable::register_widget`] adds), `div()`, `px(4.)`, `Duration::from_secs(1)`
    /// (backend: [`UiBackend::call_fn`], [`UiBackend::fn_call`]).
    ///
    /// [`HostTable::register_fn`]: crate::HostTable::register_fn
    /// [`HostTable::register_fn_exact`]: crate::HostTable::register_fn_exact
    /// [`HostTable::register_async_fn`]: crate::HostTable::register_async_fn
    /// [`HostTable::register_widget`]: crate::HostTable::register_widget
    /// [`UiBackend::call_fn`]: crate::UiBackend::call_fn
    /// [`UiBackend::fn_call`]: crate::UiBackend::fn_call
    Function {
        /// The function's path (see [`OutsideItem`]).
        path: &'a [String],
        /// The host table answers it, not the backend's own functions.
        host_table: bool,
    },
    /// A path read as a value: `brand::NAME` (host table: [`HostTable::register_const`],
    /// [`HostTable::register_const_exact`]), `Role::Button`, `FontWeight::BOLD` (backend:
    /// [`UiBackend::path_value`]), in an expression or a pattern.
    ///
    /// [`HostTable::register_const`]: crate::HostTable::register_const
    /// [`HostTable::register_const_exact`]: crate::HostTable::register_const_exact
    /// [`UiBackend::path_value`]: crate::UiBackend::path_value
    Value {
        /// The value's path (see [`OutsideItem`]).
        path: &'a [String],
        /// The host table answers it, not the backend.
        host_table: bool,
    },
    /// A builder method of an element under construction (`.p_2()`, `.hover(..)`,
    /// `.on_click(..)`, `.child(..)`, `.test_support()`), however the backend runs it:
    /// [`UiBackend::node_call`], [`UiBackend::node_method_in_place`],
    /// [`UiBackend::node_method`], or folded into a style batch ([`UiBackend::style_op`],
    /// [`UiBackend::apply_style_batch`]). The engine's own combinators (`.when(..)`,
    /// `.when_some(..)`, `.when_none(..)`, `.map(..)`) are not asked.
    ///
    /// [`UiBackend::node_call`]: crate::UiBackend::node_call
    /// [`UiBackend::node_method_in_place`]: crate::UiBackend::node_method_in_place
    /// [`UiBackend::node_method`]: crate::UiBackend::node_method
    /// [`UiBackend::style_op`]: crate::UiBackend::style_op
    /// [`UiBackend::apply_style_batch`]: crate::UiBackend::apply_style_batch
    ElementMethod(&'a str),
    /// A method the host table registered for values of a type
    /// ([`HostTable::register_methods`], and a widget's methods through
    /// [`HostTable::register_widget`]).
    ///
    /// [`HostTable::register_methods`]: crate::HostTable::register_methods
    /// [`HostTable::register_widget`]: crate::HostTable::register_widget
    HostMethod {
        /// The receiver's type: an enum's or struct's name, an opaque value's short type name.
        type_name: &'a str,
        /// The method.
        method: &'a str,
    },
    /// A method the backend answers on a value ([`UiBackend::value_method`]: `color.opacity(..)`,
    /// `executor.timer(..)`).
    ///
    /// [`UiBackend::value_method`]: crate::UiBackend::value_method
    ValueMethod {
        /// The receiver's type, as for [`OutsideItem::HostMethod`], or the kind of a plain
        /// value (`string`, `integer`, `list`).
        type_name: &'a str,
        /// The method.
        method: &'a str,
    },
    /// A field of an opaque host value ([`UiBackend::opaque_field`], and through its default
    /// the fields of [`HostTable::register_fields`]).
    ///
    /// [`UiBackend::opaque_field`]: crate::UiBackend::opaque_field
    /// [`HostTable::register_fields`]: crate::HostTable::register_fields
    Field {
        /// The value's short type name.
        type_name: &'a str,
        /// The field.
        field: &'a str,
    },
    /// A binary operator with an opaque host value as an operand ([`UiBackend::binop`]:
    /// `px(4.) + px(2.)`). Refused, the engine's own operators apply, as when the backend
    /// has none.
    ///
    /// [`UiBackend::binop`]: crate::UiBackend::binop
    BinOp {
        /// The operator.
        op: crate::diag::BinOp,
        /// The left operand's type, as for [`OutsideItem::ValueMethod`].
        lhs: &'a str,
        /// The right operand's type.
        rhs: &'a str,
    },
}

/// Which outside items guest code may reach: see [`HotEngine::set_outside_filter`].
pub(crate) type OutsideFilter = Rc<dyn Fn(OutsideItem<'_>) -> bool>;

/// An embedded compiler and VM with its modules. See the [module docs](self).
pub struct HotEngine {
    config: CompileConfig,
    shared: Rc<EngineShared>,
    ids: FxHashMap<Rc<str>, ModuleId>,
    /// The parsed items of each module's current version, by text.
    parsed: FxHashMap<Rc<str>, items::ItemCache>,
}

impl HotEngine {
    /// An engine without modules, running under `limits`.
    pub fn new(limits: EvalLimits) -> Self {
        Self::with_config(limits, CompileConfig::default())
    }

    /// An engine compiling with `config` (for example [`CompileConfig::sandboxed`]).
    pub fn with_config(limits: EvalLimits, config: CompileConfig) -> Self {
        let shared = EngineShared::new(limits);
        shared.sandboxed.set(config.sandboxed);
        HotEngine {
            config,
            shared: Rc::new(shared),
            ids: FxHashMap::default(),
            parsed: FxHashMap::default(),
        }
    }

    /// The engine the `#[hot_ui]` registry runs watched files on (one per thread that renders):
    /// its limits, runtime errors and cross-file calls go through [`crate::HotRegistry`].
    #[cfg(feature = "dev")]
    pub(crate) fn for_registry() -> Self {
        let mut shared = EngineShared::new(EvalLimits::DEFAULT);
        shared.registry = true;
        HotEngine {
            config: CompileConfig::default(),
            shared: Rc::new(shared),
            ids: FxHashMap::default(),
            parsed: FxHashMap::default(),
        }
    }

    /// Sends what guest code writes with `println!`, `eprintln!`, `print!`, `eprint!` and
    /// `dbg!` to `sink` (each call's whole text, newline included) instead of the process's
    /// stdout and stderr. A sandboxed engine has no output until it has a sink: set one before
    /// upserting modules that print, which the sandbox refuses otherwise.
    pub fn set_output(&mut self, sink: impl Fn(OutputStream, &str) + 'static) {
        *self.shared.output.borrow_mut() = Some(Rc::new(sink));
    }

    /// Decides which methods of the window and app contexts guest code may call:
    /// `allow(ContextKind::App, "background_executor")` returning `false` makes
    /// `cx.background_executor()` a diagnostic at the call. Every method called on `window` or
    /// `cx` is asked, the ones the engine runs itself (`spawn`, `update`, `notify`) and the ones
    /// the backend answers alike. Without a filter, every method is allowed, as before.
    pub fn set_context_filter(&mut self, allow: impl Fn(ContextKind, &str) -> bool + 'static) {
        *self.shared.context_filter.borrow_mut() = Some(Rc::new(allow));
    }

    /// Decides which items outside the engine guest code may reach: the functions, constants,
    /// methods, fields and operators the backend and its host table answer (see
    /// [`OutsideItem`]). A refused item is absent: guest code gets the diagnostic it would get
    /// if the item did not exist (`unknown function`, `unknown method`, at the call, with "did
    /// you mean" hints that offer only allowed items), and the backend is never asked for it.
    ///
    /// The engine resolves names first: a function, constant, type or method a module of the
    /// engine declares is never asked about, whatever its name. The methods of `window` and
    /// `cx` are [`HotEngine::set_context_filter`]'s; the engine's own builtins (`Some`,
    /// `format!`, `.len()`, `.when(..)`) are not outside items.
    ///
    /// The filter applies to every run of the engine's code from the next call on: views,
    /// closures handed to the backend (event handlers, style closures) when they run later,
    /// and spawned tasks. Call sites remember an answer until the filter is set again, so the
    /// filter must give the same answer for the same item, be cheap, and must not call back
    /// into the engine. Without a filter every item is reached, as before.
    ///
    /// It is a feature of [`HotEngine`]: the `#[hot_ui]` registry's dev loop has no filter.
    pub fn set_outside_filter(&mut self, allow: impl Fn(OutsideItem<'_>) -> bool + 'static) {
        self.shared.outside.set(Rc::new(allow));
    }

    /// The limits runs use.
    pub fn limits(&self) -> EvalLimits {
        self.shared.limits.get()
    }

    /// Changes the limits for runs that start afterwards (closures created earlier included).
    pub fn set_limits(&mut self, limits: EvalLimits) {
        self.shared.limits.set(limits);
    }

    /// The compile configuration.
    pub fn config(&self) -> CompileConfig {
        self.config
    }

    /// Adds or replaces module `name` with `source`. On error the previous version (if any)
    /// stays live and every error found is returned.
    pub fn upsert_module(
        &mut self,
        name: &str,
        source: &str,
    ) -> Result<ModuleId, Vec<CompileDiag>> {
        let path = PathBuf::from(format!("{name}.rs"));
        // Items whose text did not change since the last upsert are not parsed again. When the
        // source cannot be cut into items (or one does not parse alone) the whole file is
        // parsed, which also gives the error its place.
        let cache = self.parsed.entry(Rc::from(name)).or_default();
        let scope = match cache.parse(source) {
            Some(items) => {
                if self.config.sandboxed {
                    let errs = sandbox_item_violations(
                        name,
                        items.iter().map(|(s, p)| (*s, &p.item)),
                        self.shared.output.borrow().is_some(),
                    );
                    if !errs.is_empty() {
                        return Err(errs);
                    }
                }
                let mut builder = crate::scope::ScopeBuilder::default();
                for (shift, parsed) in &items {
                    builder.extend(parsed.lowered(&path, *shift, items::LowerMode::Module).0);
                }
                builder.build(&path)
            }
            None => {
                cache.clear();
                let file = syn::parse_file(source).map_err(|e| {
                    let start = e.span().start();
                    vec![CompileDiag {
                        module: name.to_string(),
                        line: start.line as u32,
                        column: start.column as u32 + 1,
                        message: format!("syntax error: {e}"),
                        hint: None,
                    }]
                })?;
                if self.config.sandboxed {
                    let errs = sandbox_output_violations(
                        name,
                        &file,
                        self.shared.output.borrow().is_some(),
                    );
                    if !errs.is_empty() {
                        return Err(errs);
                    }
                }
                crate::lower::lower_module_scope(&path, &file)
            }
        };
        install(&self.shared, name, Arc::new(scope));
        let rc_name: Rc<str> = Rc::from(name);
        let next = ModuleId(self.ids.len() as u32);
        Ok(*self.ids.entry(rc_name).or_insert(next))
    }

    /// Removes module `name`, its types and its names: paths into it stop resolving (a module
    /// that imports from it gets a diagnostic when the path runs) until a module of that name is
    /// upserted again (it then gets its old [`ModuleId`] back). Values and closures made from it
    /// stay usable. Returns whether there was such a module.
    pub fn remove_module(&mut self, name: &str) -> bool {
        self.parsed.remove(name);
        let removed = self.shared.modules.borrow_mut().remove(name).is_some();
        if removed {
            self.shared.types.borrow_mut().remove_module(name);
            self.shared.link_epoch.set(self.shared.link_epoch.get() + 1);
        }
        removed
    }

    /// The id of module `name`.
    pub fn module_id(&self, name: &str) -> Option<ModuleId> {
        self.ids.get(name).copied()
    }

    /// The names of the modules.
    pub fn module_names(&self) -> Vec<String> {
        self.shared
            .modules
            .borrow()
            .keys()
            .map(|k| k.to_string())
            .collect()
    }

    /// The declared types of every module.
    pub fn with_types<T>(&self, f: impl FnOnce(&TypeRegistry) -> T) -> T {
        f(&self.shared.types.borrow())
    }

    /// Carries a value built from an older version of a declared struct over to the newest
    /// version, field by field by name (see [`TypeRegistry::migrate_value`]).
    pub fn migrate_value(&self, value: &HotVal) -> HotVal {
        self.shared.types.borrow().migrate_value(value)
    }

    /// The errors of closures that failed in callbacks since the last call, oldest first.
    pub fn take_callback_errors(&self) -> Vec<HotDiagnostic> {
        std::mem::take(&mut *self.shared.errors.borrow_mut())
    }

    /// Compiles every function of `module` now instead of at its first call, and returns how
    /// many there are, or every function that cannot run (unsupported syntax, or too large) and
    /// every `use` that does not resolve, with its location. Upserting never fails for those: a
    /// function that cannot run only fails when it is called, and a `use` of a module that is
    /// not loaded yet resolves once that module is upserted.
    pub fn compile_all(&self, module: &str) -> Result<usize, Vec<HotDiagnostic>> {
        let m = self.module(module).map_err(|d| vec![d])?;
        let mut errors = Vec::new();
        let mut count = 0;
        let mut fns: Vec<_> = m.scope.all_fns().collect();
        fns.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, f) in fns {
            count += 1;
            let res = match f {
                Ok(ir) => m.proto(ir).map(|_| ()),
                Err(why) => Err(HotDiagnostic {
                    file: m.file.to_path_buf(),
                    line: why.span.line,
                    col: why.span.col,
                    message: format!("`{name}` cannot run: {}", why.reason),
                    hint: None,
                }),
            };
            if let Err(d) = res {
                errors.push(d);
            }
        }
        let imports = self.shared.types.borrow().names().import_errors(module);
        for (at, message) in imports {
            errors.push(HotDiagnostic {
                file: m.file.to_path_buf(),
                line: at.line,
                col: at.col,
                message,
                hint: None,
            });
        }
        if errors.is_empty() {
            Ok(count)
        } else {
            Err(errors)
        }
    }

    /// A readable listing of the bytecode of function `fn_name` (`name` or `Type::name`) of
    /// `module`.
    pub fn disassemble(&self, module: &str, fn_name: &str) -> Result<String, HotDiagnostic> {
        let m = self.module(module)?;
        m.disassemble(fn_name)
            .unwrap_or_else(|| Err(self.missing(module, fn_name)))
    }

    fn module(&self, name: &str) -> Result<Rc<VmModule>, HotDiagnostic> {
        self.shared
            .modules
            .borrow()
            .get(name)
            .cloned()
            .ok_or_else(|| HotDiagnostic {
                file: PathBuf::from(format!("{name}.rs")),
                line: 1,
                col: 1,
                message: format!("no module `{name}`"),
                hint: None,
            })
    }

    fn missing(&self, module: &str, fn_name: &str) -> HotDiagnostic {
        HotDiagnostic {
            file: PathBuf::from(format!("{module}.rs")),
            line: 1,
            col: 1,
            message: format!("no function `{fn_name}` in module `{module}`"),
            hint: None,
        }
    }

    /// Runs function `fn_name` (`name` or `Type::name`) of `module` with `args` as one render
    /// pass and returns its value.
    #[allow(clippy::too_many_arguments)]
    pub fn call<B: UiBackend>(
        &self,
        backend: &B,
        module: &str,
        fn_name: &str,
        args: Vec<RtVal<B>>,
        slots: Option<&mut HotSlots<B::Element>>,
        window: Option<&mut B::Window>,
        cx: &mut B::Cx,
    ) -> Result<RtVal<B>, HotDiagnostic> {
        let m = self.module(module)?;
        let segs: Vec<String> = fn_name.split("::").map(str::to_string).collect();
        let ir = match m.scope.resolve_fn(&segs) {
            Some(Ok(ir)) => ir.clone(),
            Some(Err(why)) => {
                return Err(HotDiagnostic {
                    file: m.file.to_path_buf(),
                    line: why.span.line,
                    col: why.span.col,
                    message: format!("`{fn_name}` cannot run: {}", why.reason),
                    hint: None,
                })
            }
            None => return Err(self.missing(module, fn_name)),
        };
        crate::vm::run_fn(backend, &m, &ir, args, slots, window, cx)
    }

    /// Runs `#[hot_ui]` function `ir` of a watched file's `scope` as one render pass.
    #[cfg(feature = "dev")]
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn run_scoped<B: UiBackend>(
        &self,
        backend: &B,
        scope: &Arc<FileScope>,
        ir: &Arc<crate::ir::HotFnIr>,
        args: Vec<RtVal<B>>,
        slots: Option<&mut HotSlots<B::Element>>,
        window: Option<&mut B::Window>,
        cx: &mut B::Cx,
    ) -> Result<RtVal<B>, HotDiagnostic> {
        let m = module_for_scope(&self.shared, scope);
        crate::vm::run_fn(backend, &m, ir, args, slots, window, cx)
    }

    /// Like [`HotEngine::call`], then turns the value into the backend's element.
    #[allow(clippy::too_many_arguments)]
    pub fn render<B: UiBackend>(
        &self,
        backend: &B,
        module: &str,
        fn_name: &str,
        args: Vec<RtVal<B>>,
        slots: Option<&mut HotSlots<B::Element>>,
        mut window: Option<&mut B::Window>,
        cx: &mut B::Cx,
    ) -> Result<B::Element, HotDiagnostic> {
        let v = self.call(
            backend,
            module,
            fn_name,
            args,
            slots,
            window.as_deref_mut(),
            cx,
        )?;
        let mut ctx = Ctx {
            window,
            cx,
            backend,
        };
        backend
            .into_element(v, &mut ctx)
            .map_err(|msg| HotDiagnostic {
                file: PathBuf::from(format!("{module}.rs")),
                line: 1,
                col: 1,
                message: msg,
                hint: None,
            })
    }
}

/// Makes `scope` the current version of module `name`: its types are declared (a changed
/// declaration gets a new type id, a removed one is forgotten), then the module replaces the
/// previous version, which stays alive for as long as closures created from it do.
///
/// The one place a module version becomes current, for embedded engines and for the registry.
pub(crate) fn install(
    shared: &Rc<EngineShared>,
    name: &str,
    scope: Arc<FileScope>,
) -> Rc<VmModule> {
    {
        let mut types = shared.types.borrow_mut();
        for old in types.names_in(name) {
            if !scope.types().iter().any(|d| *d.name == *old) {
                types.remove(name, &old);
            }
        }
        types.clear_aliases(name);
        for (alias, hint) in scope.aliases() {
            types.declare_alias_hint(name, alias, hint.clone());
        }
        for decl in scope.types() {
            types.declare_decl(name, decl);
        }
        types.set_names(
            name,
            crate::resolve::ModuleNames::of_scope(&scope),
            scope.assoc_names().map(str::to_string).collect(),
        );
    }
    let rc_name: Rc<str> = Rc::from(name);
    let module = Rc::new(VmModule::new(rc_name.clone(), scope, shared));
    shared.modules.borrow_mut().insert(rc_name, module.clone());
    shared.link_epoch.set(shared.link_epoch.get() + 1);
    module
}

/// The module version of a watched file's `scope`: the current version when `scope` is the
/// newest this engine has seen of that file (installing it if it is new), otherwise the older
/// version (a view's last-known-good one) it was, kept while it is in use.
#[cfg(feature = "dev")]
pub(crate) fn module_for_scope(shared: &Rc<EngineShared>, scope: &Arc<FileScope>) -> Rc<VmModule> {
    let name = scope.path().display().to_string();
    let current = shared.modules.borrow().get(name.as_str()).cloned();
    if let Some(m) = &current {
        if Arc::ptr_eq(&m.scope, scope) {
            return m.clone();
        }
    }
    let key = Arc::as_ptr(scope) as usize;
    if let Some(m) = shared.versions.borrow().get(&key) {
        return m.clone();
    }
    let newer = current
        .as_ref()
        .is_none_or(|m| scope.version() > m.scope.version());
    let module = if newer {
        install(shared, &name, scope.clone())
    } else {
        Rc::new(VmModule::new(
            Rc::from(name.as_str()),
            scope.clone(),
            shared,
        ))
    };
    let mut versions = shared.versions.borrow_mut();
    // Only the registry (and this map) can hold a scope; closures hold their module instead.
    versions.retain(|_, m| Arc::strong_count(&m.scope) > 1);
    if let Some(old) = current.filter(|_| newer) {
        versions.insert(Arc::as_ptr(&old.scope) as usize, old);
    }
    if !newer {
        versions.insert(key, module.clone());
    }
    module
}

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::*;
    use std::path::Path;

    fn scope(src: &str) -> Arc<FileScope> {
        let (scope, errors) = crate::lower::lower_file_scope(Path::new("w.rs"), src).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        Arc::new(scope)
    }

    #[test]
    fn watched_file_versions_are_installed_in_order_and_released_with_their_scope() {
        let engine = HotEngine::for_registry();
        let src = |n: u32| format!("struct S{n} {{ a: i64 }}\n#[hot_ui] fn v() -> i64 {{ {n} }}");
        let one = scope(&src(1));
        let two = scope(&src(2));
        let m2 = module_for_scope(&engine.shared, &two);
        // The older version runs as itself and does not replace the newer one.
        let m1 = module_for_scope(&engine.shared, &one);
        assert!(Arc::ptr_eq(&m1.scope, &one));
        let current = engine.shared.modules.borrow().get("w.rs").cloned().unwrap();
        assert!(Rc::ptr_eq(&current, &m2));
        assert!(engine.shared.types.borrow().lookup("w.rs", "S2").is_some());
        assert!(engine.shared.types.borrow().lookup("w.rs", "S1").is_none());
        // Asking again reuses the compiled version.
        assert!(Rc::ptr_eq(&module_for_scope(&engine.shared, &one), &m1));
        // A newer scope replaces the current one; the version the registry let go of is dropped.
        drop((m1, one));
        let three = scope(&src(3));
        module_for_scope(&engine.shared, &three);
        let versions = engine.shared.versions.borrow();
        assert_eq!(
            versions.len(),
            1,
            "only the replaced version, which `two` still holds"
        );
        assert!(versions.values().all(|m| Arc::ptr_eq(&m.scope, &two)));
    }
}
