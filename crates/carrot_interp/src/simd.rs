//! Lane-by-lane portable SIMD semantics, including ordered floating reductions.

use crate::interp::{Fault, Interp, Mode, R};
use crate::value::Value;
use carrot_diag::Span;
use carrot_tir::{Expr, FloatTy, SimdOp, Ty};

impl<'p> Interp<'p, '_> {
    pub(crate) fn simd(&mut self, op: SimdOp, args: &'p [Expr], ty: &Ty, span: Span) -> R<Value> {
        use SimdOp::*;
        let values = args.iter().map(|e| self.eval(e, Mode::Use)).collect::<R<Vec<_>>>()?;
        let lanes = values.iter().map(|v| v.elems()).collect::<Vec<_>>();
        let Ty::Array(elem, _) = (if op == Select { &args[1].ty } else { &args[0].ty }) else {
            return Err(Fault::Internal("invalid SIMD input".into(), span).into());
        };
        if op.reduction() {
            let verb = match op {
                Sum => Add,
                Product => Mul,
                MinReduce => Min,
                MaxReduce => Max,
                AndReduce => And,
                OrReduce => Or,
                XorReduce => Xor,
                _ => unreachable!(),
            };
            let mut out = lanes[0][0].clone();
            for next in &lanes[0][1..] {
                out = lane(verb, &out, next, next, elem, span)?;
            }
            return Ok(out);
        }
        let mut out = Vec::with_capacity(lanes[0].len());
        for i in 0..lanes[0].len() {
            let x = &lanes[0][i];
            let y = &lanes.get(1).unwrap_or(&lanes[0])[i];
            let z = &lanes.get(2).unwrap_or(&lanes[0])[i];
            out.push(match op {
                Validate => x.clone(),
                Reverse => lanes[0][lanes[0].len() - 1 - i].clone(),
                Select => {
                    if x.bool() {
                        y.clone()
                    } else {
                        z.clone()
                    }
                }
                Cast => {
                    let Ty::Array(to, _) = ty else { unreachable!() };
                    // Convert directly to f32, avoiding a possible integer -> f64 -> f32 double rounding.
                    if matches!(**elem, Ty::Int(_)) && **to == Ty::Float(FloatTy::F32) {
                        Value::Float((x.int() as f32) as f64)
                    } else {
                        self.cast(x.clone(), elem, to, span)?
                    }
                }
                _ => lane(op, x, y, z, elem, span)?,
            });
        }
        Ok(Value::Array(out))
    }
}

fn lane(op: SimdOp, x: &Value, y: &Value, z: &Value, ty: &Ty, span: Span) -> R<Value> {
    use SimdOp::*;
    if let Ty::Int(t) = ty {
        let a = x.int();
        let b = y.int();
        if op.comparison() {
            return Ok(Value::Bool(match op {
                Eq => a == b,
                Ne => a != b,
                Lt => a < b,
                Le => a <= b,
                Gt => a > b,
                Ge => a >= b,
                _ => unreachable!(),
            }));
        }
        if matches!(op, Div | Rem) && b == 0 {
            return Err(Fault::Panic("SIMD integer division by zero".into(), span).into());
        }
        let n = match op {
            Add => a + b,
            Sub => a - b,
            Mul => a.wrapping_mul(b),
            Div => a / b,
            Rem => a % b,
            Neg => -a,
            And => a & b,
            Or => a | b,
            Xor => a ^ b,
            Not => !a,
            Shl => a << (b & i128::from(t.bits() - 1)),
            Shr => a >> (b & i128::from(t.bits() - 1)),
            Min => a.min(b),
            Max => a.max(b),
            Abs => a.abs(),
            SaturatingAdd => (a + b).clamp(t.min(), t.max()),
            SaturatingSub => (a - b).clamp(t.min(), t.max()),
            _ => return Err(Fault::Internal(format!("invalid integer SIMD {op:?}"), span).into()),
        };
        // All supported lanes are <=64 bits, so intermediates fit in i128 (except u64 multiplication).
        let mask = (1i128 << t.bits()) - 1;
        let mut n = n & mask;
        if t.signed() && n > t.max() {
            n -= 1i128 << t.bits();
        }
        return Ok(Value::Int(n));
    }
    if *ty == Ty::Bool {
        let a = x.bool();
        let b = y.bool();
        return Ok(Value::Bool(match op {
            And => a & b,
            Or => a | b,
            Xor => a ^ b,
            Not => !a,
            _ => return Err(Fault::Internal("invalid mask operation".into(), span).into()),
        }));
    }
    let a = x.float();
    let b = y.float();
    let c = z.float();
    if op.comparison() {
        return Ok(Value::Bool(match op {
            Eq => a == b,
            Ne => a != b,
            Lt => a < b,
            Le => a <= b,
            Gt => a > b,
            Ge => a >= b,
            _ => unreachable!(),
        }));
    }
    let single = *ty == Ty::Float(FloatTy::F32);
    let n = match op {
        Add if single => ((a as f32) + (b as f32)) as f64,
        Sub if single => ((a as f32) - (b as f32)) as f64,
        Mul if single => ((a as f32) * (b as f32)) as f64,
        Div if single => ((a as f32) / (b as f32)) as f64,
        Add => a + b,
        Sub => a - b,
        Mul => a * b,
        Div => a / b,
        Neg => -a,
        Abs => a.abs(),
        Min | Max => float_minmax(a, b, op == Min),
        Sqrt if single => (a as f32).sqrt() as f64,
        Sqrt => a.sqrt(),
        MulAdd if single => (a as f32).mul_add(b as f32, c as f32) as f64,
        MulAdd => a.mul_add(b, c),
        Floor => a.floor(),
        Ceil => a.ceil(),
        Round => a.round(),
        Trunc => a.trunc(),
        _ => return Err(Fault::Internal(format!("invalid float SIMD {op:?}"), span).into()),
    };
    Ok(Value::Float(if single { (n as f32) as f64 } else { n }))
}

fn float_minmax(a: f64, b: f64, min: bool) -> f64 {
    if a.is_nan() {
        return b;
    }
    if b.is_nan() {
        return a;
    }
    if a == 0.0 && b == 0.0 {
        let negative = if min {
            a.is_sign_negative() || b.is_sign_negative()
        } else {
            a.is_sign_negative() && b.is_sign_negative()
        };
        return if negative { -0.0 } else { 0.0 };
    }
    if min { a.min(b) } else { a.max(b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeros_and_nan_have_explicit_minmax_semantics() {
        assert_eq!(float_minmax(0.0, -0.0, true).to_bits(), (-0.0f64).to_bits());
        assert_eq!(float_minmax(-0.0, 0.0, false).to_bits(), 0.0f64.to_bits());
        assert_eq!(float_minmax(f64::NAN, 4.0, true), 4.0);
        assert!(float_minmax(f64::NAN, f64::NAN, false).is_nan());
    }
}
