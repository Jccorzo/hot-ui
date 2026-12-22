//! Code generation: one lowered function, closure or const initializer into a [`Proto`].

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use super::{
    CallDesc, FieldDesc, FormatDesc, MethodDesc, MutArg, MutTo, NameRef, Pat, PlaceDesc, PlaceStep,
    Proto, StructDesc, StyleRun, StyleRunCall,
};
use crate::diag::{HotDiagnostic, Span};
use crate::fmtspec::{FmtPiece, FmtRef};
use crate::ir::*;
use crate::scope::FileScope;
use crate::types::TypeRegistry;
use crate::value::{HotVal, StructShape};
use crate::vm::op::{abx, Op};

type R<T> = Result<T, HotDiagnostic>;

/// The most instructions one function compiles to: jump targets have 23 bits (16 in `bx`, 7 in
/// `a` above its flag bit).
pub(crate) const MAX_INSTRUCTIONS: usize = 1 << 23;

/// What code generation reads besides the function: the module's items and declared types.
pub(crate) struct ModuleCtx<'a> {
    pub scope: &'a FileScope,
    pub file: &'a Path,
    /// The module's name among the declared types, when the module has declared types.
    pub types: Option<(&'a TypeRegistry, &'a str)>,
    /// Whether some module of the engine declares an associated function of this name (which may
    /// be called as a method on a value of a declared type).
    pub declared: &'a dyn Fn(&str) -> bool,
}

/// Compiles a function of the module.
pub(crate) fn compile_fn(ctx: &ModuleCtx<'_>, ir: &HotFnIr) -> R<Proto> {
    let mut g = Gen::new(ctx, Rc::from(ir.name.as_str()), ir.span);
    let rewritten = super::alias::rewrite_fn(&ir.params, &ir.body, &|m| g.may_be_declared(m));
    let body = ExprIr {
        kind: ExprKind::Block(rewritten.clone()),
        span: ir.span,
    };
    let mut_names: Vec<&str> = ir
        .params
        .iter()
        .filter(|p| p.by_mut_ref)
        .map(|p| p.name.as_str())
        .collect();
    // A `move` closure capturing an untyped closure parameter moves the `&mut` it may be.
    let mut closure_names = std::collections::BTreeSet::new();
    crate::ir::visit_expr(&body, &mut |e| {
        if let ExprKind::Closure { params, .. } = &e.kind {
            for p in params.iter() {
                if let PatIr::Ident { name, sub: None } = p {
                    closure_names.insert(name.clone());
                }
            }
        }
    });
    let refs: Vec<&str> = mut_names
        .iter()
        .copied()
        .chain(closure_names.iter().map(String::as_str))
        .collect();
    g.cells = Rc::new(shared_locals(&body, &refs, ctx.declared));
    g.flush_calls = hands_out_places(&body) || passes_on(&body, &mut_names);
    g.scopes.push(Vec::new());
    for p in &ir.params {
        let slot = g.new_slot(&p.name)?;
        if p.by_mut_ref {
            g.mut_params.push(slot);
            g.ref_slots.push(slot);
        }
        if p.name != "_" {
            g.scopes
                .last_mut()
                .unwrap()
                .push((p.name.clone(), slot, None));
            g.mark_cell(&p.name, slot);
        }
        g.param_mut_ref.push(p.by_mut_ref);
    }
    g.nparams = ir.params.len() as u16;
    g.make_cells(ir.span)?;
    g.block(&rewritten)?;
    g.emit(Op::Return, 0, 0, ir.span)?;
    g.finish()
}

/// Compiles a const initializer as a function without parameters.
pub(crate) fn compile_const(ctx: &ModuleCtx<'_>, key: &str, expr: &ExprIr) -> R<Proto> {
    let mut g = Gen::new(ctx, Rc::from(key), expr.span);
    g.cells = Rc::new(shared_locals(expr, &[], ctx.declared));
    g.flush_calls = hands_out_places(expr);
    g.scopes.push(Vec::new());
    g.expr(expr)?;
    g.emit(Op::Return, 0, 0, expr.span)?;
    g.finish()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum LoopKind {
    Loop,
    While,
    For,
}

struct LoopCtx {
    kind: LoopKind,
    /// Stack depth when the loop started (the loop's value goes on top of it).
    depth: i32,
    continue_to: usize,
    breaks: Vec<usize>,
    /// A loop over the elements of a place (`for row in &mut rows`): what puts the element
    /// back, and what moves to the next one, run on every way out of an iteration.
    put_back: Option<Rc<PutBack>>,
    /// Its label (`'outer: for ..`), without the `'`.
    label: Option<String>,
}

/// How a `&mut` loop puts its element back and moves on.
struct PutBack {
    put: BlockIr,
    next: BlockIr,
    /// The scopes the two are compiled in (the element's): what the body binds is not seen.
    scopes: usize,
}

type Binding = (String, u16, Option<Rc<StructShape>>);

/// How the read of a variable, a field or an element takes a closure value that has state of its
/// own (a `move` closure's counter): the `a` operand of the read's instruction.
#[derive(Clone, Copy, Default)]
#[repr(u8)]
pub(crate) enum Taken {
    /// As a value: a copy, with a copy of the state (`let b = a`, `run(a)`).
    #[default]
    Value,
    /// By reference (`&mut a`): the same state, also when the reference is passed on.
    Ref,
    /// Where it is (`v[0]()`, the receiver of `.iter_mut()`, the base of a field).
    Place,
}

struct Gen<'c, 'a> {
    ctx: &'c ModuleCtx<'a>,
    name: Rc<str>,
    span: Span,
    code: Vec<u32>,
    lines: Vec<(u32, Span)>,
    consts: Vec<HotVal>,
    strs: Vec<Rc<str>>,
    paths: Vec<Rc<[String]>>,
    calls: Vec<CallDesc>,
    methods: Vec<MethodDesc>,
    fields: Vec<FieldDesc>,
    structs: Vec<StructDesc>,
    formats: Vec<FormatDesc>,
    pats: Vec<Pat>,
    protos: Vec<Rc<Proto>>,
    style_runs: Vec<StyleRun>,
    places: Vec<PlaceDesc>,
    mut_args: Vec<Box<[MutArg]>>,
    slot_names: Vec<Rc<str>>,
    /// Which slots are locals shared with closures (kept in a cell), by slot.
    slot_cell: Vec<bool>,
    /// The names of the locals that closures share with their function (see
    /// [`shared_locals`]); a binding of one of them is kept in a cell.
    cells: Rc<std::collections::HashSet<String>>,
    /// Slots bound since the last [`Gen::make_cells`] that get a cell there.
    new_cells: Vec<u16>,
    /// The code hands `&mut` places to calls: every call is followed by [`Op::Flush`].
    flush_calls: bool,
    /// Parameters declared `&mut T`: passed on as they are (`bump(n)`), they are places.
    mut_params: Vec<u16>,
    /// Locals that are `&mut` references: the `&mut T` parameters, and closure captures of
    /// them. A `move` closure moves the reference, so it shares them as a closure without
    /// `move` does.
    ref_slots: Vec<u16>,
    /// The closure's plain parameters: passed on as they are, places when the closure was given
    /// places for them ([`MutTo::IfPlace`]).
    closure_params: Vec<u16>,
    /// Locals that are a place when the call gave one, known at run time: an untyped closure
    /// parameter (`|v| ..` called with `&mut x`), or a closure's capture of one.
    maybe_places: Vec<u16>,
    /// Locals the source gives a signed integer type (see [`crate::ir::INT_TYPE`]).
    ints: Vec<(u16, Rc<str>)>,
    /// Locals set from a length, each with the slot that tells whether the length was a built-in
    /// value's (see [`Gen::usize_flag`]).
    lens: Vec<(u16, u16)>,
    /// The `.len()` and `.count()` calls about to be compiled, by their receiver's address, that
    /// note into a slot whether the receiver is of a built-in type.
    noted: Vec<(*const ExprIr, u16)>,
    /// Closures: for each capture, whether it is a capture of a [`Gen::maybe_places`] local.
    capture_maybe: Vec<bool>,
    nparams: u16,
    captures: Vec<u16>,
    capture_shared: Vec<bool>,
    capture_owned: Vec<bool>,
    moves: bool,
    /// How the next variable, field or element read takes a closure value (see [`Taken`]).
    taken: Taken,
    param_mut_ref: Vec<bool>,
    value_calls: Vec<Box<[Option<u16>]>>,
    probes: Vec<(u16, Box<[Rc<str>]>)>,
    first_param_slot: Option<u16>,
    /// Compiling the body of an `async` block: `.await` is allowed.
    is_async: bool,
    scopes: Vec<Vec<Binding>>,
    depth: i32,
    loops: Vec<LoopCtx>,
    /// The label of the loop about to be compiled.
    next_label: Option<String>,
    /// Bindings of the current pattern start at this index of the innermost scope (an
    /// or-pattern binds the same name to the same slot in every alternative).
    pat_mark: usize,
    /// The furthest position taken as a jump target so far.
    label: usize,
}

/// What a `.collect()` builds.
enum Collect {
    /// A list.
    List,
    /// One string, the items' text joined.
    Text,
}

/// Methods that work on a local variable in place: the mutating ones, plus `len` and `is_empty`
/// (which borrow, so a list of elements stays in its variable).
pub(super) const MUT_METHODS: &[&str] = &[
    "push",
    "pop",
    "extend",
    "push_str",
    "retain",
    "sort_by_key",
    "remove",
    "insert",
    "clear",
    "truncate",
    "swap",
    "drain",
    "dedup",
    "sort",
    "sort_by",
    "reverse",
    "insert_str",
];

/// `Option::take`, `replace`, `insert`, `get_or_insert` and `get_or_insert_with`, told by their argument counts from the methods of
/// other values with these names (`iter.take(n)`, `text.replace(a, b)`, `list.insert(i, x)`).
/// They change an `Option` where it is; the value's type is known only when they run.
pub(crate) fn is_option_edit(method: &str, argc: usize) -> bool {
    matches!(
        (method, argc),
        ("take", 0)
            | (
                "replace" | "insert" | "get_or_insert" | "get_or_insert_with",
                1
            )
    )
}

impl<'c, 'a> Gen<'c, 'a> {
    fn new(ctx: &'c ModuleCtx<'a>, name: Rc<str>, span: Span) -> Self {
        Gen {
            ctx,
            name,
            span,
            code: Vec::new(),
            lines: Vec::new(),
            consts: Vec::new(),
            strs: Vec::new(),
            paths: Vec::new(),
            calls: Vec::new(),
            methods: Vec::new(),
            fields: Vec::new(),
            structs: Vec::new(),
            formats: Vec::new(),
            pats: Vec::new(),
            protos: Vec::new(),
            style_runs: Vec::new(),
            places: Vec::new(),
            mut_args: Vec::new(),
            slot_names: Vec::new(),
            slot_cell: Vec::new(),
            cells: Rc::default(),
            new_cells: Vec::new(),
            flush_calls: false,
            mut_params: Vec::new(),
            ref_slots: Vec::new(),
            closure_params: Vec::new(),
            maybe_places: Vec::new(),
            ints: Vec::new(),
            lens: Vec::new(),
            noted: Vec::new(),
            capture_maybe: Vec::new(),
            nparams: 0,
            captures: Vec::new(),
            capture_shared: Vec::new(),
            capture_owned: Vec::new(),
            moves: false,
            taken: Taken::Value,
            param_mut_ref: Vec::new(),
            value_calls: Vec::new(),
            probes: Vec::new(),
            first_param_slot: None,
            is_async: false,
            scopes: Vec::new(),
            depth: 0,
            loops: Vec::new(),
            next_label: None,
            pat_mark: 0,
            label: 0,
        }
    }

    fn finish(self) -> R<Proto> {
        if self.code.len() > MAX_INSTRUCTIONS {
            return Err(self.too_large());
        }
        let spans = (0..self.code.len())
            .map(|pc| {
                let ix = self
                    .lines
                    .partition_point(|(start, _)| (*start as usize) <= pc);
                if ix == 0 {
                    self.span
                } else {
                    self.lines[ix - 1].1
                }
            })
            .collect();
        Ok(Proto {
            name: self.name,
            code: self.code,
            lines: self.lines,
            spans,
            consts: self.consts,
            strs: self.strs,
            path_routes: self.paths.iter().map(|_| Default::default()).collect(),
            paths: self.paths,
            calls: self.calls,
            methods: self.methods,
            fields: self.fields,
            structs: self.structs,
            formats: self.formats,
            pats: self.pats,
            protos: self.protos,
            style_runs: self.style_runs,
            places: self.places,
            mut_args: self.mut_args,
            nslots: self.slot_names.len() as u16,
            slot_names: self.slot_names,
            nparams: self.nparams,
            captures: self.captures,
            capture_shared: self.capture_shared,
            capture_owned: self.capture_owned,
            moves: self.moves,
            capture_maybe: self.capture_maybe,
            param_mut_ref: self.param_mut_ref,
            value_calls: self.value_calls,
            probes: self.probes,
            first_param_slot: self.first_param_slot,
            is_async: self.is_async,
            span: self.span,
        })
    }

    fn error(&self, span: Span, msg: impl Into<String>) -> HotDiagnostic {
        HotDiagnostic {
            file: self.ctx.file.to_path_buf(),
            line: span.line,
            col: span.col,
            message: super::alias::user_names(&msg.into()).into_owned(),
            hint: None,
        }
    }

    // ---- emission ----

    fn emit(&mut self, op: Op, a: u8, x: u32, span: Span) -> R<usize> {
        if x > u16::MAX as u32 {
            self.word(abx(Op::Ext, 0, (x >> 16) as u16), span);
        }
        Ok(self.word(abx(op, a, x as u16), span))
    }

    fn word(&mut self, w: u32, span: Span) -> usize {
        let pc = self.code.len();
        if self.lines.last().is_none_or(|(_, s)| *s != span) {
            self.lines.push((pc as u32, span));
        }
        self.code.push(w);
        pc
    }

    /// Emits a jump whose target is patched later.
    fn jump(&mut self, op: Op, a: u8, span: Span) -> usize {
        self.word(abx(op, a, 0), span)
    }

    fn patch(&mut self, at: usize, target: usize) -> R<()> {
        if target > MAX_INSTRUCTIONS - 1 {
            return Err(self.too_large());
        }
        let w = self.code[at];
        let flag = u32::from(crate::vm::op::a_of(w) & 1);
        let a = flag | (((target >> 16) as u32) << 1);
        self.code[at] = (w & 0xFF) | (a << 8) | (((target & 0xFFFF) as u32) << 16);
        Ok(())
    }

    fn too_large(&self) -> HotDiagnostic {
        self.error(
            self.span,
            format!(
                "`{}` is too large to compile ({} instructions, at most {MAX_INSTRUCTIONS}); split \
                 it into smaller functions",
                self.name,
                self.code.len()
            ),
        )
    }

    /// The current position, as a jump target: the instruction emitted next must stay there.
    fn here(&mut self) -> usize {
        self.label = self.label.max(self.code.len());
        self.code.len()
    }

    /// Drops the value on top of the stack. When the value was a `Unit` just pushed (by an
    /// assignment, a block without a tail, a loop) and nothing jumps to it, the `Unit` is taken
    /// back instead of emitting `Pop` after it.
    fn discard(&mut self, span: Span) -> R<()> {
        let n = self.code.len();
        if n > 0
            && self.label < n - 1
            && crate::vm::op::op_of(self.code[n - 1]) == Op::Unit as u8
            && (n < 2 || crate::vm::op::op_of(self.code[n - 2]) != Op::Ext as u8)
        {
            self.code.pop();
            if self
                .lines
                .last()
                .is_some_and(|(at, _)| *at as usize == n - 1)
            {
                self.lines.pop();
            }
        } else {
            self.emit(Op::Pop, 0, 0, span)?;
        }
        self.depth -= 1;
        Ok(())
    }

    fn konst(&mut self, v: HotVal, span: Span) -> R<()> {
        let ix = self.consts.len() as u32;
        self.consts.push(v);
        self.emit(Op::Const, 0, ix, span)?;
        self.depth += 1;
        Ok(())
    }

    fn unit(&mut self, span: Span) -> R<()> {
        self.emit(Op::Unit, 0, 0, span)?;
        self.depth += 1;
        Ok(())
    }

    /// When `e` names a local that is a place on some calls (an untyped closure parameter), a
    /// run-time diagnostic at `e` for when it is one: `what` it would be done with copies it.
    fn fail_if_place(&mut self, e: &ExprIr, what: &str) -> R<()> {
        let Some(v) = e.as_var() else {
            return Ok(());
        };
        let Some(slot) = self.local(v).filter(|s| self.maybe_places.contains(s)) else {
            return Ok(());
        };
        let msg = format!(
            "`{v}` is a `&mut` place here (its call gave one), which cannot be {what} in a hot \
             view: change the value through `{v}` itself"
        );
        let ix = self.str_ix(&msg);
        if ix > u32::from(u16::MAX) {
            return Ok(());
        }
        self.emit(Op::FailIfPlace, 0, u32::from(slot), e.span)?;
        self.emit(Op::Fail, 0, ix, e.span)?;
        Ok(())
    }

    fn str_ix(&mut self, s: &str) -> u32 {
        self.strs.push(Rc::from(s));
        (self.strs.len() - 1) as u32
    }

    fn path_ix(&mut self, segs: &[String]) -> u32 {
        self.paths.push(Rc::from(segs));
        (self.paths.len() - 1) as u32
    }

    fn fail(&mut self, msg: &str, span: Span) -> R<()> {
        let ix = self.str_ix(msg);
        self.emit(Op::Fail, 0, ix, span)?;
        Ok(())
    }

    fn argc(&self, n: usize, span: Span) -> R<u8> {
        u8::try_from(n).map_err(|_| {
            self.error(
                span,
                format!("too many arguments in one call ({n}, at most 255)"),
            )
        })
    }

    // ---- scopes and slots ----

    fn new_slot(&mut self, name: &str) -> R<u16> {
        let n = self.slot_names.len();
        if n >= usize::from(super::IF_PLACE) {
            return Err(self.error(
                self.span,
                format!(
                    "`{}` has too many local variables (at most 32768)",
                    self.name
                ),
            ));
        }
        self.slot_names.push(Rc::from(name));
        self.slot_cell.push(false);
        Ok(n as u16)
    }

    /// Marks `slot`, just bound to `name`, as kept in a cell when closures share `name`; the
    /// cell is made at the next [`Gen::make_cells`].
    fn mark_cell(&mut self, name: &str, slot: u16) {
        if self.cells.contains(name) && !self.slot_cell[slot as usize] {
            self.slot_cell[slot as usize] = true;
            self.new_cells.push(slot);
        }
    }

    /// Whether `slot` is a local kept in a cell.
    fn is_cell(&self, slot: u16) -> bool {
        self.slot_cell[slot as usize]
    }

    /// The slots bound since the last call that get a cell, to make them later
    /// ([`Gen::emit_cells`]).
    fn take_cells(&mut self) -> Vec<u16> {
        std::mem::take(&mut self.new_cells)
    }

    /// Gives each of `slots` a new cell holding its value.
    fn emit_cells(&mut self, slots: &[u16], span: Span) -> R<()> {
        for &s in slots {
            self.emit(Op::MakeCell, 0, s as u32, span)?;
        }
        Ok(())
    }

    /// Gives the slots bound since the last call that are shared with closures their cells.
    fn make_cells(&mut self, span: Span) -> R<()> {
        let cells = self.take_cells();
        self.emit_cells(&cells, span)
    }

    /// Emits `op` (which changes local `slot` where it stands), with the local's value moved
    /// out of its cell around it when it has one.
    fn on_local(
        &mut self,
        slot: Option<u16>,
        span: Span,
        op: impl FnOnce(&mut Self) -> R<()>,
    ) -> R<()> {
        let cell = slot.filter(|s| self.is_cell(*s));
        if let Some(s) = cell {
            self.emit(Op::CellOut, 0, s as u32, span)?;
        }
        op(self)?;
        if let Some(s) = cell {
            self.emit(Op::CellIn, 0, s as u32, span)?;
        }
        Ok(())
    }

    /// After a call: what host calls wrote through handed-out places goes to those places.
    fn after_call(&mut self, span: Span) -> R<()> {
        if self.flush_calls {
            self.emit(Op::Flush, 0, 0, span)?;
        }
        Ok(())
    }

    fn lookup(&self, name: &str) -> Option<&Binding> {
        self.scopes
            .iter()
            .rev()
            .flat_map(|s| s.iter().rev())
            .find(|(n, _, _)| n == name)
    }

    fn local(&self, name: &str) -> Option<u16> {
        self.lookup(name).map(|b| b.1)
    }

    fn bind(&mut self, name: &str, shape: Option<Rc<StructShape>>) -> R<u16> {
        let mark = self.pat_mark;
        if let Some(scope) = self.scopes.last() {
            if let Some((_, slot, _)) = scope.iter().skip(mark).find(|(n, _, _)| n == name) {
                return Ok(*slot);
            }
        }
        let slot = self.new_slot(name)?;
        self.scopes
            .last_mut()
            .expect("a scope is open")
            .push((name.to_string(), slot, shape));
        self.mark_cell(name, slot);
        Ok(slot)
    }

    /// Whether an identifier pattern may be a unit variant, unit struct or const a `use`
    /// brings in: a capitalized name the module imports, or any capitalized name when the
    /// module has a glob import.
    fn may_be_imported_path(&self, name: &str) -> bool {
        name.starts_with(|c: char| c.is_ascii_uppercase())
            && (self.ctx.scope.uses().contains_key(name)
                || self.ctx.scope.imports().iter().any(|i| i.local.is_none()))
    }

    fn is_scope_const(&self, name: &str) -> bool {
        self.ctx
            .scope
            .resolve_const(std::slice::from_ref(&name.to_string()))
            .is_some()
    }

    // ---- blocks and statements ----

    fn block(&mut self, b: &BlockIr) -> R<()> {
        self.scopes.push(Vec::new());
        for stmt in &b.stmts {
            match stmt {
                StmtIr::Let { pat, init, diverge } => {
                    self.let_stmt(pat, init.as_ref(), diverge.as_deref())?
                }
                StmtIr::Expr(e) if self.int_type_mark(e) => {}
                StmtIr::Expr(e) => {
                    self.expr(e)?;
                    self.discard(e.span)?;
                }
            }
        }
        match &b.tail {
            Some(t) => self.expr(t)?,
            None => self.unit(self.span_of_block(b))?,
        }
        self.scopes.pop();
        Ok(())
    }

    /// Keeps what `e` says when it is a mark ([`crate::ir::INT_TYPE`]).
    fn int_type_mark(&mut self, e: &ExprIr) -> bool {
        let ExprKind::Call { func, args } = &e.kind else {
            return false;
        };
        if func.as_var() != Some(crate::ir::INT_TYPE) {
            return false;
        }
        if let [n, ExprIr {
            kind: ExprKind::Lit(LitIr::Str(ty)),
            ..
        }] = args.as_slice()
        {
            if let Some(slot) = n.as_var().and_then(|n| self.local(n)) {
                self.ints.push((slot, Rc::from(ty.as_str())));
            }
        }
        true
    }

    /// The signed integer type the source gives `e`: a variable's, or a cast's.
    fn int_type(&self, e: &ExprIr) -> Option<Rc<str>> {
        match &e.kind {
            ExprKind::Ref(e) => self.int_type(e),
            ExprKind::Cast { ty, .. } if crate::lower::is_signed(ty) => Some(Rc::from(&**ty)),
            _ => {
                let slot = self.local(unwrap_deref_var(e)?)?;
                let (_, ty) = self.ints.iter().find(|(s, _)| *s == slot)?;
                Some(ty.clone())
            }
        }
    }

    /// When `e` is a `usize` because it is a length (`v.len()`, `it.count()`, a variable set
    /// from one, arithmetic that starts with one): the slot that will say, once `e` has run,
    /// whether the length was that of a built-in value (a type of the guest or the host may
    /// have a `len` of another type).
    fn usize_flag(&mut self, e: &ExprIr) -> R<Option<u16>> {
        fn call(e: &ExprIr) -> Option<&ExprIr> {
            match &e.kind {
                ExprKind::MethodCall {
                    recv, method, args, ..
                } if args.is_empty() && matches!(method.as_str(), "len" | "count") => Some(recv),
                _ => None,
            }
        }
        Ok(match &e.kind {
            ExprKind::Path(_)
            | ExprKind::Unary {
                op: UnOp::Deref, ..
            } => unwrap_deref_var(e)
                .and_then(|v| self.local(v))
                .and_then(|s| self.lens.iter().find(|(l, _)| *l == s))
                .map(|(_, f)| *f),
            ExprKind::Binary {
                op: BinOp::Add | BinOp::Sub | BinOp::Mul | BinOp::Div | BinOp::Rem,
                lhs,
                ..
            } => self.usize_flag(lhs)?,
            // The two versions of a call whose receiver's type is not known (see `Rw::branch`).
            ExprKind::If {
                then: BlockIr { stmts, tail },
                els: Some(b),
                ..
            } if stmts.is_empty() => match (tail.as_deref().and_then(call), call(b)) {
                (Some(x), Some(y)) => {
                    let slot = self.note(x)?;
                    self.noted.push((y, slot));
                    Some(slot)
                }
                _ => None,
            },
            _ => match call(e) {
                Some(recv) => Some(self.note(recv)?),
                None => None,
            },
        })
    }

    /// The slot the call on `recv` notes into.
    fn note(&mut self, recv: &ExprIr) -> R<u16> {
        let at: *const ExprIr = recv;
        if let Some((_, slot)) = self.noted.iter().find(|(r, _)| *r == at) {
            return Ok(*slot);
        }
        let slot = self.new_slot("<length>")?;
        self.noted.push((at, slot));
        Ok(slot)
    }

    fn span_of_block(&self, b: &BlockIr) -> Span {
        b.tail
            .as_ref()
            .map(|t| t.span)
            .or_else(|| {
                b.stmts.last().map(|s| match s {
                    StmtIr::Let { init, .. } => init.as_ref().map_or(self.span, |e| e.span),
                    StmtIr::Expr(e) => e.span,
                })
            })
            .unwrap_or(self.span)
    }

    fn known_shape(&self, e: &ExprIr) -> Option<Rc<StructShape>> {
        match &e.kind {
            ExprKind::Struct { path, .. } if path.len() == 1 => self.type_shape(&path[0]),
            ExprKind::Path(segs) if segs.len() == 1 => self.lookup(&segs[0])?.2.clone(),
            ExprKind::Ref(inner) | ExprKind::RefMut(inner) => self.known_shape(inner),
            _ => None,
        }
    }

    /// Whether `e` surely makes a value of its own, not one a reference reaches (which
    /// `.unwrap()`, `.next()` or a closure may give).
    fn is_temp(&self, e: &ExprIr) -> bool {
        match &e.kind {
            ExprKind::Struct { .. } => true,
            ExprKind::Call { func, .. } => match &func.kind {
                ExprKind::Path(p) => p.len() > 1 || self.local(&p[0]).is_none(),
                _ => false,
            },
            ExprKind::MethodCall { method, args, .. } => {
                matches!(method.as_str(), "clone" | "to_owned")
                    || is_option_edit(method, args.len()) && method != "insert"
            }
            _ => false,
        }
    }

    /// Whether the value at `path` (`.rows[].sel`) below variable `root` is one of a built-in
    /// type (see [`super::alias::IS_BUILTIN`]).
    fn is_builtin(&mut self, root: &ExprIr, path: &ExprIr, span: Span) -> R<()> {
        let slot = root.as_var().and_then(|v| self.local(v));
        let (Some(slot), ExprKind::Lit(LitIr::Str(path))) = (slot, &path.kind) else {
            // A const: plain data, which no `&mut self` method changes.
            self.konst(HotVal::Bool(false), span)?;
            return Ok(());
        };
        let steps = path
            .split('\n')
            .filter(|s| !s.is_empty())
            .map(Rc::from)
            .collect();
        self.probes.push((slot, steps));
        let ix = (self.probes.len() - 1) as u32;
        self.emit(Op::IsBuiltin, 0, ix, span)?;
        self.depth += 1;
        Ok(())
    }

    /// Whether some module declares an associated function `method` (it may be called as a
    /// method on a declared type).
    fn may_be_declared(&self, method: &str) -> bool {
        (self.ctx.declared)(method)
    }

    fn type_shape(&self, name: &str) -> Option<Rc<StructShape>> {
        let (types, module) = self.ctx.types?;
        let id = types.lookup_declared(module, name)?;
        types.get(id)?.shape.clone()
    }

    fn let_stmt(&mut self, pat: &PatIr, init: Option<&ExprIr>, diverge: Option<&ExprIr>) -> R<()> {
        let span = init.map_or(Span::default(), |e| e.span);
        if let Some(e) = init.filter(|_| !matches!(pat, PatIr::Wild)) {
            self.fail_if_place(e, "bound to another name (`let w = v`)")?;
        }
        let mark = self.noted.len();
        let ty = init.and_then(|e| self.int_type(e));
        let flag = match (init, pat) {
            (Some(e), PatIr::Ident { sub: None, .. }) => self.usize_flag(e)?,
            _ => None,
        };
        match init {
            Some(e) => self.expr(e)?,
            None => self.unit(self.span)?,
        }
        self.noted.truncate(mark);
        if let PatIr::Ident { name, sub: None } = pat {
            if !self.is_scope_const(name) {
                let shape = init.and_then(|e| self.known_shape(e));
                self.pat_mark = self.scopes.last().map_or(0, Vec::len);
                let slot = self.bind(name, shape)?;
                self.lens.extend(flag.map(|f| (slot, f)));
                self.ints.extend(ty.map(|ty| (slot, ty)));
                self.emit(Op::StoreLocal, 0, slot as u32, span)?;
                self.depth -= 1;
                return self.make_cells(span);
            }
        }
        let p = self.pattern(pat)?;
        let cells = self.take_cells();
        self.pats.push(p);
        let pix = (self.pats.len() - 1) as u32;
        self.emit(Op::Match, 0, pix, span)?;
        let to_fail = self.jump(Op::JumpIfFalse, 0, span);
        self.depth -= 1;
        let to_ok = self.jump(Op::Jump, 0, span);
        let fail_at = self.here();
        self.patch(to_fail, fail_at)?;
        match diverge {
            Some(div) => {
                self.expr(div)?;
                self.emit(Op::Pop, 0, 0, div.span)?;
                self.depth -= 1;
                self.fail("`let ... else` block did not diverge", div.span)?;
            }
            None => self.fail("pattern did not match in `let` binding", span)?,
        }
        let ok = self.here();
        self.patch(to_ok, ok)?;
        self.emit_cells(&cells, span)
    }

    // ---- patterns ----

    fn pattern(&mut self, pat: &PatIr) -> R<Pat> {
        self.pat_mark = self.scopes.last().map_or(0, Vec::len);
        self.pat(pat)
    }

    fn pat(&mut self, pat: &PatIr) -> R<Pat> {
        Ok(match pat {
            PatIr::Wild => Pat::Wild,
            PatIr::Rest => Pat::Rest,
            PatIr::Ident { name, sub: None } if self.is_scope_const(name) => {
                Pat::Const(Rc::from(vec![name.clone()]))
            }
            // `None` is `Option::None` unless the file names something else `None`: with no
            // import that could, a path pattern; with one, resolved when it runs, `Option::None`
            // when the import does not name it.
            PatIr::Ident { name, sub: None }
                if name == "None" && !self.may_be_imported_path(name) =>
            {
                Pat::Path(Rc::from(vec![name.clone()]))
            }
            PatIr::Ident { name, sub: None } if self.may_be_imported_path(name) => {
                let slot = self.bind(name, None)?;
                Pat::BindOrPath(slot, Rc::from(vec![name.clone()]))
            }
            PatIr::Ident { name, sub } => {
                let sub = match sub {
                    Some(s) => Some(Box::new(self.pat(s)?)),
                    None => None,
                };
                let slot = self.bind(name, None)?;
                Pat::Bind(slot, sub)
            }
            PatIr::Lit(l) => Pat::Lit(lit_value(l)),
            PatIr::Ref(inner) | PatIr::RefMut(inner) => self.pat(inner)?,
            PatIr::Or(cases) => Pat::Or(cases.iter().map(|c| self.pat(c)).collect::<R<_>>()?),
            PatIr::Range { lo, hi, inclusive } => Pat::Range(
                lo.as_ref().map(lit_value),
                hi.as_ref().map(lit_value),
                *inclusive,
            ),
            PatIr::Tuple(ps) => Pat::Tuple(ps.iter().map(|p| self.pat(p)).collect::<R<_>>()?),
            PatIr::Slice(ps) => Pat::Slice(ps.iter().map(|p| self.pat(p)).collect::<R<_>>()?),
            PatIr::Path(segs) => Pat::Path(Rc::from(segs.as_slice())),
            PatIr::TupleStruct { path, elems } => Pat::TupleStruct(
                Rc::from(path.as_slice()),
                elems.iter().map(|p| self.pat(p)).collect::<R<_>>()?,
            ),
            PatIr::Struct { path, fields } => Pat::Struct(
                Rc::from(path.as_slice()),
                fields
                    .iter()
                    .map(|(n, p)| Ok((Rc::from(n.as_str()), self.pat(p)?)))
                    .collect::<R<_>>()?,
            ),
        })
    }

    // ---- expressions: each pushes exactly one value ----

    /// [`Gen::expr`], a closure value there taken as `how` says.
    fn expr_taken(&mut self, e: &ExprIr, how: Taken) -> R<()> {
        if matches!(
            strip_derefs(e).kind,
            ExprKind::Path(_) | ExprKind::Field { .. } | ExprKind::Index { .. }
        ) {
            self.taken = how;
        }
        self.expr(e)
    }

    fn expr(&mut self, e: &ExprIr) -> R<()> {
        let span = e.span;
        let taken = std::mem::take(&mut self.taken) as u8;
        match &e.kind {
            ExprKind::Lit(l) => self.konst(lit_value(l), span),
            ExprKind::Path(segs) => {
                if segs.len() == 1 {
                    if let Some(slot) = self.local(&segs[0]) {
                        self.emit(Op::LoadLocal, taken, slot as u32, span)?;
                        self.depth += 1;
                        return Ok(());
                    }
                }
                let ix = self.path_ix(segs);
                self.emit(Op::Path, 0, ix, span)?;
                self.depth += 1;
                Ok(())
            }
            ExprKind::Call { func, args } => self.call(func, args, span),
            ExprKind::MethodCall {
                recv,
                method,
                args,
                turbofish,
            } => self.method_call(recv, method, args, turbofish.as_deref(), span),
            ExprKind::Field { base, member } => {
                let known = self
                    .known_shape(base)
                    .and_then(|s| s.index_of(member).map(|i| (s, i)));
                self.expr_taken(base, Taken::Place)?;
                self.fields.push(FieldDesc {
                    name: Rc::from(member.as_str()),
                    local: None,
                    known,
                    ic: RefCell::new(None),
                });
                let ix = (self.fields.len() - 1) as u32;
                self.emit(Op::GetField, taken, ix, span)?;
                Ok(())
            }
            ExprKind::Index { base, index } => {
                if let ExprKind::Range {
                    from,
                    to,
                    inclusive,
                } = &index.kind
                {
                    let mut flags = 0u8;
                    if let Some(f) = from {
                        self.expr(f)?;
                        self.emit(Op::ExpectInt, 2, 0, f.span)?;
                        flags |= 1;
                    }
                    if let Some(t) = to {
                        self.expr(t)?;
                        self.emit(Op::ExpectInt, 3, 0, t.span)?;
                        flags |= 2;
                    }
                    if *inclusive {
                        flags |= 4;
                    }
                    self.expr_taken(base, Taken::Place)?;
                    self.emit(Op::Slice, flags, 0, span)?;
                    self.depth -= i32::from(flags & 1) + i32::from((flags >> 1) & 1);
                    return Ok(());
                }
                self.expr(index)?;
                self.emit(Op::ExpectInt, 5, 0, index.span)?;
                self.expr_taken(base, Taken::Place)?;
                self.emit(Op::GetIndex, taken, 0, span)?;
                self.depth -= 1;
                Ok(())
            }
            ExprKind::Unary { op, expr } => {
                if *op == UnOp::Deref {
                    self.taken = match taken {
                        1 => Taken::Ref,
                        2 => Taken::Place,
                        _ => Taken::Value,
                    };
                }
                self.expr(expr)?;
                match op {
                    UnOp::Deref => {}
                    UnOp::Not => {
                        self.emit(Op::Not, 0, 0, span)?;
                    }
                    UnOp::Neg => {
                        self.emit(Op::Neg, 0, 0, span)?;
                    }
                }
                Ok(())
            }
            ExprKind::Ref(inner) | ExprKind::RefMut(inner) => self.expr_taken(inner, Taken::Ref),
            ExprKind::Binary { op, lhs, rhs } => {
                if matches!(op, BinOp::And | BinOp::Or) {
                    let a = u8::from(*op == BinOp::Or);
                    self.expr(lhs)?;
                    let j = self.jump(Op::ShortCircuit, a, lhs.span);
                    self.depth -= 1;
                    self.expr(rhs)?;
                    self.emit(Op::ExpectBool, a, 0, rhs.span)?;
                    let end = self.here();
                    return self.patch(j, end);
                }
                let mark = self.noted.len();
                let flag = match op {
                    BinOp::Sub => self.usize_flag(lhs)?,
                    _ => None,
                };
                self.expr(lhs)?;
                self.noted.truncate(mark);
                self.expr(rhs)?;
                self.emit(Op::Binary, binop_ix(*op), 0, span)?;
                self.depth -= 1;
                if let Some(f) = flag {
                    self.emit(Op::CheckUsize, 0, f as u32, span)?;
                }
                Ok(())
            }
            ExprKind::Assign { target, value } => {
                self.fail_if_place(value, "assigned to another variable")?;
                self.assign(None, target, value, span)
            }
            ExprKind::AssignOp { op, target, value } => self.assign(Some(*op), target, value, span),
            ExprKind::If { cond, then, els } => {
                self.expr(cond)?;
                let j = self.jump(Op::JumpIfFalse, 0, cond.span);
                self.depth -= 1;
                self.block(then)?;
                self.depth -= 1;
                self.else_part(j, els.as_deref(), span)
            }
            ExprKind::IfLet {
                pat,
                expr,
                then,
                els,
            } => {
                self.scopes.push(Vec::new());
                self.fail_if_place(expr, "matched into a binding")?;
                self.expr(expr)?;
                let p = self.pattern(pat)?;
                let cells = self.take_cells();
                self.pats.push(p);
                let pix = (self.pats.len() - 1) as u32;
                self.emit(Op::Match, 0, pix, expr.span)?;
                let j = self.jump(Op::JumpIfFalse, 0, expr.span);
                self.depth -= 1;
                self.emit_cells(&cells, expr.span)?;
                self.block(then)?;
                self.depth -= 1;
                self.scopes.pop();
                self.else_part(j, els.as_deref(), span)
            }
            ExprKind::IfChain { conds, then, els } => {
                self.scopes.push(Vec::new());
                let mut to_else = Vec::new();
                for c in conds {
                    match c {
                        CondIr::Bool(e) => {
                            self.expr(e)?;
                            to_else.push(self.jump(Op::JumpIfFalse, 0, e.span));
                            self.depth -= 1;
                        }
                        CondIr::Let { pat, expr } => {
                            self.expr(expr)?;
                            let p = self.pattern(pat)?;
                            let cells = self.take_cells();
                            self.pats.push(p);
                            let pix = (self.pats.len() - 1) as u32;
                            self.emit(Op::Match, 0, pix, expr.span)?;
                            to_else.push(self.jump(Op::JumpIfFalse, 0, expr.span));
                            self.depth -= 1;
                            self.emit_cells(&cells, expr.span)?;
                        }
                    }
                }
                self.block(then)?;
                self.depth -= 1;
                self.scopes.pop();
                let to_end = self.jump(Op::Jump, 0, span);
                let else_at = self.here();
                for j in to_else {
                    self.patch(j, else_at)?;
                }
                match els {
                    Some(e) => self.expr(e)?,
                    None => self.unit(span)?,
                }
                let end = self.here();
                self.patch(to_end, end)
            }
            ExprKind::Match { expr, arms } => self.match_expr(expr, arms, span),
            ExprKind::Block(b) => self.block(b),
            ExprKind::Closure {
                params,
                body,
                captures,
                moves,
                by_ref,
            } => self.closure(params, body, captures, by_ref, false, *moves, span),
            ExprKind::Async { body, captures } => {
                self.closure(&[], body, captures, &[], true, true, span)
            }
            ExprKind::Await(inner) => {
                if !self.is_async {
                    return Err(self.error(
                        span,
                        "`.await` is only allowed inside `async` functions, blocks and closures"
                            .to_string(),
                    ));
                }
                self.expr(inner)?;
                self.emit(Op::Await, 0, 0, span)?;
                Ok(())
            }
            ExprKind::Tuple(items) | ExprKind::Array(items) => {
                for it in items {
                    self.fail_if_place(it, "kept as an element of a tuple or a list")?;
                    self.expr(it)?;
                }
                let op = if matches!(e.kind, ExprKind::Tuple(_)) {
                    Op::MakeTuple
                } else {
                    Op::MakeList
                };
                self.emit(op, 0, items.len() as u32, span)?;
                self.depth += 1 - items.len() as i32;
                Ok(())
            }
            ExprKind::Repeat { expr, len } => {
                self.expr(expr)?;
                self.expr(len)?;
                self.emit(Op::ExpectInt, 4, 0, len.span)?;
                self.emit(Op::MakeRepeat, 0, 0, span)?;
                self.depth -= 1;
                Ok(())
            }
            ExprKind::Struct { path, fields, rest } => {
                for (_, f) in fields {
                    self.fail_if_place(f, "kept as a field")?;
                    self.expr(f)?;
                }
                if let Some(r) = rest {
                    self.expr(r)?;
                }
                let (shape, type_default) = if path.len() == 1 {
                    let shape = self.type_shape(&path[0]);
                    let def = self.ctx.types.and_then(|(t, m)| {
                        t.lookup_declared(m, &path[0])
                            .and_then(|id| t.default_value(id))
                    });
                    (shape, def)
                } else {
                    (None, None)
                };
                self.structs.push(StructDesc {
                    path: Rc::from(path.as_slice()),
                    fields: fields
                        .iter()
                        .map(|(n, f)| (Rc::from(n.as_str()), f.span))
                        .collect(),
                    has_rest: rest.is_some(),
                    shape,
                    type_default,
                    link: Default::default(),
                });
                let ix = (self.structs.len() - 1) as u32;
                self.emit(Op::MakeStruct, 0, ix, span)?;
                self.depth += 1 - fields.len() as i32 - i32::from(rest.is_some());
                Ok(())
            }
            ExprKind::Range {
                from,
                to,
                inclusive,
            } => {
                let mut flags = 0u8;
                if let Some(f) = from {
                    self.expr(f)?;
                    flags |= 1;
                }
                let Some(t) = to else {
                    self.fail("unbounded range cannot be materialized", span)?;
                    if from.is_none() {
                        self.depth += 1;
                    }
                    return Ok(());
                };
                self.expr(t)?;
                flags |= 2;
                if *inclusive {
                    flags |= 4;
                }
                self.emit(Op::MakeRange, flags, 0, span)?;
                self.depth -= i32::from(flags & 1);
                Ok(())
            }
            ExprKind::Cast { expr, ty } => {
                self.expr(expr)?;
                let ix = self.str_ix(ty);
                self.emit(Op::Cast, 0, ix, span)?;
                Ok(())
            }
            ExprKind::For { pat, iter, body } => self.for_loop(pat, iter, body, span),
            ExprKind::While { cond, body } => {
                let label = self.next_label.take();
                let top = self.here();
                self.emit(Op::CheckFuel, 0, 0, span)?;
                let depth = self.depth;
                self.loops.push(LoopCtx {
                    kind: LoopKind::While,
                    depth,
                    continue_to: top,
                    breaks: Vec::new(),
                    put_back: None,
                    label,
                });
                self.expr(cond)?;
                let done = self.jump(Op::JumpIfFalse, 1, cond.span);
                self.depth -= 1;
                self.block(body)?;
                self.discard(span)?;
                self.emit(Op::Jump, 0, top as u32, span)?;
                let d = self.here();
                self.patch(done, d)?;
                self.unit(span)?;
                self.end_loop()
            }
            ExprKind::Loop(body) => {
                let label = self.next_label.take();
                let top = self.here();
                self.emit(Op::CheckFuel, 0, 0, span)?;
                let depth = self.depth;
                self.loops.push(LoopCtx {
                    kind: LoopKind::Loop,
                    depth,
                    continue_to: top,
                    breaks: Vec::new(),
                    put_back: None,
                    label,
                });
                self.block(body)?;
                self.discard(span)?;
                self.emit(Op::Jump, 0, top as u32, span)?;
                self.depth += 1;
                self.end_loop()
            }
            ExprKind::Break(v) => self.break_to(None, v.as_deref(), span),
            ExprKind::BreakTo { label, value } => {
                self.break_to(Some(label), value.as_deref(), span)
            }
            ExprKind::Continue => self.continue_to(None, span),
            ExprKind::ContinueTo(label) => self.continue_to(Some(label), span),
            ExprKind::Labeled { label, body } => {
                if !matches!(
                    body.kind,
                    ExprKind::Loop(_) | ExprKind::While { .. } | ExprKind::For { .. }
                ) {
                    self.fail("a label names a loop", span)?;
                    self.depth += 1;
                    return Ok(());
                }
                self.next_label = Some(label.clone());
                self.expr(body)
            }
            ExprKind::Return(v) => {
                let saved = self.depth;
                match v {
                    Some(v) => self.expr(v)?,
                    None => self.unit(span)?,
                }
                self.put_back_all(span)?;
                self.emit(Op::Return, 0, 0, span)?;
                self.depth = saved + 1;
                Ok(())
            }
            ExprKind::Try(inner) => {
                self.expr(inner)?;
                if !self.loops.iter().any(|l| l.put_back.is_some()) {
                    self.emit(Op::Try, 0, 0, span)?;
                    return Ok(());
                }
                // Out of `&mut` loops: their elements go back before the function returns.
                self.emit(Op::Try, 1, 0, span)?;
                self.depth += 1;
                let ret = self.jump(Op::JumpIfFalse, 0, span);
                self.depth -= 1;
                let on = self.jump(Op::Jump, 0, span);
                let at = self.here();
                self.patch(ret, at)?;
                self.put_back_all(span)?;
                self.emit(Op::Return, 0, 0, span)?;
                let at = self.here();
                self.patch(on, at)
            }
            ExprKind::Format { mac, fmt } => self.format(mac, fmt, span),
            ExprKind::Refused(msg) => {
                self.fail(msg, span)?;
                self.depth += 1;
                Ok(())
            }
            ExprKind::Dbg(inner) => {
                self.expr(inner)?;
                self.emit(Op::Dbg, 0, 0, span)?;
                Ok(())
            }
        }
    }

    /// The loop a `break` or `continue` (to `label`, or the innermost) leaves.
    fn target_loop(&mut self, label: Option<&str>, what: &str, span: Span) -> R<Option<usize>> {
        let found = match label {
            None => self.loops.len().checked_sub(1),
            Some(l) => self
                .loops
                .iter()
                .rposition(|lp| lp.label.as_deref() == Some(l)),
        };
        // As rustc, at compile time (a closure's body is not inside the loops around it).
        if found.is_none() {
            let msg = match label {
                None => format!("`{what}` outside of a loop"),
                Some(l) => format!("`{what} '{l}` names no loop it is in"),
            };
            return Err(self.error(span, msg));
        }
        Ok(found)
    }

    /// `break` (`label`: `break 'label`), with the value `v`: the elements of the `&mut` loops
    /// it leaves go back, the iterations of the inner `for` loops end.
    fn break_to(&mut self, label: Option<&str>, v: Option<&ExprIr>, span: Span) -> R<()> {
        let saved = self.depth;
        let Some(at) = self.target_loop(label, "break", span)? else {
            self.depth = saved + 1;
            return Ok(());
        };
        // The value first: what it changes in the element is put back with it.
        match v {
            Some(v) => self.expr(v)?,
            None => self.unit(span)?,
        }
        let put_backs: Vec<_> = self.loops[at..]
            .iter()
            .rev()
            .filter_map(|l| l.put_back.clone())
            .collect();
        for pb in put_backs {
            self.put_back(&pb, false, span)?;
        }
        let inner_fors = self.loops[at + 1..]
            .iter()
            .filter(|l| l.kind == LoopKind::For)
            .count();
        for _ in 0..inner_fors {
            self.emit(Op::IterEnd, 0, 0, span)?;
        }
        let (kind, ldepth) = (self.loops[at].kind, self.loops[at].depth);
        if kind != LoopKind::Loop {
            self.emit(Op::Pop, 0, 0, span)?;
            self.emit(Op::Unit, 0, 0, span)?;
        }
        let drop = self.depth - ldepth - 1;
        if drop > 0 {
            self.emit(Op::Squash, 0, drop as u32, span)?;
        }
        let j = self.jump(Op::Jump, 0, span);
        self.loops[at].breaks.push(j);
        self.depth = saved + 1;
        Ok(())
    }

    /// `continue` (`label`: `continue 'label`): the elements of the `&mut` loops it leaves go
    /// back, the iterations of the inner `for` loops end, the loop moves to its next element.
    fn continue_to(&mut self, label: Option<&str>, span: Span) -> R<()> {
        let saved = self.depth;
        let Some(at) = self.target_loop(label, "continue", span)? else {
            self.depth = saved + 1;
            return Ok(());
        };
        let (to, ldepth) = (self.loops[at].continue_to, self.loops[at].depth);
        for _ in 0..(self.depth - ldepth).max(0) {
            self.emit(Op::Pop, 0, 0, span)?;
        }
        let d = self.depth;
        self.depth = ldepth;
        let inner: Vec<_> = self.loops[at + 1..]
            .iter()
            .rev()
            .map(|l| (l.kind, l.put_back.clone()))
            .collect();
        for (kind, pb) in inner {
            if let Some(pb) = pb {
                self.put_back(&pb, false, span)?;
            }
            if kind == LoopKind::For {
                self.emit(Op::IterEnd, 0, 0, span)?;
            }
        }
        if let Some(pb) = self.loops[at].put_back.clone() {
            self.put_back(&pb, true, span)?;
        }
        self.depth = d;
        self.emit(Op::Jump, 0, to as u32, span)?;
        self.depth = saved + 1;
        Ok(())
    }

    /// Puts the element of the `&mut` loop `pb` back (and moves to the next, `next`), compiled
    /// in the scope of the element.
    fn put_back(&mut self, pb: &PutBack, next: bool, span: Span) -> R<()> {
        let hidden = self.scopes.split_off(pb.scopes.min(self.scopes.len()));
        let mut out = self.block(&pb.put).and_then(|()| self.discard(span));
        if next && out.is_ok() {
            out = self.block(&pb.next).and_then(|()| self.discard(span));
        }
        self.scopes.extend(hidden);
        out
    }

    /// Puts the elements of every `&mut` loop this code is in back (it returns).
    fn put_back_all(&mut self, span: Span) -> R<()> {
        let all: Vec<_> = self
            .loops
            .iter()
            .rev()
            .filter_map(|l| l.put_back.clone())
            .collect();
        for pb in all {
            self.put_back(&pb, false, span)?;
        }
        Ok(())
    }

    fn else_part(&mut self, j: usize, els: Option<&ExprIr>, span: Span) -> R<()> {
        let to_end = self.jump(Op::Jump, 0, span);
        let else_at = self.here();
        self.patch(j, else_at)?;
        match els {
            Some(e) => self.expr(e)?,
            None => self.unit(span)?,
        }
        let end = self.here();
        self.patch(to_end, end)
    }

    fn end_loop(&mut self) -> R<()> {
        let lp = self.loops.pop().expect("loop open");
        let exit = self.here();
        for b in lp.breaks {
            self.patch(b, exit)?;
        }
        if lp.kind == LoopKind::For {
            self.emit(Op::IterEnd, 0, 0, self.span)?;
        }
        Ok(())
    }

    fn for_loop(&mut self, pat: &PatIr, iter: &ExprIr, body: &BlockIr, span: Span) -> R<()> {
        let label = self.next_label.take();
        if let Some((place, enumerate)) = self.place_elements(iter) {
            return self.for_place_loop(pat, place, enumerate, body, label, span);
        }
        if let ExprKind::Range {
            from,
            to: Some(to),
            inclusive,
        } = &iter.kind
        {
            match from {
                Some(f) => {
                    self.expr(f)?;
                    self.emit(Op::ExpectInt, 0, 0, f.span)?;
                }
                None => self.konst(HotVal::Int(0), iter.span)?,
            }
            self.expr(to)?;
            self.emit(Op::ExpectInt, 1, 0, to.span)?;
            self.emit(Op::IterStart, 1 + u8::from(*inclusive), 0, iter.span)?;
            self.depth -= 2;
        } else {
            self.expr(iter)?;
            self.emit(Op::IterStart, 0, 0, iter.span)?;
            self.depth -= 1;
        }
        let top = self.jump(Op::IterNext, 0, span);
        self.depth += 1;
        let depth = self.depth - 1;
        self.loops.push(LoopCtx {
            kind: LoopKind::For,
            depth,
            continue_to: top,
            breaks: Vec::new(),
            put_back: None,
            label,
        });
        self.scopes.push(Vec::new());
        match pat {
            PatIr::Ident { name, sub: None } if !self.is_scope_const(name) => {
                self.pat_mark = self.scopes.last().map_or(0, Vec::len);
                let slot = self.bind(name, None)?;
                self.emit(Op::StoreLocal, 0, slot as u32, span)?;
                self.depth -= 1;
                self.make_cells(span)?;
            }
            PatIr::Wild => {
                self.emit(Op::Pop, 0, 0, span)?;
                self.depth -= 1;
            }
            _ => {
                let p = self.pattern(pat)?;
                let cells = self.take_cells();
                self.pats.push(p);
                let pix = (self.pats.len() - 1) as u32;
                self.emit(Op::Match, 0, pix, span)?;
                let ok = self.jump(Op::ShortCircuit, 1, span);
                self.depth -= 1;
                self.fail("`for` pattern did not match", span)?;
                let at = self.here();
                self.patch(ok, at)?;
                self.emit(Op::Pop, 0, 0, span)?;
                self.emit_cells(&cells, span)?;
            }
        }
        self.block(body)?;
        self.discard(span)?;
        self.scopes.pop();
        self.emit(Op::Jump, 0, top as u32, span)?;
        let done = self.here();
        self.patch(top, done)?;
        self.unit(span)?;
        self.end_loop()
    }

    /// The place whose elements a `for` loop changes where they are: `&mut place`,
    /// `place.iter_mut()`, `place.iter_mut().enumerate()` (`true`), or a parameter declared
    /// `&mut Vec<T>` itself; `None` for anything else (by value or `&`: as before).
    fn place_elements<'e>(&self, iter: &'e ExprIr) -> Option<(&'e ExprIr, bool)> {
        let is_place = |e: &ExprIr| root_var(e).and_then(|v| self.local(v)).is_some();
        let (place, enumerate) = match &iter.kind {
            ExprKind::RefMut(inner) => (&**inner, false),
            ExprKind::MethodCall {
                recv, method, args, ..
            } if method == "iter_mut" && args.is_empty() => (&**recv, false),
            ExprKind::MethodCall {
                recv, method, args, ..
            } if method == "enumerate" && args.is_empty() => match &recv.kind {
                ExprKind::MethodCall {
                    recv, method, args, ..
                } if method == "iter_mut" && args.is_empty() => (&**recv, true),
                _ => return None,
            },
            _ => {
                let slot = iter.as_var().and_then(|v| self.local(v))?;
                if !self.mut_params.contains(&slot) {
                    return None;
                }
                (iter, false)
            }
        };
        // `*rows` is `rows`.
        let mut place = place;
        while let ExprKind::Unary {
            op: UnOp::Deref,
            expr,
        } = &place.kind
        {
            place = expr;
        }
        // `&mut place[a..b]`: the elements of `place` from `a`.
        let whole = match &place.kind {
            ExprKind::Index { base, index } if matches!(index.kind, ExprKind::Range { .. }) => base,
            _ => place,
        };
        is_place(whole).then_some((place, enumerate))
    }

    /// `for row in &mut place { body }`: each element is read into `row`, and put back where it
    /// was when the iteration ends (at the end of the body, `continue`, `break` or `return`), so
    /// what the body changes, itself or through host calls it hands `&mut row.on` to, lands in
    /// the place. Compiled as
    /// `let len = place.len(); let mut i = 0; while i < len { let row = place[i]; body;
    /// place[i] = row; i += 1; }`.
    fn for_place_loop(
        &mut self,
        pat: &PatIr,
        place: &ExprIr,
        enumerate: bool,
        body: &BlockIr,
        label: Option<String>,
        span: Span,
    ) -> R<()> {
        let (index_pat, elem) = match (pat, enumerate) {
            (PatIr::Ident { name, sub: None }, false) => (None, name.clone()),
            (PatIr::Tuple(items), true) if items.len() == 2 => match &items[1] {
                PatIr::Ident { name, sub: None } => (Some(items[0].clone()), name.clone()),
                _ => {
                    self.fail(
                        "a loop that changes the elements of a list binds each one to a name (`for (i, row) in rows.iter_mut().enumerate()`)",
                        span,
                    )?;
                    return self.unit(span);
                }
            },
            _ => {
                self.fail(
                    "a loop that changes the elements of a list binds each one to a name (`for row in rows.iter_mut()`)",
                    span,
                )?;
                return self.unit(span);
            }
        };
        let n = self.places.len() + self.code.len();
        let ix = format!("#i{n}");
        let len = format!("#len{n}");
        let from = format!("#from{n}");
        let e = |kind: ExprKind| ExprIr { kind, span };
        // `&mut v[a..b]`: the elements `v[a + i]`, after `v[a..b]` is checked as Rust does.
        let (place, range) = match &place.kind {
            ExprKind::Index { base, index } => match &index.kind {
                ExprKind::Range {
                    from: lo,
                    to,
                    inclusive,
                } => (&**base, Some((lo.clone(), to.clone(), *inclusive))),
                _ => (place, None),
            },
            _ => (place, None),
        };
        let var = |name: &str| e(ExprKind::Path(vec![name.to_string()]));
        let ident = |name: &str| PatIr::Ident {
            name: name.to_string(),
            sub: None,
        };
        let element = e(ExprKind::Index {
            base: Box::new(place.clone()),
            index: Box::new(var(&ix)),
        });
        let put = BlockIr {
            stmts: vec![StmtIr::Expr(e(ExprKind::Assign {
                target: Box::new(element.clone()),
                value: Box::new(var(&elem)),
            }))],
            tail: None,
        };
        let next = BlockIr {
            stmts: vec![StmtIr::Expr(e(ExprKind::AssignOp {
                op: BinOp::Add,
                target: Box::new(var(&ix)),
                value: Box::new(e(ExprKind::Lit(LitIr::Int(1)))),
            }))],
            tail: None,
        };
        self.scopes.push(Vec::new());
        let len_of = |recv: ExprIr| {
            e(ExprKind::MethodCall {
                recv: Box::new(recv),
                method: "len".to_string(),
                args: Vec::new(),
                turbofish: None,
            })
        };
        let start = match &range {
            None => {
                self.let_stmt(&ident(&len), Some(&len_of(place.clone())), None)?;
                e(ExprKind::Lit(LitIr::Int(0)))
            }
            Some((lo, to, inclusive)) => {
                let lo = lo
                    .as_deref()
                    .cloned()
                    .unwrap_or_else(|| e(ExprKind::Lit(LitIr::Int(0))));
                self.let_stmt(&ident(&from), Some(&lo), None)?;
                let sub = e(ExprKind::Index {
                    base: Box::new(place.clone()),
                    index: Box::new(e(ExprKind::Range {
                        from: Some(Box::new(var(&from))),
                        to: to.clone(),
                        inclusive: *inclusive,
                    })),
                });
                let end = e(ExprKind::Binary {
                    op: BinOp::Add,
                    lhs: Box::new(var(&from)),
                    rhs: Box::new(len_of(sub)),
                });
                self.let_stmt(&ident(&len), Some(&end), None)?;
                var(&from)
            }
        };
        self.let_stmt(&ident(&ix), Some(&start), None)?;
        let top = self.here();
        self.emit(Op::CheckFuel, 0, 0, span)?;
        let depth = self.depth;
        self.loops.push(LoopCtx {
            kind: LoopKind::While,
            depth,
            continue_to: top,
            breaks: Vec::new(),
            put_back: Some(Rc::new(PutBack {
                put: put.clone(),
                next: next.clone(),
                // The block below opens the element's scope.
                scopes: self.scopes.len() + 1,
            })),
            label,
        });
        let cond = e(ExprKind::Binary {
            op: BinOp::Lt,
            lhs: Box::new(var(&ix)),
            rhs: Box::new(var(&len)),
        });
        self.expr(&cond)?;
        let done = self.jump(Op::JumpIfFalse, 1, span);
        self.depth -= 1;
        let mut stmts = vec![StmtIr::Let {
            pat: ident(&elem),
            init: Some(element),
            diverge: None,
        }];
        if let Some(p) = index_pat {
            let i = match range {
                None => var(&ix),
                Some(_) => e(ExprKind::Binary {
                    op: BinOp::Sub,
                    lhs: Box::new(var(&ix)),
                    rhs: Box::new(var(&from)),
                }),
            };
            stmts.push(StmtIr::Let {
                pat: p,
                init: Some(i),
                diverge: None,
            });
        }
        // The body in a block of its own: a name it shadows is gone before the element is put
        // back.
        stmts.push(StmtIr::Expr(e(ExprKind::Block(body.clone()))));
        stmts.extend(put.stmts.iter().cloned());
        stmts.extend(next.stmts.iter().cloned());
        self.block(&BlockIr { stmts, tail: None })?;
        self.discard(span)?;
        self.emit(Op::Jump, 0, top as u32, span)?;
        let d = self.here();
        self.patch(done, d)?;
        self.unit(span)?;
        self.end_loop()?;
        self.scopes.pop();
        Ok(())
    }

    fn match_expr(&mut self, scrut: &ExprIr, arms: &[ArmIr], span: Span) -> R<()> {
        let binds = arms.iter().any(|a| {
            let mut n = std::collections::BTreeSet::new();
            a.pat.bound_names(&mut n);
            !n.is_empty()
        });
        if binds {
            self.fail_if_place(scrut, "matched into a binding")?;
        }
        self.expr(scrut)?;
        let mut to_end = Vec::new();
        for arm in arms {
            self.scopes.push(Vec::new());
            let p = self.pattern(&arm.pat)?;
            let cells = self.take_cells();
            self.pats.push(p);
            let pix = (self.pats.len() - 1) as u32;
            self.emit(Op::MatchProbe, 0, pix, arm.body.span)?;
            let next = self.jump(Op::JumpIfFalse, 0, arm.body.span);
            self.emit_cells(&cells, arm.body.span)?;
            let mut next_guard = None;
            if let Some(g) = &arm.guard {
                self.expr(g)?;
                next_guard = Some(self.jump(Op::JumpIfFalse, 1, g.span));
                self.depth -= 1;
            }
            self.expr(&arm.body)?;
            self.emit(Op::Squash, 0, 1, arm.body.span)?;
            self.depth -= 1;
            to_end.push(self.jump(Op::Jump, 0, arm.body.span));
            self.scopes.pop();
            let at = self.here();
            self.patch(next, at)?;
            if let Some(j) = next_guard {
                self.patch(j, at)?;
            }
        }
        self.fail("non-exhaustive `match`: no arm matched value", span)?;
        let end = self.here();
        for j in to_end {
            self.patch(j, end)?;
        }
        Ok(())
    }

    fn call(&mut self, func: &ExprIr, args: &[ExprIr], span: Span) -> R<()> {
        let argc = self.argc(args.len(), span)?;
        if let (ExprKind::Path(p), [root, path]) = (&func.kind, args) {
            if p.len() == 1 && p[0] == super::alias::IS_BUILTIN {
                return self.is_builtin(root, path, span);
            }
        }
        if let (ExprKind::Path(p), [place]) = (&func.kind, args) {
            if p.len() == 1 && p[0] == super::alias::CHECK_PLACE {
                if let Some((root, steps)) = self.place_path(place) {
                    let (ix, _) = self.place(root, &steps, span)?;
                    self.emit(Op::CheckPlace, 0, ix, span)?;
                }
                return self.unit(span);
            }
        }
        // A constructor of data (`Some(v)`, `Ok(v)`, a variant or tuple struct) keeps it.
        if let ExprKind::Path(segs) = &func.kind {
            if segs
                .last()
                .and_then(|s| s.chars().next())
                .is_some_and(char::is_uppercase)
            {
                for a in args {
                    self.fail_if_place(a, "kept in an enum or a struct")?;
                }
            }
        }
        let ExprKind::Path(segs) = &func.kind else {
            // A closure value (`(s.on_edit)(&mut x)`): its `x: &mut T` parameters write back
            // as a named closure's do.
            let (arg_locals, places, _) = self.args(args, span)?;
            self.expr_taken(func, Taken::Place)?;
            self.value_calls.push(arg_locals.into_boxed_slice());
            let ix = (self.value_calls.len() - 1) as u32;
            self.emit(Op::CallValue, argc, ix, span)?;
            self.depth -= i32::from(argc);
            self.after_call(span)?;
            for ix in places {
                self.put_place(ix, true, span)?;
            }
            return Ok(());
        };
        let (arg_locals, places, muts) = self.args(args, span)?;
        let local = if segs.len() == 1 {
            self.local(&segs[0])
        } else {
            None
        };
        // `Some(&mut x)` and its kin keep the value, as before.
        if !matches!(segs.last().map(String::as_str), Some("Some" | "Ok" | "Err")) {
            self.mut_wrap(argc, muts, span)?;
        }
        self.calls
            .push(CallDesc::new(Rc::from(segs.as_slice()), local, arg_locals));
        let ix = (self.calls.len() - 1) as u32;
        self.emit(Op::Call, argc, ix, span)?;
        self.depth += 1 - i32::from(argc);
        self.after_call(span)?;
        for ix in places {
            self.put_place(ix, true, span)?;
        }
        Ok(())
    }

    /// Before a call of `argc` arguments: hands the `&mut` places among them over as places
    /// ([`Op::MutWrap`]).
    fn mut_wrap(&mut self, argc: u8, muts: Vec<MutArg>, span: Span) -> R<()> {
        if muts.is_empty() {
            return Ok(());
        }
        self.mut_args.push(muts.into_boxed_slice());
        let ix = (self.mut_args.len() - 1) as u32;
        self.emit(Op::MutWrap, argc, ix, span)?;
        Ok(())
    }

    /// Moves the value held for place `ix` back to the place; `copied`: the place was passed
    /// to a call as a copy (`TakePlace` with `a` = 1), and is left as it is when the callee
    /// did not change the copy (a host may have written the place itself meanwhile).
    fn put_place(&mut self, ix: u32, copied: bool, span: Span) -> R<()> {
        let root = self.places[ix as usize].root;
        self.on_local(Some(root), span, |g| {
            g.emit(Op::PutPlace, u8::from(copied), ix, span).map(drop)
        })
    }

    /// Pushes call arguments. A reference to a local, or to a place below one
    /// (`&mut o.lines[i]`), records the slot a `&mut` parameter writes back to: a place is passed
    /// as a copy held in a slot, put back in the place after the call (returned: the places).
    ///
    /// Each `&mut` argument is also listed (returned: the `&mut` arguments), for a host callee
    /// to receive as a place ([`Op::MutWrap`]).
    #[allow(clippy::type_complexity)]
    fn args(
        &mut self,
        args: &[ExprIr],
        span: Span,
    ) -> R<(Vec<Option<u16>>, Vec<u32>, Vec<MutArg>)> {
        let mut arg_locals = Vec::with_capacity(args.len());
        let mut places = Vec::new();
        let mut muts = Vec::new();
        for (i, a) in args.iter().enumerate() {
            let (place, is_mut) = match &a.kind {
                ExprKind::Ref(inner) => (self.place_path(inner), false),
                ExprKind::RefMut(inner) => (self.place_path(inner), true),
                _ => (None, false),
            };
            let at = u8::try_from(i).unwrap_or(u8::MAX);
            match place {
                Some((root, steps)) => {
                    let (ix, held) = self.place(root, &steps, span)?;
                    self.on_local(Some(root), span, |g| {
                        g.emit(Op::TakePlace, 1, ix, span).map(drop)
                    })?;
                    self.emit(Op::LoadLocal, 0, held as u32, span)?;
                    self.depth += 1;
                    arg_locals.push(Some(held));
                    places.push(ix);
                    if is_mut {
                        muts.push(MutArg {
                            at,
                            to: MutTo::Place(ix),
                        });
                    }
                }
                None => {
                    self.expr(a)?;
                    let local = mut_ref_target(a).and_then(|v| self.local(v));
                    arg_locals.push(local);
                    if let ExprKind::RefMut(inner) = &a.kind {
                        let to = match unwrap_deref_var(inner).and_then(|v| self.local(v)) {
                            Some(slot) => MutTo::Local(slot),
                            None => MutTo::Temp,
                        };
                        muts.push(MutArg { at, to });
                    } else if let Some(slot) = a.as_var().and_then(|v| self.local(v)) {
                        // A `&mut` parameter passed on as it is: the same place.
                        if self.mut_params.contains(&slot) {
                            muts.push(MutArg {
                                at,
                                to: MutTo::Local(slot),
                            });
                        } else if self.closure_params.contains(&slot)
                            || self.maybe_places.contains(&slot)
                        {
                            muts.push(MutArg {
                                at,
                                to: MutTo::IfPlace(slot),
                            });
                        }
                    }
                }
            }
        }
        // Only a `&mut` argument writes back: a closure's untyped parameter takes the caller's
        // local back when given one; an untyped parameter of this closure passed on bare only
        // when it is a place on this call (marked, decided at run time).
        for (i, l) in arg_locals.iter_mut().enumerate() {
            match muts.iter().find(|m| usize::from(m.at) == i) {
                None => *l = None,
                Some(MutArg {
                    to: MutTo::IfPlace(_),
                    ..
                }) => *l = l.map(|s| s | super::IF_PLACE),
                Some(_) => {}
            }
        }
        Ok((arg_locals, places, muts))
    }

    fn method_call(
        &mut self,
        recv: &ExprIr,
        method: &str,
        args: &[ExprIr],
        turbofish: Option<&str>,
        span: Span,
    ) -> R<()> {
        if matches!(
            method,
            "push" | "insert" | "push_back" | "push_front" | "replace" | "get_or_insert"
        ) {
            for a in args {
                self.fail_if_place(a, "kept as an element of a list")?;
            }
        }
        // `v.drain(a..)` and `v.drain(..)`: the start alone (to the end of the list).
        if let (
            "drain",
            [ExprIr {
                kind: ExprKind::Range { from, to: None, .. },
                span: rspan,
            }],
        ) = (method, args)
        {
            let start = match from {
                Some(f) => (**f).clone(),
                None => ExprIr {
                    kind: ExprKind::Lit(LitIr::Int(0)),
                    span: *rspan,
                },
            };
            return self.method_call(recv, method, &[start], turbofish, span);
        }
        // A subtraction of integers whose signed type is written in the source.
        if turbofish.is_none() && crate::lower::SIGNED_SUBS.contains(&method) {
            let ty = self.int_type(recv);
            if let Some(ty) = ty.or_else(|| self.int_type(args.first()?)) {
                return self.method_call(recv, method, args, Some(&ty), span);
            }
        }
        let at: *const ExprIr = recv;
        let note = self.noted.iter().find(|(r, _)| *r == at).map(|(_, s)| *s);
        // A run of calls with literal arguments ending here (`.flex().gap_2().opacity(0.5)`).
        // Not one that may change its receiver, which needs the place (`state.sel.take().is_some()`).
        if note.is_none() && literal_call(method, args).is_some() && !self.may_be_declared(method) {
            let mut run = vec![(method, args, turbofish, span)];
            let mut base = recv;
            while let ExprKind::MethodCall {
                recv,
                method,
                args,
                turbofish,
            } = &base.kind
            {
                if literal_call(method, args).is_none() || self.may_be_declared(method) {
                    break;
                }
                run.push((method, args, turbofish.as_deref(), base.span));
                base = recv;
            }
            if run.len() >= 2 {
                run.reverse();
                return self.style_run(base, &run);
            }
        }
        let argc = self.argc(args.len(), span)?;
        let option_edit = is_option_edit(method, args.len());
        let changes = MUT_METHODS.contains(&method) && !option_edit;
        let in_place = changes || (args.is_empty() && matches!(method, "len" | "is_empty"));
        let recv_local = unwrap_deref_var(recv).and_then(|v| self.local(v));
        // A mutating method on a field or list element of a local changes it where it is.
        if recv_local.is_none() && changes {
            if let Some((root, steps)) = self.place_path(recv) {
                return self.place_method(root, &steps, method, args, turbofish, argc, span);
            }
        }
        // A method declared in interpreted code may take `&mut self`: on a field or list element
        // (`state.counter.inc()`, `rows[i].toggle()`) the receiver is handed over as a place,
        // a copy put back after the call when the method changed it. So is an `Option` that
        // `take`, `replace` or `insert` may change.
        if recv_local.is_none() && !changes && (option_edit || self.may_be_declared(method)) {
            if let Some((root, steps)) = self.place_path(recv) {
                let (ix, held) = self.place(root, &steps, span)?;
                self.on_local(Some(root), span, |g| {
                    g.emit(Op::TakePlace, 1, ix, span).map(drop)
                })?;
                self.emit(Op::LoadLocal, 0, held as u32, span)?;
                self.depth += 1;
                if let Some(s) = note {
                    self.emit(Op::NoteBuiltin, 0, s as u32, span)?;
                }
                let (arg_locals, places, muts) = self.args(args, span)?;
                self.mut_wrap(argc, muts, span)?;
                self.emit_method(method, turbofish, argc, None, Some(held), &arg_locals, span)?;
                for p in places {
                    self.put_place(p, true, span)?;
                }
                return self.put_place(ix, true, span);
            }
        }
        let mut_local = if in_place { recv_local } else { None };
        if mut_local.is_none() {
            // What `o.unwrap()` gives is a copy when `o` can be used again.
            let how = match method {
                "as_mut" | "as_deref_mut" | "iter_mut" | "get_mut" | "first_mut" | "last_mut"
                | "by_ref" => Taken::Place,
                _ => Taken::Value,
            };
            self.expr_taken(recv, how)?;
            if let Some(s) = note {
                self.emit(Op::NoteBuiltin, 0, s as u32, span)?;
            }
        } else if let (Some(s), Some(local)) = (note, mut_local) {
            self.probes.push((local, Box::default()));
            let ix = (self.probes.len() - 1) as u32;
            self.emit(Op::IsBuiltin, 0, ix, span)?;
            self.emit(Op::StoreLocal, 0, s as u32, span)?;
        }
        let (arg_locals, places, muts) = self.args(args, span)?;
        self.mut_wrap(argc, muts, span)?;
        let temp = self.is_temp(recv);
        let desc = self.emit_method(
            method,
            turbofish,
            argc,
            mut_local,
            recv_local,
            &arg_locals,
            span,
        )?;
        self.methods[desc as usize].recv_temp = temp;
        for ix in places {
            self.put_place(ix, true, span)?;
        }
        Ok(())
    }

    /// `recv` as a place below a local (`o.lines[i].tags`, `(*o).notes`): the local's slot and
    /// the steps down from it. `None` when `recv` is a local itself or not a place.
    fn place_path<'e>(&self, recv: &'e ExprIr) -> Option<(u16, Vec<PlaceIr<'e>>)> {
        let mut steps = Vec::new();
        let mut cur = recv;
        loop {
            match &cur.kind {
                ExprKind::Unary {
                    op: UnOp::Deref,
                    expr,
                } => cur = expr,
                ExprKind::Field { base, member } => {
                    steps.push(PlaceIr::Field(member));
                    cur = base;
                }
                // A range is a slice, not a place.
                ExprKind::Index { base, index }
                    if !matches!(index.kind, ExprKind::Range { .. }) =>
                {
                    steps.push(PlaceIr::Index(index));
                    cur = base;
                }
                _ => break,
            }
        }
        if steps.is_empty() {
            return None;
        }
        let root = self.local(cur.as_var()?)?;
        steps.reverse();
        Some((root, steps))
    }

    /// A mutating method on a place below a local: the indexes, then the arguments, are
    /// evaluated; the value is moved out of the place, changed as a local is, and moved back.
    #[allow(clippy::too_many_arguments)]
    fn place_method(
        &mut self,
        root: u16,
        steps: &[PlaceIr<'_>],
        method: &str,
        args: &[ExprIr],
        turbofish: Option<&str>,
        argc: u8,
        span: Span,
    ) -> R<()> {
        let (ix, held) = self.place(root, steps, span)?;
        // (A declared method of this name may take `&mut` arguments.)
        let (arg_locals, places, muts) = self.args(args, span)?;
        self.on_local(Some(root), span, |g| {
            g.emit(Op::TakePlace, 0, ix, span).map(drop)
        })?;
        self.mut_wrap(argc, muts, span)?;
        self.emit_method(
            method,
            turbofish,
            argc,
            Some(held),
            Some(held),
            &arg_locals,
            span,
        )?;
        for p in places {
            self.put_place(p, true, span)?;
        }
        self.put_place(ix, false, span)
    }

    /// `place = value` (`op` for `place op= value`) below local `root` (`rows[i] = row`,
    /// `s.a.b += 1`), the value on the stack: the indexes are evaluated, and the value written
    /// where the place is.
    fn place_assign(
        &mut self,
        op: Option<BinOp>,
        root: u16,
        steps: &[PlaceIr<'_>],
        span: Span,
    ) -> R<()> {
        let (ix, held) = self.place(root, steps, span)?;
        if let Some(op) = op {
            self.on_local(Some(root), span, |g| {
                g.emit(Op::TakePlace, 1, ix, span).map(drop)
            })?;
            self.emit(Op::LoadLocal, 0, held as u32, span)?;
            self.emit(Op::Binary, binop_ix(op), 1, span)?;
        }
        // The value's place on the stack is the assignment's `()` after.
        self.emit(Op::StoreLocal, 0, held as u32, span)?;
        self.put_place(ix, false, span)?;
        self.emit(Op::Unit, 0, 0, span)?;
        Ok(())
    }

    /// Records place `steps` below local `root`, evaluating its indexes into slots now; returns
    /// the place's index and its holding slot.
    fn place(&mut self, root: u16, steps: &[PlaceIr<'_>], span: Span) -> R<(u32, u16)> {
        let mut text = self.slot_names[root as usize].to_string();
        let mut down = Vec::with_capacity(steps.len());
        for step in steps {
            match step {
                PlaceIr::Field(member) => {
                    text.push('.');
                    text.push_str(member);
                    self.fields.push(FieldDesc {
                        name: Rc::from(*member),
                        local: None,
                        known: None,
                        ic: RefCell::new(None),
                    });
                    let fd = (self.fields.len() - 1) as u32;
                    down.push(PlaceStep::Field(Rc::from(*member), fd));
                }
                PlaceIr::Index(index) => {
                    text.push_str("[..]");
                    self.expr(index)?;
                    let slot = self.new_slot("<index>")?;
                    self.emit(Op::StoreLocal, 0, slot as u32, span)?;
                    self.depth -= 1;
                    down.push(PlaceStep::Index(slot));
                }
            }
        }
        let held = self.new_slot(&text)?;
        let orig = self.new_slot(&text)?;
        self.places.push(PlaceDesc {
            root,
            steps: down.into_boxed_slice(),
            held,
            orig,
            text: Rc::from(text),
        });
        Ok(((self.places.len() - 1) as u32, held))
    }

    /// Emits the call of `method` on the receiver and `argc` arguments on the stack; returns
    /// its [`MethodDesc`] index.
    #[allow(clippy::too_many_arguments)]
    fn emit_method(
        &mut self,
        method: &str,
        turbofish: Option<&str>,
        argc: u8,
        mut_local: Option<u16>,
        recv_local: Option<u16>,
        arg_locals: &[Option<u16>],
        span: Span,
    ) -> R<u32> {
        let back = std::iter::once(mut_local.or(recv_local))
            .chain(arg_locals.iter().copied())
            .collect();
        let turbofish = if method == "collect" {
            self.collect_target(turbofish, span)?
        } else {
            turbofish
        };
        self.methods.push(MethodDesc {
            name: Rc::from(method),
            turbofish: turbofish.map(Rc::from),
            mut_local,
            recv_local,
            recv_temp: false,
            option_edit: is_option_edit(method, argc as usize),
            node_in_place: !matches!(method, "when" | "when_some" | "when_none" | "map"),
            back,
            id: Default::default(),
            outside_ok: Default::default(),
        });
        let ix = (self.methods.len() - 1) as u32;
        self.on_local(mut_local, span, |g| {
            g.emit(Op::CallMethod, argc, ix, span).map(drop)
        })?;
        self.after_call(span)?;
        if mut_local.is_some() {
            self.depth += 1 - i32::from(argc);
        } else {
            self.depth -= i32::from(argc);
        }
        Ok(ix)
    }

    /// What `.collect()` builds, from the type written for it (its turbofish, or the type of
    /// the `let` or the function's return it is the value of, which the lowering writes as its
    /// turbofish): `Some("String")` to join the items' text, `None` for a list. The outermost
    /// constructor decides, through aliases the module's types resolve: `String` is text,
    /// `Vec<..>` a list whatever its items, `_` (or no type) a list. Anything else (`Option<..>`,
    /// `Result<..>`, sets, maps, tuples, a struct) is refused here rather than built as a
    /// different type.
    fn collect_target(&self, turbofish: Option<&str>, span: Span) -> R<Option<&'static str>> {
        let Some(text) = turbofish else {
            return Ok(None);
        };
        let refuse = |shown: &str| {
            self.error(
                span,
                format!(
                    "`.collect()` into `{shown}` is not supported in a hot view: collect into a \
                     `Vec<..>` or a `String`"
                ),
            )
        };
        let args: syn::AngleBracketedGenericArguments =
            syn::parse_str(text).map_err(|_| refuse(text.trim_start_matches("::")))?;
        let ty = match args.args.iter().collect::<Vec<_>>()[..] {
            [syn::GenericArgument::Type(ty)] => ty,
            _ => return Err(refuse(text.trim_start_matches("::"))),
        };
        match self.collect_kind(ty) {
            Some(Collect::List) => Ok(None),
            Some(Collect::Text) => Ok(Some("String")),
            None => Err(refuse(
                &quote::ToTokens::to_token_stream(ty)
                    .to_string()
                    .replace(' ', ""),
            )),
        }
    }

    /// What collecting into `ty` builds, when the engine can build it.
    fn collect_kind(&self, ty: &syn::Type) -> Option<Collect> {
        match ty {
            syn::Type::Infer(_) => Some(Collect::List),
            syn::Type::Paren(p) => self.collect_kind(&p.elem),
            syn::Type::Group(g) => self.collect_kind(&g.elem),
            syn::Type::Path(p) if p.qself.is_none() => {
                let last = p.path.segments.last()?;
                match (last.ident.to_string().as_str(), &last.arguments) {
                    ("String", syn::PathArguments::None) => Some(Collect::Text),
                    ("Vec", syn::PathArguments::AngleBracketed(_)) => Some(Collect::List),
                    _ => {
                        let segs: Vec<String> = p
                            .path
                            .segments
                            .iter()
                            .map(|s| s.ident.to_string())
                            .collect();
                        self.alias_kind(&segs)
                    }
                }
            }
            _ => None,
        }
    }

    /// What collecting into the alias `segs` names builds, following aliases of aliases (at
    /// most 16, so a cycle of aliases is refused rather than followed for ever).
    fn alias_kind(&self, segs: &[String]) -> Option<Collect> {
        use crate::types::{TypeHint, TypeRef};
        let (types, module) = self.ctx.types?;
        let mut at = (module, segs.to_vec());
        for _ in 0..16 {
            let TypeRef::Alias(m, hint) = types.resolve_type(at.0, &at.1)? else {
                return None;
            };
            match hint {
                TypeHint::Str => return Some(Collect::Text),
                TypeHint::Vec(_) => return Some(Collect::List),
                TypeHint::Named(path) => at = (m, path.clone()),
                _ => return None,
            }
        }
        None
    }

    /// `base.m1(..).m2(..)..`, every call with literal arguments: the calls as usual, each but
    /// the last preceded by a [`Op::StyleRun`] over the rest of the run, which applies the calls
    /// the backend folds in one call and jumps past them.
    #[allow(clippy::type_complexity)]
    fn style_run(&mut self, base: &ExprIr, run: &[(&str, &[ExprIr], Option<&str>, Span)]) -> R<()> {
        let base_local = unwrap_deref_var(base).and_then(|v| self.local(v));
        self.expr(base)?;
        let mut calls = Vec::with_capacity(run.len());
        let mut runs = Vec::new();
        for (i, (method, args, turbofish, span)) in run.iter().enumerate() {
            if run.len() - i >= 2 {
                let ix = self.style_runs.len();
                self.style_runs.push(StyleRun {
                    calls: Vec::new(),
                    folded: Default::default(),
                });
                self.emit(Op::StyleRun, 0, ix as u32, *span)?;
                runs.push((ix, i));
            }
            let argc = self.argc(args.len(), *span)?;
            for a in args.iter() {
                self.expr(a)?;
            }
            let recv_local = if i == 0 { base_local } else { None };
            let method_ix =
                self.emit_method(method, *turbofish, argc, None, recv_local, &[], *span)?;
            let values = literal_call(method, args).unwrap_or_default();
            calls.push((method_ix, values, self.code.len() as u32));
        }
        for (ix, from) in runs {
            self.style_runs[ix].calls = calls[from..]
                .iter()
                .map(|(method, args, end)| StyleRunCall {
                    method: *method,
                    args: args.clone().into_boxed_slice(),
                    end: *end,
                })
                .collect();
        }
        Ok(())
    }

    fn assign(&mut self, op: Option<BinOp>, target: &ExprIr, value: &ExprIr, span: Span) -> R<()> {
        // `place op= value` on what is not a primitive (`s += &x`, `s += "x"`): Rust evaluates
        // the place, and so its indexes, before the value. Its indexes go to temporaries first.
        if op.is_some() && not_primitive_operand(value) {
            let mut t = target.clone();
            let mut lets = Vec::new();
            let n = self.places.len() + self.code.len();
            hoist_indexes(&mut t, &mut lets, n);
            if !lets.is_empty() {
                self.scopes.push(Vec::new());
                let mut out = Ok(());
                for (name, init) in &lets {
                    let pat = PatIr::Ident {
                        name: name.clone(),
                        sub: None,
                    };
                    out = self.let_stmt(&pat, Some(init), None);
                    if out.is_err() {
                        break;
                    }
                }
                if out.is_ok() {
                    out = self.assign_in_order(op, &t, value, span);
                }
                self.scopes.pop();
                return out;
            }
        }
        self.assign_in_order(op, target, value, span)
    }

    /// `target = value` (or `target op= value`), the value evaluated first.
    fn assign_in_order(
        &mut self,
        op: Option<BinOp>,
        target: &ExprIr,
        value: &ExprIr,
        span: Span,
    ) -> R<()> {
        // `*w = ..` through a name the compiler did not make a place (a `&mut` rebound or
        // taken out of data it could not follow): writing it would change a copy.
        if let ExprKind::Unary {
            op: UnOp::Deref,
            expr,
        } = &target.kind
        {
            if let Some(v) = expr.as_var() {
                if let Some(slot) = self.local(v) {
                    let place = self.mut_params.contains(&slot)
                        || self.ref_slots.contains(&slot)
                        || self.maybe_places.contains(&slot)
                        || self.closure_params.contains(&slot);
                    if !place {
                        self.fail(
                            &format!(
                                "`*{v} = ..` writes through `{v}`, which holds a copy here, not \
                                 a `&mut` place: in a hot view a `&mut` stays one as a \
                                 parameter or `let r = &mut ..`, not when kept in data or bound \
                                 again"
                            ),
                            span,
                        )?;
                        return Ok(());
                    }
                }
            }
        }
        self.expr(value)?;
        let mut t = target;
        while let ExprKind::Unary {
            op: UnOp::Deref,
            expr,
        } = &t.kind
        {
            t = expr;
        }
        let deep = match &t.kind {
            ExprKind::Index { .. } => true,
            ExprKind::Field { base, .. } => {
                let mut b = base.as_ref();
                while let ExprKind::Unary {
                    op: UnOp::Deref,
                    expr,
                } = &b.kind
                {
                    b = expr;
                }
                b.as_var().is_none()
            }
            _ => false,
        };
        if deep {
            if let Some((root, steps)) = self.place_path(t) {
                return self.place_assign(op, root, &steps, span);
            }
        }
        match &t.kind {
            ExprKind::Path(segs) if segs.len() == 1 => {
                let Some(slot) = self.local(&segs[0]) else {
                    let msg = match op {
                        Some(_) => format!("unknown variable `{}`", segs[0]),
                        None => format!("cannot assign to unknown variable `{}`", segs[0]),
                    };
                    self.fail(&msg, span)?;
                    return Ok(());
                };
                if let Some(op) = op {
                    self.emit(Op::LoadLocal, 0, slot as u32, span)?;
                    self.emit(Op::Binary, binop_ix(op), 1, span)?;
                    let flag = self.lens.iter().find(|(l, _)| *l == slot);
                    if let (BinOp::Sub, Some(&(_, f))) = (op, flag) {
                        self.emit(Op::CheckUsize, 0, f as u32, span)?;
                    }
                }
                let store = if self.is_cell(slot) {
                    Op::StoreCell
                } else {
                    Op::StoreLocal
                };
                self.emit(store, 0, slot as u32, span)?;
                self.emit(Op::Unit, 0, 0, span)?;
                Ok(())
            }
            ExprKind::Field { base, member } => {
                let mut b = base.as_ref();
                while let ExprKind::Unary {
                    op: UnOp::Deref,
                    expr,
                } = &b.kind
                {
                    b = expr;
                }
                let Some(var) = b.as_var() else {
                    self.fail("unsupported nested field assignment", span)?;
                    return Ok(());
                };
                if let Some(op) = op {
                    self.expr(target_field_read(base, member, t.span).as_ref())?;
                    self.emit(Op::Binary, binop_ix(op), 1, span)?;
                    self.depth -= 1;
                }
                let Some(slot) = self.local(var) else {
                    self.fail(&format!("cannot assign field `.{member}` on `{var}`"), span)?;
                    return Ok(());
                };
                self.fields.push(FieldDesc {
                    name: Rc::from(member.as_str()),
                    local: Some(slot),
                    known: None,
                    ic: RefCell::new(None),
                });
                let ix = (self.fields.len() - 1) as u32;
                self.on_local(Some(slot), span, |g| {
                    g.emit(Op::StoreField, 0, ix, span).map(drop)
                })?;
                self.emit(Op::Unit, 0, 0, span)?;
                Ok(())
            }
            _ => {
                self.fail("unsupported assignment target", span)?;
                Ok(())
            }
        }
    }

    /// A closure (or the body of an `async` block, `is_async`). Without `moves`, a captured
    /// local the function keeps in a cell is shared with the closure (the same cell); with it,
    /// or for an `async` body, the closure gets a copy.
    #[allow(clippy::too_many_arguments)]
    fn closure(
        &mut self,
        params: &[PatIr],
        body: &ExprIr,
        captures: &[String],
        by_ref: &[String],
        is_async: bool,
        moves: bool,
        span: Span,
    ) -> R<()> {
        let caps: Vec<(String, u16)> = captures
            .iter()
            .filter_map(|n| self.local(n).map(|s| (n.clone(), s)))
            .collect();
        let what = if is_async { "async" } else { "closure" };
        let mut g = Gen::new(
            self.ctx,
            Rc::from(format!("{}::{{{what}}}", self.name)),
            span,
        );
        g.is_async = is_async;
        g.moves = moves && !is_async;
        g.cells = self.cells.clone();
        let names: Vec<&str> = params
            .iter()
            .filter_map(|p| match p {
                PatIr::Ident { name, sub: None } => Some(name.as_str()),
                PatIr::RefMut(i) => match &**i {
                    PatIr::Ident { name, sub: None } => Some(name.as_str()),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        g.flush_calls = hands_out_places(body) || passes_on(body, &names);
        g.scopes.push(Vec::new());
        let mut destructure = Vec::new();
        for (i, p) in params.iter().enumerate() {
            let by_mut = matches!(p, PatIr::RefMut(_));
            let p = match p {
                PatIr::RefMut(inner) => &**inner,
                other => other,
            };
            g.param_mut_ref.push(by_mut);
            match p {
                PatIr::Ident { name, sub: None } if !g.is_scope_const(name) => {
                    let slot = g.new_slot(name)?;
                    g.closure_params.push(slot);
                    // Declared `&mut T`: a place, as a function's `&mut` parameter is.
                    if by_mut {
                        g.mut_params.push(slot);
                    } else {
                        g.maybe_places.push(slot);
                    }
                    g.scopes[0].push((name.clone(), slot, None));
                    g.mark_cell(name, slot);
                    if i == 0 {
                        g.first_param_slot = Some(slot);
                    }
                }
                other => {
                    let slot = g.new_slot(&format!("<arg {i}>"))?;
                    destructure.push((slot, other.clone()));
                }
            }
        }
        g.nparams = params.len() as u16;
        let changed = changed_locals(body, self.ctx.declared);
        for (name, parent_slot) in &caps {
            let slot = g.new_slot(name)?;
            g.scopes[0].push((
                name.clone(),
                slot,
                self.lookup(name).and_then(|b| b.2.clone()),
            ));
            g.captures.push(*parent_slot);
            let is_ref = self.ref_slots.contains(parent_slot);
            if is_ref {
                g.ref_slots.push(slot);
            }
            // A `&mut` parameter the closure captures is still the caller's place when the
            // closure hands it on as it is (`ui.text_edit_singleline(text)`).
            if self.mut_params.contains(parent_slot) {
                g.mut_params.push(slot);
            }
            let shared = (!moves || is_ref || by_ref.contains(name)) && self.is_cell(*parent_slot);
            g.capture_shared.push(shared);
            // A capture of a local that is a place when its call gave one: in a cell, the
            // enclosing frame's when it is a place, else a copy of the closure's own.
            // (Not in a cell, the closure only reads it or binds it: the checks of
            // `Gen::fail_if_place` still follow it.)
            let maybe = self.maybe_places.contains(parent_slot);
            g.capture_maybe.push(maybe);
            if maybe {
                g.maybe_places.push(slot);
            }
            // A copy the closure changes stays changed from one call to the next.
            let owned = !shared && (maybe || changed.contains(name));
            g.capture_owned.push(owned);
            if shared || owned {
                g.slot_cell[slot as usize] = true;
            } else {
                g.mark_cell(name, slot);
            }
        }
        // What is known of the types of the integers it captures.
        for (k, (_, parent)) in caps.iter().enumerate() {
            let slot = g.nparams + k as u16;
            if let Some((_, ty)) = self.ints.iter().find(|(s, _)| s == parent) {
                g.ints.push((slot, ty.clone()));
            }
            if let Some((_, f)) = self.lens.iter().find(|(s, _)| s == parent) {
                let flag = g.new_slot("<length>")?;
                g.captures.push(*f);
                g.capture_shared.push(false);
                g.capture_maybe.push(false);
                g.capture_owned.push(false);
                g.lens.push((slot, flag));
            }
        }
        g.make_cells(span)?;
        for (slot, pat) in destructure {
            g.emit(Op::LoadLocal, 0, slot as u32, span)?;
            g.depth += 1;
            let p = g.pattern(&pat)?;
            let cells = g.take_cells();
            g.pats.push(p);
            let pix = (g.pats.len() - 1) as u32;
            g.emit(Op::Match, 0, pix, span)?;
            let ok = g.jump(Op::ShortCircuit, 1, span);
            g.depth -= 1;
            g.fail("closure parameter pattern did not match", span)?;
            let at = g.here();
            g.patch(ok, at)?;
            g.emit(Op::Pop, 0, 0, span)?;
            g.emit_cells(&cells, span)?;
        }
        g.expr(body)?;
        g.emit(Op::Return, 0, 0, body.span)?;
        let proto = g.finish()?;
        self.protos.push(Rc::new(proto));
        let ix = (self.protos.len() - 1) as u32;
        self.emit(Op::MakeClosure, 0, ix, span)?;
        self.depth += 1;
        Ok(())
    }

    fn format(&mut self, mac: &str, fmt: &FormatIr, span: Span) -> R<()> {
        for a in &fmt.args {
            self.expr(a)?;
        }
        for (_, a) in &fmt.named {
            self.expr(a)?;
        }
        let mut names = Vec::new();
        for piece in &fmt.pieces {
            if let FmtPiece::Arg(arg) = piece {
                if let FmtRef::Name(n) = &arg.arg {
                    let r = if let Some(i) = fmt.named.iter().position(|(k, _)| k == n) {
                        NameRef::Named(i)
                    } else if let Some(slot) = self.local(n) {
                        NameRef::Local(slot)
                    } else {
                        NameRef::Global(Rc::from(vec![n.clone()]))
                    };
                    names.push(r);
                }
            }
        }
        self.formats.push(FormatDesc {
            mac: Rc::from(mac),
            pieces: fmt.pieces.clone(),
            npos: fmt.args.len(),
            nnamed: fmt.named.len(),
            names,
        });
        let ix = (self.formats.len() - 1) as u32;
        self.emit(Op::Format, 0, ix, span)?;
        self.depth += 1 - (fmt.args.len() + fmt.named.len()) as i32;
        Ok(())
    }
}

/// `base.member` as an expression, to read a field before a compound assignment.
fn target_field_read(base: &ExprIr, member: &str, span: Span) -> Box<ExprIr> {
    Box::new(ExprIr {
        kind: ExprKind::Field {
            base: Box::new(base.clone()),
            member: member.to_string(),
        },
        span,
    })
}

/// The argument values of a call that can take part in a run of builder calls with constant
/// arguments: every argument a literal (or a negated number literal), and not a method that
/// works on a local in place or takes a closure.
fn literal_call(method: &str, args: &[ExprIr]) -> Option<Vec<HotVal>> {
    if MUT_METHODS.contains(&method)
        || is_option_edit(method, args.len())
        || matches!(
            method,
            "len"
                | "is_empty"
                | "when"
                | "when_some"
                | "when_none"
                | "map"
                | "checked_sub"
                | "saturating_sub"
        )
    {
        return None;
    }
    args.iter()
        .map(|a| match &a.kind {
            ExprKind::Lit(l) => Some(lit_value(l)),
            ExprKind::Unary {
                op: UnOp::Neg,
                expr,
            } => match &expr.kind {
                ExprKind::Lit(l @ (LitIr::Int(_) | LitIr::UInt(_))) => l
                    .value()
                    .int_value()
                    .and_then(|i| crate::rt::int_neg(i).ok()),
                ExprKind::Lit(LitIr::Float(f)) => Some(HotVal::Float(-f)),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

fn lit_value(l: &LitIr) -> HotVal {
    l.value()
}

/// The operator numbered `a` in a `Binary` instruction.
pub(crate) const BINOPS: &[BinOp] = &[
    BinOp::Add,
    BinOp::Sub,
    BinOp::Mul,
    BinOp::Div,
    BinOp::Rem,
    BinOp::And,
    BinOp::Or,
    BinOp::Eq,
    BinOp::Ne,
    BinOp::Lt,
    BinOp::Le,
    BinOp::Gt,
    BinOp::Ge,
    BinOp::BitAnd,
    BinOp::BitOr,
    BinOp::BitXor,
    BinOp::Shl,
    BinOp::Shr,
];

fn binop_ix(op: BinOp) -> u8 {
    BINOPS.iter().position(|o| *o == op).unwrap_or(0) as u8
}

fn mut_ref_target(arg: &ExprIr) -> Option<&str> {
    match &arg.kind {
        ExprKind::Ref(inner) | ExprKind::RefMut(inner) => unwrap_deref_var(inner),
        _ => unwrap_deref_var(arg),
    }
}

/// The local a place is below (`state` of `state.items[i].on`, of `*state`, of `state`).
/// Whether the right side of a compound assignment is surely not a primitive (a reference, a
/// string): then Rust evaluates the place first. Without types, anything else is taken as a
/// primitive (the right side first).
fn not_primitive_operand(e: &ExprIr) -> bool {
    matches!(
        e.kind,
        ExprKind::Ref(_) | ExprKind::Lit(LitIr::Str(_)) | ExprKind::Format { .. }
    )
}

/// Moves the index expressions of the place `t` that are more than a literal to
/// temporaries (`lets`, in order), leaving the temporaries' names in their place.
fn hoist_indexes(t: &mut ExprIr, lets: &mut Vec<(String, ExprIr)>, n: usize) {
    match &mut t.kind {
        ExprKind::Unary {
            op: UnOp::Deref,
            expr,
        } => hoist_indexes(expr, lets, n),
        ExprKind::Field { base, .. } => hoist_indexes(base, lets, n),
        ExprKind::Index { base, index } => {
            hoist_indexes(base, lets, n);
            // A variable index too: the right side may change it (`v[i] += &{ i += 1; .. }`).
            if !matches!(index.kind, ExprKind::Lit(_)) {
                let name = format!("#ix{n}_{}", lets.len());
                let span = index.span;
                let e = std::mem::replace(
                    &mut **index,
                    ExprIr {
                        kind: ExprKind::Path(vec![name.clone()]),
                        span,
                    },
                );
                lets.push((name, e));
            }
        }
        _ => {}
    }
}

fn root_var(e: &ExprIr) -> Option<&str> {
    let mut cur = e;
    loop {
        match &cur.kind {
            ExprKind::Unary {
                op: UnOp::Deref,
                expr,
            } => cur = expr,
            ExprKind::Field { base, .. } => cur = base,
            ExprKind::Index { base, index } if !matches!(index.kind, ExprKind::Range { .. }) => {
                cur = base
            }
            _ => return cur.as_var(),
        }
    }
}

/// The names of the locals of `body` that a closure without `move` captures and that something
/// may change (an assignment, `&mut`, a method that changes its receiver, a call it is handed
/// to as it is, which may take it as `&mut`), in the closure or out of it: those are shared between the function and its closures, in a cell each. By name, over
/// every function and closure in `body`, so it may name more locals than need a cell (a shadowed
/// name, a local of another closure), never fewer. `refs` are the `&mut T` parameters: a
/// `move` closure that captures one moves the reference, so it shares it too.
fn shared_locals(
    body: &ExprIr,
    refs: &[&str],
    declared: &dyn Fn(&str) -> bool,
) -> std::collections::HashSet<String> {
    use std::collections::HashSet;
    let mut captured: HashSet<String> = HashSet::new();
    crate::ir::visit_expr(body, &mut |e| match &e.kind {
        ExprKind::Closure {
            captures,
            moves: false,
            ..
        } => captured.extend(captures.iter().cloned()),
        // A `move` closure moves a `&mut` reference it captures, not the value behind it.
        ExprKind::Closure {
            captures,
            moves: true,
            by_ref,
            ..
        } => captured.extend(
            captures
                .iter()
                .filter(|c| refs.contains(&c.as_str()) || by_ref.contains(c))
                .cloned(),
        ),
        _ => {}
    });
    let changed = changed_locals(body, declared);
    captured.retain(|n| changed.contains(n));
    captured
}

/// The names of the variables `body` may change (an assignment, `&mut`, a method that changes
/// its receiver, a call it is handed to as it is), in it or in its closures, by name.
fn changed_locals(
    body: &ExprIr,
    declared: &dyn Fn(&str) -> bool,
) -> std::collections::HashSet<String> {
    let mut changed = std::collections::HashSet::new();
    crate::ir::visit_expr(body, &mut |e| match &e.kind {
        ExprKind::Assign { target, .. } | ExprKind::AssignOp { target, .. } => {
            changed.extend(root_var(target).map(str::to_string));
        }
        ExprKind::RefMut(inner) => changed.extend(root_var(inner).map(str::to_string)),
        ExprKind::MethodCall {
            recv, method, args, ..
        } => {
            // A method that is no built-in may be a declared `&mut self` one, on the variable
            // or on a place below it (`state.counter.inc()`); so may a built-in's name that some
            // type declares.
            if MUT_METHODS.contains(&method.as_str())
                || is_option_edit(method, args.len())
                || !crate::rt::BUILTIN_METHODS.contains(&method.as_str())
                || declared(method)
            {
                changed.extend(root_var(recv).map(str::to_string));
            }
            changed.extend(passed_bare(args));
        }
        // A variable handed to a call as it is may be a `&mut` the callee writes through
        // (`inc(state)` with `state: &mut State`).
        ExprKind::Call { args, .. } => changed.extend(passed_bare(args)),
        _ => {}
    });
    changed
}

/// The variables among `args` passed as they are (`f(x)`, `f(*x)`).
fn passed_bare(args: &[ExprIr]) -> impl Iterator<Item = String> + '_ {
    args.iter()
        .filter_map(|a| unwrap_deref_var(a).map(str::to_string))
}

/// Whether `body` passes one of `names` as it is, as the argument of a call.
fn passes_on(body: &ExprIr, names: &[&str]) -> bool {
    if names.is_empty() {
        return false;
    }
    let mut found = false;
    crate::ir::visit_expr(body, &mut |e| {
        let args = match &e.kind {
            ExprKind::Call { args, .. } | ExprKind::MethodCall { args, .. } => args,
            _ => return,
        };
        found |= args
            .iter()
            .any(|a| a.as_var().is_some_and(|v| names.contains(&v)));
    });
    found
}

fn hands_out_places(body: &ExprIr) -> bool {
    let mut found = false;
    crate::ir::visit_expr(body, &mut |e| {
        found |= matches!(e.kind, ExprKind::RefMut(_));
    });
    found
}

/// One step of a place as written: a field, or a list element at an index expression.
enum PlaceIr<'e> {
    Field(&'e str),
    Index(&'e ExprIr),
}

fn strip_derefs(mut e: &ExprIr) -> &ExprIr {
    while let ExprKind::Unary {
        op: UnOp::Deref,
        expr,
    } = &e.kind
    {
        e = expr;
    }
    e
}

fn unwrap_deref_var(expr: &ExprIr) -> Option<&str> {
    let mut cur = expr;
    while let ExprKind::Unary {
        op: UnOp::Deref,
        expr,
    } = &cur.kind
    {
        cur = expr;
    }
    cur.as_var()
}

/// A path the engine itself answers (`Some`, `Vec::from`, `String::new`): its range arguments
/// are made lists. Any other call may reach a host, which reads a range as its bounds.
pub(crate) fn builtin_path(segs: &[String]) -> bool {
    if matches!(segs.last().map(String::as_str), Some("Some" | "Ok" | "Err")) {
        return true;
    }
    segs.len() > 1
        && matches!(
            segs[0].as_str(),
            "String"
                | "Vec"
                | "VecDeque"
                | "HashMap"
                | "HashSet"
                | "BTreeMap"
                | "BTreeSet"
                | "Option"
                | "Result"
                | "Default"
                | "Box"
                | "Rc"
                | "Arc"
                | "std"
                | "core"
                | "alloc"
                | "iter"
        )
}
