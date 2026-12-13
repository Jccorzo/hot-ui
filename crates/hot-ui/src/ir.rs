//! The interpreter's program form: a `#[hot_ui]` function lowered from Rust source into plain,
//! `Send` data with line and column spans (so a watcher thread can parse and the UI thread can
//! run it).

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

/// A position in the source: 1-based line, 1-based column.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Span {
    /// Line, from 1.
    pub line: u32,
    /// Column, from 1.
    pub col: u32,
}

/// Per-file module-level `const` initializers lowered alongside `#[hot_ui]` functions.
#[derive(Clone, Debug, Default)]
pub struct HotFileConsts {
    /// Constant identifier -> lowered initializer expression.
    pub items: HashMap<String, ExprIr>,
}

/// Everything lowered from a single `.rs` source file.
#[derive(Clone, Debug, Default)]
pub struct LoweredFile {
    /// Every `#[hot_ui]` function in the file.
    pub fns: Vec<HotFnIr>,
    /// Best-effort lowered same-file pure helper functions.
    pub helpers: Vec<HotFnIr>,
    /// Best-effort lowered module-level `const` items.
    pub consts: HotFileConsts,
    /// Lowering diagnostics collected for `#[hot_ui]` functions in this file.
    pub errors: Vec<crate::registry::HotDiagnostic>,
}

/// One condition inside an `if` / `while` `let`-chain (`if cond && let pat = expr && cond2`).
#[derive(Clone, Debug)]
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
    /// `&mut Window`.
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
        } else if is_ref_mut && ty_name.ends_with("Window") {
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
pub enum LitIr {
    /// An integer.
    Int(i64),
    /// A float.
    Float(f64),
    /// A string.
    Str(String),
    /// A bool.
    Bool(bool),
    /// A char.
    Char(char),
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

/// A binary operator.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    /// `+`
    Add,
    /// `-`
    Sub,
    /// `*`
    Mul,
    /// `/`
    Div,
    /// `%`
    Rem,
    /// `&&`
    And,
    /// `||`
    Or,
    /// `==`
    Eq,
    /// `!=`
    Ne,
    /// `<`
    Lt,
    /// `<=`
    Le,
    /// `>`
    Gt,
    /// `>=`
    Ge,
    /// `&`
    BitAnd,
    /// `|`
    BitOr,
    /// `^`
    BitXor,
    /// `<<`
    Shl,
    /// `>>`
    Shr,
}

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

/// A piece of a format string.
#[derive(Clone, Debug, PartialEq)]
pub enum FmtPiece {
    /// Literal text.
    Text(String),
    /// A `{...}` placeholder.
    Arg(FmtArg),
}

/// Which argument a placeholder prints.
#[derive(Clone, Debug, PartialEq)]
pub enum FmtRef {
    /// The next positional argument (`{}`).
    Next,
    /// A positional argument by index (`{0}`).
    Index(usize),
    /// A named argument or a captured variable (`{name}`).
    Name(String),
}

/// A `{...}` placeholder.
#[derive(Clone, Debug, PartialEq)]
pub struct FmtArg {
    /// The argument.
    pub arg: FmtRef,
    /// `{:?}` / `{:#?}`.
    pub debug: bool,
    /// `{:.2}`.
    pub precision: Option<usize>,
    /// `{:5}` / `{:>5}` / `{:<5}` / `{:^5}`.
    pub width: Option<usize>,
    /// The alignment character (`<`, `>`, `^`) when given.
    pub align: Option<char>,
    /// `{:05}`.
    pub zero_pad: bool,
}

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
    /// `&expr` / `&mut expr`: the value itself here.
    Ref(Box<ExprIr>),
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
    },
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
}

/// A pattern.
#[derive(Clone, Debug)]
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
                    out.push((p.clone(), e.span));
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
            PatIr::Ref(p) => p.bound_names(out),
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
        ExprKind::Lit(_) | ExprKind::Path(_) | ExprKind::Continue => {}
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
        ExprKind::Closure { body, .. } => walk_expr(body, f),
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

/// Parses a Rust format string (`"{} has {count:>3} items {:?}"`) into pieces. Fails on an
/// unclosed `{` or a stray `}`.
pub fn parse_format_string(s: &str) -> Result<Vec<FmtPiece>, String> {
    let mut pieces = Vec::new();
    let mut text = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' if chars.peek() == Some(&'{') => {
                chars.next();
                text.push('{');
            }
            '}' if chars.peek() == Some(&'}') => {
                chars.next();
                text.push('}');
            }
            '{' => {
                let mut spec = String::new();
                let mut closed = false;
                for d in chars.by_ref() {
                    if d == '}' {
                        closed = true;
                        break;
                    }
                    spec.push(d);
                }
                if !closed {
                    return Err(format!("unclosed `{{` in format string {s:?}"));
                }
                if !text.is_empty() {
                    pieces.push(FmtPiece::Text(std::mem::take(&mut text)));
                }
                pieces.push(FmtPiece::Arg(parse_spec(&spec)?));
            }
            '}' => return Err(format!("unmatched `}}` in format string {s:?}")),
            other => text.push(other),
        }
    }
    if !text.is_empty() {
        pieces.push(FmtPiece::Text(text));
    }
    Ok(pieces)
}

fn parse_spec(spec: &str) -> Result<FmtArg, String> {
    let (name, format) = match spec.split_once(':') {
        Some((n, f)) => (n.trim(), f),
        None => (spec.trim(), ""),
    };
    let arg = if name.is_empty() {
        FmtRef::Next
    } else if let Ok(i) = name.parse::<usize>() {
        FmtRef::Index(i)
    } else {
        FmtRef::Name(name.to_string())
    };
    let mut out = FmtArg {
        arg,
        debug: false,
        precision: None,
        width: None,
        align: None,
        zero_pad: false,
    };
    let mut rest = format;
    if rest.ends_with('?') {
        out.debug = true;
        rest = &rest[..rest.len() - 1];
        rest = rest.trim_end_matches('#');
    }
    let mut chars: Vec<char> = rest.chars().collect();
    // [[fill]align]
    if chars.len() >= 2 && matches!(chars[1], '<' | '>' | '^') {
        out.align = Some(chars[1]);
        chars.drain(0..2);
    } else if !chars.is_empty() && matches!(chars[0], '<' | '>' | '^') {
        out.align = Some(chars[0]);
        chars.remove(0);
    }
    let mut rest: String = chars.into_iter().collect();
    if let Some(stripped) = rest.strip_prefix('#') {
        rest = stripped.to_string();
    }
    if rest.starts_with('0') && rest.len() > 1 {
        out.zero_pad = true;
        rest.remove(0);
    }
    let (width, precision) = match rest.split_once('.') {
        Some((w, p)) => (w.to_string(), Some(p.to_string())),
        None => (rest.clone(), None),
    };
    if !width.is_empty() {
        out.width = Some(
            width
                .parse()
                .map_err(|_| format!("unsupported format spec `{{:{format}}}`"))?,
        );
    }
    if let Some(p) = precision {
        out.precision = Some(
            p.parse()
                .map_err(|_| format!("unsupported format spec `{{:{format}}}`"))?,
        );
    }
    Ok(out)
}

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
        assert_eq!(ParamKind::classify("App", true), ParamKind::Cx);
        assert_eq!(ParamKind::classify("App", false), ParamKind::Value);
        assert_eq!(
            ParamKind::classify("CloneCardProps", false),
            ParamKind::Value
        );
    }
}
