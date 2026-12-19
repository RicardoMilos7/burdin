//! The code generator: one `Codegen` holds the LLVM state, and its methods are split by what they generate, one
//! file per theme.

mod aggregate;
mod alloc;
mod any;
mod atomic;
mod builtins;
mod c_abi;
mod closure;
pub(crate) use debug::DebugInfo;
mod collections;
mod control;
mod debug;
mod expr;
mod fallible;
mod frames;
mod function;
mod glue;
mod iterate;
pub(crate) mod library_code;
mod locals;
mod ops;
mod panics;
mod partition;
mod pattern;
mod place;
pub(crate) mod reach;
mod scope;
mod scripts;
mod simd;
mod slices;
mod strings;
mod structural;
mod tasks;
mod types;

use crate::runtime::{self, Runtime};
use carrot_diag::SourceMap;
use carrot_diag::Span;
use carrot_tir::{self as tir, Program, Ty};
use inkwell::AddressSpace;
use inkwell::basic_block::BasicBlock;
use inkwell::builder::Builder;
use inkwell::context::Context;
use inkwell::module::Module;
use inkwell::targets::{TargetData, TargetMachine};
use inkwell::types::{BasicTypeEnum, IntType, StructType};
use inkwell::values::{BasicValueEnum, FunctionValue, GlobalValue, IntValue, PointerValue, StructValue};
use std::collections::{HashMap, HashSet};

pub(crate) type GenResult<T> = Result<T, String>;

pub(crate) fn llvm_err(e: inkwell::builder::BuilderError) -> String {
    format!("LLVM builder error: {e}")
}

/// How an expression's value is used: `Move` consumes it, `Use` only reads or borrows it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Move,
    Use,
}

/// Which glue function a pending declaration stands for.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Glue {
    Drop,
    Clone,
    Hash,
}

/// One statement-scoped temporary value, its live flag, and any paths already moved out of it (DR5).
#[derive(Clone)]
pub(super) struct TempSlot<'ctx> {
    pub(super) slot: PointerValue<'ctx>,
    pub(super) ty: Ty,
    pub(super) live: PointerValue<'ctx>,
    pub(super) moved: Vec<Vec<usize>>,
}

/// The generator state to restore after a glue function body, which is generated with its own function, locals,
/// scopes, and flags.
struct SavedContext<'ctx, 'a> {
    position: Option<BasicBlock<'ctx>>,
    entry: Option<BasicBlock<'ctx>>,
    function: Option<FunctionValue<'ctx>>,
    locals: &'a [tir::Local],
    ret: &'a Ty,
    scopes: Vec<Vec<tir::LocalId>>,
    temps: Vec<Vec<TempSlot<'ctx>>>,
    flags: Vec<(tir::MovedPlace, PointerValue<'ctx>)>,
    loops: Vec<LoopTargets<'ctx>>,
    debug_scope: Option<inkwell::debug_info::DISubprogram<'ctx>>,
    debug_file: Option<inkwell::debug_info::DIFile<'ctx>>,
    debug_entry: Option<BasicBlock<'ctx>>,
    /// The per-function debug state of the function the glue interrupts: its location record, the debug variables
    /// of its locals, and its kill sites (`spec/debug.md`, DBG4). Glue has no variables of its own.
    debug_fn_location: Option<inkwell::debug_info::DILocation<'ctx>>,
    debug_vars: Vec<Option<inkwell::debug_info::DILocalVariable<'ctx>>>,
    debug_kills: Vec<(carrot_tir::LocalId, Span)>,
    dead_locals: HashSet<tir::LocalId>,
    bounds_facts: Vec<(tir::LocalId, tir::LocalId)>,
    /// The capture record a `FnOnce` body owns and must free on an early `return` too.
    return_env: Option<PointerValue<'ctx>>,
    /// A `Fn`/`FnMut` body's record, its destructor, and the call's consumed flag. The body keeps the record for
    /// `Fn`/`FnMut` calls; an `FnOnce` call through a weakened type must destroy it after the body returns.
    return_consume: Option<(PointerValue<'ctx>, FunctionValue<'ctx>, IntValue<'ctx>)>,
}

struct LoopTargets<'ctx> {
    /// The label written before the loop, if any.
    label: Option<String>,
    continue_bb: BasicBlock<'ctx>,
    break_bb: BasicBlock<'ctx>,
    /// The number of temporary frames open when the loop started; `break` and `continue` free the ones above.
    temp_depth: usize,
    /// The number of scopes open when the loop started; `break` and `continue` drop the ones above.
    scope_depth: usize,
    /// Where a `break` value is stored: the result slot of a `loop` used as a value, or `None` for `()`.
    result: Option<PointerValue<'ctx>>,
}

pub(crate) struct Codegen<'ctx, 'a> {
    cx: &'ctx Context,
    module: &'a Module<'ctx>,
    program: &'a Program,
    sources: &'a SourceMap,
    /// Keep `debug_assert*` (`spec/profiles.md`).
    debug_assertions: bool,
    /// Whether the profile optimizes; the debug metadata records it (`spec/profiles.md`).
    optimized: bool,
    /// Panic on integer overflow, unless a package's override turns it off (`spec/profiles.md`).
    overflow_checks: bool,
    /// Per-package overrides of the two flags above; the first whose directory prefixes a function's file wins.
    pub(crate) package_flags: Vec<crate::PackageFlags>,
    /// `--sanitize=undefined`: integer overflow panics in every profile, and every `CPtr` dereference checks that
    /// the pointer is not null and is aligned for its pointee (`spec/sanitizers.md`, SAN4).
    pub(crate) undefined_checks: bool,
    /// A sanitizer runtime is linked (AddressSanitizer or ThreadSanitizer): it owns signal handling and crash
    /// reporting, so the runtime does not install its own stack guard (`spec/sanitizers.md`, SAN6).
    pub(crate) sanitized: bool,
    /// Building a library: no entry point, and its own linkage (`spec/library.md`).
    pub(crate) library: bool,
    /// Whether the libraries' code is compiled here, apart, or not at all (`spec/ctlib.md`, CL14).
    library_code: crate::LibraryCode,
    /// With [`crate::LibraryCode::Link`], the names of the functions the archive defines, and a flag per function
    /// of the program.
    pub(crate) library_functions: HashSet<String>,
    library_owned: Vec<bool>,
    /// Compile the small functions of other archives for the inliner, and which ones those are.
    pub(crate) import_library: bool,
    library_imported: Vec<bool>,
    /// The functions of the program whose bodies were compiled, by index.
    compiled: Vec<usize>,
    /// The functions and variables the runtime defines, by name.
    runtime_symbols: HashSet<String>,
    builder: Builder<'ctx>,
    /// Positioned at the end of the current function's `entry` block, for stack slots.
    entry_builder: Builder<'ctx>,
    usize_ty: IntType<'ctx>,
    target_data: TargetData,
    str_ty: StructType<'ctx>,
    string_ty: StructType<'ctx>,
    /// `{ code: ptr, env: ptr, drop: ptr }`: every closure value's layout.
    closure_ty: StructType<'ctx>,
    /// `{ data: ptr, vtable: ptr }`: every `any I` value's layout.
    any_ty: StructType<'ctx>,
    rt: Runtime<'ctx>,
    functions: Vec<FunctionValue<'ctx>>,
    /// The global of each `static` and `static mut`, by constant index; `None` for a `const` (`spec/globals.md`).
    statics: Vec<Option<PointerValue<'ctx>>>,
    /// The function that stores every static's value before `main` runs, when the program declares a static.
    static_init: Option<FunctionValue<'ctx>>,
    /// The body function of each entry of `Program::closures`, in the same order.
    closure_funcs: Vec<FunctionValue<'ctx>>,
    /// The capture-record destructor of each closure, in the same order.
    closure_drops: Vec<FunctionValue<'ctx>>,
    /// The declarations of `Program::externs`, in the same order, paired with each declaration's own LLVM function
    /// type so calls to a symbol declared with a different type (e.g. a runtime libc declaration or another package's
    /// platform binding) invoke it with the caller's ABI.
    externs: Vec<(FunctionValue<'ctx>, inkwell::types::FunctionType<'ctx>)>,
    /// The thunk of each `blocking` extern that has been called, created on first use (`spec/io.md`, IO4).
    blocking_thunks: Vec<Option<FunctionValue<'ctx>>>,
    /// The private constant vtable of each `Program::any_vtables` entry, created on first use.
    vtables: Vec<Option<GlobalValue<'ctx>>>,
    str_literals: HashMap<Vec<u8>, StructValue<'ctx>>,
    /// Drop and clone glue functions generated so far, and the ones still to generate.
    /// Drop and clone glue functions generated so far: the kind, the structural key that decides sharing, the
    /// representative type its body is generated for, and the function.
    glue: Vec<(Glue, String, Ty, FunctionValue<'ctx>)>,
    /// The glue already declared, by kind and structural key: finding one is a lookup, not a scan (issue #1483).
    glue_index: HashMap<(Glue, String), FunctionValue<'ctx>>,
    /// Outlined drop-with-flags glue: one function per type and set of relative flag paths, taking the flag values
    /// as `i1` parameters, so a drop site in a function is one call instead of a tree of flag checks and switches.
    flagged_drops: HashMap<String, FunctionValue<'ctx>>,
    pending_flagged_drops: Vec<(Ty, Vec<Vec<usize>>, FunctionValue<'ctx>)>,
    /// The structural key of each type a drop (`true`) or clone (`false`) glue was asked for. A key walks the type's
    /// variants, so a wide enum that every variant's payload drops would otherwise cost the square of its width.
    glue_keys: std::cell::RefCell<HashMap<(bool, Ty), String>>,
    /// The LLVM layout of each enum, by id, made once: it is the widest of the variants' layouts (issue #1483).
    enum_tys: std::cell::RefCell<HashMap<usize, inkwell::types::StructType<'ctx>>>,
    pending_glue: Vec<(Glue, Ty, FunctionValue<'ctx>)>,
    /// Set while generating a glue body; restored when the body is done.
    context: Option<SavedContext<'ctx, 'a>>,
    // State of the function being generated.
    function: Option<FunctionValue<'ctx>>,
    locals: &'a [tir::Local],
    ret: &'a Ty,
    /// Storage of the locals (`None` for locals without a value).
    slots: Vec<Option<PointerValue<'ctx>>>,
    loops: Vec<LoopTargets<'ctx>>,
    /// One entry per block: the locals declared in it, in declaration order.
    scopes: Vec<Vec<tir::LocalId>>,
    /// The drop flags of the places `tir::Function::moved` lists, innermost path last.
    flags: Vec<(tir::MovedPlace, PointerValue<'ctx>)>,
    /// One frame per statement being generated: values to drop at the end of the statement. Each slot holds a
    /// value of its type, a live flag, and any field/element paths already moved out of it; the flag is set where
    /// the temporary is created and cleared once it is dropped, so a temporary created on only one branch of a
    /// `match` is not dropped on the other (DR5).
    temps: Vec<Vec<TempSlot<'ctx>>>,
    /// The target is Windows (the runtime uses the Windows CRT).
    windows: bool,
    /// The target triple, for the parts of the task runtime that differ per architecture.
    triple: String,
    /// The task runtime (`taskrt.rs`) has been linked into the module.
    tasks_linked: bool,
    /// The implicit loop poll and its source file, which includes the scheduler's own loops.
    task_safepoint: Option<(FunctionValue<'ctx>, carrot_diag::FileId)>,
    /// Whether the current loop emission is inside a versioned `!in_task()` or `in_task()` branch.
    safepoint_mode: SafepointMode,
    /// The functions the task runtime's IR defined, for the `-g` frame table (`spec/debug.md`, DBG2).
    taskrt_fns: Vec<FunctionValue<'ctx>>,
    /// The operating system whose I/O error codes the program reports (`spec/errors.md`, ERR11).
    platform: tir::ioerror::Platform,
    /// The span of the expression being generated, for the allocation site a leak report names.
    current_span: Option<Span>,
    /// `-g`: the module's debug metadata, or `None`.
    debug: Option<DebugInfo<'ctx>>,
    /// The entry block of the function being generated, where debug variables are declared.
    debug_entry: Option<BasicBlock<'ctx>>,
    /// Locals the move checker proved are uninitialized at every drop site: no flag and no drop is generated
    /// for them (issue #427).
    dead_locals: HashSet<tir::LocalId>,
    /// `(loop index, collection)` pairs where the index is known to be in `0..collection.len()`: indexing that
    /// collection with that local needs no bounds check (issue #428).
    bounds_facts: Vec<(tir::LocalId, tir::LocalId)>,
    /// The cleanup and return block of each distinct set of locals in scope at a `return` with no live
    /// temporaries, keyed by the locals in declaration order. Every `return` with that same scope snapshot drops
    /// the same locals in the same order, so it stores its value and branches to the shared block instead of
    /// repeating the drop calls at each site.
    return_cleanup: HashMap<Vec<tir::LocalId>, BasicBlock<'ctx>>,
    /// Where a shared return block loads the returned value, allocated on first use.
    return_slot: Option<PointerValue<'ctx>>,
    /// The capture record owned by the `FnOnce` closure body being generated, freed on every return path.
    return_env: Option<PointerValue<'ctx>>,
    /// The capture record of the `Fn`/`FnMut` closure body being generated, destroyed when a call consumes it.
    return_consume: Option<(PointerValue<'ctx>, FunctionValue<'ctx>, IntValue<'ctx>)>,
    /// The opaque inline-asm call `black_box` passes a value's stack slot through (`spec/bench.md`, BN9), created
    /// on first use.
    blackbox_asm: Option<PointerValue<'ctx>>,
    /// When the program is lowered one codegen unit at a time (`partition.rs`): the split, and this unit's index.
    pub(crate) partition: Option<(&'a crate::partition::Plan, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SafepointMode {
    /// Normal: if `task_safepoint` is set and optimizing, version eligible loops on `in_task()`.
    Auto,
    /// Inside the `!in_task()` fast path of an enclosing versioned loop: no safepoints.
    Disabled,
    /// Inside the `in_task()` slow path of an enclosing versioned loop: emit safepoints directly.
    Enabled,
}

/// The profile settings code generation reads (`spec/profiles.md`), grouped so the constructor stays readable.
pub(crate) struct ProfileFlags {
    pub(crate) debug_assertions: bool,
    pub(crate) optimized: bool,
    pub(crate) overflow_checks: bool,
    pub(crate) packages: Vec<crate::PackageFlags>,
    /// A library rather than a program (`spec/library.md`).
    pub(crate) library: bool,
    /// Install the allocation-profiling tracking allocator (`carrot run --profile-alloc`).
    pub(crate) profile_alloc: bool,
    pub(crate) library_code: crate::LibraryCode,
}

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    pub(crate) fn new(
        cx: &'ctx Context,
        module: &'a Module<'ctx>,
        machine: &TargetMachine,
        program: &'a Program,
        sources: &'a SourceMap,
        flags: ProfileFlags,
        debug: Option<DebugInfo<'ctx>>,
    ) -> GenResult<Self> {
        let ptr_ty = cx.ptr_type(AddressSpace::default());
        let usize_ty = cx.ptr_sized_int_type(&machine.get_target_data(), None);
        let str_ty = cx.struct_type(&[ptr_ty.into(), usize_ty.into()], false);
        let string_ty = cx.struct_type(&[ptr_ty.into(), usize_ty.into(), usize_ty.into()], false);
        let closure_ty = cx.struct_type(&[ptr_ty.into(), ptr_ty.into(), ptr_ty.into()], false);
        let any_ty = cx.struct_type(&[ptr_ty.into(), ptr_ty.into()], false);
        let triple = machine.get_triple().as_str().to_string_lossy().to_string();
        let windows = triple.contains("windows");
        let darwin = triple.contains("darwin") || triple.contains("apple");
        let aarch64 = triple.starts_with("aarch64") || triple.starts_with("arm64");
        let platform = if triple.starts_with("wasm32-") {
            tir::ioerror::Platform::Wasi
        } else {
            tir::ioerror::platform(windows, darwin)
        };
        // The checking allocator is a `carrot test` build's (`spec/allocators.md`, AL9): a bench build measures the
        // plain C heap, so its numbers are not the allocator's bookkeeping.
        // A library has no test entry point either, so it is not a `carrot test` build (`spec/library.md`, LB6).
        let checking = match flags.library_code {
            crate::LibraryCode::Build { checking, .. } => checking,
            _ => !flags.library && crate::uses_checking_allocator(program),
        };
        // A linked package can supply this C ABI hook for cleanup before the panic diagnostic.
        // Predeclare it so the runtime can call it before program bodies are emitted.
        // A function the program has not made is one it does not use (`spec/ctlib.md`, CL12).
        if program
            .functions
            .made()
            .any(|(_, f)| f.exported && f.name == "carrot_before_panic" && f.params.is_empty() && f.ret == Ty::Unit)
        {
            module.add_function("carrot_before_panic", cx.void_type().fn_type(&[], false), None);
        }
        let rt = runtime::generate(
            cx,
            module,
            usize_ty,
            string_ty,
            windows,
            darwin,
            aarch64,
            checking,
            flags.profile_alloc && !checking,
        )?;
        Ok(Codegen {
            cx,
            module,
            program,
            sources,
            debug_assertions: flags.debug_assertions,
            optimized: flags.optimized,
            overflow_checks: flags.overflow_checks,
            package_flags: flags.packages,
            undefined_checks: false,
            sanitized: false,
            library: flags.library,
            library_code: flags.library_code,
            library_functions: HashSet::new(),
            library_owned: Vec::new(),
            import_library: false,
            library_imported: Vec::new(),
            compiled: Vec::new(),
            runtime_symbols: library_code::defined_symbols(module),
            builder: cx.create_builder(),
            entry_builder: cx.create_builder(),
            usize_ty,
            target_data: machine.get_target_data(),
            str_ty,
            string_ty,
            closure_ty,
            any_ty,
            rt,
            functions: Vec::new(),
            statics: Vec::new(),
            static_init: None,
            closure_funcs: Vec::new(),
            closure_drops: Vec::new(),
            externs: Vec::new(),
            vtables: vec![None; program.any_vtables.len()],
            str_literals: HashMap::new(),
            glue: Vec::new(),
            glue_index: HashMap::new(),
            flagged_drops: HashMap::new(),
            pending_flagged_drops: Vec::new(),
            glue_keys: Default::default(),
            enum_tys: Default::default(),
            pending_glue: Vec::new(),
            context: None,
            function: None,
            locals: &[],
            ret: &Ty::Unit,
            slots: Vec::new(),
            loops: Vec::new(),
            scopes: Vec::new(),
            flags: Vec::new(),
            temps: Vec::new(),
            windows,
            triple,
            tasks_linked: false,
            task_safepoint: None,
            safepoint_mode: SafepointMode::Auto,
            taskrt_fns: Vec::new(),
            blocking_thunks: vec![None; program.externs.len()],
            platform,
            current_span: None,
            debug,
            debug_entry: None,
            dead_locals: HashSet::new(),
            bounds_facts: Vec::new(),
            return_cleanup: HashMap::new(),
            return_slot: None,
            return_env: None,
            return_consume: None,
            blackbox_asm: None,
            partition: None,
        })
    }

    /// The overflow-check and debug-assertion settings that apply to code from `span`'s file: a package override
    /// whose directory prefixes the file, else the profile's (`spec/profiles.md`, BP7).
    pub(crate) fn flags_at(&self, span: Span) -> (bool, bool) {
        let path = std::path::Path::new(&self.sources.get(span.file).path);
        for flags in &self.package_flags {
            if path.starts_with(&flags.dir) {
                return (flags.overflow_checks, flags.debug_assertions);
            }
        }
        (self.overflow_checks, self.debug_assertions)
    }
}

fn undef(t: BasicTypeEnum<'_>) -> BasicValueEnum<'_> {
    match t {
        BasicTypeEnum::ArrayType(t) => t.get_undef().into(),
        BasicTypeEnum::FloatType(t) => t.get_undef().into(),
        BasicTypeEnum::IntType(t) => t.get_undef().into(),
        BasicTypeEnum::PointerType(t) => t.get_undef().into(),
        BasicTypeEnum::StructType(t) => t.get_undef().into(),
        BasicTypeEnum::VectorType(t) => t.get_undef().into(),
        BasicTypeEnum::ScalableVectorType(t) => t.get_undef().into(),
    }
}
