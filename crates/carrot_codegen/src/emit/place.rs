//! Places: assignment and the address of an lvalue.

use super::{Codegen, GenResult, Mode, llvm_err};
use carrot_tir::place::{constant_index, temp_projection_path};
use carrot_tir::{self as tir, IntTy, Ty};
use inkwell::AddressSpace;
use inkwell::module::Linkage;
use inkwell::values::{BasicValue, BasicValueEnum, PointerValue};

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    /// Reads a place expression in `mode`; a move leaves the place uninitialized and frees a `Heap` whose pointee
    /// was moved out (MV1, MV6), and a move out of a temporary projection records the moved path so the
    /// temporary's unmoved parts drop at statement end (DR5).
    pub(super) fn expr_place(&mut self, e: &'a tir::Expr, mode: Mode) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        let moved_temp = if mode == Mode::Move && !self.is_copy(&e.ty) && self.place_path(e).is_none() {
            temp_projection_path(&self.defs(), e)
        } else {
            None
        };
        let root_moved = moved_temp.as_ref().map(|(root, path)| (*root as *const tir::Expr, path.as_slice()));
        let Some(ptr) = self.place_ptr_with(e, root_moved)? else { return Ok(None) };
        let Some(t) = self.llvm_ty(&e.ty) else { return Ok(None) };
        let v = self.builder.build_load(t, ptr, "").map_err(llvm_err)?;
        v.as_instruction_value().expect("load instruction").set_alignment(1).map_err(|e| e.to_string())?;
        // A whole `*h` move leaves the `Heap`'s drop to free the allocation (MV6): the flag for the pointee says
        // it holds no value, so the drop skips it and frees the buffer exactly once.
        if mode == Mode::Move
            && !self.is_copy(&e.ty)
            && let Some((root, path)) = self.place_path(e)
        {
            self.mark_moved(root, &path);
        }
        Ok(Some(v))
    }

    /// `place = value`: evaluates the value (by the caller), drops the old value (DR4), stores, and marks the place
    /// initialized again. A place behind an index or a `Heap` dereference is not tracked (neither is a place), so
    /// its old value is dropped through its address and no drop flag is touched.
    pub(super) fn assign(&mut self, place: &'a tir::Expr, v: Option<BasicValueEnum<'ctx>>) -> GenResult<()> {
        let Some(ptr) = self.place_ptr(place)? else { return Ok(()) };
        self.assign_at(place, ptr, v)
    }

    /// The store of [`Self::assign`] to `ptr`, the place's address computed already.
    fn assign_at(
        &mut self,
        place: &'a tir::Expr,
        ptr: PointerValue<'ctx>,
        v: Option<BasicValueEnum<'ctx>>,
    ) -> GenResult<()> {
        let Some(_t) = self.llvm_ty(&place.ty) else { return Ok(()) };
        let root = self.place_path(place);
        let crossing = !is_tracked_place(&self.defs(), place);
        if self.needs_drop(&place.ty) {
            match (&root, crossing) {
                (_, true) | (None, false) => self.drop_value(ptr, &place.ty)?,
                (Some((id, path)), false) => self.drop_at(*id, path, &place.ty)?,
            }
        }
        let v = self.need(v, &place.ty);
        self.builder.build_store(ptr, v).map_err(llvm_err)?.set_alignment(1).map_err(|e| e.to_string())?;
        if !crossing && let Some((id, path)) = &root {
            self.set_initialized(*id, path);
        }
        Ok(())
    }

    /// `place op= value` on a built-in type or a raw C pointer (`spec/compound-assignment.md`, CA2, CA3). The value is
    /// evaluated first, then the place's address once; the place is read, the operator applied with the binary
    /// operator's rules, and the result stored. A built-in place has no drop, so no drop flag is touched.
    pub(super) fn compound_assign(
        &mut self,
        op: tir::BinOp,
        place: &'a tir::Expr,
        value: &'a tir::Expr,
        span: carrot_diag::Span,
    ) -> GenResult<()> {
        let v = self.expr_mode(value, Mode::Use)?;
        let Some(ptr) = self.place_ptr(place)? else { return Ok(()) };
        let Some(t) = self.llvm_ty(&place.ty) else { return Ok(()) };
        let old = self.builder.build_load(t, ptr, "").map_err(llvm_err)?;
        old.as_instruction_value().unwrap().set_alignment(1).map_err(|e| e.to_string())?;
        let new = if let Ty::CPtr(_) = place.ty {
            self.pointer_offset(op, Some(old), v, &place.ty, &value.ty)?
        } else {
            self.arith_values(op, &place.ty, Some(old), v, &value.ty, span)?
        };
        let Some(new) = new else { return Ok(()) };
        self.builder.build_store(ptr, new).map_err(llvm_err)?.set_alignment(1).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// `place op= value` on a user type (`spec/compound-assignment.md`, CA5), in the order of CA2: the value is
    /// evaluated first, then the place's address once. That address is the operator's first operand and, after the
    /// call, where the result is stored (the old value is dropped first, DR4). `call` is `Call(f, [place, value])`.
    pub(super) fn op_assign(&mut self, place: &'a tir::Expr, call: &'a tir::Expr) -> GenResult<()> {
        let tir::ExprKind::Call(f, args, _) = &call.kind else {
            let v = self.expr_mode(call, Mode::Move)?;
            return self.assign(place, v);
        };
        let program = self.program;
        let callee = &program.functions[f.0];
        let mut evaluated = vec![None; args.len()];
        for (i, arg) in args.iter().enumerate().skip(1) {
            evaluated[i] = self.call_arg(callee, i, arg)?;
        }
        let ptr = self.place_ptr(place)?;
        if let Some(p) = callee.params.first() {
            let local = &callee.locals[p.0];
            evaluated[0] = if local.by_ref || local.ref_param {
                Some(ptr.unwrap_or_else(|| self.cx.ptr_type(AddressSpace::default()).get_undef()).into())
            } else {
                // The operator interfaces borrow `self` (OP8); a by-value receiver reads the place's value.
                match (ptr, self.llvm_ty(&local.ty)) {
                    (Some(ptr), Some(t)) => Some(self.builder.build_load(t, ptr, "").map_err(llvm_err)?.into()),
                    _ => None,
                }
            };
        }
        let v = self.finish_call(*f, evaluated, &call.ty)?;
        match ptr {
            Some(ptr) => self.assign_at(place, ptr, v),
            None => Ok(()),
        }
    }

    /// Whether `index` is a loop variable known to stay in `0..base.len()` while the current loop body runs.
    fn index_in_bounds(&self, base: &tir::Expr, index: &tir::Expr) -> bool {
        let (tir::ExprKind::Local(index), tir::ExprKind::Local(collection)) = (&index.kind, &base.kind) else {
            return false;
        };
        self.bounds_facts.iter().any(|(i, c)| i == index && c == collection)
    }

    /// Declares one LLVM global for each `static` and `static mut` (`spec/globals.md`, GL1). The static initializer
    /// stores each value before `main` runs, so every global starts zeroed.
    pub(super) fn declare_statics(&mut self) {
        let program = self.program;
        self.statics = vec![None; program.consts.len()];
        for (i, c) in program.consts.iter().enumerate() {
            if c.kind == tir::ConstKind::Const {
                continue;
            }
            let Some(t) = self.llvm_ty(&c.value.ty) else { continue };
            let global = self.module.add_global(t, None, &format!("carrot.static.{}", c.name));
            global.set_initializer(&t.const_zero());
            global.set_linkage(Linkage::Internal);
            self.link_library_static(i, global);
            self.statics[i] = Some(global.as_pointer_value());
        }
    }

    /// The address of a place expression that starts at a local, without spilling anything.
    pub(super) fn direct_place_ptr(&mut self, e: &'a tir::Expr) -> GenResult<Option<PointerValue<'ctx>>> {
        if self.place_path(e).is_none() {
            return Ok(None);
        }
        self.place_ptr(e)
    }

    /// The address of a place expression (a local or an element of one). Other expressions are evaluated into a
    /// temporary slot. `None` for values without storage.
    pub(super) fn place_ptr(&mut self, e: &'a tir::Expr) -> GenResult<Option<PointerValue<'ctx>>> {
        self.place_ptr_with(e, None)
    }

    fn place_ptr_with(
        &mut self,
        e: &'a tir::Expr,
        moved_temp: Option<(*const tir::Expr, &[usize])>,
    ) -> GenResult<Option<PointerValue<'ctx>>> {
        match &e.kind {
            tir::ExprKind::Local(id) => Ok(self.slots[id.0]),
            tir::ExprKind::Static(id) => Ok(self.statics[id.0]),
            tir::ExprKind::Field(base, index) => {
                let base_ptr = self.place_ptr_with(base, moved_temp)?;
                let (Some(ptr), Some(t)) = (base_ptr, self.llvm_ty(&base.ty)) else { return Ok(None) };
                let field = self.c_field_ptr(t, ptr, &base.ty, *index)?;
                Ok(Some(field))
            }
            tir::ExprKind::Index(base, index) => match &base.ty {
                Ty::Array(_, len) => {
                    let len = *len;
                    let base_ptr = self.place_ptr_with(base, moved_temp)?;
                    let i = self.expr_mode(index, Mode::Use)?;
                    let i = self.need_int(i, &Ty::Int(IntTy::Usize));
                    // A constant index in range needs no check, and neither does a loop index from
                    // `for i in 0..xs.len()` (issue #428).
                    let constant = matches!(index.kind, tir::ExprKind::Int(v) if v >= 0 && (v as u64) < len);
                    if !constant && !self.index_in_bounds(base, index) {
                        self.bounds_check(i, self.usize_ty.const_int(len, false), e.span)?;
                    }
                    let (Some(base_ptr), Some(array_t)) = (base_ptr, self.llvm_ty(&base.ty)) else {
                        return Ok(None);
                    };
                    let zero = self.usize_ty.const_int(0, false);
                    // SAFETY (LLVM): the index was checked against the array length above.
                    let ptr = unsafe { self.builder.build_in_bounds_gep(array_t, base_ptr, &[zero, i], "") }
                        .map_err(llvm_err)?;
                    Ok(Some(ptr))
                }
                Ty::Slice(elem) => {
                    let elem = (**elem).clone();
                    let v = self.expr_mode(base, Mode::Use)?;
                    if self.llvm_ty(&base.ty).is_none() {
                        self.expr_mode(index, Mode::Use)?;
                        return Ok(None);
                    }
                    let s = self.need(v, &base.ty).into_struct_value();
                    let ptr =
                        self.builder.build_extract_value(s, 0, "slice.ptr").map_err(llvm_err)?.into_pointer_value();
                    let len = self.builder.build_extract_value(s, 1, "slice.len").map_err(llvm_err)?.into_int_value();
                    let i = self.expr_mode(index, Mode::Use)?;
                    let i = self.need_int(i, &Ty::Int(IntTy::Usize));
                    if !self.index_in_bounds(base, index) {
                        self.bounds_check(i, len, e.span)?;
                    }
                    match self.llvm_ty(&elem) {
                        Some(elem_t) => {
                            // SAFETY (LLVM): the index is in bounds by the check above, or by the elided one.
                            let ptr =
                                unsafe { self.builder.build_in_bounds_gep(elem_t, ptr, &[i], "") }.map_err(llvm_err)?;
                            Ok(Some(ptr))
                        }
                        None => Ok(None),
                    }
                }
                _ if self.list_info(&base.ty).is_some() => {
                    let (elem, _) = self.list_info(&base.ty).expect("checked by the guard");
                    let elem = (*elem).clone();
                    let base_ptr = self.place_ptr_with(base, moved_temp)?;
                    let i = self.expr_mode(index, Mode::Use)?;
                    let i = self.need_int(i, &Ty::Int(IntTy::Usize));
                    let Some(base_ptr) = base_ptr else {
                        return Ok(None);
                    };
                    let data_field =
                        self.builder.build_struct_gep(self.string_ty, base_ptr, 0, "list.ptr").map_err(llvm_err)?;
                    let len_field =
                        self.builder.build_struct_gep(self.string_ty, base_ptr, 1, "list.len").map_err(llvm_err)?;
                    let ptr_ty = self.cx.ptr_type(inkwell::AddressSpace::default());
                    let data = self.builder.build_load(ptr_ty, data_field, "").map_err(llvm_err)?.into_pointer_value();
                    let len = self.builder.build_load(self.usize_ty, len_field, "").map_err(llvm_err)?.into_int_value();
                    if !self.index_in_bounds(base, index) {
                        self.bounds_check(i, len, e.span)?;
                    }
                    match self.llvm_ty(&elem) {
                        Some(elem_t) => {
                            // SAFETY (LLVM): the index is in bounds by the check above, or by the elided one.
                            let p = unsafe { self.builder.build_in_bounds_gep(elem_t, data, &[i], "") }
                                .map_err(llvm_err)?;
                            Ok(Some(p))
                        }
                        None => Ok(None),
                    }
                }
                _ => {
                    // The base diverged; this code is unreachable.
                    self.expr_mode(base, Mode::Use)?;
                    self.expr_mode(index, Mode::Use)?;
                    Ok(None)
                }
            },
            tir::ExprKind::DerefRef(base) => {
                let v = self.expr_mode(base, Mode::Use)?;
                match v {
                    Some(v) => Ok(Some(v.into_pointer_value())),
                    None => Ok(None),
                }
            }
            tir::ExprKind::Deref(base) => {
                let Some(storage) = self.place_ptr_with(base, moved_temp)? else { return Ok(None) };
                let ptr_slot = match &base.ty {
                    Ty::Heap(_, alloc) if alloc.allocator_ty().is_some() => {
                        let heap_ty = self.heap_ty(alloc).into_struct_type();
                        self.builder.build_struct_gep(heap_ty, storage, 0, "heap.ptr").map_err(llvm_err)?
                    }
                    _ => storage,
                };
                let p = self.builder.build_load(self.ptr_ty(), ptr_slot, "heap").map_err(llvm_err)?;
                Ok(Some(p.into_pointer_value()))
            }
            // A view of a place in an `any`: spilled so the callee can borrow it, but never dropped (AN3).
            tir::ExprKind::AnyView { place, vtable, .. } => {
                let view = self.any_view(place, *vtable)?;
                let slot = self.alloca(self.any_ty.into(), "any.view")?;
                self.builder.build_store(slot, view).map_err(llvm_err)?;
                Ok(Some(slot))
            }
            tir::ExprKind::PtrDeref(base) => {
                let Some(v) = self.expr_mode(base, Mode::Use)? else { return Ok(None) };
                let ptr = v.into_pointer_value();
                if self.undefined_checks {
                    self.check_raw_pointer(ptr, &e.ty, e.span)?;
                }
                Ok(Some(ptr))
            }
            _ => {
                let v = self.expr_mode(e, Mode::Use)?;
                match self.llvm_ty(&e.ty) {
                    Some(t) => {
                        let slot = self.alloca(t, "tmp")?;
                        let v = self.need(v, &e.ty);
                        self.builder.build_store(slot, v).map_err(llvm_err)?;
                        let moved = match moved_temp {
                            Some((root, path)) if std::ptr::eq(e, root) => vec![path.to_vec()],
                            _ => Vec::new(),
                        };
                        // The value is a temporary of the statement that contains this expression (DR5).
                        self.add_temp_slot_moved(slot, &e.ty, moved);
                        Ok(Some(slot))
                    }
                    None => Ok(None),
                }
            }
        }
    }
}

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    /// `--sanitize=undefined`: a `CPtr` about to be dereferenced must be non-null and aligned for the type it points
    /// at, or the program panics at the dereference (`spec/sanitizers.md`, SAN4). Both are undefined behavior in
    /// the LLVM IR a dereference becomes, so the check is the only place they can be reported.
    fn check_raw_pointer(&mut self, ptr: PointerValue<'ctx>, pointee: &Ty, span: carrot_diag::Span) -> GenResult<()> {
        let null = self.builder.build_is_not_null(ptr, "").map_err(llvm_err)?;
        self.check(null, "null pointer dereference", span)?;
        let align = self.llvm_ty(pointee).map_or(1, |t| u64::from(self.target_data.get_abi_alignment(&t)));
        if align > 1 {
            let address = self.builder.build_ptr_to_int(ptr, self.usize_ty, "").map_err(llvm_err)?;
            let mask = self.usize_ty.const_int(align - 1, false);
            let low = self.builder.build_and(address, mask, "").map_err(llvm_err)?;
            let aligned = self
                .builder
                .build_int_compare(inkwell::IntPredicate::EQ, low, self.usize_ty.const_zero(), "")
                .map_err(llvm_err)?;
            self.check(
                aligned,
                &format!("misaligned pointer dereference: `{pointee}` needs {align}-byte alignment"),
                span,
            )?;
        }
        Ok(())
    }
}

/// A local, possibly followed by fields, indexing, and dereferences: its storage outlives the current statement.
/// A reference dereference is always a place, even when the reference came from a call (a user `Index`
/// implementation returns one, `spec/operators.md` OP9): the referent belongs to someone else's storage, so
/// reading it must not record a temporary drop.
pub(super) fn is_place(e: &tir::Expr) -> bool {
    match &e.kind {
        tir::ExprKind::Local(_) | tir::ExprKind::DerefRef(_) | tir::ExprKind::PtrDeref(_) => true,
        tir::ExprKind::Field(base, _) | tir::ExprKind::Index(base, _) | tir::ExprKind::Deref(base) => is_place(base),
        _ => false,
    }
}

/// An expression whose `Mode::Use` evaluation reads storage without transferring ownership: either a place that
/// outlives the statement (`is_place`), a `static`, or a projection whose temporary base `place_ptr` already
/// registered in `self.temps`.
pub(super) fn is_lvalue(e: &tir::Expr) -> bool {
    matches!(
        e.kind,
        tir::ExprKind::Local(_)
            | tir::ExprKind::Static(_)
            | tir::ExprKind::Field(..)
            | tir::ExprKind::Index(..)
            | tir::ExprKind::Deref(..)
            | tir::ExprKind::PtrDeref(_)
            | tir::ExprKind::DerefRef(_)
    )
}

/// A place whose path the drop flags follow: a local, its fields, constant array and `List` indices, and the
/// fields of a `Heap` pointee.
pub(super) fn is_tracked_place(defs: &carrot_tir::TypeDefs, e: &tir::Expr) -> bool {
    match &e.kind {
        tir::ExprKind::Local(_) => true,
        tir::ExprKind::Field(base, _) => is_tracked_place(defs, base),
        tir::ExprKind::Index(base, index) => {
            is_tracked_place(defs, base)
                && (matches!(base.ty, Ty::Array(..)) || defs.list_parts(&base.ty).is_some())
                && constant_index(index).is_some()
        }
        tir::ExprKind::Deref(base) => is_tracked_place(defs, base) && matches!(base.ty, Ty::Heap(_, _)),
        _ => false,
    }
}
