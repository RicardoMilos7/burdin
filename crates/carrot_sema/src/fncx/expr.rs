//! The expression dispatcher.

use super::conversion::lossless_from;
use super::operators::can_cast;
use super::{FnCx, error_expr, mk};
use crate::types::compatible;
use carrot_diag::Code;
use carrot_syntax::ast;
use carrot_tir::{self as tir, Ty};

impl FnCx<'_> {
    /// Checks an expression, then enforces that a raw C pointer is only used inside `unsafe` (memory-rules.md,
    /// US; issue #74). `CPtr` types in signatures and `extern` declarations are not values and are not affected.
    pub(super) fn expr(&mut self, e: &ast::Expr, expect: Option<&Ty>) -> tir::Expr {
        if matches!(expect, Some(Ty::CPtr(t)) if matches!(**t, Ty::Fn { .. }))
            && let ast::ExprKind::Name { name, .. } = &e.kind
            && matches!(self.globals.value(self.module, &name.name), Some(crate::globals::Global::Generic(_)))
        {
            self.diags
                .error(Code::TYPE_MISMATCH, e.span, "a generic function cannot be a C function pointer (CF2)")
                .label(e.span, "requires a concrete extern C function");
            return error_expr(e.span);
        }
        let checked = self.expr_inner(e, expect);
        let union_read = !self.write_place
            && self.unsafe_depth == 0
            && matches!(&checked.kind, tir::ExprKind::Field(base, _) if matches!(&base.ty, Ty::Struct(a) if self.globals.structs[a.id].is_union));
        if union_read {
            self.diags
                .error(Code::UNSAFE_REQUIRED, checked.span, "reading a union field requires `unsafe` (CU1)")
                .label(checked.span, "union interpretation may be invalid");
        }
        // A value used where `any Interface` is expected is boxed (spec/existentials.md, AN3), and an error type
        // used where the dynamic `AnyError` is expected becomes one (spec/errors.md, ERR4). The dynamic error value
        // is a struct, not `Ty::Any`, so the two cases are separate.
        let checked = match expect {
            Some(want @ Ty::Any(_)) => self.coerce_any(checked, want),
            Some(want) if self.globals.is_error_ty(want) => self.coerce_error(checked, want),
            Some(want) if self.globals.opaque_of(want).is_some() => self.coerce_opaque(checked, want),
            _ => checked,
        };
        // An `unsafe` block is checked with the depth raised; the block itself is the boundary and its result
        // may be a raw pointer.
        let boundary = matches!(e.kind, ast::ExprKind::UnsafeBlock(_));
        // The methods of `Option` and `Result` only move their payload, which may be a raw pointer, so
        // `option.ct` is exempt: the pointer is not dereferenced there.
        let moves_only = self.globals.modules[self.module].path == ["option"];
        // An instance of a generic body only moves a pointer when its type argument is one (`drop` of a
        // `CPtr`): the body was checked once with the parameter opaque, which is where a pointer use is caught.
        let generic_instance = !self.symbolic && !self.subst.is_empty();
        if !union_read
            && !boundary
            && !moves_only
            && !generic_instance
            && self.unsafe_depth == 0
            && matches!(checked.ty, Ty::CPtr(_))
        {
            self.diags.error(Code::UNSAFE_REQUIRED, checked.span, "using a raw C pointer requires an `unsafe` block");
        }
        checked
    }

    /// A `?` operand, binding, scrutinee or method receiver uses its value. Restrict the indication
    /// to this expression: a call inside one of its arguments is not itself a handled assertion.
    pub(super) fn handled_operand(&mut self, e: &ast::Expr) -> tir::Expr {
        let scope = self.assertions;
        if !matches!(scope, super::AssertionScope::Helper(_)) {
            return self.expr(e, None);
        }
        self.assertions = super::AssertionScope::Helper(Some(e.span));
        let value = self.expr(e, None);
        self.assertions = scope;
        value
    }

    fn expr_inner(&mut self, e: &ast::Expr, expect: Option<&Ty>) -> tir::Expr {
        use ast::ExprKind as K;
        let span = e.span;
        match &e.kind {
            K::Int(v) => self.int_literal(*v, false, expect, span),
            K::Float(text) => self.float_literal(text, false, expect, span),
            K::Char(c) => mk(tir::ExprKind::Char(*c), Ty::Char, span),
            K::Str(s) => mk(tir::ExprKind::Str(s.clone()), Ty::Str, span),
            // An inline snapshot is only an argument of `assert_snapshot`, which reads it from the call itself.
            K::InlineSnapshot(_) => {
                self.diags.error(
                    Code::INVALID_SNAPSHOT,
                    span,
                    "an inline snapshot `@\"...\"` is only allowed as the second argument of `assert_snapshot`",
                );
                error_expr(span)
            }
            K::Interp(parts) => self.interp_expr(parts, span),
            K::ConstAssert(a) => self.const_assert(a),
            K::AnnotationValue(a) => self.annotation_value(a),
            K::Bool(b) => mk(tir::ExprKind::Bool(*b), Ty::Bool, span),
            K::Unit => mk(tir::ExprKind::Unit, Ty::Unit, span),
            K::Name { name, args } if args.is_empty() => self.name(name),
            // A generic type path only means something as the left side of an associated call.
            K::Name { name, args: _ } => {
                self.diags.error(Code::TYPE_MISMATCH, span, format!("`{}` is a type, not a value", name.name));
                error_expr(span)
            }
            // `x.downcast<T>` is only meaningful when called; `call` handles the callee before reaching here.
            K::TypeArgs(..) if let Some(index) = self.field_index_expr(e) => index,
            K::TypeArgs(base, _) => {
                self.expr(base, None);
                self.diags.error(
                    Code::UNKNOWN_NAME,
                    span,
                    "type arguments on a member name are only allowed in a call, as in `x.downcast<T>()`",
                );
                error_expr(span)
            }
            K::Block(b) => {
                let (b, ty) = self.block(b, expect);
                mk(tir::ExprKind::Block(b), ty, span)
            }
            K::If { cond, then_block, else_expr } => self.if_expr(cond, then_block, else_expr.as_deref(), expect, span),
            K::While { cond, body } => self.while_expr(cond, body, None, span),
            K::WhileLet { pattern, scrutinee, body } => self.while_let(pattern, scrutinee, body, None, span),
            K::Loop(body) => self.loop_expr(body, None, expect, span),
            K::Labeled { label, body } => self.labeled_loop(label, body, expect, span),
            K::For { pattern, iter, mutable, body } => self.for_expr(pattern, iter, *mutable, body, None, span),
            K::Match(scrutinee, arms) => self.match_expr(scrutinee, arms, expect, span),
            K::AssertMatches { value, pattern, guard } => {
                self.assert_matches_expr(value, pattern, guard.as_deref(), span, expect)
            }
            K::Break { label, value } => self.jump(label.as_ref(), true, value.as_deref(), span),
            K::Continue(label) => self.jump(label.as_ref(), false, None, span),
            K::Return(value) => {
                let open = self.open_closure_return();
                // The declared return type still guides a constructor in an early return (for example
                // `Result.Err` needs its error side from `Result<_, DeError>`), but an open generic
                // closure binds its result from the value's own concrete type, not from the callee's
                // unresolved parameter.
                let hint = self.ret.clone();
                let value = value.as_ref().map(|operand| self.expr(operand, Some(&hint)));
                let ret = if open {
                    let value_ty = value.as_ref().map_or(Ty::Unit, |operand| operand.ty.clone());
                    if self.globals.ty_has_param(&value_ty) && self.globals.ty_has_param(&hint) {
                        // A constructor in the return position (for example `Result.Err`) takes its
                        // outer shape from the contextual result, but a still-open callee parameter in
                        // that shape is not evidence for the closure's result: leave it open for the
                        // tail or a later concrete exit to supply.
                        hint
                    } else {
                        self.bind_closure_return(&value_ty)
                    }
                } else {
                    hint
                };
                let value = match value {
                    Some(v) => {
                        if self.infer_returns {
                            self.returned.push(v.ty.clone());
                        }
                        let v = self.coerce_arg(v, &ret);
                        let origin_msg = format!("expected `{ret}` because of return type");
                        let origin = self.ret_span.map(|s| (s, origin_msg.as_str()));
                        Some(Box::new(self.expect_ty_from(v, &ret, origin)))
                    }
                    None => {
                        if self.infer_returns {
                            self.returned.push(Ty::Unit);
                        }
                        if !compatible(&Ty::Unit, &ret) {
                            let origin_msg = format!("expected `{ret}` because of return type");
                            let origin = self.ret_span.map(|s| (s, origin_msg.as_str()));
                            self.mismatch_with(span, &ret, &Ty::Unit, origin);
                        }
                        None
                    }
                };
                mk(tir::ExprKind::Return(value), Ty::Never, span)
            }
            K::Assign(lhs, rhs) => self.assign(lhs, rhs, span),
            K::CompoundAssign(op, lhs, rhs) => self.compound_assign(*op, lhs, rhs, span),
            K::Binary(op, l, r) => self.binary(*op, l, r, expect, span),
            K::Unary(op, operand) => self.unary(*op, operand, expect, span),
            K::Cast(operand, ty) => {
                let target = self.resolve(ty);
                let operand = self.expr(operand, None);
                if !can_cast(&operand.ty, &target) {
                    self.diags.error(
                        Code::TYPE_MISMATCH,
                        span,
                        format!("cannot convert `{}` to `{target}` with `as`", operand.ty),
                    );
                    return error_expr(span);
                }
                // A pair with a built-in `From` impl is that conversion (FR3); the others keep the cast.
                if lossless_from(&target, &operand.ty) {
                    return self.primitive_from_value(target, operand, span);
                }
                mk(tir::ExprKind::Cast(Box::new(operand)), target, span)
            }
            K::Call(callee, args) => self.call(callee, args, span, expect),
            K::Index(base, index) => self.index(base, index, span),
            K::Array(elems) => self.array(elems, expect, span),
            K::ArrayRepeat(value, count) => {
                let elem_expect = match expect {
                    Some(Ty::Array(t, _)) => Some(&**t),
                    _ => None,
                };
                let value = self.expr(value, elem_expect);
                let Some(n) = self.globals.eval_array_len(count, &self.subst, self.module, self.diags) else {
                    return error_expr(span);
                };
                let ty = Ty::Array(Box::new(value.ty.clone()), n);
                mk(tir::ExprKind::ArrayRepeat(Box::new(value), n), ty, span)
            }
            K::Field(base, name) => self.field(base, name, expect, span),
            K::DynField(base, name) => self.dyn_field(base, name, expect, span),
            K::TupleField(base, index, index_span) => {
                let base = self.expr(base, None);
                let base = self.auto_deref(base);
                let ty = match &base.ty {
                    Ty::Tuple(elems) if (*index as usize) < elems.len() => elems[*index as usize].clone(),
                    Ty::Error => return error_expr(span),
                    other => {
                        self.diags.error(
                            Code::UNKNOWN_NAME,
                            *index_span,
                            format!("no field `{index}` on type `{other}`"),
                        );
                        return error_expr(span);
                    }
                };
                mk(tir::ExprKind::Field(Box::new(base), *index as usize), ty, span)
            }
            K::Tuple(elems) => {
                let expects: Vec<Option<Ty>> = match expect {
                    Some(Ty::Tuple(ts)) if ts.len() == elems.len() => ts.iter().cloned().map(Some).collect(),
                    _ => vec![None; elems.len()],
                };
                let checked: Vec<tir::Expr> = elems
                    .iter()
                    .zip(&expects)
                    .map(|(e, t)| {
                        let v = self.expr(e, t.as_ref());
                        match t {
                            Some(want) => self.coerce_arg(v, want),
                            None => v,
                        }
                    })
                    .collect();
                let ty = Ty::Tuple(checked.iter().map(|e| e.ty.clone()).collect());
                mk(tir::ExprKind::Tuple(checked), ty, span)
            }
            K::StructLit(path, type_args, fields, base) => {
                self.struct_literal(path, type_args.as_ref(), fields, base.as_deref(), expect, span)
            }
            K::ReflectLit { ty, name, fields } => self.reflect_variant_literal(ty, name, fields, span),
            K::Target(name) => self.target_value(name, span, expect),
            K::TargetStruct(fields, base) => self.target_struct(fields, base.as_deref(), span, expect),
            K::IfLet { pattern, scrutinee, then_block, else_expr } => {
                self.if_let(pattern, scrutinee, then_block, else_expr.as_deref(), expect, span)
            }
            K::Range { lo, hi, inclusive } => self.range_expr(lo, hi, *inclusive, expect, span),
            K::OrElse(value, default) => self.orelse(value, default, span),
            K::Try(inner) => self.try_expr(inner, span),
            K::SelfValue => match self.self_local {
                Some(id) => mk(tir::ExprKind::Local(id), self.locals[id.0].ty.clone(), span),
                None => {
                    if let Some(e) = self.capture_name("self", span) {
                        return e;
                    }
                    self.diags.error(
                        Code::UNKNOWN_NAME,
                        span,
                        "`self` is only available in a method with a `self` parameter",
                    );
                    error_expr(span)
                }
            },
            K::Closure { params, ret, body } => self.closure(params, ret.as_ref(), body, expect, span),
            K::UnsafeBlock(b) => {
                self.unsafe_depth += 1;
                let (b, ty) = self.block(b, expect);
                self.unsafe_depth -= 1;
                mk(tir::ExprKind::Block(b), ty, span)
            }
        }
    }
}
