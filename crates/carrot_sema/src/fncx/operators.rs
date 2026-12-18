//! Assignment and the unary and binary operators.

use super::{FnCx, error_expr, mk};
use crate::generics::{Bound, SYMBOLIC_CALL};
use crate::globals::adt_key;
use crate::types::compatible;
use carrot_diag::{Code, Span};
use carrot_syntax::ast;
use carrot_tir::place::{is_place_expr, place_root};
use carrot_tir::{self as tir, BinOp, IntTy, Ty, UnOp};

impl FnCx<'_> {
    pub(super) fn assign(&mut self, lhs: &ast::Expr, rhs: &ast::Expr, span: Span) -> tir::Expr {
        // The left side is written, so an index expression on a user type lowers to `index_mut`
        // (`spec/operators.md`, OP10). The right side is an ordinary value expression.
        let saved = self.write_place;
        self.write_place = true;
        let place = self.expr(lhs, None);
        self.write_place = saved;
        let before = self.diags.len();
        let rhs = self.expr(rhs, Some(&place.ty));
        let rhs = self.coerce_arg(rhs, &place.ty);
        let origin_msg = format!("expected `{}` because of this variable's type", place.ty);
        let rhs = self.expect_ty_from(rhs, &place.ty, Some((place.span, origin_msg.as_str())));
        self.check_assign_target(&place, lhs.span, "=");
        self.suggest_write_through(before, &place, lhs);
        mk(tir::ExprKind::Assign(Box::new(place), Box::new(rhs)), Ty::Unit, span)
    }

    /// From edition 2027 a `&mut T` parameter is a reference, so writing the place it points to is `*x = v`; a write
    /// to the parameter itself is refused. Every diagnostic recorded since `before` that this write caused gets the
    /// one fix, a `*` before the name (`spec/reference-parameters.md`, BP13).
    fn suggest_write_through(&mut self, before: usize, place: &tir::Expr, lhs: &ast::Expr) {
        if self.generated || self.edition() < crate::Edition::E2027 {
            return;
        }
        let tir::ExprKind::Local(id) = &place.kind else { return };
        if !self.locals[id.0].ref_param || !matches!(place.ty, Ty::Ref { mutable: true, .. }) {
            return;
        }
        if !matches!(lhs.kind, ast::ExprKind::Name { .. } | ast::ExprKind::SelfValue) {
            return;
        }
        let edit = carrot_diag::Edit {
            span: Span::new(lhs.span.file, lhs.span.lo, lhs.span.lo),
            replacement: "*".to_string(),
        };
        for index in before..self.diags.len() {
            if let Some(d) = self.diags.get_mut(index)
                && matches!(d.code, Code::TYPE_MISMATCH | Code::IMMUTABLE)
            {
                d.suggest_edits(
                    "write through the reference with `*`",
                    vec![edit.clone()],
                    carrot_diag::Applicability::MachineApplicable,
                );
            }
        }
    }

    /// `place op= value` (`spec/compound-assignment.md`). On a built-in type the place and the value are checked as the
    /// binary operator checks its operands (CA3): a shift takes an integer of any type, and the other operators take
    /// the place's type; a raw C pointer takes an integer offset with `+=` and `-=`. On a user type or a type parameter
    /// the operator comes from its interface (CA5), and the place is still evaluated once, after the value.
    pub(super) fn compound_assign(
        &mut self,
        op: ast::BinOp,
        lhs: &ast::Expr,
        rhs: &ast::Expr,
        span: Span,
    ) -> tir::Expr {
        use ast::BinOp as B;
        let op_text = format!("{}=", op_text(op));
        let saved = self.write_place;
        self.write_place = true;
        let place = self.expr(lhs, None);
        self.write_place = saved;
        let shift = matches!(op, B::Shl | B::Shr);
        let before = self.diags.len();
        // The value is read through a reference to a scalar (OP15); the place is not: writing through a
        // reference stays explicit (`*r += 1`).
        // A pointer's offset is an integer of any type, as for `p + n`, so the pointer gives it no type.
        let rhs = if shift || matches!(place.ty, Ty::CPtr(_)) {
            self.operand(rhs, if place.ty.is_int() { Some(&place.ty) } else { None })
        } else {
            self.operand(rhs, Some(&place.ty))
        };
        if place.ty == Ty::Error {
            return error_expr(span);
        }
        if !shift && matches!(place.ty, Ty::Struct(_) | Ty::Enum(_) | Ty::Param(_)) {
            // `a op= b` takes the operator `a op b` (CA5): the operator is checked as the binary form checks it, so
            // a missing interface is E0141 and names `op=`. The operator borrows its operands and returns a new
            // value, which replaces the place. The call evaluates the value before the place (CA2).
            let value = self.binary_checked(op, place.clone(), rhs, span, &op_text);
            if value.ty == Ty::Error {
                return error_expr(span);
            }
            let value = self.expect_ty(value, &place.ty);
            self.check_assign_target(&place, lhs.span, &op_text);
            let tir::Expr { kind: tir::ExprKind::Call(f, args, _), ty, span: call_span } = value else {
                return mk(tir::ExprKind::Assign(Box::new(place), Box::new(value)), Ty::Unit, span);
            };
            let call = mk(tir::ExprKind::Call(f, args, vec![1, 0]), ty, call_span);
            return mk(tir::ExprKind::OpAssign(bin_op(op), Box::new(place), Box::new(call)), Ty::Unit, span);
        }
        if let Ty::CPtr(_) = place.ty
            && matches!(op, B::Add | B::Sub)
        {
            // A raw C pointer moves by a number of elements, as `p + n` and `p - n` do (CA3, issue #72).
            if !matches!(rhs.ty, Ty::Int(_) | Ty::Error | Ty::Never) {
                self.diags.error(
                    Code::TYPE_MISMATCH,
                    rhs.span,
                    format!("`{op_text}` on `{}` needs an integer offset, found `{}`", place.ty, rhs.ty),
                );
                return error_expr(span);
            }
            self.check_assign_target(&place, lhs.span, &op_text);
            return mk(tir::ExprKind::CompoundAssign(bin_op(op), Box::new(place), Box::new(rhs)), Ty::Unit, span);
        }
        let allowed = match op {
            B::Add | B::Sub | B::Mul | B::Div | B::Rem => place.ty.is_numeric(),
            B::BitAnd | B::BitOr | B::BitXor => matches!(place.ty, Ty::Int(_) | Ty::Bool),
            _ => matches!(place.ty, Ty::Int(_)),
        };
        if !allowed {
            // Shifts are integer-only on every type (OP1), so a user type here is E0003 too.
            self.diags.error(Code::TYPE_MISMATCH, lhs.span, format!("`{op_text}` cannot be applied to `{}`", place.ty));
            self.suggest_write_through(before, &place, lhs);
            return error_expr(span);
        }
        if shift && !matches!(rhs.ty, Ty::Int(_) | Ty::Error | Ty::Never) {
            self.diags.error(
                Code::TYPE_MISMATCH,
                rhs.span,
                format!("`{op_text}` needs integer operands, found `{}`", rhs.ty),
            );
        }
        let rhs = if shift { rhs } else { self.expect_ty(rhs, &place.ty) };
        self.check_assign_target(&place, lhs.span, &op_text);
        mk(tir::ExprKind::CompoundAssign(bin_op(op), Box::new(place), Box::new(rhs)), Ty::Unit, span)
    }

    /// Reports E0005 unless `place` is a mutable place that `op` can write (`spec/operators.md`, OP10 for `=`).
    fn check_assign_target(&mut self, place: &tir::Expr, lhs_span: Span, op: &str) {
        if place.ty == Ty::Error {
            return;
        }
        if !is_place_expr(place) {
            self.diags.error(
                Code::IMMUTABLE,
                lhs_span,
                format!("the left side of `{op}` is not a variable or an element of one"),
            );
        } else if !self.place_mutable(place) {
            let name = place_root(place)
                .map(|root| self.locals[root.0].name.clone())
                .or_else(|| self.static_root(place).map(|id| self.globals.const_names[id.0].clone()));
            let whose = name.unwrap_or_else(|| "this place".to_string());
            let fix = self.mut_binding_fix(place);
            let decl = self.root_decl_span(place);
            let d =
                self.diags.error(Code::IMMUTABLE, lhs_span, format!("cannot assign to `{whose}`: it is not mutable"));
            d.label(lhs_span, "cannot assign to immutable place");
            if let Some((decl_span, decl_msg)) = decl {
                d.label(decl_span, decl_msg);
            }
            Self::attach_mut_fix(fix, d);
        }
    }

    /// Reads a built-in operator's operand through its references (`spec/operators.md`, OP15): an operand of type
    /// `&T` or `&mut T` (at any depth) whose referent is an integer, a float, `bool`, or `char` becomes `*operand`.
    /// Any other operand is returned unchanged, so a reference to a struct, a string, or a type parameter keeps the
    /// same-type rule and the operator interfaces see exactly the types they did before.
    pub(super) fn read_through(&self, e: tir::Expr) -> tir::Expr {
        let mut referent = &e.ty;
        while let Ty::Ref { inner, .. } = referent {
            referent = inner;
        }
        if std::ptr::eq(referent, &e.ty) || !matches!(referent, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char) {
            return e;
        }
        self.auto_deref(e)
    }

    /// Checks an operand of a built-in operator and reads it through a reference to a scalar (OP15).
    fn operand(&mut self, e: &ast::Expr, hint: Option<&Ty>) -> tir::Expr {
        let checked = self.expr(e, hint);
        self.read_through(checked)
    }

    /// Checks two operands that must have the same type. A literal on the left takes its type from the right.
    pub(super) fn operands(&mut self, l: &ast::Expr, r: &ast::Expr, hint: Option<&Ty>) -> (tir::Expr, tir::Expr) {
        let numeric_hint = hint.filter(|t| t.is_numeric());
        if numeric_hint.is_none() && is_untyped_literal(l) && !is_untyped_literal(r) {
            let r = self.operand(r, None);
            let h = if r.ty.is_numeric() { Some(r.ty.clone()) } else { None };
            let l = self.operand(l, h.as_ref());
            return (l, r);
        }
        let l = self.operand(l, numeric_hint);
        let h = if l.ty.is_numeric() { Some(l.ty.clone()) } else { numeric_hint.cloned() };
        let r = self.operand(r, h.as_ref());
        (l, r)
    }

    pub(super) fn binary(
        &mut self,
        op: ast::BinOp,
        l: &ast::Expr,
        r: &ast::Expr,
        expect: Option<&Ty>,
        span: Span,
    ) -> tir::Expr {
        use ast::BinOp as B;
        let op_name = op_text(op);
        match op {
            B::And | B::Or => {
                let l = self.operand(l, Some(&Ty::Bool));
                let l = self.expect_ty(l, &Ty::Bool);
                let r = self.operand(r, Some(&Ty::Bool));
                let r = self.expect_ty(r, &Ty::Bool);
                mk(tir::ExprKind::Binary(bin_op(op), Box::new(l), Box::new(r)), Ty::Bool, span)
            }
            B::Shl | B::Shr => {
                let l = self.operand(l, expect.filter(|t| t.is_int()));
                let r = self.operand(r, if l.ty.is_int() { Some(&l.ty) } else { None });
                for operand in [&l, &r] {
                    if !matches!(operand.ty, Ty::Int(_) | Ty::Error | Ty::Never) {
                        self.diags.error(
                            Code::TYPE_MISMATCH,
                            operand.span,
                            format!("`{op_name}` needs integer operands, found `{}`", operand.ty),
                        );
                    }
                }
                let ty = l.ty.clone();
                mk(tir::ExprKind::Binary(bin_op(op), Box::new(l), Box::new(r)), ty, span)
            }
            _ => {
                let comparison = matches!(op, B::Eq | B::Ne | B::Lt | B::Gt | B::Le | B::Ge);
                if matches!(op, B::Add | B::Sub | B::Eq | B::Ne) && !is_untyped_literal(l) {
                    let left = self.operand(l, if comparison { None } else { expect });
                    if let Ty::CPtr(_) = left.ty.clone() {
                        return self.pointer_binary(op, left, r, span);
                    }
                    let hint = if left.ty.is_numeric() {
                        Some(left.ty.clone())
                    } else {
                        expect.filter(|t| t.is_numeric()).cloned()
                    };
                    let right = self.operand(r, hint.as_ref());
                    return self.binary_fixing_refs((l, r), left, right, op, span, op_name);
                }
                let (lt, rt) = self.operands(l, r, if comparison { None } else { expect });
                self.binary_fixing_refs((l, r), lt, rt, op, span, op_name)
            }
        }
    }

    /// [`Self::binary_checked`] for operands written in the source. From edition 2027 an operand that is a reference to
    /// something other than a scalar is not read through (OP15), so a comparison or an operator of two references,
    /// or a reference and a value, is E0003; when the referents agree, the one fix is a `*` before each reference
    /// (`spec/reference-parameters.md`, BP13).
    fn binary_fixing_refs(
        &mut self,
        written: (&ast::Expr, &ast::Expr),
        l: tir::Expr,
        r: tir::Expr,
        op: ast::BinOp,
        span: Span,
        op_name: &str,
    ) -> tir::Expr {
        let fix = self.deref_operands_fix(written, &l, &r);
        let before = self.diags.len();
        let out = self.binary_checked(op, l, r, span, op_name);
        if let Some(edits) = fix
            && self.diags.len() > before
            && let Some(d) = self.diags.get_mut(before)
            && d.code == Code::TYPE_MISMATCH
        {
            d.suggest_edits(
                "read the operands through their references with `*`",
                edits,
                carrot_diag::Applicability::MachineApplicable,
            );
        }
        out
    }

    /// The `*` edits that read two operands through their references, when both are written so that a prefix `*`
    /// applies to all of one, and what is left after them has one type.
    fn deref_operands_fix(
        &self,
        written: (&ast::Expr, &ast::Expr),
        l: &tir::Expr,
        r: &tir::Expr,
    ) -> Option<Vec<carrot_diag::Edit>> {
        if self.generated || self.edition() < crate::Edition::E2027 {
            return None;
        }
        let peel = |t: &Ty| -> (usize, Ty) {
            let mut depth = 0;
            let mut t = t;
            while let Ty::Ref { inner, .. } = t {
                depth += 1;
                t = inner;
            }
            (depth, t.clone())
        };
        let ((ld, lt), (rd, rt)) = (peel(&l.ty), peel(&r.ty));
        if ld + rd == 0 || !compatible(&lt, &rt) || matches!(lt, Ty::Error | Ty::Never) {
            return None;
        }
        let mut edits = Vec::new();
        for (depth, expr) in [(ld, written.0), (rd, written.1)] {
            if depth == 0 {
                continue;
            }
            if !super::borrow_args::prefix_safe(expr) {
                return None;
            }
            edits.push(carrot_diag::Edit {
                span: Span::new(expr.span.file, expr.span.lo, expr.span.lo),
                replacement: "*".repeat(depth),
            });
        }
        Some(edits)
    }

    /// The type checks of a binary operator whose two operands are already checked.
    pub(super) fn binary_checked(
        &mut self,
        op: ast::BinOp,
        l: tir::Expr,
        r: tir::Expr,
        span: Span,
        op_name: &str,
    ) -> tir::Expr {
        use ast::BinOp as B;
        // The one mixed-type pair: a `String` and a `str` (`spec/operators.md`, OP14).
        let string_str = matches!((&l.ty, &r.ty), (Ty::String, Ty::Str));
        let str_string = matches!((&l.ty, &r.ty), (Ty::Str, Ty::String));
        if string_str && matches!(op, B::Add) {
            let view = string_view(l);
            return self.std_call("concat", vec![view, r], span);
        }
        let comparison = matches!(op, B::Eq | B::Ne | B::Lt | B::Gt | B::Le | B::Ge);
        let (l, r) = if comparison && string_str {
            (string_view(l), r)
        } else if comparison && str_string {
            (l, string_view(r))
        } else {
            (l, r)
        };
        {
            {
                let ty = if l.ty == Ty::Never { r.ty.clone() } else { l.ty.clone() };
                if !compatible(&r.ty, &ty) {
                    let (lty, rty) = (l.ty.clone(), r.ty.clone());
                    let d = self.diags.error(
                        Code::TYPE_MISMATCH,
                        r.span,
                        format!("`{op_name}` needs operands of the same type, found `{lty}` and `{rty}`"),
                    );
                    d.label(r.span, format!("found `{rty}`"));
                    d.label(l.span, format!("expected `{lty}` because of left operand"));
                    return error_expr(span);
                }
                let ok = match op {
                    B::Add | B::Sub | B::Mul | B::Div | B::Rem => ty.is_numeric(),
                    B::BitAnd | B::BitOr | B::BitXor => matches!(ty, Ty::Int(_) | Ty::Bool),
                    // A struct or enum compares through its derive or its interface implementation, whichever it
                    // has, so the interface is the one that decides a type without a derive (OP3).
                    B::Eq | B::Ne if matches!(ty, Ty::Struct(_) | Ty::Enum(_)) => {
                        self.globals.has_derived_eq_in(&ty, &self.bounds)
                            || self.globals.eq_from_order(&ty, &self.bounds)
                    }
                    B::Eq | B::Ne => self.globals.has_eq_in(&ty, &self.bounds),
                    B::Lt | B::Gt | B::Le | B::Ge => {
                        matches!(ty, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char)
                            || if matches!(ty, Ty::Struct(_) | Ty::Enum(_)) {
                                self.globals.has_derived_ord_in(&ty, &self.bounds)
                            } else {
                                self.globals.has_ord_in(&ty, &self.bounds)
                            }
                    }
                    _ => unreachable!("handled above"),
                };
                if !ok && !matches!(ty, Ty::Error | Ty::Never) {
                    // A user type takes part through its operator interface (`spec/operators.md`, OP3-OP6).
                    if let Some(call) = self.overloaded_binary(op, l.clone(), r.clone(), span) {
                        return call;
                    }
                    let iface = self.op_interface(op).map(|(_, _, name)| name);
                    match &ty {
                        // A derive is the type's own comparison; when it does not hold, a field is the reason and
                        // the stage 0 diagnostic (E0003) stays (`spec/derives.md`). An implementation whose `where`
                        // clause this instance does not meet is the same case: `List<T> : Eq where T: Eq` makes a
                        // list of a type without `==` have none either.
                        Ty::Struct(_) | Ty::Enum(_)
                            if self.derives_comparison(&ty, op) || self.implements_other_instances(&ty, op) =>
                        {
                            self.diags.error(
                                Code::TYPE_MISMATCH,
                                span,
                                format!("`{op_name}` cannot be applied to `{ty}`"),
                            );
                        }
                        Ty::Param(_) | Ty::Projection { .. } | Ty::Struct(_) | Ty::Enum(_) => {
                            let reason = match (&ty, iface) {
                                (Ty::Param(_) | Ty::Projection { .. }, Some(name)) => {
                                    format!(": its bounds do not provide `{name}`")
                                }
                                (_, Some(name)) => format!(": it does not implement `{name}`"),
                                _ => String::new(),
                            };
                            self.diags.error(
                                Code::BOUND_NOT_SATISFIED,
                                span,
                                format!("`{op_name}` is not available on `{ty}`{reason}"),
                            );
                        }
                        _ => {
                            self.diags.error(
                                Code::TYPE_MISMATCH,
                                span,
                                format!("`{op_name}` cannot be applied to `{ty}`"),
                            );
                        }
                    }
                    return error_expr(span);
                }
                let result = if matches!(op, B::Eq | B::Ne | B::Lt | B::Gt | B::Le | B::Ge) { Ty::Bool } else { ty };
                mk(tir::ExprKind::Binary(bin_op(op), Box::new(l), Box::new(r)), result, span)
            }
        }
    }

    /// Whether the operator's interface is implemented for the generic type of `ty`, just not for this instance:
    /// the implementation's `where` clause is what failed.
    fn implements_other_instances(&self, ty: &Ty, op: ast::BinOp) -> bool {
        self.op_interface(op).is_some_and(|(iface, _, _)| self.globals.has_impl_head(ty, iface))
    }

    /// Whether the type's own derived comparison is the one that just failed: `Eq` for `==`/`!=`, `Ord` for the
    /// ordering operators. Such a failure names a field, not a missing interface.
    fn derives_comparison(&self, ty: &Ty, op: ast::BinOp) -> bool {
        use ast::BinOp as B;
        let derives = match ty {
            Ty::Struct(a) => &self.globals.structs[a.id].derives,
            Ty::Enum(a) => &self.globals.enums[a.id].derives,
            _ => return false,
        };
        match op {
            B::Eq | B::Ne => derives.eq,
            B::Lt | B::Gt | B::Le | B::Ge => derives.ord,
            _ => false,
        }
    }

    /// The standard library interface and method an overloadable binary operator uses (`spec/operators.md`, OP3),
    /// as `(interface, method name, interface name)`.
    fn op_interface(&self, op: ast::BinOp) -> Option<(usize, &'static str, &'static str)> {
        let ops = self.globals.op_ifaces?;
        use ast::BinOp as B;
        Some(match op {
            B::Add => (ops.add, "add", "Add"),
            B::Sub => (ops.sub, "sub", "Sub"),
            B::Mul => (ops.mul, "mul", "Mul"),
            B::Div => (ops.div, "div", "Div"),
            B::Rem => (ops.rem, "rem", "Rem"),
            B::BitAnd => (ops.bitand, "bitand", "BitAnd"),
            B::BitOr => (ops.bitor, "bitor", "BitOr"),
            B::BitXor => (ops.bitxor, "bitxor", "BitXor"),
            B::Eq => (ops.eq, "eq", "Eq"),
            B::Ne => (ops.eq, "ne", "Eq"),
            B::Lt => (ops.ord, "lt", "Ord"),
            B::Gt => (ops.ord, "gt", "Ord"),
            B::Le => (ops.ord, "le", "Ord"),
            B::Ge => (ops.ord, "ge", "Ord"),
            _ => return None,
        })
    }

    /// Lowers `l op r` to its interface method call when the built-in operator does not apply. `None` when the
    /// left type is not a struct, enum, or type parameter, or does not implement the interface.
    fn overloaded_binary(&mut self, op: ast::BinOp, l: tir::Expr, r: tir::Expr, span: Span) -> Option<tir::Expr> {
        let (iface, method, _) = self.op_interface(op)?;
        match l.ty.clone() {
            Ty::Param(_) | Ty::Projection { .. } => {
                let (sig, _, _) = self.globals.bound_method(&l.ty, method, &self.bounds)?;
                if sig.params.len() != 2 || !sig.has_self {
                    return None;
                }
                let ret = sig.ret.clone();
                Some(mk(tir::ExprKind::Call(SYMBOLIC_CALL, vec![l, r], Vec::new()), ret, span))
            }
            ty @ (Ty::Struct(_) | Ty::Enum(_)) => {
                let key = adt_key(&ty)?;
                if !self.globals.satisfies(&ty, &Bound::User(iface, Vec::new()), &self.bounds) {
                    return None;
                }
                let f = self.globals.method(key, method)?;
                let sig = &self.globals.sigs[f.0];
                if sig.params.len() != 2 || !sig.has_self {
                    return None;
                }
                let ret = sig.ret.clone();
                Some(mk(tir::ExprKind::Call(f, vec![l, r], Vec::new()), ret, span))
            }
            _ => None,
        }
    }

    /// Lowers `-a` or `!a` to its interface method call when the built-in operator does not apply.
    fn overloaded_unary(&mut self, iface: usize, method: &str, e: tir::Expr, span: Span) -> Option<tir::Expr> {
        match e.ty.clone() {
            Ty::Param(_) | Ty::Projection { .. } => {
                let (sig, _, _) = self.globals.bound_method(&e.ty, method, &self.bounds)?;
                if sig.params.len() != 1 || !sig.has_self {
                    return None;
                }
                let ret = sig.ret.clone();
                Some(mk(tir::ExprKind::Call(SYMBOLIC_CALL, vec![e], Vec::new()), ret, span))
            }
            ty @ (Ty::Struct(_) | Ty::Enum(_)) => {
                let key = adt_key(&ty)?;
                if !self.globals.satisfies(&ty, &Bound::User(iface, Vec::new()), &self.bounds) {
                    return None;
                }
                let f = self.globals.method(key, method)?;
                let sig = &self.globals.sigs[f.0];
                if sig.params.len() != 1 || !sig.has_self {
                    return None;
                }
                let ret = sig.ret.clone();
                Some(mk(tir::ExprKind::Call(f, vec![e], Vec::new()), ret, span))
            }
            _ => None,
        }
    }

    /// Pointer equality, element offsets, and pointer difference (issue #72). The operands are checked here
    /// because pointer arithmetic is not the same-type arithmetic of the ordinary operators.
    fn pointer_binary(&mut self, op: ast::BinOp, l: tir::Expr, r: &ast::Expr, span: Span) -> tir::Expr {
        use ast::BinOp as B;
        let ptr_ty = l.ty.clone();
        let op_name = op_text(op);
        match op {
            B::Eq | B::Ne => {
                let r = self.expr(r, Some(&ptr_ty));
                let r = self.expect_ty(r, &ptr_ty);
                mk(tir::ExprKind::Binary(bin_op(op), Box::new(l), Box::new(r)), Ty::Bool, span)
            }
            B::Add | B::Sub => {
                let r = self.expr(r, None);
                match &r.ty {
                    Ty::Int(_) => mk(tir::ExprKind::Binary(bin_op(op), Box::new(l), Box::new(r)), ptr_ty, span),
                    Ty::CPtr(_) if op == B::Sub => {
                        let r = self.expect_ty(r, &ptr_ty);
                        mk(tir::ExprKind::Binary(bin_op(op), Box::new(l), Box::new(r)), Ty::Int(IntTy::Isize), span)
                    }
                    other if *other == Ty::Error => error_expr(span),
                    other => {
                        self.diags.error(
                            Code::TYPE_MISMATCH,
                            r.span,
                            format!("`{op_name}` on `{ptr_ty}` needs an integer offset, found `{other}`"),
                        );
                        error_expr(span)
                    }
                }
            }
            _ => error_expr(span),
        }
    }

    pub(super) fn unary(&mut self, op: ast::UnOp, operand: &ast::Expr, expect: Option<&Ty>, span: Span) -> tir::Expr {
        match op {
            ast::UnOp::Neg => {
                // A minus sign directly before a literal is part of the literal's value, so `-128` fits in `i8`.
                match &operand.kind {
                    ast::ExprKind::Int(v) => {
                        if let Some(Ty::Int(i)) = expect
                            && !i.signed()
                        {
                            self.diags.error(Code::TYPE_MISMATCH, span, format!("cannot negate a `{}`", i.name()));
                            return error_expr(span);
                        }
                        return self.int_literal(*v, true, expect, span);
                    }
                    ast::ExprKind::Float(text) => return self.float_literal(text, true, expect, span),
                    _ => {}
                }
                let e = self.operand(operand, expect.filter(|t| t.is_numeric()));
                let ok = match &e.ty {
                    Ty::Int(i) => i.signed(),
                    Ty::Float(_) | Ty::Error | Ty::Never => true,
                    _ => false,
                };
                if !ok {
                    // A user type takes part through `Neg` (`spec/operators.md`, OP4).
                    if let Some(ops) = self.globals.op_ifaces
                        && let Some(call) = self.overloaded_unary(ops.neg, "neg", e.clone(), span)
                    {
                        return call;
                    }
                    match &e.ty {
                        Ty::Param(_) | Ty::Projection { .. } | Ty::Struct(_) | Ty::Enum(_) => {
                            let reason = match &e.ty {
                                Ty::Param(_) | Ty::Projection { .. } => "its bounds do not provide `Neg`",
                                _ => "it does not implement `Neg`",
                            };
                            self.diags.error(
                                Code::BOUND_NOT_SATISFIED,
                                span,
                                format!("`-` is not available on `{}`: {reason}", e.ty),
                            );
                        }
                        other => {
                            self.diags.error(Code::TYPE_MISMATCH, span, format!("cannot negate a `{other}`"));
                        }
                    }
                    return error_expr(span);
                }
                let ty = e.ty.clone();
                mk(tir::ExprKind::Unary(UnOp::Neg, Box::new(e)), ty, span)
            }
            ast::UnOp::Not => {
                let e = self.operand(operand, expect.filter(|t| t.is_int() || **t == Ty::Bool));
                if !matches!(e.ty, Ty::Bool | Ty::Int(_) | Ty::Error | Ty::Never) {
                    // A user type takes part through `Not` (`spec/operators.md`, OP4).
                    if let Some(ops) = self.globals.op_ifaces
                        && let Some(call) = self.overloaded_unary(ops.not, "not", e.clone(), span)
                    {
                        return call;
                    }
                    match &e.ty {
                        Ty::Param(_) | Ty::Projection { .. } | Ty::Struct(_) | Ty::Enum(_) => {
                            let reason = match &e.ty {
                                Ty::Param(_) | Ty::Projection { .. } => "its bounds do not provide `Not`",
                                _ => "it does not implement `Not`",
                            };
                            self.diags.error(
                                Code::BOUND_NOT_SATISFIED,
                                span,
                                format!("`!` is not available on `{}`: {reason}", e.ty),
                            );
                        }
                        other => {
                            self.diags.error(Code::TYPE_MISMATCH, span, format!("`!` cannot be applied to `{other}`"));
                        }
                    }
                    return error_expr(span);
                }
                let ty = e.ty.clone();
                mk(tir::ExprKind::Unary(UnOp::Not, Box::new(e)), ty, span)
            }
            ast::UnOp::Deref => {
                let e = self.expr(operand, None);
                self.deprecated_deref_of_param(&e, operand, span);
                match &e.ty {
                    Ty::Heap(inner, _) => {
                        let inner = (**inner).clone();
                        mk(tir::ExprKind::Deref(Box::new(e)), inner, span)
                    }
                    Ty::CPtr(inner) => {
                        let inner = (**inner).clone();
                        mk(tir::ExprKind::PtrDeref(Box::new(e)), inner, span)
                    }
                    Ty::Ref { inner, .. } => {
                        let inner = (**inner).clone();
                        mk(tir::ExprKind::DerefRef(Box::new(e)), inner, span)
                    }
                    Ty::Error | Ty::Never => error_expr(span),
                    other => {
                        self.diags.error(
                            Code::TYPE_MISMATCH,
                            span,
                            format!(
                                "cannot dereference a `{other}`; `*` applies to `Heap<T>`, `CPtr<T>`, and references"
                            ),
                        );
                        error_expr(span)
                    }
                }
            }
            ast::UnOp::Ref | ast::UnOp::RefMut => self.borrow_expr(operand, op == ast::UnOp::RefMut, None, false, span),
        }
    }

    /// `&operand` or `&mut operand`. The operand must be a place, except for an argument whose parameter's type is a
    /// reference (`temporary`): there a value is a temporary of the statement, borrowed for the call and dropped at
    /// the statement's end (DR5), as the argument of a parameter that borrows is in a direct call.
    pub(super) fn reject_c_record_borrow(&mut self, place: &tir::Expr, span: Span) -> bool {
        fn restricted(e: &tir::Expr, globals: &crate::globals::Globals) -> bool {
            match &e.kind {
                tir::ExprKind::Field(base, _) => {
                    matches!(&base.ty, Ty::Struct(a) if globals.structs[a.id].packed.is_some() || globals.structs[a.id].is_union)
                        || restricted(base, globals)
                }
                tir::ExprKind::Index(base, _) => restricted(base, globals),
                _ => false,
            }
        }
        if !restricted(place, self.globals) {
            return false;
        }
        self.diags
            .error(Code::C_ABI, span, "cannot borrow a field of a packed record or union (CU3)")
            .label(span, "unaligned or overlapping field")
            .help("copy the field to a local, then borrow the local");
        true
    }

    pub(super) fn borrow_expr(
        &mut self,
        operand: &ast::Expr,
        mutable: bool,
        hint: Option<&Ty>,
        temporary: bool,
        span: Span,
    ) -> tir::Expr {
        // `&mut place` writes through its place, so an index on a user type lowers to `index_mut`.
        let saved = self.write_place;
        self.write_place = mutable;
        let place = self.expr(operand, hint);
        self.write_place = saved;
        if place.ty == Ty::Error {
            return error_expr(span);
        }
        if self.reject_c_record_borrow(&place, span) {
            return error_expr(span);
        }
        if !is_place_expr(&place) {
            if !temporary {
                self.diags.error(Code::TYPE_MISMATCH, span, "`&` needs a place to borrow");
                return error_expr(span);
            }
        } else {
            self.deprecated_borrow_of_param(&place, operand, mutable, span);
            if self.static_mut_borrowed(&place, span) {
                return error_expr(span);
            }
            if mutable && !self.place_mutable(&place) {
                let fix = self.mut_binding_fix(&place);
                let d = self.diags.error(
                    Code::MUT_OF_IMMUTABLE,
                    span,
                    "cannot take a mutable reference to a place that is not mutable",
                );
                Self::attach_mut_fix(fix, d);
            }
        }
        let ty = Ty::Ref { mutable, inner: Box::new(place.ty.clone()) };
        mk(tir::ExprKind::Ref { place: Box::new(place), mutable }, ty, span)
    }
}

/// An expression whose type comes only from its context: a literal, or operators applied to literals.
pub(super) fn is_untyped_literal(e: &ast::Expr) -> bool {
    use ast::ExprKind as K;
    match &e.kind {
        K::Int(_) | K::Float(_) => true,
        K::Unary(ast::UnOp::Neg | ast::UnOp::Not, a) => is_untyped_literal(a),
        K::Binary(op, a, b) => is_arith(*op) && is_untyped_literal(a) && is_untyped_literal(b),
        _ => false,
    }
}

/// Borrows a `String` as a `str`, the view an operand takes when a mixed `String`/`str` operator needs text
/// (`spec/operators.md`, OP14). The operand is not moved.
fn string_view(e: tir::Expr) -> tir::Expr {
    let span = e.span;
    mk(tir::ExprKind::StringAsStr(Box::new(e)), Ty::Str, span)
}

pub(super) fn is_arith(op: ast::BinOp) -> bool {
    use ast::BinOp as B;
    matches!(op, B::Add | B::Sub | B::Mul | B::Div | B::Rem | B::BitAnd | B::BitOr | B::BitXor)
}

pub(super) fn bin_op(op: ast::BinOp) -> BinOp {
    use ast::BinOp as B;
    match op {
        B::Or => BinOp::Or,
        B::And => BinOp::And,
        B::Eq => BinOp::Eq,
        B::Ne => BinOp::Ne,
        B::Lt => BinOp::Lt,
        B::Gt => BinOp::Gt,
        B::Le => BinOp::Le,
        B::Ge => BinOp::Ge,
        B::BitOr => BinOp::BitOr,
        B::BitXor => BinOp::BitXor,
        B::BitAnd => BinOp::BitAnd,
        B::Shl => BinOp::Shl,
        B::Shr => BinOp::Shr,
        B::Add => BinOp::Add,
        B::Sub => BinOp::Sub,
        B::Mul => BinOp::Mul,
        B::Div => BinOp::Div,
        B::Rem => BinOp::Rem,
    }
}

pub(super) fn can_cast(from: &Ty, to: &Ty) -> bool {
    let scalar = |t: &Ty| matches!(t, Ty::Int(_) | Ty::Float(_));
    match (from, to) {
        (Ty::Error | Ty::Never, _) | (_, Ty::Error) => true,
        _ if from == to => true,
        (f, t) if scalar(f) && scalar(t) => true,
        (Ty::Bool | Ty::Char, Ty::Int(_)) => true,
        // `u32 as char` does not check that the value is a Unicode scalar value; `u32.to_char()` does.
        (Ty::Int(IntTy::U8 | IntTy::U32), Ty::Char) => true,
        // Raw pointers cast to and from integers, and to each other (issue #72).
        (Ty::CPtr(_), Ty::CPtr(_) | Ty::Int(_)) | (Ty::Int(_), Ty::CPtr(_)) => true,
        // The address of a place as a raw pointer, for C out-parameters.
        (Ty::Ref { .. }, Ty::CPtr(_)) => true,
        _ => false,
    }
}

pub(super) fn op_text(op: ast::BinOp) -> &'static str {
    use ast::BinOp as B;
    match op {
        B::Or => "||",
        B::And => "&&",
        B::Eq => "==",
        B::Ne => "!=",
        B::Lt => "<",
        B::Gt => ">",
        B::Le => "<=",
        B::Ge => ">=",
        B::BitOr => "|",
        B::BitXor => "^",
        B::BitAnd => "&",
        B::Shl => "<<",
        B::Shr => ">>",
        B::Add => "+",
        B::Sub => "-",
        B::Mul => "*",
        B::Div => "/",
        B::Rem => "%",
    }
}
