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
//! An optimized program also compiles small library functions directly reached from its own code, for the inliner
//! alone. It can copy one more layer of smaller helpers, not an entire recursive library call chain. Calls not
//! inlined go to the archive.

use super::{Codegen, GenResult};
use crate::LibraryCode;
use inkwell::GlobalVisibility;
use inkwell::module::{Linkage, Module};
use inkwell::values::GlobalValue;
use std::collections::HashSet;

/// A library function with at most this many expressions is compiled into an optimized program for the inliner. LLVM
/// inlines a call of about 45 instructions, which a body this large is far above once it is simplified.
const IMPORT_EXPRESSIONS: usize = 150;

/// The smaller budget for nested helpers: less than half the direct budget, enough for a forwarding wrapper's
/// helper to specialize on the caller's known arguments, e.g. the ASCII comparison loop or a path component scan.
const NESTED_IMPORT_EXPRESSIONS: usize = 64;

/// Whether `f` has at most `limit` expressions.
fn is_small(f: &carrot_tir::Function, limit: usize) -> bool {
    use carrot_tir::visit::{Visit, walk_expr};
    struct Count(usize, usize);
    impl Visit for Count {
        fn expr(&mut self, e: &carrot_tir::Expr) {
            self.0 += 1;
            if self.0 <= self.1 {
                walk_expr(self, e);
            }
        }
    }
    let mut count = Count(0, limit);
    count.block(&f.body);
    count.0 <= limit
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
    library: bool,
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
    let narrow_imports = import_library && library_code == LibraryCode::Link;
    for (i, f) in program.functions.made() {
        owned[i] = precompiled.owner(i).is_some_and(|owner| owner < before) && library_functions.contains(&f.name);
        // Archives keep their existing inliner policy. Only the final program limits which imports it lowers.
        imported[i] =
            owned[i] && import_library && !narrow_imports && f.body_checked && is_small(f, IMPORT_EXPRESSIONS);
    }
    if narrow_imports {
        // Stop at every archive body when choosing imports. Otherwise each small imported body pulls in its small
        // callees recursively, even though the archive already has their code (#1526). Keep the same size policy
        // for the program's direct library calls, including callbacks, drop glue, and calls through local wrappers.
        let selection = Selection { program, library_code, library, owned: &owned, imported: &[] };
        let direct = selection.reachable_without_library_bodies();
        for (i, f) in program.functions.made() {
            imported[i] = owned[i] && direct.functions[i] && f.body_checked && is_small(f, IMPORT_EXPRESSIONS);
        }
        if imported.iter().any(|&copy| copy) {
            // Look through just the first layer selected above. Do not iterate: a new helper does not make its
            // archive-owned callees candidates, even when they are tiny too. This keeps small forwarding wrappers
            // from blocking specialization outright without rebuilding a large library call graph in the app.
            let selection = Selection { program, library_code, library, owned: &owned, imported: &imported };
            let nested = selection.reachable_with_imports();
            for (i, f) in program.functions.made() {
                imported[i] |=
                    owned[i] && nested.functions[i] && f.body_checked && is_small(f, NESTED_IMPORT_EXPRESSIONS);
            }
        }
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
            library_flags(self.program, self.library_code, &self.library_functions, self.import_library, self.library)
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

    /// How many archive-owned bodies this module lowered solely for the inliner. A function copied into multiple
    /// codegen units counts once per copy; this is work performed, not the number of unique library symbols.
    pub(crate) fn library_copies(&self) -> usize {
        self.compiled.iter().filter(|&&i| self.library_owned.get(i).copied().unwrap_or(false)).count()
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
        let has_runtime = matches!(self.library_code, LibraryCode::Build { layer: 0, .. })
            && self.partition.is_none_or(|(_, unit)| unit == 0);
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

/// The library functions that an archive built for `program` with `opts` will define, computed from the typed tree
/// without running LLVM (`issue #1522`). Matches [`Codegen::compiled_library_functions`].
pub fn library_defines(program: &carrot_tir::Program, opts: &crate::Options) -> Vec<String> {
    let Some((owned, imported)) =
        library_flags(program, opts.library_code, &opts.library_functions, opts.opt_level.optimized(), opts.library)
    else {
        return Vec::new();
    };
    let selection = Selection {
        program,
        library_code: opts.library_code,
        library: opts.library,
        owned: &owned,
        imported: &imported,
    };
    let reach = selection.reachable();
    let mut layout = LayoutCache::default();
    program
        .functions
        .made()
        .filter(|&(i, f)| {
            selection.is_own_library_function(i) && reach.functions[i] && !layout.signature_is_large(program, f)
        })
        .map(|(_, f)| f.name.clone())
        .collect()
}

/// Pure-TIR approximation of LLVM's type layout and leaf count, matching `emit/types.rs` and `legalize.rs`.
#[derive(Default)]
struct LayoutCache {
    enums: std::collections::HashMap<usize, (u64, u64, u64)>,
}

impl LayoutCache {
    fn signature_is_large(&mut self, program: &carrot_tir::Program, f: &carrot_tir::Function) -> bool {
        if self
            .ty_layout(program, &f.ret)
            .is_some_and(|(_, _, leaves)| leaves >= crate::legalize::LARGE_AGGREGATE_LEAVES)
        {
            return true;
        }
        f.params.iter().any(|p| {
            let local = &f.locals[p.0];
            !local.by_ref
                && self
                    .ty_layout(program, &local.ty)
                    .is_some_and(|(_, _, leaves)| leaves >= crate::legalize::LARGE_AGGREGATE_LEAVES)
        })
    }

    /// `(abi_size, abi_align, leaf_count)` for `ty`, or `None` for value-less types (matching `Codegen::llvm_ty`).
    fn ty_layout(&mut self, program: &carrot_tir::Program, ty: &carrot_tir::Ty) -> Option<(u64, u64, u64)> {
        use carrot_tir::{FloatTy, IntTy, Ty};
        let ptr_size = 8u64;
        Some(match ty {
            Ty::Unit
            | Ty::Never
            | Ty::Error
            | Ty::Param(_)
            | Ty::Const(_)
            | Ty::Projection { .. }
            | Ty::TryFromError { .. }
            | Ty::FieldOf { .. } => return None,
            Ty::Bool => (1, 1, 1),
            Ty::Char => (4, 4, 1),
            Ty::Int(i) => match i {
                IntTy::I8 | IntTy::U8 => (1, 1, 1),
                IntTy::I16 | IntTy::U16 => (2, 2, 1),
                IntTy::I32 | IntTy::U32 => (4, 4, 1),
                IntTy::I64 | IntTy::U64 => (8, 8, 1),
                IntTy::I128 | IntTy::U128 => (16, 16, 1),
                IntTy::Isize | IntTy::Usize => (ptr_size, ptr_size, 1),
            },
            Ty::Float(FloatTy::F32) => (4, 4, 1),
            Ty::Float(FloatTy::F64) => (8, 8, 1),
            Ty::Str | Ty::Slice(_) | Ty::Any(_) => (ptr_size * 2, ptr_size, 2),
            Ty::String | Ty::Fn { .. } => (ptr_size * 3, ptr_size, 3),
            Ty::CPtr(_) | Ty::Ref { .. } => (ptr_size, ptr_size, 1),
            Ty::Heap(_, alloc) => match alloc.allocator_ty() {
                None => (ptr_size, ptr_size, 1),
                Some(a) => {
                    let (asize, aalign, aleaves) = self.storage_layout(program, a);
                    Self::struct_layout(&[(ptr_size, ptr_size, 1), (asize, aalign, aleaves)])
                }
            },
            Ty::Array(elem, n) => {
                let (esize, ealign, eleaves) = self.ty_layout(program, elem)?;
                (esize.saturating_mul(*n), ealign, eleaves.saturating_mul(*n))
            }
            Ty::Tuple(elems) => {
                let fields: Vec<_> = elems.iter().map(|t| self.storage_layout(program, t)).collect();
                Self::struct_layout(&fields)
            }
            Ty::Struct(a) => {
                let fields: Vec<_> =
                    program.structs[a.id].fields.iter().map(|f| self.storage_layout(program, &f.ty)).collect();
                Self::struct_layout(&fields)
            }
            Ty::Enum(a) => self.enum_layout(program, a.id),
        })
    }

    fn storage_layout(&mut self, program: &carrot_tir::Program, ty: &carrot_tir::Ty) -> (u64, u64, u64) {
        self.ty_layout(program, ty).unwrap_or((0, 1, 0))
    }

    fn struct_layout(fields: &[(u64, u64, u64)]) -> (u64, u64, u64) {
        let mut offset = 0u64;
        let mut max_align = 1u64;
        let mut leaves = 0u64;
        for &(size, align, f_leaves) in fields {
            let align = align.max(1);
            max_align = max_align.max(align);
            offset = offset.div_ceil(align).saturating_mul(align);
            offset = offset.saturating_add(size);
            leaves = leaves.saturating_add(f_leaves);
        }
        let size = offset.div_ceil(max_align).saturating_mul(max_align);
        (size, max_align, leaves)
    }

    fn enum_layout(&mut self, program: &carrot_tir::Program, enum_id: usize) -> (u64, u64, u64) {
        if let Some(&cached) = self.enums.get(&enum_id) {
            return cached;
        }
        let ptr_size = 8u64;
        let variants = &program.enums[enum_id].variants;
        let plain_heap =
            |ty: &carrot_tir::Ty| matches!(ty, carrot_tir::Ty::Heap(_, alloc) if alloc.allocator_ty().is_none());
        let is_niche = variants.len() == 2
            && match (&variants[0].fields[..], &variants[1].fields[..]) {
                (unit, [field]) | ([field], unit) => unit.is_empty() && plain_heap(&field.ty),
                _ => false,
            };
        let layout = if is_niche {
            (ptr_size, ptr_size, 1)
        } else {
            let mut size = 0u64;
            let mut align = 1u64;
            for v in variants {
                if v.fields.is_empty() {
                    continue;
                }
                let fields: Vec<_> = v.fields.iter().map(|f| self.storage_layout(program, &f.ty)).collect();
                let (vsize, valign, _) = Self::struct_layout(&fields);
                size = size.max(vsize);
                align = align.max(valign);
            }
            if size == 0 {
                (4, 4, 1)
            } else {
                let align = align.min(16);
                let count = size.div_ceil(align);
                Self::struct_layout(&[(4, 4, 1), (count.saturating_mul(align), align, count)])
            }
        };
        self.enums.insert(enum_id, layout);
        layout
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use carrot_diag::{FileId, Span};
    use carrot_tir as tir;

    fn span() -> Span {
        Span::new(FileId(0), 0, 0)
    }

    fn function(name: &str, calls: &[usize]) -> tir::Function {
        let stmts = calls
            .iter()
            .map(|&i| {
                tir::Stmt::Expr(tir::Expr {
                    kind: tir::ExprKind::Call(tir::FuncId(i), Vec::new(), Vec::new()),
                    ty: tir::Ty::Unit,
                    span: span(),
                })
            })
            .collect();
        tir::Function {
            name: name.into(),
            span: span(),
            params: Vec::new(),
            ret: tir::Ty::Unit,
            ret_origins: Vec::new(),
            symbolic: false,
            exported: false,
            internal: false,
            body_checked: true,
            memory_checked: true,
            no_const_conds: true,
            code: tir::Code::new(Vec::new(), tir::Block { stmts, tail: None, close: span() }).into(),
            memory: tir::MemoryFacts::default().into(),
        }
    }

    fn program(functions: Vec<tir::Function>, owners: Vec<Option<u32>>) -> tir::Program {
        let mut program = tir::Program {
            functions: Default::default(),
            closures: Vec::new(),
            consts: Vec::new(),
            structs: Default::default(),
            enums: Default::default(),
            signatures: Default::default(),
            externs: Vec::new(),
            main: Some(tir::FuncId(0)),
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

        program.functions = functions.into();
        program.precompiled = Some(tir::Precompiled {
            layers: vec![tir::LibraryLayer { package: "base".into(), key: "test".into() }],
            private: vec![false; owners.len()],
            owners,
            consts: 0,
        });
        program
    }

    fn flags(program: &tir::Program, import: bool) -> (Vec<bool>, Vec<bool>) {
        let names = program.functions.made().map(|(_, f)| f.name.clone()).collect();
        library_flags(program, LibraryCode::Link, &names, import, false).unwrap()
    }

    #[test]
    fn library_imports_keep_one_smaller_helper_layer_but_not_its_callees() {
        let program = program(
            vec![
                function("main", &[1]),
                function("base.outer", &[2]),
                function("base.inner", &[3]),
                function("base.deep", &[1]),
            ],
            vec![None, Some(0), Some(0), Some(0)],
        );
        let (owned, imported) = flags(&program, true);
        assert_eq!(owned, [false, true, true, true]);
        assert_eq!(imported, [false, true, true, false], "even a tiny deeper callee must not expand the imports");
        let selected = Selection {
            program: &program,
            library_code: LibraryCode::Link,
            library: false,
            owned: &owned,
            imported: &imported,
        };
        assert_eq!(selected.reachable().functions, [true, true, true, true], "deep still has an archive declaration");
        assert_eq!(flags(&program, false).1, [false, false, false, false]);
    }

    #[test]
    fn local_wrappers_and_unarchived_library_instances_keep_direct_imports() {
        let program = program(
            vec![
                function("main", &[1]),
                function("local.wrapper", &[2]),
                function("base.generic", &[3]),
                function("base.outer", &[4]),
                function("base.inner", &[4; NESTED_IMPORT_EXPRESSIONS + 1]),
            ],
            vec![None, None, Some(0), Some(0), Some(0)],
        );
        let names = ["base.outer".into(), "base.inner".into()].into_iter().collect();
        let (owned, imported) = library_flags(&program, LibraryCode::Link, &names, true, false).unwrap();
        assert_eq!(owned, [false, false, false, true, true]);
        assert_eq!(imported, [false, false, false, true, false], "larger nested helper stays in the archive");
    }

    #[test]
    fn the_existing_size_and_checked_body_limits_still_apply() {
        let mut large = function("base.large", &vec![2; IMPORT_EXPRESSIONS + 1]);
        large.body_checked = true;
        let mut unchecked = function("base.unchecked", &[]);
        unchecked.body_checked = false;
        let program = program(vec![function("main", &[1, 2]), large, unchecked], vec![None, Some(0), Some(0)]);
        assert_eq!(flags(&program, true).1, [false, false, false]);
    }

    #[test]
    fn archive_builds_keep_the_existing_import_policy_for_the_previous_layer() {
        let mut program = program(
            vec![function("base.previous", &[1]), function("base.private", &[]), function("next.public", &[0])],
            vec![Some(0), Some(0), Some(1)],
        );
        program.main = None;
        program
            .precompiled
            .as_mut()
            .unwrap()
            .layers
            .push(tir::LibraryLayer { package: "next".into(), key: "test".into() });
        let names = ["base.previous".into(), "base.private".into()].into_iter().collect();
        let (_, imported) =
            library_flags(&program, LibraryCode::Build { layer: 1, checking: false }, &names, true, true).unwrap();
        assert_eq!(imported, [true, true, false], "archive builds can still inline earlier layers transitively");
    }
}
