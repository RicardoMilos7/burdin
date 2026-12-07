//! Call sites of edition 2027 (`spec/reference-parameters.md`, BP3 and BP14): an argument is written as its
//! parameter takes it. `f(x)` moves or copies, `f(&x)` borrows shared, and `f(&mut x)` borrows exclusively; the `mut`
//! marker is gone. The signature keeps the internal convention of every edition (BP14), so an argument is checked
//! as the place or the reference its parameter takes, and handed on in that internal form: the place itself for a
//! borrowed parameter (the callee receives its address), and the value for an owned one.

use super::{FnCx, error_expr, mk};
use burdin_diag::{Applicability, Code, Span};
use burdin_syntax::ast;
use burdin_tir::place::is_place_expr;
use burdin_tir::{self as tir, ParamSig, Ty};

/// Whether `&` can be written directly before this expression without changing how it parses.
pub(super) fn prefix_safe(e: &ast::Expr) -> bool {
    use ast::ExprKind as K;
    matches!(
        e.kind,
        K::Name { .. }
            | K::SelfValue
            | K::Field(..)
            | K::TupleField(..)
            | K::Index(..)
            | K::Call(..)
            | K::Str(_)
            | K::StructLit(..)
            | K::Array(_)
            | K::Tuple(_)
    )
}

/// `&inner` or `&mut inner`: whether it is mutable, the operand, and the span of the operator and the whitespace
/// after it.
fn peel(e: &ast::Expr) -> Option<(bool, &ast::Expr, Span)> {
    match &e.kind {
        ast::ExprKind::Unary(op @ (ast::UnOp::Ref | ast::UnOp::RefMut), inner) => {
            Some((*op == ast::UnOp::RefMut, inner, Span::new(e.span.file, e.span.lo, inner.span.lo)))
        }
        _ => None,
    }
}

impl FnCx<'_> {
    /// Whether this package is at edition 2027, where a borrow is written at the call (BP3).
    pub(super) fn explicit_borrows(&self) -> bool {
        self.globals.edition_of(self.module) >= crate::Edition::E2027
    }

    /// Checks one written argument against its parameter. Before edition 2027, and for an argument the compiler
    /// wrote itself, the argument is checked as an expression and the markers are checked by the caller; from
    /// edition 2027 on it is checked as its parameter takes it (BP3).
    pub(super) fn call_arg(&mut self, name: &str, p: &ParamSig, a: &ast::Arg, hint: Option<&Ty>) -> tir::Expr {
        if !self.explicit_borrows() || a.synthetic {
            return self.expr_arg(&a.expr, hint, p.mut_param);
        }
        let form = p.call_form;
        let expr = &a.expr;
        let file = expr.span.file;
        // `mut x`: the marker of editions before 2027. `&mut x` takes its place.
        let mut peeled = peel(expr);
        if a.mut_marker {
            let marker = a
                .mut_span
                .map_or(Span::new(file, expr.span.lo, expr.span.lo), |m| Span::new(m.file, m.lo, expr.span.lo));
            let d = self.diags.error(
                Code::SYNTAX,
                a.mut_span.unwrap_or(expr.span),
                "edition 2027 removed the `mut` argument marker: borrow exclusively with `&mut x` (`spec/reference-parameters.md`, BP3)",
            );
            d.label(a.mut_span.unwrap_or(expr.span), "the `mut` marker is not accepted here");
            if form == tir::ArgForm::RefMut {
                d.suggest_safe(marker, "borrow the argument exclusively with `&mut`", "&mut ");
                peeled = Some((true, expr, marker));
            } else {
                d.suggest_safe(marker, "delete the `mut` marker", "");
            }
        }
        match form {
            tir::ArgForm::Value => self.value_arg(p, a, peeled, hint),
            tir::ArgForm::Ref => self.ref_arg(name, p, a, peeled, hint),
            tir::ArgForm::RefMut => self.ref_mut_arg(name, a, peeled, hint),
        }
    }

    /// A plain argument. An `&x` where the parameter takes a value is E0003 (it removes the `&`), unless the
    /// parameter's type is itself a reference or may stand for one.
    fn value_arg(
        &mut self,
        p: &ParamSig,
        a: &ast::Arg,
        peeled: Option<(bool, &ast::Expr, Span)>,
        hint: Option<&Ty>,
    ) -> tir::Expr {
        let Some((_, inner, op)) = peeled.filter(|_| !a.mut_marker) else {
            return self.expr_arg(&a.expr, hint, false);
        };
        if matches!(
            p.ty,
            Ty::Ref { .. } | Ty::Param(_) | Ty::Projection { .. } | Ty::Error | Ty::Any(_) | Ty::Fn { .. }
        ) {
            return self.expr_arg(&a.expr, hint, false);
        }
        let d = self.diags.error(
            Code::TYPE_MISMATCH,
            a.expr.span,
            format!("this parameter takes `{}` by value, so the argument is written without `&`", p.ty),
        );
        d.label(a.expr.span, "a borrow where a value is expected");
        d.suggest_safe(op, "pass the value itself", "");
        // The value is not passed on: moving it here would report a second error for the same mistake.
        self.expr_arg(inner, hint, false);
        error_expr(a.expr.span)
    }

    /// The argument of a parameter that borrows shared: `&place`, or a `&T` value, which is reborrowed.
    fn ref_arg(
        &mut self,
        name: &str,
        p: &ParamSig,
        a: &ast::Arg,
        peeled: Option<(bool, &ast::Expr, Span)>,
        hint: Option<&Ty>,
    ) -> tir::Expr {
        let expr = &a.expr;
        if let Some((mutable, inner, op)) = peeled.filter(|_| !a.mut_marker) {
            if mutable {
                let d = self.diags.error(
                    Code::TYPE_MISMATCH,
                    expr.span,
                    format!("this parameter of `{name}` borrows shared (`&{}`); write `&`, not `&mut`", p.ty),
                );
                d.label(expr.span, "an exclusive borrow where a shared one is expected");
                d.suggest_safe(op, "borrow the argument shared", "&");
            }
            return self.expr_arg(inner, hint, false);
        }
        let e = self.expr(expr, None);
        match &e.ty {
            Ty::Ref { mutable, inner } => {
                let inner = (**inner).clone();
                if *mutable {
                    self.diags
                        .error(
                            Code::TYPE_MISMATCH,
                            expr.span,
                            format!("expected `&{}`, found `&mut {inner}`; there is no implicit conversion", p.ty),
                        )
                        .label(expr.span, "a `&mut` reference where a `&` is expected");
                }
                let span = e.span;
                mk(tir::ExprKind::DerefRef(Box::new(e)), inner, span)
            }
            Ty::Error | Ty::Never => e,
            found => {
                let d = self.diags.error(
                    Code::TYPE_MISMATCH,
                    expr.span,
                    format!("this parameter of `{name}` borrows its argument: expected `&{}`, found `{found}`", p.ty),
                );
                d.label(expr.span, "write `&` to borrow it");
                if prefix_safe(expr) {
                    d.suggest_safe(Span::new(expr.span.file, expr.span.lo, expr.span.lo), "borrow the argument", "&");
                }
                e
            }
        }
    }

    /// The argument of a parameter that borrows exclusively: `&mut place`, or a `&mut T` value, which is reborrowed.
    /// The place must be mutable (MU3); the caller checks that once the argument is in its internal form.
    fn ref_mut_arg(
        &mut self,
        name: &str,
        a: &ast::Arg,
        peeled: Option<(bool, &ast::Expr, Span)>,
        hint: Option<&Ty>,
    ) -> tir::Expr {
        let expr = &a.expr;
        if let Some((mutable, inner, op)) = peeled {
            if !mutable {
                let d = self.diags.error(
                    Code::TYPE_MISMATCH,
                    expr.span,
                    format!("this parameter of `{name}` borrows exclusively (`&mut`); write `&mut`, not `&`"),
                );
                d.label(expr.span, "a shared borrow where an exclusive one is expected");
                d.suggest_safe(op, "borrow the argument exclusively", "&mut ");
            }
            return self.expr_arg(inner, hint, true);
        }
        let e = self.expr_arg(expr, None, true);
        match &e.ty {
            Ty::Ref { mutable: true, inner } => {
                let inner = (**inner).clone();
                let span = e.span;
                mk(tir::ExprKind::DerefRef(Box::new(e)), inner, span)
            }
            Ty::Ref { mutable: false, inner } => {
                self.diags
                    .error(
                        Code::TYPE_MISMATCH,
                        expr.span,
                        format!("expected `&mut {inner}`, found `&{inner}`; there is no implicit conversion"),
                    )
                    .label(expr.span, "a `&` reference where a `&mut` is expected");
                error_expr(expr.span)
            }
            Ty::Error | Ty::Never => e,
            found => {
                let d = self.diags.error(
                    Code::TYPE_MISMATCH,
                    expr.span,
                    format!("this parameter of `{name}` borrows its argument exclusively: expected `&mut {found}`, found `{found}`"),
                );
                d.label(expr.span, "write `&mut` to borrow it");
                if prefix_safe(expr) {
                    d.suggest_with(
                        Span::new(expr.span.file, expr.span.lo, expr.span.lo),
                        "borrow the argument exclusively",
                        "&mut ",
                        Applicability::MachineApplicable,
                    );
                }
                if is_place_expr(&e) { e } else { error_expr(expr.span) }
            }
        }
    }

    /// Edition 2026 deprecates the call-site forms edition 2027 changes (`spec/reference-parameters.md`, BP12 and BP13):
    /// the `mut` marker becomes `&mut`, and an argument for a parameter that edition 2027 borrows gains `&`. The fix
    /// takes the callee's signature as it is today, so the call and the migrated signature agree. An argument that is
    /// itself a parameter of this function becomes a reference with its own migration, so it needs no `&`.
    pub(super) fn deprecated_call_arg(&mut self, p: &ParamSig, a: &ast::Arg, arg: &tir::Expr) {
        if self.globals.edition_of(self.module) != crate::Edition::E2026 || a.synthetic || arg.ty == Ty::Error {
            return;
        }
        let expr = &a.expr;
        let file = expr.span.file;
        // What the argument is, when it is one of this function's own parameters: a read-only one will be `&T`, a
        // `mut` one `&mut T`.
        let own_param = match &arg.kind {
            tir::ExprKind::Local(id) if self.param_locals.contains(id) => {
                let local = &self.locals[id.0];
                Some((local.by_ref && local.mutable, local.by_ref && !local.mutable))
            }
            _ => None,
        };
        let (own_mut, own_read) = own_param.unwrap_or((false, false));
        let note = "`burdin fix --migrate` applies the fix and moves the package to the next edition";
        if a.mut_marker && p.mut_param {
            let marker = a.mut_span.map(|m| Span::new(m.file, m.lo, expr.span.lo));
            let Some(marker) = marker else { return };
            // A `mut` parameter passed on is already a `&mut T` after its own migration: it is reborrowed as it is.
            let (text, fix) =
                if own_mut { ("", "pass the `&mut` reference on") } else { ("&mut ", "borrow with `&mut`") };
            self.diags
                .warning(
                    Code::DEPRECATED,
                    marker,
                    "the `mut` argument marker is deprecated and edition 2027 removes it: write `&mut x`",
                )
                .label(marker, "the `mut` marker")
                .suggest_safe(marker, fix, text)
                .note_without_span(note);
            return;
        }
        if p.call_form == tir::ArgForm::Ref && !a.mut_marker && prefix_safe(expr) && !own_read {
            // A `mut` parameter handed to a shared one is reborrowed shared: `&*x`.
            let text = if own_mut { "&*" } else { "&" };
            self.diags
                .warning(
                    Code::DEPRECATED,
                    expr.span,
                    "edition 2027 borrows this argument at the call: write `&` before it",
                )
                .label(expr.span, "borrowed by the parameter")
                .suggest_safe(Span::new(file, expr.span.lo, expr.span.lo), "borrow the argument", text)
                .note_without_span(note);
        }
    }
}
