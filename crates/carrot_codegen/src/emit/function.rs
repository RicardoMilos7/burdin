//! Functions: the program, one function body, and the helpers every body uses.

use super::{Codegen, GenResult, Glue, Mode, llvm_err, undef};
use crate::LibraryCode;
use carrot_tir::{self as tir, LocalKind, Ty};
use inkwell::AddressSpace;
use inkwell::basic_block::BasicBlock;
use inkwell::module::Linkage;
use inkwell::types::{BasicMetadataTypeEnum, BasicType, BasicTypeEnum};
use inkwell::values::{BasicValueEnum, FunctionValue, IntValue, PointerValue};

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    pub(crate) fn program(&mut self) -> GenResult<()> {
        let program = self.program;
        // `extern "C"` declarations first: they are what the runtime and the program call by symbol.
        for e in &program.externs {
            let params: Vec<BasicMetadataTypeEnum> = e
                .params
                .iter()
                .map(|t| {
                    self.llvm_ty(t)
                        .map(|t| t.into())
                        .ok_or_else(|| format!("extern function `{}` has a parameter without a C value", e.symbol))
                })
                .collect::<GenResult<_>>()?;
            let fn_ty = match self.llvm_ty(&e.ret) {
                Some(t) => t.fn_type(&params, e.vararg),
                None => self.cx.void_type().fn_type(&params, e.vararg),
            };
            // The runtime or another package's platform bindings may already declare the same C symbol with a
            // different LLVM signature (e.g. POSIX `bind(i32, ...)` vs runtime `bind(i64, ...)` or Linux vs macOS
            // `poll`). Reuse the module's symbol declaration and record this extern's own `fn_ty` so each call site
            // invokes it with its declared ABI.
            let value = match self.module.get_function(&e.symbol) {
                Some(existing) => existing,
                None => self.module.add_function(&e.symbol, fn_ty, Some(Linkage::External)),
            };
            self.externs.push((value, fn_ty));
        }
        // Nothing refers to a function that is not made: this stands in its place.
        let unused = self.module.add_function("carrot.unused", self.cx.void_type().fn_type(&[], false), None);
        self.functions = vec![unused; program.functions.len()];
        for (i, f) in program.functions.made() {
            let ptr_ty = self.cx.ptr_type(AddressSpace::default());
            let params: Vec<BasicMetadataTypeEnum> = f
                .params
                .iter()
                .filter_map(|p| {
                    let local = &f.locals[p.0];
                    if local.by_ref { Some(ptr_ty.into()) } else { self.llvm_ty(&local.ty) }
                })
                .map(|t| t.into())
                .collect();
            let fn_ty = match self.llvm_ty(&f.ret) {
                Some(t) => t.fn_type(&params, false),
                None => self.cx.void_type().fn_type(&params, false),
            };
            // Carrot functions keep their symbol (`carrot.<name>`) in the executable's symbol table, so a panic
            // backtrace can name them. The `carrot.` prefix keeps them apart from C symbols. An exported function
            // takes its plain C symbol and reuses an `extern` declaration of the same symbol (issue #489).
            let name = match self.partition {
                Some((plan, _)) => plan.symbol(i, f),
                None if f.exported => f.name.clone(),
                None => format!("carrot.{}", f.name),
            };
            let value = match self.module.get_function(&name) {
                Some(existing) if existing.get_type() == fn_ty => existing,
                Some(_) => {
                    return Err(format!("exported function `{name}` conflicts with a declaration of another type"));
                }
                None => self.module.add_function(&name, fn_ty, Some(Linkage::External)),
            };
            if self.partition.is_some_and(|(plan, _)| plan.local[i]) {
                // Defined by one unit and named by the others, but by no other object (`partition.rs`).
                value.as_global_value().set_visibility(inkwell::GlobalVisibility::Hidden);
            }
            self.functions[i] = value;
        }
        // Every static is one global, zeroed until the static initializer stores its value (`spec/globals.md`, GL1).
        self.declare_statics();
        self.static_init = program.static_init.map(|id| self.functions[id.0]);
        // Closures: their functions are declared (and their record destructors generated) before any body that
        // may create a closure value.
        self.declare_closures()?;
        self.find_library_owned();
        // A function nothing reaches is not emitted (see `reach.rs`): its declaration is enough.
        let reach = match self.partition {
            Some((plan, _)) => plan.reach.clone(),
            None => self.reachable(),
        };
        self.task_safepoint = reach.task_safepoint.map(|i| (self.functions[i], program.functions[i].span.file));
        if self.partition.is_none() {
            self.define_closure_drops(&reach.closures)?;
        }
        for (i, &value) in self.functions.clone().iter().enumerate() {
            if self.is_library_leaf(i) || (value == unused && !reach.functions[i]) {
                // The declaration is enough: the body is in the library archive.
                continue;
            }
            let f = &program.functions[i];
            if let Some((plan, unit)) = self.partition {
                // A unit compiles the functions it owns; what else its bodies use comes after them.
                if reach.functions[i] && plan.owner[i] == Some(unit) {
                    self.compiled.push(i);
                    self.function(value, f)?;
                }
                continue;
            }
            if reach.functions[i] {
                assert!(f.body_checked, "codegen reached unchecked dependency function `{}` (issue #1119)", f.name);
                self.compiled.push(i);
                self.function(value, f)?;
            } else {
                self.dead_function(value)?;
            }
        }
        if self.partition.is_some() {
            self.partition_uses(&reach)?;
        }
        for (i, clos) in program.closures.iter().enumerate() {
            if self.partition.is_some() {
                break;
            }
            if reach.closures[i] {
                self.closure_body(self.closure_funcs[i], i, clos)?;
            } else {
                self.dead_function(self.closure_funcs[i])?;
            }
        }
        // SAFETY: nothing holds the stand-in but the places of functions nothing reaches.
        unsafe { unused.delete() };
        // Drop, clone, and hash glue may declare more glue for the types they contain; generate until there is none left.
        loop {
            let mut progress = false;
            while let Some((kind, ty, value)) = self.pending_glue.pop() {
                match kind {
                    Glue::Drop => self.drop_glue_body(value, &ty)?,
                    Glue::Clone => self.clone_glue_body(value, &ty)?,
                    Glue::Hash => self.hash_glue_body(value, &ty)?,
                }
                progress = true;
            }
            while let Some((ty, paths, value)) = self.pending_flagged_drops.pop() {
                self.flagged_drop_body(value, &ty, &paths)?;
                progress = true;
            }
            if !progress {
                break;
            }
        }

        // The entry point and the frame lookup are the first unit's.
        let first = self.partition.is_none_or(|(_, unit)| unit == 0);
        match program.main {
            _ if !first => {}
            None if matches!(self.library_code, LibraryCode::Build { .. }) => {}
            Some(main) => crate::runtime::define_main(
                self.cx,
                self.module,
                self.functions[main.0],
                self.static_init,
                self.windows,
                self.sanitized,
            )?,
            // A library has no entry point: its constructor initializes it when it is loaded (`spec/library.md`, LB6).
            None if self.library => crate::runtime::define_library_init(self.cx, self.module, self.static_init)?,
            // A `carrot fuzz` build: libFuzzer supplies `main` and calls the target once per input
            // (`spec/fuzz.md`, FZ3).
            None if program.fuzz_target.is_some() => {
                let target = &program.fuzzes[program.fuzz_target.expect("checked")];
                crate::runtime::define_fuzz_entry(
                    self.cx,
                    self.module,
                    self.functions[target.func.0],
                    self.usize_ty,
                    self.static_init,
                    self.windows,
                    self.sanitized,
                )?
            }
            // A bench build: the entry point selects one bench by its index and runs the measurement harness
            // (`spec/bench.md`, BN4).
            None if !program.benches.is_empty() => {
                let benches: Vec<_> = program.benches.iter().map(|b| self.functions[b.func.0]).collect();
                crate::runtime::define_bench_main(
                    self.cx,
                    self.module,
                    &benches,
                    &self.rt,
                    self.static_init,
                    self.windows,
                    self.sanitized,
                )?
            }
            // A test build: the entry point dispatches to one `test` block by its index on the command line.
            None => {
                let tests: Vec<_> = program.tests.iter().map(|t| self.functions[t.func.0]).collect();
                let fuzzes: Vec<_> = program.fuzzes.iter().map(|z| self.functions[z.func.0]).collect();
                let hooks: Vec<_> = program.test_hooks.iter().map(|h| self.functions[h.func.0]).collect();
                crate::runtime::define_test_main(
                    self.cx,
                    self.module,
                    &tests,
                    &fuzzes,
                    &hooks,
                    self.usize_ty,
                    self.rt.leak_check,
                    self.static_init,
                    self.windows,
                    self.sanitized,
                )?
            }
        }
        // Last, when every body exists: the frame table the panic backtrace reads with `-g`
        // (`spec/debug.md`, DBG2), or the stub lookup that keeps the non-`-g` trace unchanged, and the embedded
        // debugger scripts (DBG6).
        if first {
            self.emit_frame_table(&reach)?;
        }
        if self.debug.is_some() {
            self.emit_debug_scripts()?;
        }
        self.finish_library_code()?;
        if self.partition.is_some() {
            self.finish_partition();
        }
        if self.library {
            self.finish_library_linkage();
        }
        Ok(())
    }

    /// The linkage of a library (`spec/library.md`, LB5): an `extern "C" fn` with a body keeps its C symbol, which a
    /// Windows DLL exports, and every other function and variable with a definition is local to the object, so two
    /// libraries linked into one program do not define the same symbols. Declarations (what the program calls, and
    /// what it reads from C) and the constructor list are left alone.
    fn finish_library_linkage(&self) {
        let exported: std::collections::HashSet<&str> =
            self.program.functions.made().filter(|(_, f)| f.exported).map(|(_, f)| f.name.as_str()).collect();
        for function in self.module.get_functions() {
            if function.count_basic_blocks() == 0 {
                continue;
            }
            let name = function.get_name().to_string_lossy();
            if exported.contains(name.as_ref()) {
                if self.windows {
                    function.as_global_value().set_dll_storage_class(inkwell::DLLStorageClass::Export);
                }
            } else {
                function.set_linkage(Linkage::Internal);
            }
        }
        for global in self.module.get_globals() {
            if global.get_initializer().is_some() && global.get_linkage() != Linkage::Appending {
                global.set_linkage(Linkage::Internal);
            }
        }
    }

    pub(super) fn function(&mut self, value: FunctionValue<'ctx>, f: &'a tir::Function) -> GenResult<()> {
        let entry = self.cx.append_basic_block(value, "entry");
        let body = self.cx.append_basic_block(value, "body");
        self.entry_builder.position_at_end(entry);
        self.builder.position_at_end(body);
        // The prologue stores the parameters before the subprogram exists; without this, those stores would carry
        // the previous function's source location, which LLVM's verifier rejects.
        if self.debug.is_some() {
            self.builder.unset_current_debug_location();
        }
        self.function = Some(value);
        self.locals = &f.locals;
        self.ret = &f.ret;
        self.return_cleanup.clear();
        self.return_slot = None;
        self.return_env = None;
        self.return_consume = None;
        self.loops.clear();
        self.temps = vec![Vec::new()];
        self.slots.clear();
        self.scopes = Vec::new();
        // The function scope holds the `own` parameters; the body block's locals drop before them (DR3).
        self.scopes.push(f.params.iter().copied().filter(|p| f.locals[p.0].kind == LocalKind::OwnParam).collect());
        self.flags.clear();
        self.dead_locals.clear();
        // A place the move checker proved uninitialized at every drop site never needs a flag, and its scope drop
        // is skipped (issue #427). Other places keep a runtime flag.
        for moved in &f.memory.moved {
            if moved.always_dead {
                self.dead_locals.insert(moved.local);
            }
        }
        for moved in &f.memory.moved {
            if self.dead_locals.contains(&moved.local) {
                continue;
            }
            let flag = self.entry_builder.build_alloca(self.cx.bool_type(), "moved").map_err(llvm_err)?;
            let one = self.cx.bool_type().const_int(1, false);
            self.entry_builder.build_store(flag, one).map_err(llvm_err)?;
            self.flags.push((moved.clone(), flag));
        }
        for local in &f.locals {
            let slot = match self.llvm_ty(&local.ty) {
                Some(t) if !local.by_ref => Some(self.entry_builder.build_alloca(t, &local.name).map_err(llvm_err)?),
                _ => None,
            };
            self.slots.push(slot);
        }
        let mut arg_index = 0;
        for p in &f.params {
            if f.locals[p.0].by_ref {
                let arg = value.get_nth_param(arg_index).expect("parameter count matches the signature");
                self.slots[p.0] = Some(arg.into_pointer_value());
                arg_index += 1;
            } else if let Some(slot) = self.slots[p.0] {
                let arg = value.get_nth_param(arg_index).expect("parameter count matches the signature");
                self.builder.build_store(slot, arg).map_err(llvm_err)?;
                arg_index += 1;
            }
        }
        self.debug_entry = Some(entry);
        self.debug_function(value, f);
        // A parameter is initialized by the stores above, so its debug location starts here; `set_initialized`
        // never runs for one (`spec/debug.md`, DBG4).
        for p in &f.params {
            self.debug_reopen(*p);
        }
        // A function with no expressions (a generic stub, for instance) would otherwise inherit the previous
        // function's location for its return.
        self.debug_at(f.span);
        let result = self.block(&f.body, Mode::Move)?;
        self.free_temps_from(0)?;
        // The body block dropped its own locals; only the parameters are left in their scope.
        self.drop_scope(0)?;
        match self.llvm_ty(&f.ret) {
            Some(_) => match result {
                Some(v) => self.builder.build_return(Some(&v)).map_err(llvm_err)?,
                // The body diverges: this point is never reached.
                None => self.builder.build_unreachable().map_err(llvm_err)?,
            },
            None => self.builder.build_return(None).map_err(llvm_err)?,
        };
        self.entry_builder.build_unconditional_branch(body).map_err(llvm_err)?;
        Ok(())
    }

    /// The body of a function nothing reaches: `unreachable`, so the declaration stays defined and the IR of an
    /// unused standard-library function costs two lines.
    pub(super) fn dead_function(&mut self, value: FunctionValue<'ctx>) -> GenResult<()> {
        // A function nothing reaches never runs, so nothing can see its name in a backtrace. Internal linkage
        // keeps the name in `-g` builds but leaves it out of the dynamic symbol table that `-rdynamic` exports
        // for backtraces on Linux, so the embedded standard library does not inflate every executable.
        value.set_linkage(Linkage::Internal);
        let block = self.cx.append_basic_block(value, "dead");
        self.builder.position_at_end(block);
        self.builder.build_unreachable().map_err(llvm_err)?;
        Ok(())
    }

    pub(super) fn current_fn(&self) -> FunctionValue<'ctx> {
        self.function.expect("inside a function")
    }

    pub(super) fn new_block(&self, name: &str) -> BasicBlock<'ctx> {
        self.cx.append_basic_block(self.current_fn(), name)
    }

    /// Continues in a fresh block with no predecessors, after a terminator.
    pub(super) fn continue_dead(&mut self) {
        let bb = self.new_block("dead");
        self.builder.position_at_end(bb);
    }

    pub(super) fn alloca(&self, ty: BasicTypeEnum<'ctx>, name: &str) -> GenResult<PointerValue<'ctx>> {
        self.entry_builder.build_alloca(ty, name).map_err(llvm_err)
    }

    /// `v`, or an undefined value of `ty` in unreachable code where the operand diverged.
    pub(super) fn need(&self, v: Option<BasicValueEnum<'ctx>>, ty: &Ty) -> BasicValueEnum<'ctx> {
        match v {
            Some(v) => v,
            None => {
                let t = self.llvm_ty(ty).unwrap_or_else(|| self.cx.bool_type().into());
                undef(t)
            }
        }
    }

    pub(super) fn need_int(&self, v: Option<BasicValueEnum<'ctx>>, ty: &Ty) -> IntValue<'ctx> {
        self.need(v, ty).into_int_value()
    }
}
