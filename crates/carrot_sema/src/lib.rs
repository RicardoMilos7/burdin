//! Name resolution and type checking. Produces the typed tree in [`carrot_tir`].
//!
//! The checker covers the stage 0 language up to milestone 9: every file is a module, packages import each other
//! with `use`, `priv` items are package-private, and `extern "C"` declarations plus `unsafe` blocks expose the C
//! ABI (see `modules.rs` and `unsafe.rs`). Everything else is reported with `Code::UNSUPPORTED` until its milestone;
//! `spec/e9000-audit.md` lists every remaining site with the milestone and issue that remove it.
//!
//! Generics are monomorphized here, so the memory checks (`carrot_check`) and code generation only ever see
//! concrete types. The work is organized in phases over one `Sema` (`session.rs`):
//!
//! 1. `declare`: names of types, interfaces, functions, constants, and extern functions.
//! 2. `imports`: `use` items, copied into each module's namespace; `impls` registers the impl blocks.
//! 3. `resolve` and `bodies`: written types and function bodies (`fncx` checks one body), repeated with
//!    `instances` until no generic instance is missing.
//! 4. `validate` and `derives`: checks that need the whole program.

mod aliases;
mod annotations;
mod any;
mod bodies;
mod builtins;
mod cache;
mod consteval;
mod consts;
mod declare;
mod derives;
mod test_expand;
use carrot_tir::exhaust;
mod extensions;
mod fncx;
mod generics;
mod globals;
mod impl_match;
#[cfg(test)]
mod impl_tests;
mod impls;
mod imports;
mod instances;
mod iterators;
#[cfg(test)]
mod lazy_method_tests;
pub mod library;
mod markers;
mod materialize;
mod methods;
mod opaque;
mod prelude;
mod resolve;
#[cfg(test)]
mod round_tests;
mod serial;
mod session;
#[cfg(test)]
mod simd_tests;
mod snapshot;
mod std_cache;
mod stored;
#[cfg(test)]
mod testutil;
mod types;
mod user_derives;
mod validate;

pub use cache::{BodyKeys, CheckCache, CheckStats, Edit};
pub use exhaust::{missing_patterns, missing_patterns_in};
pub use globals::{ITERATOR_ADAPTER_FNS, ITERATOR_ITEM_FNS, ITERATOR_NUMBER_FNS};
pub use stored::Stored;

use carrot_diag::{Diagnostics, FileId, SourceMap};
use carrot_syntax::ast;
use carrot_tir::{MemoryCheck, Program};
use session::Sema;

/// One module of a package: a source file and the path it is known by. A single-file target is one module with an
/// empty path.
pub struct Module<'a> {
    pub file: FileId,
    /// The path inside the package's `src`, for example `["geometry", "shapes"]`.
    pub path: Vec<String>,
    pub ast: &'a ast::File,
}

/// A language edition (`docs/releasing.md`, "Editions and migrations"; `spec/fix.md`, FX10): the meaning of the
/// language a package is written against. Each package names its own in `carrot.toml`; packages of different
/// editions link together, and every rule an edition changes is checked with the edition of the package whose
/// source is being checked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Edition {
    /// The first edition.
    E2024,
    /// Removes the forms edition 2024 deprecates (`spec/fix.md`, FX11).
    E2026,
    /// Reference parameters and owned-by-default parameters (`spec/reference-parameters.md`, BP12): `x: T` owns its
    /// argument, `x: &T` and `x: &mut T` borrow it, receivers are `self`, `&self`, and `&mut self`, and `own`, the
    /// `mut` parameter and receiver conventions, and the `mut` argument marker are errors. The default of a package
    /// whose manifest names none, and of a one-file target (`spec/reference-parameters.md`, step 6; issue #1273).
    #[default]
    E2027,
}

impl Edition {
    /// Every edition this compiler knows, oldest first.
    pub const ALL: [Edition; 3] = [Edition::E2024, Edition::E2026, Edition::E2027];
    /// The newest edition: what `carrot fix --migrate` moves a package to.
    pub const LATEST: Edition = Edition::E2027;

    pub fn as_str(self) -> &'static str {
        match self {
            Edition::E2024 => "2024",
            Edition::E2026 => "2026",
            Edition::E2027 => "2027",
        }
    }

    pub fn parse(text: &str) -> Option<Edition> {
        Edition::ALL.into_iter().find(|e| e.as_str() == text)
    }

    /// The edition after this one, if there is one.
    pub fn next(self) -> Option<Edition> {
        Edition::ALL.into_iter().find(|e| *e > self)
    }
}

/// One package of the compilation. The package being built is marked `is_root`; its dependencies are the rest.
pub struct Package<'a> {
    pub name: String,
    pub is_root: bool,
    /// The edition the package's source is written against.
    pub edition: Edition,
    /// The packages this one may import from, by the name its `use` items write.
    pub deps: Vec<(String, usize)>,
    /// The module other packages reach as `use <package>` (an index into `modules`).
    pub root_module: Option<usize>,
    /// The official packages this package could declare but does not. A `use` of one of them that finds nothing
    /// says how to add it (`spec/packages.md`, PKG18); empty for a package that has no manifest to add it to.
    pub official: Vec<String>,
    /// Whether a build checks the package once, as a library, and keeps the result for later builds
    /// (`spec/ctlib.md`, CL11-CL13).
    pub library: library::Library,
    /// The native libraries the package links on this target, which its library records (CL9).
    pub link_libs: Vec<String>,
    /// The hash of the package's content (`library::Chain::contents`) when it is already known: a package that came
    /// from a shipped bundle of the official packages (`spec/ctlib.md`, CL17), whose text is the library's own.
    /// `None` hashes the modules.
    pub content: Option<String>,
    pub modules: Vec<Module<'a>>,
}

/// What the entry point of this build is: the program's `main`, its `test` items, or its `bench` items. `carrot
/// build` and `carrot run` check a program; `carrot test` checks the entry package's tests and needs no `main`;
/// `carrot bench` checks its benches the same way (`spec/bench.md`, BN2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum EntryMode {
    /// The program's `main` function.
    #[default]
    Build,
    /// The `test` items of the entry package (`carrot test`).
    Test,
    /// The `bench` items of the entry package (`carrot bench`).
    Bench,
    /// The `fuzz` targets of the entry package (`carrot fuzz`, `spec/fuzz.md`).
    Fuzz,
    /// Analyze ordinary code with build assertions and test-only declarations with test assertions
    /// (`lint`, `fix`, `doc` and the language server).
    Lint,
}

impl EntryMode {
    /// Both the runner and the linter check the entry package's tests, including nested groups.
    pub(crate) fn includes_tests(self) -> bool {
        matches!(self, EntryMode::Test | EntryMode::Lint)
    }

    /// Whether `main` is required and called. Test and bench builds replace the entry point with their own
    /// dispatcher, so a package whose items all live in other files needs none.
    pub fn wants_main(self) -> bool {
        self == EntryMode::Build
    }
}

/// Type-checks a parsed program. `entry_package` and `entry_module` name the module whose `main` is the program's
/// entry point (the module index is relative to that package). With [`EntryMode::Test`], the `test` items of the
/// entry package are declared and checked too, and `main` is not required; that is what `carrot test` builds
/// ([`EntryMode::Bench`] is `carrot bench` over `bench` items, `spec/bench.md`). `traces` turns on the source
/// locations the dynamic `AnyError` records in a debug build (`spec/errors.md`, ERR7), and `sources` is the map those
/// locations (and the typed test assertions) are read from.
/// Errors go to `diags`; the program is returned either way, because the memory checks still run on it to report
/// every error in the file. Do not generate code when `diags` has errors.
pub fn check<'a>(
    packages: &'a [Package<'a>],
    entry_package: usize,
    entry_module: usize,
    mode: EntryMode,
    traces: bool,
    sources: &'a SourceMap,
    diags: &mut Diagnostics,
) -> Program {
    let mut cache = CheckCache::disabled();
    check_cached(packages, entry_package, entry_module, mode, traces, sources, diags, &mut cache)
        .expect("a check with no cancel flag finishes")
}

/// [`check`] through a cache of checked bodies: a body whose text, declarations, and registry state are unchanged
/// since a run the cache saw is not checked again. The result is the same program and the same diagnostics as
/// [`check`] gives (`spec/query.md`, QL4). Returns `None` when the cache's cancel flag was set before the run
/// finished; `diags` then holds nothing useful and the cache stays valid.
#[allow(clippy::too_many_arguments)]
pub fn check_cached<'a>(
    packages: &'a [Package<'a>],
    entry_package: usize,
    entry_module: usize,
    mode: EntryMode,
    traces: bool,
    sources: &'a SourceMap,
    diags: &mut Diagnostics,
    cache: &mut CheckCache,
) -> Option<Program> {
    check_cached_with(packages, entry_package, entry_module, mode, traces, sources, diags, cache, None)
}

/// [`check_cached`], on top of the checked libraries (`spec/ctlib.md`, CL11), with the methods of concrete `std` and
/// dependency instances created only when a body names them (`spec/query.md`, QL12), when `memory` is the memory checks, which a library passes
/// with its round. A run that reports an error inside a library is repeated without either: which of a library's bodies report a bad
/// instance depends on the methods that were created.
#[allow(clippy::too_many_arguments)]
pub fn check_cached_with<'a>(
    packages: &'a [Package<'a>],
    entry_package: usize,
    entry_module: usize,
    mode: EntryMode,
    traces: bool,
    sources: &'a SourceMap,
    diags: &mut Diagnostics,
    cache: &mut CheckCache,
    memory: Option<MemoryCheck>,
) -> Option<Program> {
    if let Some(memory) = memory {
        let mut lazy_diags = Diagnostics::default();
        let split = std::env::var_os("CARROT_NO_STD_ROUND").is_none();
        let mut program = None;
        if split {
            program = run_rounds(
                packages,
                entry_package,
                entry_module,
                mode,
                traces,
                sources,
                memory,
                &mut lazy_diags,
                cache,
            );
        }
        // No library to check first, or one that reports something: everything is checked in one round.
        if program.is_none() && !cache.cancelled() {
            lazy_diags = Diagnostics::default();
            let (reached, entry) = reached_only(packages, entry_package);
            program = run_check(&reached, entry, entry_module, mode, traces, sources, &mut lazy_diags, cache, true);
        }
        if cache.cancelled() {
            return None;
        }
        if let Some(program) = program
            && !reports_in_library(packages, &lazy_diags)
        {
            diags.absorb(lazy_diags);
            return Some(program);
        }
    }
    let (reached, entry) = reached_only(packages, entry_package);
    run_check(&reached, entry, entry_module, mode, traces, sources, diags, cache, false)
}

/// `packages` without the ones no root package reaches through its dependencies, and the new index of the entry
/// package: what a check in one round from source reads. Such a package is in the program only because the bundle of
/// the official packages has it (`spec/ctlib.md`, CL17), and checking it from source would only take time.
fn reached_only<'a>(packages: &[Package<'a>], entry_package: usize) -> (Vec<Package<'a>>, usize) {
    let mut reached: Vec<bool> = packages.iter().map(|p| p.is_root).collect();
    reached[entry_package] = true;
    let mut pending: Vec<usize> = (0..packages.len()).filter(|&i| reached[i]).collect();
    while let Some(package) = pending.pop() {
        for &(_, dep) in &packages[package].deps {
            if !reached[dep] {
                reached[dep] = true;
                pending.push(dep);
            }
        }
    }
    let mut new_index = vec![usize::MAX; packages.len()];
    for (new, old) in (0..packages.len()).filter(|&i| reached[i]).enumerate() {
        new_index[old] = new;
    }
    let kept = (0..packages.len())
        .filter(|&i| reached[i])
        .map(|i| {
            let p = &packages[i];
            Package {
                name: p.name.clone(),
                is_root: p.is_root,
                edition: p.edition,
                deps: p.deps.iter().map(|(name, dep)| (name.clone(), new_index[*dep])).collect(),
                root_module: p.root_module,
                official: p.official.clone(),
                library: p.library,
                link_libs: p.link_libs.clone(),
                content: p.content.clone(),
                modules: p.modules.iter().map(|m| Module { file: m.file, path: m.path.clone(), ast: m.ast }).collect(),
            }
        })
        .collect();
    (kept, new_index[entry_package])
}

/// Whether an error of `diags` points into a package other than the one being built.
fn reports_in_library(packages: &[Package], diags: &Diagnostics) -> bool {
    diags.has_errors() && {
        let own = |file| packages.iter().any(|p| p.is_root && p.modules.iter().any(|m| m.file == file));
        diags.iter().any(|d| d.severity == carrot_diag::Severity::Error && !own(d.span.file))
    }
}

#[allow(clippy::too_many_arguments)]
fn run_check<'a>(
    packages: &'a [Package<'a>],
    entry_package: usize,
    entry_module: usize,
    mode: EntryMode,
    traces: bool,
    sources: &'a SourceMap,
    diags: &mut Diagnostics,
    cache: &mut CheckCache,
    lazy_methods: bool,
) -> Option<Program> {
    let sema_start = std::time::Instant::now();
    let entry = (entry_package, entry_module);
    cache.begin(|| cache::declaration_fingerprint(&[], packages, lazy_methods, entry, mode, traces, sources));
    let mut sema = Sema::new(packages, entry_package, entry_module, mode, traces, sources);
    sema.lazy_methods = lazy_methods;
    sema.declare_all(diags);
    let (functions, consts, closures) = sema.settle(diags, cache)?;
    let r = sema.finish(functions, consts, closures, diags);
    let bodies_time = cache.stats().check_bodies_time;
    cache.record_timings(sema_start.elapsed().saturating_sub(bodies_time), bodies_time);
    Some(r)
}

/// The chain of the libraries among `packages` (`spec/ctlib.md`, CL13).
fn library_chain(packages: &[Package], sources: &SourceMap) -> library::Chain {
    let described: Vec<library::Described> = packages
        .iter()
        .map(|p| library::Described {
            name: &p.name,
            is_root: p.is_root,
            library: p.library,
            content: p.content.as_deref(),
            edition: p.edition,
            deps: &p.deps,
            root_module: p.root_module,
            modules: (p.modules.iter())
                .map(|m| {
                    let file = sources.get(m.file);
                    (m.path.as_slice(), file.path.as_str(), &*file.text)
                })
                .collect(),
        })
        .collect();
    library::chain(&described)
}

/// The packages with the libraries first, in the order of their chain, the new index of each package, and the chain.
/// `None` when no package is a library. The ids a library round gives do not depend on the program,
/// because what comes before a library depends only on the chain.
fn libraries_first<'a>(
    packages: &[Package<'a>],
    sources: &SourceMap,
) -> Option<(Vec<Package<'a>>, Vec<usize>, library::Chain)> {
    let chain = library_chain(packages, sources);
    if chain.order.is_empty() {
        return None;
    }
    let order: Vec<usize> =
        chain.order.iter().copied().chain((0..packages.len()).filter(|i| !chain.order.contains(i))).collect();
    let mut new_index = vec![0; packages.len()];
    for (new, &old) in order.iter().enumerate() {
        new_index[old] = new;
    }
    let reordered: Vec<Package<'a>> = order
        .iter()
        .map(|&old| {
            let p = &packages[old];
            Package {
                name: p.name.clone(),
                is_root: p.is_root,
                edition: p.edition,
                deps: p.deps.iter().map(|(name, dep)| (name.clone(), new_index[*dep])).collect(),
                root_module: p.root_module,
                official: p.official.clone(),
                library: p.library,
                content: p.content.clone(),
                link_libs: p.link_libs.clone(),
                modules: p.modules.iter().map(|m| Module { file: m.file, path: m.path.clone(), ast: m.ast }).collect(),
            }
        })
        .collect();
    Some((reordered, new_index, chain))
}

/// The state after the library rounds of the first `layers` packages of `packages`, one round per package (CL11): read from the
/// library stored last in the chain (CL12), then extended with the ones after it, each checked now and stored for the
/// next run. Returns the state and how many packages it has; a package that reports anything ends the chain, and the
/// program's own round checks it and the rest. `None` when not even the first checks, or the run was cancelled.
fn library_rounds<'a>(
    packages: &'a [Package<'a>],
    chain: &library::Chain,
    layers: usize,
    traces: bool,
    sources: &'a SourceMap,
    memory: MemoryCheck,
    cache: &mut CheckCache,
) -> Option<(Sema<'a>, usize)> {
    let keys = &chain.keys[..layers];
    let load = |count: usize, bytes: &'static [u8]| {
        let modules = packages[..count].iter().flat_map(|p| &p.modules);
        let asts: Vec<&ast::File> = modules.clone().map(|m| m.ast).collect();
        let files: Vec<FileId> = modules.map(|m| m.file).collect();
        let mut sema = snapshot::load(bytes, asts, files, EntryMode::Build, traces, sources)?;
        sema.library_keys = keys[..count].to_vec();
        sema.library_consts = sema.const_decls.len();
        Some(sema)
    };
    let mut done: Option<(Sema<'a>, &'static [u8])> = None;
    let mut count = keys.len();
    // The run that makes the bundle of the official packages checks again every package whose state it does not hold:
    // making a library's archive needs the state after it, and the bundle's files keep only the last (CL17).
    if library::make_bundle() {
        while count > 0 && !library::in_memory(&keys[count - 1]) {
            count -= 1;
        }
    }
    // Nothing after a package that is known not to check as a library can be one.
    for (i, key) in keys.iter().enumerate() {
        if library::refused(&packages[i].name, key) {
            count = count.min(i);
            break;
        }
    }
    while count > 0 && done.is_none() {
        done = library::load_state(&packages[count - 1].name, &keys[count - 1])
            .and_then(|bytes| Some((load(count, bytes)?, bytes)));
        if done.is_none() {
            count -= 1;
        }
    }
    let round_trip = std::env::var_os("CARROT_SNAPSHOT_ROUNDTRIP").is_some();
    while count < keys.len() {
        let (package, key) = (&packages[count], &keys[count]);
        if library::refused(&package.name, key) {
            break;
        }
        let (before, bytes) = match done.take() {
            Some((sema, bytes)) => (sema, Some(bytes)),
            None => (Sema::empty(EntryMode::Build, traces, sources), None),
        };
        match check_library(before, packages, count, memory, cache) {
            Some(mut sema) => {
                let embedded = sema.globals.embedded.borrow().clone();
                // A bundle of the official packages keeps one state, after the last of them (CL17).
                let keep_state = !library::make_bundle()
                    || package.library != library::Library::Bundled
                    || count == 0
                    || count + 1 == library::bundled_prefix(packages, keys.len());
                let state = library::save(
                    package,
                    key,
                    &chain.contents[count],
                    sources,
                    &embedded,
                    snapshot::save(&sema),
                    keep_state,
                );
                count += 1;
                if round_trip || count < keys.len() {
                    // Continue from the bytes, not from the state that wrote them: what a later run does, and what
                    // lets the next save copy the entries this round did not read.
                    sema = load(count, state).expect("a library's state reads back");
                }
                sema.library_keys = keys[..count].to_vec();
                sema.library_consts = sema.const_decls.len();
                done = Some((sema, state));
            }
            None if cache.cancelled() => return None,
            None => {
                library::save(package, key, &chain.contents[count], sources, &[], Vec::new(), true);
                // The state before it was used up by the attempt; read it again.
                done = bytes.and_then(|bytes| Some((load(count, bytes)?, bytes)));
                break;
            }
        }
    }
    // Only a run over the whole chain, every library of which checked, makes the bundle.
    if library::make_bundle() && count == keys.len() && keys.len() == chain.keys.len() {
        library::write_bundle(packages, chain, count);
    }
    done.map(|(sema, _)| (sema, count))
}

/// Checks package `index` of `packages` as a library, on top of the state `sema` of the packages before it, and
/// freezes what checked (CL11). `None` when it reports anything.
fn check_library<'a>(
    mut sema: Sema<'a>,
    packages: &'a [Package<'a>],
    index: usize,
    memory: MemoryCheck,
    cache: &mut CheckCache,
) -> Option<Sema<'a>> {
    sema.lazy_methods = true;
    sema.library = true;
    sema.start = sema.round_start();
    sema.reset_table_flags();
    sema.add_packages(packages, index..index + 1);
    let mut library_diags = Diagnostics::default();
    sema.declare_all(&mut library_diags);
    let (mut functions, consts, mut closures) = sema.settle(&mut library_diags, cache)?;
    sema.check_declarations(&consts, &mut library_diags);
    sema.check_memory(memory, &mut functions, &consts, &mut closures, &mut library_diags);
    if !library_diags.is_empty() {
        return None;
    }
    sema.globals.derive_methods = sema.derive_methods();
    sema.globals.extended_types.clear();
    sema.freeze(functions, consts, closures);
    if packages[index].library == library::Library::Bundled {
        sema.bundled_consts = sema.const_decls.len();
    }
    Some(sema)
}

/// The last round (CL11): the packages of `packages` after the libraries, on top of the library rounds' `sema`.
fn program_round<'a>(
    mut sema: Sema<'a>,
    packages: &'a [Package<'a>],
    (entry_package, entry_module): (usize, usize),
    mode: EntryMode,
    diags: &mut Diagnostics,
    cache: &mut CheckCache,
) -> Option<Program> {
    sema.library = false;
    sema.mode = mode;
    sema.start = sema.round_start();
    sema.reset_table_flags();
    let libraries = sema.globals.packages.len();
    sema.add_packages(packages, libraries..packages.len());
    sema.entry = sema.first_module_of(entry_package) + entry_module;
    sema.declare_all(diags);
    let (functions, consts, closures) = sema.settle(diags, cache)?;
    Some(sema.finish(functions, consts, closures, diags))
}

/// The check in rounds (`spec/ctlib.md`, CL11): each library of the program on top of the ones before it, its bodies
/// checked and frozen, then the other packages on top of them all, reusing those bodies. `None` when no package is a
/// library or `std` reports anything; the caller then checks the program in one round.
#[allow(clippy::too_many_arguments)]
fn run_rounds<'a>(
    packages: &'a [Package<'a>],
    entry_package: usize,
    entry_module: usize,
    mode: EntryMode,
    traces: bool,
    sources: &'a SourceMap,
    memory: MemoryCheck,
    diags: &mut Diagnostics,
    cache: &mut CheckCache,
) -> Option<Program> {
    let sema_start = std::time::Instant::now();
    let (reordered, new_index, chain) = libraries_first(packages, sources)?;
    let mut library_cache = cache.detached();
    let (sema, count) =
        library_rounds(&reordered, &chain, chain.keys.len(), traces, sources, memory, &mut library_cache)?;
    let entry = (new_index[entry_package], entry_module);
    let (keys, rest) = (&chain.keys[..count], &reordered[count..]);
    cache.begin(|| cache::declaration_fingerprint(keys, rest, true, entry, mode, traces, sources));
    let r = program_round(sema, &reordered, entry, mode, diags, cache)?;
    let bodies_time = cache.stats().check_bodies_time;
    cache.record_timings(sema_start.elapsed().saturating_sub(bodies_time), bodies_time);
    Some(r)
}

/// The program of the library `layer` of `packages` alone (`spec/ctlib.md`, CL14), on top of the ones before it in
/// the chain: every body it adds, and no `main`. Its functions have the indices and the names they have in every
/// program checked on top of the same libraries, so code compiled from it serves them all. `None` when the chain is
/// shorter than that.
pub fn library_program(
    packages: &[Package],
    layer: usize,
    traces: bool,
    sources: &SourceMap,
    memory: MemoryCheck,
    diags: &mut Diagnostics,
) -> Option<Program> {
    let (reordered, _, chain) = libraries_first(packages, sources)?;
    let mut cache = CheckCache::disabled();
    if layer >= chain.keys.len() {
        return None;
    }
    let (sema, count) = library_rounds(&reordered, &chain, layer + 1, traces, sources, memory, &mut cache)?;
    if count != layer + 1 {
        return None;
    }
    library_only(sema, layer, diags, &mut cache)
}

/// The program of the last library of `sema`, with nothing added to it.
fn library_only(mut sema: Sema, layer: usize, diags: &mut Diagnostics, cache: &mut CheckCache) -> Option<Program> {
    sema.library = false;
    sema.library_program = Some(layer);
    sema.start = sema.round_start();
    sema.reset_table_flags();
    sema.declare_all(diags);
    let (functions, consts, closures) = sema.settle(diags, cache)?;
    Some(sema.finish(functions, consts, closures, diags))
}

#[cfg(test)]
mod edition_tests {
    use super::Edition;

    #[test]
    fn editions_are_ordered_and_2027_is_the_newest() {
        assert_eq!(Edition::ALL, [Edition::E2024, Edition::E2026, Edition::E2027]);
        assert_eq!(Edition::LATEST, Edition::E2027);
        assert_eq!(Edition::default(), Edition::E2027);
        assert!(Edition::E2026 < Edition::E2027);
        assert_eq!(Edition::E2026.next(), Some(Edition::E2027));
        assert_eq!(Edition::E2027.next(), None);
    }

    #[test]
    fn an_edition_round_trips_through_its_name() {
        for edition in Edition::ALL {
            assert_eq!(Edition::parse(edition.as_str()), Some(edition));
        }
        assert_eq!(Edition::parse("2025"), None);
    }
}
