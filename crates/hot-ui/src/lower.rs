//! Reading `#[hot_ui]` functions from Rust source: `syn` parses the file, and each function
//! marked `#[hot_ui]` (or `#[hot_ui::hot_ui]`) is lowered into [`HotFnIr`].

use std::path::Path;

use proc_macro2::Span as PmSpan;
use syn::spanned::Spanned;

use crate::diag::HotDiagnostic;
use crate::ir::*;
use crate::scope::{FileScope, NotLowerable, ScopeBuilder, ScopeFn};

/// Every `#[hot_ui]` function in `source` (free functions, also inside inline modules).
///
/// A syntax error fails the whole file; a function the interpreter cannot run (a construct it
/// does not support) fails with that function's diagnostic in the second list, and the others
/// are still returned.
pub fn lower_file(
    path: &Path,
    source: &str,
) -> Result<(Vec<HotFnIr>, Vec<HotDiagnostic>), HotDiagnostic> {
    let bundle = lower_file_bundle(path, source)?;
    Ok((bundle.fns, bundle.errors))
}

/// Lowers every `#[hot_ui]` function, best-effort same-file pure helper `fn`, and module-level
/// `const` item from `source`.
pub fn lower_file_bundle(path: &Path, source: &str) -> Result<LoweredFile, HotDiagnostic> {
    let (builder, errors) = collect_file(path, source)?;
    let mut bundle = LoweredFile {
        errors,
        ..LoweredFile::default()
    };
    for (name, f) in &builder.helpers {
        if let ScopeFn::Ready(ir) = f {
            if !builder.entries.iter().any(|e| &e.name == name) {
                bundle.helpers.push((**ir).clone());
            }
        }
    }
    for (key, init, _) in &builder.consts {
        if let (false, Ok(expr)) = (key.contains("::"), init) {
            bundle.consts.items.insert(key.clone(), expr.clone());
        }
    }
    bundle.fns = builder.entries;
    Ok(bundle)
}

/// Builds the [`FileScope`] of `source` in one pass: its `#[hot_ui]` functions (each lowers or
/// produces a diagnostic, returned in the second list), and best-effort its other free
/// functions, the associated functions without `self` of its inherent `impl` blocks and its
/// `const` items (an item that does not lower is recorded as not lowerable, never an error
/// here). A syntax error fails the whole file.
pub fn lower_file_scope(
    path: &Path,
    source: &str,
) -> Result<(FileScope, Vec<HotDiagnostic>), HotDiagnostic> {
    let (builder, errors) = collect_file(path, source)?;
    Ok((builder.build(path), errors))
}

std::thread_local! {
    /// The parsed items of each watched file, by path, kept between reloads on this thread.
    static FILE_ITEMS: std::cell::RefCell<std::collections::HashMap<std::path::PathBuf, crate::items::ItemCache>> =
        std::cell::RefCell::new(std::collections::HashMap::new());
}

fn collect_file(
    path: &Path,
    source: &str,
) -> Result<(ScopeBuilder, Vec<HotDiagnostic>), HotDiagnostic> {
    // Items whose text did not change since the last reload of this file are not parsed or
    // lowered again; a source the item scanner cannot cut is parsed whole.
    let cached = FILE_ITEMS.with(|files| {
        let mut files = files.borrow_mut();
        let cache = files.entry(path.to_path_buf()).or_default();
        let items = cache.parse(source);
        if items.is_none() {
            cache.clear();
        }
        items
    });
    if let Some(items) = cached {
        let collect_helpers = items_have_hot_fn(items.iter().map(|(_, p)| &p.item));
        let mode = crate::items::LowerMode::File { collect_helpers };
        let mut builder = ScopeBuilder::default();
        let mut errors = Vec::new();
        for (shift, parsed) in &items {
            let (b, e) = parsed.lowered(path, *shift, mode);
            builder.extend(b);
            errors.extend(e);
        }
        return Ok((builder, errors));
    }
    let file = syn::parse_file(source).map_err(|e| {
        let start = e.span().start();
        HotDiagnostic {
            file: path.to_path_buf(),
            line: start.line as u32,
            col: start.column as u32 + 1,
            message: format!("syntax error: {e}"),
            hint: None,
        }
    })?;
    let mut builder = ScopeBuilder::default();
    let mut errors = Vec::new();
    let collect_helpers = items_have_hot_fn(&file.items);
    collect_items(
        path,
        &file.items,
        collect_helpers,
        &mut builder,
        &mut errors,
    );
    Ok((builder, errors))
}

fn has_cfg_test_attr(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        if a.path().is_ident("test") {
            return true;
        }
        if !a.path().is_ident("cfg") {
            return false;
        }
        a.parse_args::<syn::Ident>()
            .map(|id| id == "test")
            .unwrap_or(false)
    })
}

fn items_have_hot_fn<'a>(items: impl IntoIterator<Item = &'a syn::Item>) -> bool {
    items.into_iter().any(|item| match item {
        syn::Item::Fn(f) => has_hot_attr(&f.attrs),
        syn::Item::Mod(m) if !has_cfg_test_attr(&m.attrs) => m
            .content
            .as_ref()
            .is_some_and(|(_, inner)| items_have_hot_fn(inner.iter())),
        _ => false,
    })
}

fn not_lowerable(d: HotDiagnostic) -> NotLowerable {
    NotLowerable {
        reason: d.message,
        span: Span {
            line: d.line,
            col: d.col,
        },
    }
}

/// Builds the [`FileScope`] of a module given to an embedded engine: every free function (a
/// `#[hot_ui]` attribute changes nothing), the methods of inherent and trait `impl` blocks
/// (`self` is the first parameter) and every `const`. A function that does not lower is
/// recorded as not lowerable and reported only when called.
pub(crate) fn lower_module_scope(path: &Path, file: &syn::File) -> FileScope {
    let mut builder = ScopeBuilder::default();
    let mut errors = Vec::new();
    collect_items_mode(path, &file.items, true, true, &mut builder, &mut errors);
    builder.build(path)
}

/// Lowers one item parsed on its own, with `shift` lines before it in the file;
/// [`ScopeBuilder::extend`] joins the items in order.
pub(crate) fn lower_item(
    path: &Path,
    shift: u32,
    item: &syn::Item,
    mode: crate::items::LowerMode,
) -> (ScopeBuilder, Vec<HotDiagnostic>) {
    let (collect_helpers, engine) = match mode {
        crate::items::LowerMode::Module => (true, true),
        crate::items::LowerMode::File { collect_helpers } => (collect_helpers, false),
    };
    let mut builder = ScopeBuilder::default();
    let mut errors = Vec::new();
    with_line_shift(shift, || {
        collect_items_mode(
            path,
            std::slice::from_ref(item),
            collect_helpers,
            engine,
            &mut builder,
            &mut errors,
        )
    });
    (builder, errors)
}

fn collect_items(
    path: &Path,
    items: &[syn::Item],
    collect_helpers: bool,
    out: &mut ScopeBuilder,
    errors: &mut Vec<HotDiagnostic>,
) {
    collect_items_mode(path, items, collect_helpers, false, out, errors)
}

fn collect_items_mode(
    path: &Path,
    items: &[syn::Item],
    collect_helpers: bool,
    engine: bool,
    out: &mut ScopeBuilder,
    errors: &mut Vec<HotDiagnostic>,
) {
    let lower = Lower {
        path,
        self_ty: None,
    };
    // Collects the `use`s of the function bodies, taken at the end by the call that started
    // collecting (an inline `mod` adds to its module's list).
    let collecting = engine
        && BLOCK_USES.with(|b| {
            let mut b = b.borrow_mut();
            b.is_none() && b.insert(Vec::new()).is_empty()
        });
    for item in items {
        match item {
            syn::Item::Fn(f) if !engine && has_hot_attr(&f.attrs) => {
                match lower_fn(path, None, &f.sig, &f.block) {
                    Ok(ir) => out.entries.push(ir),
                    Err(e) => {
                        out.failed_entries
                            .push((f.sig.ident.to_string(), not_lowerable(e.clone())));
                        errors.push(e);
                    }
                }
            }
            syn::Item::Fn(f) if collect_helpers && !has_cfg_test_attr(&f.attrs) => {
                // Best-effort: an unannotated function may use code the interpreter does not
                // support; that is recorded and only reported if a view calls it.
                out.helpers.push((
                    f.sig.ident.to_string(),
                    lower_helper(path, None, &f.sig, &f.block, engine),
                ));
            }
            syn::Item::Const(c) if collect_helpers && !has_cfg_test_attr(&c.attrs) => {
                out.consts.push((
                    c.ident.to_string(),
                    lower.expr(&c.expr).map_err(not_lowerable),
                    span_of(c.ident.span()),
                ));
            }
            syn::Item::Impl(imp)
                if collect_helpers
                    && (engine || imp.trait_.is_none())
                    && !has_cfg_test_attr(&imp.attrs) =>
            {
                collect_impl(path, imp, out, engine);
            }
            syn::Item::Mod(m) if !has_cfg_test_attr(&m.attrs) => {
                if let Some((_, inner)) = &m.content {
                    if engine {
                        out.inline_mods.push(m.ident.to_string());
                    }
                    collect_items_mode(path, inner, collect_helpers, engine, out, errors);
                }
            }
            syn::Item::Struct(_) | syn::Item::Enum(_) if !has_cfg_test_attr(item_attrs(item)) => {
                if let Some(decl) = crate::types::TypeDecl::from_syn(item) {
                    out.types.retain(|d| d.name != decl.name);
                    out.types.push(decl);
                }
            }
            syn::Item::Type(alias) if !has_cfg_test_attr(&alias.attrs) => {
                let name = alias.ident.to_string();
                out.aliases.retain(|(n, _)| *n != name);
                out.aliases
                    .push((name, crate::types::TypeHint::from_syn(&alias.ty)));
            }
            syn::Item::Use(u) if !engine => {
                collect_use(
                    &u.tree,
                    &mut Vec::new(),
                    u.leading_colon.is_some(),
                    false,
                    &mut out.file_uses,
                );
            }
            syn::Item::Use(u) if engine => {
                let mut imports = Vec::new();
                collect_use(
                    &u.tree,
                    &mut Vec::new(),
                    u.leading_colon.is_some(),
                    false,
                    &mut imports,
                );
                add_imports(out, imports);
            }
            _ => {}
        }
    }
    if collecting {
        // The `use`s written inside the function bodies lowered above.
        let block_uses = BLOCK_USES.with(|b| b.borrow_mut().take());
        if let Some(imports) = block_uses {
            add_imports(out, imports);
        }
    }
}

/// Records `imports` in `out`: every one with its place, and the named ones by name.
fn add_imports(out: &mut ScopeBuilder, imports: Vec<crate::resolve::Import>) {
    for imp in &imports {
        if let Some(local) = &imp.local {
            out.uses.insert(local.clone(), imp.path.clone());
        }
    }
    out.imports.extend(imports);
}

std::thread_local! {
    /// The `use`s met inside function bodies while an embedded engine's items are lowered:
    /// they apply to the whole module.
    static BLOCK_USES: std::cell::RefCell<Option<Vec<crate::resolve::Import>>> =
        const { std::cell::RefCell::new(None) };
}

fn item_attrs(item: &syn::Item) -> &[syn::Attribute] {
    match item {
        syn::Item::Struct(s) => &s.attrs,
        syn::Item::Enum(e) => &e.attrs,
        _ => &[],
    }
}

/// Records the names a `use` tree brings into scope, with the path of each and its place.
fn collect_use(
    tree: &syn::UseTree,
    prefix: &mut Vec<String>,
    absolute: bool,
    in_block: bool,
    out: &mut Vec<crate::resolve::Import>,
) {
    let import = |local: Option<String>, path: Vec<String>, at: PmSpan| crate::resolve::Import {
        local,
        path,
        absolute,
        span: span_of(at),
        in_block,
    };
    match tree {
        syn::UseTree::Path(p) => {
            prefix.push(p.ident.to_string());
            collect_use(&p.tree, prefix, absolute, in_block, out);
            prefix.pop();
        }
        // `use a::b::{self}` imports `b`.
        syn::UseTree::Name(n) if n.ident == "self" => {
            if let Some(last) = prefix.last() {
                out.push(import(Some(last.clone()), prefix.clone(), n.ident.span()));
            }
        }
        syn::UseTree::Name(n) => {
            let mut full = prefix.clone();
            full.push(n.ident.to_string());
            out.push(import(Some(n.ident.to_string()), full, n.ident.span()));
        }
        // `use a::Trait as _;` brings no name into scope.
        syn::UseTree::Rename(r) if r.rename == "_" => {}
        syn::UseTree::Rename(r) => {
            let mut full = prefix.clone();
            if r.ident != "self" {
                full.push(r.ident.to_string());
            }
            out.push(import(Some(r.rename.to_string()), full, r.ident.span()));
        }
        syn::UseTree::Group(g) => {
            for t in &g.items {
                collect_use(t, prefix, absolute, in_block, out);
            }
        }
        syn::UseTree::Glob(g) => {
            if !prefix.is_empty() {
                out.push(import(None, prefix.clone(), g.star_token.span));
            }
        }
    }
}

/// The associated functions and consts of an inherent `impl` block, with `Self` read as the
/// block's type.
fn collect_impl(path: &Path, imp: &syn::ItemImpl, out: &mut ScopeBuilder, engine: bool) {
    let (ty, _) = type_shape(&imp.self_ty);
    if ty.is_empty() {
        return;
    }
    let lower = Lower {
        path,
        self_ty: Some(&ty),
    };
    for item in &imp.items {
        match item {
            syn::ImplItem::Fn(f) if !has_cfg_test_attr(&f.attrs) => {
                let lowered = match f.sig.receiver() {
                    Some(_) if engine => lower_helper(path, Some(&ty), &f.sig, &f.block, true),
                    Some(r) => ScopeFn::NotLowerable(NotLowerable {
                        reason: "it takes `self`; a hot view can call associated functions \
                                 without `self` (`Type::name(..)`)"
                            .into(),
                        span: span_of(r.span()),
                    }),
                    None => lower_helper(path, Some(&ty), &f.sig, &f.block, engine),
                };
                out.assoc
                    .push(((ty.clone(), f.sig.ident.to_string()), lowered));
            }
            syn::ImplItem::Const(c) if !has_cfg_test_attr(&c.attrs) => {
                out.consts.push((
                    format!("{ty}::{}", c.ident),
                    lower.expr(&c.expr).map_err(not_lowerable),
                    span_of(c.ident.span()),
                ));
            }
            _ => {}
        }
    }
}

fn lower_helper(
    path: &Path,
    self_ty: Option<&str>,
    sig: &syn::Signature,
    block: &syn::Block,
    allow_self: bool,
) -> ScopeFn {
    let unsupported = |span: PmSpan, reason: &str| {
        ScopeFn::NotLowerable(NotLowerable {
            reason: reason.to_string(),
            span: span_of(span),
        })
    };
    if let Some(u) = &sig.unsafety {
        return unsupported(u.span(), "`unsafe fn` is not supported in a hot view");
    }
    match lower_fn_mode(path, self_ty, sig, block, allow_self) {
        Ok(ir) => ScopeFn::Ready(std::sync::Arc::new(ir)),
        Err(e) => ScopeFn::NotLowerable(not_lowerable(e)),
    }
}

/// Whether the attributes hold `#[hot_ui]` / `#[hot_ui::hot_ui]` / `#[hot_ui(...)]`.
pub fn has_hot_attr(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path()
            .segments
            .last()
            .is_some_and(|s| s.ident == "hot_ui")
    })
}

struct Lower<'a> {
    path: &'a Path,
    /// The type of the `impl` block being lowered: a leading `Self` in a path names it.
    self_ty: Option<&'a str>,
}

type LResult<T> = Result<T, HotDiagnostic>;

std::thread_local! {
    /// Lines before the item being lowered, when it was parsed on its own (see
    /// [`lower_module_items`]).
    static LINE_SHIFT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Runs `f` with spans of items parsed on their own moved down by `lines`.
pub(crate) fn with_line_shift<T>(lines: u32, f: impl FnOnce() -> T) -> T {
    let before = LINE_SHIFT.with(|s| s.replace(lines));
    let out = f();
    LINE_SHIFT.with(|s| s.set(before));
    out
}

/// Where `s` starts in the file.
pub(crate) fn span_of(s: PmSpan) -> Span {
    let start = s.start();
    Span {
        line: start.line as u32 + LINE_SHIFT.with(std::cell::Cell::get),
        col: start.column as u32 + 1,
    }
}

impl Lower<'_> {
    /// The segments of `p`, with a leading `Self` replaced by the `impl` block's type.
    fn path_segs(&self, p: &syn::Path) -> Vec<String> {
        let mut segs = path_segments(p);
        if let (Some(ty), Some(first)) = (self.self_ty, segs.first_mut()) {
            if first == "Self" {
                *first = ty.to_string();
            }
        }
        segs
    }

    fn err<T>(&self, s: PmSpan, message: impl Into<String>) -> LResult<T> {
        let sp = span_of(s);
        Err(HotDiagnostic {
            file: self.path.to_path_buf(),
            line: sp.line,
            col: sp.col,
            message: message.into(),
            hint: None,
        })
    }

    /// Whether receiver `r` is a `&mut` to the value: `&mut self`, `self: &mut Self`,
    /// `self: &mut Card`. A receiver behind a pointer (`self: Box<Self>`) is refused.
    fn receiver_by_mut_ref(&self, r: &syn::Receiver) -> LResult<bool> {
        if r.colon_token.is_none() {
            return Ok(r.reference.is_some() && r.mutability.is_some());
        }
        fn plain(mut ty: &syn::Type) -> &syn::Type {
            while let syn::Type::Paren(syn::TypeParen { elem, .. })
            | syn::Type::Group(syn::TypeGroup { elem, .. }) = ty
            {
                ty = elem;
            }
            ty
        }
        let (inner, by_mut) = match plain(&r.ty) {
            syn::Type::Reference(t) => (plain(&t.elem), t.mutability.is_some()),
            t => (t, false),
        };
        let itself = match inner {
            syn::Type::Path(p) if p.qself.is_none() => p.path.segments.last().is_some_and(|s| {
                !["Box", "Rc", "Arc", "Pin"].contains(&s.ident.to_string().as_str())
            }),
            _ => false,
        };
        if !itself {
            return self.err(
                r.ty.span(),
                format!(
                    "a method that takes `self: {}` is not supported in a hot view: take `self`, \
                     `&self` or `&mut self`",
                    tokens_text(&r.ty)
                ),
            );
        }
        Ok(by_mut)
    }

    /// `kind`, a loop, with its label if it has one.
    fn labeled(&self, label: Option<&syn::Label>, kind: ExprKind, span: Span) -> ExprKind {
        match label {
            Some(l) => ExprKind::Labeled {
                label: l.name.ident.to_string(),
                body: Box::new(ExprIr { kind, span }),
            },
            None => kind,
        }
    }

    fn expr(&self, e: &syn::Expr) -> LResult<ExprIr> {
        let span = span_of(e.span());
        let kind = match e {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::ByteStr(b),
                ..
            }) => ExprKind::Array(
                b.value()
                    .into_iter()
                    .map(|byte| ExprIr {
                        kind: ExprKind::Lit(LitIr::Int(i64::from(byte))),
                        span,
                    })
                    .collect(),
            ),
            syn::Expr::Lit(l) => ExprKind::Lit(self.lit(&l.lit)?),
            syn::Expr::Path(p) => {
                if p.qself.is_some() {
                    return self.err(
                        e.span(),
                        "qualified paths (`<T as Trait>::x`) are not supported",
                    );
                }
                ExprKind::Path(self.path_segs(&p.path))
            }
            syn::Expr::Call(c) => ExprKind::Call {
                func: Box::new(self.expr(&c.func)?),
                args: c
                    .args
                    .iter()
                    .map(|a| self.expr(a))
                    .collect::<LResult<_>>()?,
            },
            syn::Expr::MethodCall(m) => {
                let method = m.method.to_string();
                // `5i64.checked_sub(7)`: the type written there, in the turbofish's place.
                let written = SIGNED_SUBS
                    .contains(&method.as_str())
                    .then(|| {
                        written_signed(&m.receiver).or_else(|| written_signed(m.args.first()?))
                    })
                    .flatten();
                ExprKind::MethodCall {
                    recv: Box::new(self.expr(&m.receiver)?),
                    method,
                    args: m
                        .args
                        .iter()
                        .map(|a| self.expr(a))
                        .collect::<LResult<_>>()?,
                    turbofish: m.turbofish.as_ref().map(tokens_text).or(written),
                }
            }
            syn::Expr::Field(f) => ExprKind::Field {
                base: Box::new(self.expr(&f.base)?),
                member: match &f.member {
                    syn::Member::Named(i) => i.to_string(),
                    syn::Member::Unnamed(i) => i.index.to_string(),
                },
            },
            syn::Expr::Index(i) => ExprKind::Index {
                base: Box::new(self.expr(&i.expr)?),
                index: Box::new(self.expr(&i.index)?),
            },
            syn::Expr::Unary(u) => {
                let op = match u.op {
                    syn::UnOp::Not(_) => UnOp::Not,
                    syn::UnOp::Neg(_) => UnOp::Neg,
                    syn::UnOp::Deref(_) => UnOp::Deref,
                    _ => return self.err(e.span(), "unsupported unary operator"),
                };
                // A negated integer literal is checked against its type's negative bound, and
                // `-9223372036854775808` is `i64::MIN` itself (its digits alone do not fit).
                if let (
                    UnOp::Neg,
                    syn::Expr::Lit(syn::ExprLit {
                        lit: syn::Lit::Int(i),
                        ..
                    }),
                ) = (op, &*u.expr)
                {
                    match self.int_lit(i, true, e.span())? {
                        LitIr::Int(v) if v < 0 && v != i64::MIN => ExprKind::Unary {
                            op,
                            expr: Box::new(ExprIr {
                                kind: ExprKind::Lit(LitIr::Int(-v)),
                                span: span_of(i.span()),
                            }),
                        },
                        lit => ExprKind::Lit(lit),
                    }
                } else {
                    ExprKind::Unary {
                        op,
                        expr: Box::new(self.expr(&u.expr)?),
                    }
                }
            }
            syn::Expr::Reference(r) if r.mutability.is_some() => {
                ExprKind::RefMut(Box::new(self.expr(&r.expr)?))
            }
            syn::Expr::Reference(r) => ExprKind::Ref(Box::new(self.expr(&r.expr)?)),
            syn::Expr::Binary(b) => {
                if let Some(op) = assign_op(&b.op) {
                    ExprKind::AssignOp {
                        op,
                        target: Box::new(self.expr(&b.left)?),
                        value: Box::new(self.expr(&b.right)?),
                    }
                } else {
                    let Some(op) = bin_op(&b.op) else {
                        return self.err(e.span(), "unsupported binary operator");
                    };
                    ExprKind::Binary {
                        op,
                        lhs: Box::new(self.expr(&b.left)?),
                        rhs: Box::new(self.expr(&b.right)?),
                    }
                }
            }
            syn::Expr::Assign(a) => ExprKind::Assign {
                target: Box::new(self.expr(&a.left)?),
                value: Box::new(self.expr(&a.right)?),
            },
            syn::Expr::If(i) => self.if_expr(i)?,
            syn::Expr::Match(m) => ExprKind::Match {
                expr: Box::new(self.expr(&m.expr)?),
                arms: m
                    .arms
                    .iter()
                    .map(|a| {
                        Ok(ArmIr {
                            pat: self.pat(&a.pat)?,
                            guard: match &a.guard {
                                Some((_, g)) => Some(self.expr(g)?),
                                None => None,
                            },
                            body: self.expr(&a.body)?,
                        })
                    })
                    .collect::<LResult<_>>()?,
            },
            syn::Expr::Block(b) => {
                if b.label.is_some() {
                    return self.err(
                        e.span(),
                        "a labeled block (`'a: { .. }`) is not supported in a hot view: use a \
                         labeled `loop` that ends in `break`",
                    );
                }
                ExprKind::Block(self.block(&b.block)?)
            }
            syn::Expr::Closure(c) => {
                let params: Vec<PatIr> = c
                    .inputs
                    .iter()
                    .map(|p| self.pat(p))
                    .collect::<LResult<_>>()?;
                let mut body = self.expr(&c.body)?;
                let marks: Vec<StmtIr> =
                    c.inputs.iter().filter_map(|p| int_mark(p, None)).collect();
                if !marks.is_empty() {
                    let mut names = Vec::new();
                    body.method_names(&mut names);
                    if names.iter().any(|(m, _)| SIGNED_SUBS.contains(&m.as_str())) {
                        let (span, tail) = (body.span, Some(Box::new(body)));
                        let kind = ExprKind::Block(BlockIr { stmts: marks, tail });
                        body = ExprIr { kind, span };
                    }
                }
                // `async |args| body` is `|args| async move { body }`.
                if c.asyncness.is_some() {
                    let captures = free_variables(&[], &body);
                    let span = body.span;
                    body = ExprIr {
                        kind: ExprKind::Async {
                            body: std::sync::Arc::new(body),
                            captures: std::sync::Arc::new(captures),
                        },
                        span,
                    };
                }
                let captures = free_variables(&params, &body);
                ExprKind::Closure {
                    params: std::sync::Arc::new(params),
                    body: std::sync::Arc::new(body),
                    captures: std::sync::Arc::new(captures),
                    moves: c.capture.is_some(),
                    by_ref: std::sync::Arc::new(Vec::new()),
                }
            }
            syn::Expr::Tuple(t) => ExprKind::Tuple(
                t.elems
                    .iter()
                    .map(|a| self.expr(a))
                    .collect::<LResult<_>>()?,
            ),
            syn::Expr::Array(a) => ExprKind::Array(
                a.elems
                    .iter()
                    .map(|x| self.expr(x))
                    .collect::<LResult<_>>()?,
            ),
            syn::Expr::Repeat(r) => ExprKind::Repeat {
                expr: Box::new(self.expr(&r.expr)?),
                len: Box::new(self.expr(&r.len)?),
            },
            syn::Expr::Struct(s) => {
                if s.qself.is_some() {
                    return self.err(e.span(), "qualified struct paths are not supported");
                }
                ExprKind::Struct {
                    path: self.path_segs(&s.path),
                    fields: s
                        .fields
                        .iter()
                        .map(|f| {
                            let name = match &f.member {
                                syn::Member::Named(i) => i.to_string(),
                                syn::Member::Unnamed(i) => i.index.to_string(),
                            };
                            Ok((name, self.expr(&f.expr)?))
                        })
                        .collect::<LResult<_>>()?,
                    rest: match &s.rest {
                        Some(r) => Some(Box::new(self.expr(r)?)),
                        None => None,
                    },
                }
            }
            syn::Expr::Range(r) => ExprKind::Range {
                from: match &r.start {
                    Some(x) => Some(Box::new(self.expr(x)?)),
                    None => None,
                },
                to: match &r.end {
                    Some(x) => Some(Box::new(self.expr(x)?)),
                    None => None,
                },
                inclusive: matches!(r.limits, syn::RangeLimits::Closed(_)),
            },
            syn::Expr::Cast(c) => ExprKind::Cast {
                expr: Box::new(self.expr(&c.expr)?),
                ty: tokens_text(&c.ty),
            },
            syn::Expr::ForLoop(f) => self.labeled(
                f.label.as_ref(),
                ExprKind::For {
                    pat: self.pat(&f.pat)?,
                    iter: Box::new(self.expr(&f.expr)?),
                    body: self.block(&f.body)?,
                },
                span,
            ),
            syn::Expr::While(w) => {
                let kind = if contains_let_expr(&w.cond) {
                    let mut conds = Vec::new();
                    self.flatten_cond_chain(&w.cond, &mut conds)?;
                    let body = self.block(&w.body)?;
                    ExprKind::Loop(BlockIr {
                        stmts: Vec::new(),
                        tail: Some(Box::new(ExprIr {
                            kind: ExprKind::IfChain {
                                conds,
                                then: body,
                                els: Some(Box::new(ExprIr {
                                    kind: ExprKind::Break(None),
                                    span,
                                })),
                            },
                            span,
                        })),
                    })
                } else {
                    ExprKind::While {
                        cond: Box::new(self.expr(&w.cond)?),
                        body: self.block(&w.body)?,
                    }
                };
                self.labeled(w.label.as_ref(), kind, span)
            }
            syn::Expr::Loop(l) => {
                let kind = ExprKind::Loop(self.block(&l.body)?);
                self.labeled(l.label.as_ref(), kind, span)
            }
            syn::Expr::Break(b) => {
                let value = match &b.expr {
                    Some(x) => Some(Box::new(self.expr(x)?)),
                    None => None,
                };
                match &b.label {
                    Some(l) => ExprKind::BreakTo {
                        label: l.ident.to_string(),
                        value,
                    },
                    None => ExprKind::Break(value),
                }
            }
            syn::Expr::Continue(c) => match &c.label {
                Some(l) => ExprKind::ContinueTo(l.ident.to_string()),
                None => ExprKind::Continue,
            },
            syn::Expr::Return(r) => ExprKind::Return(match &r.expr {
                Some(x) => Some(Box::new(self.expr(x)?)),
                None => None,
            }),
            syn::Expr::Try(t) => ExprKind::Try(Box::new(self.expr(&t.expr)?)),
            syn::Expr::Paren(p) => return self.expr(&p.expr),
            syn::Expr::Group(g) => return self.expr(&g.expr),
            syn::Expr::Macro(m) => return self.mac(&m.mac),
            syn::Expr::Let(_) => {
                return self.err(
                    e.span(),
                    "`let` here is not supported outside `if` / `while` conditions",
                )
            }
            syn::Expr::Unsafe(_) => return self.err(e.span(), "`unsafe` is not supported"),
            syn::Expr::Async(a) => {
                let body = ExprIr {
                    kind: ExprKind::Block(self.block(&a.block)?),
                    span,
                };
                let captures = free_variables(&[], &body);
                ExprKind::Async {
                    body: std::sync::Arc::new(body),
                    captures: std::sync::Arc::new(captures),
                }
            }
            syn::Expr::Await(a) => ExprKind::Await(Box::new(self.expr(&a.base)?)),
            _ => return self.err(e.span(), "this expression is not supported in a hot view"),
        };
        Ok(ExprIr { kind, span })
    }

    fn if_expr(&self, i: &syn::ExprIf) -> LResult<ExprKind> {
        let els = match &i.else_branch {
            Some((_, e)) => Some(Box::new(self.expr(e)?)),
            None => None,
        };
        let then = self.block(&i.then_branch)?;
        if let syn::Expr::Let(l) = &*i.cond {
            return Ok(ExprKind::IfLet {
                pat: self.pat(&l.pat)?,
                expr: Box::new(self.expr(&l.expr)?),
                then,
                els,
            });
        }
        if contains_let_expr(&i.cond) {
            let mut conds = Vec::new();
            self.flatten_cond_chain(&i.cond, &mut conds)?;
            return Ok(ExprKind::IfChain { conds, then, els });
        }
        Ok(ExprKind::If {
            cond: Box::new(self.expr(&i.cond)?),
            then,
            els,
        })
    }

    fn flatten_cond_chain(&self, expr: &syn::Expr, out: &mut Vec<CondIr>) -> LResult<()> {
        match expr {
            syn::Expr::Binary(b) if matches!(b.op, syn::BinOp::And(_)) => {
                self.flatten_cond_chain(&b.left, out)?;
                self.flatten_cond_chain(&b.right, out)?;
                Ok(())
            }
            syn::Expr::Let(l) => {
                out.push(CondIr::Let {
                    pat: self.pat(&l.pat)?,
                    expr: Box::new(self.expr(&l.expr)?),
                });
                Ok(())
            }
            syn::Expr::Paren(p) if contains_let_expr(&p.expr) => {
                self.flatten_cond_chain(&p.expr, out)
            }
            syn::Expr::Group(g) if contains_let_expr(&g.expr) => {
                self.flatten_cond_chain(&g.expr, out)
            }
            other => {
                out.push(CondIr::Bool(self.expr(other)?));
                Ok(())
            }
        }
    }

    fn block(&self, b: &syn::Block) -> LResult<BlockIr> {
        let mut out = BlockIr::default();
        let n = b.stmts.len();
        for (ix, s) in b.stmts.iter().enumerate() {
            match s {
                syn::Stmt::Local(l) => {
                    out.stmts.push(StmtIr::Let {
                        pat: self.pat(&l.pat)?,
                        init: match &l.init {
                            Some(init) => {
                                let mut e = self.expr(&init.expr)?;
                                if let syn::Pat::Type(t) = &l.pat {
                                    collect_into(&mut e, &t.ty);
                                }
                                Some(e)
                            }
                            None => None,
                        },
                        diverge: match l.init.as_ref().and_then(|i| i.diverge.as_ref()) {
                            Some((_, d)) => Some(Box::new(self.expr(d)?)),
                            None => None,
                        },
                    });
                    out.stmts
                        .extend(int_mark(&l.pat, l.init.as_ref().map(|i| &*i.expr)));
                }
                syn::Stmt::Expr(e, semi) => {
                    let lowered = self.expr(e)?;
                    if semi.is_none() && ix + 1 == n {
                        out.tail = Some(Box::new(lowered));
                    } else {
                        out.stmts.push(StmtIr::Expr(lowered));
                    }
                }
                syn::Stmt::Macro(m) => {
                    let lowered = self.mac(&m.mac)?;
                    if m.semi_token.is_none() && ix + 1 == n {
                        out.tail = Some(Box::new(lowered));
                    } else {
                        out.stmts.push(StmtIr::Expr(lowered));
                    }
                }
                syn::Stmt::Item(syn::Item::Const(c)) => out.stmts.push(StmtIr::Let {
                    pat: PatIr::Ident {
                        name: c.ident.to_string(),
                        sub: None,
                    },
                    init: Some(self.expr(&c.expr)?),
                    diverge: None,
                }),
                // In an embedded engine's module it applies to the whole module (see
                // `collect_items_mode`); a watched file resolves paths without it.
                syn::Stmt::Item(syn::Item::Use(u)) => BLOCK_USES.with(|b| {
                    if let Some(out) = b.borrow_mut().as_mut() {
                        collect_use(
                            &u.tree,
                            &mut Vec::new(),
                            u.leading_colon.is_some(),
                            true,
                            out,
                        );
                    }
                }),
                syn::Stmt::Item(item) => {
                    return self.err(
                        item.span(),
                        "items (fn, struct, enum, impl) inside a hot view are not supported; \
                         move them out of the #[hot_ui] function",
                    )
                }
            }
        }
        Ok(out)
    }

    fn mac(&self, m: &syn::Macro) -> LResult<ExprIr> {
        let name = m
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .unwrap_or_default();
        let span = span_of(m.span());
        let parse_args = || -> LResult<Vec<syn::Expr>> {
            let parsed = m.parse_body_with(
                syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated,
            );
            match parsed {
                Ok(p) => Ok(p.into_iter().collect()),
                Err(e) => self.err(e.span(), format!("in `{name}!`: {e}")),
            }
        };
        let kind = match name.as_str() {
            "format" | "println" | "eprintln" | "print" | "eprint" | "panic" | "unreachable"
            | "todo" => {
                let args = parse_args()?;
                ExprKind::Format {
                    mac: name.clone(),
                    fmt: self.format_args(m, &name, &args)?,
                }
            }
            "dbg" => {
                let mut args = parse_args()?;
                if args.len() != 1 {
                    return self.err(m.span(), "`dbg!` takes one expression here");
                }
                ExprKind::Dbg(Box::new(self.expr(&args.remove(0))?))
            }
            "vec" => {
                // `vec![x; n]` or `vec![a, b]`.
                if let Ok(rep) = syn::parse2::<syn::ExprRepeat>(quote_bracketed(&m.tokens)) {
                    ExprKind::Repeat {
                        expr: Box::new(self.expr(&rep.expr)?),
                        len: Box::new(self.expr(&rep.len)?),
                    }
                } else {
                    ExprKind::Array(
                        parse_args()?
                            .iter()
                            .map(|a| self.expr(a))
                            .collect::<LResult<_>>()?,
                    )
                }
            }
            "matches" => {
                // `matches!(expr, pat)` / `matches!(expr, pat if guard)`.
                let parsed = m.parse_body_with(|input: syn::parse::ParseStream| {
                    let e: syn::Expr = input.parse()?;
                    input.parse::<syn::Token![,]>()?;
                    let p = syn::Pat::parse_multi_with_leading_vert(input)?;
                    let guard = if input.peek(syn::Token![if]) {
                        input.parse::<syn::Token![if]>()?;
                        Some(input.parse::<syn::Expr>()?)
                    } else {
                        None
                    };
                    let _ = input.parse::<Option<syn::Token![,]>>()?;
                    Ok((e, p, guard))
                });
                let (e, p, guard) = match parsed {
                    Ok(v) => v,
                    Err(err) => return self.err(err.span(), format!("in `matches!`: {err}")),
                };
                let lit = |b| ExprIr {
                    kind: ExprKind::Lit(LitIr::Bool(b)),
                    span,
                };
                ExprKind::Match {
                    expr: Box::new(self.expr(&e)?),
                    arms: vec![
                        ArmIr {
                            pat: self.pat(&p)?,
                            guard: match &guard {
                                Some(g) => Some(self.expr(g)?),
                                None => None,
                            },
                            body: lit(true),
                        },
                        ArmIr {
                            pat: PatIr::Wild,
                            guard: None,
                            body: lit(false),
                        },
                    ],
                }
            }
            other => {
                return self.err(
                    m.span(),
                    format!(
                        "macro `{other}!` is not supported in a hot view (supported: format!, \
                         println!, eprintln!, print!, eprint!, dbg!, vec!, matches!, panic!)"
                    ),
                )
            }
        };
        Ok(ExprIr { kind, span })
    }

    fn format_args(&self, m: &syn::Macro, name: &str, args: &[syn::Expr]) -> LResult<FormatIr> {
        if args.is_empty() {
            return Ok(FormatIr {
                pieces: Vec::new(),
                args: Vec::new(),
                named: Vec::new(),
            });
        }
        let syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(fmt),
            ..
        }) = &args[0]
        else {
            return self.err(
                m.span(),
                format!("`{name}!` needs a string literal as its first argument"),
            );
        };
        let pieces = match parse_format_string(&fmt.value()) {
            Ok(p) => p,
            Err(msg) => return self.err(fmt.span(), msg),
        };
        let mut positional = Vec::new();
        let mut named = Vec::new();
        for a in &args[1..] {
            if let syn::Expr::Assign(assign) = a {
                if let syn::Expr::Path(p) = &*assign.left {
                    if let Some(id) = p.path.get_ident() {
                        named.push((id.to_string(), self.expr(&assign.right)?));
                        continue;
                    }
                }
            }
            positional.push(self.expr(a)?);
        }
        Ok(FormatIr {
            pieces,
            args: positional,
            named,
        })
    }

    fn pat(&self, p: &syn::Pat) -> LResult<PatIr> {
        Ok(match p {
            syn::Pat::Wild(_) => PatIr::Wild,
            syn::Pat::Rest(_) => PatIr::Rest,
            syn::Pat::Ident(i) => {
                let ident = PatIr::Ident {
                    name: i.ident.to_string(),
                    sub: match &i.subpat {
                        Some((_, s)) => Some(Box::new(self.pat(s)?)),
                        None => None,
                    },
                };
                if i.by_ref.is_some() && i.mutability.is_some() {
                    PatIr::RefMut(Box::new(ident))
                } else {
                    ident
                }
            }
            syn::Pat::Lit(l) => PatIr::Lit(self.lit(&l.lit)?),
            syn::Pat::Tuple(t) => PatIr::Tuple(
                t.elems
                    .iter()
                    .map(|x| self.pat(x))
                    .collect::<LResult<_>>()?,
            ),
            syn::Pat::TupleStruct(t) => PatIr::TupleStruct {
                path: self.path_segs(&t.path),
                elems: t
                    .elems
                    .iter()
                    .map(|x| self.pat(x))
                    .collect::<LResult<_>>()?,
            },
            syn::Pat::Struct(s) => PatIr::Struct {
                path: self.path_segs(&s.path),
                fields: s
                    .fields
                    .iter()
                    .map(|f| {
                        let name = match &f.member {
                            syn::Member::Named(i) => i.to_string(),
                            syn::Member::Unnamed(i) => i.index.to_string(),
                        };
                        Ok((name, self.pat(&f.pat)?))
                    })
                    .collect::<LResult<_>>()?,
            },
            syn::Pat::Path(pp) => PatIr::Path(self.path_segs(&pp.path)),
            syn::Pat::Or(o) => PatIr::Or(
                o.cases
                    .iter()
                    .map(|x| self.pat(x))
                    .collect::<LResult<_>>()?,
            ),
            syn::Pat::Range(r) => {
                let bound = |e: &Option<Box<syn::Expr>>| -> LResult<Option<LitIr>> {
                    match e.as_deref() {
                        None => Ok(None),
                        Some(syn::Expr::Lit(l)) => Ok(Some(self.lit(&l.lit)?)),
                        Some(syn::Expr::Unary(syn::ExprUnary {
                            op: syn::UnOp::Neg(_),
                            expr,
                            ..
                        })) => match &**expr {
                            syn::Expr::Lit(syn::ExprLit {
                                lit: syn::Lit::Int(i),
                                ..
                            }) => Ok(Some(self.int_lit(i, true, i.span())?)),
                            syn::Expr::Lit(l) => Ok(Some(match self.lit(&l.lit)? {
                                LitIr::Float(f) => LitIr::Float(-f),
                                other => other,
                            })),
                            _ => self.err(p.span(), "range bounds must be literals"),
                        },
                        Some(_) => self.err(p.span(), "range bounds must be literals"),
                    }
                };
                PatIr::Range {
                    lo: bound(&r.start)?,
                    hi: bound(&r.end)?,
                    inclusive: matches!(r.limits, syn::RangeLimits::Closed(_)),
                }
            }
            syn::Pat::Reference(r) => PatIr::Ref(Box::new(self.pat(&r.pat)?)),
            syn::Pat::Slice(s) => PatIr::Slice(
                s.elems
                    .iter()
                    .map(|x| self.pat(x))
                    .collect::<LResult<_>>()?,
            ),
            syn::Pat::Type(t) => {
                // `x: &mut T` (a closure parameter, a `let`): `x` stands for the place given.
                let inner = self.pat(&t.pat)?;
                let (ty_name, is_ref_mut) = type_shape(&t.ty);
                let data = ParamKind::classify(&ty_name, is_ref_mut) == ParamKind::Value;
                if is_ref_mut && data && matches!(inner, PatIr::Ident { sub: None, .. }) {
                    PatIr::RefMut(Box::new(inner))
                } else {
                    return Ok(inner);
                }
            }
            syn::Pat::Paren(pp) => return self.pat(&pp.pat),
            _ => return self.err(p.span(), "this pattern is not supported in a hot view"),
        })
    }

    fn lit(&self, l: &syn::Lit) -> LResult<LitIr> {
        Ok(match l {
            syn::Lit::Int(i) => return self.int_lit(i, false, i.span()),
            syn::Lit::Float(f) => {
                let v = match f.base10_parse::<f64>() {
                    Ok(v) => v,
                    Err(e) => return self.err(l.span(), format!("float literal: {e}")),
                };
                let ty = if f.suffix() == "f32" { "f32" } else { "f64" };
                let fits = if ty == "f32" {
                    v.abs() <= f64::from(f32::MAX)
                } else {
                    v.is_finite()
                };
                if !fits {
                    return self.err(
                        l.span(),
                        format!(
                            "literal out of range for `{ty}`: the literal `{}` does not fit \
                             into the type `{ty}`",
                            f.token()
                        ),
                    );
                }
                LitIr::Float(v)
            }
            syn::Lit::Str(s) => LitIr::Str(s.value()),
            syn::Lit::Bool(b) => LitIr::Bool(b.value),
            syn::Lit::Char(c) => LitIr::Char(c.value()),
            syn::Lit::Byte(b) => LitIr::Int(i64::from(b.value())),
            _ => return self.err(l.span(), "this literal is not supported"),
        })
    }

    /// An integer literal (negated when `negated`, or when its digits carry the sign, as a
    /// pattern's do), checked against the range of its suffix's type and against the integers
    /// the engine holds (`i64::MIN` to `u64::MAX`). An unsuffixed literal takes the type the
    /// code around it gives it, which the engine does not know, so only the second check applies.
    fn int_lit(&self, i: &syn::LitInt, negated: bool, at: PmSpan) -> LResult<LitIr> {
        let digits = i.base10_digits();
        let (negated, digits) = match digits.strip_prefix('-') {
            Some(rest) => (!negated, rest),
            None => (negated, digits),
        };
        let text = format!("{}{}", if negated { "-" } else { "" }, i.token());
        let Ok(magnitude) = digits.parse::<u128>() else {
            return self.err(at, format!("integer literal is too large: `{text}`"));
        };
        let suffix = i.suffix();
        // `10f64`: a float written without a point.
        if matches!(suffix, "f32" | "f64") {
            let v = magnitude as f64;
            return Ok(LitIr::Float(if negated { -v } else { v }));
        }
        let bounds: Option<(u128, u128)> = match suffix {
            "i8" => Some((i8::MAX as u128, 1 << 7)),
            "i16" => Some((i16::MAX as u128, 1 << 15)),
            "i32" => Some((i32::MAX as u128, 1 << 31)),
            "i64" | "isize" => Some((i64::MAX as u128, 1 << 63)),
            "i128" => Some((i128::MAX as u128, 1 << 127)),
            "u8" => Some((u8::MAX.into(), 0)),
            "u16" => Some((u16::MAX.into(), 0)),
            "u32" => Some((u32::MAX.into(), 0)),
            "u64" | "usize" => Some((u64::MAX.into(), 0)),
            "u128" => Some((u128::MAX, 0)),
            _ => None,
        };
        if let Some((max, min_magnitude)) = bounds {
            if negated && suffix.starts_with('u') {
                return self.err(
                    at,
                    format!("cannot apply unary operator `-` to type `{suffix}`: `{text}`"),
                );
            }
            let limit = if negated { min_magnitude } else { max };
            if magnitude > limit {
                let range = if suffix.starts_with('u') {
                    format!("0..={max}")
                } else {
                    format!("-{min_magnitude}..={max}")
                };
                return self.err(
                    at,
                    format!(
                        "literal out of range for `{suffix}`: the literal `{text}` does not fit \
                         into the type `{suffix}` whose range is `{range}`"
                    ),
                );
            }
        }
        let domain = i128::from(i64::MIN)..=i128::from(u64::MAX);
        let value = i128::try_from(magnitude)
            .ok()
            .map(|m| if negated { -m } else { m })
            .filter(|v| domain.contains(v));
        let Some(value) = value else {
            return self.err(at, crate::rt::wide_int_error(&text));
        };
        Ok(match i64::try_from(value) {
            Ok(v) => LitIr::Int(v),
            Err(_) => LitIr::UInt(value as u64),
        })
    }
}

fn contains_let_expr(expr: &syn::Expr) -> bool {
    match expr {
        syn::Expr::Let(_) => true,
        syn::Expr::Binary(b) if matches!(b.op, syn::BinOp::And(_)) => {
            contains_let_expr(&b.left) || contains_let_expr(&b.right)
        }
        syn::Expr::Paren(p) => contains_let_expr(&p.expr),
        syn::Expr::Group(g) => contains_let_expr(&g.expr),
        _ => false,
    }
}

fn quote_bracketed(tokens: &proc_macro2::TokenStream) -> proc_macro2::TokenStream {
    let group = proc_macro2::Group::new(proc_macro2::Delimiter::Bracket, tokens.clone());
    proc_macro2::TokenTree::Group(group).into()
}

fn lower_fn(
    path: &Path,
    self_ty: Option<&str>,
    sig: &syn::Signature,
    block: &syn::Block,
) -> LResult<HotFnIr> {
    if let Some(a) = &sig.asyncness {
        let l = Lower { path, self_ty };
        return l.err(
            a.span(),
            "a #[hot_ui] function cannot be `async`: render synchronously and spawn the async \
             work from a callback (`cx.spawn(async move |cx| ..).detach()`)",
        );
    }
    lower_fn_mode(path, self_ty, sig, block, false)
}

fn lower_fn_mode(
    path: &Path,
    self_ty: Option<&str>,
    sig: &syn::Signature,
    block: &syn::Block,
    allow_self: bool,
) -> LResult<HotFnIr> {
    let l = Lower { path, self_ty };
    let mut params = Vec::new();
    // Parameters written as patterns (`(w, h): (i64, i64)`, `&Card { title, .. }: &Card`) take
    // a hidden name and are destructured by a `let` at the top of the body.
    let mut destructure = Vec::new();
    for (ix, input) in sig.inputs.iter().enumerate() {
        match input {
            syn::FnArg::Receiver(r) if allow_self => {
                params.push(ParamIr {
                    name: "self".to_string(),
                    kind: ParamKind::Value,
                    by_mut_ref: l.receiver_by_mut_ref(r)?,
                });
            }
            syn::FnArg::Receiver(r) => {
                return l.err(
                    r.span(),
                    "#[hot_ui] works on free functions: pass what the view reads as props",
                )
            }
            syn::FnArg::Typed(t) => {
                let name = match &*t.pat {
                    syn::Pat::Ident(i) if i.subpat.is_none() => i.ident.to_string(),
                    syn::Pat::Wild(_) => "_".to_string(),
                    other => {
                        let hidden = format!("__hot_param_{ix}");
                        let span = span_of(other.span());
                        destructure.push(StmtIr::Let {
                            pat: l.pat(other)?,
                            init: Some(ExprIr {
                                kind: ExprKind::Path(vec![hidden.clone()]),
                                span,
                            }),
                            diverge: None,
                        });
                        hidden
                    }
                };
                let (ty_name, is_ref_mut) = type_shape(&t.ty);
                let kind = ParamKind::classify(&ty_name, is_ref_mut);
                params.push(ParamIr {
                    name,
                    kind,
                    by_mut_ref: is_ref_mut && kind == ParamKind::Value,
                });
            }
        }
    }
    let mut body = l.block(block)?;
    destructure.extend(sig.inputs.iter().filter_map(|i| match i {
        syn::FnArg::Typed(t) => typed_int_mark(&t.pat, &t.ty),
        syn::FnArg::Receiver(_) => None,
    }));
    if let (syn::ReturnType::Type(_, ty), Some(tail)) = (&sig.output, body.tail.as_deref_mut()) {
        collect_into(tail, ty);
    }
    if !destructure.is_empty() {
        destructure.append(&mut body.stmts);
        body.stmts = destructure;
    }
    // `async fn f(..) { body }` is `fn f(..) -> impl Future { async move { body } }`.
    if sig.asyncness.is_some() {
        let span = span_of(block.span());
        let inner = ExprIr {
            kind: ExprKind::Block(body),
            span,
        };
        let captures = free_variables(&[], &inner);
        body = BlockIr {
            stmts: Vec::new(),
            tail: Some(Box::new(ExprIr {
                kind: ExprKind::Async {
                    body: std::sync::Arc::new(inner),
                    captures: std::sync::Arc::new(captures),
                },
                span,
            })),
        };
    }
    if let syn::ReturnType::Type(_, ty) = &sig.output {
        if has_mut_ref(ty) {
            let span = span_of(ty.span());
            body = BlockIr {
                stmts: Vec::new(),
                tail: Some(Box::new(ExprIr {
                    kind: ExprKind::Refused(format!(
                        "`{}` returns a `&mut` reference, which a hot view cannot hand back: \
                         return the value, or change it in the function through a `&mut` \
                         parameter",
                        sig.ident
                    )),
                    span,
                })),
            };
        }
    }
    Ok(HotFnIr {
        name: sig.ident.to_string(),
        params,
        body,
        file: path.to_path_buf(),
        span: span_of(sig.ident.span()),
    })
}

/// Whether `ty` has a `&mut` reference in it (`&mut T`, `Option<&mut T>`).
fn has_mut_ref(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Reference(r) => r.mutability.is_some() || has_mut_ref(&r.elem),
        syn::Type::Paren(p) => has_mut_ref(&p.elem),
        syn::Type::Group(g) => has_mut_ref(&g.elem),
        syn::Type::Slice(s) => has_mut_ref(&s.elem),
        syn::Type::Array(a) => has_mut_ref(&a.elem),
        syn::Type::Tuple(t) => t.elems.iter().any(has_mut_ref),
        syn::Type::Path(p) => p.path.segments.iter().any(|s| match &s.arguments {
            syn::PathArguments::AngleBracketed(a) => a.args.iter().any(|g| match g {
                syn::GenericArgument::Type(t) => has_mut_ref(t),
                _ => false,
            }),
            _ => false,
        }),
        _ => false,
    }
}

/// The last path segment of a type (through references) and whether it is `&mut`.
pub fn type_shape(ty: &syn::Type) -> (String, bool) {
    match ty {
        syn::Type::Reference(r) => {
            let (name, _) = type_shape(&r.elem);
            (name, r.mutability.is_some())
        }
        syn::Type::Path(p) => (
            p.path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default(),
            false,
        ),
        syn::Type::Paren(p) => type_shape(&p.elem),
        syn::Type::Group(g) => type_shape(&g.elem),
        _ => (String::new(), false),
    }
}

/// The integer methods whose result depends on whether the type is signed, for operands that are
/// not negative.
pub(crate) const SIGNED_SUBS: &[&str] = &["checked_sub", "saturating_sub"];

/// `ty` (or what it is a reference to), when it is a signed integer type.
fn signed_type(ty: &syn::Type) -> Option<String> {
    let (name, _) = type_shape(ty);
    is_signed(&name).then_some(name)
}

/// Whether `name` is a signed integer type.
pub(crate) fn is_signed(name: &str) -> bool {
    matches!(name, "i8" | "i16" | "i32" | "i64" | "i128" | "isize")
}

/// The signed integer type `e` is written with: a suffixed literal (`5i64`, `-5i64`) or a cast
/// (`x as i64`).
fn written_signed(e: &syn::Expr) -> Option<String> {
    match e {
        syn::Expr::Paren(p) => written_signed(&p.expr),
        syn::Expr::Group(g) => written_signed(&g.expr),
        syn::Expr::Unary(u) if matches!(u.op, syn::UnOp::Neg(_)) => written_signed(&u.expr),
        syn::Expr::Cast(c) => signed_type(&c.ty),
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Int(i),
            ..
        }) => is_signed(i.suffix()).then(|| i.suffix().to_string()),
        _ => None,
    }
}

/// The mark ([`INT_TYPE`]) for the variable `pat` binds, when the source gives it a signed
/// integer type: by its annotation, or by how `init` is written.
fn int_mark(pat: &syn::Pat, init: Option<&syn::Expr>) -> Option<StmtIr> {
    match pat {
        syn::Pat::Type(t) => typed_int_mark(&t.pat, &t.ty),
        syn::Pat::Ident(i) => mark_int(i, written_signed(init?)?),
        _ => None,
    }
}

fn typed_int_mark(pat: &syn::Pat, ty: &syn::Type) -> Option<StmtIr> {
    match pat {
        syn::Pat::Ident(i) => mark_int(i, signed_type(ty)?),
        _ => None,
    }
}

fn mark_int(i: &syn::PatIdent, ty: String) -> Option<StmtIr> {
    if i.subpat.is_some() {
        return None;
    }
    let span = span_of(i.span());
    let e = |kind| ExprIr { kind, span };
    Some(StmtIr::Expr(e(ExprKind::Call {
        func: Box::new(e(ExprKind::Path(vec![INT_TYPE.to_string()]))),
        args: vec![
            e(ExprKind::Path(vec![i.ident.to_string()])),
            e(ExprKind::Lit(LitIr::Str(ty))),
        ],
    })))
}

fn path_segments(p: &syn::Path) -> Vec<String> {
    p.segments.iter().map(|s| s.ident.to_string()).collect()
}

/// `e`, when it is a `.collect()` with no turbofish, collects into `ty` (the type of the `let`
/// it initializes, or of the function it is the value of), written as its turbofish.
fn collect_into(e: &mut ExprIr, ty: &syn::Type) {
    if let ExprKind::MethodCall {
        method,
        turbofish: turbofish @ None,
        ..
    } = &mut e.kind
    {
        if method == "collect" {
            *turbofish = Some(format!("::<{}>", tokens_text(ty)));
        }
    }
}

fn tokens_text(t: &impl quote::ToTokens) -> String {
    t.to_token_stream().to_string().replace(' ', "")
}

fn bin_op(op: &syn::BinOp) -> Option<BinOp> {
    use syn::BinOp as B;
    Some(match op {
        B::Add(_) => BinOp::Add,
        B::Sub(_) => BinOp::Sub,
        B::Mul(_) => BinOp::Mul,
        B::Div(_) => BinOp::Div,
        B::Rem(_) => BinOp::Rem,
        B::And(_) => BinOp::And,
        B::Or(_) => BinOp::Or,
        B::Eq(_) => BinOp::Eq,
        B::Ne(_) => BinOp::Ne,
        B::Lt(_) => BinOp::Lt,
        B::Le(_) => BinOp::Le,
        B::Gt(_) => BinOp::Gt,
        B::Ge(_) => BinOp::Ge,
        B::BitAnd(_) => BinOp::BitAnd,
        B::BitOr(_) => BinOp::BitOr,
        B::BitXor(_) => BinOp::BitXor,
        B::Shl(_) => BinOp::Shl,
        B::Shr(_) => BinOp::Shr,
        _ => return None,
    })
}

fn assign_op(op: &syn::BinOp) -> Option<BinOp> {
    use syn::BinOp as B;
    Some(match op {
        B::AddAssign(_) => BinOp::Add,
        B::SubAssign(_) => BinOp::Sub,
        B::MulAssign(_) => BinOp::Mul,
        B::DivAssign(_) => BinOp::Div,
        B::RemAssign(_) => BinOp::Rem,
        B::BitAndAssign(_) => BinOp::BitAnd,
        B::BitOrAssign(_) => BinOp::BitOr,
        B::BitXorAssign(_) => BinOp::BitXor,
        B::ShlAssign(_) => BinOp::Shl,
        B::ShrAssign(_) => BinOp::Shr,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lowers_marked_functions_and_reports_positions() {
        let src = r#"
            use x::y;
            #[hot_ui::hot_ui]
            pub fn card(props: &Props, slots: &mut UiSlots, on_action: UiCallback<A>, window: &mut Window, cx: &mut App) -> AnyElement {
                let n = props.items.len();
                let label = format!("{n} items {:?}", props.title);
                match props.mode { Mode::Hub | Mode::Git if n > 0 => {}, _ => {} }
                if let Some(x) = props.extra { println!("{x}"); }
                div().child(label).into_any_element()
            }
            fn not_hot() {}
            mod inner {
                #[hot_ui]
                fn nested(cx: &mut App) -> AnyElement { div().into_any_element() }
            }
        "#;
        let (fns, errors) = lower_file(Path::new("a.rs"), src).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(fns.len(), 2);
        assert_eq!(fns[0].name, "card");
        let kinds: Vec<ParamKind> = fns[0].params.iter().map(|p| p.kind).collect();
        assert_eq!(
            kinds,
            vec![
                ParamKind::Value,
                ParamKind::Slots,
                ParamKind::Callback,
                ParamKind::Window,
                ParamKind::Cx
            ]
        );
        assert_eq!(fns[0].span.line, 4);
        assert!(fns[0]
            .method_names()
            .iter()
            .any(|(m, _)| m == "into_any_element"));
        assert_eq!(fns[1].name, "nested");
    }

    #[test]
    fn syntax_errors_carry_line_and_column() {
        let src = "#[hot_ui]\nfn f() -> E {\n    div().gap_2(\n}\n";
        let err = lower_file(Path::new("b.rs"), src).unwrap_err();
        assert!(err.line >= 3, "{err:?}");
        assert!(err.message.starts_with("syntax error"), "{err:?}");
    }

    #[test]
    fn unsupported_constructs_fail_only_their_function() {
        let src = "#[hot_ui] fn a() { unsafe {}; }\n#[hot_ui] fn b() -> i64 { 1 }\n";
        let (fns, errors) = lower_file(Path::new("c.rs"), src).unwrap();
        assert_eq!(fns.len(), 1);
        assert_eq!(errors.len(), 1);
        assert!(errors[0].message.contains("unsafe"), "{errors:?}");
    }

    #[test]
    fn a_hot_view_cannot_be_async() {
        let src = "#[hot_ui] async fn a() -> i64 { 1 }\n";
        let (fns, errors) = lower_file(Path::new("c.rs"), src).unwrap();
        assert!(fns.is_empty());
        assert!(
            errors[0].message.contains("cannot be `async`"),
            "{errors:?}"
        );
    }
}
