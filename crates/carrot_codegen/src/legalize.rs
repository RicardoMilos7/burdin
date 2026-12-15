//! Large aggregates live in memory (issue #1156).
//!
//! Code generation treats arrays, tuples, and structs as SSA values: it loads a whole value, builds one with
//! `insertvalue`, stores it whole, and passes and returns it directly. LLVM's instruction selection splits such a
//! value into one node per element and fails at 65536 of them (a `[u8; 65536]`), and is slow well before that. This
//! pass runs on the finished module and moves every large aggregate value into memory, as clang does for C:
//!
//! 1. A Carrot function that returns a large aggregate gets a leading pointer parameter it stores the result
//!    through, and a large by-value parameter becomes a pointer to a copy the caller makes; every call changes to
//!    match. Exported functions and C declarations keep their C signatures. Where the address of one is taken, an
//!    internal wrapper with the Carrot signature stands in for it, so every function pointer the program calls
//!    through has the Carrot signature.
//! 2. Every instruction that produces a large aggregate (`load`, `insertvalue`, `extractvalue`, `phi`, `select`,
//!    `freeze`) gets a stack slot and writes its value there with `memcpy`, and its uses read the slot: a `store`
//!    becomes a `memcpy`, and an `extractvalue` a load of the one element. A stored large constant is copied from a
//!    private global, or zeroed with `memset`.
//!
//! Step 1 introduces only whole-value loads and stores, which step 2 then turns into copies. A value no step can
//! move (the result of a C function returning a large aggregate by value) is left as it was.

use std::collections::{HashMap, HashSet};

use inkwell::llvm_sys::core::*;
use inkwell::llvm_sys::debuginfo::{LLVMGetSubprogram, LLVMInstructionGetDebugLoc, LLVMSetSubprogram};
use inkwell::llvm_sys::prelude::*;
use inkwell::llvm_sys::target::{
    LLVMABIAlignmentOfType, LLVMGetModuleDataLayout, LLVMIntPtrTypeInContext, LLVMStoreSizeOfType, LLVMTargetDataRef,
};
use inkwell::llvm_sys::{LLVMAttributeFunctionIndex, LLVMAttributeReturnIndex, LLVMLinkage, LLVMOpcode, LLVMTypeKind};
use inkwell::module::Module;

/// The number of scalar leaves from which an array or struct is kept in memory rather than as an SSA value.
pub(crate) const LARGE_AGGREGATE_LEAVES: u64 = 1024;

/// Moves every large aggregate value in `module` into memory (see the module documentation). `c_abi` names the
/// defined functions that keep their C signature: the exported ones.
pub(crate) fn legalize_large_aggregates(module: &Module<'_>, c_abi: &HashSet<String>) {
    // SAFETY: the module is valid and owned by the caller for the whole pass, and every reference the pass creates
    // or reads belongs to it and its context.
    unsafe {
        let mut pass = Pass::new(module.as_mut_ptr());
        pass.signatures(c_abi);
        for f in functions(pass.module) {
            if LLVMCountBasicBlocks(f) > 0 {
                pass.demote(f);
            }
        }
    }
}

/// Whether the pass rewrites a Carrot function of type `fn_ty`: the function cannot be called from another object
/// through a plain declaration.
pub(crate) fn rewrites_signature(module: &Module<'_>, fn_ty: inkwell::types::FunctionType<'_>) -> bool {
    use inkwell::types::AsTypeRef;
    // SAFETY: the type belongs to the module's context, and the pass only reads types here.
    unsafe { Pass::new(module.as_mut_ptr()).signature_is_large(fn_ty.as_type_ref()) }
}

struct Pass {
    module: LLVMModuleRef,
    cx: LLVMContextRef,
    target: LLVMTargetDataRef,
    builder: LLVMBuilderRef,
    /// The type of `memcpy` and `memset` lengths.
    size_ty: LLVMTypeRef,
    i32_ty: LLVMTypeRef,
    ptr_ty: LLVMTypeRef,
    leaves: HashMap<LLVMTypeRef, u64>,
    /// The private global holding each large constant that is copied.
    constants: HashMap<LLVMValueRef, LLVMValueRef>,
    /// The stack slot (or reused source pointer) of each large value of the function being demoted.
    homes: HashMap<LLVMValueRef, Home>,
}

#[derive(Clone, Copy)]
struct Home {
    ptr: LLVMValueRef,
    align: u32,
    /// True when `ptr` is a fresh `alloca` owned by this value, so it cannot alias any other pointer.
    fresh: bool,
}

impl Drop for Pass {
    fn drop(&mut self) {
        // SAFETY: the builder was created by `Pass::new` and is disposed of once.
        unsafe { LLVMDisposeBuilder(self.builder) }
    }
}

impl Pass {
    unsafe fn new(module: LLVMModuleRef) -> Pass {
        unsafe {
            let cx = LLVMGetModuleContext(module);
            let target = LLVMGetModuleDataLayout(module);
            Pass {
                module,
                cx,
                target,
                builder: LLVMCreateBuilderInContext(cx),
                size_ty: LLVMIntPtrTypeInContext(cx, target),
                i32_ty: LLVMInt32TypeInContext(cx),
                ptr_ty: LLVMPointerTypeInContext(cx, 0),
                leaves: HashMap::new(),
                constants: HashMap::new(),
                homes: HashMap::new(),
            }
        }
    }

    // --- Step 1: signatures --------------------------------------------------------------------------------------

    unsafe fn signatures(&mut self, c_abi: &HashSet<String>) {
        unsafe {
            let mut c_functions = HashSet::new();
            for f in functions(self.module) {
                let name = value_name(f);
                if name.starts_with("llvm.") || !self.signature_is_large(LLVMGlobalGetValueType(f)) {
                    continue;
                }
                if LLVMCountBasicBlocks(f) > 0 && !c_abi.contains(&name) {
                    self.rewrite_function(f);
                } else {
                    c_functions.insert(f);
                }
            }
            for &g in &c_functions {
                self.wrap_address_uses(g);
            }
            let mut calls = Vec::new();
            for f in functions(self.module) {
                for inst in function_instructions(f) {
                    if LLVMGetInstructionOpcode(inst) != LLVMOpcode::LLVMCall {
                        continue;
                    }
                    let callee = LLVMGetCalledValue(inst);
                    if c_functions.contains(&callee) || !LLVMIsAInlineAsm(callee).is_null() {
                        continue;
                    }
                    if self.signature_is_large(LLVMGetCalledFunctionType(inst)) {
                        calls.push(inst);
                    }
                }
            }
            for call in calls {
                self.rewrite_call(call);
            }
        }
    }

    unsafe fn signature_is_large(&mut self, fn_ty: LLVMTypeRef) -> bool {
        unsafe { self.is_large(LLVMGetReturnType(fn_ty)) || param_types(fn_ty).into_iter().any(|t| self.is_large(t)) }
    }

    /// The Carrot signature of `fn_ty`: a large result is returned through a leading pointer, and a large parameter
    /// is passed by address. Also whether the result is large, and which parameters are.
    unsafe fn carrot_signature(&mut self, fn_ty: LLVMTypeRef) -> (LLVMTypeRef, bool, Vec<bool>) {
        unsafe {
            let ret = LLVMGetReturnType(fn_ty);
            let ret_large = self.is_large(ret);
            let params = param_types(fn_ty);
            let large: Vec<bool> = params.iter().map(|&t| self.is_large(t)).collect();
            let mut new_params: Vec<LLVMTypeRef> = Vec::new();
            if ret_large {
                new_params.push(self.ptr_ty);
            }
            for (&t, &l) in params.iter().zip(&large) {
                new_params.push(if l { self.ptr_ty } else { t });
            }
            let new_ret = if ret_large { LLVMVoidTypeInContext(self.cx) } else { ret };
            let ty = LLVMFunctionType(
                new_ret,
                new_params.as_mut_ptr(),
                new_params.len() as u32,
                LLVMIsFunctionVarArg(fn_ty),
            );
            (ty, ret_large, large)
        }
    }

    /// Replaces the definition `f` with one of the Carrot signature, moving its body across.
    unsafe fn rewrite_function(&mut self, f: LLVMValueRef) {
        unsafe {
            let (new_ty, ret_large, large) = self.carrot_signature(LLVMGlobalGetValueType(f));
            let name = value_name(f);
            LLVMSetValueName2(f, c"".as_ptr(), 0);
            let nf = LLVMAddFunction(self.module, cstring(&name).as_ptr(), new_ty);
            LLVMSetLinkage(nf, LLVMGetLinkage(f));
            LLVMSetVisibility(nf, LLVMGetVisibility(f));
            LLVMSetUnnamedAddress(nf, LLVMGetUnnamedAddress(f));
            LLVMSetFunctionCallConv(nf, LLVMGetFunctionCallConv(f));
            let shift = u32::from(ret_large);
            copy_attributes(f, LLVMAttributeFunctionIndex, nf, LLVMAttributeFunctionIndex);
            if !ret_large {
                copy_attributes(f, LLVMAttributeReturnIndex, nf, LLVMAttributeReturnIndex);
            }
            for (i, &l) in large.iter().enumerate() {
                if !l {
                    copy_attributes(f, i as u32 + 1, nf, i as u32 + 1 + shift);
                }
            }
            let subprogram = LLVMGetSubprogram(f);
            if !subprogram.is_null() {
                LLVMSetSubprogram(nf, subprogram);
            }
            for bb in blocks(f) {
                LLVMRemoveBasicBlockFromParent(bb);
                LLVMAppendExistingBasicBlock(nf, bb);
            }
            // A large parameter is read from its address once, at entry; step 2 turns the load into a copy.
            let entry = LLVMGetEntryBasicBlock(nf);
            for (i, &l) in large.iter().enumerate() {
                let old = LLVMGetParam(f, i as u32);
                let new = LLVMGetParam(nf, i as u32 + shift);
                let mut len = 0;
                let old_name = LLVMGetValueName2(old, &mut len);
                LLVMSetValueName2(new, old_name, len);
                if l {
                    LLVMPositionBuilderBefore(self.builder, LLVMGetFirstInstruction(entry));
                    LLVMSetCurrentDebugLocation2(self.builder, std::ptr::null_mut());
                    let value = LLVMBuildLoad2(self.builder, LLVMTypeOf(old), new, c"".as_ptr());
                    LLVMReplaceAllUsesWith(old, value);
                } else {
                    LLVMReplaceAllUsesWith(old, new);
                }
            }
            if ret_large {
                let out = LLVMGetParam(nf, 0);
                for inst in function_instructions(nf) {
                    if LLVMGetInstructionOpcode(inst) == LLVMOpcode::LLVMRet && LLVMGetNumOperands(inst) == 1 {
                        self.at(inst);
                        LLVMBuildStore(self.builder, LLVMGetOperand(inst, 0), out);
                        LLVMBuildRetVoid(self.builder);
                        LLVMInstructionEraseFromParent(inst);
                    }
                }
            }
            // The calls keep their old function type until `rewrite_call` replaces them.
            LLVMReplaceAllUsesWith(f, nf);
            LLVMDeleteFunction(f);
        }
    }

    /// Where the address of the C function `g` is taken, an internal wrapper with the Carrot signature takes its
    /// place, so that calls through a function pointer can all use the Carrot signature. Direct calls keep `g`.
    unsafe fn wrap_address_uses(&mut self, g: LLVMValueRef) {
        unsafe {
            let users = users(g);
            let direct: Vec<LLVMValueRef> = users
                .iter()
                .copied()
                // A user may be a constant (a table of functions), so it is checked to be a call first.
                .filter(|&u| !LLVMIsACallInst(u).is_null() && LLVMGetCalledValue(u) == g)
                .collect();
            let taken = users.iter().any(|u| !direct.contains(u))
                || direct.iter().any(|&call| (0..LLVMGetNumArgOperands(call)).any(|i| LLVMGetOperand(call, i) == g));
            if !taken {
                return;
            }
            let g_ty = LLVMGlobalGetValueType(g);
            let (w_ty, ret_large, large) = self.carrot_signature(g_ty);
            let name = cstring(&format!("{}.carrot", value_name(g)));
            let w = LLVMAddFunction(self.module, name.as_ptr(), w_ty);
            LLVMSetLinkage(w, LLVMLinkage::LLVMInternalLinkage);
            LLVMReplaceAllUsesWith(g, w);
            for call in direct {
                LLVMSetOperand(call, LLVMGetNumOperands(call) as u32 - 1, g);
            }
            let entry = LLVMAppendBasicBlockInContext(self.cx, w, c"entry".as_ptr());
            LLVMPositionBuilderAtEnd(self.builder, entry);
            LLVMSetCurrentDebugLocation2(self.builder, std::ptr::null_mut());
            let shift = u32::from(ret_large);
            let params = param_types(g_ty);
            let mut args = Vec::new();
            for (i, (&t, &l)) in params.iter().zip(&large).enumerate() {
                let p = LLVMGetParam(w, i as u32 + shift);
                args.push(if l { LLVMBuildLoad2(self.builder, t, p, c"".as_ptr()) } else { p });
            }
            let result = LLVMBuildCall2(self.builder, g_ty, g, args.as_mut_ptr(), args.len() as u32, c"".as_ptr());
            LLVMSetInstructionCallConv(result, LLVMGetFunctionCallConv(g));
            if ret_large {
                LLVMBuildStore(self.builder, result, LLVMGetParam(w, 0));
                LLVMBuildRetVoid(self.builder);
            } else if LLVMGetTypeKind(LLVMGetReturnType(g_ty)) == LLVMTypeKind::LLVMVoidTypeKind {
                LLVMBuildRetVoid(self.builder);
            } else {
                LLVMBuildRet(self.builder, result);
            }
        }
    }

    /// Replaces a call with one of the Carrot signature: a large argument is copied to a slot whose address is
    /// passed, and a large result is returned through a slot the call's uses then read.
    unsafe fn rewrite_call(&mut self, call: LLVMValueRef) {
        unsafe {
            let fn_ty = LLVMGetCalledFunctionType(call);
            let (new_ty, ret_large, large) = self.carrot_signature(fn_ty);
            let function = LLVMGetBasicBlockParent(LLVMGetInstructionParent(call));
            let ret_ty = LLVMGetReturnType(fn_ty);
            let ret_slot = ret_large.then(|| self.entry_alloca(function, ret_ty));
            let arg_slots: Vec<Option<LLVMValueRef>> = (0..large.len())
                .map(|i| large[i].then(|| self.entry_alloca(function, LLVMTypeOf(LLVMGetOperand(call, i as u32)))))
                .collect();
            self.at(call);
            let mut args: Vec<LLVMValueRef> = ret_slot.into_iter().collect();
            for (i, slot) in arg_slots.into_iter().enumerate() {
                let arg = LLVMGetOperand(call, i as u32);
                match slot {
                    Some(slot) => {
                        LLVMBuildStore(self.builder, arg, slot);
                        args.push(slot);
                    }
                    None => args.push(arg),
                }
            }
            let callee = LLVMGetCalledValue(call);
            let new = LLVMBuildCall2(self.builder, new_ty, callee, args.as_mut_ptr(), args.len() as u32, c"".as_ptr());
            LLVMSetInstructionCallConv(new, LLVMGetInstructionCallConv(call));
            let count = LLVMGetCallSiteAttributeCount(call, LLVMAttributeFunctionIndex);
            let mut attributes = vec![std::ptr::null_mut(); count as usize];
            LLVMGetCallSiteAttributes(call, LLVMAttributeFunctionIndex, attributes.as_mut_ptr());
            for attribute in attributes {
                LLVMAddCallSiteAttribute(new, LLVMAttributeFunctionIndex, attribute);
            }
            if let Some(slot) = ret_slot {
                let value = LLVMBuildLoad2(self.builder, ret_ty, slot, c"".as_ptr());
                LLVMReplaceAllUsesWith(call, value);
            } else if LLVMGetTypeKind(ret_ty) != LLVMTypeKind::LLVMVoidTypeKind {
                LLVMReplaceAllUsesWith(call, new);
            }
            LLVMInstructionEraseFromParent(call);
        }
    }

    // --- Step 2: values ------------------------------------------------------------------------------------------

    /// Moves the large aggregate values of the function `f` into stack slots.
    unsafe fn demote(&mut self, f: LLVMValueRef) {
        unsafe {
            let mut demoted = Vec::new();
            let mut constant_stores = Vec::new();
            for inst in function_instructions(f) {
                let op = LLVMGetInstructionOpcode(inst);
                if op == LLVMOpcode::LLVMStore {
                    let value = LLVMGetOperand(inst, 0);
                    if !LLVMIsAConstant(value).is_null() && self.is_large(LLVMTypeOf(value)) {
                        constant_stores.push(inst);
                    }
                    continue;
                }
                let produces = matches!(
                    op,
                    LLVMOpcode::LLVMLoad
                        | LLVMOpcode::LLVMInsertValue
                        | LLVMOpcode::LLVMExtractValue
                        | LLVMOpcode::LLVMPHI
                        | LLVMOpcode::LLVMSelect
                        | LLVMOpcode::LLVMFreeze
                );
                if produces && self.is_large(LLVMTypeOf(inst)) {
                    demoted.push(inst);
                }
            }
            if demoted.is_empty() && constant_stores.is_empty() {
                return;
            }
            self.homes.clear();
            for &inst in &demoted {
                let home = if self.load_reuses_source(inst) {
                    Home { ptr: LLVMGetOperand(inst, 0), align: LLVMGetAlignment(inst).max(1), fresh: false }
                } else {
                    let ty = LLVMTypeOf(inst);
                    Home { ptr: self.entry_alloca(f, ty), align: self.align(ty), fresh: true }
                };
                self.homes.insert(inst, home);
            }
            for &inst in &demoted {
                self.produce(f, inst);
            }
            for &inst in &demoted {
                for user in users(inst) {
                    if !self.homes.contains_key(&user) {
                        self.consume(user, inst);
                    }
                }
            }
            for store in constant_stores {
                self.at(store);
                self.write_to(LLVMGetOperand(store, 0), LLVMGetOperand(store, 1), LLVMGetAlignment(store));
                LLVMInstructionEraseFromParent(store);
            }
            for &inst in &demoted {
                LLVMReplaceAllUsesWith(inst, LLVMGetPoison(LLVMTypeOf(inst)));
            }
            for inst in demoted {
                LLVMInstructionEraseFromParent(inst);
            }
            self.homes.clear();
        }
    }

    /// Whether `inst` is a non-volatile `load` whose sole use is the immediately following instruction.
    ///
    /// With no instruction between the load and its use, nothing can overwrite the source memory in between, so
    /// the use can read the source address directly instead of copying through a fresh stack slot.
    unsafe fn load_reuses_source(&self, inst: LLVMValueRef) -> bool {
        unsafe {
            if LLVMGetInstructionOpcode(inst) != LLVMOpcode::LLVMLoad || LLVMGetVolatile(inst) != 0 {
                return false;
            }
            let next = LLVMGetNextInstruction(inst);
            if next.is_null() {
                return false;
            }
            let u = users(inst);
            u.len() == 1 && u[0] == next
        }
    }

    /// Writes the value of the demoted instruction `inst` into its slot, where `inst` stood.
    unsafe fn produce(&mut self, f: LLVMValueRef, inst: LLVMValueRef) {
        unsafe {
            let ty = LLVMTypeOf(inst);
            let home = self.homes[&inst];
            match LLVMGetInstructionOpcode(inst) {
                LLVMOpcode::LLVMLoad => {
                    if home.fresh {
                        self.at(inst);
                        self.memcpy(home.ptr, home.align, LLVMGetOperand(inst, 0), LLVMGetAlignment(inst), ty);
                    }
                }
                LLVMOpcode::LLVMInsertValue => {
                    self.at(inst);
                    self.write_to(LLVMGetOperand(inst, 0), home.ptr, home.align);
                    let field = self.gep(ty, home.ptr, inst);
                    self.write_to(LLVMGetOperand(inst, 1), field, 1);
                }
                LLVMOpcode::LLVMExtractValue => {
                    let aggregate = LLVMGetOperand(inst, 0);
                    let (source, _) = self.source_ptr(f, aggregate, inst);
                    self.at(inst);
                    let field = self.gep(LLVMTypeOf(aggregate), source, inst);
                    self.memcpy(home.ptr, home.align, field, 1, ty);
                }
                LLVMOpcode::LLVMSelect => {
                    let (a, a_align) = self.source_ptr(f, LLVMGetOperand(inst, 1), inst);
                    let (b, b_align) = self.source_ptr(f, LLVMGetOperand(inst, 2), inst);
                    self.at(inst);
                    let source = LLVMBuildSelect(self.builder, LLVMGetOperand(inst, 0), a, b, c"".as_ptr());
                    self.memcpy(home.ptr, home.align, source, a_align.min(b_align), ty);
                }
                LLVMOpcode::LLVMFreeze => {
                    self.at(inst);
                    self.write_to(LLVMGetOperand(inst, 0), home.ptr, home.align);
                }
                LLVMOpcode::LLVMPHI => {
                    // Each edge writes its value to a slot of the edge's own, and the block copies that slot into
                    // the home: the phis of one block read their incoming values together, as phis do.
                    let incoming = self.entry_alloca(f, ty);
                    for k in 0..LLVMCountIncoming(inst) {
                        let block = LLVMGetIncomingBlock(inst, k);
                        self.at(LLVMGetBasicBlockTerminator(block));
                        self.write_to(LLVMGetIncomingValue(inst, k), incoming, home.align);
                    }
                    let mut first = LLVMGetFirstInstruction(LLVMGetInstructionParent(inst));
                    while LLVMGetInstructionOpcode(first) == LLVMOpcode::LLVMPHI {
                        first = LLVMGetNextInstruction(first);
                    }
                    LLVMPositionBuilderBefore(self.builder, first);
                    LLVMSetCurrentDebugLocation2(self.builder, std::ptr::null_mut());
                    self.memcpy(home.ptr, home.align, incoming, home.align, ty);
                }
                _ => unreachable!("only the producing instructions are demoted"),
            }
        }
    }

    /// Makes `user` read the demoted value `inst` from its slot.
    unsafe fn consume(&mut self, user: LLVMValueRef, inst: LLVMValueRef) {
        unsafe {
            let ty = LLVMTypeOf(inst);
            let home = self.homes[&inst];
            match LLVMGetInstructionOpcode(user) {
                LLVMOpcode::LLVMStore if LLVMGetOperand(user, 0) == inst => {
                    let dst = LLVMGetOperand(user, 1);
                    if dst != home.ptr {
                        self.at(user);
                        if home.fresh {
                            self.memcpy(dst, LLVMGetAlignment(user), home.ptr, home.align, ty);
                        } else {
                            self.memmove(dst, LLVMGetAlignment(user), home.ptr, home.align, ty);
                        }
                    }
                    LLVMInstructionEraseFromParent(user);
                }
                LLVMOpcode::LLVMExtractValue => {
                    self.at(user);
                    let field = self.gep(ty, home.ptr, user);
                    let value = LLVMBuildLoad2(self.builder, LLVMTypeOf(user), field, c"".as_ptr());
                    LLVMSetAlignment(value, 1);
                    LLVMReplaceAllUsesWith(user, value);
                    LLVMInstructionEraseFromParent(user);
                }
                _ => {
                    // A use that cannot read memory (a C call's by-value argument, an exported function's return)
                    // reads the whole value back.
                    for k in 0..LLVMGetNumOperands(user) as u32 {
                        if LLVMGetOperand(user, k) == inst {
                            self.at(user);
                            let value = LLVMBuildLoad2(self.builder, ty, home.ptr, c"".as_ptr());
                            LLVMSetAlignment(value, home.align);
                            LLVMSetOperand(user, k, value);
                        }
                    }
                }
            }
        }
    }

    /// Writes `value` to `dst` at the builder's position.
    unsafe fn write_to(&mut self, value: LLVMValueRef, dst: LLVMValueRef, dst_align: u32) {
        unsafe {
            let ty = LLVMTypeOf(value);
            if let Some(&home) = self.homes.get(&value) {
                if dst != home.ptr {
                    if home.fresh {
                        self.memcpy(dst, dst_align, home.ptr, home.align, ty);
                    } else {
                        self.memmove(dst, dst_align, home.ptr, home.align, ty);
                    }
                }
            } else if !LLVMIsAConstant(value).is_null() && self.is_large(ty) {
                if LLVMIsUndef(value) != 0 || LLVMIsPoison(value) != 0 {
                    return;
                }
                if LLVMIsNull(value) != 0 {
                    let zero = LLVMConstInt(LLVMInt8TypeInContext(self.cx), 0, 0);
                    LLVMBuildMemSet(self.builder, dst, zero, self.size(ty), dst_align);
                } else {
                    let global = self.constant_global(value);
                    let align = self.align(ty);
                    self.memcpy(dst, dst_align, global, align, ty);
                }
            } else {
                let store = LLVMBuildStore(self.builder, value, dst);
                LLVMSetAlignment(store, dst_align);
            }
        }
    }

    /// The address and alignment of a copy of the large value `value`, for an instruction `before` that reads it.
    unsafe fn source_ptr(&mut self, f: LLVMValueRef, value: LLVMValueRef, before: LLVMValueRef) -> (LLVMValueRef, u32) {
        unsafe {
            if let Some(&home) = self.homes.get(&value) {
                return (home.ptr, home.align);
            }
            let ty = LLVMTypeOf(value);
            let align = self.align(ty);
            if !LLVMIsAConstant(value).is_null() {
                return (self.constant_global(value), align);
            }
            let slot = self.entry_alloca(f, ty);
            self.at(before);
            LLVMBuildStore(self.builder, value, slot);
            (slot, align)
        }
    }

    unsafe fn constant_global(&mut self, value: LLVMValueRef) -> LLVMValueRef {
        unsafe {
            if let Some(&global) = self.constants.get(&value) {
                return global;
            }
            let ty = LLVMTypeOf(value);
            let global = LLVMAddGlobal(self.module, ty, c"carrot.const".as_ptr());
            LLVMSetInitializer(global, value);
            LLVMSetGlobalConstant(global, 1);
            LLVMSetLinkage(global, LLVMLinkage::LLVMPrivateLinkage);
            LLVMSetUnnamedAddress(global, inkwell::llvm_sys::LLVMUnnamedAddr::LLVMGlobalUnnamedAddr);
            LLVMSetAlignment(global, self.align(ty));
            self.constants.insert(value, global);
            global
        }
    }

    // --- Helpers -------------------------------------------------------------------------------------------------

    /// Positions the builder before `inst`, with its debug location.
    unsafe fn at(&self, inst: LLVMValueRef) {
        unsafe {
            LLVMPositionBuilderBefore(self.builder, inst);
            LLVMSetCurrentDebugLocation2(self.builder, LLVMInstructionGetDebugLoc(inst));
        }
    }

    /// A stack slot for a `ty` at the start of `f`'s entry block. The builder is left there.
    unsafe fn entry_alloca(&mut self, f: LLVMValueRef, ty: LLVMTypeRef) -> LLVMValueRef {
        unsafe {
            let entry = LLVMGetEntryBasicBlock(f);
            LLVMPositionBuilderBefore(self.builder, LLVMGetFirstInstruction(entry));
            LLVMSetCurrentDebugLocation2(self.builder, std::ptr::null_mut());
            let slot = LLVMBuildAlloca(self.builder, ty, c"".as_ptr());
            LLVMSetAlignment(slot, self.align(ty));
            slot
        }
    }

    /// The address of the field an `insertvalue` or `extractvalue` names, inside the aggregate of type `ty` at
    /// `base`.
    unsafe fn gep(&self, ty: LLVMTypeRef, base: LLVMValueRef, inst: LLVMValueRef) -> LLVMValueRef {
        unsafe {
            let count = LLVMGetNumIndices(inst) as usize;
            let indices = std::slice::from_raw_parts(LLVMGetIndices(inst), count);
            let mut gep: Vec<LLVMValueRef> = vec![LLVMConstInt(self.i32_ty, 0, 0)];
            gep.extend(indices.iter().map(|&i| LLVMConstInt(self.i32_ty, u64::from(i), 0)));
            LLVMBuildInBoundsGEP2(self.builder, ty, base, gep.as_mut_ptr(), gep.len() as u32, c"".as_ptr())
        }
    }

    unsafe fn memcpy(&self, dst: LLVMValueRef, dst_align: u32, src: LLVMValueRef, src_align: u32, ty: LLVMTypeRef) {
        unsafe {
            LLVMBuildMemCpy(self.builder, dst, dst_align.max(1), src, src_align.max(1), self.size(ty));
        }
    }

    unsafe fn memmove(&self, dst: LLVMValueRef, dst_align: u32, src: LLVMValueRef, src_align: u32, ty: LLVMTypeRef) {
        unsafe {
            LLVMBuildMemMove(self.builder, dst, dst_align.max(1), src, src_align.max(1), self.size(ty));
        }
    }

    unsafe fn size(&self, ty: LLVMTypeRef) -> LLVMValueRef {
        unsafe { LLVMConstInt(self.size_ty, LLVMStoreSizeOfType(self.target, ty), 0) }
    }

    unsafe fn align(&self, ty: LLVMTypeRef) -> u32 {
        unsafe { LLVMABIAlignmentOfType(self.target, ty) }
    }

    /// Whether `ty` is an array or struct with at least [`LARGE_AGGREGATE_LEAVES`] scalars in it.
    unsafe fn is_large(&mut self, ty: LLVMTypeRef) -> bool {
        unsafe { self.leaf_count(ty) >= LARGE_AGGREGATE_LEAVES }
    }

    unsafe fn leaf_count(&mut self, ty: LLVMTypeRef) -> u64 {
        unsafe {
            if let Some(&n) = self.leaves.get(&ty) {
                return n;
            }
            let n = match LLVMGetTypeKind(ty) {
                LLVMTypeKind::LLVMArrayTypeKind => {
                    LLVMGetArrayLength2(ty).saturating_mul(self.leaf_count(LLVMGetElementType(ty)))
                }
                LLVMTypeKind::LLVMStructTypeKind => (0..LLVMCountStructElementTypes(ty))
                    .map(|i| self.leaf_count(LLVMStructGetTypeAtIndex(ty, i)))
                    .fold(0u64, u64::saturating_add),
                _ => 1,
            };
            self.leaves.insert(ty, n);
            n
        }
    }
}

unsafe fn functions(module: LLVMModuleRef) -> Vec<LLVMValueRef> {
    unsafe {
        let mut out = Vec::new();
        let mut f = LLVMGetFirstFunction(module);
        while !f.is_null() {
            out.push(f);
            f = LLVMGetNextFunction(f);
        }
        out
    }
}

unsafe fn blocks(f: LLVMValueRef) -> Vec<LLVMBasicBlockRef> {
    unsafe {
        let mut out = Vec::new();
        let mut bb = LLVMGetFirstBasicBlock(f);
        while !bb.is_null() {
            out.push(bb);
            bb = LLVMGetNextBasicBlock(bb);
        }
        out
    }
}

unsafe fn function_instructions(f: LLVMValueRef) -> Vec<LLVMValueRef> {
    unsafe {
        let mut out = Vec::new();
        for bb in blocks(f) {
            let mut inst = LLVMGetFirstInstruction(bb);
            while !inst.is_null() {
                out.push(inst);
                inst = LLVMGetNextInstruction(inst);
            }
        }
        out
    }
}

/// The distinct users of `value`.
unsafe fn users(value: LLVMValueRef) -> Vec<LLVMValueRef> {
    unsafe {
        let mut out: Vec<LLVMValueRef> = Vec::new();
        let mut use_ = LLVMGetFirstUse(value);
        while !use_.is_null() {
            let user = LLVMGetUser(use_);
            if !out.contains(&user) {
                out.push(user);
            }
            use_ = LLVMGetNextUse(use_);
        }
        out
    }
}

unsafe fn param_types(fn_ty: LLVMTypeRef) -> Vec<LLVMTypeRef> {
    unsafe {
        let mut out = vec![std::ptr::null_mut(); LLVMCountParamTypes(fn_ty) as usize];
        LLVMGetParamTypes(fn_ty, out.as_mut_ptr());
        out
    }
}

unsafe fn copy_attributes(from: LLVMValueRef, from_index: u32, to: LLVMValueRef, to_index: u32) {
    unsafe {
        let count = LLVMGetAttributeCountAtIndex(from, from_index);
        let mut attributes = vec![std::ptr::null_mut(); count as usize];
        LLVMGetAttributesAtIndex(from, from_index, attributes.as_mut_ptr());
        for attribute in attributes {
            LLVMAddAttributeAtIndex(to, to_index, attribute);
        }
    }
}

unsafe fn value_name(value: LLVMValueRef) -> String {
    unsafe {
        let mut len = 0;
        let ptr = LLVMGetValueName2(value, &mut len);
        String::from_utf8_lossy(std::slice::from_raw_parts(ptr.cast::<u8>(), len)).into_owned()
    }
}

fn cstring(text: &str) -> std::ffi::CString {
    std::ffi::CString::new(text).expect("an LLVM symbol name has no NUL byte")
}
