//! The compiler: Rust source in, bytecode for the [`crate::vm`] out.
//!
//! Source is parsed with `syn` and its items lowered to a spanned syntax tree (the same front end
//! the `#[hot_ui]` registry reads for watched files, so both report the same syntax and "not
//! supported" diagnostics). The code generator then turns each function into a
//! prototype: 32-bit instruction words ([`crate::vm::op`]), a constant pool, descriptor tables
//! for calls, methods, fields (each field read with an inline-cache slot), struct literals,
//! format strings and patterns, and a compact table from instruction to source line and column.
//!
//! Locals live in dense frame slots; a closure lists the slots it captures. Functions are compiled
//! lazily, on their first call, so a function that does not compile fails only when something
//! calls it and the rest of the module keeps working.
//!
//! [`CompileConfig::sandboxed`] refuses code that reaches outside the interpreter (`unsafe`,
//! `extern` blocks, raw pointers, `env!` and `include_*!`, output macros without an output sink,
//! and paths into `std::fs`, `std::process`, `std::net`, `std::env`, `std::io`, `std::os`,
//! `std::thread` and the clock) with the span of each use.

pub(crate) mod alias;
pub(crate) mod codegen;
mod sandbox;

use std::cell::RefCell;
use std::fmt;
use std::path::Path;
use std::rc::Rc;

use crate::diag::{HotDiagnostic, Span};
use crate::fmtspec::FmtPiece;
use crate::value::{HotVal, StructShape};

pub use sandbox::sandbox_violations;
pub(crate) use sandbox::{sandbox_item_violations, sandbox_output_violations};

/// How source is compiled.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct CompileConfig {
    /// Refuse code that reaches outside the interpreter (see the module docs).
    pub sandboxed: bool,
}

impl CompileConfig {
    /// The sandboxed configuration.
    pub fn sandboxed() -> Self {
        CompileConfig { sandboxed: true }
    }
}

/// A compile error with its place in the source.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct CompileDiag {
    /// The module (or file) the error is in.
    pub module: String,
    /// 1-based line.
    pub line: u32,
    /// 1-based column.
    pub column: u32,
    /// What is wrong.
    pub message: String,
    /// How to fix it, when there is a suggestion.
    pub hint: Option<String>,
}

impl CompileDiag {
    /// A diagnostic at `span` of `module`.
    pub fn at(module: &str, span: Span, message: impl Into<String>) -> Self {
        CompileDiag {
            module: module.to_string(),
            line: span.line,
            column: span.col,
            message: message.into(),
            hint: None,
        }
    }

    /// The same error as a [`HotDiagnostic`] in `file`.
    pub fn to_hot(&self, file: &Path) -> HotDiagnostic {
        HotDiagnostic {
            file: file.to_path_buf(),
            line: self.line,
            col: self.column,
            message: self.message.clone(),
            hint: self.hint.clone(),
        }
    }
}

impl From<&HotDiagnostic> for CompileDiag {
    fn from(d: &HotDiagnostic) -> Self {
        CompileDiag {
            module: d.file.display().to_string(),
            line: d.line,
            column: d.col,
            message: d.message.clone(),
            hint: d.hint.clone(),
        }
    }
}

impl fmt::Display for CompileDiag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}:{}: {}",
            self.module, self.line, self.column, self.message
        )?;
        if let Some(h) = &self.hint {
            write!(f, " ({h})")?;
        }
        Ok(())
    }
}

/// A compiled function, closure body or const initializer.
pub(crate) struct Proto {
    pub name: Rc<str>,
    pub code: Vec<u32>,
    /// `(first pc, span)` runs, in pc order.
    pub lines: Vec<(u32, Span)>,
    /// The span of every instruction, by pc (from `lines`).
    pub spans: Box<[Span]>,
    pub consts: Vec<HotVal>,
    pub strs: Vec<Rc<str>>,
    pub paths: Vec<Rc<[String]>>,
    /// For each path, where the host answered it last (see [`RouteCache`]).
    pub path_routes: Vec<RouteCache>,
    pub calls: Vec<CallDesc>,
    pub methods: Vec<MethodDesc>,
    pub fields: Vec<FieldDesc>,
    pub structs: Vec<StructDesc>,
    pub formats: Vec<FormatDesc>,
    pub pats: Vec<Pat>,
    pub protos: Vec<Rc<Proto>>,
    /// Runs of builder calls with constant arguments, for [`crate::vm::op::Op::StyleRun`].
    pub style_runs: Vec<StyleRun>,
    /// Places changed in place by a method (`o.lines[i].tags.push(t)`).
    pub places: Vec<PlaceDesc>,
    /// The `&mut` arguments of calls, handed to a host callee as places
    /// ([`crate::vm::op::Op::MutWrap`]).
    pub mut_args: Vec<Box<[MutArg]>>,
    /// The name of each slot, for diagnostics.
    pub slot_names: Vec<Rc<str>>,
    pub nslots: u16,
    pub nparams: u16,
    /// Closures: the enclosing frame's slots captured, copied into slots
    /// `nparams..nparams + captures.len()` on every call.
    pub captures: Vec<u16>,
    /// Closures: for each capture, whether the closure shares the enclosing frame's cell of the
    /// local (a closure without `move` capturing a local kept in a cell) instead of copying it.
    pub capture_shared: Vec<bool>,
    /// Closures: for each capture it copies, whether the closure keeps its copy in a cell of
    /// its own, so what a call changes (a `move` closure's counter) is there on the next call.
    pub capture_owned: Vec<bool>,
    /// A `move` closure: copying the closure copies what it captured with it.
    pub moves: bool,
    /// Closures: for each capture, whether it is a capture of a local that is a place when its
    /// call gave one (an untyped closure parameter): shared with the enclosing frame when it is.
    pub capture_maybe: Vec<bool>,
    /// Functions: which parameters are `&mut` values written back to the caller.
    pub param_mut_ref: Vec<bool>,
    /// The calls of a closure value ([`Op::CallValue`]): for each argument, the local a `&mut`
    /// parameter writes back to.
    pub value_calls: Vec<Box<[Option<u16>]>>,
    /// The values [`crate::vm::op::Op::IsBuiltin`] looks at: a local, and the fields (`[]` for
    /// a list element) below it.
    pub probes: Vec<(u16, Box<[Rc<str>]>)>,
    /// Closures: the slot of the first parameter when it is a plain name.
    pub first_param_slot: Option<u16>,
    /// The body of an `async` block (or `async fn`, or `async` closure): a value of it is a
    /// future, run by `.await`, never called.
    pub is_async: bool,
    pub span: Span,
}

impl Proto {
    /// The span of the instruction at `pc`.
    #[inline]
    pub fn span_at(&self, pc: usize) -> Span {
        match self.spans.get(pc) {
            Some(s) => *s,
            None => self.span_by_runs(pc),
        }
    }

    /// The span of the instruction at `pc`, from the runs in `lines`.
    pub fn span_by_runs(&self, pc: usize) -> Span {
        let ix = self
            .lines
            .partition_point(|(start, _)| (*start as usize) <= pc);
        if ix == 0 {
            self.span
        } else {
            self.lines[ix - 1].1
        }
    }

    /// A human-readable listing of the code (and of nested closures).
    pub fn disassemble(&self) -> String {
        let mut out = format!(
            "fn {} (params {}, slots {}, consts {})\n",
            self.name,
            self.nparams,
            self.nslots,
            self.consts.len()
        );
        out.push_str(&crate::vm::op::disassemble(&self.code, &|pc| {
            let s = self.span_at(pc);
            (s.line, s.col)
        }));
        for (i, c) in self.consts.iter().enumerate() {
            out.push_str(&format!("  const {i}: {c:?}\n"));
        }
        for p in &self.protos {
            out.push_str(&p.disassemble());
        }
        out
    }
}

/// A call to a path: `f(..)`, `Type::new(..)`, `Some(..)`.
/// In an argument's local (`CallDesc::arg_locals`): the local is a place only when its frame was
/// given one on this call (an untyped closure parameter passed on bare); a value otherwise,
/// which the call never writes back.
pub(crate) const IF_PLACE: u16 = 0x8000;

pub(crate) struct CallDesc {
    pub path: Rc<[String]>,
    /// The local of the same name (a closure in a variable).
    pub local: Option<u16>,
    /// For each argument, the caller's local it names (`&mut total`), for `&mut` write-back.
    pub arg_locals: Vec<Option<u16>>,
    /// The path cannot name a builtin (`Some`, `String::from`, ..) or a core constructor
    /// (`div`, `px`, ..), so a closure in a local or a function of the module is called with its
    /// arguments left on the stack.
    pub direct: bool,
    /// The function of the module this call resolved to last time (the module's scope never
    /// changes, so neither does the answer).
    pub target: std::cell::RefCell<std::rc::Weak<Proto>>,
    /// The path is a core constructor (`div`, `px`, ..) and no local shares its name, so unless
    /// the host table has a function for it, the backend's function is called.
    pub core_ctor: bool,
    /// The [`crate::HostTable::stamp`] of the last host table seen to have no function for the
    /// path (by [`crate::HostTable::function`] for a core constructor, by
    /// [`crate::HostTable::exact_function`] otherwise), with the generation of the outside
    /// filter that lookup ran under; 0 before the first lookup.
    pub host_absent: std::cell::Cell<(u64, u64)>,
    /// The generation of the outside filter that allowed the backend's function for a core
    /// constructor (0: not asked yet).
    pub outside_ok: std::cell::Cell<u64>,
    /// The link epoch (plus one) at which nothing in the engine answered this path, so the
    /// host's answer is taken without resolving it again.
    pub engine_absent: std::cell::Cell<u64>,
    /// The backend's [`crate::UiBackend::fn_id`] for the path, asked once per backend type.
    pub id: BackendId,
    /// For a name imported from outside the engine: the path the backend's function is asked
    /// at, as chosen at a link epoch (plus one) for a backend type.
    /// Where the host answered the call last, when nothing in the engine did.
    pub route: RouteCache,
    #[allow(clippy::type_complexity)]
    pub backend_path: std::cell::RefCell<Option<(u64, std::any::TypeId, Option<Rc<[String]>>)>>,
}

/// What a call site or path remembers of the host's answer: valid for one link epoch, host
/// table stamp, outside filter generation and backend type ([`RouteKey`]), during which the
/// engine's names, the host table and the filter all answer the same.
#[derive(Default)]
pub(crate) struct RouteCache(std::cell::RefCell<Option<(RouteKey, Rc<dyn std::any::Any>)>>);

/// (link epoch plus one, host table stamp, outside filter generation, backend type).
pub(crate) type RouteKey = (u64, u64, u64, std::any::TypeId);

impl RouteCache {
    /// The route remembered under `key`.
    #[inline]
    pub(crate) fn get(&self, key: RouteKey) -> Option<Rc<dyn std::any::Any>> {
        match &*self.0.borrow() {
            Some((k, r)) if *k == key => Some(r.clone()),
            _ => None,
        }
    }

    /// Remembers `route` under `key`.
    pub(crate) fn set(&self, key: RouteKey, route: Rc<dyn std::any::Any>) {
        *self.0.borrow_mut() = Some((key, route));
    }
}

/// A backend's number for a name ([`crate::UiBackend::method_id`],
/// [`crate::UiBackend::fn_id`]), remembered at a call site for the backend type that answered.
#[derive(Default)]
pub(crate) struct BackendId(std::cell::Cell<Option<(std::any::TypeId, Option<u32>)>>);

impl BackendId {
    /// The id for backend type `B`, asking `resolve` the first time (and again whenever a
    /// different backend type runs the code).
    #[inline]
    pub(crate) fn get<B: 'static>(&self, resolve: impl FnOnce() -> Option<u32>) -> Option<u32> {
        let ty = std::any::TypeId::of::<B>();
        match self.0.get() {
            Some((t, id)) if t == ty => id,
            _ => {
                let id = resolve();
                self.0.set(Some((ty, id)));
                id
            }
        }
    }
}

/// Whether a one-segment call path is a core constructor: called on the backend even when a
/// module function of the same name exists.
pub(crate) fn is_core_ctor(path: &[String]) -> bool {
    matches!(
        path,
        [one] if matches!(
            one.as_str(),
            "div" | "v_flex" | "h_flex" | "px" | "rems" | "relative" | "rgb" | "rgba"
                | "hsla" | "size" | "point"
        )
    )
}

/// Whether a call path may name a builtin call or a core constructor, which take their
/// arguments as a list.
fn may_be_builtin(path: &[String]) -> bool {
    let last = path.last().map(String::as_str).unwrap_or("");
    matches!(last, "Some" | "Ok" | "Err" | "new" | "from" | "default") || is_core_ctor(path)
}

impl CallDesc {
    pub(crate) fn new(
        path: Rc<[String]>,
        local: Option<u16>,
        arg_locals: Vec<Option<u16>>,
    ) -> Self {
        CallDesc {
            direct: !may_be_builtin(&path),
            core_ctor: local.is_none() && is_core_ctor(&path),
            path,
            local,
            arg_locals,
            target: Default::default(),
            host_absent: Default::default(),
            outside_ok: Default::default(),
            engine_absent: Default::default(),
            backend_path: Default::default(),
            route: Default::default(),
            id: BackendId::default(),
        }
    }
}

/// A place a method changes in place: a local, then the fields and list elements below it
/// (`o.lines[i].tags`). [`crate::vm::op::Op::TakePlace`] moves its value into `held`, the
/// method changes it there as it changes a local, and [`crate::vm::op::Op::PutPlace`] moves it
/// back.
pub(crate) struct PlaceDesc {
    /// The local the place starts at.
    pub root: u16,
    /// The way down from the local.
    pub steps: Box<[PlaceStep]>,
    /// The slot holding the value while the method runs.
    pub held: u16,
    /// For a reference passed to a call: the slot keeping the value as it was passed, to tell
    /// whether the callee changed it.
    pub orig: u16,
    /// The place as written, for diagnostics (`o.lines[..].tags`).
    pub text: Rc<str>,
}

/// A `&mut` argument of a call: which argument, and the place it is.
pub(crate) struct MutArg {
    /// The argument's position.
    pub at: u8,
    pub to: MutTo,
}

/// Where a `&mut` argument points.
pub(crate) enum MutTo {
    /// A local (`&mut total`, `&mut *p`).
    Local(u16),
    /// A place below a local, held for the call ([`PlaceDesc`] by index).
    Place(u32),
    /// A temporary (`&mut 5`, `&mut x.clone()`): writes go nowhere.
    Temp,
    /// A closure parameter passed on as it is (`|v| ui.text(v)`): a place, written back to the
    /// parameter, only when the closure was given a place for it.
    IfPlace(u16),
}

/// One step down a [`PlaceDesc`].
pub(crate) enum PlaceStep {
    /// A field, or a tuple index, with the [`FieldDesc`] that reads it.
    Field(Rc<str>, u32),
    /// A list element, at the index held in this slot (evaluated once, before the arguments).
    Index(u16),
}

/// A method call.
pub(crate) struct MethodDesc {
    pub name: Rc<str>,
    pub turbofish: Option<Rc<str>>,
    /// A mutating method (`push`, `pop`, ..) on this local.
    pub mut_local: Option<u16>,
    /// The local the receiver is (`m.bump()`, `(*m).bump()`), when it is one: a declared
    /// `&mut self` method writes its receiver back there.
    pub recv_local: Option<u16>,
    /// The receiver is a value of its own (`s.clone().grow(1)`, `S::new().grow(1)`): what a
    /// method changes in it is dropped with it, as in Rust.
    pub recv_temp: bool,
    /// By its name and argument count, `Option::take`, `replace` or `insert`: on an `Option` it
    /// writes the option back to `recv_local`.
    pub option_edit: bool,
    /// On an element, the backend may apply it in place (every method but the ones the VM runs
    /// itself: `when`, `when_some`, `when_none`, `map`).
    pub node_in_place: bool,
    /// For a method declared in interpreted code: the caller's slot each `&mut` parameter writes
    /// back to, the receiver first (`mut_local`, else `recv_local`), then the arguments.
    pub back: Box<[Option<u16>]>,
    /// The backend's [`crate::UiBackend::method_id`] for the name, asked once per backend type.
    pub id: BackendId,
    /// The generation of the outside filter that allowed the name as an element method (0: not
    /// asked yet).
    pub outside_ok: std::cell::Cell<u64>,
}

/// The calls of a run of builder calls with literal arguments, from one call to the end of the
/// run (style fusion: see [`crate::UiBackend::style_op`]).
pub(crate) struct StyleRun {
    pub calls: Vec<StyleRunCall>,
    /// What the backend type that ran this last folds, under which generation of the outside
    /// filter: the batch, the position after its last call and how many calls it holds; `None`
    /// inside when it folds fewer than two.
    #[allow(clippy::type_complexity)]
    pub folded: std::cell::RefCell<Option<(std::any::TypeId, u64, Option<FoldedRun>)>>,
}

/// One call of a [`StyleRun`].
pub(crate) struct StyleRunCall {
    /// The call's [`MethodDesc`].
    pub method: u32,
    pub args: Box<[HotVal]>,
    /// The position after the call's instruction.
    pub end: u32,
}

/// The calls a backend folds at the start of a [`StyleRun`].
pub(crate) struct FoldedRun {
    pub batch: crate::args::StyleBatch,
    pub end: u32,
    pub calls: u32,
}

/// A field read or write.
pub(crate) struct FieldDesc {
    pub name: Rc<str>,
    /// The local written by a field assignment.
    pub local: Option<u16>,
    /// The shape and slot the field has on the statically known receiver type.
    pub known: Option<(Rc<StructShape>, usize)>,
    /// Inline cache: the last shape seen here and the field's slot in it.
    pub ic: RefCell<Option<(Rc<StructShape>, usize)>>,
}

/// A struct literal.
pub(crate) struct StructDesc {
    pub path: Rc<[String]>,
    pub fields: Vec<(Rc<str>, Span)>,
    pub has_rest: bool,
    /// The declared type the literal builds, when the module declares it.
    pub shape: Option<Rc<StructShape>>,
    pub type_default: Option<HotVal>,
    /// What the path names, as of a link epoch (see [`crate::vm::link::struct_link`]).
    pub link: std::cell::RefCell<Option<(u64, crate::vm::link::TypeLink)>>,
}

/// Where a `{name}` placeholder reads its value.
pub(crate) enum NameRef {
    Named(usize),
    Local(u16),
    Global(Rc<[String]>),
}

/// A `format!`-style macro call.
pub(crate) struct FormatDesc {
    pub mac: Rc<str>,
    pub pieces: Vec<FmtPiece>,
    pub npos: usize,
    pub nnamed: usize,
    /// For each `FmtRef::Name` placeholder in order of appearance.
    pub names: Vec<NameRef>,
}

/// A compiled pattern: like the source pattern, with bindings resolved to slots.
#[derive(Clone, Debug)]
pub(crate) enum Pat {
    Wild,
    Bind(u16, Option<Box<Pat>>),
    /// A name that is a const of the module: compares.
    Const(Rc<[String]>),
    /// A capitalized name that a `use` may bring in as a unit variant, unit struct or const
    /// (`use Status::*;` then `Open =>`): compares when it names one now, binds otherwise.
    BindOrPath(u16, Rc<[String]>),
    Lit(HotVal),
    Range(Option<HotVal>, Option<HotVal>, bool),
    Tuple(Vec<Pat>),
    Slice(Vec<Pat>),
    Rest,
    Or(Vec<Pat>),
    Path(Rc<[String]>),
    TupleStruct(Rc<[String]>, Vec<Pat>),
    Struct(Rc<[String]>, Vec<(Rc<str>, Pat)>),
}
