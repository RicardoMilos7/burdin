//! Statements, scopes, and temporaries: where values are dropped.

use super::pattern::collect_bindings;
use super::place::{is_lvalue, is_place};
use super::{Codegen, GenResult, Mode, TempSlot, llvm_err, undef};
use carrot_tir::{self as tir, LocalKind, Pat, Ty};
use inkwell::basic_block::BasicBlock;
use inkwell::values::{BasicValueEnum, IntValue, PointerValue};
use inkwell::{AddressSpace, IntPredicate};

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    pub(super) fn block(&mut self, b: &'a tir::Block, tail_mode: Mode) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        self.scopes.push(Vec::new());
        for s in &b.stmts {
            self.temps.push(Vec::new());
            let stmt_span = match s {
                tir::Stmt::Let(.., init, _) => init.span,
                tir::Stmt::Expr(e) => e.span,
            };
            match s {
                tir::Stmt::Let(Pat::Binding(local, _), init, None) => {
                    let v = self.expr_mode(init, Mode::Move)?;
                    if let (Some(slot), Some(v)) = (self.slots[local.0], v) {
                        self.builder.build_store(slot, v).map_err(llvm_err)?;
                    }
                    self.set_initialized(*local, &[]);
                    self.scopes.last_mut().expect("a scope is open").push(*local);
                }
                tir::Stmt::Let(Pat::Wild, init, None) => {
                    // `let _ = e` binds nothing. A place in `e` is only read (and a temporary base under a
                    // projection was already registered by `place_ptr`); an rvalue becomes a temporary (DR5).
                    let v = self.expr_mode(init, Mode::Use)?;
                    if !is_lvalue(init) {
                        self.add_temp_value(v, &init.ty)?;
                    }
                }
                tir::Stmt::Let(pat, init, else_block) => {
                    let v = self.expr_mode(init, Mode::Move)?;
                    let temporary = !is_place(init);
                    let place = self.spill(v, &init.ty)?;
                    if let Some(else_block) = else_block {
                        let ok = self.pat_test(pat, place, &init.ty)?;
                        let bind_bb = self.new_block("let.bind");
                        let else_bb = self.new_block("let.else");
                        self.builder.build_conditional_branch(ok, bind_bb, else_bb).map_err(llvm_err)?;
                        self.builder.position_at_end(else_bb);
                        // The checker proved the block diverges.
                        self.block(else_block, Mode::Use)?;
                        self.builder.build_unreachable().map_err(llvm_err)?;
                        self.builder.position_at_end(bind_bb);
                    }
                    self.pat_bind(pat, place, &init.ty, None, &mut Vec::new())?;
                    // A temporary keeps the parts its pattern did not move, and they drop at the end of this
                    // statement, as the parts of a temporary `match` scrutinee do (MV8, DR5).
                    if temporary {
                        let mut moved = Vec::new();
                        self.pattern_moved_paths(pat, &init.ty, &mut Vec::new(), &mut moved);
                        if let Some(place) = place {
                            self.add_unmoved_parts(place, &init.ty, &moved)?;
                        }
                    }
                    let mut bound = Vec::new();
                    collect_bindings(pat, &mut bound);
                    for id in bound {
                        self.set_initialized(id, &[]);
                        self.scopes.last_mut().expect("a scope is open").push(id);
                    }
                }
                tir::Stmt::Expr(e) => {
                    let v = self.expr_mode(e, Mode::Move)?;
                    // The value of an expression statement is a temporary of the statement (DR5).
                    if self.needs_drop(&e.ty) {
                        self.add_temp_value(v, &e.ty)?;
                    }
                }
            }
            let depth = self.temps.len() - 1;
            self.free_temps_from(depth)?;
            self.temps.pop();
            // A local the move checker proved this statement moves out whole stops being readable here: the
            // debug location ends after the statement (DBG4).
            for id in self.debug_kills_in(stmt_span) {
                self.debug_kill(id);
            }
        }
        // The tail expression's temporaries drop when it finishes, before the block's locals (DR5).
        self.temps.push(Vec::new());
        let result = match &b.tail {
            Some(e) => self.expr_mode(e, tail_mode)?,
            None => None,
        };
        let depth = self.temps.len() - 1;
        self.free_temps_from(depth)?;
        self.temps.pop();
        let index = self.scopes.len() - 1;
        self.drop_scope(index)?;
        // The block's locals are out of scope on every path that leaves it through here, so their debug
        // locations end too — moved, dropped, or plain out of scope (DBG4). Early exits keep their locations:
        // a kill on one exit path's layout would hide the local on another's.
        for id in self.scopes[index].clone() {
            if matches!(self.locals[id.0].kind, LocalKind::Owned | LocalKind::Scrutinee) {
                self.debug_kill(id);
            }
        }
        self.scopes.pop();
        Ok(result)
    }

    /// Drops the locals of the scope at `index`, in reverse declaration order (DR2).
    pub(super) fn drop_scope(&mut self, index: usize) -> GenResult<()> {
        let locals = self.scopes[index].clone();
        for id in locals.into_iter().rev() {
            self.drop_local(id)?;
        }
        Ok(())
    }

    pub(super) fn drop_local(&mut self, id: tir::LocalId) -> GenResult<()> {
        // The move checker proved the whole local is moved before every way its scope can end.
        if self.dead_locals.contains(&id) {
            return Ok(());
        }
        let local = &self.locals[id.0];
        if local.by_ref || matches!(local.kind, LocalKind::BorrowedParam | LocalKind::View) {
            return Ok(());
        }
        let ty = local.ty.clone();
        if !self.needs_drop(&ty) {
            return Ok(());
        }
        self.drop_at(id, &[], &ty)
    }

    /// Drops the value at `local` + `path`, honoring the drop flags of every tracked path inside it (DR7).
    pub(super) fn drop_at(&mut self, id: tir::LocalId, path: &[usize], ty: &Ty) -> GenResult<()> {
        let Some(addr) = self.local_address(id, path)? else { return Ok(()) };
        let mut bindings: Vec<(Vec<usize>, PointerValue<'ctx>)> = self
            .flags
            .iter()
            .filter(|(p, _)| p.local == id && p.path.len() >= path.len() && p.path.starts_with(path))
            .map(|(p, f)| (p.path[path.len()..].to_vec(), *f))
            .collect();
        if bindings.is_empty() {
            return self.drop_value(addr, ty);
        }
        bindings.sort_by(|a, b| a.0.cmp(&b.0));
        let rel_paths: Vec<Vec<usize>> = bindings.iter().map(|(path, _)| path.clone()).collect();
        let glue = self.flagged_drop_glue(ty, &rel_paths);
        let mut args: Vec<inkwell::values::BasicMetadataValueEnum<'ctx>> = Vec::with_capacity(bindings.len() + 1);
        args.push(addr.into());
        for (_, flag) in &bindings {
            let alive = self.builder.build_load(self.cx.bool_type(), *flag, "init").map_err(llvm_err)?;
            args.push(alive.into());
        }
        self.builder.build_call(glue, &args, "").map_err(llvm_err)?;
        Ok(())
    }

    /// The flag guarding `path`, when `flags` holds one for exactly that relative path.
    fn flag_value(flags: &[(Vec<usize>, IntValue<'ctx>)], path: &[usize]) -> Option<IntValue<'ctx>> {
        flags.iter().find(|(p, _)| p.as_slice() == path).map(|(_, value)| *value)
    }

    fn has_flag_at(flags: &[(Vec<usize>, IntValue<'ctx>)], path: &[usize]) -> bool {
        flags.iter().any(|(p, _)| p.as_slice() == path)
    }

    fn has_inner_at(flags: &[(Vec<usize>, IntValue<'ctx>)], path: &[usize]) -> bool {
        flags.iter().any(|(p, _)| p.len() > path.len() && p.starts_with(path))
    }

    /// The constant element indices (or fields) whose flags lie under `path`, for a flagged list's drop loop.
    fn flagged_steps_at(flags: &[(Vec<usize>, IntValue<'ctx>)], path: &[usize]) -> Vec<usize> {
        let mut steps: Vec<usize> = flags
            .iter()
            .filter(|(p, _)| p.len() > path.len() && p.starts_with(path))
            .map(|(p, _)| p[path.len()])
            .filter(|step| *step != tir::MOVED_DEREF)
            .collect();
        steps.sort_unstable();
        steps.dedup();
        steps
    }

    /// Drops the value of type `ty` at `addr`, honoring the flags in `flags`; `path` is relative to the value's
    /// root. The gates of the tracked parts below the path decide which parts are still initialized.
    pub(super) fn drop_at_flags(
        &mut self,
        flags: &[(Vec<usize>, IntValue<'ctx>)],
        path: &[usize],
        ty: &Ty,
        addr: PointerValue<'ctx>,
    ) -> GenResult<()> {
        let flag = Self::flag_value(flags, path);
        if !Self::has_inner_at(flags, path) {
            return match flag {
                None => self.drop_value(addr, ty),
                Some(cond) => self.if_then(cond, "drop", move |cg| cg.drop_value(addr, ty)),
            };
        }
        let emit = |cg: &mut Self| -> GenResult<()> {
            match ty {
                _ if cg.list_info(ty).is_some() => {
                    let (elem, _) = cg.list_info(ty).expect("checked by the guard");
                    let elem = (*elem).clone();
                    let ptr_ty = cg.cx.ptr_type(AddressSpace::default());
                    let ptr_field = cg.builder.build_struct_gep(cg.string_ty, addr, 0, "").map_err(llvm_err)?;
                    let len_field = cg.builder.build_struct_gep(cg.string_ty, addr, 1, "").map_err(llvm_err)?;
                    let data = cg.builder.build_load(ptr_ty, ptr_field, "").map_err(llvm_err)?.into_pointer_value();
                    let len = cg.builder.build_load(cg.usize_ty, len_field, "").map_err(llvm_err)?.into_int_value();
                    if let Some(elem_t) = cg.llvm_ty(&elem) {
                        // The indices whose elements have a drop flag or a flagged field: the other elements
                        // are still wholly initialized and drop unconditionally.
                        let flagged = Self::flagged_steps_at(flags, path);
                        let index = cg.alloca(cg.usize_ty.into(), "drop.i")?;
                        cg.builder.build_store(index, cg.usize_ty.const_zero()).map_err(llvm_err)?;
                        let header = cg.new_block("list.drop.cond");
                        let body = cg.new_block("list.drop.body");
                        let latch = cg.new_block("list.drop.next");
                        let end = cg.new_block("list.drop.end");
                        cg.builder.build_unconditional_branch(header).map_err(llvm_err)?;
                        cg.builder.position_at_end(header);
                        let i = cg.builder.build_load(cg.usize_ty, index, "").map_err(llvm_err)?.into_int_value();
                        let go = cg.builder.build_int_compare(IntPredicate::ULT, i, len, "").map_err(llvm_err)?;
                        cg.builder.build_conditional_branch(go, body, end).map_err(llvm_err)?;
                        cg.builder.position_at_end(body);
                        // SAFETY (LLVM): i < len.
                        let p = unsafe { cg.builder.build_in_bounds_gep(elem_t, data, &[i], "") }.map_err(llvm_err)?;
                        // Keep index order: one branch per statically flagged element inside the loop.
                        let done = cg.new_block("list.drop.done");
                        for step in &flagged {
                            let hit = cg.new_block("list.drop.moved");
                            let next = cg.new_block("list.drop.check");
                            let want = cg.usize_ty.const_int(*step as u64, false);
                            let is = cg.builder.build_int_compare(IntPredicate::EQ, i, want, "").map_err(llvm_err)?;
                            cg.builder.build_conditional_branch(is, hit, next).map_err(llvm_err)?;
                            cg.builder.position_at_end(hit);
                            let mut child = path.to_vec();
                            child.push(*step);
                            cg.drop_at_flags(flags, &child, &elem, p)?;
                            cg.builder.build_unconditional_branch(done).map_err(llvm_err)?;
                            cg.builder.position_at_end(next);
                        }
                        cg.drop_value(p, &elem)?;
                        cg.builder.build_unconditional_branch(done).map_err(llvm_err)?;
                        cg.builder.position_at_end(done);
                        cg.builder.build_unconditional_branch(latch).map_err(llvm_err)?;
                        cg.builder.position_at_end(latch);
                        let i = cg.builder.build_load(cg.usize_ty, index, "").map_err(llvm_err)?.into_int_value();
                        let next =
                            cg.builder.build_int_add(i, cg.usize_ty.const_int(1, false), "").map_err(llvm_err)?;
                        cg.builder.build_store(index, next).map_err(llvm_err)?;
                        cg.builder.build_unconditional_branch(header).map_err(llvm_err)?;
                        cg.builder.position_at_end(end);
                    }
                    cg.builder.build_call(cg.rt.free, &[data.into()], "").map_err(llvm_err)?;
                    Ok(())
                }
                Ty::Struct(_) | Ty::Tuple(_) => {
                    let t = cg.llvm_ty(ty).expect("an aggregate has a type").into_struct_type();
                    for (i, fty) in cg.field_tys(ty).iter().enumerate() {
                        let mut child = path.to_vec();
                        child.push(i);
                        if cg.needs_drop(fty) || Self::has_inner_at(flags, &child) || Self::has_flag_at(flags, &child) {
                            let p = cg.builder.build_struct_gep(t, addr, i as u32, "").map_err(llvm_err)?;
                            cg.drop_at_flags(flags, &child, fty, p)?;
                        }
                    }
                    Ok(())
                }
                Ty::Enum(a) => {
                    let tag = cg.load_tag(addr, a.id)?;
                    let end = cg.new_block("enum.drop.end");
                    let mut cases = Vec::new();
                    for (vi, v) in cg.program.enums[a.id].variants.iter().enumerate() {
                        if v.fields.is_empty() {
                            continue;
                        }
                        cases.push((vi, cg.new_block("enum.drop")));
                    }
                    let switch_cases: Vec<(IntValue<'ctx>, BasicBlock<'ctx>)> =
                        cases.iter().map(|(vi, bb)| (cg.cx.i32_type().const_int(*vi as u64, false), *bb)).collect();
                    cg.builder.build_switch(tag, end, &switch_cases).map_err(llvm_err)?;
                    for (vi, case) in cases {
                        cg.builder.position_at_end(case);
                        let payload = cg.enum_payload_ptr(addr, a.id)?;
                        let vt = cg.variant_ty(a.id, vi);
                        for (fi, fty) in cg.variant_tys(a.id, vi).iter().enumerate() {
                            let mut child = path.to_vec();
                            child.push(vi);
                            child.push(fi);
                            if cg.needs_drop(fty)
                                || Self::has_inner_at(flags, &child)
                                || Self::has_flag_at(flags, &child)
                            {
                                let p = cg.builder.build_struct_gep(vt, payload, fi as u32, "").map_err(llvm_err)?;
                                cg.drop_at_flags(flags, &child, fty, p)?;
                            }
                        }
                        cg.builder.build_unconditional_branch(end).map_err(llvm_err)?;
                    }
                    cg.builder.position_at_end(end);
                    Ok(())
                }
                Ty::Array(elem, n) => {
                    let n = *n;
                    let elem = (**elem).clone();
                    let Some(array_t) = cg.llvm_ty(ty) else { return Ok(()) };
                    for i in 0..n {
                        let mut child = path.to_vec();
                        child.push(i as usize);
                        if cg.needs_drop(&elem) || Self::has_inner_at(flags, &child) || Self::has_flag_at(flags, &child)
                        {
                            let zero = cg.usize_ty.const_int(0, false);
                            let index = cg.usize_ty.const_int(i, false);
                            // SAFETY (LLVM): i < n.
                            let p = unsafe { cg.builder.build_in_bounds_gep(array_t, addr, &[zero, index], "") }
                                .map_err(llvm_err)?;
                            cg.drop_at_flags(flags, &child, &elem, p)?;
                        }
                    }
                    Ok(())
                }
                Ty::Heap(inner, alloc) => {
                    let ptr_ty = cg.cx.ptr_type(AddressSpace::default());
                    let (slot, alloc_addr) = match alloc.allocator_ty() {
                        None => (addr, None),
                        Some(_) => {
                            let heap_ty = cg.heap_ty(alloc).into_struct_type();
                            let a = cg.builder.build_struct_gep(heap_ty, addr, 1, "heap.alloc").map_err(llvm_err)?;
                            let p = cg.builder.build_struct_gep(heap_ty, addr, 0, "heap.ptr").map_err(llvm_err)?;
                            (p, Some(a))
                        }
                    };
                    let p = cg.builder.build_load(ptr_ty, slot, "heap").map_err(llvm_err)?.into_pointer_value();
                    let mut child = path.to_vec();
                    child.push(tir::MOVED_DEREF);
                    if cg.llvm_ty(inner).is_some() {
                        cg.drop_at_flags(flags, &child, inner, p)?;
                    }
                    let size = cg.usize_ty.const_int(cg.elem_size(inner), false);
                    let align = cg.value_align(inner);
                    cg.dealloc_in(alloc, alloc_addr, p, size, align)?;
                    cg.drop_stored_allocator(alloc, alloc_addr)
                }
                _ => cg.drop_value(addr, ty),
            }
        };
        match flag {
            None => emit(self),
            Some(cond) => self.if_then(cond, "drop", emit),
        }
    }

    /// Runs `f` in a block guarded by `cond`, continuing afterwards.
    pub(super) fn if_then(
        &mut self,
        cond: IntValue<'ctx>,
        name: &str,
        f: impl FnOnce(&mut Self) -> GenResult<()>,
    ) -> GenResult<()> {
        let then_bb = self.new_block(name);
        let end = self.new_block("drop.end");
        self.builder.build_conditional_branch(cond, then_bb, end).map_err(llvm_err)?;
        self.builder.position_at_end(then_bb);
        f(self)?;
        self.builder.build_unconditional_branch(end).map_err(llvm_err)?;
        self.builder.position_at_end(end);
        Ok(())
    }

    /// Frees the temporaries of the frames from `depth` up, leaving their slots empty. Temporaries drop in
    /// reverse creation order (DR5), so its newest temporary goes first. A temporary is dropped only on a path
    /// that created it: its live flag guards the drop.
    pub(super) fn free_temps_from(&mut self, depth: usize) -> GenResult<()> {
        let units: Vec<TempSlot<'ctx>> =
            self.temps[depth..].iter().rev().flat_map(|frame| frame.iter().rev()).cloned().collect();
        for temp in units {
            let Some(t) = self.llvm_ty(&temp.ty) else { continue };
            let flag = self.builder.build_load(self.cx.bool_type(), temp.live, "").map_err(llvm_err)?.into_int_value();
            self.if_then(flag, "temp.drop", |cg| {
                if temp.moved.is_empty() {
                    cg.drop_value(temp.slot, &temp.ty)?;
                } else {
                    cg.drop_unmoved_at(temp.slot, &temp.ty, &temp.moved)?;
                }
                cg.builder.build_store(temp.slot, undef(t)).map_err(llvm_err)?;
                cg.builder.build_store(temp.live, cg.cx.bool_type().const_zero()).map_err(llvm_err)?;
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Drops the parts of the temporary value at `addr` not named in `moved`, in declaration / index order (DR2).
    fn drop_unmoved_at(&mut self, addr: PointerValue<'ctx>, ty: &Ty, moved: &[Vec<usize>]) -> GenResult<()> {
        if !self.needs_drop(ty) || moved.iter().any(|path| path.is_empty()) {
            return Ok(());
        }
        if moved.is_empty() {
            return self.drop_value(addr, ty);
        }
        match ty {
            _ if self.list_info(ty).is_some() => {
                let (elem, alloc) = self.list_info(ty).expect("checked by the guard");
                let elem = (*elem).clone();
                let ptr_ty = self.cx.ptr_type(AddressSpace::default());
                let seq_ty = self.seq_ty(&alloc);
                let ptr_field = self.builder.build_struct_gep(seq_ty, addr, 0, "").map_err(llvm_err)?;
                let len_field = self.builder.build_struct_gep(seq_ty, addr, 1, "").map_err(llvm_err)?;
                let cap_field = self.builder.build_struct_gep(seq_ty, addr, 2, "").map_err(llvm_err)?;
                let data = self.builder.build_load(ptr_ty, ptr_field, "").map_err(llvm_err)?.into_pointer_value();
                let len = self.builder.build_load(self.usize_ty, len_field, "").map_err(llvm_err)?.into_int_value();
                let cap = self.builder.build_load(self.usize_ty, cap_field, "").map_err(llvm_err)?.into_int_value();
                let alloc_addr = match alloc.allocator_ty() {
                    Some(_) => Some(self.builder.build_struct_gep(seq_ty, addr, 3, "seq.alloc").map_err(llvm_err)?),
                    None => None,
                };
                self.drop_unmoved_elements(data, len, &elem, moved, "list")?;
                let size = self.usize_ty.const_int(self.elem_size(&elem), false);
                let bytes = self.builder.build_int_mul(cap, size, "").map_err(llvm_err)?;
                let align = self.value_align(&elem);
                self.dealloc_in(&alloc, alloc_addr, data, bytes, align)?;
                self.drop_stored_allocator(&alloc, alloc_addr)
            }
            Ty::Struct(_) | Ty::Tuple(_) => {
                let t = self.llvm_ty(ty).expect("an aggregate has a type").into_struct_type();
                let fields = self.field_tys(ty);
                for (i, fty) in fields.iter().enumerate() {
                    let below: Vec<Vec<usize>> =
                        moved.iter().filter(|path| path.first() == Some(&i)).map(|path| path[1..].to_vec()).collect();
                    if !self.needs_drop(fty) || below.iter().any(|path| path.is_empty()) {
                        continue;
                    }
                    let p = self.builder.build_struct_gep(t, addr, i as u32, "").map_err(llvm_err)?;
                    self.drop_unmoved_at(p, fty, &below)?;
                }
                Ok(())
            }
            Ty::Enum(a) => {
                let id = a.id;
                let tag = self.load_tag(addr, id)?;
                let end = self.new_block("enum.drop.end");
                let mut cases = Vec::new();
                for (vi, v) in self.program.enums[id].variants.iter().enumerate() {
                    if !v.fields.is_empty() {
                        cases.push((vi, self.new_block("enum.drop")));
                    }
                }
                let switch_cases: Vec<(IntValue<'ctx>, BasicBlock<'ctx>)> =
                    cases.iter().map(|(vi, bb)| (self.cx.i32_type().const_int(*vi as u64, false), *bb)).collect();
                self.builder.build_switch(tag, end, &switch_cases).map_err(llvm_err)?;
                for (vi, case) in cases {
                    self.builder.position_at_end(case);
                    let payload = self.enum_payload_ptr(addr, id)?;
                    let vt = self.variant_ty(id, vi);
                    for (fi, fty) in self.variant_tys(id, vi).iter().enumerate() {
                        let below: Vec<Vec<usize>> = moved
                            .iter()
                            .filter(|path| path.len() >= 2 && path[0] == vi && path[1] == fi)
                            .map(|path| path[2..].to_vec())
                            .collect();
                        if !self.needs_drop(fty) || below.iter().any(|path| path.is_empty()) {
                            continue;
                        }
                        let p = self.builder.build_struct_gep(vt, payload, fi as u32, "").map_err(llvm_err)?;
                        self.drop_unmoved_at(p, fty, &below)?;
                    }
                    self.builder.build_unconditional_branch(end).map_err(llvm_err)?;
                }
                self.builder.position_at_end(end);
                Ok(())
            }
            Ty::Array(elem, n) => {
                let n = *n;
                if n == 0 {
                    return Ok(());
                }
                let elem = (**elem).clone();
                let Some(array_t) = self.llvm_ty(ty) else { return Ok(()) };
                let zero = self.usize_ty.const_zero();
                // SAFETY (LLVM): index 0 is within the array (n > 0).
                let data =
                    unsafe { self.builder.build_in_bounds_gep(array_t, addr, &[zero, zero], "") }.map_err(llvm_err)?;
                let len = self.usize_ty.const_int(n, false);
                self.drop_unmoved_elements(data, len, &elem, moved, "array")
            }
            Ty::Heap(inner, alloc) => {
                let inner = (**inner).clone();
                let alloc = alloc.clone();
                let ptr_ty = self.cx.ptr_type(AddressSpace::default());
                let (slot, alloc_addr) = match alloc.allocator_ty() {
                    None => (addr, None),
                    Some(_) => {
                        let heap_ty = self.heap_ty(&alloc).into_struct_type();
                        let a = self.builder.build_struct_gep(heap_ty, addr, 1, "heap.alloc").map_err(llvm_err)?;
                        let p = self.builder.build_struct_gep(heap_ty, addr, 0, "heap.ptr").map_err(llvm_err)?;
                        (p, Some(a))
                    }
                };
                let p = self.builder.build_load(ptr_ty, slot, "heap").map_err(llvm_err)?.into_pointer_value();
                let below: Vec<Vec<usize>> = moved
                    .iter()
                    .filter(|path| path.first() == Some(&tir::MOVED_DEREF))
                    .map(|path| path[1..].to_vec())
                    .collect();
                let is_null = self.builder.build_is_null(p, "").map_err(llvm_err)?;
                let alive = self.builder.build_not(is_null, "").map_err(llvm_err)?;
                let size = self.elem_size(&inner);
                let align = self.value_align(&inner);
                let alloc2 = alloc.clone();
                self.if_then(alive, "heap.drop", move |cg| {
                    if cg.llvm_ty(&inner).is_some() {
                        cg.drop_unmoved_at(p, &inner, &below)?;
                    }
                    let bytes = cg.usize_ty.const_int(size, false);
                    cg.dealloc_in(&alloc2, alloc_addr, p, bytes, align)
                })?;
                self.drop_stored_allocator(&alloc, alloc_addr)
            }
            _ => self.drop_value(addr, ty),
        }
    }

    /// Loops `0..len` over elements at `data`, dropping unmoved elements in index order while honoring moved
    /// constant indices in `moved`.
    fn drop_unmoved_elements(
        &mut self,
        data: PointerValue<'ctx>,
        len: IntValue<'ctx>,
        elem: &Ty,
        moved: &[Vec<usize>],
        prefix: &str,
    ) -> GenResult<()> {
        let Some(elem_t) = self.llvm_ty(elem) else { return Ok(()) };
        if !self.needs_drop(elem) {
            return Ok(());
        }
        let mut steps: Vec<usize> = moved.iter().filter_map(|p| p.first().copied()).collect();
        steps.sort_unstable();
        steps.dedup();
        let index = self.alloca(self.usize_ty.into(), "drop.i")?;
        self.builder.build_store(index, self.usize_ty.const_zero()).map_err(llvm_err)?;
        let header = self.new_block(&format!("{prefix}.drop.cond"));
        let body = self.new_block(&format!("{prefix}.drop.body"));
        let done = self.new_block(&format!("{prefix}.drop.done"));
        let latch = self.new_block(&format!("{prefix}.drop.next"));
        let end = self.new_block(&format!("{prefix}.drop.end"));
        self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
        self.builder.position_at_end(header);
        let i = self.builder.build_load(self.usize_ty, index, "").map_err(llvm_err)?.into_int_value();
        let go = self.builder.build_int_compare(IntPredicate::ULT, i, len, "").map_err(llvm_err)?;
        self.builder.build_conditional_branch(go, body, end).map_err(llvm_err)?;
        self.builder.position_at_end(body);
        // SAFETY (LLVM): i < len.
        let p = unsafe { self.builder.build_in_bounds_gep(elem_t, data, &[i], "") }.map_err(llvm_err)?;
        for step in steps {
            let hit = self.new_block(&format!("{prefix}.drop.moved"));
            let next = self.new_block(&format!("{prefix}.drop.check"));
            let want = self.usize_ty.const_int(step as u64, false);
            let is = self.builder.build_int_compare(IntPredicate::EQ, i, want, "").map_err(llvm_err)?;
            self.builder.build_conditional_branch(is, hit, next).map_err(llvm_err)?;
            self.builder.position_at_end(hit);
            let below: Vec<Vec<usize>> =
                moved.iter().filter(|path| path.first() == Some(&step)).map(|path| path[1..].to_vec()).collect();
            self.drop_unmoved_at(p, elem, &below)?;
            self.builder.build_unconditional_branch(done).map_err(llvm_err)?;
            self.builder.position_at_end(next);
        }
        self.drop_value(p, elem)?;
        self.builder.build_unconditional_branch(done).map_err(llvm_err)?;
        self.builder.position_at_end(done);
        self.builder.build_unconditional_branch(latch).map_err(llvm_err)?;
        self.builder.position_at_end(latch);
        let i = self.builder.build_load(self.usize_ty, index, "").map_err(llvm_err)?.into_int_value();
        let next = self.builder.build_int_add(i, self.usize_ty.const_int(1, false), "").map_err(llvm_err)?;
        self.builder.build_store(index, next).map_err(llvm_err)?;
        self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
        self.builder.position_at_end(end);
        Ok(())
    }

    /// Records a value as a temporary of the current statement.
    pub(super) fn add_temp_value(&mut self, v: Option<BasicValueEnum<'ctx>>, ty: &Ty) -> GenResult<()> {
        if !self.needs_drop(ty) {
            return Ok(());
        }
        let Some(t) = self.llvm_ty(ty) else { return Ok(()) };
        let slot = self.alloca(t, "tmp")?;
        let v = self.need(v, ty);
        self.builder.build_store(slot, v).map_err(llvm_err)?;
        self.add_temp_slot(slot, ty);
        Ok(())
    }

    /// Registers the parts of the value at `place` that the moves in `moved` did not take as temporaries of the
    /// current statement. `moved` holds field paths relative to `place`; an empty path is the whole value. A type
    /// with a `Drop` implementation cannot be taken apart (DR8), so it is never partly moved and is registered whole.
    pub(super) fn add_unmoved_parts(
        &mut self,
        place: PointerValue<'ctx>,
        ty: &Ty,
        moved: &[Vec<usize>],
    ) -> GenResult<()> {
        self.add_temp_slot_moved(place, ty, moved.to_vec());
        Ok(())
    }

    /// Records the value at `slot` as a temporary of the current statement.
    pub(super) fn add_temp_slot(&mut self, slot: PointerValue<'ctx>, ty: &Ty) {
        self.add_temp_slot_moved(slot, ty, Vec::new());
    }

    /// Records the value at `slot` as a temporary of the current statement, skipping any parts listed in `moved`.
    pub(super) fn add_temp_slot_moved(&mut self, slot: PointerValue<'ctx>, ty: &Ty, moved: Vec<Vec<usize>>) {
        if !self.needs_drop(ty) || moved.iter().any(|path| path.is_empty()) {
            return;
        }
        let live = self.mark_temp_live().expect("allocating a drop flag cannot fail");
        self.temps.last_mut().expect("a temporary frame is open").push(TempSlot { slot, ty: ty.clone(), live, moved });
    }

    /// The live flag of a new temporary, set on the current path. The flag is initialized to `false` in the entry
    /// block: a temporary created inside a branch is checked at the end of the enclosing statement, which a path
    /// that never entered that branch also reaches. An uninitialized flag would be `undef` there, and an optimizer
    /// may then "prove" the drop unreachable and delete the rest of the function.
    fn mark_temp_live(&mut self) -> GenResult<PointerValue<'ctx>> {
        let live = self.alloca(self.cx.bool_type().into(), "tmp.live")?;
        self.entry_builder.build_store(live, self.cx.bool_type().const_zero()).map_err(llvm_err)?;
        self.builder.build_store(live, self.cx.bool_type().const_int(1, false)).map_err(llvm_err)?;
        Ok(live)
    }
}
