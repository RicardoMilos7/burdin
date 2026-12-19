//! Target C ABI coercions, shared by declarations, indirect calls, and exported thunks.
use super::{Codegen, GenResult, Mode, llvm_err};
use carrot_tir::{self as tir, FloatTy, Ty};
use inkwell::types::{AnyType, BasicType, BasicTypeEnum, FunctionType};
use inkwell::values::{BasicMetadataValueEnum, BasicValue, BasicValueEnum, FunctionValue, PointerValue};
use inkwell::{
    AddressSpace,
    attributes::{Attribute, AttributeLoc},
    builder::Builder,
};

#[derive(Clone)]
enum Pass<'c> {
    Ignore,
    Direct(Vec<(u64, BasicTypeEnum<'c>)>),
    Indirect { byval: bool },
}
struct Abi<'c> {
    params: Vec<Pass<'c>>,
    result: Pass<'c>,
    function: FunctionType<'c>,
}

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    fn c_int(&self, bits: u32) -> BasicTypeEnum<'ctx> {
        self.cx
            .custom_width_int_type(std::num::NonZeroU32::new(bits.max(1)).unwrap())
            .expect("C ABI integer width")
            .into()
    }

    fn c_leaves(&self, ty: &Ty, at: u64, out: &mut Vec<(u64, Ty)>) {
        match ty {
            Ty::Struct(a) => {
                for (i, field) in self.program.structs[a.id].fields.iter().enumerate() {
                    self.c_leaves(&field.ty, at + self.member_offset(ty, i), out);
                }
            }
            Ty::Array(t, n) => {
                let size = self.target_data.get_abi_size(&self.storage_ty(t));
                for i in 0..*n {
                    self.c_leaves(t, at + i * size, out);
                }
            }
            _ => out.push((at, ty.clone())),
        }
    }

    fn c_pass(&self, ty: &Ty, result: bool) -> Pass<'ctx> {
        let Some(t) = self.llvm_ty(ty) else { return Pass::Ignore };
        if !matches!(ty, Ty::Struct(_)) {
            return Pass::Direct(vec![(0, t)]);
        }
        let size = self.target_data.get_abi_size(&t);
        if size == 0 {
            return Pass::Ignore;
        }
        let arm = self.triple.starts_with("aarch64") || self.triple.starts_with("arm64");
        let sysv = !arm && !self.windows;
        if !arm && self.windows {
            return if matches!(size, 1 | 2 | 4 | 8) {
                Pass::Direct(vec![(0, self.c_int(size as u32 * 8))])
            } else {
                Pass::Indirect { byval: false }
            };
        }
        let mut leaves = Vec::new();
        self.c_leaves(ty, 0, &mut leaves);
        if arm {
            // HFA members can be nested arrays and records. Overlapping union members count once.
            let mut floats = leaves.clone();
            floats.sort_by_key(|x| x.0);
            floats.dedup();
            if let Some((_, Ty::Float(kind))) = floats.first() {
                let kind = *kind;
                let stride = if kind == FloatTy::F32 { 4 } else { 8 };
                if floats.len() <= 4
                    && floats.iter().enumerate().all(|(i, (off, t))| *off == i as u64 * stride && *t == Ty::Float(kind))
                {
                    let f = self.storage_ty(&Ty::Float(kind));
                    let t = if result {
                        self.cx.struct_type(&vec![f; floats.len()], false).into()
                    } else {
                        f.array_type(floats.len() as u32).into()
                    };
                    return Pass::Direct(vec![(0, t)]);
                }
            }
            if size > 16 {
                return Pass::Indirect { byval: false };
            }
            if size <= 8 {
                return Pass::Direct(vec![(0, self.c_int(if result { size as u32 * 8 } else { 64 }))]);
            }
            return Pass::Direct(vec![(0, self.cx.i64_type().array_type(size.div_ceil(8) as u32).into())]);
        }
        if size > 16
            || leaves
                .iter()
                .any(|(at, ty)| at % u64::from(self.target_data.get_abi_alignment(&self.storage_ty(ty))) != 0)
        {
            return Pass::Indirect { byval: sysv };
        }
        let mut chunks = Vec::new();
        for chunk in 0..size.div_ceil(8) {
            let off = chunk * 8;
            let members: Vec<_> = leaves.iter().filter(|(at, _)| *at >= off && *at < off + 8).collect();
            let integer = members.iter().any(|(_, t)| !matches!(t, Ty::Float(_)));
            let part = if integer || members.is_empty() {
                self.c_int((size - off).min(8) as u32 * 8)
            } else if members.iter().any(|(_, t)| *t == Ty::Float(FloatTy::F64)) {
                self.cx.f64_type().into()
            } else if members.iter().any(|(at, _)| *at >= off + 4) {
                self.cx.f32_type().vec_type(2).into()
            } else {
                self.cx.f32_type().into()
            };
            chunks.push((off, part));
        }
        Pass::Direct(chunks)
    }

    fn c_abi(&self, params: &[Ty], ret: &Ty, variadic: bool) -> Abi<'ctx> {
        let result = self.c_pass(ret, true);
        let mut integer = usize::from(matches!(result, Pass::Indirect { .. }));
        let mut sse = 0;
        let mut lowered = Vec::new();
        if matches!(result, Pass::Indirect { .. }) {
            lowered.push(self.cx.ptr_type(AddressSpace::default()).into());
        }
        let sysv = !self.windows && !self.triple.starts_with("aarch64") && !self.triple.starts_with("arm64");
        let mut modes = Vec::new();
        for ty in params {
            let mut mode = self.c_pass(ty, false);
            if let Pass::Direct(parts) = &mode {
                let ni = parts.iter().filter(|(_, t)| t.is_int_type() || t.is_pointer_type()).count();
                let nf = parts.len() - ni;
                if sysv && matches!(ty, Ty::Struct(_)) && (integer + ni > 6 || sse + nf > 8) {
                    mode = Pass::Indirect { byval: true };
                } else {
                    integer += ni;
                    sse += nf;
                }
            }
            match &mode {
                Pass::Ignore => {}
                Pass::Direct(parts) => {
                    lowered.extend(parts.iter().map(|(_, t)| inkwell::types::BasicMetadataTypeEnum::from(*t)))
                }
                Pass::Indirect { .. } => lowered.push(self.cx.ptr_type(AddressSpace::default()).into()),
            }
            modes.push(mode);
        }
        let rt = match &result {
            Pass::Ignore | Pass::Indirect { .. } => None,
            Pass::Direct(parts) if parts.len() == 1 => Some(parts[0].1),
            Pass::Direct(parts) => {
                Some(self.cx.struct_type(&parts.iter().map(|x| x.1).collect::<Vec<_>>(), false).into())
            }
        };
        let function = match rt {
            Some(t) => t.fn_type(&lowered, variadic),
            None => self.cx.void_type().fn_type(&lowered, variadic),
        };
        Abi { params: modes, result, function }
    }

    fn c_attributes(&self, abi: &Abi<'ctx>, params: &[Ty], ret: &Ty) -> Vec<(u32, inkwell::attributes::Attribute)> {
        let mut attrs = Vec::new();
        let mut index = 0;
        if matches!(abi.result, Pass::Indirect { .. }) {
            attrs.push((
                0,
                self.cx.create_type_attribute(
                    Attribute::get_named_enum_kind_id("sret"),
                    self.storage_ty(ret).as_any_type_enum(),
                ),
            ));
            index += 1;
        }
        for (ty, mode) in params.iter().zip(&abi.params) {
            match mode {
                Pass::Ignore => {}
                Pass::Direct(parts) => {
                    if self.triple.starts_with("aarch64")
                        && self.triple.contains("linux")
                        && parts.first().is_some_and(|(_, t)| {
                            t.is_array_type() && t.into_array_type().get_element_type().is_float_type()
                        })
                    {
                        attrs.push((
                            index,
                            self.cx.create_enum_attribute(Attribute::get_named_enum_kind_id("alignstack"), 8),
                        ));
                    }
                    index += parts.len() as u32;
                }
                Pass::Indirect { byval } => {
                    if *byval {
                        attrs.push((
                            index,
                            self.cx.create_type_attribute(
                                Attribute::get_named_enum_kind_id("byval"),
                                self.storage_ty(ty).as_any_type_enum(),
                            ),
                        ));
                    }
                    index += 1;
                }
            }
        }
        attrs
    }

    pub(super) fn c_function_type(&self, params: &[Ty], ret: &Ty, variadic: bool) -> FunctionType<'ctx> {
        self.c_abi(params, ret, variadic).function
    }
    pub(super) fn c_declaration_attrs(&self, f: FunctionValue<'ctx>, params: &[Ty], ret: &Ty, variadic: bool) {
        for (index, attr) in self.c_attributes(&self.c_abi(params, ret, variadic), params, ret) {
            f.add_attribute(AttributeLoc::Param(index), attr);
        }
    }
    fn c_slot(&self, b: &Builder<'ctx>, ty: &Ty) -> GenResult<PointerValue<'ctx>> {
        let n = self.target_data.get_abi_size(&self.storage_ty(ty)).max(16).div_ceil(16) * 2;
        let allocation =
            if b.get_insert_block().map(|bb| bb.get_parent()) == Some(self.function) { &self.entry_builder } else { b };
        let slot = allocation.build_alloca(self.cx.i64_type().array_type(n as u32), "c.abi.slot").map_err(llvm_err)?;
        slot.as_instruction_value().unwrap().set_alignment(16).map_err(|e| e.to_string())?;
        Ok(slot)
    }
    fn c_offset(&self, b: &Builder<'ctx>, ptr: PointerValue<'ctx>, off: u64) -> GenResult<PointerValue<'ctx>> {
        // SAFETY: offsets refer to the staging allocation, which is rounded up to 16 bytes.
        unsafe { b.build_in_bounds_gep(self.cx.i8_type(), ptr, &[self.usize_ty.const_int(off, false)], "c.abi.part") }
            .map_err(llvm_err)
    }
    fn c_load(
        &self,
        b: &Builder<'ctx>,
        ty: BasicTypeEnum<'ctx>,
        ptr: PointerValue<'ctx>,
    ) -> GenResult<BasicValueEnum<'ctx>> {
        let v = b.build_load(ty, ptr, "c.abi.value").map_err(llvm_err)?;
        v.as_instruction_value().unwrap().set_alignment(1).map_err(|e| e.to_string())?;
        Ok(v)
    }
    fn c_pack(
        &self,
        b: &Builder<'ctx>,
        value: BasicValueEnum<'ctx>,
        ty: &Ty,
        mode: &Pass<'ctx>,
    ) -> GenResult<Vec<BasicMetadataValueEnum<'ctx>>> {
        if matches!(mode, Pass::Ignore) {
            return Ok(Vec::new());
        }
        if let Pass::Direct(parts) = mode
            && parts.len() == 1
            && parts[0].1 == value.get_type()
        {
            return Ok(vec![value.into()]);
        }
        let slot = self.c_slot(b, ty)?;
        b.build_store(slot, value).map_err(llvm_err)?;
        match mode {
            Pass::Direct(parts) => {
                parts.iter().map(|(off, t)| Ok(self.c_load(b, *t, self.c_offset(b, slot, *off)?)?.into())).collect()
            }
            Pass::Indirect { .. } => Ok(vec![slot.into()]),
            Pass::Ignore => Ok(Vec::new()),
        }
    }
    fn c_unpack(
        &self,
        b: &Builder<'ctx>,
        values: &[BasicValueEnum<'ctx>],
        ty: &Ty,
        mode: &Pass<'ctx>,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        if matches!(mode, Pass::Ignore) {
            return Ok(None);
        }
        let t = self.storage_ty(ty);
        if values.len() == 1 && values[0].get_type() == t {
            return Ok(Some(values[0]));
        }
        if matches!(mode, Pass::Indirect { .. }) {
            return Ok(Some(self.c_load(b, t, values[0].into_pointer_value())?));
        }
        let slot = self.c_slot(b, ty)?;
        if let Pass::Direct(parts) = mode {
            for ((off, _), v) in parts.iter().zip(values) {
                b.build_store(self.c_offset(b, slot, *off)?, *v)
                    .map_err(llvm_err)?
                    .set_alignment(1)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(Some(self.c_load(b, t, slot)?))
    }

    pub(super) fn c_call(
        &mut self,
        pointer: PointerValue<'ctx>,
        params: &[Ty],
        ret: &Ty,
        variadic: bool,
        args: &'a [tir::Expr],
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        let mut evaluated = Vec::new();
        for arg in args {
            evaluated.push((arg.ty.clone(), self.expr_mode(arg, Mode::Use)?));
        }
        self.c_call_values(&self.builder, pointer, params, ret, variadic, &evaluated)
    }

    pub(super) fn c_call_values(
        &self,
        b: &Builder<'ctx>,
        pointer: PointerValue<'ctx>,
        params: &[Ty],
        ret: &Ty,
        variadic: bool,
        evaluated: &[(Ty, Option<BasicValueEnum<'ctx>>)],
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        let mut all_types = params.to_vec();
        for (ty, _) in evaluated.iter().skip(params.len()) {
            all_types.push(match ty {
                Ty::Float(FloatTy::F32) => Ty::Float(FloatTy::F64),
                Ty::Int(i) if i.bits() < 32 => Ty::Int(tir::IntTy::I32),
                _ => ty.clone(),
            });
        }
        let mut abi = self.c_abi(&all_types, ret, variadic);
        abi.function = self.c_function_type(params, ret, variadic);
        let mut values = Vec::new();
        let result_slot = if matches!(abi.result, Pass::Indirect { .. }) { Some(self.c_slot(b, ret)?) } else { None };
        if let Some(slot) = result_slot {
            values.push(slot.into());
        }
        for (i, (ty, value)) in evaluated.iter().enumerate() {
            let Some(mut value) = *value else { continue };
            if i >= params.len() {
                value = match ty {
                    Ty::Float(FloatTy::F32) => b
                        .build_float_ext(value.into_float_value(), self.cx.f64_type(), "c.promote")
                        .map_err(llvm_err)?
                        .into(),
                    Ty::Int(i) if i.bits() < 32 => b
                        .build_int_cast_sign_flag(value.into_int_value(), self.cx.i32_type(), i.signed(), "c.promote")
                        .map_err(llvm_err)?
                        .into(),
                    _ => value,
                };
            }
            values.extend(self.c_pack(b, value, &all_types[i], &abi.params[i])?);
        }
        let call = b.build_indirect_call(abi.function, pointer, &values, "").map_err(llvm_err)?;
        for (index, attr) in self.c_attributes(&abi, &all_types, ret) {
            call.add_attribute(AttributeLoc::Param(index), attr);
        }
        if let Some(slot) = result_slot {
            return Ok(Some(self.c_load(b, self.storage_ty(ret), slot)?));
        }
        let Some(value) = call.try_as_basic_value().basic() else { return Ok(None) };
        let parts = match &abi.result {
            Pass::Direct(parts) if parts.len() > 1 => (0..parts.len())
                .map(|i| b.build_extract_value(value.into_struct_value(), i as u32, "c.result").map_err(llvm_err))
                .collect::<GenResult<Vec<_>>>()?,
            _ => vec![value],
        };
        self.c_unpack(b, &parts, ret, &abi.result)
    }

    pub(super) fn c_export(&self, id: usize) -> GenResult<FunctionValue<'ctx>> {
        let f = &self.program.functions[id];
        let params: Vec<_> = f.params.iter().map(|p| f.locals[p.0].ty.clone()).collect();
        let abi = self.c_abi(&params, &f.ret, false);
        let name = if f.exported { f.name.clone() } else { format!("carrot.c.callback.{}", f.name) };
        let export =
            self.module.get_function(&name).unwrap_or_else(|| self.module.add_function(&name, abi.function, None));
        self.c_declaration_attrs(export, &params, &f.ret, false);
        let browser = self.triple == "wasm32-unknown-unknown";
        if browser && let Some(public_name) = name.strip_prefix(carrot_tir::BROWSER_EXPORT_PREFIX) {
            crate::browserrt::export(self.cx, export, public_name);
        }
        if self.library_owned.get(id).copied().unwrap_or(false) || export.count_basic_blocks() > 0 {
            return Ok(export);
        }
        if self.partition.is_some_and(|(plan, unit)| plan.owner[id] != Some(unit)) {
            return Ok(export);
        }
        let b = self.cx.create_builder();
        b.position_at_end(self.cx.append_basic_block(export, "entry"));
        let mut index = usize::from(matches!(abi.result, Pass::Indirect { .. }));
        let mut args = Vec::new();
        for (ty, mode) in params.iter().zip(&abi.params) {
            let n = match mode {
                Pass::Ignore => 0,
                Pass::Direct(p) => p.len(),
                Pass::Indirect { .. } => 1,
            };
            let values: Vec<_> = (index..index + n).map(|i| export.get_nth_param(i as u32).unwrap()).collect();
            if let Some(v) = self.c_unpack(&b, &values, ty, mode)? {
                args.push(v.into());
            }
            index += n;
        }
        let call = b.build_call(self.functions[id], &args, "").map_err(llvm_err)?;
        if browser && name.starts_with(carrot_tir::BROWSER_EXPORT_PREFIX) {
            // Console writes made by a host callback may not end in a newline.
            let flush = self.module.get_function("carrot_rt_flush_locked").expect("runtime flush exists");
            b.build_call(flush, &[], "").map_err(llvm_err)?;
        }
        let Some(value) = call.try_as_basic_value().basic() else {
            b.build_return(None).map_err(llvm_err)?;
            return Ok(export);
        };
        if matches!(abi.result, Pass::Indirect { .. }) {
            b.build_store(export.get_nth_param(0).unwrap().into_pointer_value(), value).map_err(llvm_err)?;
            b.build_return(None).map_err(llvm_err)?;
        } else {
            let parts = self.c_pack(&b, value, &f.ret, &abi.result)?;
            if parts.is_empty() {
                b.build_return(None).map_err(llvm_err)?;
            } else if parts.len() == 1 {
                let v: BasicValueEnum = parts[0].try_into().map_err(|_| "invalid C result")?;
                b.build_return(Some(&v)).map_err(llvm_err)?;
            } else {
                let t = abi.function.get_return_type().unwrap().into_struct_type();
                let mut out = t.get_undef();
                for (i, value) in parts.iter().enumerate() {
                    let v: BasicValueEnum = (*value).try_into().map_err(|_| "invalid C result")?;
                    out = b.build_insert_value(out, v, i as u32, "c.result").map_err(llvm_err)?.into_struct_value();
                }
                b.build_return(Some(&out)).map_err(llvm_err)?;
            }
        }
        Ok(export)
    }
}
