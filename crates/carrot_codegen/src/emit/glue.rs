//! Drop and clone glue.

use super::{Codegen, GenResult, Glue, SavedContext, llvm_err};
use carrot_tir::Ty;
use inkwell::basic_block::BasicBlock;
use inkwell::module::Linkage;
use inkwell::values::{FunctionValue, IntValue, PointerValue};
use inkwell::{AddressSpace, IntPredicate};

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    pub(super) fn drop_glue(&mut self, ty: &Ty) -> FunctionValue<'ctx> {
        let key = self.glue_key(true, ty);
        if let Some(&f) = self.glue_index.get(&(Glue::Drop, key.clone())) {
            return f;
        }
        let void = self.cx.void_type();
        let ptr = self.cx.ptr_type(AddressSpace::default());
        let name = format!("carrot.drop.{}", self.glue.len());
        let f = self.module.add_function(&name, void.fn_type(&[ptr.into()], false), Some(Linkage::Internal));
        self.glue_index.insert((Glue::Drop, key.clone()), f);
        self.glue.push((Glue::Drop, key, ty.clone(), f));
        self.pending_glue.push((Glue::Drop, ty.clone(), f));
        f
    }

    pub(super) fn clone_glue(&mut self, ty: &Ty) -> FunctionValue<'ctx> {
        let key = self.glue_key(false, ty);
        if let Some(&f) = self.glue_index.get(&(Glue::Clone, key.clone())) {
            return f;
        }
        let void = self.cx.void_type();
        let ptr = self.cx.ptr_type(AddressSpace::default());
        let name = format!("carrot.clone.{}", self.glue.len());
        let f =
            self.module.add_function(&name, void.fn_type(&[ptr.into(), ptr.into()], false), Some(Linkage::Internal));
        self.glue_index.insert((Glue::Clone, key.clone()), f);
        self.glue.push((Glue::Clone, key, ty.clone(), f));
        self.pending_glue.push((Glue::Clone, ty.clone(), f));
        f
    }

    pub(super) fn hash_glue(&mut self, ty: &Ty) -> FunctionValue<'ctx> {
        let key = format!("{ty:?}");
        if let Some(&f) = self.glue_index.get(&(Glue::Hash, key.clone())) {
            return f;
        }
        let i64_ty = self.cx.i64_type();
        let ptr = self.cx.ptr_type(AddressSpace::default());
        let name = format!("carrot.hash.{}", self.glue.len());
        let f = self.module.add_function(
            &name,
            i64_ty.fn_type(&[ptr.into(), i64_ty.into()], false),
            Some(Linkage::Internal),
        );
        self.glue_index.insert((Glue::Hash, key.clone()), f);
        self.glue.push((Glue::Hash, key, ty.clone(), f));
        self.pending_glue.push((Glue::Hash, ty.clone(), f));
        f
    }

    /// The outlined drop of a value whose flags are passed in: one function per type and sorted relative flag paths.
    /// Each parameter after the value pointer is one `i1` flag, in the order of `paths`.
    pub(super) fn flagged_drop_glue(&mut self, ty: &Ty, paths: &[Vec<usize>]) -> FunctionValue<'ctx> {
        let key = format!("{}|{:?}", self.glue_key(true, ty), paths);
        if let Some(&f) = self.flagged_drops.get(&key) {
            return f;
        }
        let void = self.cx.void_type();
        let ptr = self.cx.ptr_type(AddressSpace::default());
        let mut params: Vec<inkwell::types::BasicMetadataTypeEnum<'ctx>> = Vec::with_capacity(paths.len() + 1);
        params.push(ptr.into());
        for _ in paths {
            params.push(self.cx.bool_type().into());
        }
        let name = format!("carrot.drop.flagged.{}", self.flagged_drops.len());
        let f = self.module.add_function(&name, void.fn_type(&params, false), Some(Linkage::Internal));
        self.flagged_drops.insert(key, f);
        self.pending_flagged_drops.push((ty.clone(), paths.to_vec(), f));
        f
    }

    pub(super) fn flagged_drop_body(
        &mut self,
        value: FunctionValue<'ctx>,
        ty: &Ty,
        paths: &[Vec<usize>],
    ) -> GenResult<()> {
        self.start_glue(value)?;
        let ptr = value.get_nth_param(0).expect("a flagged drop takes a value pointer").into_pointer_value();
        let params: Vec<(Vec<usize>, IntValue<'ctx>)> = paths
            .iter()
            .enumerate()
            .map(|(i, path)| {
                let flag =
                    value.get_nth_param(i as u32 + 1).expect("a flagged drop takes one flag per path").into_int_value();
                (path.clone(), flag)
            })
            .collect();
        self.drop_at_flags(&params, &[], ty, ptr)?;
        self.finish_glue()?;
        Ok(())
    }

    /// The identity of a type's drop glue: a user `Drop` method belongs to one type, and a type without one drops
    /// exactly what its (recursively keyed) fields drop, so identical shapes share their glue (issue #426).
    /// [`Codegen::drop_key`] (`for_drop`) or [`Codegen::structural_key`], made once per type.
    fn glue_key(&self, for_drop: bool, ty: &Ty) -> String {
        if let Some(key) = self.glue_keys.borrow().get(&(for_drop, ty.clone())) {
            return key.clone();
        }
        let key = if for_drop { self.drop_key(ty) } else { self.structural_key(ty) };
        self.glue_keys.borrow_mut().insert((for_drop, ty.clone()), key.clone());
        key
    }

    fn drop_key(&self, ty: &Ty) -> String {
        match ty {
            // The id matters: same-named types in different modules (two `Guard`s) are different types.
            Ty::Struct(a) if self.program.structs[a.id].drop_method.is_some() => {
                format!("drop.{}#{}", a.name, a.id)
            }
            Ty::Enum(a) if self.program.enums[a.id].drop_method.is_some() => format!("drop.{}#{}", a.name, a.id),
            _ => self.drop_key_in(ty, &mut Vec::new()),
        }
    }

    fn drop_key_in(&self, ty: &Ty, seen: &mut Vec<String>) -> String {
        self.structural_key_in(ty, seen, true)
    }

    /// A type's shape, ignoring the names of structs and enums: two types with the same key clone field by field
    /// the same way and have the same generated layout. A type that contains itself (through `Heap`) is cut off
    /// with `rec`, so the key terminates and still distinguishes the non-recursive parts.
    ///
    /// With `for_drop`, a hand-written `clone` does not stand in for the type's fields: two instantiations of
    /// one generic enum (`Option<Guard>` here, `Option<Other>` there) drop their payloads differently, so
    /// sharing drop glue by clone identity dropped the wrong payload type (issue #1415). Drop-method types key
    /// by name and id instead, at every depth.
    /// Allocator-aware containers also key by the allocator's exact identity: equally shaped allocator values
    /// can call different allocation methods, and `Global` has no stored allocator field (AL7).
    fn structural_key(&self, ty: &Ty) -> String {
        self.structural_key_in(ty, &mut Vec::new(), false)
    }

    fn structural_key_in(&self, ty: &Ty, seen: &mut Vec<String>, for_drop: bool) -> String {
        let identity = format!("{ty:?}");
        if seen.contains(&identity) {
            return "rec".to_string();
        }
        seen.push(identity);
        let key = self.structural_key_uncached(ty, seen, for_drop);
        seen.pop();
        key
    }

    fn structural_key_uncached(&self, ty: &Ty, seen: &mut Vec<String>, for_drop: bool) -> String {
        match ty {
            Ty::Tuple(fields) => {
                let parts: Vec<String> = fields.iter().map(|f| self.structural_key_in(f, seen, for_drop)).collect();
                format!("({})", parts.join(","))
            }
            Ty::Array(inner, n) => format!("[{},{}]", self.structural_key_in(inner, seen, for_drop), n),
            Ty::Struct(_) if self.list_info(ty).is_some() => {
                let (inner, alloc) = self.list_info(ty).expect("a list");
                format!("List<{},{alloc:?}>", self.structural_key_in(&inner, seen, for_drop))
            }
            Ty::Struct(_) if self.list_iter_info(ty).is_some() => {
                let (inner, alloc) = self.list_iter_info(ty).expect("a list iterator");
                format!("ListIntoIter<{},{alloc:?}>", self.structural_key_in(&inner, seen, for_drop))
            }
            Ty::Struct(_) if self.map_info(ty).is_some() => {
                let (k, v, alloc) = self.map_info(ty).expect("a map");
                format!(
                    "Map<{},{},{alloc:?}>",
                    self.structural_key_in(&k, seen, for_drop),
                    self.structural_key_in(&v, seen, for_drop)
                )
            }
            Ty::Heap(inner, alloc) => format!("Heap<{},{alloc:?}>", self.structural_key_in(inner, seen, for_drop)),
            Ty::Ref { mutable, inner } => {
                format!("&{}{}", if *mutable { "mut " } else { "" }, self.structural_key_in(inner, seen, for_drop))
            }
            Ty::Struct(a) if for_drop && self.program.structs[a.id].drop_method.is_some() => {
                format!("drop.{}#{}", a.name, a.id)
            }
            Ty::Enum(a) if for_drop && self.program.enums[a.id].drop_method.is_some() => {
                format!("drop.{}#{}", a.name, a.id)
            }
            // A type with a hand-written `clone` is told apart by name: its glue is that call, not its fields.
            Ty::Struct(a) if !for_drop && self.program.structs[a.id].derives.clone_method.is_some() => {
                format!("clone.{}", a.name)
            }
            Ty::Enum(a) if !for_drop && self.program.enums[a.id].derives.clone_method.is_some() => {
                format!("clone.{}", a.name)
            }
            Ty::Struct(a) => {
                let mut parts = Vec::new();
                for field in &self.program.structs[a.id].fields {
                    parts.push(self.structural_key_in(&field.ty, seen, for_drop));
                }
                format!("struct({})", parts.join(","))
            }
            Ty::Enum(a) => {
                let mut variants = Vec::new();
                for variant in &self.program.enums[a.id].variants {
                    let mut fields = Vec::new();
                    for field in &variant.fields {
                        fields.push(self.structural_key_in(&field.ty, seen, for_drop));
                    }
                    variants.push(fields.join(","));
                }
                format!("enum({})", variants.join("|"))
            }
            other => format!("{other:?}"),
        }
    }

    pub(super) fn drop_glue_body(&mut self, value: FunctionValue<'ctx>, ty: &Ty) -> GenResult<()> {
        self.start_glue(value)?;
        let ptr = value.get_nth_param(0).expect("the drop glue takes one pointer").into_pointer_value();
        // The glue body itself expands an enum: call sites reach it through `drop_value`'s outlined call.
        self.drop_value_inner(ptr, ty, false)?;
        self.finish_glue()?;
        Ok(())
    }

    pub(super) fn clone_glue_body(&mut self, value: FunctionValue<'ctx>, ty: &Ty) -> GenResult<()> {
        self.start_glue(value)?;
        let dst = value.get_nth_param(0).expect("clone takes a destination").into_pointer_value();
        let src = value.get_nth_param(1).expect("clone takes a source").into_pointer_value();
        self.clone_value(dst, src, ty)?;
        self.finish_glue()?;
        Ok(())
    }

    pub(super) fn hash_glue_body(&mut self, value: FunctionValue<'ctx>, ty: &Ty) -> GenResult<()> {
        self.start_glue(value)?;
        let ptr = value.get_nth_param(0).expect("hash takes a value pointer").into_pointer_value();
        let acc = value.get_nth_param(1).expect("hash takes a state").into_int_value();
        let result = self.hash_at(ptr, ty, acc)?;
        self.finish_glue_with(Some(result.into()))?;
        Ok(())
    }

    pub(super) fn start_glue(&mut self, value: FunctionValue<'ctx>) -> GenResult<()> {
        let saved_position = self.builder.get_insert_block();
        let saved_entry = self.entry_builder.get_insert_block();
        self.context = Some(SavedContext {
            position: saved_position,
            entry: saved_entry,
            function: self.function,
            locals: self.locals,
            ret: self.ret,
            scopes: std::mem::take(&mut self.scopes),
            temps: std::mem::take(&mut self.temps),
            flags: std::mem::take(&mut self.flags),
            loops: std::mem::take(&mut self.loops),
            debug_scope: self.debug.as_ref().and_then(|db| db.scope),
            debug_file: self.debug.as_ref().and_then(|db| db.file),
            debug_entry: self.debug_entry,
            debug_fn_location: self.debug.as_ref().and_then(|db| db.fn_location),
            debug_vars: self.debug.as_mut().map_or(Vec::new(), |db| std::mem::take(&mut db.vars)),
            debug_kills: self.debug.as_mut().map_or(Vec::new(), |db| std::mem::take(&mut db.kills)),
            dead_locals: std::mem::take(&mut self.dead_locals),
            bounds_facts: std::mem::take(&mut self.bounds_facts),
            return_env: self.return_env.take(),
            return_consume: self.return_consume.take(),
        });
        let entry = self.cx.append_basic_block(value, "entry");
        let body = self.cx.append_basic_block(value, "body");
        self.entry_builder.position_at_end(entry);
        self.builder.position_at_end(body);
        // Glue is compiler-generated: it has no source locations and no debug variables.
        if let Some(db) = self.debug.as_mut() {
            db.scope = None;
            db.file = None;
            db.fn_location = None;
        }
        self.debug_entry = None;
        self.builder.unset_current_debug_location();
        self.function = Some(value);
        self.locals = &[];
        self.ret = &Ty::Unit;
        self.scopes = vec![Vec::new()];
        self.temps = vec![Vec::new()];
        self.loops.clear();
        self.flags.clear();
        self.return_consume = None;
        Ok(())
    }

    pub(super) fn finish_glue(&mut self) -> GenResult<()> {
        self.finish_glue_with(None)
    }

    pub(super) fn finish_glue_with(&mut self, ret: Option<inkwell::values::BasicValueEnum<'ctx>>) -> GenResult<()> {
        let value = self.current_fn();
        match ret {
            Some(v) => self.builder.build_return(Some(&v)).map_err(llvm_err)?,
            None => self.builder.build_return(None).map_err(llvm_err)?,
        };
        let entry = value.get_first_basic_block().expect("glue has an entry block");
        self.entry_builder
            .build_unconditional_branch(entry.get_next_basic_block().expect("glue has a body"))
            .map_err(llvm_err)?;
        let ctx = self.context.take().expect("inside a glue body");
        self.function = ctx.function;
        self.locals = ctx.locals;
        self.ret = ctx.ret;
        self.scopes = ctx.scopes;
        self.temps = ctx.temps;
        self.flags = ctx.flags;
        self.loops = ctx.loops;
        if let Some(db) = self.debug.as_mut() {
            db.scope = ctx.debug_scope;
            db.file = ctx.debug_file;
            db.fn_location = ctx.debug_fn_location;
            db.vars = ctx.debug_vars;
            db.kills = ctx.debug_kills;
        }
        self.debug_entry = ctx.debug_entry;
        self.dead_locals = ctx.dead_locals;
        self.bounds_facts = ctx.bounds_facts;
        self.return_env = ctx.return_env;
        self.return_consume = ctx.return_consume;
        if let Some(position) = ctx.position {
            self.builder.position_at_end(position);
        }
        if let Some(entry) = ctx.entry {
            self.entry_builder.position_at_end(entry);
        }
        Ok(())
    }

    /// Drops the fully initialized value at `addr` (DR2). Does not look at drop flags: the caller knows the value
    /// is initialized, or has already checked the flag for it.
    pub(super) fn drop_value(&mut self, addr: PointerValue<'ctx>, ty: &Ty) -> GenResult<()> {
        self.drop_value_inner(addr, ty, true)
    }

    /// Drops a value nested in a glue body: an enum still goes through its own shared glue (so a wide enum's
    /// switch stays out of every enclosing drop body, issue #1415), while every other type expands in place, so
    /// structurally equal structs keep sharing one drop-glue function (issue #426).
    fn drop_nested_value(&mut self, addr: PointerValue<'ctx>, ty: &Ty) -> GenResult<()> {
        if !self.needs_drop(ty) {
            return Ok(());
        }
        if matches!(ty, Ty::Enum(_)) {
            let glue = self.drop_glue(ty);
            return self.builder.build_call(glue, &[addr.into()], "").map_err(llvm_err).map(|_| ());
        }
        self.drop_value_inner(addr, ty, false)
    }

    /// `drop_value` with the top-level case chosen by `outline`: call sites outline a struct, tuple, enum, array,
    /// list, or map drop to its shared glue function (issue #1415 — inlining the per-variant switch at every drop
    /// site made wide enums' functions grow with sites × variants, and the same applies to lists, maps, and
    /// aggregate fields with drop glue), while a glue body (`outline == false`) expands the value. Nested enums
    /// still outline through [`Self::drop_nested_value`], so a glue body stays flat and a drop site is one call.
    fn drop_value_inner(&mut self, addr: PointerValue<'ctx>, ty: &Ty, outline: bool) -> GenResult<()> {
        if outline && self.needs_drop(ty) && matches!(ty, Ty::Struct(_) | Ty::Tuple(_) | Ty::Enum(_) | Ty::Array(..)) {
            let glue = self.drop_glue(ty);
            return self.builder.build_call(glue, &[addr.into()], "").map_err(llvm_err).map(|_| ());
        }
        let ptr_ty = self.cx.ptr_type(AddressSpace::default());
        match ty {
            Ty::Struct(_) if self.map_info(ty).is_some() => {
                let (key, value, alloc) = self.map_info(ty).expect("a map");
                let (key, value, alloc) = (&key, &value, &alloc);
                let (key, value, alloc) = ((**key).clone(), (**value).clone(), alloc.clone());
                self.drop_map(addr, &key, &value, &alloc)
            }
            Ty::Struct(_) if self.list_info(ty).is_some() => {
                let (elem, alloc) = self.list_info(ty).expect("a list");
                self.drop_sequence(addr, &elem, &alloc, "list")
            }
            Ty::Struct(_) if self.list_iter_info(ty).is_some() => {
                let (elem, alloc) = self.list_iter_info(ty).expect("a list iterator");
                self.drop_list_into_iter(addr, &elem, &alloc)
            }
            Ty::Unit | Ty::Bool | Ty::Char | Ty::Int(_) | Ty::Float(_) | Ty::Str | Ty::Never | Ty::Error => Ok(()),
            // A projection is resolved before code generation and owns nothing on its own.
            Ty::Param(_) | Ty::Const(_) | Ty::Projection { .. } | Ty::TryFromError { .. } | Ty::FieldOf { .. } => {
                Ok(())
            }
            // A reference, a slice, or a raw pointer is a view of someone else's storage: dropping it does
            // nothing.
            Ty::Ref { .. } | Ty::Slice(_) | Ty::CPtr(_) => Ok(()),

            // A closure owns its capture record; its destructor drops the moved-in captures and frees it.
            Ty::Fn { .. } => {
                let v =
                    self.builder.build_load(self.closure_ty, addr, "closure").map_err(llvm_err)?.into_struct_value();
                let env = self.builder.build_extract_value(v, 1, "").map_err(llvm_err)?.into_pointer_value();
                let drop = self.builder.build_extract_value(v, 2, "").map_err(llvm_err)?.into_pointer_value();
                let drop_ty = self.cx.void_type().fn_type(&[ptr_ty.into()], false);
                self.builder.build_indirect_call(drop_ty, drop, &[env.into()], "").map_err(llvm_err)?;
                Ok(())
            }
            // A box owns its heap allocation: run the concrete type's drop through the vtable, then free it.
            Ty::Any(a) => {
                // `AnyRef::id` is the vtable layout's index; `iface` is the checker's interface index.
                let vtable_ty = self.vtable_struct_ty(a.id);
                let v = self.builder.build_load(self.any_ty, addr, "any").map_err(llvm_err)?.into_struct_value();
                let data = self.builder.build_extract_value(v, 0, "any.data").map_err(llvm_err)?.into_pointer_value();
                let vtable =
                    self.builder.build_extract_value(v, 1, "any.vtable").map_err(llvm_err)?.into_pointer_value();
                let drop_ptr = self.builder.build_struct_gep(vtable_ty, vtable, 1, "any.drop").map_err(llvm_err)?;
                let drop =
                    self.builder.build_load(ptr_ty, drop_ptr, "any.drop").map_err(llvm_err)?.into_pointer_value();
                let drop_ty = self.cx.void_type().fn_type(&[ptr_ty.into()], false);
                self.builder.build_indirect_call(drop_ty, drop, &[data.into()], "").map_err(llvm_err)?;
                self.builder.build_call(self.rt.free, &[data.into()], "").map_err(llvm_err)?;
                Ok(())
            }
            Ty::String => {
                let s = self.builder.build_load(self.string_ty, addr, "s").map_err(llvm_err)?.into_struct_value();
                let p = self.builder.build_extract_value(s, 0, "").map_err(llvm_err)?;
                let cap = self.builder.build_extract_value(s, 2, "").map_err(llvm_err)?;
                self.builder.build_call(self.rt.string_free, &[p.into(), cap.into()], "").map_err(llvm_err)?;
                Ok(())
            }
            Ty::Heap(inner, alloc) => {
                let (inner, alloc) = ((**inner).clone(), alloc.clone());
                let (heap_ty, alloc_addr) = match alloc.allocator_ty() {
                    None => (addr, None),
                    Some(ty) => {
                        let ty = ty.clone();
                        let h = self.heap_ty(&alloc);
                        let h = h.into_struct_type();
                        let a = self.builder.build_struct_gep(h, addr, 1, "heap.alloc").map_err(llvm_err)?;
                        let p = self.builder.build_struct_gep(h, addr, 0, "heap.ptr").map_err(llvm_err)?;
                        let _ = ty;
                        (p, Some(a))
                    }
                };
                let p = self.builder.build_load(ptr_ty, heap_ty, "heap").map_err(llvm_err)?.into_pointer_value();
                let size = self.llvm_ty(&inner).map(|t| self.target_data.get_abi_size(&t)).unwrap_or(0).max(1);
                let align = self.value_align(&inner);
                let (inner2, alloc2, alloc_addr2) = (inner.clone(), alloc.clone(), alloc_addr);
                let is_null = self.builder.build_is_null(p, "").map_err(llvm_err)?;
                let alive = self.builder.build_not(is_null, "").map_err(llvm_err)?;
                self.if_then(alive, "heap.drop", move |cg| {
                    if cg.needs_drop(&inner2) {
                        let glue = cg.drop_glue(&inner2);
                        cg.builder.build_call(glue, &[p.into()], "").map_err(llvm_err)?;
                    }
                    let bytes = cg.usize_ty.const_int(size, false);
                    cg.dealloc_in(&alloc2, alloc_addr2, p, bytes, align)
                })?;
                self.drop_stored_allocator(&alloc, alloc_addr)
            }
            Ty::Struct(a) => {
                if let Some(m) = self.program.structs[a.id].drop_method {
                    self.builder.build_call(self.functions[m.0], &[addr.into()], "").map_err(llvm_err)?;
                }
                let st = self.llvm_ty(ty).expect("a struct has a type").into_struct_type();
                for (i, fty) in self.field_tys(ty).iter().enumerate() {
                    if !self.needs_drop(fty) {
                        continue;
                    }
                    let f = self.builder.build_struct_gep(st, addr, i as u32, "").map_err(llvm_err)?;
                    self.drop_nested_value(f, fty)?;
                }
                Ok(())
            }
            Ty::Tuple(ts) => {
                let ts = ts.clone();
                let st = self.llvm_ty(ty).expect("a tuple has a type").into_struct_type();
                for (i, fty) in ts.iter().enumerate() {
                    if !self.needs_drop(fty) {
                        continue;
                    }
                    let f = self.builder.build_struct_gep(st, addr, i as u32, "").map_err(llvm_err)?;
                    self.drop_nested_value(f, fty)?;
                }
                Ok(())
            }
            Ty::Enum(a) => {
                let id = a.id;
                if let Some(m) = self.program.enums[id].drop_method {
                    self.builder.build_call(self.functions[m.0], &[addr.into()], "").map_err(llvm_err)?;
                }
                self.drop_enum_fields(addr, id)
            }
            Ty::Array(elem, n) => {
                let n = *n;
                if n == 0 || !self.needs_drop(elem) {
                    return Ok(());
                }
                let elem = (**elem).clone();
                let array_t = self.llvm_ty(ty).expect("an array has a type");
                let zero = self.usize_ty.const_zero();
                let index = self.alloca(self.usize_ty.into(), "drop.i")?;
                self.builder.build_store(index, self.usize_ty.const_zero()).map_err(llvm_err)?;
                let header = self.new_block("array.drop.cond");
                let body = self.new_block("array.drop.body");
                let exit = self.new_block("array.drop.end");
                self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
                self.builder.position_at_end(header);
                let i = self.builder.build_load(self.usize_ty, index, "").map_err(llvm_err)?.into_int_value();
                let go = self
                    .builder
                    .build_int_compare(IntPredicate::ULT, i, self.usize_ty.const_int(n, false), "")
                    .map_err(llvm_err)?;
                self.builder.build_conditional_branch(go, body, exit).map_err(llvm_err)?;
                self.builder.position_at_end(body);
                // SAFETY (LLVM): i < n. The first index walks the array value from the pointer; the second
                // selects the element.
                let p = unsafe { self.builder.build_in_bounds_gep(array_t, addr, &[zero, i], "") }.map_err(llvm_err)?;
                self.drop_nested_value(p, &elem)?;
                let next = self.builder.build_int_add(i, self.usize_ty.const_int(1, false), "").map_err(llvm_err)?;
                self.builder.build_store(index, next).map_err(llvm_err)?;
                self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
                self.builder.position_at_end(exit);
                Ok(())
            }
        }
    }

    /// Switches on the tag of the enum at `addr` and drops the active variant's fields, in field order.
    pub(super) fn drop_enum_fields(&mut self, addr: PointerValue<'ctx>, id: usize) -> GenResult<()> {
        let tag = self.load_tag(addr, id)?;
        let end = self.new_block("enum.drop.end");
        let mut cases = Vec::new();
        for (vi, v) in self.program.enums[id].variants.iter().enumerate() {
            if v.fields.is_empty() {
                continue;
            }
            cases.push((vi, self.new_block("enum.drop")));
        }
        let switch_cases: Vec<(IntValue<'ctx>, BasicBlock<'ctx>)> =
            cases.iter().map(|(vi, bb)| (self.cx.i32_type().const_int(*vi as u64, false), *bb)).collect();
        self.builder.build_switch(tag, end, &switch_cases).map_err(llvm_err)?;
        for (vi, case) in cases {
            self.builder.position_at_end(case);
            let payload = self.enum_payload_ptr(addr, id)?;
            let vt = self.variant_ty(id, vi);
            for (fi, fty) in self.variant_tys(id, vi).iter().enumerate() {
                if !self.needs_drop(fty) {
                    continue;
                }
                let f = self.builder.build_struct_gep(vt, payload, fi as u32, "").map_err(llvm_err)?;
                self.drop_value(f, fty)?;
            }
            self.builder.build_unconditional_branch(end).map_err(llvm_err)?;
        }
        self.builder.position_at_end(end);
        Ok(())
    }

    /// Drops the elements of a list or map at `addr` in index order, then frees its buffer. A list and a map
    /// have the layout `{ ptr, len, cap }`, like a `String`.
    fn drop_sequence(
        &mut self,
        addr: PointerValue<'ctx>,
        elem: &Ty,
        alloc: &carrot_tir::Alloc,
        name: &str,
    ) -> GenResult<()> {
        let ptr_ty = self.cx.ptr_type(AddressSpace::default());
        let seq_ty = self.seq_ty(alloc);
        let ptr_field = self.builder.build_struct_gep(seq_ty, addr, 0, "").map_err(llvm_err)?;
        let len_field = self.builder.build_struct_gep(seq_ty, addr, 1, "").map_err(llvm_err)?;
        let cap_field = self.builder.build_struct_gep(seq_ty, addr, 2, "").map_err(llvm_err)?;
        let base = self.builder.build_load(ptr_ty, ptr_field, "").map_err(llvm_err)?.into_pointer_value();
        let len = self.builder.build_load(self.usize_ty, len_field, "").map_err(llvm_err)?.into_int_value();
        let cap = self.builder.build_load(self.usize_ty, cap_field, "").map_err(llvm_err)?.into_int_value();
        let alloc_addr = match alloc.allocator_ty() {
            Some(_) => Some(self.builder.build_struct_gep(seq_ty, addr, 3, "seq.alloc").map_err(llvm_err)?),
            None => None,
        };
        if self.needs_drop(elem) && self.llvm_ty(elem).is_some() {
            let elem = elem.clone();
            let elem_t = self.llvm_ty(&elem).expect("checked above");
            let index = self.alloca(self.usize_ty.into(), "drop.i")?;
            self.builder.build_store(index, self.usize_ty.const_zero()).map_err(llvm_err)?;
            let header = self.new_block(&format!("{name}.drop.cond"));
            let body = self.new_block(&format!("{name}.drop.body"));
            let exit = self.new_block(&format!("{name}.drop.end"));
            self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
            self.builder.position_at_end(header);
            let i = self.builder.build_load(self.usize_ty, index, "").map_err(llvm_err)?.into_int_value();
            let go = self.builder.build_int_compare(IntPredicate::ULT, i, len, "").map_err(llvm_err)?;
            self.builder.build_conditional_branch(go, body, exit).map_err(llvm_err)?;
            self.builder.position_at_end(body);
            // SAFETY (LLVM): i < len.
            let p = unsafe { self.builder.build_in_bounds_gep(elem_t, base, &[i], "") }.map_err(llvm_err)?;
            let glue = self.drop_glue(&elem);
            self.builder.build_call(glue, &[p.into()], "").map_err(llvm_err)?;
            let next = self.builder.build_int_add(i, self.usize_ty.const_int(1, false), "").map_err(llvm_err)?;
            self.builder.build_store(index, next).map_err(llvm_err)?;
            self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
            self.builder.position_at_end(exit);
        }
        let size = self.usize_ty.const_int(self.elem_size(elem), false);
        let bytes = self.builder.build_int_mul(cap, size, "").map_err(llvm_err)?;
        let align = self.value_align(elem);
        self.dealloc_in(alloc, alloc_addr, base, bytes, align)?;
        self.drop_stored_allocator(alloc, alloc_addr)
    }

    /// Deep-copies the value at `src` into `dst` (the compiler-derived `clone`).
    pub(super) fn clone_value(&mut self, dst: PointerValue<'ctx>, src: PointerValue<'ctx>, ty: &Ty) -> GenResult<()> {
        if self.llvm_ty(ty).is_none() {
            return Ok(());
        }
        let ptr_ty = self.cx.ptr_type(AddressSpace::default());
        let by_hand = match ty {
            Ty::Struct(a) => self.program.structs[a.id].derives.clone_method,
            Ty::Enum(a) => self.program.enums[a.id].derives.clone_method,
            _ => None,
        };
        if let Some(method) = by_hand {
            let call = self.builder.build_call(self.functions[method.0], &[src.into()], "clone").map_err(llvm_err)?;
            let copy = call.try_as_basic_value().basic().expect("a clone method returns the value");
            self.builder.build_store(dst, copy).map_err(llvm_err)?;
            return Ok(());
        }
        if self.is_copy(ty) {
            return self.copy_bits(dst, src, ty);
        }
        match ty {
            Ty::String => {
                self.builder.build_call(self.rt.string_clone, &[dst.into(), src.into()], "").map_err(llvm_err)?;
                Ok(())
            }
            Ty::Heap(inner, alloc) => {
                let (inner, alloc) = ((**inner).clone(), alloc.clone());
                let (src_ptr, dst_alloc_addr, dst_ptr) = match alloc.allocator_ty() {
                    None => (src, None, dst),
                    Some(ty) => {
                        let ty = ty.clone();
                        let h = self.heap_ty(&alloc);
                        let h = h.into_struct_type();
                        let s_alloc = self.builder.build_struct_gep(h, src, 1, "heap.alloc").map_err(llvm_err)?;
                        let d_alloc = self.builder.build_struct_gep(h, dst, 1, "heap.alloc").map_err(llvm_err)?;
                        self.clone_value(d_alloc, s_alloc, &ty)?;
                        let s_ptr = self.builder.build_struct_gep(h, src, 0, "heap.ptr").map_err(llvm_err)?;
                        let d_ptr = self.builder.build_struct_gep(h, dst, 0, "heap.ptr").map_err(llvm_err)?;
                        (s_ptr, Some(d_alloc), d_ptr)
                    }
                };
                let p = self.builder.build_load(ptr_ty, src_ptr, "heap").map_err(llvm_err)?.into_pointer_value();
                let size = self.llvm_ty(&inner).map(|t| self.target_data.get_abi_size(&t)).unwrap_or(0).max(1);
                let size = self.usize_ty.const_int(size, false);
                let align = self.value_align(&inner);
                let newp = self.alloc_in(&alloc, dst_alloc_addr, size, align, None)?;
                let glue = self.clone_glue(&inner);
                self.builder.build_call(glue, &[newp.into(), p.into()], "").map_err(llvm_err)?;
                self.builder.build_store(dst_ptr, newp).map_err(llvm_err)?;
                Ok(())
            }
            Ty::Struct(_) if self.map_info(ty).is_some() => {
                let (key, value, alloc) = self.map_info(ty).expect("a map");
                let (key, value, alloc) = (&key, &value, &alloc);
                let (key, value, alloc) = ((**key).clone(), (**value).clone(), alloc.clone());
                self.clone_map(dst, src, &key, &value, &alloc)
            }
            Ty::Struct(_) if self.list_info(ty).is_some() => {
                let (elem, alloc) = self.list_info(ty).expect("a list");
                self.clone_sequence(dst, src, &elem, &alloc)
            }
            Ty::Struct(_) | Ty::Tuple(_) => {
                let st = self.llvm_ty(ty).expect("an aggregate has a type").into_struct_type();
                for (i, fty) in self.field_tys(ty).iter().enumerate() {
                    if self.llvm_ty(fty).is_none() {
                        continue;
                    }
                    let d = self.builder.build_struct_gep(st, dst, i as u32, "").map_err(llvm_err)?;
                    let s = self.builder.build_struct_gep(st, src, i as u32, "").map_err(llvm_err)?;
                    self.clone_value(d, s, fty)?;
                }
                Ok(())
            }
            Ty::Enum(a) => self.clone_enum_fields(dst, src, a.id),
            // A closure is not `Clone` (CL10); this is unreachable in a checked program.
            Ty::Fn { .. } => Ok(()),
            Ty::Array(elem, n) => {
                let n = *n;
                let elem = (**elem).clone();
                let array_t = self.llvm_ty(ty).expect("an array has a type");
                let zero = self.usize_ty.const_zero();
                let index = self.alloca(self.usize_ty.into(), "clone.i")?;
                self.builder.build_store(index, self.usize_ty.const_zero()).map_err(llvm_err)?;
                let header = self.new_block("array.clone.cond");
                let body = self.new_block("array.clone.body");
                let exit = self.new_block("array.clone.end");
                self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
                self.builder.position_at_end(header);
                let i = self.builder.build_load(self.usize_ty, index, "").map_err(llvm_err)?.into_int_value();
                let go = self
                    .builder
                    .build_int_compare(IntPredicate::ULT, i, self.usize_ty.const_int(n, false), "")
                    .map_err(llvm_err)?;
                self.builder.build_conditional_branch(go, body, exit).map_err(llvm_err)?;
                self.builder.position_at_end(body);
                // SAFETY (LLVM): i < n. The first index walks the array value from the pointer.
                let s = unsafe { self.builder.build_in_bounds_gep(array_t, src, &[zero, i], "") }.map_err(llvm_err)?;
                let d = unsafe { self.builder.build_in_bounds_gep(array_t, dst, &[zero, i], "") }.map_err(llvm_err)?;
                self.clone_value(d, s, &elem)?;
                let next = self.builder.build_int_add(i, self.usize_ty.const_int(1, false), "").map_err(llvm_err)?;
                self.builder.build_store(index, next).map_err(llvm_err)?;
                self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
                self.builder.position_at_end(exit);
                Ok(())
            }
            _ => self.copy_bits(dst, src, ty),
        }
    }

    /// Deep-copies a list buffer: allocates `cap` elements and clones the first `len`.
    fn clone_sequence(
        &mut self,
        dst: PointerValue<'ctx>,
        src: PointerValue<'ctx>,
        elem: &Ty,
        alloc: &carrot_tir::Alloc,
    ) -> GenResult<()> {
        let ptr_ty = self.cx.ptr_type(AddressSpace::default());
        let usize_ty = self.usize_ty;
        let seq_ty = self.seq_ty(alloc);
        let field = |cg: &mut Self, base: PointerValue<'ctx>, i: u32| -> GenResult<PointerValue<'ctx>> {
            cg.builder.build_struct_gep(seq_ty, base, i, "").map_err(llvm_err)
        };
        let mut dst_alloc_addr = None;
        if let Some(ty) = alloc.allocator_ty() {
            let s = field(self, src, 3)?;
            let d = field(self, dst, 3)?;
            self.clone_value(d, s, ty)?;
            dst_alloc_addr = Some(d);
        }
        let src_ptr_field = field(self, src, 0)?;
        let src_len_field = field(self, src, 1)?;
        let src_cap_field = field(self, src, 2)?;
        let base = self.builder.build_load(ptr_ty, src_ptr_field, "").map_err(llvm_err)?.into_pointer_value();
        let len = self.builder.build_load(usize_ty, src_len_field, "").map_err(llvm_err)?.into_int_value();
        let cap = self.builder.build_load(usize_ty, src_cap_field, "").map_err(llvm_err)?.into_int_value();
        let elem_ty = self.llvm_ty(elem);
        let stride = elem_ty.map(|t| self.target_data.get_abi_size(&t)).unwrap_or(0);
        let bytes = self.builder.build_int_mul(cap, usize_ty.const_int(stride.max(1), false), "").map_err(llvm_err)?;
        let at_least_one = self
            .builder
            .build_select(
                self.builder.build_int_compare(IntPredicate::EQ, bytes, usize_ty.const_zero(), "").map_err(llvm_err)?,
                usize_ty.const_int(1, false),
                bytes,
                "",
            )
            .map_err(llvm_err)?
            .into_int_value();
        let align = self.value_align(elem);
        // A list with no capacity has no buffer (`std/src/list.ct`: `cap == 0` means a null `ptr`, and `drop` frees only
        // when `cap > 0`), so its clone allocates nothing either. Allocating a byte here leaked it: `drop` never freed
        // it, and the first `push` replaced it with a new buffer.
        let empty =
            self.builder.build_int_compare(IntPredicate::EQ, cap, usize_ty.const_zero(), "").map_err(llvm_err)?;
        let entry = self.builder.get_insert_block().expect("a clone is emitted inside a function");
        let allocate = self.new_block("seq.clone.alloc");
        let done = self.new_block("seq.clone.done");
        self.builder.build_conditional_branch(empty, done, allocate).map_err(llvm_err)?;
        self.builder.position_at_end(allocate);
        let new_base = self.alloc_in(alloc, dst_alloc_addr, at_least_one, align, None)?;
        // The optimizer can inline or vectorize the element loop. An explicit memcpy regressed small
        // optimized clones, so use it only in unoptimized builds.
        if !self.optimized
            && alloc.is_global()
            && stride > 0
            && matches!(elem, Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char)
        {
            // These built-in scalars have only bitwise Clone. Leave user types (including nested Copy
            // types) and stored allocators on the per-element path. Global allocation gives a fresh,
            // nonoverlapping buffer. Since len <= cap, the byte count fits and excludes the spare slots.
            let has_values =
                self.builder.build_int_compare(IntPredicate::NE, len, usize_ty.const_zero(), "").map_err(llvm_err)?;
            self.if_then(has_values, "seq.clone.bits", |cg| {
                let used = cg.builder.build_int_mul(len, usize_ty.const_int(stride, false), "").map_err(llvm_err)?;
                cg.builder.build_memcpy(new_base, 1, base, 1, used).map_err(llvm_err)?;
                Ok(())
            })?;
        } else if let Some(elem_t) = elem_ty {
            let index = self.alloca(usize_ty.into(), "clone.i")?;
            self.builder.build_store(index, usize_ty.const_zero()).map_err(llvm_err)?;
            let header = self.new_block("seq.clone.cond");
            let body = self.new_block("seq.clone.body");
            let exit = self.new_block("seq.clone.end");
            self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
            self.builder.position_at_end(header);
            let i = self.builder.build_load(usize_ty, index, "").map_err(llvm_err)?.into_int_value();
            let go = self.builder.build_int_compare(IntPredicate::ULT, i, len, "").map_err(llvm_err)?;
            self.builder.build_conditional_branch(go, body, exit).map_err(llvm_err)?;
            self.builder.position_at_end(body);
            // SAFETY (LLVM): i < len <= cap.
            let s = unsafe { self.builder.build_in_bounds_gep(elem_t, base, &[i], "") }.map_err(llvm_err)?;
            let d = unsafe { self.builder.build_in_bounds_gep(elem_t, new_base, &[i], "") }.map_err(llvm_err)?;
            let glue = self.clone_glue(elem);
            self.builder.build_call(glue, &[d.into(), s.into()], "").map_err(llvm_err)?;
            let next = self.builder.build_int_add(i, usize_ty.const_int(1, false), "").map_err(llvm_err)?;
            self.builder.build_store(index, next).map_err(llvm_err)?;
            self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
            self.builder.position_at_end(exit);
        }
        let allocated = self.builder.get_insert_block().expect("a clone is emitted inside a function");
        self.builder.build_unconditional_branch(done).map_err(llvm_err)?;
        self.builder.position_at_end(done);
        let buffer = self.builder.build_phi(ptr_ty, "seq.clone.ptr").map_err(llvm_err)?;
        buffer.add_incoming(&[(&ptr_ty.const_null(), entry), (&new_base, allocated)]);
        let new_base = buffer.as_basic_value().into_pointer_value();
        let dst_ptr_field = field(self, dst, 0)?;
        let dst_len_field = field(self, dst, 1)?;
        let dst_cap_field = field(self, dst, 2)?;
        self.builder.build_store(dst_ptr_field, new_base).map_err(llvm_err)?;
        self.builder.build_store(dst_len_field, len).map_err(llvm_err)?;
        self.builder.build_store(dst_cap_field, cap).map_err(llvm_err)?;
        Ok(())
    }

    pub(super) fn clone_enum_fields(
        &mut self,
        dst: PointerValue<'ctx>,
        src: PointerValue<'ctx>,
        id: usize,
    ) -> GenResult<()> {
        let et = self.enum_ty(id);
        let tag = self.load_tag(src, id)?;
        if self.enum_niche(id).is_some() {
            // No tag word to copy: null first (the unit variant), then a payload case overwrites it below.
            let null = self.cx.ptr_type(AddressSpace::default()).const_null();
            self.builder.build_store(dst, null).map_err(llvm_err)?;
        } else {
            let dst_tag_ptr = self.builder.build_struct_gep(et, dst, 0, "").map_err(llvm_err)?;
            self.builder.build_store(dst_tag_ptr, tag).map_err(llvm_err)?;
        }
        let end = self.new_block("enum.clone.end");
        let mut cases = Vec::new();
        for (vi, v) in self.program.enums[id].variants.iter().enumerate() {
            if v.fields.is_empty() {
                continue;
            }
            cases.push((vi, self.new_block("enum.clone")));
        }
        let switch_cases: Vec<(IntValue<'ctx>, BasicBlock<'ctx>)> =
            cases.iter().map(|(vi, bb)| (self.cx.i32_type().const_int(*vi as u64, false), *bb)).collect();
        self.builder.build_switch(tag, end, &switch_cases).map_err(llvm_err)?;
        for (vi, case) in cases {
            self.builder.position_at_end(case);
            let sp = self.enum_payload_ptr(src, id)?;
            let dp = self.enum_payload_ptr(dst, id)?;
            let vt = self.variant_ty(id, vi);
            for (fi, fty) in self.variant_tys(id, vi).iter().enumerate() {
                if self.llvm_ty(fty).is_none() {
                    continue;
                }
                let s = self.builder.build_struct_gep(vt, sp, fi as u32, "").map_err(llvm_err)?;
                let d = self.builder.build_struct_gep(vt, dp, fi as u32, "").map_err(llvm_err)?;
                self.clone_value(d, s, fty)?;
            }
            self.builder.build_unconditional_branch(end).map_err(llvm_err)?;
        }
        self.builder.position_at_end(end);
        Ok(())
    }

    /// A bitwise copy of a value of `ty`.
    pub(super) fn copy_bits(&mut self, dst: PointerValue<'ctx>, src: PointerValue<'ctx>, ty: &Ty) -> GenResult<()> {
        let Some(t) = self.llvm_ty(ty) else { return Ok(()) };
        let size = self.target_data.get_abi_size(&t);
        if size == 0 {
            return Ok(());
        }
        let size = self.usize_ty.const_int(size, false);
        self.builder.build_memcpy(dst, 1, src, 1, size).map_err(llvm_err)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::emit::ProfileFlags;
    use carrot_diag::{FileId, Span};
    use carrot_tir::{AdtRef, Alloc, FieldDef, IntTy, LangItem, Program, StructDef};
    use inkwell::context::Context;

    fn add_struct(program: &mut Program, name: &str, fields: Vec<Ty>, lang: Option<LangItem>) -> Ty {
        let id = program.structs.len();
        program.structs.push(StructDef {
            name: name.into(),
            fields: fields
                .into_iter()
                .enumerate()
                .map(|(i, ty)| FieldDef { name: i.to_string(), ty, span: Span::new(FileId(0), 0, 0), is_priv: false })
                .collect(),
            repr_c: false,
            is_union: false,
            packed: None,
            derives: Default::default(),
            drop_method: None,
            lang,
        });
        Ty::Struct(AdtRef { id, name: name.into(), second_class: false })
    }

    #[test]
    fn container_glue_distinguishes_allocator_identity() {
        let mut program = Program {
            functions: Default::default(),
            closures: Vec::new(),
            consts: Vec::new(),
            structs: Default::default(),
            enums: Default::default(),
            signatures: Default::default(),
            externs: Vec::new(),
            main: None,
            tests: Vec::new(),
            test_hooks: Vec::new(),
            no_mutate_funcs: Vec::new(),
            benches: Vec::new(),
            fuzzes: Vec::new(),
            fuzz_target: None,
            static_init: None,
            any_ifaces: Vec::new(),
            any_vtables: Vec::new(),
            any_type_ids: Vec::new(),
            build_inputs: Vec::new(),
            allocator_fns: Vec::new(),
            global_alloc_ty: None,
            precompiled: None,
            evaluated: Vec::new(),
            bundled_consts: 0,
            extra_consts: Vec::new(),
        };
        // Same name and layout, different type ids: their allocator methods need not do the same thing.
        let first = add_struct(&mut program, "Pool", vec![], None);
        let second = add_struct(&mut program, "Pool", vec![], None);
        let global = add_struct(&mut program, "std.alloc.Global", vec![], None);
        let mut groups = Vec::new();
        for lang in [LangItem::List, LangItem::ListIntoIter, LangItem::Map] {
            let mut types = Vec::new();
            for alloc in [&global, &first, &second] {
                let elem = if lang == LangItem::Map {
                    Ty::Tuple(vec![Ty::Bool, Ty::Bool, Ty::Int(IntTy::U64)])
                } else {
                    Ty::Bool
                };
                let mut fields = vec![Ty::CPtr(Box::new(elem)), Ty::Int(IntTy::Usize), Ty::Int(IntTy::Usize)];
                if lang == LangItem::ListIntoIter {
                    fields.push(Ty::Int(IntTy::Usize));
                }
                fields.push(alloc.clone());
                types.push(add_struct(&mut program, "Container", fields, Some(lang)));
            }
            groups.push(types);
        }
        groups.push(
            [Alloc::Global, Alloc::Value(Box::new(first)), Alloc::Value(Box::new(second))]
                .into_iter()
                .map(|alloc| Ty::Tuple(vec![Ty::Heap(Box::new(Ty::Bool), alloc)]))
                .collect(),
        );
        let cx = Context::create();
        let module = cx.create_module("allocator_glue");
        let machine = crate::target_machine(crate::OptLevel::None).unwrap();
        let sources = carrot_diag::SourceMap::default();
        let flags = ProfileFlags {
            debug_assertions: true,
            optimized: false,
            overflow_checks: true,
            packages: Vec::new(),
            library: false,
            profile_alloc: false,
            library_code: Default::default(),
        };
        let mut cg = Codegen::new(&cx, &module, &machine, &program, &sources, flags, None).unwrap();
        for types in groups {
            for (i, ty) in types.iter().enumerate() {
                for other in &types[..i] {
                    assert_ne!(cg.drop_glue(ty), cg.drop_glue(other));
                    assert_ne!(cg.clone_glue(ty), cg.clone_glue(other));
                }
                assert_eq!(cg.drop_glue(ty), cg.drop_glue(ty), "identical types still share glue");
                assert_eq!(cg.clone_glue(ty), cg.clone_glue(ty));
            }
        }
    }
}
