//! The libraries' compiled code, shared by every program (`spec/ctlib.md`, CL14).
//!
//! A development build compiles the functions of each checked library once, into an archive of its own
//! ([`LibraryCode::Build`]); the first library's also holds the generated runtime and the task runtime. A program is
//! then compiled without them: it declares what the archives define and links them ([`LibraryCode::Link`]). A library
//! uses the ones before it the same way. The objects share four kinds of symbol:
//!
//! - the library functions, defined by the archives;
//! - the runtime's functions and variables, defined by the first archive, so the program has one of each;
//! - the libraries' statics, defined by the program, whose static initializer sets them;
//! - C symbols.
//!
//! Everything else (glue, closures, vtables, literals) is local to the object that uses it.
//!
//! An optimized program also compiles the small library functions it reaches, for the inliner alone: the copies are
//! dropped after the last pass, and a call that was not inlined goes to the archive.

use super::{Codegen, GenResult};
use crate::LibraryCode;
use inkwell::GlobalVisibility;
use inkwell::module::{Linkage, Module};
use inkwell::values::GlobalValue;
use std::collections::HashSet;

/// A library function with at most this many expressions is compiled into an optimized program for the inliner. LLVM
/// inlines a call of about 45 instructions, which a body this large is far above once it is simplified.
const IMPORT_EXPRESSIONS: usize = 150;

/// Whether `f` has at most [`IMPORT_EXPRESSIONS`] expressions.
fn is_small(f: &carrot_tir::Function) -> bool {
    use carrot_tir::visit::{Visit, walk_expr};
    struct Count(usize);
    impl Visit for Count {
        fn expr(&mut self, e: &carrot_tir::Expr) {
            self.0 += 1;
            if self.0 <= IMPORT_EXPRESSIONS {
                walk_expr(self, e);
            }
        }
    }
    let mut count = Count(0);
    count.block(&f.body);
    count.0 <= IMPORT_EXPRESSIONS
}

/// The functions and variables the generated runtime has put in `module` so far. The frame lookup is only declared
/// at this point; it gets its body with the rest of the module.
pub(super) fn defined_symbols(module: &Module<'_>) -> HashSet<String> {
    let functions = module
        .get_functions()
        .filter(|f| f.count_basic_blocks() > 0 || f.get_name().to_bytes() == b"carrot_rt_frame_info")
        .map(|f| f.get_name().to_string_lossy().to_string());
    let variables = module.get_globals().filter(is_variable).map(|g| g.get_name().to_string_lossy().to_string());
    functions.chain(variables).collect()
}

/// Whether `global` is a defined variable. A constant has no state, so each object keeps its own.
fn is_variable(global: &GlobalValue<'_>) -> bool {
    !global.is_constant() && global.get_initializer().is_some() && global.get_linkage() != Linkage::Appending
}

/// For each function of `program`: whether another archive defines it, and whether this module also compiles it for
/// the inliner. `None` when the program is compiled with its libraries' code ([`LibraryCode::Inline`]).
pub(crate) fn library_flags(
    program: &carrot_tir::Program,
    library_code: LibraryCode,
    library_functions: &HashSet<String>,
    import_library: bool,
) -> Option<(Vec<bool>, Vec<bool>)> {
    // A library takes only what the ones before it define.
    let before = match library_code {
        LibraryCode::Inline => return None,
        LibraryCode::Link => usize::MAX,
        LibraryCode::Build { layer, .. } => layer,
    };
    let precompiled = program.precompiled.as_ref()?;
    let count = program.functions.len();
    let mut owned = vec![false; count];
    let mut imported = vec![false; count];
    for (i, f) in program.functions.made() {
        owned[i] = precompiled.owner(i).is_some_and(|owner| owner < before) && library_functions.contains(&f.name);
        imported[i] = owned[i] && import_library && f.body_checked && is_small(f);
    }
    Some((owned, imported))
}

/// What decides which of a program's functions a module compiles, apart from what reaches them: the kind of build, and
/// the functions the libraries' archives define (`owned`) of which it still compiles the small ones (`imported`).
pub(crate) struct Selection<'s> {
    pub(crate) program: &'s carrot_tir::Program,
    pub(crate) library_code: LibraryCode,
    pub(crate) library: bool,
    pub(crate) owned: &'s [bool],
    pub(crate) imported: &'s [bool],
}

impl Selection<'_> {
    /// Whether another archive defines function `index` and nothing here compiles it.
    pub(crate) fn is_library_leaf(&self, index: usize) -> bool {
        self.owned.get(index).copied().unwrap_or(false) && !self.imported.get(index).copied().unwrap_or(false)
    }

    /// Whether function `index` belongs to the library whose archive is being built.
    pub(crate) fn is_own_library_function(&self, index: usize) -> bool {
        let LibraryCode::Build { layer, .. } = self.library_code else { return false };
        self.program.precompiled.as_ref().is_some_and(|p| p.owner(index) == Some(layer))
    }
}

impl<'ctx> Codegen<'ctx, '_> {
    /// Finds the functions other archives define, by the lists made with them.
    pub(super) fn find_library_owned(&mut self) {
        if let Some((owned, imported)) =
            library_flags(self.program, self.library_code, &self.library_functions, self.import_library)
        {
            (self.library_owned, self.library_imported) = (owned, imported);
        }
    }

    /// What decides which of the program's functions this module compiles.
    pub(super) fn selection(&self) -> Selection<'_> {
        Selection {
            program: self.program,
            library_code: self.library_code,
            library: self.library,
            owned: &self.library_owned,
            imported: &self.library_imported,
        }
    }

    /// Whether another archive defines function `index` and nothing here compiles it.
    pub(super) fn is_library_leaf(&self, index: usize) -> bool {
        self.selection().is_library_leaf(index)
    }

    /// Whether function `index` belongs to the library whose archive is being built.
    pub(super) fn is_own_library_function(&self, index: usize) -> bool {
        self.selection().is_own_library_function(index)
    }

    /// The functions of other archives the module uses, by name.
    pub(crate) fn needed_library_functions(&self) -> Vec<String> {
        use inkwell::values::AsValueRef;
        (self.program.functions.made())
            .filter(|&(i, _)| {
                // SAFETY: the function is a live value of this module.
                self.library_owned.get(i).is_some_and(|owned| *owned)
                    && unsafe { !inkwell::llvm_sys::core::LLVMGetFirstUse(self.functions[i].as_value_ref()).is_null() }
            })
            .map(|(_, f)| f.name.clone())
            .collect()
    }

    /// The functions whose bodies were compiled here, by index.
    pub(crate) fn compiled_functions(&self) -> &[usize] {
        &self.compiled
    }

    /// The functions the archive being built defines for a program. One whose signature `legalize.rs` rewrites cannot
    /// be called through a declaration, so a program compiles its own copy.
    pub(crate) fn compiled_library_functions(&self) -> Vec<String> {
        (self.program.functions.made())
            .filter(|&(i, _)| {
                let value = self.functions[i];
                self.is_own_library_function(i)
                    && value.get_linkage() == Linkage::External
                    && value.count_basic_blocks() > 0
                    && !crate::legalize::rewrites_signature(self.module, value.get_type())
            })
            .map(|(_, f)| f.name.clone())
            .collect()
    }

    /// The storage of a library's static: the program defines it and the archive names it.
    pub(super) fn link_library_static(&self, index: usize, global: GlobalValue<'ctx>) {
        if !self.program.precompiled.as_ref().is_some_and(|p| index < p.consts) {
            return;
        }
        match self.library_code {
            LibraryCode::Inline => return,
            LibraryCode::Link => global.set_linkage(Linkage::External),
            LibraryCode::Build { .. } => declare(global),
        }
        global.set_visibility(GlobalVisibility::Hidden);
    }

    /// Gives every definition the linkage its side of the archive needs, once every body exists.
    pub(super) fn finish_library_code(&mut self) -> GenResult<()> {
        if self.library_code == LibraryCode::Inline {
            return Ok(());
        }
        let build = self.library_code != LibraryCode::Link;
        let has_runtime = matches!(self.library_code, LibraryCode::Build { layer: 0, .. });
        if has_runtime {
            // The archive has the task runtime whether or not a library body uses it: a program's may.
            self.rt_function("carrot_rt_thread_start")?;
        }
        if self.tasks_linked {
            let functions = self.taskrt_fns.iter().filter(|f| f.count_basic_blocks() > 0);
            self.runtime_symbols.extend(functions.map(|f| f.get_name().to_string_lossy().to_string()));
            self.runtime_symbols.extend(defined_variables(self.module, "carrot_rt_"));
            if !has_runtime {
                // The context switch is in the first archive.
                self.module.set_inline_assembly("");
            }
        }
        for (i, function) in self.program.functions.made() {
            let f = self.functions[i];
            let compiled = f.count_basic_blocks() > 0 && !function.exported;
            if compiled && self.library_owned.get(i).copied().unwrap_or(false) {
                // Only for the inliner: the archive has the function.
                f.set_linkage(Linkage::AvailableExternally);
                continue;
            }
            // A library function the program compiles itself, or a function that is not the library's in its archive.
            let local = match build {
                true => !self.is_own_library_function(i),
                false => self.program.precompiled.as_ref().is_some_and(|p| p.owner(i).is_some()),
            };
            // Lowered one unit at a time, another unit may call it: it has a name of the build's own instead
            // (`partition.rs`).
            if compiled && local && self.partition.is_none() {
                f.set_linkage(Linkage::Internal);
            }
        }
        // Every other object drops the definitions after the last pass that reads them (`elim-avail-extern`).
        let linkage = if has_runtime { Linkage::External } else { Linkage::AvailableExternally };
        for name in &self.runtime_symbols {
            let global = match (self.module.get_function(name), self.module.get_global(name)) {
                (Some(f), _) if f.count_basic_blocks() > 0 => f.as_global_value(),
                (_, Some(g)) if g.get_initializer().is_some() => g,
                _ => continue,
            };
            global.set_linkage(linkage);
            global.set_visibility(GlobalVisibility::Hidden);
        }
        Ok(())
    }
}

/// The defined variables of `module` whose names start with `prefix`.
fn defined_variables(module: &Module<'_>, prefix: &str) -> Vec<String> {
    let variables = module.get_globals().filter(is_variable);
    variables.map(|g| g.get_name().to_string_lossy().to_string()).filter(|n| n.starts_with(prefix)).collect()
}

/// Turns a defined variable into a declaration of one defined in another object.
fn declare(global: GlobalValue<'_>) {
    use inkwell::values::AsValueRef;
    // SAFETY: `global` is a live global variable, and a null initializer makes it a declaration.
    unsafe { inkwell::llvm_sys::core::LLVMSetInitializer(global.as_value_ref(), std::ptr::null_mut()) };
    global.set_linkage(Linkage::External);
}
