//! Codegen units lowered apart (issue #1483): each unit lowers its own functions from the typed tree, on its own thread
//! and in its own LLVM context, and compiles them to its own object.
//!
//! `split.rs` cuts one module after the whole program was lowered into it on one thread, and every unit then reads a
//! copy of all of it. Here the plan is made from the typed tree first, and nothing is lowered twice but what a unit
//! shares with others:
//!
//! 1. The plan: what the program reaches (`reach.rs`), and which unit owns each function it compiles, by a stable hash
//!    of its symbol ([`crate::split::assign`]), so an edit to one function changes the module of the unit that owns
//!    it and no other. The number of units comes from the size of the reached code, never from the number of threads.
//! 2. Each unit lowers the bodies of the functions it owns and declares the others. Everything else its code uses is
//!    the unit's own: glue, closures (with the function that creates them), vtables, literals, and the generated
//!    runtime and the task runtime, whose functions are internal. An optimized build also lowers the small functions
//!    of other units a body calls, as `available_externally` copies for the inliner.
//! 3. What units share is defined so the linker keeps one of it: the program's functions by their owner; the
//!    runtime's external functions by the first unit, which also has the entry point and the frame lookup; and every
//!    variable (the runtime's state, the task runtime's, and the program's statics) as `linkonce_odr` in each unit
//!    that has it. The task runtime's context switch, which is assembly, is weak for the same reason.
//!
//! A build that reads the whole module (`-g` and its frame table, sanitizers and instrumentation, `--emit` of IR or
//! bitcode, a library and the libraries' archives by default) keeps the one module and `split.rs`.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use carrot_diag::SourceMap;
use carrot_tir::{self as tir, Program};
use inkwell::context::Context;

use crate::emit::library_code::{Selection, library_flags};
use crate::emit::reach::{Reach, uses_among};
use crate::split::{UnitResult, assign, unit_count, unit_path};
use crate::{Emitted, LibraryCode, Options};

/// About this many instructions, in tenths, come from one expression of the typed tree: measured on the generated
/// benchmark programs (8, 32, and 128 units), whose lowered modules grow by 2.5 instructions per expression. It turns
/// [`crate::split::UNIT_INSTRUCTIONS`] into a size of the typed tree, so a program is split as `split.rs` splits it.
const TENTH_INSTRUCTIONS_PER_EXPRESSION: usize = 25;
/// A function of at most this many expressions owned by another unit is compiled into an optimized unit that calls
/// it, for the inliner: about the 40 instructions of `split.rs`'s `IMPORT_INSTRUCTIONS`.
const IMPORT_EXPRESSIONS: usize = 16;
/// LLVM's passes recurse over the IR; a unit's thread gets the stack the compiler thread has.
const UNIT_STACK: usize = 256 << 20;

/// How the program is split into units, which every unit reads.
pub(crate) struct Plan {
    pub(crate) units: usize,
    /// The unit that defines each function of the program, by index: `None` for one no unit defines (nothing
    /// reaches it, or a library's archive has it).
    pub(crate) owner: Vec<Option<usize>>,
    /// The functions small enough to copy into an optimized unit that calls them.
    pub(crate) small: Vec<bool>,
    /// The functions with a name of the build's own: a library's function the program compiles itself, which the
    /// one-module build gives internal linkage (`spec/ctlib.md`, CL14).
    pub(crate) local: Vec<bool>,
    pub(crate) reach: Reach,
    /// The prefix of the names the build gives what would be local to one module.
    pub(crate) prefix: String,
}

impl Plan {
    /// The symbol of function `index`.
    pub(crate) fn symbol(&self, index: usize, f: &tir::Function) -> String {
        if f.exported {
            f.name.clone()
        } else if self.local[index] {
            format!("{}.carrot.{}", self.prefix, f.name)
        } else {
            format!("carrot.{}", f.name)
        }
    }
}

/// Whether a build with `opts` may be lowered one unit at a time: nothing in it reads the whole module.
fn eligible(opts: &Options) -> bool {
    let whole = opts.bitcode
        || opts.debug
        || opts.library
        || opts.sanitize.instruments()
        || opts.sanitize.needs_runtime()
        || opts.instrument
        || opts.profile_cpu
        || opts.emit_ir.is_some()
        || opts.pgo_ir.is_some()
        || opts.emit_opt_ir.is_some()
        || opts.emit_bitcode.is_some()
        || opts.emit_asm.is_some()
        || std::env::var_os("CARROT_WHOLE_MODULE").is_some();
    !whole && (!matches!(opts.library_code, LibraryCode::Build { .. }) || crate::direct_archives_requested())
}

/// The number of expressions in `body`, counting no further than `limit`. An array of literals counts as one: it is
/// a constant, not code (a `const` made by `embed` can be an array of 65,536 of them).
fn expressions(body: &tir::Block, limit: usize) -> usize {
    use tir::visit::{Visit, walk_expr};
    struct Count(usize, usize);
    impl Visit for Count {
        fn expr(&mut self, e: &tir::Expr) {
            use tir::ExprKind as K;
            self.0 += 1;
            let literal = |e: &tir::Expr| {
                matches!(e.kind, K::Unit | K::Bool(_) | K::Int(_) | K::Float(_) | K::Char(_) | K::Str(_) | K::Bytes(_))
            };
            if let K::Array(elements) = &e.kind
                && elements.iter().all(literal)
            {
                return;
            }
            if self.0 <= self.1 {
                walk_expr(self, e);
            }
        }
    }
    let mut count = Count(0, limit);
    count.block(body);
    count.0
}

/// C ABI wrappers generated on demand need a body in the callback's owning unit. Until the archive planner
/// explicitly assigns those wrapper roots, keep the already tested whole-module ABI for any such archive.
fn contains_callback(body: &tir::Block) -> bool {
    use tir::visit::{Visit, walk_expr};
    struct Find(bool);
    impl Visit for Find {
        fn expr(&mut self, e: &tir::Expr) {
            self.0 |= matches!(e.kind, tir::ExprKind::CFunction { external: false, .. });
            if !self.0 {
                walk_expr(self, e);
            }
        }
    }
    let mut find = Find(false);
    find.block(body);
    find.0
}

/// The plan for `program`, or `None` when it is compiled as one module: the build reads the whole module, or the
/// program is one unit's size.
pub(crate) fn plan(program: &Program, opts: &Options) -> Option<Plan> {
    if !eligible(opts) {
        return None;
    }
    let (owned, imported) =
        library_flags(program, opts.library_code, &opts.library_functions, opts.opt_level.optimized(), opts.library)
            .unwrap_or_default();
    let selection = Selection {
        program,
        library_code: opts.library_code,
        library: opts.library,
        owned: &owned,
        imported: &imported,
    };
    let archive = matches!(opts.library_code, LibraryCode::Build { .. });
    let reach = selection.reachable();
    let count = program.functions.len();
    let mut small = vec![false; count];
    let mut local = vec![false; count];
    let mut defined = Vec::new();
    let mut size = 0;
    for (i, f) in program.functions.made() {
        if archive && (f.exported || reach.functions[i] && !selection.is_library_leaf(i) && contains_callback(&f.body))
        {
            return None;
        }
        if !reach.functions[i] || selection.is_library_leaf(i) || imported.get(i).copied().unwrap_or(false) {
            continue;
        }
        let exprs = expressions(&f.body, usize::MAX);
        size += exprs;
        small[i] = exprs <= IMPORT_EXPRESSIONS;
        local[i] = !f.exported
            && match opts.library_code {
                LibraryCode::Link => program.precompiled.as_ref().is_some_and(|p| p.owner(i).is_some()),
                LibraryCode::Build { .. } => !selection.is_own_library_function(i),
                LibraryCode::Inline => false,
            };
        defined.push(i);
    }
    for (c, clos) in program.closures.iter().enumerate() {
        if reach.closures[c] {
            if archive && contains_callback(&clos.func.body) {
                return None;
            }
            size += expressions(&clos.func.body, usize::MAX);
        }
    }
    let instructions = size * TENTH_INSTRUCTIONS_PER_EXPRESSION / 10;
    let units = if archive {
        // Unlike the legacy path, no full LLVM module exists to measure. Estimate from TIR as for executables.
        // Cap at 16 here because each unit emits declarations for the whole archive and we must bound that work.
        unit_count(instructions.saturating_mul(2), defined.len(), opts.units)
    } else {
        unit_count(instructions, defined.len(), opts.units)
    };
    if units < 2 {
        return None;
    }
    let mut plan = Plan { units, owner: vec![None; count], small, local, reach, prefix: opts.local_prefix.clone() };
    let names: Vec<String> = defined.iter().map(|&i| plan.symbol(i, &program.functions[i])).collect();
    let owners = assign(&names, units);
    for (&i, &unit) in defined.iter().zip(&owners) {
        plan.owner[i] = Some(unit);
    }
    plan.units = owners.iter().copied().max().map_or(1, |last| last + 1);
    Some(plan)
}

/// What one unit's lowering reports besides its object.
#[derive(Default)]
pub(crate) struct UnitInfo {
    pub(crate) compiled: Vec<usize>,
    pub(crate) library_functions: Vec<String>,
    pub(crate) library_needs: Vec<String>,
    pub(crate) runs_tasks: bool,
    pub(crate) library_copies: usize,
}

/// Lowers and compiles every unit of `plan` with up to `opts.jobs` threads, and writes their objects next to
/// `object` (`split::unit_path`). Returns the objects in unit order.
pub(crate) fn emit(
    program: &Program,
    sources: &SourceMap,
    module_name: &str,
    object: &Path,
    opts: &Options,
    plan: &Plan,
) -> Result<Emitted, String> {
    let paths: Vec<PathBuf> = (0..plan.units).map(|index| unit_path(object, index)).collect();
    let results: Mutex<Vec<Option<(UnitResult, UnitInfo)>>> = Mutex::new((0..plan.units).map(|_| None).collect());
    let next = AtomicUsize::new(0);
    let workers = crate::resolve_jobs(opts.jobs).clamp(1, plan.units);
    let shared = Shared((program, sources));
    // The units' threads may make lazy entries of the program; meanwhile that happens under the loading lock.
    let readers = tir::lazy::shared_readers();
    std::thread::scope(|scope| -> Result<(), String> {
        let mut handles = Vec::new();
        for worker in 0..workers {
            let handle = std::thread::Builder::new()
                .name(format!("carrot-cgu-{worker}"))
                .stack_size(UNIT_STACK)
                .spawn_scoped(scope, || {
                    loop {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        if index >= plan.units {
                            break;
                        }
                        let started = Instant::now();
                        let mut info = UnitInfo::default();
                        let (program, sources) = shared.get();
                        let result =
                            emit_unit(program, sources, module_name, opts, plan, index, &paths[index], &mut info);
                        let entry = ((result, started.elapsed()), info);
                        results.lock().expect("a unit thread panicked")[index] = Some(entry);
                    }
                })
                .map_err(|e| format!("cannot start a code generation thread: {e}"))?;
            handles.push(handle);
        }
        for handle in handles {
            if handle.join().is_err() {
                return Err("a code generation thread panicked".to_string());
            }
        }
        Ok(())
    })?;
    drop(readers);
    finalize(program, opts, paths, results.into_inner().expect("a unit thread panicked"))
}

/// Combines the per-unit results of a partitioned build into an [`Emitted`].
pub(crate) fn finalize(
    program: &Program,
    opts: &Options,
    paths: Vec<PathBuf>,
    results: Vec<Option<(UnitResult, UnitInfo)>>,
) -> Result<Emitted, String> {
    let mut emitted = Emitted { objects: paths, ..Default::default() };
    let mut keys = std::collections::HashSet::new();
    let mut compiled = std::collections::BTreeSet::new();
    let mut defines = std::collections::BTreeSet::new();
    let mut needs = std::collections::BTreeSet::new();
    for entry in results {
        let ((result, took), info) = entry
            .unwrap_or(((Err("a codegen unit was not compiled".to_string()), Duration::ZERO), UnitInfo::default()));
        keys.extend(result?);
        emitted.unit_times.push(took);
        compiled.extend(info.compiled);
        defines.extend(info.library_functions);
        needs.extend(info.library_needs);
        emitted.runs_tasks |= info.runs_tasks;
        emitted.library_copies += info.library_copies;
    }
    if let Some(cache) = &opts.object_cache {
        cache.prune(&keys);
    }
    if opts.library_code != LibraryCode::Inline {
        emitted.compiled = compiled.into_iter().collect();
        // In the order of the program's functions, as one module lists them.
        let order: std::collections::HashMap<&str, usize> =
            program.functions.made().map(|(i, f)| (f.name.as_str(), i)).collect();
        let mut needs: Vec<String> = needs.into_iter().collect();
        needs.sort_by_key(|name| order.get(name.as_str()).copied().unwrap_or(usize::MAX));
        emitted.library_needs = needs;
        if matches!(opts.library_code, LibraryCode::Build { .. }) {
            let mut defines: Vec<String> = defines.into_iter().collect();
            defines.sort_by_key(|name| order.get(name.as_str()).copied().unwrap_or(usize::MAX));
            emitted.library_functions = defines;
            emitted.direct_archive_units = emitted.objects.len();
            debug_assert_eq!(
                crate::library_defines(program, opts),
                emitted.library_functions,
                "pure-TIR library_defines diverged from direct archive members"
            );
            let names: Vec<_> = emitted.library_functions.iter().chain(&emitted.library_needs).cloned().collect();
            emitted.library_uses = uses_among(program, &names);
            emitted.library_uses.truncate(emitted.library_functions.len());
        }
    }
    Ok(emitted)
}

/// Read-only access to the program for the units' threads.
///
/// The typed program is not `Sync` as a type: its tables are [`carrot_tir::LazyVec`]s whose entries a library's
/// decoder makes on first read, and the decoders hold `Rc` state. Sharing it is sound because nothing else is shared: the
/// types inside it use `Arc`; while the threads run ([`tir::lazy::shared_readers`]) an entry not made yet is made under
/// `carrot_tir`'s loading lock, one thread at a time, which is the only time the decoders' `Rc` state is touched; and
/// the program is borrowed shared while the threads run, so nothing changes it.
struct Shared<T>(T);

impl<T: Copy> Shared<T> {
    /// The shared value. A method, so a thread's closure captures the whole wrapper and not the field.
    fn get(&self) -> T {
        self.0
    }
}

// SAFETY: see the type's documentation; `T` is a pair of shared references to the program and its sources.
unsafe impl<T> Sync for Shared<T> {}

/// Lowers unit `index` of `plan` into a module of its own and compiles it to `path`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_unit(
    program: &Program,
    sources: &SourceMap,
    module_name: &str,
    opts: &Options,
    plan: &Plan,
    index: usize,
    path: &Path,
    info: &mut UnitInfo,
) -> Result<Option<String>, String> {
    let machine = crate::target_machine(opts.opt_level)?;
    let context = Context::create();
    let module = context.create_module(module_name);
    module.set_triple(&machine.get_triple());
    module.set_data_layout(&machine.get_target_data().get_data_layout());
    let mut cg = crate::new_codegen(&context, &module, &machine, program, sources, opts, None)?;
    cg.partition = Some((plan, index));
    cg.program()?;
    if opts.library_code != LibraryCode::Inline {
        info.compiled = cg.compiled_functions().to_vec();
        info.library_copies = cg.library_copies();
        info.library_needs = cg.needed_library_functions();
        if matches!(opts.library_code, LibraryCode::Build { .. }) {
            info.library_functions = cg.compiled_library_functions();
        }
        if index == 0 {
            info.runs_tasks = cg.reaches_task_worker();
        }
    }
    let import_library = cg.import_library;
    drop(cg);
    let exported: std::collections::HashSet<String> =
        program.functions.made().filter(|(_, f)| f.exported).map(|(_, f)| f.name.clone()).collect();
    let carrot: std::collections::HashSet<String> = program.functions.made().map(|(i, f)| plan.symbol(i, f)).collect();
    crate::legalize::legalize_large_aggregates(&module, &exported, &carrot);
    crate::add_unwind_tables(&module, false);
    module
        .run_passes(
            crate::cleanup_passes(opts.library_code, import_library),
            &machine,
            inkwell::passes::PassBuilderOptions::create(),
        )
        .map_err(|e| e.to_string_lossy().to_string())?;
    if let LibraryCode::Build { layer, .. } = opts.library_code {
        crate::split::separate_functions(&module, layer);
    }
    if crate::verify_ir() {
        module
            .verify()
            .map_err(|e| format!("LLVM verification of codegen unit {index} failed:\n{}", e.to_string_lossy()))?;
    }
    crate::split::compile_unit(&module, &machine, opts.opt_level, path, opts.object_cache.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;
    use carrot_diag::{FileId, Span};
    use tir::{Expr, ExprKind, Ty};

    fn span() -> Span {
        Span::new(FileId(0), 0, 0)
    }

    fn expr(kind: ExprKind) -> Expr {
        Expr { kind, ty: Ty::Unit, span: span() }
    }

    fn block(tail: Expr) -> tir::Block {
        tir::Block { stmts: Vec::new(), tail: Some(Box::new(tail)), close: span() }
    }

    #[test]
    fn archive_guard_distinguishes_internal_callbacks_from_extern_addresses() {
        let external = expr(ExprKind::CFunction { id: 0, external: true });
        let internal = expr(ExprKind::CFunction { id: 1, external: false });
        assert!(!contains_callback(&block(external.clone())));
        assert!(contains_callback(&block(expr(ExprKind::Array(vec![external, internal])))));
    }

    #[test]
    fn an_array_of_literals_is_one_expression() {
        // A `const` made by `embed` is an array of one literal per byte: a constant, not code to split.
        let bytes = expr(ExprKind::Array((0..65_536).map(|i| expr(ExprKind::Int(i % 251))).collect()));
        assert_eq!(expressions(&block(bytes), usize::MAX), 1);
        let computed = expr(ExprKind::Array(vec![expr(ExprKind::Int(1)), expr(ExprKind::Local(tir::LocalId(0)))]));
        assert_eq!(expressions(&block(computed), usize::MAX), 3, "an array with code in it counts its elements");
    }
}
