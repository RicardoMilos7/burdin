//! Expressions.

use super::{Codegen, GenResult, Mode, llvm_err, undef};
use carrot_tir::{self as tir, FloatTy, LocalKind, Ty, UnOp};
use inkwell::AddressSpace;
use inkwell::values::{BasicMetadataValueEnum, BasicValueEnum};

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    /// A call to a `blocking` extern (`spec/io.md`, IO4). The arguments are stored in an 8-byte-slot block, a
    /// generated thunk makes the C call from that block on the helper pool, and the result is read back from the
    /// slot after the argument slots. The calling task parks while the helper runs.
    fn blocking_extern_call(
        &mut self,
        id: usize,
        args: &'a [tir::Expr],
        ty: &Ty,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        let symbol = self.program.externs[id].symbol.clone();
        let vararg = self.program.externs[id].vararg;
        let params = self.program.externs[id].params.clone();
        if vararg {
            return Err(format!(
                "`{symbol}` is a variadic `blocking` extern; a blocking declaration cannot take `...`"
            ));
        }
        let slots = args.len() + 1;
        let bytes = (slots as u64) * 8;
        let env = self
            .entry_builder
            .build_alloca(self.cx.i8_type().array_type(bytes as u32), "blocking.env")
            .map_err(llvm_err)?;
        for (i, arg) in args.iter().enumerate() {
            if self.llvm_ty(&params[i]).is_none() {
                continue;
            }
            let value = self.expr_mode(arg, Mode::Use)?;
            let value = self.need(value, &params[i]);
            let slot = self.blocking_slot(env, i)?;
            self.builder.build_store(slot, value).map_err(llvm_err)?;
        }
        let thunk = self.blocking_thunk(id)?;
        // By its place in the program, not its symbol: a codegen unit may name it with the build's prefix
        // (`partition.rs`).
        let (shim, by_ref) = self
            .program
            .functions
            .made()
            .find(|(_, f)| f.name == "std.reactor.offload_blocking")
            .map(|(i, f)| (self.functions[i], f.params.iter().map(|p| f.locals[p.0].by_ref).collect::<Vec<_>>()))
            .ok_or(
                "a `blocking` extern needs the standard library's `offload_blocking` function (`spec/io.md`, IO4)",
            )?;
        let thunk_ptr = thunk.as_global_value().as_pointer_value();
        // The shim takes its two pointers the way its signature says: by value, or, for a parameter passed by address
        // (an edition 2027 by-value `Copy` parameter is read-only internally, `spec/reference-parameters.md` BP14),
        // through a slot that holds the pointer.
        let mut shim_args: Vec<BasicMetadataValueEnum<'ctx>> = Vec::new();
        for (i, value) in [thunk_ptr, env].into_iter().enumerate() {
            if by_ref.get(i).copied().unwrap_or(false) {
                let ptr_ty = self.cx.ptr_type(AddressSpace::default());
                let slot = self.entry_builder.build_alloca(ptr_ty, "blocking.arg").map_err(llvm_err)?;
                self.builder.build_store(slot, value).map_err(llvm_err)?;
                shim_args.push(slot.into());
            } else {
                shim_args.push(value.into());
            }
        }
        self.builder.build_call(shim, &shim_args, "").map_err(llvm_err)?;
        match self.llvm_ty(ty) {
            Some(result_ty) => {
                let slot = self.blocking_slot(env, args.len())?;
                Ok(Some(self.builder.build_load(result_ty, slot, "blocking.result").map_err(llvm_err)?))
            }
            None => Ok(None),
        }
    }

    /// The address of slot `i` in a blocking call's argument block.
    fn blocking_slot(
        &mut self,
        env: inkwell::values::PointerValue<'ctx>,
        i: usize,
    ) -> GenResult<inkwell::values::PointerValue<'ctx>> {
        let offset = self.cx.i64_type().const_int((i as u64) * 8, false);
        unsafe { self.builder.build_in_bounds_gep(self.cx.i8_type(), env, &[offset], "blocking.slot") }
            .map_err(llvm_err)
    }

    /// The thunk of one `blocking` extern: `void (ptr env, i1 owned)`, which loads the arguments from `env`, makes
    /// the C call, and stores the result after them. It is generated once per extern, in its own builder so the
    /// builder of the body being generated is not disturbed.
    fn blocking_thunk(&mut self, id: usize) -> GenResult<inkwell::values::FunctionValue<'ctx>> {
        if let Some(thunk) = self.blocking_thunks[id] {
            return Ok(thunk);
        }
        let params = self.program.externs[id].params.clone();
        let ret = self.program.externs[id].ret.clone();
        let (declaration, fn_ty) = self.externs[id];
        let ptr_ty = self.cx.ptr_type(AddressSpace::default());
        let void = self.cx.void_type();
        let thunk_ty = void.fn_type(&[ptr_ty.into(), self.cx.bool_type().into()], false);
        let name = format!("carrot.blocking.{id}");
        let thunk = self.module.add_function(&name, thunk_ty, Some(inkwell::module::Linkage::Internal));
        let builder = self.cx.create_builder();
        let entry = self.cx.append_basic_block(thunk, "entry");
        builder.position_at_end(entry);
        let env = thunk.get_nth_param(0).expect("the thunk has an argument block").into_pointer_value();
        let mut values: Vec<BasicMetadataValueEnum<'ctx>> = Vec::new();
        for (i, param) in params.iter().enumerate() {
            let Some(llvm_ty) = self.llvm_ty(param) else { continue };
            let offset = self.cx.i64_type().const_int((i as u64) * 8, false);
            let slot =
                unsafe { builder.build_in_bounds_gep(self.cx.i8_type(), env, &[offset], "") }.map_err(llvm_err)?;
            let value = builder.build_load(llvm_ty, slot, "arg").map_err(llvm_err)?;
            values.push(value.into());
        }
        let call = if declaration.get_type() == fn_ty {
            builder.build_call(declaration, &values, "")
        } else {
            builder.build_indirect_call(fn_ty, declaration.as_global_value().as_pointer_value(), &values, "")
        }
        .map_err(llvm_err)?;
        let has_result = self.llvm_ty(&ret).is_some();
        if has_result && let Some(result) = call.try_as_basic_value().basic() {
            let offset = self.cx.i64_type().const_int((params.len() as u64) * 8, false);
            let slot =
                unsafe { builder.build_in_bounds_gep(self.cx.i8_type(), env, &[offset], "") }.map_err(llvm_err)?;
            builder.build_store(slot, result).map_err(llvm_err)?;
        }
        builder.build_return(None).map_err(llvm_err)?;
        self.blocking_thunks[id] = Some(thunk);
        Ok(thunk)
    }

    /// Argument `i` of a direct call to `callee`, by its parameter's convention: the address of the argument's place
    /// (a temporary gets a slot) for a parameter that borrows, or the value, moved into an owned parameter.
    pub(super) fn call_arg(
        &mut self,
        callee: &'a tir::Function,
        i: usize,
        a: &'a tir::Expr,
    ) -> GenResult<Option<BasicMetadataValueEnum<'ctx>>> {
        let Some(p) = callee.params.get(i) else { return Ok(None) };
        if callee.locals[p.0].by_ref || callee.locals[p.0].ref_param {
            let ptr = match self.place_ptr(a)? {
                Some(ptr) => ptr,
                None => self.cx.ptr_type(AddressSpace::default()).get_undef(),
            };
            return Ok(Some(ptr.into()));
        }
        let m = if callee.locals[p.0].kind == LocalKind::OwnParam { Mode::Move } else { Mode::Use };
        let v = self.expr_mode(a, m)?;
        if self.llvm_ty(&callee.locals[p.0].ty).is_none() {
            return Ok(None);
        }
        Ok(Some(self.need(v, &callee.locals[p.0].ty).into()))
    }

    /// Calls `f` with its evaluated arguments, in parameter order; a parameter without a value takes none.
    pub(super) fn finish_call(
        &mut self,
        f: tir::FuncId,
        evaluated: Vec<Option<BasicMetadataValueEnum<'ctx>>>,
        ret: &Ty,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        let values: Vec<BasicMetadataValueEnum> = evaluated.into_iter().flatten().collect();
        let call = self.builder.build_call(self.functions[f.0], &values, "").map_err(llvm_err)?;
        Ok(match self.llvm_ty(ret) {
            Some(_) => call.try_as_basic_value().basic(),
            None => None,
        })
    }

    pub(super) fn expr_mode(&mut self, e: &'a tir::Expr, mode: Mode) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        use tir::ExprKind as K;
        self.debug_at(e.span);
        let v: Option<BasicValueEnum<'ctx>> = match &e.kind {
            K::ConstCond(_) | K::ConstAssert { .. } => {
                return Err("a compile-time condition reached code generation; the interpreter must replace it".into());
            }
            K::Unit => None,
            K::Bool(b) => Some(self.cx.bool_type().const_int(u64::from(*b), false).into()),
            K::Int(v) => match &e.ty {
                Ty::Int(i) => Some(super::types::int_const(self.int_ty(*i), *v).into()),
                _ => None,
            },
            K::Float(v) => match &e.ty {
                Ty::Float(FloatTy::F32) => Some(self.cx.f32_type().const_float(*v).into()),
                _ => Some(self.cx.f64_type().const_float(*v).into()),
            },
            K::Char(c) => Some(self.cx.i32_type().const_int(u64::from(*c as u32), false).into()),
            K::Str(s) => Some(self.str_literal(s.as_bytes()).into()),
            K::Bytes(b) => Some(self.str_literal(b).into()),
            K::Local(id) => {
                let v = match (self.slots[id.0], self.llvm_ty(&e.ty)) {
                    (Some(slot), Some(t)) => {
                        Some(self.builder.build_load(t, slot, &self.locals[id.0].name).map_err(llvm_err)?)
                    }
                    _ => None,
                };
                if mode == Mode::Move && !self.is_copy(&e.ty) {
                    self.mark_moved(*id, &[]);
                }
                v
            }
            K::Const(id) => {
                let program = self.program;
                self.expr_mode(&program.consts[id.0].value, mode)?
            }
            K::Static(_) => self.expr_place(e, mode)?,
            K::Call(f, args, order) => {
                let program = self.program;
                let callee = &program.functions[f.0];
                let mut evaluated: Vec<Option<BasicMetadataValueEnum>> = vec![None; args.len()];
                for i in carrot_tir::eval_order(args.len(), order) {
                    evaluated[i] = self.call_arg(callee, i, &args[i])?;
                }
                self.finish_call(*f, evaluated, &e.ty)?
            }
            K::ExternCall(id, args) if self.program.externs[*id].blocking => {
                self.blocking_extern_call(*id, args, &e.ty)?
            }
            K::ExternCall(id, args) => {
                let ext = &self.program.externs[*id];
                let mut values: Vec<BasicMetadataValueEnum> = Vec::new();
                for (i, a) in args.iter().enumerate() {
                    let ty = ext.params.get(i).unwrap_or(&a.ty);
                    let v = self.expr_mode(a, Mode::Use)?;
                    if self.llvm_ty(ty).is_some() {
                        values.push(self.need(v, ty).into());
                    }
                }
                let (declaration, fn_ty) = self.externs[*id];
                let call = if declaration.get_type() == fn_ty {
                    self.builder.build_call(declaration, &values, "")
                } else {
                    self.builder.build_indirect_call(
                        fn_ty,
                        declaration.as_global_value().as_pointer_value(),
                        &values,
                        "",
                    )
                }
                .map_err(llvm_err)?;
                match self.llvm_ty(&e.ty) {
                    Some(_) => call.try_as_basic_value().basic(),
                    None => None,
                }
            }
            K::Builtin(b, args) => {
                let v = self.builtin(*b, args, &e.ty, e.span)?;
                self.conform_opt(v, &e.ty)?
            }
            K::Method(m, args) => {
                let v = self.method(*m, args, &e.ty, e.span)?;
                self.conform_opt(v, &e.ty)?
            }
            K::Closure { closure, captures } => self.closure_value(*closure, captures, e.span)?,
            K::ClosureCall { callee, args, kind } => self.closure_call(callee, args, *kind)?,
            K::BoxAny { value, vtable } => self.box_any(value, *vtable)?,
            K::AnyView { place, vtable, .. } => Some(self.any_view(place, *vtable)?.into()),
            K::AnyCall { recv, iface, slot, params, args, eval_order } => {
                self.any_call(recv, *iface, *slot, params, args, eval_order, &e.ty)?
            }
            K::AnyUpcast { value, from, slot } => self.any_upcast(value, *from, *slot)?,
            K::AnyIs { value, type_id, .. } => self.any_is(value, *type_id)?,
            K::AnyDowncast { value, target, type_id } => self.any_downcast(value, target, *type_id, &e.ty)?,
            K::StringAsStr(inner) => {
                let (ptr, len) = self.view_parts(inner)?;
                Some(self.make_str(ptr, len)?.into())
            }
            K::Ref { place, .. } => {
                // The address of the place; a value without storage still gets a well-formed pointer.
                let ptr = match self.place_ptr(place)? {
                    Some(ptr) => ptr,
                    None => self.cx.ptr_type(AddressSpace::default()).get_undef(),
                };
                Some(ptr.into())
            }
            K::Slice { base, lo, hi, inclusive } => Some(self.slice(base, lo, hi, *inclusive, e.span)?.into()),
            // The value of a block, `if`, or `match` is an owned temporary whatever uses it: its tail moves out
            // (spec/memory-rules.md, MV9), so a borrowed use does not leave a second owner behind.
            K::Block(b) => self.block(b, Mode::Move)?,
            K::If(cond, then, other) => self.if_expr(cond, then, other.as_deref(), &e.ty)?,
            K::While(..)
            | K::ForRange { .. }
            | K::ForRangeValue { .. }
            | K::ForArray { .. }
            | K::ForSlice { .. }
            | K::ForMap { .. } => {
                self.loop_expr(e, None, None)?;
                None
            }
            K::Loop(_) => self.loop_value(e, None)?,
            K::Labeled(label, inner) => self.loop_value(inner, Some(label.as_str()))?,
            K::Match(scrutinee, arms) => self.match_expr(scrutinee, arms, &e.ty)?,
            K::Break { label, value } => {
                // The value is computed before the scopes are left, like a `return` value (DR6).
                let v = match value {
                    Some(value) => self.expr_mode(value, Mode::Move)?,
                    None => None,
                };
                let index = self.jump_index(label.as_deref());
                let target = &self.loops[index];
                let (bb, temp_depth, scope_depth, result) =
                    (target.break_bb, target.temp_depth, target.scope_depth, target.result);
                self.drop_scopes_above(scope_depth)?;
                self.free_temps_from(temp_depth)?;
                if let (Some(result), Some(v)) = (result, v) {
                    self.builder.build_store(result, v).map_err(llvm_err)?;
                }
                self.builder.build_unconditional_branch(bb).map_err(llvm_err)?;
                self.continue_dead();
                None
            }
            K::Continue(label) => {
                let index = self.jump_index(label.as_deref());
                let target = &self.loops[index];
                let (bb, temp_depth, scope_depth) = (target.continue_bb, target.temp_depth, target.scope_depth);
                self.drop_scopes_above(scope_depth)?;
                self.free_temps_from(temp_depth)?;
                self.builder.build_unconditional_branch(bb).map_err(llvm_err)?;
                self.continue_dead();
                None
            }
            K::Return(value) => {
                let v = match value {
                    Some(v) => self.expr_mode(v, Mode::Move)?,
                    None => None,
                };
                let has_temps = self.temps.iter().any(|frame| !frame.is_empty());
                if !has_temps {
                    let scopes: Vec<Vec<tir::LocalId>> = self.scopes.clone();
                    let ret = self.ret;
                    let ret_ty = self.llvm_ty(ret);
                    if let Some(t) = ret_ty {
                        let slot = match self.return_slot {
                            Some(slot) => slot,
                            None => {
                                let slot = self.entry_builder.build_alloca(t, "ret").map_err(llvm_err)?;
                                self.return_slot = Some(slot);
                                slot
                            }
                        };
                        let value = self.need(v, ret);
                        self.builder.build_store(slot, value).map_err(llvm_err)?;
                    }
                    // The cleanup blocks form a chain from the innermost scope outwards: each drops the locals of
                    // one scope in reverse order and branches to the block for the outer scopes. A return with
                    // the same outer scopes (and so the same drop sequence) shares those blocks instead of
                    // repeating the drops at every site.
                    let terminal = match self.return_cleanup.get(&Vec::new()) {
                        Some(bb) => *bb,
                        None => {
                            let bb = self.new_block("ret.cleanup");
                            let saved = self.builder.get_insert_block().expect("a return is inside a block");
                            self.builder.position_at_end(bb);
                            // A `FnOnce` body owns its capture record; every return path must free it. A
                            // `Fn`/`FnMut` body destroys it on an early return only when the call consumed the
                            // value (CL6/CL8).
                            if let Some(env) = self.return_env {
                                self.builder.build_call(self.rt.free, &[env.into()], "").map_err(llvm_err)?;
                            } else if let Some((env, drop, consumed)) = self.return_consume {
                                self.destroy_if_consumed(env, drop, consumed)?;
                            }
                            if let Some(t) = ret_ty {
                                let slot = self.return_slot.expect("the return value was stored first");
                                let value = self.builder.build_load(t, slot, "").map_err(llvm_err)?;
                                self.builder.build_return(Some(&value)).map_err(llvm_err)?;
                            } else {
                                self.builder.build_return(None).map_err(llvm_err)?;
                            }
                            self.builder.position_at_end(saved);
                            self.return_cleanup.insert(Vec::new(), bb);
                            bb
                        }
                    };
                    let mut prefix: Vec<tir::LocalId> = Vec::new();
                    let mut current = terminal;
                    for scope in &scopes {
                        prefix.extend(scope.iter().copied());
                        if let Some(bb) = self.return_cleanup.get(&prefix) {
                            current = *bb;
                            continue;
                        }
                        let bb = self.new_block("ret.cleanup");
                        let saved = self.builder.get_insert_block().expect("a return is inside a block");
                        self.builder.position_at_end(bb);
                        for id in scope.iter().rev() {
                            self.drop_local(*id)?;
                        }
                        self.builder.build_unconditional_branch(current).map_err(llvm_err)?;
                        self.builder.position_at_end(saved);
                        self.return_cleanup.insert(prefix.clone(), bb);
                        current = bb;
                    }
                    self.builder.build_unconditional_branch(current).map_err(llvm_err)?;
                    self.continue_dead();
                    return Ok(None);
                }
                self.drop_scopes_above(0)?;
                self.free_temps_from(0)?;
                // A `FnOnce` body owns its capture record; every return path must free it. A `Fn`/`FnMut` body
                // destroys it on an early return only when the call consumed the value (CL6/CL8).
                if let Some(env) = self.return_env {
                    self.builder.build_call(self.rt.free, &[env.into()], "").map_err(llvm_err)?;
                } else if let Some((env, drop, consumed)) = self.return_consume {
                    self.destroy_if_consumed(env, drop, consumed)?;
                }
                let ret = self.ret;
                if self.llvm_ty(ret).is_some() {
                    let v = self.need(v, ret);
                    self.builder.build_return(Some(&v)).map_err(llvm_err)?;
                } else {
                    self.builder.build_return(None).map_err(llvm_err)?;
                }
                self.continue_dead();
                None
            }
            K::Assign(place, value) => {
                let v = self.expr_mode(value, Mode::Move)?;
                self.assign(place, v)?;
                None
            }
            K::CompoundAssign(op, place, value) => {
                self.compound_assign(*op, place, value, e.span)?;
                None
            }
            K::OpAssign(_, place, call) => {
                self.op_assign(place, call)?;
                None
            }
            K::Binary(op, l, r) => self.binary(*op, l, r, e.span)?,
            K::Unary(op, operand) => {
                let v = self.expr_mode(operand, Mode::Use)?;
                let v = self.need(v, &operand.ty);
                match (op, &operand.ty) {
                    (UnOp::Not, _) => Some(self.builder.build_not(v.into_int_value(), "").map_err(llvm_err)?.into()),
                    (UnOp::Neg, Ty::Float(_)) => {
                        Some(self.builder.build_float_neg(v.into_float_value(), "").map_err(llvm_err)?.into())
                    }
                    (UnOp::Neg, Ty::Int(i)) => Some(self.negate(v.into_int_value(), *i, e.span)?.into()),
                    _ => None,
                }
            }
            K::Cast(operand) => {
                let v = self.expr_mode(operand, Mode::Use)?;
                match self.llvm_ty(&operand.ty) {
                    Some(_) => {
                        let v = self.need(v, &operand.ty);
                        Some(self.cast(v, &operand.ty, &e.ty)?)
                    }
                    None => None,
                }
            }
            K::Range { lo, hi, .. } => {
                let Some(t) = self.llvm_ty(&e.ty) else {
                    self.expr_mode(lo, Mode::Move)?;
                    self.expr_mode(hi, Mode::Move)?;
                    return Ok(None);
                };
                let lo_v = self.expr_mode(lo, Mode::Move)?;
                let lo_v = self.need(lo_v, &lo.ty);
                let hi_v = self.expr_mode(hi, Mode::Move)?;
                let hi_v = self.need(hi_v, &hi.ty);
                let mut agg = undef(t).into_struct_value();
                agg = self.builder.build_insert_value(agg, lo_v, 0, "").map_err(llvm_err)?.into_struct_value();
                agg = self.builder.build_insert_value(agg, hi_v, 1, "").map_err(llvm_err)?.into_struct_value();
                Some(agg.into())
            }
            K::Array(elems) => {
                let Some(t) = self.llvm_ty(&e.ty) else {
                    for el in elems {
                        self.expr_mode(el, Mode::Move)?;
                    }
                    return Ok(None);
                };
                let mut slots = Vec::with_capacity(elems.len());
                for (i, el) in elems.iter().enumerate() {
                    let v = self.expr_mode(el, Mode::Move)?;
                    slots.push((i as u32, self.need(v, &el.ty)));
                }
                Some(self.build_aggregate(t, &slots)?)
            }
            K::ArrayRepeat(value, n) => {
                let v = self.expr_mode(value, Mode::Move)?;
                match (self.llvm_ty(&e.ty), self.llvm_ty(&value.ty)) {
                    (Some(t), Some(elem_t)) => {
                        let v = self.need(v, &value.ty);
                        Some(self.repeat(v, elem_t, t, *n)?)
                    }
                    _ => None,
                }
            }
            K::Tuple(elems) => {
                let fields: Vec<(usize, &'a tir::Expr)> = elems.iter().enumerate().collect();
                self.product(&fields, &e.ty)?
            }
            K::Struct(fields) => {
                let fields: Vec<(usize, &'a tir::Expr)> = fields.iter().map(|(i, v)| (*i, v)).collect();
                self.product(&fields, &e.ty)?
            }
            K::Variant(index, fields) => self.variant(*index, fields, &e.ty)?,
            K::Index(..) | K::Field(..) | K::Deref(..) | K::PtrDeref(..) | K::DerefRef(..) => {
                self.expr_place(e, mode)?
            }
            K::LayoutOf { ty, offset: Some(member), .. } => {
                let at = self.member_offset(ty, *member);
                Some(self.usize_ty.const_int(at, false).into())
            }
            K::LayoutOf { ty, alignment, offset: None } => {
                let size = self.layout_size(ty, *alignment);
                Some(self.usize_ty.const_int(size, false).into())
            }
        };
        if e.ty == Ty::Never {
            return Ok(None);
        }
        Ok(v)
    }
}
