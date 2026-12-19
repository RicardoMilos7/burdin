//! Parallel code generation (issue #334): the finished module is split into codegen units, and each unit is
//! optimized and compiled to its own object file on its own thread.
//!
//! This is the path of the builds that read the whole module (`-g`, sanitizers, instrumentation, `--emit`, a
//! library, and the libraries' archives). Every other build lowers each unit on its own (`partition.rs`, issue
//! #1483), with the same unit count and the same owner for each function ([`unit_count`], [`assign`]).
//!
//! The typed tree is lowered to one LLVM module first, on one thread; that part is a small share of a build. The
//! expensive part is LLVM's optimizer and instruction selection, and those work on one module at a time, so the
//! module is cut into units the way LLVM's own `SplitModule` does it:
//!
//! 1. Unreferenced internal definitions are already gone (`emit_object` runs `globaldce` on every module), so a
//!    unit does not keep what the whole program never used.
//! 2. Every internal or private definition another unit could refer to is made external with hidden visibility and
//!    renamed `carrot.cgu.<name>`, so it is defined once in the linked program and cannot collide with a library
//!    symbol. A private `unnamed_addr` constant (a string literal, a vtable) has no identity, so every unit keeps its
//!    own copy instead, and the units that do not use it drop it.
//! 3. Each function with a body is owned by exactly one unit, chosen by a stable hash of its name (`assign`), so an
//!    edit to one function leaves every other unit, and its cached object, as it was; global variables, the
//!    module's inline assembly, and the appending globals (`llvm.global_ctors`) belong to the first unit.
//! 4. Each unit starts from a copy of the whole module (written once as bitcode, read once per unit) and turns what
//!    it does not own into declarations. In a release build a small function owned elsewhere stays visible as an
//!    `available_externally` definition until the optimizer has had the chance to inline it, so splitting costs
//!    little run-time speed.
//!
//! The number of units depends only on the program, never on the number of threads, so `-j 1` and `-j 16` write the
//! same objects and link the same executable. The objects are returned in unit order.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use inkwell::GlobalVisibility;
use inkwell::context::Context;
use inkwell::memory_buffer::MemoryBuffer;
use inkwell::module::{Linkage, Module};
use inkwell::passes::PassBuilderOptions;
use inkwell::targets::FileType;
use inkwell::values::FunctionValue;

use crate::{LibraryCode, ObjectCache, OptLevel};

/// About this many instructions make one unit: below it, a second thread costs more (reading the bitcode, and a
/// second copy of the runtime's constants) than it saves. Measured on a generated 16-module package of 65,000
/// instructions, where 8 units built fastest in both profiles.
pub const UNIT_INSTRUCTIONS: usize = 8_000;
/// The most units a program is split into, however large it is.
pub const MAX_UNITS: usize = 16;
/// A function this small (in instructions) owned by another unit stays inlinable in a release build.
const IMPORT_INSTRUCTIONS: usize = 40;
/// LLVM's passes recurse over the IR; a unit's thread gets the stack the compiler thread has.
pub(crate) const UNIT_STACK: usize = 256 << 20;

/// The number of units for a module of `instructions` instructions in `functions` defined functions. `requested`
/// (from `CARROT_CODEGEN_UNITS`) overrides the size rule, still at most one unit per function.
pub fn unit_count(instructions: usize, functions: usize, requested: Option<usize>) -> usize {
    let wanted = match requested {
        Some(n) => n,
        None => instructions / UNIT_INSTRUCTIONS,
    };
    wanted.clamp(1, MAX_UNITS.max(requested.unwrap_or(0))).min(functions.max(1))
}

/// Assigns each function to one of `units` units by a hash of its symbol name, so the unit a function lands in does not
/// depend on any other function (issue #1483). An edit that grows or shrinks one function, or adds one, changes only
/// the unit that owns it, and every other unit's module, and so its entry in the [`ObjectCache`], stays the same.
/// (Runs of functions in module order, balanced by instruction count, moved every later boundary instead.) Units no
/// function hashes to are dropped and the others renumbered in order, so every unit owns at least one function.
pub fn assign<N: AsRef<[u8]>>(names: &[N], units: usize) -> Vec<usize> {
    let units = units.clamp(1, names.len().max(1));
    let mut owners: Vec<usize> =
        names.iter().map(|name| (stable_hash(name.as_ref()) % units as u64) as usize).collect();
    let mut used = vec![false; units];
    owners.iter().for_each(|&unit| used[unit] = true);
    let mut renumber = vec![0; units];
    let mut next = 0;
    for (unit, used) in used.into_iter().enumerate() {
        renumber[unit] = next;
        next += usize::from(used);
    }
    owners.iter_mut().for_each(|unit| *unit = renumber[*unit]);
    owners
}

/// FNV-1a, then a final mix: the same on every run, platform, and build of the compiler (unlike `std`'s hasher, which
/// is seeded per process), so that the split, and with it the object cache, is reproducible.
pub(crate) fn stable_hash(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^ (h >> 33)
}

/// The instructions in `function`'s body.
fn instruction_count(function: FunctionValue<'_>) -> usize {
    function.get_basic_blocks().into_iter().map(|block| block.get_instructions().count()).sum()
}

/// What every unit needs to know about the split: who owns each function, and which functions are small enough to
/// import.
pub(crate) struct Plan {
    pub(crate) units: usize,
    owners: HashMap<Vec<u8>, usize>,
    small: HashSet<Vec<u8>>,
}

/// The weights of the module's defined functions, in module order. Used to choose the unit count before the module
/// is changed.
pub(crate) fn measure(module: &Module<'_>) -> (usize, usize) {
    let mut instructions = 0;
    let mut functions = 0;
    for function in module.get_functions() {
        if function.count_basic_blocks() > 0 {
            instructions += instruction_count(function);
            functions += 1;
        }
    }
    (instructions, functions)
}

/// Prepares `module` for splitting into `units` units (steps 1-3 above) and returns the plan.
pub(crate) fn prepare(module: &Module<'_>, units: usize, prefix: &str) -> Plan {
    let mut anonymous = 0usize;
    let mut rename = |name: &[u8]| -> String {
        if name.is_empty() {
            anonymous += 1;
            format!("{prefix}.anon.{anonymous}")
        } else {
            format!("{prefix}.{}", String::from_utf8_lossy(name))
        }
    };
    let mut defined = Vec::new();
    for function in module.get_functions() {
        // A copy of a function another object defines belongs to no unit: each one imports it.
        if function.count_basic_blocks() == 0 || function.get_linkage() == Linkage::AvailableExternally {
            continue;
        }
        let global = function.as_global_value();
        if matches!(global.get_linkage(), Linkage::Internal | Linkage::Private) {
            global.set_name(&rename(global.get_name().to_bytes()));
            global.set_linkage(Linkage::External);
            global.set_visibility(GlobalVisibility::Hidden);
        }
        defined.push(function);
    }
    for global in module.get_globals() {
        if global.is_declaration() || global.get_linkage() == Linkage::Appending {
            continue;
        }
        let local = matches!(global.get_linkage(), Linkage::Internal | Linkage::Private);
        let copyable = local && global.is_constant() && global.has_unnamed_addr();
        if local && !copyable {
            global.set_name(&rename(global.get_name().to_bytes()));
            global.set_linkage(Linkage::External);
            global.set_visibility(GlobalVisibility::Hidden);
        }
    }
    let weights: Vec<usize> = defined.iter().map(|f| instruction_count(*f)).collect();
    let names: Vec<Vec<u8>> = defined.iter().map(|f| f.get_name().to_bytes().to_vec()).collect();
    let assigned = assign(&names, units);
    let mut owners = HashMap::new();
    let mut small = HashSet::new();
    for ((name, unit), weight) in names.into_iter().zip(&assigned).zip(&weights) {
        if *weight <= IMPORT_INSTRUCTIONS {
            small.insert(name.clone());
        }
        owners.insert(name, *unit);
    }
    let units = assigned.iter().copied().max().map_or(1, |last| last + 1);
    Plan { units, owners, small }
}

/// The path of unit `index`'s object: `object` itself for the first, `<stem>.<index>.<ext>` for the others.
pub(crate) fn unit_path(object: &Path, index: usize) -> PathBuf {
    if index == 0 {
        return object.to_path_buf();
    }
    let stem = object.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let name = match object.extension() {
        Some(ext) => format!("{stem}.{index}.{}", ext.to_string_lossy()),
        None => format!("{stem}.{index}"),
    };
    object.with_file_name(name)
}

/// What one codegen unit leaves behind: whether it compiled, its cache key, and how long it took.
pub(crate) type UnitResult = (Result<Option<String>, String>, Duration);

/// Splits `module` into `units` units, and writes one object per unit with `jobs` threads. Returns the objects in unit
/// order, and how long each unit took in the same order. On failure the error of the first failing unit (in unit
/// order) is returned.
#[allow(clippy::too_many_arguments)]
#[allow(dead_code)]
pub(crate) fn emit_units(
    module: &Module<'_>,
    units: usize,
    jobs: usize,
    level: OptLevel,
    object: &Path,
    cache: Option<&ObjectCache>,
    prefix: &str,
    library_code: LibraryCode,
) -> Result<(Vec<PathBuf>, Vec<Duration>), String> {
    let plan = prepare(module, units, prefix);
    let bitcode = module.write_bitcode_to_memory();
    let bitcode = bitcode.as_slice();
    let paths: Vec<PathBuf> = (0..plan.units).map(|index| unit_path(object, index)).collect();
    let results: Mutex<Vec<Option<UnitResult>>> = Mutex::new(vec![None; plan.units]);
    let next = AtomicUsize::new(0);
    let workers = jobs.clamp(1, plan.units);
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
                        let result = emit_unit(bitcode, &plan, index, level, &paths[index], cache, library_code);
                        let took = started.elapsed();
                        results.lock().expect("a unit thread panicked")[index] = Some((result, took));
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
    let mut times = Vec::with_capacity(plan.units);
    let mut keys = HashSet::new();
    for entry in results.into_inner().expect("a unit thread panicked") {
        let (result, took) = entry.unwrap_or((Err("a codegen unit was not compiled".to_string()), Duration::ZERO));
        keys.extend(result?);
        times.push(took);
    }
    if let Some(cache) = cache {
        cache.prune(&keys);
    }
    Ok((paths, times))
}

/// Gives each function of a library archive's member a section of its own, so the linker leaves out the ones the
/// program does not reach (`spec/ctlib.md`, CL15). Mach-O splits a section at its symbols and needs nothing.
///
/// Two libraries can each hold the code of one instance of a generic function, when the earlier one came to use it
/// after the later one was compiled (CL16). The linker keeps one of them.
pub(crate) fn separate_functions(module: &Module<'_>, layer: usize) {
    let triple = module.get_triple();
    let triple = triple.as_str().to_string_lossy();
    let defined = |f: &FunctionValue<'_>| f.count_basic_blocks() > 0 && f.get_linkage() != Linkage::AvailableExternally;
    for function in module.get_functions().filter(defined) {
        let global = function.as_global_value();
        let name = global.get_name().to_string_lossy().to_string();
        let shared = layer > 0 && global.get_linkage() == Linkage::External;
        if shared {
            global.set_linkage(Linkage::WeakODR);
        }
        if triple.contains("windows") {
            // `link.exe` leaves out sections only when they are COMDATs.
            let comdat = module.get_or_insert_comdat(&name);
            comdat.set_selection_kind(match shared {
                true => inkwell::comdat::ComdatSelectionKind::Any,
                false => inkwell::comdat::ComdatSelectionKind::NoDuplicates,
            });
            global.set_comdat(comdat);
        } else if !triple.contains("darwin") && !triple.contains("apple") {
            global.set_section(Some(&format!(".text.{name}")));
        }
    }
}

/// Compiles unit `index` from the whole module's `bitcode` into `path`. With a cache, the unit's object is fetched
/// when the unit's module (as it is before the optimizer) was compiled before, and stored otherwise; the result is
/// the cache key the unit used.
pub(crate) fn emit_unit(
    bitcode: &[u8],
    plan: &Plan,
    index: usize,
    level: OptLevel,
    path: &Path,
    cache: Option<&ObjectCache>,
    library_code: LibraryCode,
) -> Result<Option<String>, String> {
    let context = Context::create();
    let buffer = MemoryBuffer::create_from_memory_range(bitcode, "carrot-unit");
    let module = Module::parse_bitcode_from_buffer(&buffer, &context).map_err(|e| e.to_string())?;
    let machine = crate::target_machine(level)?;
    isolate_unit(&module, plan, index, level, library_code, &machine)?;
    compile_unit(&module, &machine, level, path, cache)
}

/// Applies the split policy to an already lowered module. A one-unit library can apply the same policy in its
/// original context rather than serializing and immediately parsing that module on another worker.
pub(crate) fn isolate_unit(
    module: &Module<'_>,
    plan: &Plan,
    index: usize,
    level: OptLevel,
    library_code: LibraryCode,
    machine: &inkwell::targets::TargetMachine,
) -> Result<(), String> {
    let mut imports = Vec::new();
    for function in module.get_functions() {
        if function.count_basic_blocks() == 0 {
            continue;
        }
        if function.get_linkage() == Linkage::AvailableExternally {
            // External until what this unit does not own is gone.
            function.as_global_value().set_linkage(Linkage::External);
            imports.push(function);
            continue;
        }
        let name = function.get_name().to_bytes();
        let owner = plan.owners.get(name).copied().unwrap_or(0);
        if owner == index {
            continue;
        }
        if level.optimized() && plan.small.contains(name) {
            imports.push(function);
        } else {
            function.as_global_value().set_linkage(Linkage::AvailableExternally);
        }
    }
    let mut appending = Vec::new();
    for global in module.get_globals() {
        if global.is_declaration() || index == 0 {
            continue;
        }
        match global.get_linkage() {
            Linkage::Appending => appending.push(global),
            Linkage::External => global.set_linkage(Linkage::AvailableExternally),
            _ => {}
        }
    }
    for global in appending {
        // SAFETY: an appending global (`llvm.global_ctors`, `llvm.used`) has no uses; the first unit keeps it.
        unsafe { global.delete() };
    }
    if index != 0 {
        module.set_inline_assembly("");
    }
    // What another unit defines becomes a declaration, and what this unit no longer uses goes.
    module
        .run_passes("elim-avail-extern,globaldce", machine, PassBuilderOptions::create())
        .map_err(|e| e.to_string_lossy().to_string())?;
    if level.optimized() {
        for function in imports {
            function.as_global_value().set_linkage(Linkage::AvailableExternally);
        }
    }
    if let LibraryCode::Build { layer, .. } = library_code {
        separate_functions(&module, layer);
    }
    if crate::verify_ir() {
        module
            .verify()
            .map_err(|e| format!("LLVM verification of codegen unit {index} failed:\n{}", e.to_string_lossy()))?;
    }
    Ok(())
}

/// Optimizes a finished unit and writes its object to `path`. With a cache, the object is fetched when the unit's
/// module (as it is before the optimizer) was compiled before, and stored otherwise; the result is the cache key the
/// unit used.
pub(crate) fn compile_unit(
    module: &Module<'_>,
    machine: &inkwell::targets::TargetMachine,
    level: OptLevel,
    path: &Path,
    cache: Option<&ObjectCache>,
) -> Result<Option<String>, String> {
    let key = cache.map(|c| {
        let unit = module.write_bitcode_to_memory();
        let triple = module.get_triple();
        c.key(unit.as_slice(), level.number(), &triple.as_str().to_string_lossy())
    });
    if let (Some(cache), Some(key)) = (cache, &key)
        && cache.fetch(key, path)
    {
        return Ok(Some(key.clone()));
    }
    if level.optimized() {
        // The imports this unit never calls go before the optimizer spends time on them.
        let pipeline = format!("globaldce,{}", level.pipeline());
        module
            .run_passes(&pipeline, machine, PassBuilderOptions::create())
            .map_err(|e| e.to_string_lossy().to_string())?;
    }
    machine.write_to_file(module, FileType::Object, path).map_err(|e| e.to_string_lossy().to_string())?;
    if let (Some(cache), Some(key)) = (cache, &key) {
        cache.store(key, path);
    }
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_unit_original_context_has_the_same_cache_input_as_bitcode_roundtrip() {
        let ir = b"source_filename = \"one-unit\"\n\
            @state = internal global i64 7\n\
            @text = private unnamed_addr constant [4 x i8] c\"abc\\00\"\n\
            @llvm.global_ctors = appending global [1 x {i32, ptr, ptr}] [{i32, ptr, ptr} {i32 65535, ptr @init, ptr null}]\n\
            define internal void @init() { store i64 9, ptr @state ret void }\n\
            define available_externally i64 @inliner(i64 %v) { %r = add i64 %v, 3 ret i64 %r }\n\
            define internal ptr @literal() { ret ptr @text }\n\
            define i64 @answer() { %s = load i64, ptr @state %r = call i64 @inliner(i64 %s) %p = call ptr @literal() ret i64 %r }\n";
        for level in [OptLevel::None, OptLevel::O1, OptLevel::O3] {
            for library_code in [
                LibraryCode::Inline,
                LibraryCode::Build { checking: false, layer: 0 },
                LibraryCode::Build { checking: true, layer: 2 },
            ] {
                let context = Context::create();
                let module =
                    context.create_module_from_ir(MemoryBuffer::create_from_memory_range_copy(ir, "one-unit")).unwrap();
                let machine = crate::target_machine(level).unwrap();
                module.set_triple(&crate::target_triple().unwrap());
                module.set_data_layout(&machine.get_target_data().get_data_layout());
                let plan = prepare(&module, 1, "carrot.cgu");
                assert_eq!(plan.units, 1);
                let bitcode = module.write_bitcode_to_memory();
                let copied_context = Context::create();
                let parsed = Module::parse_bitcode_from_buffer(&bitcode, &copied_context).unwrap();
                isolate_unit(&module, &plan, 0, level, library_code, &machine).unwrap();
                isolate_unit(&parsed, &plan, 0, level, library_code, &machine).unwrap();
                module.verify().unwrap();
                parsed.verify().unwrap();
                assert_eq!(
                    module.write_bitcode_to_memory().as_slice(),
                    parsed.write_bitcode_to_memory().as_slice(),
                    "one-unit fast path must retain the exact object-cache input for {level:?}/{library_code:?}"
                );
                assert!(module.get_global("llvm.global_ctors").is_some());
                assert!(module.get_function("carrot.cgu.init").is_some());
                assert!(module.get_function("answer").is_some());
            }
        }
    }

    #[test]
    fn small_programs_stay_in_one_unit() {
        assert_eq!(unit_count(0, 0, None), 1);
        assert_eq!(unit_count(UNIT_INSTRUCTIONS - 1, 500, None), 1);
        assert_eq!(unit_count(UNIT_INSTRUCTIONS * 3, 500, None), 3);
        assert_eq!(unit_count(UNIT_INSTRUCTIONS * 100, 500, None), MAX_UNITS);
    }

    #[test]
    fn a_request_overrides_the_size_rule_but_not_the_function_count() {
        assert_eq!(unit_count(10, 500, Some(4)), 4);
        assert_eq!(unit_count(10, 3, Some(8)), 3);
        assert_eq!(unit_count(10, 500, Some(1)), 1);
        assert_eq!(unit_count(10, 500, Some(32)), 32);
    }

    #[test]
    fn units_are_chosen_by_name_and_never_empty() {
        let names: Vec<String> = (0..200).map(|i| format!("main.f{i}")).collect();
        let owners = assign(&names, 8);
        assert_eq!(owners.len(), names.len());
        let units = owners.iter().max().unwrap() + 1;
        assert_eq!(units, 8, "200 functions fill 8 units");
        for unit in 0..units {
            let count = owners.iter().filter(|&&u| u == unit).count();
            assert!((10..=45).contains(&count), "unit {unit} owns {count} of 200 functions");
        }
        assert_eq!(assign(&["a", "b"], 8).iter().max(), Some(&1), "at most one unit per function, none empty");
        assert_eq!(assign(&Vec::<&str>::new(), 4), Vec::<usize>::new());
    }

    #[test]
    fn adding_a_function_moves_no_other_function() {
        // Issue #1483: with runs balanced by size, a function added (or grown) early shifted every later boundary,
        // and every later unit missed the object cache.
        let before: Vec<String> = (0..100).map(|i| format!("module{}.f{i}", i % 7)).collect();
        let mut after = before.clone();
        after.insert(3, "module0.new_function".to_string());
        let (old, new) = (assign(&before, 6), assign(&after, 6));
        let new_without: Vec<usize> = new.iter().enumerate().filter(|(i, _)| *i != 3).map(|(_, &u)| u).collect();
        assert_eq!(old, new_without);
        assert_eq!(assign(&before, 6), old, "the split is the same on every run");
    }
}
