//! Blocks and statements.

use super::FnCx;
use carrot_diag::Code;
use carrot_syntax::ast;
use carrot_tir::{self as tir, Ty};

impl FnCx<'_> {
    pub(super) fn block(&mut self, b: &ast::Block, expect: Option<&Ty>) -> (tir::Block, Ty) {
        self.scopes.push(Default::default());
        let mut stmts = Vec::new();
        let mut tail = None;
        let mut diverges = false;
        for (i, s) in b.stmts.iter().enumerate() {
            let last = i + 1 == b.stmts.len();
            match s {
                ast::Stmt::Let { pattern, ty, init, else_block, .. } => {
                    let (declared, infer_vars) = match ty.as_ref() {
                        Some(t) if matches!(t.kind, ast::TypeKind::Infer) => (None, Vec::new()),
                        Some(t) => {
                            let (resolved, vars) = self.resolve_with_infer(t);
                            (Some(resolved), vars)
                        }
                        None => (None, Vec::new()),
                    };
                    let checked = match &declared {
                        Some(ty) => self.expr(init, Some(ty)),
                        None => self.handled_operand(init),
                    };
                    if ty.is_none() {
                        self.deprecated_copy_of_param(&checked, init);
                    }
                    let init = checked;
                    let declared = match declared {
                        Some(d) if !infer_vars.is_empty() => {
                            let mut infer_bindings = Vec::new();
                            if init.ty != Ty::Error {
                                self.globals.unify(&d, &init.ty, &mut infer_bindings);
                            }
                            let resolved = self.globals.subst_ty(&d, &infer_bindings);
                            if init.ty != Ty::Error && super::ty_has_infer(self.globals, &resolved) {
                                for (name, span) in &infer_vars {
                                    if !infer_bindings.iter().any(|(n, _)| n == name) {
                                        self.diags.error(
                                            Code::TYPE_MISMATCH,
                                            *span,
                                            "cannot infer type for `_`; add a concrete type",
                                        );
                                    }
                                }
                                Some(Ty::Error)
                            } else if init.ty == Ty::Error {
                                Some(Ty::Error)
                            } else {
                                Some(resolved)
                            }
                        }
                        other => other,
                    };
                    let init = match &declared {
                        Some(d) => {
                            let init = self.coerce_arg(init, d);
                            // `let q: &mut T = p` reborrows a `&mut` place instead of moving it (BP10).
                            let init = self.reborrow_mut(init, d);
                            let origin_msg = format!("expected `{d}` due to this type annotation");
                            let origin = ty.as_ref().map(|t| (t.span, origin_msg.as_str()));
                            self.expect_ty_from(init, d, origin)
                        }
                        None => init,
                    };
                    diverges |= init.ty == Ty::Never;
                    let local_ty = declared.unwrap_or_else(|| init.ty.clone());
                    // The `else` block runs when the pattern fails, so the pattern's bindings are not in scope there.
                    let else_checked = else_block.as_ref().map(|b| {
                        let (checked, ty) = self.block(b, None);
                        if !matches!(ty, Ty::Never | Ty::Error) {
                            self.diags.error(
                                Code::TYPE_MISMATCH,
                                b.span,
                                "the `else` block of `let ... else` must not finish normally; \
                                 end it with `return`, `break`, `continue`, or `panic`",
                            );
                        }
                        checked
                    });
                    let pat = self.pattern(pattern, &local_ty, true);
                    let refutable = !self.exhaustive(&local_ty, &[&pat]);
                    if refutable && else_checked.is_none() {
                        self.report_non_exhaustive(
                            &local_ty,
                            &[&pat],
                            pattern.span,
                            format!("this pattern does not match every value of `{local_ty}`; add an `else` block"),
                            0,
                            false,
                        );
                    } else if !refutable && else_checked.is_some() {
                        self.diags.error(
                            Code::TYPE_MISMATCH,
                            pattern.span,
                            "this pattern always matches, so `let` takes no `else` block",
                        );
                    }
                    stmts.push(tir::Stmt::Let(pat, init, else_checked));
                }
                ast::Stmt::Expr(e) => {
                    let e = self.expr(e, if last { expect } else { None });
                    diverges |= e.ty == Ty::Never;
                    if last {
                        tail = Some(Box::new(e));
                    } else {
                        stmts.push(tir::Stmt::Expr(e));
                    }
                }
            }
        }
        self.scopes.pop();
        let ty = match &tail {
            Some(e) if !(diverges && e.ty == Ty::Unit) => e.ty.clone(),
            _ if diverges => Ty::Never,
            _ => Ty::Unit,
        };
        let close = carrot_diag::Span::new(b.span.file, b.span.hi.saturating_sub(1), b.span.hi);
        (tir::Block { stmts, tail, close }, ty)
    }

    /// Checks a block whose value is discarded (an `if` / `if let` without `else`, or a loop body). Its tail
    /// expression becomes a trailing `Stmt::Expr` so the checker, interpreter, and code generator all drop the
    /// discarded value at the end of that statement (DR5, issue #1175).
    pub(super) fn discard_block(&mut self, b: &ast::Block) -> tir::Block {
        let (mut block, _) = self.block(b, None);
        if let Some(tail) = block.tail.take() {
            block.stmts.push(tir::Stmt::Expr(*tail));
        }
        block
    }

    /// Reports `E0306` when a `Result<(), AssertError>` from a test-mode assertion (or a call returning
    /// `Result<(), AssertError>`) is discarded without `?`, `match`, `.unwrap()`, or an explicit `let _ = ...`
    /// (`spec/errors.md`, ERR9).
    pub(super) fn check_discarded_assert_results(&mut self, block: &tir::Block) {
        self.check_block_discarded(block, false);
    }

    fn check_block_discarded(&mut self, block: &tir::Block, tail_discarded: bool) {
        for stmt in &block.stmts {
            match stmt {
                tir::Stmt::Let(_, init, else_block) => {
                    // Any `let` binding (including `let _ = ...`) explicitly consumes `init`; only nested control
                    // flow inside `init` can discard a result.
                    self.check_expr_discarded(init, false);
                    if let Some(b) = else_block {
                        self.check_block_discarded(b, false);
                    }
                }
                tir::Stmt::Expr(e) => {
                    self.check_expr_discarded(e, true);
                }
            }
        }
        if let Some(tail) = &block.tail {
            self.check_expr_discarded(tail, tail_discarded);
        }
    }

    fn check_expr_discarded(&mut self, expr: &tir::Expr, discarded: bool) {
        use tir::ExprKind as K;
        match &expr.kind {
            K::Block(b) => self.check_block_discarded(b, discarded),
            K::If(cond, then_block, else_expr) => {
                self.check_expr_discarded(cond, false);
                match else_expr {
                    Some(e) => {
                        self.check_block_discarded(then_block, discarded);
                        self.check_expr_discarded(e, discarded);
                    }
                    None => self.check_block_discarded(then_block, true),
                }
            }
            K::While(cond, body) => {
                self.check_expr_discarded(cond, false);
                self.check_block_discarded(body, true);
            }
            K::Loop(body) => self.check_block_discarded(body, true),
            K::ForRange { lo, hi, body, .. } => {
                self.check_expr_discarded(lo, false);
                self.check_expr_discarded(hi, false);
                self.check_block_discarded(body, true);
            }
            K::ForRangeValue { range, body, .. } => {
                self.check_expr_discarded(range, false);
                self.check_block_discarded(body, true);
            }
            K::ForArray { array, body, .. }
            | K::ForSlice { slice: array, body, .. }
            | K::ForMap { map: array, body, .. } => {
                self.check_expr_discarded(array, false);
                self.check_block_discarded(body, true);
            }
            K::Match(scrutinee, arms) => {
                self.check_expr_discarded(scrutinee, false);
                // `if let pat = scrutinee { ... }` without `else` lowers to a 2-arm `Match` of type `()` whose
                // second arm is `Unit`: the `then` arm's value is always discarded.
                let if_let_no_else = expr.ty == Ty::Unit && arms.len() == 2 && matches!(arms[1].body.kind, K::Unit);
                for (i, arm) in arms.iter().enumerate() {
                    if let Some(guard) = &arm.guard {
                        self.check_expr_discarded(guard, false);
                    }
                    let arm_discarded = discarded || (if_let_no_else && i == 0);
                    self.check_expr_discarded(&arm.body, arm_discarded);
                }
            }
            K::Labeled(_, inner) => self.check_expr_discarded(inner, discarded),
            K::Call(_, args, _) | K::ExternCall(_, args) | K::Builtin(_, args) | K::Method(_, args) => {
                for a in args {
                    self.check_expr_discarded(a, false);
                }
                if discarded && self.is_assert_result_ty(&expr.ty) {
                    self.report_discarded_assert_result(expr.span);
                }
            }
            K::ClosureCall { callee, args, .. } => {
                self.check_expr_discarded(callee, false);
                for a in args {
                    self.check_expr_discarded(a, false);
                }
                if discarded && self.is_assert_result_ty(&expr.ty) {
                    self.report_discarded_assert_result(expr.span);
                }
            }
            K::AnyCall { recv, args, .. } => {
                self.check_expr_discarded(recv, false);
                for a in args {
                    self.check_expr_discarded(a, false);
                }
                if discarded && self.is_assert_result_ty(&expr.ty) {
                    self.report_discarded_assert_result(expr.span);
                }
            }
            K::BoxAny { value, .. }
            | K::AnyIs { value, .. }
            | K::AnyDowncast { value, .. }
            | K::AnyUpcast { value, .. }
            | K::StringAsStr(value)
            | K::Unary(_, value)
            | K::Cast(value)
            | K::Deref(value)
            | K::PtrDeref(value)
            | K::DerefRef(value)
            | K::Field(value, _)
            | K::ConstCond(value)
            | K::ConstAssert { cond: value, .. } => self.check_expr_discarded(value, false),
            K::Ref { place, .. } | K::AnyView { place, .. } => self.check_expr_discarded(place, false),
            K::Break { value: Some(v), .. } | K::Return(Some(v)) => self.check_expr_discarded(v, false),
            K::Assign(a, b)
            | K::CompoundAssign(_, a, b)
            | K::OpAssign(_, a, b)
            | K::Binary(_, a, b)
            | K::Index(a, b) => {
                self.check_expr_discarded(a, false);
                self.check_expr_discarded(b, false);
            }
            K::Range { lo, hi, .. } => {
                self.check_expr_discarded(lo, false);
                self.check_expr_discarded(hi, false);
            }
            K::Slice { base, lo, hi, .. } => {
                self.check_expr_discarded(base, false);
                self.check_expr_discarded(lo, false);
                self.check_expr_discarded(hi, false);
            }
            K::Array(es) | K::Tuple(es) => {
                for e in es {
                    self.check_expr_discarded(e, false);
                }
            }
            K::ArrayRepeat(e, _) => self.check_expr_discarded(e, false),
            K::Struct(fields) | K::Variant(_, fields) => {
                for (_, e) in fields {
                    self.check_expr_discarded(e, false);
                }
            }
            K::Unit
            | K::Bool(_)
            | K::Int(_)
            | K::Float(_)
            | K::Char(_)
            | K::Str(_)
            | K::Bytes(_)
            | K::Local(_)
            | K::Const(_)
            | K::Static(_)
            | K::Closure { .. }
            | K::Break { value: None, .. }
            | K::Continue(_)
            | K::Return(None)
            | K::CFunction { .. }
            | K::LayoutOf { .. } => {}
        }
    }

    fn report_discarded_assert_result(&mut self, span: carrot_diag::Span) {
        let can_try = self.can_propagate_assert_error();
        let d = self.diags.error(
            Code::DISCARDED_ASSERT_RESULT,
            span,
            "the `Result<(), AssertError>` returned by this assertion is discarded, so a failure will be ignored",
        );
        d.label(span, "discarded `Result<(), AssertError>`");
        if can_try {
            let at = carrot_diag::Span::new(span.file, span.hi, span.hi);
            d.suggest_safe(at, "propagate the assertion failure with `?`", "?");
            d.help("add `?` to fail the test when the assertion fails, or bind `let _ = ...` to ignore it explicitly");
        } else {
            d.help("handle the `Result` with `.unwrap()` or `match`, or bind `let _ = ...` to ignore it explicitly");
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Edition, EntryMode, Module, Package, check};
    use carrot_diag::{Diagnostics, SourceMap};
    use carrot_tir::{ExprKind, Stmt};

    #[test]
    fn discarded_control_flow_bodies_lower_tail_as_stmt() {
        let src = r#"
fn make(): i32 { 1 }
fn main() {
    if true { make() }
    while false { make() }
    loop { break; make() }
    for i in 0..1 { make() }
}
"#;
        let mut sources = SourceMap::default();
        let file = sources.add("main.ct".to_string(), src.to_string());
        let mut diags = Diagnostics::default();
        let ast = carrot_syntax::parse(file, src, &mut diags);
        assert!(!diags.has_errors(), "unexpected parse errors");
        let pkg = Package {
            name: "app".to_string(),
            is_root: true,
            edition: Edition::E2024,
            deps: Vec::new(),
            root_module: Some(0),
            official: Vec::new(),
            library: crate::library::Library::No,
            content: None,
            link_libs: Vec::new(),
            modules: vec![Module { file, path: vec!["main".to_string()], ast: &ast }],
        };
        let program = check(&[pkg], 0, 0, EntryMode::Build, false, &sources, &mut diags);
        assert!(!diags.has_errors(), "unexpected sema errors");
        let main = &program.functions[program.main.expect("main function").0];
        let mut checked = 0;
        let check_expr = |e: &carrot_tir::Expr| -> bool {
            match &e.kind {
                ExprKind::If(_, then_block, None) => {
                    assert!(then_block.tail.is_none(), "`if` without `else` must have no tail");
                    assert!(matches!(then_block.stmts.last(), Some(Stmt::Expr(_))));
                    true
                }
                ExprKind::While(_, body) | ExprKind::Loop(body) | ExprKind::ForRange { body, .. } => {
                    assert!(body.tail.is_none(), "loop body must have no tail");
                    assert!(matches!(body.stmts.last(), Some(Stmt::Expr(_))));
                    true
                }
                _ => false,
            }
        };
        for stmt in &main.body.stmts {
            if let Stmt::Expr(e) = stmt
                && check_expr(e)
            {
                checked += 1;
            }
        }
        if let Some(tail) = &main.body.tail
            && check_expr(tail)
        {
            checked += 1;
        }
        assert_eq!(checked, 4, "expected all four discarded control-flow bodies to be checked");
    }
}
