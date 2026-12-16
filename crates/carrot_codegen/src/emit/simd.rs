//! Real LLVM vector IR behind the ordinary scalar-aligned aggregate ABI (SIMD1).

use super::{Codegen, GenResult, Mode, llvm_err};
use carrot_diag::Span;
use carrot_tir::{Expr, SimdOp, Ty};
use inkwell::llvm_sys::{LLVMIntPredicate, LLVMRealPredicate, core::*};
use inkwell::types::AsTypeRef;
use inkwell::values::{AsValueRef, BasicValueEnum, VectorValue};

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    fn simd_vector(&mut self, e: &'a Expr) -> GenResult<VectorValue<'ctx>> {
        let a = self.expr_mode(e, Mode::Use)?.ok_or("SIMD array has no value")?.into_array_value();
        let Ty::Array(elem, n) = &e.ty else { return Err("invalid SIMD input".into()) };
        let et = self.llvm_ty(elem).ok_or("invalid SIMD element")?;
        let vt = match et {
            inkwell::types::BasicTypeEnum::IntType(t) => t.vec_type(*n as u32),
            inkwell::types::BasicTypeEnum::FloatType(t) => t.vec_type(*n as u32),
            _ => return Err("invalid SIMD element".into()),
        };
        let mut v = vt.get_undef();
        for i in 0..*n as u32 {
            let x = self.builder.build_extract_value(a, i, "simd.lane").map_err(llvm_err)?;
            v = self
                .builder
                .build_insert_element(v, x, self.cx.i32_type().const_int(i.into(), false), "simd.pack")
                .map_err(llvm_err)?;
        }
        Ok(v)
    }

    pub(super) fn simd(
        &mut self,
        op: SimdOp,
        args: &'a [Expr],
        ty: &Ty,
        span: Span,
    ) -> GenResult<BasicValueEnum<'ctx>> {
        use SimdOp::*;
        let vectors = args.iter().map(|e| self.simd_vector(e)).collect::<GenResult<Vec<_>>>()?;
        let input = if op == Select { &args[1].ty } else { &args[0].ty };
        let Ty::Array(elem, n) = input else { return Err("invalid SIMD input".into()) };
        let float = matches!(**elem, Ty::Float(_));
        let signed = matches!(**elem, Ty::Int(i) if i.signed());
        let a = vectors[0];
        let b = vectors.get(1).copied().unwrap_or(a);
        let intrinsic = |cg: &mut Self, name: &str, vs: &[BasicValueEnum<'ctx>]| {
            cg.intrinsic_call(name, &[a.get_type().into()], &vs.iter().map(|v| (*v).into()).collect::<Vec<_>>())
        };
        if op.reduction() {
            let name = match op {
                Sum => "add",
                Product => "mul",
                MinReduce if signed => "smin",
                MinReduce => "umin",
                MaxReduce if signed => "smax",
                MaxReduce => "umax",
                AndReduce => "and",
                OrReduce => "or",
                XorReduce => "xor",
                _ => unreachable!(),
            };
            if !float {
                return intrinsic(self, &format!("llvm.vector.reduce.{name}"), &[a.into()]);
            }
            // Deliberately ordered: never use reassociating floating reductions (SIMD4).
            let mut out = self
                .builder
                .build_extract_element(a, self.cx.i32_type().const_zero(), "simd.fold")
                .map_err(llvm_err)?;
            for i in 1..*n {
                let next = self
                    .builder
                    .build_extract_element(a, self.cx.i32_type().const_int(i, false), "simd.next")
                    .map_err(llvm_err)?;
                out = if matches!(op, MinReduce | MaxReduce) {
                    self.simd_float_minmax(out, next, op == MinReduce)?
                } else {
                    let x = out.into_float_value();
                    let y = next.into_float_value();
                    if op == Sum {
                        self.builder.build_float_add(x, y, "simd.sum")
                    } else {
                        self.builder.build_float_mul(x, y, "simd.product")
                    }
                    .map_err(llvm_err)?
                    .into()
                };
            }
            return Ok(out);
        }
        let result: BasicValueEnum<'ctx> = match op {
            Validate => a.into(),
            Sqrt | MulAdd | Floor | Ceil | Round | Trunc => {
                let name = match op {
                    Sqrt => "sqrt",
                    MulAdd => "fma",
                    Floor => "floor",
                    Ceil => "ceil",
                    Round => "round",
                    Trunc => "trunc",
                    _ => unreachable!(),
                };
                intrinsic(self, &format!("llvm.{name}"), &vectors.iter().map(|v| (*v).into()).collect::<Vec<_>>())?
            }
            SaturatingAdd | SaturatingSub => {
                let sign = if signed { "s" } else { "u" };
                let verb = if op == SaturatingAdd { "add" } else { "sub" };
                intrinsic(self, &format!("llvm.{sign}{verb}.sat"), &[a.into(), b.into()])?
            }
            Abs if float => intrinsic(self, "llvm.fabs", &[a.into()])?,
            Abs => {
                if signed {
                    self.intrinsic_call(
                        "llvm.abs",
                        &[a.get_type().into()],
                        &[a.into(), self.cx.bool_type().const_zero().into()],
                    )?
                } else {
                    a.into()
                }
            }
            Min | Max if float => self.simd_float_minmax(a.into(), b.into(), op == Min)?,
            Min | Max => {
                let sign = if signed { "s" } else { "u" };
                let verb = if op == Min { "min" } else { "max" };
                intrinsic(self, &format!("llvm.{sign}{verb}"), &[a.into(), b.into()])?
            }
            Reverse => {
                let indices = (0..*n).rev().map(|i| self.cx.i32_type().const_int(i, false)).collect::<Vec<_>>();
                let mask = inkwell::types::VectorType::const_vector(&indices);
                self.builder.build_shuffle_vector(a, a, mask, "simd.reverse").map_err(llvm_err)?.into()
            }
            Cast => return self.simd_cast(a, elem, ty),
            _ => {
                let mut rhs = b.as_value_ref();
                if matches!(op, Div | Rem) && !float {
                    // No zero divisor or signed MIN/-1 is ever handed to LLVM's poison-producing division.
                    let Ty::Int(it) = **elem else { unreachable!() };
                    let et = self.llvm_ty(elem).unwrap().into_int_type();
                    let mut safe = b;
                    for i in 0..*n {
                        let index = self.cx.i32_type().const_int(i, false);
                        let x =
                            self.builder.build_extract_element(a, index, "div.x").map_err(llvm_err)?.into_int_value();
                        let y =
                            self.builder.build_extract_element(b, index, "div.y").map_err(llvm_err)?.into_int_value();
                        let nz = self
                            .builder
                            .build_int_compare(inkwell::IntPredicate::NE, y, et.const_zero(), "div.nonzero")
                            .map_err(llvm_err)?;
                        self.check(nz, "SIMD integer division by zero", span)?;
                        if signed {
                            let min = self
                                .builder
                                .build_int_compare(
                                    inkwell::IntPredicate::EQ,
                                    x,
                                    et.const_int(it.min() as u64, true),
                                    "div.min",
                                )
                                .map_err(llvm_err)?;
                            let minus_one = self
                                .builder
                                .build_int_compare(inkwell::IntPredicate::EQ, y, et.const_all_ones(), "div.minus_one")
                                .map_err(llvm_err)?;
                            let overflow = self.builder.build_and(min, minus_one, "div.wrap").map_err(llvm_err)?;
                            let y = self
                                .builder
                                .build_select(overflow, et.const_int(1, false), y, "div.safe")
                                .map_err(llvm_err)?;
                            safe = self
                                .builder
                                .build_insert_element(safe, y, index, "div.safe.vector")
                                .map_err(llvm_err)?;
                        }
                    }
                    rhs = safe.as_value_ref();
                }
                // SAFETY: sema checked the operand shape and operation domain. All operands belong to this
                // context. Division is guarded above and shift counts are masked below, avoiding LLVM poison.
                unsafe {
                    let builder = self.builder.as_mut_ptr();
                    let lhs = a.as_value_ref();
                    let name = c"simd".as_ptr();
                    let raw = match op {
                        Add if float => LLVMBuildFAdd(builder, lhs, rhs, name),
                        Sub if float => LLVMBuildFSub(builder, lhs, rhs, name),
                        Mul if float => LLVMBuildFMul(builder, lhs, rhs, name),
                        Div if float => LLVMBuildFDiv(builder, lhs, rhs, name),
                        Add => LLVMBuildAdd(builder, lhs, rhs, name),
                        Sub => LLVMBuildSub(builder, lhs, rhs, name),
                        Mul => LLVMBuildMul(builder, lhs, rhs, name),
                        Div if signed => LLVMBuildSDiv(builder, lhs, rhs, name),
                        Div => LLVMBuildUDiv(builder, lhs, rhs, name),
                        Rem if signed => LLVMBuildSRem(builder, lhs, rhs, name),
                        Rem => LLVMBuildURem(builder, lhs, rhs, name),
                        Neg if float => LLVMBuildFNeg(builder, lhs, name),
                        Neg => LLVMBuildNeg(builder, lhs, name),
                        And => LLVMBuildAnd(builder, lhs, rhs, name),
                        Or => LLVMBuildOr(builder, lhs, rhs, name),
                        Xor => LLVMBuildXor(builder, lhs, rhs, name),
                        Not => LLVMBuildNot(builder, lhs, name),
                        Select => LLVMBuildSelect(builder, lhs, rhs, vectors[2].as_value_ref(), name),
                        Shl | Shr => {
                            let Ty::Int(it) = **elem else { unreachable!() };
                            let et = self.llvm_ty(elem).unwrap().into_int_type();
                            let mut mask =
                                vec![et.const_int((it.bits() - 1).into(), false).as_value_ref(); *n as usize];
                            let mask = LLVMConstVector(mask.as_mut_ptr(), *n as u32);
                            let count = LLVMBuildAnd(builder, rhs, mask, c"simd.shift.count".as_ptr());
                            if op == Shl {
                                LLVMBuildShl(builder, lhs, count, name)
                            } else if signed {
                                LLVMBuildAShr(builder, lhs, count, name)
                            } else {
                                LLVMBuildLShr(builder, lhs, count, name)
                            }
                        }
                        Eq | Ne | Lt | Le | Gt | Ge if float => {
                            let pred = match op {
                                Eq => LLVMRealPredicate::LLVMRealOEQ,
                                Ne => LLVMRealPredicate::LLVMRealUNE,
                                Lt => LLVMRealPredicate::LLVMRealOLT,
                                Le => LLVMRealPredicate::LLVMRealOLE,
                                Gt => LLVMRealPredicate::LLVMRealOGT,
                                Ge => LLVMRealPredicate::LLVMRealOGE,
                                _ => unreachable!(),
                            };
                            LLVMBuildFCmp(builder, pred, lhs, rhs, name)
                        }
                        Eq | Ne | Lt | Le | Gt | Ge => {
                            use LLVMIntPredicate::*;
                            let pred = match (op, signed) {
                                (Eq, _) => LLVMIntEQ,
                                (Ne, _) => LLVMIntNE,
                                (Lt, true) => LLVMIntSLT,
                                (Le, true) => LLVMIntSLE,
                                (Gt, true) => LLVMIntSGT,
                                (Ge, true) => LLVMIntSGE,
                                (Lt, false) => LLVMIntULT,
                                (Le, false) => LLVMIntULE,
                                (Gt, false) => LLVMIntUGT,
                                (Ge, false) => LLVMIntUGE,
                                _ => unreachable!(),
                            };
                            LLVMBuildICmp(builder, pred, lhs, rhs, name)
                        }
                        _ => return Err(format!("unhandled SIMD operation {op:?}")),
                    };
                    BasicValueEnum::new(raw)
                }
            }
        };
        self.simd_array(result.into_vector_value(), ty)
    }

    fn simd_array(&mut self, v: VectorValue<'ctx>, ty: &Ty) -> GenResult<BasicValueEnum<'ctx>> {
        let Ty::Array(_, n) = ty else { return Err("SIMD output is not an array".into()) };
        let mut out = self.llvm_ty(ty).unwrap().into_array_type().get_undef();
        for i in 0..*n as u32 {
            let lane = self
                .builder
                .build_extract_element(v, self.cx.i32_type().const_int(i.into(), false), "simd.unpack")
                .map_err(llvm_err)?;
            out = self.builder.build_insert_value(out, lane, i, "simd.array").map_err(llvm_err)?.into_array_value();
        }
        Ok(out.into())
    }

    fn simd_float_minmax(
        &mut self,
        a: BasicValueEnum<'ctx>,
        b: BasicValueEnum<'ctx>,
        min: bool,
    ) -> GenResult<BasicValueEnum<'ctx>> {
        let v = self.intrinsic_call(
            if min { "llvm.minimum" } else { "llvm.maximum" },
            &[a.get_type()],
            &[a.into(), b.into()],
        )?;
        // minimum/maximum settle signed-zero ties; explicitly discard a single NaN.
        // SAFETY: a and b are same-shaped floating scalars or vectors in this context.
        unsafe {
            let builder = self.builder.as_mut_ptr();
            let an = LLVMBuildFCmp(
                builder,
                LLVMRealPredicate::LLVMRealUNO,
                a.as_value_ref(),
                a.as_value_ref(),
                c"simd.nan".as_ptr(),
            );
            let bn = LLVMBuildFCmp(
                builder,
                LLVMRealPredicate::LLVMRealUNO,
                b.as_value_ref(),
                b.as_value_ref(),
                c"simd.nan".as_ptr(),
            );
            let v = LLVMBuildSelect(builder, an, b.as_value_ref(), v.as_value_ref(), c"simd.minnum".as_ptr());
            Ok(BasicValueEnum::new(LLVMBuildSelect(builder, bn, a.as_value_ref(), v, c"simd.minnum".as_ptr())))
        }
    }

    fn simd_cast(&mut self, a: VectorValue<'ctx>, from: &Ty, to: &Ty) -> GenResult<BasicValueEnum<'ctx>> {
        let Ty::Array(elem, n) = to else { return Err("invalid SIMD cast".into()) };
        let et = self.llvm_ty(elem).unwrap();
        let vt = match et {
            inkwell::types::BasicTypeEnum::IntType(t) => t.vec_type(*n as u32),
            inkwell::types::BasicTypeEnum::FloatType(t) => t.vec_type(*n as u32),
            _ => return Err("invalid SIMD cast element".into()),
        };
        if from == elem.as_ref() {
            return self.simd_array(a, to);
        }
        if matches!(from, Ty::Float(_)) && matches!(**elem, Ty::Int(_)) {
            let name = if matches!(**elem, Ty::Int(i) if i.signed()) { "llvm.fptosi.sat" } else { "llvm.fptoui.sat" };
            let v = self.intrinsic_call(name, &[vt.into(), a.get_type().into()], &[a.into()])?;
            return self.simd_array(v.into_vector_value(), to);
        }
        // SAFETY: sema restricts both types to supported primitive elements with identical lane counts.
        let raw = unsafe {
            let builder = self.builder.as_mut_ptr();
            let value = a.as_value_ref();
            let dest = vt.as_type_ref();
            let name = c"simd.cast".as_ptr();
            match (from, elem.as_ref()) {
                (Ty::Int(i), Ty::Int(j)) if i.bits() == j.bits() => value,
                (Ty::Int(i), Ty::Int(j)) if i.bits() > j.bits() => LLVMBuildTrunc(builder, value, dest, name),
                (Ty::Int(i), Ty::Int(_)) if i.signed() => LLVMBuildSExt(builder, value, dest, name),
                (Ty::Int(_), Ty::Int(_)) => LLVMBuildZExt(builder, value, dest, name),
                (Ty::Int(i), Ty::Float(_)) if i.signed() => LLVMBuildSIToFP(builder, value, dest, name),
                (Ty::Int(_), Ty::Float(_)) => LLVMBuildUIToFP(builder, value, dest, name),
                (Ty::Float(carrot_tir::FloatTy::F32), Ty::Float(_)) => LLVMBuildFPExt(builder, value, dest, name),
                (Ty::Float(_), Ty::Float(_)) => LLVMBuildFPTrunc(builder, value, dest, name),
                _ => return Err("invalid SIMD cast".into()),
            }
        };
        // SAFETY: the raw value above is a vector in this context and lives as long as it.
        self.simd_array(unsafe { BasicValueEnum::new(raw) }.into_vector_value(), to)
    }
}
