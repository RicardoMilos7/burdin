//! Shape and element validation at the safe SIMD intrinsic boundary.

use super::{FnCx, error_expr, mk};
use carrot_diag::{Code, Span};
use carrot_syntax::ast;
use carrot_tir::{self as tir, Builtin, SimdOp, Ty};

impl FnCx<'_> {
    pub(super) fn simd_call(&mut self, op: SimdOp, args: &[ast::Arg], span: Span, expect: Option<&Ty>) -> tir::Expr {
        if args.len() != op.arity() {
            self.diags.error(Code::ARG_COUNT, span, format!("SIMD operation requires {} arguments", op.arity()));
            return self.args_then_error(args, span);
        }
        let mut values = Vec::new();
        for arg in args {
            values.push(self.expr(&arg.expr, None));
        }
        let input = if op == SimdOp::Select { &values[1].ty } else { &values[0].ty };
        let Ty::Array(elem, n) = input else {
            self.diags
                .error(Code::TYPE_MISMATCH, span, "SIMD operations require fixed-size arrays")
                .label(span, "expected an array of primitive lanes");
            return error_expr(span);
        };
        // Symbolic array lengths have their high bits set; they are checked again at instantiation.
        if (*n < 1 << 62 && (!n.is_power_of_two() || *n > 64)) || !op.accepts(elem) {
            self.diags.error(Code::TYPE_MISMATCH, span,
                format!("invalid SIMD operand `{input}`: SIMD1 requires 1, 2, 4, 8, 16, 32, or 64 supported primitive lanes"))
                .label(span, "unsupported SIMD shape or element type");
            return error_expr(span);
        }
        for (i, v) in values.iter().enumerate() {
            let wanted = if op == SimdOp::Select && i == 0 { Ty::Array(Box::new(Ty::Bool), *n) } else { input.clone() };
            if v.ty != wanted && !matches!(v.ty, Ty::Error) {
                self.diags
                    .error(Code::TYPE_MISMATCH, v.span, format!("expected `{wanted}`, found `{}`", v.ty))
                    .label(v.span, "SIMD operands must have matching lanes");
            }
        }
        let ret = if op == SimdOp::Cast {
            match expect {
                Some(Ty::Array(to, m)) if m == n && SimdOp::Cast.accepts(to) => expect.unwrap().clone(),
                _ => {
                    self.diags
                        .error(
                            Code::TYPE_MISMATCH,
                            span,
                            "SIMD cast requires an expected array with the same lane count",
                        )
                        .label(span, "specify a supported destination element type");
                    return error_expr(span);
                }
            }
        } else if op.comparison() {
            Ty::Array(Box::new(Ty::Bool), *n)
        } else if op.reduction() {
            *elem.clone()
        } else {
            input.clone()
        };
        mk(tir::ExprKind::Builtin(Builtin::Simd(op), values), ret, span)
    }
}
