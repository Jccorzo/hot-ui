//! Lexical stack-frame evaluator for [`HotFnIr`].
//!
//! Runs a lowered `#[hot_ui]` function against any [`UiBackend`], driving element builders,
//! `HotSlots`, `HotCallback`, `window.use_keyed_state`, `println!`/`dbg!`/`format!`,
//! iterator chains, pattern matching, closures, and dynamic sibling `#[hot_ui]` calls.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use crate::backend::{ClosureImpl, Ctx, HostFn, HotClosure, RtVal, UiBackend};
use crate::diag::{closest_match, HotDiagnostic};
use crate::ir::*;
use crate::limits::{EvalLimits, FuelKind, HotEvalError};
use crate::registry::HotRegistry;
use crate::rt::{
    apply_binop, cast_val, format_rt_val, into_rt_opt, into_rt_tuple, into_rt_vec, pack_list,
    pack_opt, pack_tuple, EResult, Flow, Runtime,
};
use crate::scope::{FileScope, NotLowerable, ScopeConst};
use crate::slots::HotSlots;
use crate::value::{EnumFields, HotVal};

/// How much of the native stack one run may use before a deeper call is refused as
/// [`HotEvalError::CallDepthExceeded`]. Each interpreted call nests several Rust frames, so a
/// generous `max_call_depth` could otherwise overflow the thread's stack (an abort, not a
/// diagnostic). Measured as the distance between two stack addresses of the same thread.
const STACK_BUDGET_BYTES: usize = 1024 * 1024;

/// The address of a local of the caller's frame: a position on the current thread's stack.
#[inline(never)]
fn stack_position() -> usize {
    let probe = 0u8;
    std::hint::black_box(&probe) as *const u8 as usize
}

struct Env<B: UiBackend> {
    frames: Vec<Vec<(String, RtVal<B>)>>,
}

impl<B: UiBackend> Env<B> {
    fn new() -> Self {
        Env {
            frames: vec![Vec::new()],
        }
    }

    fn push_frame(&mut self) {
        self.frames.push(Vec::new());
    }

    fn pop_frame(&mut self) -> Vec<(String, RtVal<B>)> {
        self.frames.pop().unwrap_or_default()
    }

    fn bind(&mut self, name: String, val: RtVal<B>) {
        if name == "_" {
            return;
        }
        if let Some(frame) = self.frames.last_mut() {
            frame.push((name, val));
        }
    }

    fn lookup_mut(&mut self, name: &str) -> Option<&mut RtVal<B>> {
        for frame in self.frames.iter_mut().rev() {
            for (k, v) in frame.iter_mut().rev() {
                if k == name {
                    return Some(v);
                }
            }
        }
        None
    }

    fn lookup_ref(&self, name: &str) -> Option<&RtVal<B>> {
        for frame in self.frames.iter().rev() {
            for (k, v) in frame.iter().rev() {
                if k == name {
                    return Some(v);
                }
            }
        }
        None
    }

    /// Reads a variable: clones copyable/cloneable values, moves move-only `Node`/`Element` values.
    fn read_var(&mut self, name: &str) -> Option<RtVal<B>> {
        let slot = self.lookup_mut(name)?;
        if let Some(cloned) = slot.try_clone() {
            return Some(cloned);
        }
        match slot {
            RtVal::Moved => None,
            other => Some(std::mem::replace(other, RtVal::Moved)),
        }
    }
}

/// A closure of the tree-walking interpreter: its parameters, body and captured values.
pub(crate) struct TreeClosure<B: UiBackend> {
    pub(crate) params: Arc<Vec<PatIr>>,
    pub(crate) body: Arc<ExprIr>,
    pub(crate) captured: RefCell<Vec<(String, RtVal<B>)>>,
    pub(crate) file: Arc<Path>,
    /// The version of the file the closure was created in: its helpers and consts.
    pub(crate) scope: Arc<FileScope>,
}

struct Evaluator<'a, B: UiBackend> {
    backend: &'a B,
    window: Option<&'a mut B::Window>,
    cx: &'a mut B::Cx,
    slots: Option<&'a mut HotSlots<B::Element>>,
    /// The file the running code is from (for diagnostics).
    file: Arc<Path>,
    /// The scope of that file the running code resolves helpers and consts in.
    scope: Arc<FileScope>,
    env: Env<B>,
    notified: bool,
    depth: usize,
    /// The limits read from the registry when this run started.
    limits: EvalLimits,
    /// Operations left in this run's budget.
    fuel: u32,
    fuel_kind: FuelKind,
    /// [`stack_position`] when the run started.
    stack_base: usize,
}

impl<'a, B: UiBackend> Evaluator<'a, B> {
    fn new(
        backend: &'a B,
        scope: Arc<FileScope>,
        file: Arc<Path>,
        kind: FuelKind,
        slots: Option<&'a mut HotSlots<B::Element>>,
        window: Option<&'a mut B::Window>,
        cx: &'a mut B::Cx,
    ) -> Self {
        let limits = HotRegistry::global().limits();
        let fuel = match kind {
            FuelKind::Render => limits.max_render_ops,
            FuelKind::Callback => limits.max_callback_ops,
        };
        Evaluator {
            backend,
            window,
            cx,
            slots,
            file,
            scope,
            env: Env::new(),
            notified: false,
            depth: 0,
            limits,
            fuel,
            fuel_kind: kind,
            stack_base: stack_position(),
        }
    }
}

/// Evaluates a top-level `#[hot_ui]` function in the current scope of its file and converts its
/// return value into `B::Element`.
pub fn eval_fn<B: UiBackend>(
    backend: &B,
    ir: &HotFnIr,
    args: Vec<RtVal<B>>,
    slots: Option<&mut HotSlots<B::Element>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<B::Element, HotDiagnostic> {
    let scope = HotRegistry::global()
        .file_scope(&ir.file)
        .unwrap_or_else(|| Arc::new(FileScope::empty(&ir.file)));
    eval_fn_in_scope(backend, &scope, ir, args, slots, window, cx)
}

/// Evaluates a top-level `#[hot_ui]` function as one render pass: helpers and consts resolve in
/// `scope` (the version of the file `ir` belongs to), and the run draws on
/// [`EvalLimits::max_render_ops`].
pub fn eval_fn_in_scope<B: UiBackend>(
    backend: &B,
    scope: &Arc<FileScope>,
    ir: &HotFnIr,
    args: Vec<RtVal<B>>,
    slots: Option<&mut HotSlots<B::Element>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<B::Element, HotDiagnostic> {
    let mut ev = Evaluator::new(
        backend,
        scope.clone(),
        Arc::from(ir.file.as_path()),
        FuelKind::Render,
        slots,
        window,
        cx,
    );
    ev.bind_fn_params(&ir.params, args, ir.span)?;
    let val = match ev.eval_block(&ir.body) {
        Ok(v) => v,
        Err(Flow::Return(v)) => v,
        Err(Flow::Err(d)) => return Err(d),
        Err(Flow::Break(_)) => return Err(ev.diag(ir.span, "`break` outside of a loop", None)),
        Err(Flow::Continue) => return Err(ev.diag(ir.span, "`continue` outside of a loop", None)),
    };
    if let Some(slots) = ev.slots.as_deref() {
        let remaining = slots.remaining();
        if !remaining.is_empty() {
            HotRegistry::global().warn_unused_slots(&ir.file, &ir.name, remaining);
        }
    }
    let mut ctx = Ctx {
        window: ev.window.as_deref_mut(),
        cx: ev.cx,
        backend: ev.backend,
    };
    ev.backend
        .into_element(val, &mut ctx)
        .map_err(|msg| HotDiagnostic {
            file: ir.file.clone(),
            line: ir.span.line,
            col: ir.span.col,
            message: msg,
            hint: None,
        })
}

/// Evaluates an interpreted closure from a backend callback (`.on_click`, `.hover`, `.active`)
/// as one callback run: it resolves helpers in the scope the closure was created in and draws on
/// [`EvalLimits::max_callback_ops`]. A failure (a limit included) is recorded as a diagnostic and
/// returned; nothing else happens.
pub fn call_closure<B: UiBackend>(
    backend: &B,
    closure: &HotClosure<B>,
    args: Vec<RtVal<B>>,
    window: Option<&mut B::Window>,
    cx: &mut B::Cx,
) -> Result<RtVal<B>, String> {
    let ClosureImpl::Tree(tree) = &closure.inner else {
        return crate::rt::call_closure_any(backend, closure, args, window, cx);
    };
    let mut ev = Evaluator::new(
        backend,
        tree.scope.clone(),
        tree.file.clone(),
        FuelKind::Callback,
        None,
        window,
        cx,
    );
    ev.invoke_closure(closure, args, tree.body.span)
        .map_err(|flow| match flow {
            Flow::Err(d) => {
                HotRegistry::global().record_runtime_error(d.clone());
                d.one_line()
            }
            Flow::Return(_) => "unexpected return".to_string(),
            Flow::Break(_) => "`break` outside of a loop".to_string(),
            Flow::Continue => "`continue` outside of a loop".to_string(),
        })
}

impl<'a, B: UiBackend> Runtime<'a, B> for Evaluator<'a, B> {
    fn backend(&self) -> &'a B {
        self.backend
    }

    fn ctx(&mut self) -> Ctx<'_, B> {
        Ctx {
            window: self.window.as_deref_mut(),
            cx: self.cx,
            backend: self.backend,
        }
    }

    fn slots(&mut self) -> Option<&mut HotSlots<B::Element>> {
        self.slots.as_deref_mut()
    }

    fn notified(&mut self) -> &mut bool {
        &mut self.notified
    }

    fn diag(&self, span: Span, msg: impl Into<String>, hint: Option<String>) -> HotDiagnostic {
        Evaluator::diag(self, span, msg, hint)
    }

    fn check_len(&self, len: u128, span: Span) -> EResult<(), B> {
        Evaluator::check_len(self, len, span)
    }

    fn check_str(&self, len: u128, span: Span) -> EResult<(), B> {
        Evaluator::check_str(self, len, span)
    }

    fn invoke_closure_tracking_first(
        &mut self,
        closure: &HotClosure<B>,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<(RtVal<B>, Option<RtVal<B>>), B> {
        Evaluator::invoke_closure_tracking_first(self, closure, args, span)
    }
}

impl<'a, B: UiBackend> Evaluator<'a, B> {
    /// Counts one operation against the run's budget.
    #[inline]
    fn tick(&mut self, span: Span) -> EResult<(), B> {
        if self.fuel == 0 {
            return Err(self.fuel_out(span));
        }
        self.fuel -= 1;
        Ok(())
    }

    #[cold]
    #[inline(never)]
    fn fuel_out(&self, span: Span) -> Flow<B> {
        let budget = match self.fuel_kind {
            FuelKind::Render => self.limits.max_render_ops,
            FuelKind::Callback => self.limits.max_callback_ops,
        };
        self.limit(HotEvalError::FuelExhausted {
            span,
            kind: self.fuel_kind,
            budget,
        })
    }

    #[cold]
    #[inline(never)]
    fn limit(&self, e: HotEvalError) -> Flow<B> {
        Flow::Err(e.to_diagnostic(&self.file))
    }

    /// Refuses a call nested deeper than [`EvalLimits::max_call_depth`] or than the native
    /// stack allows; counts the call as an operation.
    fn enter_call(&mut self, span: Span) -> EResult<(), B> {
        self.tick(span)?;
        let max = self.limits.max_call_depth;
        if self.depth >= usize::from(max) {
            return Err(self.limit(HotEvalError::CallDepthExceeded { span, max }));
        }
        if stack_position().abs_diff(self.stack_base) > STACK_BUDGET_BYTES {
            return Err(self.stack_exhausted(span));
        }
        self.depth += 1;
        Ok(())
    }

    /// The thread's stack ran short before [`EvalLimits::max_call_depth`] (unoptimized builds
    /// use far more stack per interpreted call): reported as the call-depth limit, at the depth
    /// reached, instead of overflowing the stack.
    #[cold]
    #[inline(never)]
    fn stack_exhausted(&self, span: Span) -> Flow<B> {
        let max = u16::try_from(self.depth).unwrap_or(u16::MAX);
        let mut diag = HotEvalError::CallDepthExceeded { span, max }.to_diagnostic(&self.file);
        diag.hint = Some(format!(
            "the interpreter keeps within {} KiB of native stack per run, which this build \
             reaches after {max} nested calls (an optimized build reaches `EvalLimits::max_call_depth`)",
            STACK_BUDGET_BYTES / 1024
        ));
        Flow::Err(diag)
    }

    /// Refuses a list of `len` items above [`EvalLimits::max_collection_len`], before it is
    /// built.
    fn check_len(&self, len: u128, span: Span) -> EResult<(), B> {
        let max = self.limits.max_collection_len;
        if len > max as u128 {
            return Err(self.limit(HotEvalError::CollectionLimitExceeded {
                span,
                requested: len,
                max,
            }));
        }
        Ok(())
    }

    /// Refuses a string of `len` bytes above [`EvalLimits::max_string_bytes`], before it is
    /// built.
    fn check_str(&self, len: u128, span: Span) -> EResult<(), B> {
        let max = self.limits.max_string_bytes;
        if len > max as u128 {
            return Err(self.limit(HotEvalError::StringLimitExceeded {
                span,
                requested: len,
                max,
            }));
        }
        Ok(())
    }

    /// The string limit for `a + b` / `a += b` on two strings.
    fn check_concat(&self, op: BinOp, l: &RtVal<B>, r: &RtVal<B>, span: Span) -> EResult<(), B> {
        if let (BinOp::Add, Some(HotVal::Str(a)), Some(HotVal::Str(b))) =
            (op, l.as_hot(), r.as_hot())
        {
            self.check_str(a.len() as u128 + b.len() as u128, span)?;
        }
        Ok(())
    }

    fn diag(&self, span: Span, msg: impl Into<String>, hint: Option<String>) -> HotDiagnostic {
        HotDiagnostic {
            file: self.file.to_path_buf(),
            line: span.line,
            col: span.col,
            message: msg.into(),
            hint,
        }
    }

    fn err<T>(&self, span: Span, msg: impl Into<String>) -> EResult<T, B> {
        Err(Flow::Err(self.diag(span, msg, None)))
    }

    fn err_hint<T>(
        &self,
        span: Span,
        msg: impl Into<String>,
        hint: Option<String>,
    ) -> EResult<T, B> {
        Err(Flow::Err(self.diag(span, msg, hint)))
    }

    fn bind_fn_params(
        &mut self,
        params: &[ParamIr],
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> Result<(), HotDiagnostic> {
        if params.len() != args.len() {
            return Err(self.diag(
                span,
                format!(
                    "hot function signature changed: compiled caller passed {} args, source now has {}",
                    args.len(),
                    params.len()
                ),
                Some("Recompile once after changing a #[hot_ui] function's parameters.".into()),
            ));
        }
        for (p, a) in params.iter().zip(args) {
            self.env.bind(p.name.clone(), a);
        }
        Ok(())
    }

    fn eval_block(&mut self, block: &BlockIr) -> EResult<RtVal<B>, B> {
        self.env.push_frame();
        let res = self.eval_block_body(block);
        self.env.pop_frame();
        res
    }

    fn eval_block_body(&mut self, block: &BlockIr) -> EResult<RtVal<B>, B> {
        for stmt in &block.stmts {
            match stmt {
                StmtIr::Let { pat, init, diverge } => {
                    self.eval_let(pat, init.as_ref(), diverge.as_deref())?;
                }
                StmtIr::Expr(e) => {
                    self.eval_expr(e)?;
                }
            }
        }
        match &block.tail {
            Some(t) => self.eval_expr(t),
            None => Ok(RtVal::Data(HotVal::Unit)),
        }
    }

    #[inline(never)]
    fn eval_let(
        &mut self,
        pat: &PatIr,
        init: Option<&ExprIr>,
        diverge: Option<&ExprIr>,
    ) -> EResult<(), B> {
        let val = match init {
            Some(e) => self.eval_expr(e)?,
            None => RtVal::Data(HotVal::Unit),
        };
        if !self.bind_pat(pat, val) {
            if let Some(div) = diverge {
                self.eval_expr(div)?;
                return self.err(div.span, "`let ... else` block did not diverge");
            }
            return self.err(
                init.map_or(Span::default(), |e| e.span),
                "pattern did not match in `let` binding",
            );
        }
        Ok(())
    }

    /// Evaluates one expression. Each construct with locals of its own runs in its own method,
    /// so the native stack frame this function adds per nested expression stays small.
    fn eval_expr(&mut self, expr: &ExprIr) -> EResult<RtVal<B>, B> {
        self.tick(expr.span)?;
        let span = expr.span;
        match &expr.kind {
            ExprKind::Lit(lit) => Ok(RtVal::Data(lit_to_val(lit))),
            ExprKind::Path(segs) => self.eval_path(segs, span),
            ExprKind::Call { func, args } => self.eval_call(func, args, span),
            ExprKind::MethodCall {
                recv,
                method,
                args,
                turbofish,
            } => self.eval_method_call(recv, method, args, turbofish.as_deref(), span),
            ExprKind::Field { base, member } => self.eval_field(base, member, span),
            ExprKind::Index { base, index } => self.eval_index(base, index, span),
            ExprKind::Unary { op, expr } => self.eval_unary(*op, expr, span),
            ExprKind::Ref(inner) => self.eval_expr(inner),
            ExprKind::Binary { op, lhs, rhs } => self.eval_binary(*op, lhs, rhs, span),
            ExprKind::Assign { target, value } => self.eval_assign(None, target, value, span),
            ExprKind::AssignOp { op, target, value } => {
                self.eval_assign(Some(*op), target, value, span)
            }
            ExprKind::If { cond, then, els } => self.eval_if(cond, then, els.as_deref()),
            ExprKind::IfLet {
                pat,
                expr,
                then,
                els,
            } => self.eval_if_let(pat, expr, then, els.as_deref()),
            ExprKind::IfChain { conds, then, els } => {
                self.eval_if_chain(conds, then, els.as_deref())
            }
            ExprKind::Match { expr, arms } => self.eval_match(expr, arms, span),
            ExprKind::Block(b) => self.eval_block(b),
            ExprKind::Closure {
                params,
                body,
                captures,
            } => self.eval_closure_expr(params, body, captures),
            ExprKind::Tuple(items) => self.eval_seq(items, true, span),
            ExprKind::Array(items) => self.eval_seq(items, false, span),
            ExprKind::Repeat { expr, len } => self.eval_repeat(expr, len, span),
            ExprKind::Struct { path, fields, rest } => {
                self.eval_struct_lit(path, fields, rest.as_deref())
            }
            ExprKind::Range {
                from,
                to,
                inclusive,
            } => self.eval_range(from.as_deref(), to.as_deref(), *inclusive, span),
            ExprKind::Cast { expr, ty } => self.eval_cast(expr, ty, span),
            ExprKind::For { pat, iter, body } => self.eval_for(pat, iter, body, span),
            ExprKind::While { cond, body } => self.eval_while(cond, body, span),
            ExprKind::Loop(body) => self.eval_loop(body, span),
            ExprKind::Break(v) => self.eval_jump(v.as_deref(), true),
            ExprKind::Continue => Err(Flow::Continue),
            ExprKind::Return(v) => self.eval_jump(v.as_deref(), false),
            ExprKind::Try(inner) => self.eval_try(inner, span),
            ExprKind::Format { mac, fmt } => self.eval_format_macro(mac, fmt, span),
            ExprKind::Dbg(inner) => self.eval_dbg(inner, span),
        }
    }

    fn eval_assign(
        &mut self,
        op: Option<BinOp>,
        target: &ExprIr,
        value: &ExprIr,
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        match op {
            None => {
                let val = self.eval_expr(value)?;
                self.assign_target(target, val, span)?;
            }
            Some(op) => {
                let rhs = self.eval_expr(value)?;
                let cur = self.read_target_for_op(target, span)?;
                self.check_concat(op, &cur, &rhs, span)?;
                let next = apply_binop(self.backend, op, cur, rhs)
                    .map_err(|m| Flow::Err(self.diag(span, m, None)))?;
                self.assign_target(target, next, span)?;
            }
        }
        Ok(RtVal::Data(HotVal::Unit))
    }

    fn eval_if(
        &mut self,
        cond: &ExprIr,
        then: &BlockIr,
        els: Option<&ExprIr>,
    ) -> EResult<RtVal<B>, B> {
        let c = self.eval_expr(cond)?;
        let b = c.as_bool().ok_or_else(|| {
            Flow::Err(self.diag(
                cond.span,
                format!("`if` expects bool, got {}", c.kind_name()),
                None,
            ))
        })?;
        if b {
            self.eval_block(then)
        } else if let Some(e) = els {
            self.eval_expr(e)
        } else {
            Ok(RtVal::Data(HotVal::Unit))
        }
    }

    fn eval_if_let(
        &mut self,
        pat: &PatIr,
        expr: &ExprIr,
        then: &BlockIr,
        els: Option<&ExprIr>,
    ) -> EResult<RtVal<B>, B> {
        let val = self.eval_expr(expr)?;
        self.env.push_frame();
        let matched = self.bind_pat(pat, val);
        if matched {
            let res = self.eval_block(then);
            self.env.pop_frame();
            res
        } else {
            self.env.pop_frame();
            if let Some(e) = els {
                self.eval_expr(e)
            } else {
                Ok(RtVal::Data(HotVal::Unit))
            }
        }
    }

    fn eval_if_chain(
        &mut self,
        conds: &[CondIr],
        then: &BlockIr,
        els: Option<&ExprIr>,
    ) -> EResult<RtVal<B>, B> {
        self.env.push_frame();
        let mut all_ok = true;
        for cond in conds {
            match cond {
                CondIr::Bool(e) => {
                    let c = match self.eval_expr(e) {
                        Ok(v) => v,
                        Err(flow) => {
                            self.env.pop_frame();
                            return Err(flow);
                        }
                    };
                    let Some(b) = c.as_bool() else {
                        self.env.pop_frame();
                        return self
                            .err(e.span, format!("`if` expects bool, got {}", c.kind_name()));
                    };
                    if !b {
                        all_ok = false;
                        break;
                    }
                }
                CondIr::Let { pat, expr } => {
                    let val = match self.eval_expr(expr) {
                        Ok(v) => v,
                        Err(flow) => {
                            self.env.pop_frame();
                            return Err(flow);
                        }
                    };
                    if !self.bind_pat(pat, val) {
                        all_ok = false;
                        break;
                    }
                }
            }
        }
        if all_ok {
            let res = self.eval_block(then);
            self.env.pop_frame();
            res
        } else {
            self.env.pop_frame();
            if let Some(e) = els {
                self.eval_expr(e)
            } else {
                Ok(RtVal::Data(HotVal::Unit))
            }
        }
    }

    fn eval_match(&mut self, expr: &ExprIr, arms: &[ArmIr], span: Span) -> EResult<RtVal<B>, B> {
        let val = self.eval_expr(expr)?;
        for arm in arms {
            let probe = match val.try_clone() {
                Some(v) => v,
                None => {
                    // Only one arm can consume a non-cloneable value; try matching by shape first.
                    if !pat_matches_ref(&arm.pat, &val) {
                        continue;
                    }
                    return self.run_arm_consuming(arm, val);
                }
            };
            self.env.push_frame();
            if self.bind_pat(&arm.pat, probe) {
                let guard_ok = match &arm.guard {
                    Some(g) => match self.eval_expr(g) {
                        Ok(gv) => gv.as_bool().unwrap_or(false),
                        Err(flow) => {
                            self.env.pop_frame();
                            return Err(flow);
                        }
                    },
                    None => true,
                };
                if guard_ok {
                    let res = self.eval_expr(&arm.body);
                    self.env.pop_frame();
                    return res;
                }
            }
            self.env.pop_frame();
        }
        self.err(span, "non-exhaustive `match`: no arm matched value")
    }

    fn eval_closure_expr(
        &mut self,
        params: &Arc<Vec<PatIr>>,
        body: &Arc<ExprIr>,
        captures: &Arc<Vec<String>>,
    ) -> EResult<RtVal<B>, B> {
        let mut cap_vals = Vec::with_capacity(captures.len());
        for name in captures.iter() {
            if let Some(val) = self.env.read_var(name) {
                cap_vals.push((name.clone(), val));
            }
        }
        Ok(RtVal::Closure(Rc::new(HotClosure {
            inner: ClosureImpl::Tree(TreeClosure {
                params: Arc::clone(params),
                body: Arc::clone(body),
                captured: RefCell::new(cap_vals),
                file: self.file.clone(),
                scope: self.scope.clone(),
            }),
        })))
    }

    fn eval_seq(&mut self, items: &[ExprIr], tuple: bool, span: Span) -> EResult<RtVal<B>, B> {
        if !tuple {
            self.check_len(items.len() as u128, span)?;
        }
        let vals: Vec<RtVal<B>> = items
            .iter()
            .map(|e| self.eval_expr(e))
            .collect::<EResult<_, B>>()?;
        Ok(if tuple {
            pack_tuple(vals)
        } else {
            pack_list(vals)
        })
    }

    fn eval_repeat(&mut self, expr: &ExprIr, len: &ExprIr, span: Span) -> EResult<RtVal<B>, B> {
        let val = self.eval_expr(expr)?;
        let n = self
            .eval_expr(len)?
            .as_hot()
            .and_then(HotVal::as_int)
            .ok_or_else(|| Flow::Err(self.diag(len.span, "repeat count must be an integer", None)))?
            .max(0);
        self.check_len(n as u128, span)?;
        let n = n as usize;
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let cloned = val.try_clone().ok_or_else(|| {
                Flow::Err(self.diag(expr.span, "cannot repeat non-cloneable value", None))
            })?;
            out.push(cloned);
        }
        Ok(pack_list(out))
    }

    fn eval_struct_lit(
        &mut self,
        path: &[String],
        fields: &[(String, ExprIr)],
        rest: Option<&ExprIr>,
    ) -> EResult<RtVal<B>, B> {
        let mut map: Vec<(Rc<str>, HotVal)> = Vec::with_capacity(fields.len());
        for (name, fexpr) in fields {
            let v = self.eval_expr(fexpr)?.into_hot().map_err(|o| {
                Flow::Err(self.diag(
                    fexpr.span,
                    format!(
                        "struct field `{name}` expects plain data, got {}",
                        o.kind_name()
                    ),
                    None,
                ))
            })?;
            map.push((Rc::from(name.as_str()), v));
        }
        if let Some(rest_expr) = rest {
            let rv = self.eval_expr(rest_expr)?;
            if let Some(HotVal::Struct(rs)) = rv.as_hot() {
                for (k, v) in &rs.fields {
                    if !map.iter().any(|(ek, _)| ek == k) {
                        map.push((k.clone(), v.clone()));
                    }
                }
            }
        }
        if path.len() >= 2 {
            let ty = path[path.len() - 2].as_str();
            let variant = path[path.len() - 1].as_str();
            Ok(RtVal::Data(HotVal::Enum {
                ty: Rc::from(ty),
                variant: Rc::from(variant),
                fields: EnumFields::Named(map),
            }))
        } else {
            let name = path.last().map(String::as_str).unwrap_or("");
            Ok(RtVal::Data(HotVal::new_struct(name, map)))
        }
    }

    /// The integer bounds of `from..to` / `from..=to` as `(start, end_exclusive)`, in `i128` so
    /// that `end - start` and `..=i64::MAX` cannot overflow.
    fn range_bounds(
        &mut self,
        from: Option<&ExprIr>,
        to: Option<&ExprIr>,
        inclusive: bool,
        span: Span,
    ) -> EResult<(i128, i128), B> {
        let start = match from {
            Some(e) => self
                .eval_expr(e)?
                .as_hot()
                .and_then(HotVal::as_int)
                .ok_or_else(|| {
                    Flow::Err(self.diag(e.span, "range start must be an integer", None))
                })?,
            None => 0,
        };
        let end = match to {
            Some(e) => self
                .eval_expr(e)?
                .as_hot()
                .and_then(HotVal::as_int)
                .ok_or_else(|| {
                    Flow::Err(self.diag(e.span, "range end must be an integer", None))
                })?,
            None => return self.err(span, "unbounded range cannot be materialized"),
        };
        let end = i128::from(end) + i128::from(inclusive);
        Ok((i128::from(start), end))
    }

    fn eval_range(
        &mut self,
        from: Option<&ExprIr>,
        to: Option<&ExprIr>,
        inclusive: bool,
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        let (start, end) = self.range_bounds(from, to, inclusive, span)?;
        // Checked before anything is allocated: a billion-item range fails here, at once.
        let count = (end - start).max(0);
        self.check_len(count as u128, span)?;
        let out: Vec<HotVal> = (start..end).map(|i| HotVal::Int(i as i64)).collect();
        Ok(RtVal::Data(HotVal::list(out)))
    }

    fn eval_cast(&mut self, expr: &ExprIr, ty: &str, span: Span) -> EResult<RtVal<B>, B> {
        let v = self.eval_expr(expr)?;
        cast_val(v, ty).map_err(|m| Flow::Err(self.diag(span, m, None)))
    }

    /// Runs one loop body iteration; `Ok(false)` stops the loop (`break`).
    fn loop_body(&mut self, body: &BlockIr) -> EResult<bool, B> {
        match self.eval_block(body) {
            Ok(_) | Err(Flow::Continue) => Ok(true),
            Err(Flow::Break(_)) => Ok(false),
            Err(other) => Err(other),
        }
    }

    fn eval_for(
        &mut self,
        pat: &PatIr,
        iter: &ExprIr,
        body: &BlockIr,
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        // `for i in a..b` counts without building the list: only fuel bounds it.
        if let ExprKind::Range {
            from,
            to: Some(to),
            inclusive,
        } = &iter.kind
        {
            let (start, end) =
                self.range_bounds(from.as_deref(), Some(to), *inclusive, iter.span)?;
            let mut i = start;
            while i < end {
                self.tick(span)?;
                if !self.for_iteration(pat, RtVal::Data(HotVal::Int(i as i64)), body, span)? {
                    break;
                }
                i += 1;
            }
            return Ok(RtVal::Data(HotVal::Unit));
        }
        let list = into_rt_vec(self.eval_expr(iter)?).ok_or_else(|| {
            Flow::Err(self.diag(iter.span, "`for` expects a list or range", None))
        })?;
        for item in list {
            self.tick(span)?;
            if !self.for_iteration(pat, item, body, span)? {
                break;
            }
        }
        Ok(RtVal::Data(HotVal::Unit))
    }

    fn for_iteration(
        &mut self,
        pat: &PatIr,
        item: RtVal<B>,
        body: &BlockIr,
        span: Span,
    ) -> EResult<bool, B> {
        self.env.push_frame();
        let res = if self.bind_pat(pat, item) {
            self.loop_body(body)
        } else {
            Err(Flow::Err(self.diag(
                span,
                "`for` pattern did not match",
                None,
            )))
        };
        self.env.pop_frame();
        res
    }

    fn eval_while(&mut self, cond: &ExprIr, body: &BlockIr, span: Span) -> EResult<RtVal<B>, B> {
        loop {
            self.tick(span)?;
            let c = self.eval_expr(cond)?;
            if !c.as_bool().unwrap_or(false) || !self.loop_body(body)? {
                break;
            }
        }
        Ok(RtVal::Data(HotVal::Unit))
    }

    fn eval_loop(&mut self, body: &BlockIr, span: Span) -> EResult<RtVal<B>, B> {
        loop {
            self.tick(span)?;
            match self.eval_block(body) {
                Ok(_) | Err(Flow::Continue) => {}
                Err(Flow::Break(v)) => return Ok(v.unwrap_or(RtVal::Data(HotVal::Unit))),
                Err(other) => return Err(other),
            }
        }
    }

    /// `break value` (`is_break`) or `return value`.
    fn eval_jump(&mut self, value: Option<&ExprIr>, is_break: bool) -> EResult<RtVal<B>, B> {
        let val = match value {
            Some(e) => Some(self.eval_expr(e)?),
            None => None,
        };
        if is_break {
            Err(Flow::Break(val))
        } else {
            Err(Flow::Return(val.unwrap_or(RtVal::Data(HotVal::Unit))))
        }
    }

    fn eval_try(&mut self, inner: &ExprIr, span: Span) -> EResult<RtVal<B>, B> {
        match self.eval_expr(inner)? {
            RtVal::Opt(Some(v)) => Ok(*v),
            RtVal::Opt(None) => Err(Flow::Return(RtVal::Data(HotVal::none()))),
            RtVal::Data(HotVal::Opt(Some(v))) => Ok(RtVal::Data(*v)),
            RtVal::Data(HotVal::Opt(None)) => Err(Flow::Return(RtVal::Data(HotVal::none()))),
            RtVal::Data(HotVal::Enum {
                variant,
                fields: EnumFields::Tuple(mut items),
                ..
            }) if &*variant == "Ok" && items.len() == 1 => Ok(RtVal::Data(items.remove(0))),
            RtVal::Data(HotVal::Enum {
                ty,
                variant,
                fields,
            }) if &*variant == "Err" => Err(Flow::Return(RtVal::Data(HotVal::Enum {
                ty,
                variant,
                fields,
            }))),
            other => self.err(
                span,
                format!("`?` expects Option or Result, got {}", other.kind_name()),
            ),
        }
    }

    fn eval_format_macro(&mut self, mac: &str, fmt: &FormatIr, span: Span) -> EResult<RtVal<B>, B> {
        let formatted = self.eval_format(fmt, span)?;
        match mac {
            "format" => Ok(RtVal::Data(HotVal::str(formatted))),
            "println" => {
                println!("{formatted}");
                Ok(RtVal::Data(HotVal::Unit))
            }
            "eprintln" => {
                eprintln!("{formatted}");
                Ok(RtVal::Data(HotVal::Unit))
            }
            "print" => {
                print!("{formatted}");
                Ok(RtVal::Data(HotVal::Unit))
            }
            "eprint" => {
                eprint!("{formatted}");
                Ok(RtVal::Data(HotVal::Unit))
            }
            "panic" | "unreachable" | "todo" => self.err(span, format!("{mac}!: {formatted}")),
            _ => self.err(span, format!("unsupported format macro `{mac}!`")),
        }
    }

    fn eval_dbg(&mut self, inner: &ExprIr, span: Span) -> EResult<RtVal<B>, B> {
        let val = self.eval_expr(inner)?;
        let text = match &val {
            RtVal::Data(h) => format!("{h:?}"),
            other => format!("<{}>", other.kind_name()),
        };
        eprintln!(
            "[{}:{}:{}] = {text}",
            self.file
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("hot"),
            span.line,
            span.col
        );
        Ok(val)
    }

    fn run_arm_consuming(&mut self, arm: &ArmIr, val: RtVal<B>) -> EResult<RtVal<B>, B> {
        self.env.push_frame();
        self.bind_pat(&arm.pat, val);
        let res = self.eval_expr(&arm.body);
        self.env.pop_frame();
        res
    }

    fn eval_path(&mut self, segs: &[String], span: Span) -> EResult<RtVal<B>, B> {
        if segs.len() == 1 {
            let name = &segs[0];
            if let Some(v) = self.env.read_var(name) {
                return Ok(v);
            }
            if name == "None" {
                return Ok(RtVal::Data(HotVal::none()));
            }
        }
        if segs.len() == 2 && segs[0] == "Option" && segs[1] == "None" {
            return Ok(RtVal::Data(HotVal::none()));
        }
        // `const`s of the running file (`NAME`, `self::NAME`, `Type::NAME`, `Self::NAME`) before
        // host and enum fallbacks.
        if let Some(v) = self.eval_scope_const(segs, span)? {
            return Ok(v);
        }
        // Consumer-registered host constants (`brand::APP_NAME`, etc.).
        if let Some(v) = self.backend.host().const_value(segs) {
            return Ok(RtVal::Data(v));
        }
        if let Some(v) = self.backend.path_value(segs) {
            return Ok(v);
        }
        // Multi-segment path ending with an UpperCamelCase identifier -> unit enum variant!
        if segs.len() >= 2 {
            let ty = segs[segs.len() - 2].as_str();
            let variant = segs[segs.len() - 1].as_str();
            if variant
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_uppercase())
            {
                return Ok(RtVal::Data(HotVal::unit_variant(ty, variant)));
            }
        }
        // Single uppercase identifier -> unit variant with unknown enum name.
        if segs.len() == 1
            && segs[0]
                .chars()
                .next()
                .is_some_and(|c| c.is_ascii_uppercase())
        {
            return Ok(RtVal::Data(HotVal::unit_variant("", &segs[0])));
        }
        self.err(
            span,
            format!("unknown variable or path `{}`", segs.join("::")),
        )
    }

    /// The value of the const `segs` names in the running file's scope, if it names one.
    fn eval_scope_const(&mut self, segs: &[String], span: Span) -> EResult<Option<RtVal<B>>, B> {
        let scope = self.scope.clone();
        let Some((key, item)) = scope.resolve_const(segs) else {
            return Ok(None);
        };
        match item {
            ScopeConst::Ready(ExprIr {
                kind: ExprKind::Lit(lit),
                ..
            }) => Ok(Some(RtVal::Data(lit_to_val(lit)))),
            ScopeConst::Ready(expr) => {
                // An initializer that did not fold (`px(4.)`, a struct literal) runs where it is
                // used, on its own (consts are acyclic: a cycle is `NotLowerable`).
                self.enter_call(span)?;
                let prev_env = std::mem::replace(&mut self.env, Env::new());
                let res = self.eval_expr(expr);
                self.env = prev_env;
                self.depth -= 1;
                res.map(Some)
            }
            ScopeConst::NotLowerable(n) => self.err(
                span,
                format!(
                    "`const {key}` cannot be used in a hot view: {} (line {}, column {})",
                    n.reason, n.span.line, n.span.col
                ),
            ),
        }
    }

    fn eval_call(
        &mut self,
        func: &ExprIr,
        arg_exprs: &[ExprIr],
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        let mut args = Vec::with_capacity(arg_exprs.len());
        for a in arg_exprs {
            args.push(self.eval_expr(a)?);
        }

        if let ExprKind::Path(segs) = &func.kind {
            return self.eval_path_call(segs, args, arg_exprs, span);
        }

        // Calling a closure expression directly: `(f)(args)`.
        let callee = self.eval_expr(func)?;
        match callee {
            RtVal::Closure(c) => self.invoke_closure(&c, args, span),
            other => self.err(span, format!("cannot call {}", other.kind_name())),
        }
    }

    /// `Some`, `Ok`, `String::new`, `f32::from` and the other std constructors; gives the
    /// arguments back when `segs` is not one of them.
    fn eval_builtin_call(
        &mut self,
        segs: &[String],
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<Result<RtVal<B>, Vec<RtVal<B>>>, B> {
        let last = segs.last().map(String::as_str).unwrap_or("");
        // Built-in constructors & std helpers.
        if (segs.len() == 1 && last == "Some")
            || (segs.len() == 2 && segs[0] == "Option" && last == "Some")
        {
            let v = args
                .into_iter()
                .next()
                .ok_or_else(|| Flow::Err(self.diag(span, "`Some` expects 1 argument", None)))?;
            return Ok(Ok(pack_opt(Some(v))));
        }
        if (segs.len() == 1 && (last == "Ok" || last == "Err"))
            || (segs.len() == 2 && segs[0] == "Result" && (last == "Ok" || last == "Err"))
        {
            let v = args
                .into_iter()
                .next()
                .ok_or_else(|| {
                    Flow::Err(self.diag(span, format!("`{last}` expects 1 argument"), None))
                })?
                .into_hot()
                .map_err(|o| {
                    Flow::Err(self.diag(
                        span,
                        format!("`{last}` expects plain data, got {}", o.kind_name()),
                        None,
                    ))
                })?;
            return Ok(Ok(RtVal::Data(HotVal::Enum {
                ty: Rc::from("Result"),
                variant: Rc::from(last),
                fields: EnumFields::Tuple(vec![v]),
            })));
        }
        if segs.len() == 2 && segs[0] == "String" && last == "new" {
            return Ok(Ok(RtVal::Data(HotVal::str(""))));
        }
        if segs.len() == 2 && segs[0] == "String" && last == "from" {
            let s = args
                .first()
                .and_then(RtVal::as_str)
                .unwrap_or("")
                .to_string();
            return Ok(Ok(RtVal::Data(HotVal::str(s))));
        }
        if segs.len() == 2 && segs[0] == "Vec" && last == "new" {
            return Ok(Ok(RtVal::Data(HotVal::list(Vec::new()))));
        }
        if segs.len() == 2 && segs[0] == "Default" && last == "default" {
            return Ok(Ok(RtVal::Data(HotVal::Unit)));
        }
        if segs.len() == 2 && last == "from" {
            match segs[0].as_str() {
                "f32" | "f64" => {
                    let v = args.first().and_then(RtVal::as_hot).ok_or_else(|| {
                        Flow::Err(self.diag(span, "`f32::from` expects a value", None))
                    })?;
                    let f = match v {
                        HotVal::Bool(b) => f64::from(u8::from(*b)),
                        other => other.as_float().ok_or_else(|| {
                            Flow::Err(self.diag(
                                span,
                                format!("cannot convert {} to float", other.type_name()),
                                None,
                            ))
                        })?,
                    };
                    return Ok(Ok(RtVal::Data(HotVal::Float(f))));
                }
                "usize" | "isize" | "u8" | "u16" | "u32" | "u64" | "i8" | "i16" | "i32" | "i64" => {
                    let v = args.first().and_then(RtVal::as_hot).ok_or_else(|| {
                        Flow::Err(self.diag(
                            span,
                            format!("`{}::from` expects a value", segs[0]),
                            None,
                        ))
                    })?;
                    let i = match v {
                        HotVal::Int(n) => *n,
                        HotVal::Bool(b) => i64::from(*b),
                        HotVal::Char(c) => i64::from(*c as u32),
                        other => {
                            return self.err(
                                span,
                                format!("cannot convert {} to {}", other.type_name(), segs[0]),
                            );
                        }
                    };
                    return Ok(Ok(RtVal::Data(HotVal::Int(i))));
                }
                _ => {}
            }
        }

        Ok(Err(args))
    }

    fn eval_path_call(
        &mut self,
        segs: &[String],
        args: Vec<RtVal<B>>,
        arg_exprs: &[ExprIr],
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        let args = match self.eval_builtin_call(segs, args, span)? {
            Ok(v) => return Ok(v),
            Err(args) => args,
        };
        // 1. Exact consumer-registered host function (e.g. `theme::palette`, `shell::card`).
        if let Some(host_fn) = self.backend.host().exact_function(segs) {
            return self.call_host(&host_fn, args, span);
        }

        // 2. Local variable holding a closure (`let f = |x| ...; f(1)`).
        if segs.len() == 1 {
            if let Some(RtVal::Closure(c)) =
                self.env.lookup_ref(&segs[0]).and_then(RtVal::try_clone)
            {
                return self.invoke_closure(&c, args, span);
            }
        }

        let is_core_ctor = matches!(
            segs,
            [one] if matches!(
                one.as_str(),
                "div"
                    | "v_flex"
                    | "h_flex"
                    | "px"
                    | "rems"
                    | "relative"
                    | "rgb"
                    | "rgba"
                    | "hsla"
                    | "size"
                    | "point"
            )
        );

        // 3a. A function of the running file: a `#[hot_ui]` function or unannotated helper
        //     (`name`, `self::name`), or an associated function (`Type::name`, `Self::name`).
        //     Takes priority over last-segment host aliases so a local `fn card(...)` isn't
        //     shadowed by `shell::card`.
        if !is_core_ctor {
            let scope = self.scope.clone();
            match scope.resolve_fn(segs) {
                Some(Ok(local_fn)) => {
                    return self.invoke_sibling(&scope, local_fn, args, arg_exprs, span);
                }
                Some(Err(why)) => return Err(self.not_lowerable_call(segs, why, span)),
                None => {}
            }
        }

        // 3b. Consumer-registered host function via last-segment alias (e.g. imported `palette`).
        if let Some(host_fn) = self.backend.host().function(segs) {
            return self.call_host(&host_fn, args, span);
        }

        // 3c. Cross-file sibling `#[hot_ui]` function (with lazy disk loading on first call).
        if !is_core_ctor {
            if let Some((scope, sibling)) = HotRegistry::global().sibling_scoped(&self.file, segs) {
                return self.invoke_sibling(&scope, &sibling, args, arg_exprs, span);
            }
        }

        // 4. Enum tuple-variant constructor (`Action::Select(3)`, `MyVariant(x)`), else
        // 5. backend built-in constructors (div, v_flex, h_flex, px, Button::new, etc.).
        self.ctor_call(segs, args, span)
    }

    #[inline(never)]
    fn call_host(
        &mut self,
        host_fn: &HostFn<B>,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        let mut ctx = Ctx {
            window: self.window.as_deref_mut(),
            cx: self.cx,
            backend: self.backend,
        };
        host_fn(args, &mut ctx).map_err(|m| Flow::Err(self.diag(span, m, None)))
    }

    #[cold]
    #[inline(never)]
    fn not_lowerable_call(&self, segs: &[String], why: &NotLowerable, span: Span) -> Flow<B> {
        Flow::Err(
            self.diag(
                span,
                format!(
                    "`{}` cannot run in a hot view: {} (line {}, column {})",
                    segs.join("::"),
                    why.reason,
                    why.span.line,
                    why.span.col
                ),
                Some(
                    "unannotated helpers are interpreted when they use the supported subset; move \
                 this call into compiled code or simplify the helper"
                        .into(),
                ),
            ),
        )
    }

    #[inline(never)]
    fn ctor_call(
        &mut self,
        segs: &[String],
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        let last = segs.last().map(String::as_str).unwrap_or("");
        if last.chars().next().is_some_and(|c| c.is_ascii_uppercase()) {
            let ty = if segs.len() >= 2 {
                segs[segs.len() - 2].as_str()
            } else {
                ""
            };
            let mut hot_args = Vec::with_capacity(args.len());
            for a in args {
                hot_args.push(a.into_hot().map_err(|o| {
                    Flow::Err(self.diag(
                        span,
                        format!("enum variant `{last}` expects data, got {}", o.kind_name()),
                        None,
                    ))
                })?);
            }
            return Ok(RtVal::Data(HotVal::Enum {
                ty: Rc::from(ty),
                variant: Rc::from(last),
                fields: EnumFields::Tuple(hot_args),
            }));
        }
        let mut ctx = Ctx {
            window: self.window.as_deref_mut(),
            cx: self.cx,
            backend: self.backend,
        };
        match self.backend.call_fn(segs, args, &mut ctx) {
            Ok(Some(v)) => Ok(v),
            Ok(None) => {
                let joined = segs.join("::");
                let hint = self.fn_hint(&joined);
                self.err_hint(span, format!("unknown function `{joined}`"), hint)
            }
            Err(m) => self.err(span, m),
        }
    }

    /// Borrows a plain-data `HotVal` through a variable / field chain without cloning intermediates.
    fn resolve_borrowed_hot(&self, expr: &ExprIr) -> Option<&HotVal> {
        match &expr.kind {
            ExprKind::Path(segs) if segs.len() == 1 => self.env.lookup_ref(&segs[0])?.as_hot(),
            ExprKind::Ref(inner)
            | ExprKind::Unary {
                op: UnOp::Deref,
                expr: inner,
            } => self.resolve_borrowed_hot(inner),
            ExprKind::Field { base, member } => self.resolve_borrowed_hot(base)?.field(member),
            _ => None,
        }
    }

    fn eval_field(&mut self, base: &ExprIr, member: &str, span: Span) -> EResult<RtVal<B>, B> {
        // Borrow fast-path: walk `props.nested.field` directly through `env.lookup_ref` without
        // cloning intermediate structs or lists.
        if let Some(h) = self.resolve_borrowed_hot(base) {
            return match h {
                HotVal::Opaque(o) => {
                    if let Some(f) = self.backend.opaque_field(o, member) {
                        Ok(RtVal::Data(f))
                    } else {
                        self.err(
                            span,
                            format!("unknown field `.{member}` on `{}`", o.short_type_name()),
                        )
                    }
                }
                other => {
                    if let Some(f) = other.field(member) {
                        Ok(RtVal::Data(f.clone()))
                    } else {
                        self.err(
                            span,
                            format!("unknown field `.{member}` on {}", other.type_name()),
                        )
                    }
                }
            };
        }

        let val = self.eval_expr(base)?;
        match &val {
            RtVal::Data(HotVal::Opaque(o)) => {
                if let Some(f) = self.backend.opaque_field(o, member) {
                    return Ok(RtVal::Data(f));
                }
                self.err(
                    span,
                    format!("unknown field `.{member}` on `{}`", o.short_type_name()),
                )
            }
            RtVal::Data(h) => {
                if let Some(f) = h.field(member) {
                    return Ok(RtVal::Data(f.clone()));
                }
                self.err(
                    span,
                    format!("unknown field `.{member}` on {}", h.type_name()),
                )
            }
            RtVal::Tuple(_items) => {
                let ix = member.parse::<usize>().map_err(|_| {
                    Flow::Err(self.diag(span, format!("invalid tuple index `.{member}`"), None))
                })?;
                let mut items = match val {
                    RtVal::Tuple(v) => v,
                    _ => unreachable!(),
                };
                if ix < items.len() {
                    Ok(items.swap_remove(ix))
                } else {
                    self.err(span, format!("tuple index `.{ix}` out of bounds"))
                }
            }
            other => self.err(
                span,
                format!("cannot read field `.{member}` on {}", other.kind_name()),
            ),
        }
    }

    fn eval_index(&mut self, base: &ExprIr, index: &ExprIr, span: Span) -> EResult<RtVal<B>, B> {
        // Slice range indexing: `list[a..b]`, `list[..b]`, `list[a..]`, `list[..]`, `list[a..=b]`.
        if let ExprKind::Range {
            from,
            to,
            inclusive,
        } = &index.kind
        {
            let start_opt = match from {
                Some(e) => Some(
                    self.eval_expr(e)?
                        .as_hot()
                        .and_then(HotVal::as_int)
                        .ok_or_else(|| {
                            Flow::Err(self.diag(e.span, "slice start must be an integer", None))
                        })?
                        .max(0) as usize,
                ),
                None => None,
            };
            let end_opt = match to {
                Some(e) => Some(
                    self.eval_expr(e)?
                        .as_hot()
                        .and_then(HotVal::as_int)
                        .ok_or_else(|| {
                            Flow::Err(self.diag(e.span, "slice end must be an integer", None))
                        })?
                        .max(0) as usize,
                ),
                None => None,
            };
            let resolve_bounds = |len: usize| -> Result<(usize, usize), String> {
                let start = start_opt.unwrap_or(0);
                let end = match end_opt {
                    Some(e) if *inclusive => e.saturating_add(1),
                    Some(e) => e,
                    None => len,
                };
                if start <= end && end <= len {
                    Ok((start, end))
                } else {
                    Err(format!(
                        "slice range {start}..{end} out of bounds (len {len})"
                    ))
                }
            };
            if let Some(h) = self.resolve_borrowed_hot(base) {
                match h {
                    HotVal::List(items) => {
                        let (lo, hi) = resolve_bounds(items.len())
                            .map_err(|m| Flow::Err(self.diag(span, m, None)))?;
                        return Ok(RtVal::Data(HotVal::list(items[lo..hi].to_vec())));
                    }
                    HotVal::Str(s) => {
                        let (lo, hi) = resolve_bounds(s.len())
                            .map_err(|m| Flow::Err(self.diag(span, m, None)))?;
                        let sub = s.get(lo..hi).ok_or_else(|| {
                            Flow::Err(self.diag(
                                span,
                                format!("string slice {lo}..{hi} is not on char boundary"),
                                None,
                            ))
                        })?;
                        return Ok(RtVal::Data(HotVal::str(sub)));
                    }
                    _ => {}
                }
            }
            let target = self.eval_expr(base)?;
            return match target {
                RtVal::Data(HotVal::List(items)) => {
                    let (lo, hi) = resolve_bounds(items.len())
                        .map_err(|m| Flow::Err(self.diag(span, m, None)))?;
                    Ok(RtVal::Data(HotVal::list(items[lo..hi].to_vec())))
                }
                RtVal::List(items) => {
                    let (lo, hi) = resolve_bounds(items.len())
                        .map_err(|m| Flow::Err(self.diag(span, m, None)))?;
                    let mut out = Vec::with_capacity(hi - lo);
                    for item in &items[lo..hi] {
                        out.push(item.try_clone().ok_or_else(|| {
                            Flow::Err(self.diag(
                                span,
                                "cannot slice list of non-cloneable elements",
                                None,
                            ))
                        })?);
                    }
                    Ok(pack_list(out))
                }
                RtVal::Data(HotVal::Str(s)) => {
                    let (lo, hi) =
                        resolve_bounds(s.len()).map_err(|m| Flow::Err(self.diag(span, m, None)))?;
                    let sub = s.get(lo..hi).ok_or_else(|| {
                        Flow::Err(self.diag(
                            span,
                            format!("string slice {lo}..{hi} is not on char boundary"),
                            None,
                        ))
                    })?;
                    Ok(RtVal::Data(HotVal::str(sub)))
                }
                other => self.err(span, format!("cannot slice {}", other.kind_name())),
            };
        }

        let ix = self
            .eval_expr(index)?
            .as_hot()
            .and_then(HotVal::as_int)
            .ok_or_else(|| Flow::Err(self.diag(index.span, "index must be an integer", None)))?
            as usize;
        // Borrow fast-path for `props.items[i]`.
        if let Some(HotVal::List(items)) = self.resolve_borrowed_hot(base) {
            return items.get(ix).cloned().map(RtVal::Data).ok_or_else(|| {
                Flow::Err(self.diag(
                    span,
                    format!("index {ix} out of bounds (len {})", items.len()),
                    None,
                ))
            });
        }
        let list = self.eval_expr(base)?;
        match list {
            RtVal::Data(HotVal::List(items)) => {
                items.get(ix).cloned().map(RtVal::Data).ok_or_else(|| {
                    Flow::Err(self.diag(
                        span,
                        format!("index {ix} out of bounds (len {})", items.len()),
                        None,
                    ))
                })
            }
            RtVal::List(mut items) => {
                if ix < items.len() {
                    Ok(items.remove(ix))
                } else {
                    self.err(
                        span,
                        format!("index {ix} out of bounds (len {})", items.len()),
                    )
                }
            }
            other => self.err(span, format!("cannot index into {}", other.kind_name())),
        }
    }

    fn eval_unary(&mut self, op: UnOp, inner: &ExprIr, span: Span) -> EResult<RtVal<B>, B> {
        let v = self.eval_expr(inner)?;
        match op {
            UnOp::Deref => Ok(v),
            UnOp::Not => match v.as_hot() {
                Some(HotVal::Bool(b)) => Ok(RtVal::Data(HotVal::Bool(!b))),
                Some(HotVal::Int(i)) => Ok(RtVal::Data(HotVal::Int(!i))),
                _ => self.err(span, format!("cannot apply `!` to {}", v.kind_name())),
            },
            UnOp::Neg => match v.as_hot() {
                Some(HotVal::Int(i)) => Ok(RtVal::Data(HotVal::Int(-i))),
                Some(HotVal::Float(f)) => Ok(RtVal::Data(HotVal::Float(-f))),
                _ => self.err(span, format!("cannot negate {}", v.kind_name())),
            },
        }
    }

    fn eval_binary(
        &mut self,
        op: BinOp,
        lhs: &ExprIr,
        rhs: &ExprIr,
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        if matches!(op, BinOp::And | BinOp::Or) {
            return self.eval_short_circuit(op, lhs, rhs);
        }
        let l = self.eval_expr(lhs)?;
        let r = self.eval_expr(rhs)?;
        self.binop(op, l, r, span)
    }

    #[inline(never)]
    fn binop(&mut self, op: BinOp, l: RtVal<B>, r: RtVal<B>, span: Span) -> EResult<RtVal<B>, B> {
        self.check_concat(op, &l, &r, span)?;
        apply_binop(self.backend, op, l, r).map_err(|m| Flow::Err(self.diag(span, m, None)))
    }

    /// `&&` and `||`, which evaluate their right side only when it decides the result.
    #[inline(never)]
    fn eval_short_circuit(
        &mut self,
        op: BinOp,
        lhs: &ExprIr,
        rhs: &ExprIr,
    ) -> EResult<RtVal<B>, B> {
        let decided_by_lhs = op == BinOp::Or;
        let sym = if decided_by_lhs { "||" } else { "&&" };
        let l = self.eval_expr(lhs)?;
        let lb = self.expect_bool(&l, lhs.span, sym)?;
        if lb == decided_by_lhs {
            return Ok(RtVal::Data(HotVal::Bool(lb)));
        }
        let r = self.eval_expr(rhs)?;
        let rb = self.expect_bool(&r, rhs.span, sym)?;
        Ok(RtVal::Data(HotVal::Bool(rb)))
    }

    fn expect_bool(&self, v: &RtVal<B>, span: Span, sym: &str) -> EResult<bool, B> {
        v.as_bool().ok_or_else(|| {
            Flow::Err(self.diag(
                span,
                format!("`{sym}` expects bool, got {}", v.kind_name()),
                None,
            ))
        })
    }

    fn read_target_for_op(&mut self, target: &ExprIr, span: Span) -> EResult<RtVal<B>, B> {
        match &target.kind {
            ExprKind::Unary {
                op: UnOp::Deref,
                expr,
            } => self.read_target_for_op(expr, span),
            ExprKind::Path(segs) if segs.len() == 1 => {
                self.env.read_var(&segs[0]).ok_or_else(|| {
                    Flow::Err(self.diag(span, format!("unknown variable `{}`", segs[0]), None))
                })
            }
            ExprKind::Field { base, member } => self.eval_field(base, member, span),
            _ => self.err(span, "unsupported assignment target"),
        }
    }

    fn assign_target(&mut self, target: &ExprIr, val: RtVal<B>, span: Span) -> EResult<(), B> {
        match &target.kind {
            ExprKind::Unary {
                op: UnOp::Deref,
                expr,
            } => self.assign_target(expr, val, span),
            ExprKind::Path(segs) if segs.len() == 1 => {
                if let Some(slot) = self.env.lookup_mut(&segs[0]) {
                    *slot = val;
                    Ok(())
                } else {
                    self.err(
                        span,
                        format!("cannot assign to unknown variable `{}`", segs[0]),
                    )
                }
            }
            ExprKind::Field { base, member } => {
                let mut cur = base.as_ref();
                while let ExprKind::Unary {
                    op: UnOp::Deref,
                    expr,
                } = &cur.kind
                {
                    cur = expr;
                }
                if let Some(var) = cur.as_var() {
                    let hv = val.into_hot().map_err(|o| {
                        Flow::Err(self.diag(
                            span,
                            format!("field assignment expects data, got {}", o.kind_name()),
                            None,
                        ))
                    })?;
                    if let Some(RtVal::Data(target_val)) = self.env.lookup_mut(var) {
                        if let Some(field_mut) = target_val.field_mut(member) {
                            *field_mut = hv;
                            return Ok(());
                        }
                    }
                    return self.err(span, format!("cannot assign field `.{member}` on `{var}`"));
                }
                self.err(span, "unsupported nested field assignment")
            }
            _ => self.err(span, "unsupported assignment target"),
        }
    }

    /// `push`, `pop`, `extend`, `push_str`, `retain` and `sort_by_key` on the variable `var`,
    /// updated in place (using COW `Rc::make_mut` on shared lists). `None` when `var` is not a
    /// variable this applies to.
    #[inline(never)]
    fn eval_mut_method(
        &mut self,
        var: &str,
        method: &str,
        arg_exprs: &[ExprIr],
        span: Span,
    ) -> EResult<Option<RtVal<B>>, B> {
        let mut args = Vec::with_capacity(arg_exprs.len());
        for a in arg_exprs {
            args.push(self.eval_expr(a)?);
        }
        match method {
            "push" => {
                let item = args.into_iter().next().ok_or_else(|| {
                    Flow::Err(self.diag(span, "`.push()` expects 1 argument", None))
                })?;
                let added_bytes = match item.as_hot() {
                    Some(HotVal::Char(c)) => c.len_utf8(),
                    Some(HotVal::Str(a)) => a.len(),
                    _ => 0,
                };
                self.check_grow(var, 1, added_bytes, span)?;
                if let Some(slot) = self.env.lookup_mut(var) {
                    let bad_kind = match slot {
                        RtVal::Data(HotVal::List(v)) => {
                            match item.into_hot() {
                                Ok(h) => Rc::make_mut(v).push(h),
                                Err(rt) => {
                                    let mut mixed: Vec<RtVal<B>> =
                                        v.iter().cloned().map(RtVal::Data).collect();
                                    mixed.push(rt);
                                    *slot = RtVal::List(mixed);
                                }
                            }
                            None
                        }
                        RtVal::List(v) => {
                            v.push(item);
                            None
                        }
                        RtVal::Data(HotVal::Str(s)) => {
                            let mut next = s.to_string();
                            match item.as_hot() {
                                Some(HotVal::Char(c)) => next.push(*c),
                                Some(HotVal::Str(a)) => next.push_str(a),
                                _ => {
                                    return self.err(span, "`.push()` on string expects char");
                                }
                            }
                            *s = Rc::from(next);
                            None
                        }
                        other => Some(other.kind_name()),
                    };
                    if let Some(kind) = bad_kind {
                        return self.err(
                            span,
                            format!("`.push()` expects a list or string, got {kind}"),
                        );
                    }
                    return Ok(Some(RtVal::Data(HotVal::Unit)));
                }
            }
            "push_str" => {
                let suffix = args
                    .first()
                    .and_then(RtVal::as_str)
                    .ok_or_else(|| Flow::Err(self.diag(span, "`.push_str()` expects &str", None)))?
                    .to_string();
                self.check_grow(var, 0, suffix.len(), span)?;
                if let Some(slot) = self.env.lookup_mut(var) {
                    let bad_kind = match slot {
                        RtVal::Data(HotVal::Str(s)) => {
                            let mut next = String::with_capacity(s.len() + suffix.len());
                            next.push_str(s);
                            next.push_str(&suffix);
                            *s = Rc::from(next);
                            None
                        }
                        other => Some(other.kind_name()),
                    };
                    if let Some(kind) = bad_kind {
                        return self
                            .err(span, format!("`.push_str()` expects a string, got {kind}"));
                    }
                    return Ok(Some(RtVal::Data(HotVal::Unit)));
                }
            }
            "extend" => {
                let extra = args
                    .into_iter()
                    .next()
                    .and_then(into_rt_vec)
                    .ok_or_else(|| {
                        Flow::Err(self.diag(span, "`.extend()` expects an iterable", None))
                    })?;
                self.check_grow(var, extra.len(), 0, span)?;
                if let Some(slot) = self.env.lookup_mut(var) {
                    let bad_kind = match slot {
                        RtVal::Data(HotVal::List(v)) => {
                            if extra.iter().all(RtVal::is_data) {
                                let vec_mut = Rc::make_mut(v);
                                for it in extra {
                                    vec_mut.push(it.into_hot().ok().unwrap());
                                }
                            } else {
                                let mut mixed: Vec<RtVal<B>> =
                                    v.iter().cloned().map(RtVal::Data).collect();
                                mixed.extend(extra);
                                *slot = RtVal::List(mixed);
                            }
                            None
                        }
                        RtVal::List(v) => {
                            v.extend(extra);
                            None
                        }
                        other => Some(other.kind_name()),
                    };
                    if let Some(kind) = bad_kind {
                        return self.err(span, format!("`.extend()` expects a list, got {kind}"));
                    }
                    return Ok(Some(RtVal::Data(HotVal::Unit)));
                }
            }
            "pop" => {
                if let Some(slot) = self.env.lookup_mut(var) {
                    let res = match slot {
                        RtVal::Data(HotVal::List(v)) => Ok(Rc::make_mut(v).pop().map(RtVal::Data)),
                        RtVal::List(v) => Ok(v.pop()),
                        RtVal::Data(HotVal::Str(s)) => {
                            let mut owned = s.to_string();
                            let popped = owned.pop().map(|c| RtVal::Data(HotVal::Char(c)));
                            *s = Rc::from(owned);
                            Ok(popped)
                        }
                        other => Err(other.kind_name()),
                    };
                    return match res {
                        Ok(popped) => Ok(Some(pack_opt(popped))),
                        Err(kind) => self.err(
                            span,
                            format!("`.pop()` expects a list or string, got {kind}"),
                        ),
                    };
                }
            }
            "retain" => {
                let cl = args.into_iter().next().ok_or_else(|| {
                    Flow::Err(self.diag(span, "`.retain()` expects closure", None))
                })?;
                let current = self.env.read_var(var);
                if let Some(cur_val) = current {
                    let items = into_rt_vec(cur_val).ok_or_else(|| {
                        Flow::Err(self.diag(span, "`.retain()` expects a list", None))
                    })?;
                    let mut kept = Vec::with_capacity(items.len());
                    for item in items {
                        let probe = item.try_clone().ok_or_else(|| {
                            Flow::Err(self.diag(span, "`.retain()` items must be cloneable", None))
                        })?;
                        let c = cl.try_clone().ok_or_else(|| {
                            Flow::Err(self.diag(
                                span,
                                "`.retain()` closure must be callable repeatedly",
                                None,
                            ))
                        })?;
                        if self
                            .call_rt_closure(c, vec![probe], span)?
                            .as_bool()
                            .unwrap_or(false)
                        {
                            kept.push(item);
                        }
                    }
                    if let Some(slot) = self.env.lookup_mut(var) {
                        *slot = pack_list(kept);
                    }
                    return Ok(Some(RtVal::Data(HotVal::Unit)));
                }
            }
            "sort_by_key" => {
                let cl = args.into_iter().next().ok_or_else(|| {
                    Flow::Err(self.diag(span, "`.sort_by_key()` expects closure", None))
                })?;
                let current = self.env.read_var(var);
                if let Some(cur_val) = current {
                    let items = into_rt_vec(cur_val).ok_or_else(|| {
                        Flow::Err(self.diag(span, "`.sort_by_key()` expects a list", None))
                    })?;
                    let mut keyed: Vec<(HotVal, RtVal<B>)> = Vec::with_capacity(items.len());
                    for item in items {
                        let probe = item.try_clone().ok_or_else(|| {
                            Flow::Err(self.diag(
                                span,
                                "`.sort_by_key()` items must be cloneable",
                                None,
                            ))
                        })?;
                        let c = cl.try_clone().ok_or_else(|| {
                            Flow::Err(self.diag(
                                span,
                                "`.sort_by_key()` closure must be callable repeatedly",
                                None,
                            ))
                        })?;
                        let key = self
                            .call_rt_closure(c, vec![probe], span)?
                            .into_hot()
                            .map_err(|o| {
                                Flow::Err(self.diag(
                                    span,
                                    format!(
                                        "`.sort_by_key()` key must be data, got {}",
                                        o.kind_name()
                                    ),
                                    None,
                                ))
                            })?;
                        keyed.push((key, item));
                    }
                    keyed.sort_by(|(a, _), (b, _)| {
                        a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal)
                    });
                    let sorted: Vec<RtVal<B>> = keyed.into_iter().map(|(_, it)| it).collect();
                    if let Some(slot) = self.env.lookup_mut(var) {
                        *slot = pack_list(sorted);
                    }
                    return Ok(Some(RtVal::Data(HotVal::Unit)));
                }
            }
            _ => {}
        }
        Ok(None)
    }

    /// The collection and string limits for growing the variable `var` by `items` items or
    /// `bytes` bytes, checked before it grows.
    fn check_grow(&self, var: &str, items: usize, bytes: usize, span: Span) -> EResult<(), B> {
        match self.env.lookup_ref(var) {
            Some(RtVal::Data(HotVal::List(v))) => {
                self.check_len(v.len() as u128 + items as u128, span)
            }
            Some(RtVal::List(v)) => self.check_len(v.len() as u128 + items as u128, span),
            Some(RtVal::Data(HotVal::Str(s))) => {
                self.check_str(s.len() as u128 + bytes as u128, span)
            }
            _ => Ok(()),
        }
    }

    fn eval_method_call(
        &mut self,
        recv_expr: &ExprIr,
        method: &str,
        arg_exprs: &[ExprIr],
        turbofish: Option<&str>,
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        // Mutating list/string methods (`push`, `pop`, `extend`, `push_str`, `retain`,
        // `sort_by_key`) update the variable in place (using COW `Rc::make_mut` on shared lists).
        if matches!(
            method,
            "push" | "pop" | "extend" | "push_str" | "retain" | "sort_by_key"
        ) {
            if let Some(var) = unwrap_deref_var(recv_expr) {
                if let Some(v) = self.eval_mut_method(var, method, arg_exprs, span)? {
                    return Ok(v);
                }
            }
        }

        let recv = self.eval_expr(recv_expr)?;

        // Fast-path short-circuiting combinators that only evaluate closure args when needed.
        match &recv {
            RtVal::Node(_) => match method {
                "when" => {
                    if arg_exprs.len() != 2 {
                        return self.err(span, "`.when(cond, |el| ...)` expects 2 arguments");
                    }
                    let cond = self.eval_expr(&arg_exprs[0])?.as_bool().ok_or_else(|| {
                        Flow::Err(self.diag(
                            arg_exprs[0].span,
                            "`.when` condition must be bool",
                            None,
                        ))
                    })?;
                    let closure = self.eval_expr(&arg_exprs[1])?;
                    if cond {
                        return self.call_rt_closure(closure, vec![recv], span);
                    }
                    return Ok(recv);
                }
                "when_some" => {
                    if arg_exprs.len() != 2 {
                        return self
                            .err(span, "`.when_some(opt, |el, v| ...)` expects 2 arguments");
                    }
                    let opt = into_rt_opt(self.eval_expr(&arg_exprs[0])?).ok_or_else(|| {
                        Flow::Err(self.diag(arg_exprs[0].span, "`.when_some` expects Option", None))
                    })?;
                    let closure = self.eval_expr(&arg_exprs[1])?;
                    if let Some(val) = opt {
                        return self.call_rt_closure(closure, vec![recv, val], span);
                    }
                    return Ok(recv);
                }
                "when_none" => {
                    if arg_exprs.len() != 2 {
                        return self.err(span, "`.when_none(opt, |el| ...)` expects 2 arguments");
                    }
                    let opt = into_rt_opt(self.eval_expr(&arg_exprs[0])?).ok_or_else(|| {
                        Flow::Err(self.diag(arg_exprs[0].span, "`.when_none` expects Option", None))
                    })?;
                    let closure = self.eval_expr(&arg_exprs[1])?;
                    if opt.is_none() {
                        return self.call_rt_closure(closure, vec![recv], span);
                    }
                    return Ok(recv);
                }
                "map" => {
                    if arg_exprs.len() != 1 {
                        return self.err(span, "`.map(|el| ...)` expects 1 argument");
                    }
                    let closure = self.eval_expr(&arg_exprs[0])?;
                    return self.call_rt_closure(closure, vec![recv], span);
                }
                _ => {}
            },
            RtVal::Data(HotVal::Bool(b)) if method == "then" => {
                if arg_exprs.len() != 1 {
                    return self.err(span, "`.then(|| ...)` expects 1 argument");
                }
                let b = *b;
                let closure = self.eval_expr(&arg_exprs[0])?;
                return if b {
                    let v = self.call_rt_closure(closure, Vec::new(), span)?;
                    Ok(pack_opt(Some(v)))
                } else {
                    Ok(RtVal::Data(HotVal::none()))
                };
            }
            _ => {}
        }

        // Evaluate all arguments eagerly for standard methods.
        let mut args = Vec::with_capacity(arg_exprs.len());
        for a in arg_exprs {
            args.push(self.eval_expr(a)?);
        }

        match recv {
            RtVal::Node(node) => {
                let mut ctx = Ctx {
                    window: self.window.as_deref_mut(),
                    cx: self.cx,
                    backend: self.backend,
                };
                match self.backend.node_method(node, method, args, &mut ctx) {
                    Ok(v) => Ok(v),
                    Err(msg) => {
                        let hint = if msg.starts_with("unknown method") {
                            self.method_hint(method)
                        } else {
                            None
                        };
                        self.err_hint(span, msg, hint)
                    }
                }
            }
            RtVal::Element(_) if method == "into_any_element" || method == "into" => Ok(recv),
            RtVal::Element(_) => self.err_hint(
                span,
                format!("unknown method `.{method}()` on finished Element"),
                self.method_hint(method),
            ),
            RtVal::Slots => crate::rt::eval_slots_method(self, method, args, span),
            RtVal::Callback(cb) => match method {
                "emit" => {
                    let action = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| {
                            Flow::Err(self.diag(
                                span,
                                "`.emit(action, window, cx)` expects action",
                                None,
                            ))
                        })?
                        .into_hot()
                        .map_err(|o| {
                            Flow::Err(self.diag(
                                span,
                                format!("action must be data, got {}", o.kind_name()),
                                None,
                            ))
                        })?;
                    let Some(window) = self.window.as_deref_mut() else {
                        return self.err(
                            span,
                            "cannot call `on_action.emit(...)` without a `&mut Window`",
                        );
                    };
                    cb.emit(&action, window, self.cx)
                        .map_err(|m| Flow::Err(self.diag(span, m, None)))?;
                    Ok(RtVal::Data(HotVal::Unit))
                }
                "clone" => Ok(RtVal::Callback(cb)),
                _ => self.err(span, format!("unknown method `.{method}()` on HotCallback")),
            },
            RtVal::Window => crate::rt::eval_window_method(self, method, args, span),
            RtVal::Cx => crate::rt::eval_cx_method(self, method, args, span),
            RtVal::State(state) => crate::rt::eval_state_method(self, state, method, args, span),
            RtVal::Opt(opt) => {
                crate::rt::eval_opt_method(self, opt.map(|b| *b), method, args, span)
            }
            RtVal::List(items) => {
                crate::rt::eval_list_method(self, items, method, args, turbofish, span)
            }
            RtVal::Data(val) => {
                crate::rt::eval_data_method(self, val, method, args, turbofish, span)
            }
            RtVal::Tuple(items) => match method {
                "clone" => Ok(RtVal::Tuple(items)),
                _ => self.err(span, format!("unknown method `.{method}()` on tuple")),
            },
            RtVal::Closure(_) => self.err(span, format!("unknown method `.{method}()` on closure")),
            RtVal::Moved => self.err(span, format!("cannot call `.{method}()` on moved value")),
        }
    }

    fn call_rt_closure(
        &mut self,
        closure_val: RtVal<B>,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        let RtVal::Closure(c) = closure_val else {
            return self.err(
                span,
                format!("expected closure, got {}", closure_val.kind_name()),
            );
        };
        self.invoke_closure(&c, args, span)
    }

    fn invoke_closure(
        &mut self,
        closure: &HotClosure<B>,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        let (ret, _) = self.invoke_closure_tracking_first(closure, args, span)?;
        Ok(ret)
    }

    /// Runs a closure and also returns the final value of its first parameter variable (so
    /// `state.update(cx, |n, cx| { *n += 1; })` captures in-place mutations to `n`).
    fn invoke_closure_tracking_first(
        &mut self,
        closure: &HotClosure<B>,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<(RtVal<B>, Option<RtVal<B>>), B> {
        let ClosureImpl::Tree(closure) = &closure.inner else {
            return self.err(span, "this closure was made by another engine");
        };
        if closure.params.len() != args.len() {
            return self.err(
                span,
                format!(
                    "closure expects {} argument(s), got {}",
                    closure.params.len(),
                    args.len()
                ),
            );
        }
        let first_param_name = closure.params.first().and_then(|p| match p {
            PatIr::Ident { name, .. } => Some(name.clone()),
            _ => None,
        });

        self.enter_call(span)?;
        let prev_scope = std::mem::replace(&mut self.scope, closure.scope.clone());
        let prev_file = std::mem::replace(&mut self.file, closure.file.clone());
        self.env.push_frame();
        // Inject captured variables (clone repeatable ones, move move-only ones).
        {
            let mut caps = closure.captured.borrow_mut();
            for (name, val) in caps.iter_mut() {
                if let Some(cloned) = val.try_clone() {
                    self.env.bind(name.clone(), cloned);
                } else if !matches!(val, RtVal::Moved) {
                    let moved = std::mem::replace(val, RtVal::Moved);
                    self.env.bind(name.clone(), moved);
                }
            }
        }
        for (pat, arg) in closure.params.iter().zip(args) {
            if !self.bind_pat(pat, arg) {
                self.env.pop_frame();
                self.scope = prev_scope;
                self.file = prev_file;
                self.depth -= 1;
                return self.err(span, "closure parameter pattern did not match");
            }
        }
        let result = match self.eval_expr(&closure.body) {
            Ok(v) => Ok(v),
            Err(Flow::Return(v)) => Ok(v),
            Err(other) => Err(other),
        };
        let frame = self.env.pop_frame();
        self.scope = prev_scope;
        self.file = prev_file;
        self.depth -= 1;

        let tracked = first_param_name.and_then(|name| {
            frame
                .into_iter()
                .rev()
                .find(|(k, _)| k == &name)
                .map(|(_, v)| v)
        });
        result.map(|v| (v, tracked))
    }

    fn eval_format(&mut self, fmt: &FormatIr, span: Span) -> EResult<String, B> {
        let mut pos_vals = Vec::with_capacity(fmt.args.len());
        for a in &fmt.args {
            pos_vals.push(self.eval_expr(a)?);
        }
        let mut named_vals = Vec::with_capacity(fmt.named.len());
        for (n, a) in &fmt.named {
            named_vals.push((n.as_str(), self.eval_expr(a)?));
        }

        let mut out = String::new();
        let mut next_pos = 0usize;
        for piece in &fmt.pieces {
            match piece {
                FmtPiece::Text(t) => {
                    self.check_str(out.len() as u128 + t.len() as u128, span)?;
                    out.push_str(t);
                }
                FmtPiece::Arg(arg) => {
                    let val_opt: Option<RtVal<B>> = match &arg.arg {
                        FmtRef::Next => {
                            let i = next_pos;
                            next_pos += 1;
                            pos_vals.get(i).and_then(RtVal::try_clone)
                        }
                        FmtRef::Index(i) => pos_vals.get(*i).and_then(RtVal::try_clone),
                        FmtRef::Name(name) => {
                            let found = named_vals
                                .iter()
                                .find(|(n, _)| *n == name.as_str())
                                .and_then(|(_, v)| v.try_clone())
                                .or_else(|| self.env.lookup_ref(name).and_then(RtVal::try_clone));
                            if let Some(v) = found {
                                Some(v)
                            } else if let Some(v) =
                                self.eval_scope_const(std::slice::from_ref(name), span)?
                            {
                                Some(v)
                            } else {
                                self.backend
                                    .host()
                                    .const_value(std::slice::from_ref(name))
                                    .map(RtVal::Data)
                            }
                        }
                    };
                    let val = val_opt.ok_or_else(|| {
                        Flow::Err(self.diag(
                            span,
                            format!("missing format argument {:?}", arg.arg),
                            None,
                        ))
                    })?;
                    if let Some(width) = arg.width {
                        // Padding is allocated before anything else: check the width first.
                        self.check_str(out.len() as u128 + width as u128, span)?;
                    }
                    let piece = format_rt_val(&val, arg);
                    self.check_str(out.len() as u128 + piece.len() as u128, span)?;
                    out.push_str(&piece);
                }
            }
        }
        Ok(out)
    }

    fn bind_pat(&mut self, pat: &PatIr, val: RtVal<B>) -> bool {
        match pat {
            PatIr::Wild | PatIr::Rest => true,
            PatIr::Ident { name, sub: None }
                if self
                    .scope
                    .resolve_const(std::slice::from_ref(name))
                    .is_some() =>
            {
                // An identifier pattern that names a const in scope matches that value, as in
                // Rust (`match gap { GAP => .. }`), instead of binding a new variable.
                let cv = self.const_pattern_value(std::slice::from_ref(name));
                cv.is_some_and(|cv| val.as_hot().is_some_and(|b| &cv == b))
            }
            PatIr::Ident { name, sub } => {
                if let Some(subpat) = sub {
                    let probe = match val.try_clone() {
                        Some(v) => v,
                        None => return false,
                    };
                    if !self.bind_pat(subpat, probe) {
                        return false;
                    }
                }
                self.env.bind(name.clone(), val);
                true
            }
            PatIr::Lit(lit) => val.as_hot().is_some_and(|h| *h == lit_to_val(lit)),
            PatIr::Ref(inner) => self.bind_pat(inner, val),
            PatIr::Or(cases) => {
                for case in cases {
                    let probe = match val.try_clone() {
                        Some(v) => v,
                        None => return false,
                    };
                    self.env.push_frame();
                    if self.bind_pat(case, probe) {
                        let bound = self.env.pop_frame();
                        for (k, v) in bound {
                            self.env.bind(k, v);
                        }
                        return true;
                    }
                    self.env.pop_frame();
                }
                false
            }
            PatIr::Range { lo, hi, inclusive } => {
                let Some(h) = val.as_hot() else {
                    return false;
                };
                let lo_ok = lo.as_ref().is_none_or(|l| h >= &lit_to_val(l));
                let hi_ok = hi.as_ref().is_none_or(|u| {
                    let uv = lit_to_val(u);
                    if *inclusive {
                        h <= &uv
                    } else {
                        h < &uv
                    }
                });
                lo_ok && hi_ok
            }
            PatIr::Tuple(pats) => {
                let Some(items) = into_rt_tuple(val) else {
                    return false;
                };
                self.bind_seq(pats, items)
            }
            PatIr::Slice(pats) => {
                let Some(items) = into_rt_vec(val) else {
                    return false;
                };
                self.bind_seq(pats, items)
            }
            PatIr::Path(segs) => {
                let last = segs.last().map(String::as_str).unwrap_or("");
                let is_option_none = last == "None"
                    && (segs.len() == 1 || segs[segs.len() - 2].as_str() == "Option");
                if is_option_none {
                    return matches!(val, RtVal::Opt(None) | RtVal::Data(HotVal::Opt(None)));
                }
                if let Some(HotVal::Enum {
                    ty,
                    variant,
                    fields: EnumFields::Unit,
                }) = val.as_hot()
                {
                    let ty_ok =
                        segs.len() < 2 || ty.is_empty() || &**ty == segs[segs.len() - 2].as_str();
                    return ty_ok && &**variant == last;
                }
                if let Some(cv) = self.const_pattern_value(segs) {
                    return val.as_hot().is_some_and(|b| &cv == b);
                }
                if let Some(cv) = self.backend.host().const_value(segs) {
                    return val.as_hot().is_some_and(|b| &cv == b);
                }
                if let Some(pv) = self.backend.path_value(segs) {
                    return match (pv.as_hot(), val.as_hot()) {
                        (Some(a), Some(b)) => a == b,
                        _ => false,
                    };
                }
                false
            }
            PatIr::TupleStruct { path, elems } => {
                let last = path.last().map(String::as_str).unwrap_or("");
                if last == "Some" {
                    return match into_rt_opt(val) {
                        Some(Some(inner)) if elems.len() == 1 => self.bind_pat(&elems[0], inner),
                        _ => false,
                    };
                }
                if let RtVal::Data(HotVal::Enum {
                    ty,
                    variant,
                    fields: EnumFields::Tuple(items),
                }) = val
                {
                    let ty_ok =
                        path.len() < 2 || ty.is_empty() || &*ty == path[path.len() - 2].as_str();
                    if ty_ok && &*variant == last {
                        let rt_items = items.into_iter().map(RtVal::Data).collect();
                        return self.bind_seq(elems, rt_items);
                    }
                }
                false
            }
            PatIr::Struct { path, fields } => {
                let last = path.last().map(String::as_str).unwrap_or("");
                match val {
                    RtVal::Data(HotVal::Struct(st)) => {
                        if !st.name.is_empty() && &*st.name != last {
                            return false;
                        }
                        for (fname, fpat) in fields {
                            let Some((_, fv)) =
                                st.fields.iter().find(|(k, _)| &**k == fname.as_str())
                            else {
                                return false;
                            };
                            if !self.bind_pat(fpat, RtVal::Data(fv.clone())) {
                                return false;
                            }
                        }
                        true
                    }
                    RtVal::Data(HotVal::Enum {
                        ty,
                        variant,
                        fields: EnumFields::Named(sf),
                    }) => {
                        let ty_ok = path.len() < 2
                            || ty.is_empty()
                            || &*ty == path[path.len() - 2].as_str();
                        if !ty_ok || &*variant != last {
                            return false;
                        }
                        for (fname, fpat) in fields {
                            let Some((_, fv)) = sf.iter().find(|(k, _)| &**k == fname.as_str())
                            else {
                                return false;
                            };
                            if !self.bind_pat(fpat, RtVal::Data(fv.clone())) {
                                return false;
                            }
                        }
                        true
                    }
                    _ => false,
                }
            }
        }
    }

    /// The value of the const `segs` names in the running file's scope, for matching a pattern
    /// against it.
    fn const_pattern_value(&mut self, segs: &[String]) -> Option<HotVal> {
        let span = Span::default();
        self.eval_scope_const(segs, span)
            .ok()
            .flatten()
            .and_then(|v| v.into_hot().ok())
    }

    fn bind_seq(&mut self, pats: &[PatIr], items: Vec<RtVal<B>>) -> bool {
        let rest_pos = pats.iter().position(|p| matches!(p, PatIr::Rest));
        match rest_pos {
            None => {
                if pats.len() != items.len() {
                    return false;
                }
                for (p, it) in pats.iter().zip(items) {
                    if !self.bind_pat(p, it) {
                        return false;
                    }
                }
                true
            }
            Some(pos) => {
                let prefix = &pats[..pos];
                let suffix = &pats[pos + 1..];
                if items.len() < prefix.len() + suffix.len() {
                    return false;
                }
                let mut iter = items.into_iter();
                for p in prefix {
                    if !self.bind_pat(p, iter.next().unwrap()) {
                        return false;
                    }
                }
                let skip = iter.len() - suffix.len();
                for _ in 0..skip {
                    iter.next();
                }
                for p in suffix {
                    if !self.bind_pat(p, iter.next().unwrap()) {
                        return false;
                    }
                }
                true
            }
        }
    }

    fn run_fn_body(
        &mut self,
        ir: &HotFnIr,
        args: Vec<RtVal<B>>,
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        self.bind_fn_params(&ir.params, args, span)
            .map_err(Flow::Err)?;
        match self.eval_block(&ir.body) {
            Err(Flow::Return(v)) => Ok(v),
            other => other,
        }
    }

    /// Calls a `#[hot_ui]` function or helper of `scope` (its own file's version), with fresh
    /// locals. A `&mut` parameter given a variable (`bump(&mut total)`) writes its final value
    /// back to that variable.
    fn invoke_sibling(
        &mut self,
        scope: &Arc<FileScope>,
        ir: &HotFnIr,
        args: Vec<RtVal<B>>,
        arg_exprs: &[ExprIr],
        span: Span,
    ) -> EResult<RtVal<B>, B> {
        self.enter_call(span)?;
        let prev_env = std::mem::replace(&mut self.env, Env::new());
        let prev_file = std::mem::replace(&mut self.file, Arc::from(ir.file.as_path()));
        let prev_scope = std::mem::replace(&mut self.scope, scope.clone());
        let res = self.run_fn_body(ir, args, span);
        let mut write_back = Vec::new();
        if res.is_ok() {
            for (param, arg) in ir.params.iter().zip(arg_exprs) {
                if !param.by_mut_ref {
                    continue;
                }
                if let (Some(var), Some(slot)) =
                    (mut_ref_target(arg), self.env.lookup_mut(&param.name))
                {
                    write_back.push((var, std::mem::replace(slot, RtVal::Moved)));
                }
            }
        }
        self.env = prev_env;
        self.file = prev_file;
        self.scope = prev_scope;
        self.depth -= 1;
        for (var, val) in write_back {
            if let Some(slot) = self.env.lookup_mut(var) {
                *slot = val;
            }
        }
        res
    }

    fn fn_hint(&self, typo: &str) -> Option<String> {
        let backend_fns = self.backend.known_fns();
        let host_fns = self.backend.host().function_names();
        let candidates = backend_fns
            .iter()
            .copied()
            .chain(host_fns.iter().map(String::as_str));
        closest_match(typo, candidates).map(|s| format!("Did you mean `{s}(...)`?"))
    }
}

/// The variable a `&mut` argument refers to: `&mut total`, or `total` when `total` is itself a
/// `&mut` parameter being passed on.
fn mut_ref_target(arg: &ExprIr) -> Option<&str> {
    match &arg.kind {
        ExprKind::Ref(inner) => unwrap_deref_var(inner),
        _ => unwrap_deref_var(arg),
    }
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

fn lit_to_val(lit: &LitIr) -> HotVal {
    match lit {
        LitIr::Int(i) => HotVal::Int(*i),
        LitIr::Float(f) => HotVal::Float(*f),
        LitIr::Str(s) => HotVal::str(s),
        LitIr::Bool(b) => HotVal::Bool(*b),
        LitIr::Char(c) => HotVal::Char(*c),
    }
}

fn pat_matches_ref<B: UiBackend>(pat: &PatIr, val: &RtVal<B>) -> bool {
    match pat {
        PatIr::Wild | PatIr::Rest => true,
        PatIr::Ident { sub: None, .. } => true,
        PatIr::TupleStruct { path, .. } if path.last().map(String::as_str) == Some("Some") => {
            matches!(val, RtVal::Opt(Some(_)) | RtVal::Data(HotVal::Opt(Some(_))))
        }
        PatIr::Path(segs)
            if segs.last().map(String::as_str) == Some("None")
                && (segs.len() == 1 || segs[segs.len() - 2].as_str() == "Option") =>
        {
            matches!(val, RtVal::Opt(None) | RtVal::Data(HotVal::Opt(None)))
        }
        _ => false,
    }
}
