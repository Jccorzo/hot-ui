//! The interpreter's program form: a `#[hot_ui]` function lowered from Rust source into plain,
//! `Send` data with line and column spans (so a watcher thread can parse and the UI thread can
//! run it).

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

pub use crate::diag::Span;

/// Per-file module-level `const` initializers lowered alongside `#[hot_ui]` functions.
#[derive(Clone, Debug, Default)]
pub struct HotFileConsts {
    /// Constant identifier -> lowered initializer expression.
    pub items: HashMap<String, ExprIr>,
}

/// Everything lowered from a single `.rs` source file.
#[derive(Clone, Debug, Default)]
#[non_exhaustive]
pub struct LoweredFile {
    /// Every `#[hot_ui]` function in the file.
    pub fns: Vec<HotFnIr>,
    /// Best-effort lowered same-file pure helper functions.
    pub helpers: Vec<HotFnIr>,
    /// Best-effort lowered module-level `const` items.
    pub consts: HotFileConsts,
    /// Lowering diagnostics collected for `#[hot_ui]` functions in this file.
    pub errors: Vec<crate::diag::HotDiagnostic>,
}

/// One condition inside an `if` / `while` `let`-chain (`if cond && let pat = expr && cond2`).
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum CondIr {
    /// A boolean condition (`expr`).
    Bool(ExprIr),
    /// A pattern binding (`let pat = expr`).
    Let {
        /// The pattern.
        pat: PatIr,
        /// The scrutinee expression.
        expr: Box<ExprIr>,
    },
}
/// One `#[hot_ui]` function.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct HotFnIr {
    /// The function's name.
    pub name: String,
    /// Its parameters, in order.
    pub params: Vec<ParamIr>,
    /// Its body.
    pub body: BlockIr,
    /// The source file it was read from.
    pub file: PathBuf,
    /// Where the function starts.
    pub span: Span,
}

/// A parameter of a hot function and how its argument reaches the interpreter.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct ParamIr {
    /// The binding name (`_` for an ignored parameter).
    pub name: String,
    /// What kind of argument it takes.
    pub kind: ParamKind,
    /// The parameter is a `&mut` reference to a value (`total: &mut i64`): when the caller
    /// passes a variable (`&mut total`), the helper's final value is written back to it.
    pub by_mut_ref: bool,
}

/// How an argument of a hot function is passed: decided from the parameter's type, the same way
/// by `#[hot_ui]` (when it builds the call) and by the lowering (when it reads the source).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParamKind {
    /// Any value with [`crate::HotValue`]: props, strings, numbers, theme tokens.
    Value,
    /// `&mut HotSlots<..>` (any type whose name ends in `Slots`).
    Slots,
    /// A callback (any type whose name ends in `Callback`).
    Callback,
    /// `&mut Window` (any type whose name ends in `Window`), or `&mut Ui`.
    Window,
    /// `&mut App` (or another context type named `App`, `Context` or `Cx`).
    Cx,
}

impl ParamKind {
    /// The kind for a parameter whose type's last path segment is `ty_name`, with `is_ref_mut`
    /// telling whether the type is a `&mut` reference.
    pub fn classify(ty_name: &str, is_ref_mut: bool) -> ParamKind {
        if ty_name.ends_with("Slots") {
            ParamKind::Slots
        } else if ty_name.ends_with("Callback") {
            ParamKind::Callback
        } else if is_ref_mut && (ty_name.ends_with("Window") || ty_name == "Ui") {
            ParamKind::Window
        } else if is_ref_mut
            && (ty_name == "App" || ty_name.ends_with("Context") || ty_name.ends_with("Cx"))
        {
            ParamKind::Cx
        } else {
            ParamKind::Value
        }
    }
}

/// A block: statements and an optional tail expression (its value).
#[derive(Clone, Debug, Default)]
pub struct BlockIr {
    /// The statements.
    pub stmts: Vec<StmtIr>,
    /// The final expression without a semicolon.
    pub tail: Option<Box<ExprIr>>,
}

/// A statement.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum StmtIr {
    /// `let pat = init;` (`let pat;` has no init).
    Let {
        /// The binding pattern.
        pat: PatIr,
        /// The initializer.
        init: Option<ExprIr>,
        /// `let ... else { ... }`.
        diverge: Option<Box<ExprIr>>,
    },
    /// An expression statement (`expr;`).
    Expr(ExprIr),
}

/// The mark `__hot_int(n, "i64")`, a statement: variable `n` is declared with this signed integer
/// type in the source. It runs nothing.
pub(crate) const INT_TYPE: &str = "__hot_int";

/// An expression with its position.
#[derive(Clone, Debug)]
pub struct ExprIr {
    /// What the expression is.
    pub kind: ExprKind,
    /// Where it starts.
    pub span: Span,
}

/// A literal.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub enum LitIr {
    /// An integer from `i64::MIN` to `i64::MAX`.
    Int(i64),
    /// An integer above `i64::MAX` (a `u64`, `usize` or `u128` literal).
    UInt(u64),
    /// A float.
    Float(f64),
    /// A string.
    Str(String),
    /// A bool.
    Bool(bool),
    /// A char.
    Char(char),
}

impl LitIr {
    /// The value of the literal.
    pub(crate) fn value(&self) -> crate::value::HotVal {
        use crate::value::HotVal;
        match self {
            LitIr::Int(i) => HotVal::Int(*i),
            LitIr::UInt(u) => HotVal::from_u64(*u),
            LitIr::Float(f) => HotVal::Float(*f),
            LitIr::Str(s) => HotVal::str(s),
            LitIr::Bool(b) => HotVal::Bool(*b),
            LitIr::Char(c) => HotVal::Char(*c),
        }
    }

    /// The literal of a value, when it is a number, a bool, a char or a string.
    pub(crate) fn of_value(v: &crate::value::HotVal) -> Option<LitIr> {
        use crate::value::HotVal;
        Some(match v {
            HotVal::Int(i) => LitIr::Int(*i),
            HotVal::Float(f) => LitIr::Float(*f),
            HotVal::Str(s) => LitIr::Str(s.to_string()),
            HotVal::Bool(b) => LitIr::Bool(*b),
            HotVal::Char(c) => LitIr::Char(*c),
            // An integer above `i64::MAX`.
            other => LitIr::UInt(u64::try_from(other.int_value()?).ok()?),
        })
    }
}

/// A unary operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    /// `!`
    Not,
    /// `-`
    Neg,
    /// `*` (read through a reference: the value itself here)
    Deref,
}

pub use crate::diag::BinOp;

/// One arm of a `match`.
#[derive(Clone, Debug)]
pub struct ArmIr {
    /// The pattern.
    pub pat: PatIr,
    /// `if guard`.
    pub guard: Option<ExprIr>,
    /// The arm's value.
    pub body: ExprIr,
}

pub use crate::fmtspec::{FmtArg, FmtPiece, FmtRef};

/// A parsed format string with its arguments.
#[derive(Clone, Debug)]
pub struct FormatIr {
    /// The pieces of the format string.
    pub pieces: Vec<FmtPiece>,
    /// The positional arguments.
    pub args: Vec<ExprIr>,
    /// The named arguments (`name = expr`).
    pub named: Vec<(String, ExprIr)>,
}

/// What an expression is.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum ExprKind {
    /// A literal.
    Lit(LitIr),
    /// A variable (one segment) or a path (`Mode::Hub`, `Role::Button`, `px`).
    Path(Vec<String>),
    /// A call: `func(args)`.
    Call {
        /// The callee (usually a path).
        func: Box<ExprIr>,
        /// The arguments.
        args: Vec<ExprIr>,
    },
    /// A method call: `recv.method::<T>(args)`.
    MethodCall {
        /// The receiver.
        recv: Box<ExprIr>,
        /// The method name.
        method: String,
        /// The arguments.
        args: Vec<ExprIr>,
        /// A turbofish type, as text (`Vec<_>`), when given.
        turbofish: Option<String>,
    },
    /// `base.member` (a field name or a tuple index).
    Field {
        /// The value read from.
        base: Box<ExprIr>,
        /// The field name or index.
        member: String,
    },
    /// `base[index]`.
    Index {
        /// The indexed value.
        base: Box<ExprIr>,
        /// The index.
        index: Box<ExprIr>,
    },
    /// A unary operation.
    Unary {
        /// The operator.
        op: UnOp,
        /// The operand.
        expr: Box<ExprIr>,
    },
    /// `&expr`: the value itself here.
    Ref(Box<ExprIr>),
    /// `&mut expr`: the value itself to interpreted code; a host call receives the place
    /// ([`crate::RtVal::MutRef`]) and its writes land there.
    RefMut(Box<ExprIr>),
    /// A binary operation.
    Binary {
        /// The operator.
        op: BinOp,
        /// The left side.
        lhs: Box<ExprIr>,
        /// The right side.
        rhs: Box<ExprIr>,
    },
    /// `target = value`.
    Assign {
        /// What is assigned (a variable, `*var`, a field).
        target: Box<ExprIr>,
        /// The new value.
        value: Box<ExprIr>,
    },
    /// `target op= value`.
    AssignOp {
        /// The operator.
        op: BinOp,
        /// What is assigned.
        target: Box<ExprIr>,
        /// The operand.
        value: Box<ExprIr>,
    },
    /// `if cond { then } else { els }`.
    If {
        /// The condition.
        cond: Box<ExprIr>,
        /// The branch taken when it holds.
        then: BlockIr,
        /// The `else` branch (a block or another `if`).
        els: Option<Box<ExprIr>>,
    },
    /// `if let pat = expr { then } else { els }`.
    IfLet {
        /// The pattern.
        pat: PatIr,
        /// The value matched.
        expr: Box<ExprIr>,
        /// The branch taken on a match.
        then: BlockIr,
        /// The `else` branch.
        els: Option<Box<ExprIr>>,
    },
    /// Rust 2024 `let`-chain: `if cond1 && let pat = expr && cond2 { then } else { els }`.
    IfChain {
        /// Ordered conditions evaluated left-to-right with short-circuiting.
        conds: Vec<CondIr>,
        /// The branch taken when all conditions hold.
        then: BlockIr,
        /// The `else` branch.
        els: Option<Box<ExprIr>>,
    },
    /// `match expr { arms }`.
    Match {
        /// The value matched.
        expr: Box<ExprIr>,
        /// The arms.
        arms: Vec<ArmIr>,
    },
    /// `{ ... }` (also `unsafe`-free labeled and plain blocks).
    Block(BlockIr),
    /// `|params| body` / `move |params| body`.
    Closure {
        /// The parameter patterns.
        params: Arc<Vec<PatIr>>,
        /// The body.
        body: Arc<ExprIr>,
        /// The names of the outer variables the body uses (computed when lowering).
        captures: Arc<Vec<String>>,
        /// `move |params| body`: the closure keeps copies of what it captures. Without `move`
        /// it shares the variables it changes with the function that made it, as in Rust.
        moves: bool,
        /// Captures a `move` closure shares all the same: the variables `&mut` references it
        /// moves point into (filled in by the `&mut` alias pass).
        by_ref: Arc<Vec<String>>,
    },
    /// `async { body }` / `async move { body }`: a future that runs `body` when it is awaited.
    /// (An `async` closure is a closure whose body is one of these; an `async fn` is a function
    /// whose body is one.)
    Async {
        /// The body.
        body: Arc<ExprIr>,
        /// The names of the outer variables the body uses (computed when lowering).
        captures: Arc<Vec<String>>,
    },
    /// `expr.await`.
    Await(Box<ExprIr>),
    /// `(a, b)`.
    Tuple(Vec<ExprIr>),
    /// `[a, b]`.
    Array(Vec<ExprIr>),
    /// `[expr; len]`.
    Repeat {
        /// The repeated value.
        expr: Box<ExprIr>,
        /// How many times.
        len: Box<ExprIr>,
    },
    /// `Path { field: value, ..rest }`.
    Struct {
        /// The struct (or enum variant) path.
        path: Vec<String>,
        /// The fields given.
        fields: Vec<(String, ExprIr)>,
        /// `..rest`.
        rest: Option<Box<ExprIr>>,
    },
    /// `from..to` / `from..=to`.
    Range {
        /// The start.
        from: Option<Box<ExprIr>>,
        /// The end.
        to: Option<Box<ExprIr>>,
        /// `..=`.
        inclusive: bool,
    },
    /// `expr as ty`.
    Cast {
        /// The value.
        expr: Box<ExprIr>,
        /// The target type, as text (`f32`, `usize`).
        ty: String,
    },
    /// `for pat in iter { body }`.
    For {
        /// The loop pattern.
        pat: PatIr,
        /// The iterated value.
        iter: Box<ExprIr>,
        /// The body.
        body: BlockIr,
    },
    /// `while cond { body }`.
    While {
        /// The condition.
        cond: Box<ExprIr>,
        /// The body.
        body: BlockIr,
    },
    /// `loop { body }`.
    Loop(BlockIr),
    /// `break` (with a value in a `loop`).
    Break(Option<Box<ExprIr>>),
    /// `continue`.
    Continue,
    /// `'label: loop`, `'label: while`, `'label: for` (`body` is the loop).
    Labeled {
        /// The label, without its `'`.
        label: String,
        /// The loop.
        body: Box<ExprIr>,
    },
    /// `break 'label` (with a value out of a `loop`).
    BreakTo {
        /// The label of the loop it leaves.
        label: String,
        /// The value.
        value: Option<Box<ExprIr>>,
    },
    /// `continue 'label`.
    ContinueTo(String),
    /// `return expr`.
    Return(Option<Box<ExprIr>>),
    /// `expr?` on an `Option`.
    Try(Box<ExprIr>),
    /// `format!`, `println!`, `eprintln!`, `print!`, `eprint!`, `panic!`: the macro's name and
    /// its parsed format string.
    Format {
        /// The macro name.
        mac: String,
        /// The format string and arguments.
        fmt: FormatIr,
    },
    /// `dbg!(expr)`.
    Dbg(Box<ExprIr>),
    /// An expression the engine refuses where it stands, and why (made when a `&mut` form
    /// would otherwise be a silent copy).
    Refused(String),
}

/// A pattern.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub enum PatIr {
    /// `_`
    Wild,
    /// `..` inside a tuple or slice pattern.
    Rest,
    /// `name`, `mut name`, `ref name`, `name @ sub`.
    Ident {
        /// The binding name.
        name: String,
        /// `name @ sub`.
        sub: Option<Box<PatIr>>,
    },
    /// A literal.
    Lit(LitIr),
    /// `(a, b)`.
    Tuple(Vec<PatIr>),
    /// `Path(a, b)` (also `Some(x)`).
    TupleStruct {
        /// The path.
        path: Vec<String>,
        /// The element patterns.
        elems: Vec<PatIr>,
    },
    /// `Path { a, b: pat, .. }`.
    Struct {
        /// The path.
        path: Vec<String>,
        /// The field patterns.
        fields: Vec<(String, PatIr)>,
    },
    /// A path: a unit variant or constant (`None`, `Mode::Hub`).
    Path(Vec<String>),
    /// `a | b`.
    Or(Vec<PatIr>),
    /// `lo..=hi` / `lo..hi`.
    Range {
        /// The lower bound.
        lo: Option<LitIr>,
        /// The upper bound.
        hi: Option<LitIr>,
        /// `..=`.
        inclusive: bool,
    },
    /// `&pat`.
    Ref(Box<PatIr>),
    /// `[a, b, ..]`.
    Slice(Vec<PatIr>),
    /// `ref mut name`, or `name: &mut T` (the [`PatIr::Ident`] inside): over a place, the name
    /// stands for the part it matched; a closure parameter given a place writes it.
    RefMut(Box<PatIr>),
}

impl ExprIr {
    /// The expression's single-segment variable name, if it is one.
    pub fn as_var(&self) -> Option<&str> {
        match &self.kind {
            ExprKind::Path(p) if p.len() == 1 => Some(&p[0]),
            _ => None,
        }
    }

    /// Every method name called anywhere in the expression (for checking a reload against what
    /// the host knows before it is used).
    pub fn method_names(&self, out: &mut Vec<(String, Span)>) {
        walk_expr(self, &mut |e| {
            if let ExprKind::MethodCall { method, .. } = &e.kind {
                out.push((method.clone(), e.span));
            }
        });
    }
}

impl HotFnIr {
    /// Every method name called in the body, with its position.
    pub fn method_names(&self) -> Vec<(String, Span)> {
        let mut out = Vec::new();
        walk_block(&self.body, &mut |e| {
            if let ExprKind::MethodCall { method, .. } = &e.kind {
                out.push((method.clone(), e.span));
            }
        });
        out
    }

    /// Every function path called in the body (`div`, `px`, `Button::new`), with its position.
    pub fn called_paths(&self) -> Vec<(Vec<String>, Span)> {
        let mut out = Vec::new();
        walk_block(&self.body, &mut |e| {
            if let ExprKind::Call { func, .. } = &e.kind {
                if let ExprKind::Path(p) = &func.kind {
                    // (Not the marks the lowering leaves.)
                    if !p[0].starts_with("__hot_") {
                        out.push((p.clone(), e.span));
                    }
                }
            }
        });
        out
    }
}

/// The names of the variables `body` reads that `params` do not bind: what a closure captures.
/// (Over-approximate: a name bound by an inner `let` that shadows an outer one is listed too.)
pub fn free_variables(params: &[PatIr], body: &ExprIr) -> Vec<String> {
    let mut used = BTreeSet::new();
    walk_expr(body, &mut |e| match &e.kind {
        ExprKind::Path(p) if p.len() == 1 => {
            used.insert(p[0].clone());
        }
        ExprKind::Format { fmt, .. } => {
            for piece in &fmt.pieces {
                if let FmtPiece::Arg(FmtArg {
                    arg: FmtRef::Name(n),
                    ..
                }) = piece
                {
                    used.insert(n.clone());
                }
            }
        }
        _ => {}
    });
    let mut bound = BTreeSet::new();
    for p in params {
        p.bound_names(&mut bound);
    }
    used.into_iter().filter(|n| !bound.contains(n)).collect()
}

impl PatIr {
    /// The names the pattern binds.
    pub fn bound_names(&self, out: &mut BTreeSet<String>) {
        match self {
            PatIr::Ident { name, sub } => {
                out.insert(name.clone());
                if let Some(s) = sub {
                    s.bound_names(out);
                }
            }
            PatIr::Tuple(ps) | PatIr::Or(ps) | PatIr::Slice(ps) => {
                ps.iter().for_each(|p| p.bound_names(out));
            }
            PatIr::TupleStruct { elems, .. } => elems.iter().for_each(|p| p.bound_names(out)),
            PatIr::Struct { fields, .. } => fields.iter().for_each(|(_, p)| p.bound_names(out)),
            PatIr::Ref(p) | PatIr::RefMut(p) => p.bound_names(out),
            PatIr::Wild | PatIr::Rest | PatIr::Lit(_) | PatIr::Path(_) | PatIr::Range { .. } => {}
        }
    }
}

/// Calls `f` on `e` and on every expression inside it.
pub(crate) fn visit_expr(e: &ExprIr, f: &mut dyn FnMut(&ExprIr)) {
    walk_expr(e, f);
}

fn walk_block(b: &BlockIr, f: &mut dyn FnMut(&ExprIr)) {
    for s in &b.stmts {
        match s {
            StmtIr::Let { init, diverge, .. } => {
                if let Some(e) = init {
                    walk_expr(e, f);
                }
                if let Some(e) = diverge {
                    walk_expr(e, f);
                }
            }
            StmtIr::Expr(e) => walk_expr(e, f),
        }
    }
    if let Some(t) = &b.tail {
        walk_expr(t, f);
    }
}

fn walk_expr(e: &ExprIr, f: &mut dyn FnMut(&ExprIr)) {
    f(e);
    match &e.kind {
        ExprKind::Lit(_)
        | ExprKind::Path(_)
        | ExprKind::Continue
        | ExprKind::ContinueTo(_)
        | ExprKind::Refused(_) => {}
        ExprKind::Labeled { body, .. } => walk_expr(body, f),
        ExprKind::BreakTo { value: v, .. } => {
            if let Some(e) = v {
                walk_expr(e, f);
            }
        }
        ExprKind::Call { func, args } => {
            walk_expr(func, f);
            args.iter().for_each(|a| walk_expr(a, f));
        }
        ExprKind::MethodCall { recv, args, .. } => {
            walk_expr(recv, f);
            args.iter().for_each(|a| walk_expr(a, f));
        }
        ExprKind::Field { base, .. } => walk_expr(base, f),
        ExprKind::Index { base, index } => {
            walk_expr(base, f);
            walk_expr(index, f);
        }
        ExprKind::Unary { expr, .. }
        | ExprKind::Ref(expr)
        | ExprKind::RefMut(expr)
        | ExprKind::Cast { expr, .. }
        | ExprKind::Try(expr)
        | ExprKind::Dbg(expr) => walk_expr(expr, f),
        ExprKind::Binary { lhs, rhs, .. } => {
            walk_expr(lhs, f);
            walk_expr(rhs, f);
        }
        ExprKind::Assign { target, value } | ExprKind::AssignOp { target, value, .. } => {
            walk_expr(target, f);
            walk_expr(value, f);
        }
        ExprKind::If { cond, then, els } => {
            walk_expr(cond, f);
            walk_block(then, f);
            if let Some(e) = els {
                walk_expr(e, f);
            }
        }
        ExprKind::IfLet {
            expr, then, els, ..
        } => {
            walk_expr(expr, f);
            walk_block(then, f);
            if let Some(e) = els {
                walk_expr(e, f);
            }
        }
        ExprKind::IfChain { conds, then, els } => {
            for c in conds {
                match c {
                    CondIr::Bool(e) => walk_expr(e, f),
                    CondIr::Let { expr, .. } => walk_expr(expr, f),
                }
            }
            walk_block(then, f);
            if let Some(e) = els {
                walk_expr(e, f);
            }
        }
        ExprKind::Match { expr, arms } => {
            walk_expr(expr, f);
            for a in arms {
                if let Some(g) = &a.guard {
                    walk_expr(g, f);
                }
                walk_expr(&a.body, f);
            }
        }
        ExprKind::Block(b) | ExprKind::Loop(b) => walk_block(b, f),
        ExprKind::Closure { body, .. } | ExprKind::Async { body, .. } => walk_expr(body, f),
        ExprKind::Await(e) => walk_expr(e, f),
        ExprKind::Tuple(items) | ExprKind::Array(items) => {
            items.iter().for_each(|a| walk_expr(a, f));
        }
        ExprKind::Repeat { expr, len } => {
            walk_expr(expr, f);
            walk_expr(len, f);
        }
        ExprKind::Struct { fields, rest, .. } => {
            fields.iter().for_each(|(_, v)| walk_expr(v, f));
            if let Some(r) = rest {
                walk_expr(r, f);
            }
        }
        ExprKind::Range { from, to, .. } => {
            if let Some(e) = from {
                walk_expr(e, f);
            }
            if let Some(e) = to {
                walk_expr(e, f);
            }
        }
        ExprKind::For { iter, body, .. } => {
            walk_expr(iter, f);
            walk_block(body, f);
        }
        ExprKind::While { cond, body } => {
            walk_expr(cond, f);
            walk_block(body, f);
        }
        ExprKind::Break(v) | ExprKind::Return(v) => {
            if let Some(e) = v {
                walk_expr(e, f);
            }
        }
        ExprKind::Format { fmt, .. } => {
            fmt.args.iter().for_each(|a| walk_expr(a, f));
            fmt.named.iter().for_each(|(_, a)| walk_expr(a, f));
        }
    }
}

pub use crate::fmtspec::parse_format_string;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_strings_parse() {
        let p = parse_format_string("a {} b {name:?} {0:.2} {{x}} {:>4}").unwrap();
        assert_eq!(p.len(), 8, "{p:?}");
        assert_eq!(p[0], FmtPiece::Text("a ".into()));
        match &p[3] {
            FmtPiece::Arg(a) => {
                assert_eq!(a.arg, FmtRef::Name("name".into()));
                assert!(a.debug);
            }
            other => panic!("{other:?}"),
        }
        match &p[5] {
            FmtPiece::Arg(a) => assert_eq!(a.precision, Some(2)),
            other => panic!("{other:?}"),
        }
        assert_eq!(p[6], FmtPiece::Text(" {x} ".into()));
        match &p[7] {
            FmtPiece::Arg(a) => {
                assert_eq!(a.width, Some(4));
                assert_eq!(a.align, Some('>'));
            }
            other => panic!("{other:?}"),
        }
        assert!(parse_format_string("{").is_err());
        assert!(parse_format_string("}").is_err());
    }

    #[test]
    fn params_classify_by_type_name() {
        assert_eq!(ParamKind::classify("UiSlots", true), ParamKind::Slots);
        assert_eq!(
            ParamKind::classify("UiCallback", false),
            ParamKind::Callback
        );
        assert_eq!(ParamKind::classify("Window", true), ParamKind::Window);
        assert_eq!(ParamKind::classify("Ui", true), ParamKind::Window);
        assert_eq!(ParamKind::classify("Ui", false), ParamKind::Value);
        assert_eq!(ParamKind::classify("App", true), ParamKind::Cx);
        assert_eq!(ParamKind::classify("App", false), ParamKind::Value);
        assert_eq!(
            ParamKind::classify("CloneCardProps", false),
            ParamKind::Value
        );
    }
}
