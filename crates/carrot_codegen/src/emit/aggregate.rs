//! Building aggregates: repeated arrays, structs, tuples, and enum variants.

use super::{Codegen, GenResult, Mode, llvm_err, undef};
use carrot_tir::{self as tir, Ty};
use inkwell::IntPredicate;
use inkwell::llvm_sys::core::LLVMIsConstant;
use inkwell::types::BasicTypeEnum;
use inkwell::values::{AggregateValueEnum, ArrayValue, AsValueRef, BasicValue, BasicValueEnum, PointerValue};

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    pub(super) fn repeat(
        &mut self,
        v: BasicValueEnum<'ctx>,
        elem_t: BasicTypeEnum<'ctx>,
        array_t: BasicTypeEnum<'ctx>,
        n: u64,
    ) -> GenResult<BasicValueEnum<'ctx>> {
        let slot = self.alloca(array_t, "repeat")?;
        let counter = self.alloca(self.usize_ty.into(), "repeat.i")?;
        self.builder.build_store(counter, self.usize_ty.const_zero()).map_err(llvm_err)?;
        let header = self.new_block("repeat.cond");
        let body = self.new_block("repeat.body");
        let exit = self.new_block("repeat.end");
        self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
        self.builder.position_at_end(header);
        let i = self.builder.build_load(self.usize_ty, counter, "").map_err(llvm_err)?.into_int_value();
        let n_v = self.usize_ty.const_int(n, false);
        let go = self.builder.build_int_compare(IntPredicate::ULT, i, n_v, "").map_err(llvm_err)?;
        self.builder.build_conditional_branch(go, body, exit).map_err(llvm_err)?;
        self.builder.position_at_end(body);
        // SAFETY (LLVM): i < n.
        let ptr = unsafe { self.builder.build_in_bounds_gep(elem_t, slot, &[i], "") }.map_err(llvm_err)?;
        self.builder.build_store(ptr, v).map_err(llvm_err)?;
        let next = self.builder.build_int_add(i, self.usize_ty.const_int(1, false), "").map_err(llvm_err)?;
        self.builder.build_store(counter, next).map_err(llvm_err)?;
        self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
        self.builder.position_at_end(exit);
        self.builder.build_load(array_t, slot, "").map_err(llvm_err)
    }

    /// A value the runtime helpers built as the `{ ptr, len, cap }` words of a list, brought to the LLVM type of
    /// the `List` struct in `std` (which also has the allocator after the words). The bytes are the same.
    pub(super) fn conform(&mut self, v: BasicValueEnum<'ctx>, ty: &Ty) -> GenResult<BasicValueEnum<'ctx>> {
        let Some(t) = self.llvm_ty(ty) else { return Ok(v) };
        if v.get_type() == t {
            return Ok(v);
        }
        let slot = self.alloca(t, "conform")?;
        self.builder.build_store(slot, t.const_zero()).map_err(llvm_err)?;
        self.builder.build_store(slot, v).map_err(llvm_err)?;
        self.builder.build_load(t, slot, "").map_err(llvm_err)
    }

    pub(super) fn conform_opt(
        &mut self,
        v: Option<BasicValueEnum<'ctx>>,
        ty: &Ty,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        match v {
            Some(v) if self.is_seq_struct(ty) => Ok(Some(self.conform(v, ty)?)),
            other => Ok(other),
        }
    }

    /// Stores a value in a fresh stack slot and returns its address (`None` for types without a value).
    pub(super) fn spill(&mut self, v: Option<BasicValueEnum<'ctx>>, ty: &Ty) -> GenResult<Option<PointerValue<'ctx>>> {
        let Some(t) = self.llvm_ty(ty) else { return Ok(None) };
        let slot = self.alloca(t, "tmp")?;
        let v = self.need(v, ty);
        self.builder.build_store(slot, v).map_err(llvm_err)?;
        Ok(Some(slot))
    }

    /// A tuple or struct value from field indices and values (in evaluation order).
    pub(super) fn product(
        &mut self,
        fields: &[(usize, &'a tir::Expr)],
        ty: &Ty,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        if let Ty::Struct(a) = ty
            && (self.program.structs[a.id].is_union || self.program.structs[a.id].packed.is_some())
        {
            let t = self.storage_ty(ty);
            let slot = self.alloca(t, "c.record")?;
            self.builder.build_store(slot, t.const_zero()).map_err(llvm_err)?;
            for (index, expr) in fields {
                let value = self.expr_mode(expr, Mode::Move)?;
                let value = self.need(value, &expr.ty);
                let offset = self.member_offset(ty, *index);
                // SAFETY: the member is within the record allocation.
                let ptr = unsafe {
                    self.builder.build_in_bounds_gep(
                        self.cx.i8_type(),
                        slot,
                        &[self.usize_ty.const_int(offset, false)],
                        "c.member",
                    )
                }
                .map_err(llvm_err)?;
                self.builder.build_store(ptr, value).map_err(llvm_err)?.set_alignment(1).map_err(|e| e.to_string())?;
            }
            return Ok(Some(self.builder.build_load(t, slot, "c.record").map_err(llvm_err)?));
        }
        let mut values = Vec::new();
        for (i, e) in fields {
            let v = self.expr_mode(e, Mode::Move)?;
            values.push((*i, v, &e.ty));
        }
        let Some(t) = self.llvm_ty(ty) else { return Ok(None) };
        let mut slots = Vec::new();
        for (i, v, fty) in values {
            if self.llvm_ty(fty).is_some() {
                slots.push((i as u32, self.need(v, fty)));
            }
        }
        Ok(Some(self.build_aggregate(t, &slots)?))
    }

    /// An array or struct value of type `t` with `slots` (index, value) filled in and the other slots `undef`.
    ///
    /// The constant slots go into one constant built in a single step, and only the others are inserted. Inserting
    /// constants one at a time would make LLVM fold each `insertvalue` into a new uniqued constant of the whole
    /// aggregate, which costs memory and time quadratic in its length (issue #1156).
    pub(super) fn build_aggregate(
        &mut self,
        t: BasicTypeEnum<'ctx>,
        slots: &[(u32, BasicValueEnum<'ctx>)],
    ) -> GenResult<BasicValueEnum<'ctx>> {
        // SAFETY: every slot holds a valid LLVM value.
        let is_const = |v: &BasicValueEnum<'ctx>| unsafe { LLVMIsConstant(v.as_value_ref()) != 0 };
        let mut base = match t {
            BasicTypeEnum::ArrayType(at) => {
                let elem = at.get_element_type();
                let mut elems = vec![undef(elem); at.len() as usize];
                for (i, v) in slots.iter().filter(|(_, v)| is_const(v)) {
                    elems[*i as usize] = *v;
                }
                // SAFETY: every element has the array's element type.
                unsafe { ArrayValue::new_const_array(&elem, &elems) }.into()
            }
            BasicTypeEnum::StructType(st) => {
                let mut fields: Vec<BasicValueEnum<'ctx>> = st.get_field_types().into_iter().map(undef).collect();
                for (i, v) in slots.iter().filter(|(_, v)| is_const(v)) {
                    fields[*i as usize] = *v;
                }
                st.const_named_struct(&fields).into()
            }
            _ => undef(t),
        };
        for (i, v) in slots.iter().filter(|(_, v)| !is_const(v)) {
            let agg: AggregateValueEnum<'ctx> = match base {
                BasicValueEnum::ArrayValue(a) => a.into(),
                BasicValueEnum::StructValue(s) => s.into(),
                _ => unreachable!("an aggregate literal has an array or struct type"),
            };
            base = self.builder.build_insert_value(agg, *v, *i, "").map_err(llvm_err)?.as_basic_value_enum();
        }
        Ok(base)
    }

    pub(super) fn variant(
        &mut self,
        index: usize,
        fields: &'a [(usize, tir::Expr)],
        ty: &Ty,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        if let Ty::Struct(a) = ty
            && (self.program.structs[a.id].is_union || self.program.structs[a.id].packed.is_some())
        {
            let t = self.storage_ty(ty);
            let slot = self.alloca(t, "c.record")?;
            self.builder.build_store(slot, t.const_zero()).map_err(llvm_err)?;
            for (index, expr) in fields {
                let value = self.expr_mode(expr, Mode::Move)?;
                let value = self.need(value, &expr.ty);
                let offset = self.member_offset(ty, *index);
                // SAFETY: the member is within the record allocation.
                let ptr = unsafe {
                    self.builder.build_in_bounds_gep(
                        self.cx.i8_type(),
                        slot,
                        &[self.usize_ty.const_int(offset, false)],
                        "c.member",
                    )
                }
                .map_err(llvm_err)?;
                self.builder.build_store(ptr, value).map_err(llvm_err)?.set_alignment(1).map_err(|e| e.to_string())?;
            }
            return Ok(Some(self.builder.build_load(t, slot, "c.record").map_err(llvm_err)?));
        }
        let mut values = Vec::new();
        for (i, e) in fields {
            let v = self.expr_mode(e, Mode::Move)?;
            values.push((*i, v, e.ty.clone()));
        }
        Ok(Some(self.build_variant(ty, index, values)?))
    }

    /// A value of the enum type `ty`: variant `index`, with its fields' values. A field whose type has no runtime
    /// value is skipped, and the payload bytes a variant does not use are left as they were.
    pub(super) fn build_variant(
        &mut self,
        ty: &Ty,
        index: usize,
        values: Vec<(usize, Option<BasicValueEnum<'ctx>>, Ty)>,
    ) -> GenResult<BasicValueEnum<'ctx>> {
        let Ty::Enum(a) = ty else { unreachable!("a variant has an enum type") };
        let et = self.enum_ty(a.id);
        let slot = self.alloca(et.into(), "variant")?;
        // The slot starts zeroed, so a variant without fields (and its padding) is deterministic.
        self.builder.build_store(slot, et.const_zero()).map_err(llvm_err)?;
        // A niche layout has no tag word: the zeroed slot already reads as the unit variant (null), and the
        // payload store below writes the pointer that reads as the payload variant.
        if self.enum_niche(a.id).is_none() {
            let tag_ptr = self.builder.build_struct_gep(et, slot, 0, "").map_err(llvm_err)?;
            self.builder.build_store(tag_ptr, self.cx.i32_type().const_int(index as u64, false)).map_err(llvm_err)?;
        }
        if values.iter().any(|(_, _, fty)| self.llvm_ty(fty).is_some()) {
            let payload = self.enum_payload_ptr(slot, a.id)?;
            let vt = self.variant_ty(a.id, index);
            for (i, v, fty) in values {
                if self.llvm_ty(&fty).is_some() {
                    let v = self.need(v, &fty);
                    let p = self.builder.build_struct_gep(vt, payload, i as u32, "").map_err(llvm_err)?;
                    self.builder.build_store(p, v).map_err(llvm_err)?;
                }
            }
        }
        self.builder.build_load(et, slot, "").map_err(llvm_err)
    }

    /// Converts a finished scratch `Option` (`option_ty`: `{ i1 is_some, T }`) into a value of the `Option` type `ty`.
    pub(super) fn option_from_scratch(
        &mut self,
        scratch: BasicValueEnum<'ctx>,
        ty: &Ty,
    ) -> GenResult<BasicValueEnum<'ctx>> {
        let inner = self.option_payload_ty(ty).ok_or("an `Option` value is built for an `Option` type")?;
        let Ty::Enum(a) = ty else { unreachable!("an Option is an enum") };
        let scratch = scratch.into_struct_value();
        let tag = self.builder.build_extract_value(scratch, 0, "is_some").map_err(llvm_err)?.into_int_value();
        let et = self.enum_ty(a.id);
        let slot = self.alloca(et.into(), "option.out")?;
        self.builder.build_store(slot, et.const_zero()).map_err(llvm_err)?;
        if self.enum_niche(a.id).is_some() {
            // The pointer is the tag: `None` must read as null, so an absent payload stores null, not the
            // scratch's leftover bits.
            if self.llvm_ty(&inner).is_some() {
                let payload = self.builder.build_extract_value(scratch, 1, "payload").map_err(llvm_err)?;
                let null = self.cx.ptr_type(inkwell::AddressSpace::default()).const_null();
                let chosen = self.builder.build_select(tag, payload, null.into(), "option.niche").map_err(llvm_err)?;
                let pl = self.enum_payload_ptr(slot, a.id)?;
                let vt = self.variant_ty(a.id, 1);
                let p = self.builder.build_struct_gep(vt, pl, 0, "").map_err(llvm_err)?;
                self.builder.build_store(p, chosen).map_err(llvm_err)?;
            }
            return self.builder.build_load(et, slot, "").map_err(llvm_err);
        }
        let tag_ptr = self.builder.build_struct_gep(et, slot, 0, "").map_err(llvm_err)?;
        let wide = self.builder.build_int_z_extend(tag, self.cx.i32_type(), "").map_err(llvm_err)?;
        self.builder.build_store(tag_ptr, wide).map_err(llvm_err)?;
        if self.llvm_ty(&inner).is_some() {
            // The payload of a `None` is whatever the scratch held and is never read.
            let payload = self.builder.build_extract_value(scratch, 1, "payload").map_err(llvm_err)?;
            let pl = self.builder.build_struct_gep(et, slot, 1, "").map_err(llvm_err)?;
            let vt = self.variant_ty(a.id, 1);
            let p = self.builder.build_struct_gep(vt, pl, 0, "").map_err(llvm_err)?;
            self.builder.build_store(p, payload).map_err(llvm_err)?;
        }
        self.builder.build_load(et, slot, "").map_err(llvm_err)
    }

    /// Converts a finished scratch `Result` (`result_ty`: `{ i1 is_ok, T, E }`) into a value of the `Result` type `ty`.
    pub(super) fn result_from_scratch(
        &mut self,
        scratch: BasicValueEnum<'ctx>,
        ty: &Ty,
    ) -> GenResult<BasicValueEnum<'ctx>> {
        let (ok_ty, err_ty) = self.result_payload_tys(ty).ok_or("a `Result` value is built for a `Result` type")?;
        let scratch = scratch.into_struct_value();
        let is_ok = self.builder.build_extract_value(scratch, 0, "is_ok").map_err(llvm_err)?.into_int_value();
        let et = self.llvm_ty(ty).expect("a Result has a type");
        let slot = self.alloca(et, "result.out")?;
        let ok_bb = self.new_block("result.scratch.ok");
        let err_bb = self.new_block("result.scratch.err");
        let end = self.new_block("result.scratch.end");
        self.builder.build_conditional_branch(is_ok, ok_bb, err_bb).map_err(llvm_err)?;
        self.builder.position_at_end(ok_bb);
        let payload = if self.llvm_ty(&ok_ty).is_some() {
            Some(self.builder.build_extract_value(scratch, 1, "ok").map_err(llvm_err)?.as_basic_value_enum())
        } else {
            None
        };
        let v = self.make_result(ty, true, payload)?;
        self.builder.build_store(slot, v).map_err(llvm_err)?;
        self.builder.build_unconditional_branch(end).map_err(llvm_err)?;
        self.builder.position_at_end(err_bb);
        let payload = if self.llvm_ty(&err_ty).is_some() {
            Some(self.builder.build_extract_value(scratch, 2, "err").map_err(llvm_err)?.as_basic_value_enum())
        } else {
            None
        };
        let v = self.make_result(ty, false, payload)?;
        self.builder.build_store(slot, v).map_err(llvm_err)?;
        self.builder.build_unconditional_branch(end).map_err(llvm_err)?;
        self.builder.position_at_end(end);
        self.builder.build_load(et, slot, "").map_err(llvm_err)
    }

    /// Loads the scratch `Result` in `slot` and converts it into a value of the `Result` type `ty`.
    pub(super) fn finish_result(
        &mut self,
        scratch_ty: inkwell::types::StructType<'ctx>,
        slot: PointerValue<'ctx>,
        ty: &Ty,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        let scratch = self.builder.build_load(scratch_ty, slot, "").map_err(llvm_err)?;
        Ok(Some(self.result_from_scratch(scratch, ty)?))
    }

    /// Loads the scratch `Option` in `slot` and converts it into a value of the `Option` type `ty`.
    pub(super) fn finish_option(
        &mut self,
        scratch_ty: inkwell::types::StructType<'ctx>,
        slot: PointerValue<'ctx>,
        ty: &Ty,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        let scratch = self.builder.build_load(scratch_ty, slot, "").map_err(llvm_err)?;
        Ok(Some(self.option_from_scratch(scratch, ty)?))
    }

    /// `Ok(payload)` or `Err(payload)` of the `Result` type `ty`.
    pub(super) fn make_result(
        &mut self,
        ty: &Ty,
        ok: bool,
        payload: Option<BasicValueEnum<'ctx>>,
    ) -> GenResult<BasicValueEnum<'ctx>> {
        let (ok_ty, err_ty) = self.result_payload_tys(ty).ok_or("`Ok` and `Err` build a `Result`")?;
        let payload_ty = if ok { ok_ty } else { err_ty };
        self.build_variant(ty, usize::from(!ok), vec![(0, payload, payload_ty)])
    }
}
