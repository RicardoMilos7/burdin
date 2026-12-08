//! Call sites of edition 2027 (`spec/reference-parameters.md`, BP3 and BP14): an argument is written as its
//! parameter takes it. `f(x)` moves or copies, `f(&x)` borrows shared, and `f(&mut x)` borrows exclusively; the `mut`
//! marker is gone. The signature keeps the internal convention of every edition (BP14), so an argument is checked
//! as the place or the reference its parameter takes, and handed on in that internal form: the place itself for a
//! borrowed parameter (the callee receives its address), and the value for an owned one.

use super::{FnCx, error_expr, is_plain_name, mk};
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
            | K::Int(_)
            | K::Float(_)
            | K::Char(_)
            | K::Bool(_)
            | K::Unit
            | K::Interp(_)
            | K::Unary(..)
            | K::Try(_)
            | K::TypeArgs(..)
            | K::DynField(..)
            | K::StructLit(..)
            | K::Array(_)
            | K::ArrayRepeat(..)
            | K::Tuple(_)
    )
}

/// The edits that write `&` before an argument: the `&` alone where it applies to all of the argument, and
/// `&(...)` around any other expression (`a + b`, `x as T`).
fn borrow_edits(expr: &ast::Expr) -> Vec<burdin_diag::Edit> {
    let file = expr.span.file;
    let edit = |at: u32, text: &str| burdin_diag::Edit { span: Span::new(file, at, at), replacement: text.to_string() };
    if prefix_safe(expr) {
        vec![edit(expr.span.lo, "&")]
    } else {
        vec![edit(expr.span.lo, "&("), edit(expr.span.hi, ")")]
    }
}

/// `&inner` or `&mut inner`: whether it is mutable, the operand, and the span of the operator and the whitespace
/// after it.
/// The expected type of a borrowed argument's place, without an `any I`: an expected `any I` boxes the value as it
/// is checked, and a borrow of a place is a view of it instead (`FnCx::any_view_arg`).
fn any_free(hint: Option<&Ty>) -> Option<&Ty> {
    hint.filter(|t| !matches!(t, Ty::Any(_)))
}

fn peel(e: &ast::Expr) -> Option<(bool, &ast::Expr, Span)> {
    match &e.kind {
        ast::ExprKind::Unary(op @ (ast::UnOp::Ref | ast::UnOp::RefMut), inner) => {
            Some((*op == ast::UnOp::RefMut, inner, Span::new(e.span.file, e.span.lo, inner.span.lo)))
        }
        _ => None,
    }
}

impl FnCx<'_> {
    /// The edition the function being checked follows: its package's, except that a generated function is written in
    /// the forms before edition 2027 (BP12).
    pub(super) fn edition(&self) -> crate::Edition {
        let edition = self.globals.edition_of(self.module);
        if self.generated { edition.min(crate::Edition::E2026) } else { edition }
    }

    /// Whether a use of a form edition 2027 changes is reported here (BP12): the package is at edition 2026, the code
    /// is the program's own, and this is the function as written, not one instance of it, whose parameters are known
    /// types and whose report would be the template's again.
    pub(super) fn deprecates(&self) -> bool {
        self.globals.edition_of(self.module) == crate::Edition::E2026
            && !self.generated
            && (self.symbolic || self.subst.is_empty())
    }

    /// How edition 2027 writes a parameter of this function that is written in the pre-2027 forms: `Ref` when it
    /// becomes `&T`, `RefMut` when it becomes `&mut T`, and `None` for any other local, and for a parameter that
    /// stays a value (BP13).
    pub(super) fn migrating_param(&self, local: tir::LocalId) -> Option<tir::ArgForm> {
        self.legacy_forms
            .iter()
            .find(|(id, _)| *id == local)
            .map(|(_, form)| *form)
            .filter(|form| *form != tir::ArgForm::Value)
    }

    /// Edition 2026 deprecates `&x` and `&mut x` of a parameter that edition 2027 makes a reference: the borrow of
    /// the reference would be a `&&T`, so the fix reborrows what it points to, `&*x` (`spec/reference-parameters.md`,
    /// BP13).
    pub(super) fn deprecated_borrow_of_param(
        &mut self,
        place: &tir::Expr,
        written: &ast::Expr,
        mutable: bool,
        span: Span,
    ) {
        if !self.deprecates() {
            return;
        }
        let tir::ExprKind::Local(id) = &place.kind else { return };
        let Some(form) = self.migrating_param(*id) else { return };
        if !matches!(written.kind, ast::ExprKind::Name { .. } | ast::ExprKind::SelfValue) {
            return;
        }
        // A `&mut` reborrow needs a `mut` parameter; the read-only one is reported as before.
        if mutable && form != tir::ArgForm::RefMut {
            return;
        }
        let reference = if form == tir::ArgForm::RefMut { "`&mut T`" } else { "`&T`" };
        self.diags
            .warning(
                Code::DEPRECATED,
                span,
                format!("edition 2027 makes this parameter {reference}, so borrowing it again borrows the reference: write `&*x`"),
            )
            .label(span, "a borrow of a parameter that becomes a reference")
            .suggest_safe(
                Span::new(written.span.file, written.span.lo, written.span.lo),
                "reborrow what the parameter points to",
                "*",
            )
            .note_without_span("`burdin fix --migrate` applies the fix and moves the package to the next edition");
    }

    /// Edition 2026 deprecates `*x` of a `Heap<T>` parameter that edition 2027 makes a reference: `*x` would then be
    /// the `Heap<T>` and not the value in it, so the fix reads through the reference first, `**x` (BP13).
    pub(super) fn deprecated_deref_of_param(&mut self, operand: &tir::Expr, written: &ast::Expr, span: Span) {
        if !self.deprecates() || !matches!(operand.ty, Ty::Heap(..)) {
            return;
        }
        let tir::ExprKind::Local(id) = &operand.kind else { return };
        if self.migrating_param(*id).is_none()
            || !matches!(written.kind, ast::ExprKind::Name { .. } | ast::ExprKind::SelfValue)
        {
            return;
        }
        self.diags
            .warning(
                Code::DEPRECATED,
                span,
                "edition 2027 makes this parameter a reference, so `*x` is the `Heap` and not its value: write `**x`",
            )
            .label(span, "a dereference of a parameter that becomes a reference")
            .suggest_safe(
                Span::new(written.span.file, written.span.lo, written.span.lo),
                "read through the reference first",
                "*",
            )
            .note_without_span("`burdin fix --migrate` applies the fix and moves the package to the next edition");
    }

    /// Edition 2026 deprecates `let t = x` of a `mut` parameter of a `Copy` type: it copies the value, but edition 2027
    /// makes the parameter a `&mut T`, which stays in its parameter (E0101), so the fix copies what it points to,
    /// `let t = *x` (BP13).
    pub(super) fn deprecated_copy_of_param(&mut self, value: &tir::Expr, written: &ast::Expr) {
        if !self.deprecates() {
            return;
        }
        let tir::ExprKind::Local(id) = &value.kind else { return };
        if self.migrating_param(*id) != Some(tir::ArgForm::RefMut)
            || !matches!(written.kind, ast::ExprKind::Name { .. } | ast::ExprKind::SelfValue)
            || !self.globals.is_copy(&value.ty)
        {
            return;
        }
        self.diags
            .warning(
                Code::DEPRECATED,
                written.span,
                "edition 2027 makes this parameter `&mut T`, so `let` would take the reference, not a copy: write `*x`",
            )
            .label(written.span, "a copy of a parameter that becomes a reference")
            .suggest_safe(
                Span::new(written.span.file, written.span.lo, written.span.lo),
                "copy what the parameter points to",
                "*",
            )
            .note_without_span("`burdin fix --migrate` applies the fix and moves the package to the next edition");
    }

    /// Edition 2026 deprecates a `String` parameter borrowed as a `str` (IC1) when edition 2027 makes it a `&String`:
    /// IC1 borrows a `String`, not a reference to one, so the fix reads through it first, `*x`, which IC1 then
    /// borrows (`spec/reference-parameters.md`, BP6 and BP13).
    pub(super) fn deprecated_str_of_param(&mut self, value: &tir::Expr) {
        if !self.deprecates() {
            return;
        }
        let tir::ExprKind::Local(id) = &value.kind else { return };
        if self.migrating_param(*id).is_none() || !self.span_snippet(value.span).is_some_and(|t| is_plain_name(&t)) {
            return;
        }
        self.diags
            .warning(
                Code::DEPRECATED,
                value.span,
                "edition 2027 makes this parameter `&String`, and a `str` borrows a `String`, not a reference to one: write `*x`",
            )
            .label(value.span, "a parameter that becomes a reference, used as a `str`")
            .suggest_safe(
                Span::new(value.span.file, value.span.lo, value.span.lo),
                "read through the reference",
                "*",
            )
            .note_without_span("`burdin fix --migrate` applies the fix and moves the package to the next edition");
    }

    /// Edition 2026 deprecates `x.clone()` of a parameter that edition 2027 makes a reference: cloning a reference
    /// clones the reference, so the fix reads through it, `(*x).clone()` (BP13).
    pub(super) fn deprecated_clone_of_param(&mut self, recv: &tir::Expr) {
        if !self.deprecates() {
            return;
        }
        let tir::ExprKind::Local(id) = &recv.kind else { return };
        if self.migrating_param(*id).is_none() {
            return;
        }
        let at = |at: u32, text: &str| burdin_diag::Edit {
            span: Span::new(recv.span.file, at, at),
            replacement: text.to_string(),
        };
        self.diags
            .warning(
                Code::DEPRECATED,
                recv.span,
                "edition 2027 makes this parameter a reference, and cloning a reference clones the reference: write `(*x).clone()`",
            )
            .label(recv.span, "a parameter that becomes a reference")
            .suggest_edits(
                "clone what the parameter points to",
                vec![at(recv.span.lo, "(*"), at(recv.span.hi, ")")],
                Applicability::MachineApplicable,
            )
            .note_without_span("`burdin fix --migrate` applies the fix and moves the package to the next edition");
    }

    /// The place a compiler-provided function (`swap`, `replace`) takes exclusively: `mut x` before edition 2027, and
    /// `&mut x` or a `&mut T` value from then on, like the parameter of any function (BP3).
    pub(super) fn mut_place_arg(&mut self, name: &str, a: &ast::Arg) -> tir::Expr {
        let param = ParamSig {
            mut_param: true,
            exclusive: true,
            by_ref: true,
            call_form: tir::ArgForm::RefMut,
            ..ParamSig::plain(Ty::Error)
        };
        self.call_arg(name, &param, a, None)
    }

    /// Whether this package is at edition 2027, where a borrow is written at the call (BP3).
    pub(super) fn explicit_borrows(&self) -> bool {
        self.edition() >= crate::Edition::E2027
    }

    /// Checks one written argument against its parameter. Before edition 2027, and for an argument the compiler
    /// wrote itself, the argument is checked as an expression and the markers are checked by the caller; from
    /// edition 2027 on it is checked as its parameter takes it (BP3).
    pub(super) fn call_arg(&mut self, name: &str, p: &ParamSig, a: &ast::Arg, hint: Option<&Ty>) -> tir::Expr {
        if !self.explicit_borrows() {
            let e = self.expr_arg(&a.expr, hint, p.mut_param);
            self.deprecated_call_arg(p, a, &e);
            return e;
        }
        if a.synthetic {
            // An argument the compiler wrote names a place of the parameter's type, so a name that holds a reference
            // (a `&mut Formatter` parameter) is read through it.
            let e = self.expr_arg(&a.expr, hint, p.mut_param);
            return match &e.ty {
                Ty::Ref { inner, .. }
                    if !matches!(
                        p.ty,
                        Ty::Ref { .. } | Ty::Param(_) | Ty::Projection { .. } | Ty::Error | Ty::Any(_) | Ty::Fn { .. }
                    ) =>
                {
                    let (inner, span) = ((**inner).clone(), e.span);
                    mk(tir::ExprKind::DerefRef(Box::new(e)), inner, span)
                }
                _ => e,
            };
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
            tir::ArgForm::RefMut => self.ref_mut_arg(name, p, a, peeled, hint),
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
        let Some((written_mut, inner, op)) = peeled.filter(|_| !a.mut_marker) else {
            let e = self.expr_arg(&a.expr, hint, false);
            return self.instance_value_arg(e, p);
        };
        // A parameter whose type is a reference (a function value's `fn(&String)`, say) takes the borrow as its
        // value, of a place or of a temporary, as a direct call's parameter that borrows does.
        if let Ty::Ref { mutable, inner: referent } = &p.ty
            && *mutable == written_mut
        {
            let referent = (**referent).clone();
            return self.borrow_expr(inner, written_mut, Some(&referent), true, a.expr.span);
        }
        if matches!(
            p.ty,
            Ty::Ref { .. } | Ty::Param(_) | Ty::Projection { .. } | Ty::Error | Ty::Any(_) | Ty::Fn { .. }
        ) {
            return self.expr_arg(&a.expr, hint, false);
        }
        // An instance of a generic body calls the impl a bound's method resolves to, whose parameter may be a `Copy`
        // value where the interface wrote `&Self`: the template was checked against the interface, which is where
        // the written form is judged, and the borrow is dropped here.
        // A parameter written before edition 2027 that borrows (read-only) takes `&place` too: the borrow is the
        // internal convention whatever the call writes (the bridge, BP12 item 4, BP14).
        if (!self.symbolic && !self.subst.is_empty()) || legacy_borrow(p) {
            return self.expr_arg(inner, hint, false);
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

    /// In an instance of generic code, a `&T` value that the template passed to a bound's `&Self` parameter reaches the
    /// impl's by-value `Copy` parameter, which is the same internal convention (BP14): the value is read through it.
    /// The same holds for any parameter written before edition 2027 that borrows: a 2027 body (an interface's default
    /// method in `std`, say) may pass a `&Self` value to a 2024 impl's read-only `Copy` parameter.
    fn instance_value_arg(&mut self, e: tir::Expr, p: &ParamSig) -> tir::Expr {
        if (self.symbolic || self.subst.is_empty()) && !legacy_borrow(p) {
            return e;
        }
        match &e.ty {
            Ty::Ref { inner, .. } if **inner == p.ty && self.globals.is_copy(&p.ty) => {
                let (ty, span) = ((**inner).clone(), e.span);
                mk(tir::ExprKind::DerefRef(Box::new(e)), ty, span)
            }
            _ => e,
        }
    }

    /// `&place` or `&mut place` of a concrete type where the parameter is `&any I` or `&mut any I`: the argument views
    /// the place as an `any I` instead of moving it into a box, so the place stays usable after the call (AN3). A
    /// value that is not a place (a temporary) is boxed as before, and the box is dropped at the statement's end.
    fn any_view_arg(&mut self, e: tir::Expr, p: &ParamSig, mutable: bool) -> tir::Expr {
        if !matches!(p.ty, Ty::Any(_)) {
            return e;
        }
        let boxed = self.coerce_any(e, &p.ty);
        match boxed.kind {
            tir::ExprKind::BoxAny { value, vtable } if is_place_expr(&value) => {
                mk(tir::ExprKind::AnyView { place: value, vtable, mutable }, boxed.ty, boxed.span)
            }
            kind => tir::Expr { kind, ..boxed },
        }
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
            let e = self.expr_arg(inner, any_free(hint), false);
            return self.any_view_arg(e, p, false);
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
                d.suggest_edits("borrow the argument", borrow_edits(expr), Applicability::MachineApplicable);
                e
            }
        }
    }

    /// The argument of a parameter that borrows exclusively: `&mut place`, or a `&mut T` value, which is reborrowed.
    /// The place must be mutable (MU3); the caller checks that once the argument is in its internal form.
    fn ref_mut_arg(
        &mut self,
        name: &str,
        p: &ParamSig,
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
            let e = self.expr_arg(inner, any_free(hint), true);
            return self.any_view_arg(e, p, true);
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
        // An argument the compiler checked itself stands in the list as a `()` placeholder (`checked_arg`): it is not
        // text the program wrote.
        let placeholder = matches!(a.expr.kind, ast::ExprKind::Unit) && arg.ty != Ty::Unit;
        if !self.deprecates() || a.synthetic || placeholder || arg.ty == Ty::Error {
            return;
        }
        let expr = &a.expr;
        let file = expr.span.file;
        // What the argument is, when it is one of this function's own parameters: a read-only one will be `&T`, a
        // `mut` one `&mut T`.
        let form = match &arg.kind {
            tir::ExprKind::Local(id) => self.migrating_param(*id),
            _ => None,
        };
        let (own_mut, own_read) = (form == Some(tir::ArgForm::RefMut), form == Some(tir::ArgForm::Ref));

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
        if p.call_form == tir::ArgForm::Ref && !a.mut_marker && !own_read {
            // A `mut` parameter handed to a shared one is reborrowed shared: `&*x`.
            let edits = if own_mut && prefix_safe(expr) {
                vec![burdin_diag::Edit { span: Span::new(file, expr.span.lo, expr.span.lo), replacement: "&*".into() }]
            } else {
                borrow_edits(expr)
            };
            self.diags
                .warning(
                    Code::DEPRECATED,
                    expr.span,
                    "edition 2027 borrows this argument at the call: write `&` before it",
                )
                .label(expr.span, "borrowed by the parameter")
                .suggest_edits("borrow the argument", edits, Applicability::MachineApplicable)
                .note_without_span(note);
        }
    }
}

/// A read-only parameter declared before edition 2027: it borrows its argument whatever the call site writes, so a
/// 2027 call may pass a plain `Copy` value, `&place`, or a `&T` value (BP12 item 4, BP14).
fn legacy_borrow(p: &ParamSig) -> bool {
    p.written == tir::ParamSurface::Legacy && p.by_ref && !p.mut_param && !p.own
}
