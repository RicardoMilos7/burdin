//! The database: the inputs (file texts and the package layout), the memoized queries over them, and the revision
//! counters that show what each analysis did (`spec/query.md`).
//!
//! The queries, from the inputs up:
//!
//! | query | key | value |
//! | --- | --- | --- |
//! | `parse(file)` | the file's text | the syntax tree and its syntax diagnostics (a body edit reparses the body) |
//! | `type_check(item)` | the item's text, the declarations, the registry chain | the typed function and its diagnostics |
//! | `check_memory(function)` | the typed function, the signatures it reads | the move and borrow diagnostics |
//! | `diagnostics()` | every file | all diagnostics, in the order the batch compiler gives them |
//!
//! `type_check` lives in `carrot_sema` (`CheckCache`) because it shares the checker's private state; this crate
//! owns everything around it.

use crate::follow_on::{self, declared_names};
use crate::package::{self, Workspace};
use crate::reparse;
use crate::stats::{Counters, RevisionStats};
use carrot_diag::{Diagnostic, Diagnostics, FileId, Severity, SourceMap};
use carrot_sema::library::{self, Library};
use carrot_sema::{CheckCache, Edit};
use carrot_syntax::ast;
use carrot_tir::Program;
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

/// What a run of the compiler front end is for.
#[derive(Clone, Debug)]
pub struct Options {
    /// What the entry point of this build is: the program's `main`, its `test` items (`carrot test`), or its
    /// `bench` items (`carrot bench`). A test or bench build does not require `main`.
    pub mode: carrot_sema::EntryMode,
    /// Compile for release: no error trace frames. The generated code's settings come from the profile
    /// (`spec/profiles.md`); this is the one front-end decision that is still spelled `release`.
    pub release: bool,
    /// Integer overflow panics in constant evaluation (`spec/profiles.md`).
    pub overflow_checks: bool,
    /// `debug_assert*` runs in constant evaluation (`spec/profiles.md`).
    pub debug_assertions: bool,
    /// The step budget of each compile-time evaluation; `None` is the default (`spec/const-eval.md`, CE8).
    pub const_steps: Option<u64>,
    /// Keep checked bodies between analyses. A language server or an editor wants this; a one-shot batch build
    /// (`carrot build`) turns it off, because it will never ask a second question.
    pub no_cache: bool,
    /// The most threads the front end may use (`-j`); 0 means `CARROT_JOBS`, then the machine's parallelism.
    pub jobs: usize,
    /// Check the program on top of its checked libraries (`spec/ctlib.md`, CL11) and create the methods of concrete
    /// `std` and dependency instances only when a body names them (`spec/query.md`, QL12). A database that keeps
    /// checked bodies always does.
    pub lazy_methods: bool,
    /// Give every constant its value, as code generation needs. Otherwise one of the compiler's own packages that
    /// no evaluation read keeps its expression.
    pub every_const: bool,
    /// The file that keeps the memo between processes (`spec/query.md`, QL13). The database then serves one analysis:
    /// it starts from what the file has and leaves there what the next process needs. Ignored with `no_cache`.
    pub keep_in: Option<PathBuf>,
}

impl Default for Options {
    /// A development build: trace frames, overflow checks, and debug assertions.
    fn default() -> Options {
        Options {
            mode: carrot_sema::EntryMode::default(),
            release: false,
            overflow_checks: true,
            debug_assertions: true,
            const_steps: None,
            no_cache: false,
            jobs: 0,
            lazy_methods: false,
            every_const: false,
            keep_in: None,
        }
    }
}

/// The analysis was cancelled before it finished (see [`CancelHandle`]). The database is intact; analyze again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cancelled;

impl std::fmt::Display for Cancelled {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the analysis was cancelled")
    }
}

/// A handle another thread uses to cancel the analysis in progress, typically because the inputs changed. The
/// database polls it between files, between function bodies, and between compiler stages; the analysis then
/// returns [`Cancelled`] and the flag is cleared, so the next analysis starts normally.
#[derive(Clone, Debug, Default)]
pub struct CancelHandle(Arc<AtomicBool>);

impl CancelHandle {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    /// Withdraws a cancellation that arrived after the analysis it was meant for had finished, so it does not
    /// cancel the next one. A language server calls it when the request the handle was given for is answered.
    pub fn reset(&self) {
        self.0.store(false, Ordering::Relaxed);
    }
}

/// How much the database may remember. After every analysis the least recently used results beyond the budget are
/// forgotten; the next analysis checks them again if it needs them.
#[derive(Clone, Copy, Debug)]
pub struct Budget {
    /// The most checked bodies to keep. A body is a typed function and its diagnostics.
    pub bodies: usize,
}

impl Default for Budget {
    fn default() -> Budget {
        // The standard library alone is a few thousand bodies once its generic instances are counted.
        Budget { bodies: 40_000 }
    }
}

/// The syntax of one file at one text.
pub struct Parsed {
    pub text: Arc<str>,
    pub ast: ast::File,
    pub diags: Vec<Diagnostic>,
}

pub(crate) struct FileSlot {
    /// The path diagnostics show, and the key of [`Db::set_file`].
    pub(crate) path: String,
    pub(crate) text: Arc<str>,
    /// The text the memoized check results were last moved to.
    pub(crate) analyzed: Arc<str>,
    pub(crate) parsed: Option<Rc<Parsed>>,
}

#[derive(Clone, Debug)]
struct LayoutModule {
    path: Vec<String>,
    file: FileId,
}

#[derive(Clone, Debug)]
struct LayoutPackage {
    name: String,
    dir: Option<PathBuf>,
    deps: Vec<(String, usize)>,
    root_module: Option<usize>,
    /// The official packages the package does not declare, for the help on an unresolved `use` (PKG18).
    official: Vec<String>,
    edition: carrot_sema::Edition,
    /// Whether the package is checked once and stored as a library (`spec/ctlib.md`, CL13).
    library: Library,
    /// The native libraries its manifest links on this target.
    link_libs: Vec<String>,
    /// The hash of its content, when it came from the bundle of the official packages (`spec/ctlib.md`, CL17).
    content: Option<String>,
    /// Whether the package is only there because the bundle of the official packages has it: nothing of the program
    /// uses it, and a tool does not show it.
    extra: bool,
    modules: Vec<LayoutModule>,
}

#[derive(Clone, Debug)]
struct Layout {
    packages: Vec<LayoutPackage>,
    entry_package: usize,
    entry_module: usize,
}

impl Layout {
    /// The chain of the libraries among the packages, whose files `file` gives the path and the text of.
    fn library_chain<'a>(&'a self, file: impl Fn(FileId) -> (&'a str, &'a str)) -> library::Chain {
        let described: Vec<library::Described> = (self.packages.iter().enumerate())
            .map(|(index, package)| library::Described {
                name: &package.name,
                is_root: index == self.entry_package,
                library: package.library,
                content: package.content.as_deref(),
                edition: package.edition,
                deps: &package.deps,
                root_module: package.root_module,
                modules: (package.modules.iter())
                    .map(|m| {
                        let (path, text) = file(m.file);
                        (m.path.as_slice(), path, text)
                    })
                    .collect(),
            })
            .collect();
        library::chain(&described)
    }
}

/// The query database: file texts in, diagnostics and typed programs out, with everything unchanged between two
/// analyses reused.
pub struct Db {
    options: Options,
    pub(crate) files: Vec<FileSlot>,
    by_path: HashMap<String, usize>,
    /// The source map the syntax trees' spans point into. Ids are file slots.
    sources: SourceMap,
    layout: Layout,
    pub(crate) check_cache: CheckCache,
    pub(crate) memory: crate::memory::MemoryCache,
    cancel: CancelHandle,
    budget: Budget,
    counters: Counters,
    last: RevisionStats,
    revision: u64,
    /// What an earlier process kept for this program, until the first analysis.
    kept: Option<crate::keep::Kept>,
    /// [`Db::describe`] of the program as it was opened, when it is kept.
    pub(crate) identity: String,
}

/// The result of one analysis.
pub struct Analysis {
    /// Every diagnostic of parsing, checking, and compile-time evaluation, in the order the batch compiler reports
    /// them.
    pub diagnostics: Diagnostics,
    /// The checked program. `None` when a file has syntax errors: its tree is partial, so the program is not handed
    /// out, but the other modules are still checked and their diagnostics are reported (`spec/check.md`, CK4).
    pub program: Option<Program>,
    /// The program checked against the partial trees of the files with syntax errors, when there are any (and
    /// `None` otherwise). Every item and statement the parser kept is typed in it; a statement it could not read is
    /// missing. It answers the position queries of [`Analysis`] (`type_at`, `resolve_at`, ...) beside a syntax
    /// error, and is never handed out as a program (`spec/query.md`, QL10).
    pub(crate) partial: Option<Program>,
    /// The revision this analysis is of.
    pub revision: u64,
    /// The path of every file of the program, in module order (the ids the diagnostics' spans carry).
    pub(crate) files: Vec<String>,
}

impl Db {
    /// Opens a package directory or a single `.ct` file from disk, with the embedded standard library.
    pub fn open(target: &Path, options: Options) -> Result<Db, String> {
        let workspace = package::load_selected(target, options.mode, &package::FeatureRequest::default())?;
        Db::from_workspace(&workspace, &HashMap::new(), options)
    }

    /// A program held in memory: `files` are `(path inside src, text)` pairs of one package, the entry point
    /// being `main.ct` (or the only file). The embedded standard library is attached.
    pub fn from_files(files: &[(&str, &str)], options: Options) -> Result<Db, String> {
        let workspace = package::in_memory(files.iter().copied())?;
        let texts: HashMap<PathBuf, String> =
            files.iter().map(|(path, text)| (PathBuf::from(path), (*text).to_string())).collect();
        Db::from_workspace(&workspace, &texts, options)
    }

    /// A loaded workspace. `overrides` replace the text of a file on disk (unsaved editor buffers, or the text a
    /// fixer wants checked before it writes it).
    pub fn from_workspace(
        workspace: &Workspace,
        overrides: &HashMap<PathBuf, String>,
        options: Options,
    ) -> Result<Db, String> {
        let check_cache = if options.no_cache { CheckCache::disabled() } else { CheckCache::new() };
        let mut db = Db {
            options,
            files: Vec::new(),
            by_path: HashMap::new(),
            sources: SourceMap::default(),
            layout: Layout { packages: Vec::new(), entry_package: workspace.entry_package, entry_module: 0 },
            check_cache,
            memory: crate::memory::MemoryCache::default(),
            cancel: CancelHandle::default(),
            budget: Budget::default(),
            counters: Counters::default(),
            last: RevisionStats::default(),
            revision: 0,
            kept: None,
            identity: String::new(),
        };
        let official = package::official_names();
        for package in &workspace.packages {
            let mut modules = Vec::new();
            let overridden = package.modules.iter().any(|m| overrides.contains_key(&m.file));
            for module in &package.modules {
                let text = match (overrides.get(&module.file), &module.text) {
                    (Some(text), _) => Arc::from(text.as_str()),
                    (None, Some(text)) => Arc::from(&**text),
                    (None, None) => std::fs::read_to_string(&module.file)
                        .map_err(|e| format!("cannot read {}: {e}", module.file.display()))?
                        .into(),
                };
                // An embedded `std` module comes with its syntax tree, decoded instead of parsed (`spec/ctlib.md`, CL7).
                let syntax = match (overrides.get(&module.file), &module.text) {
                    (None, Some(std::borrow::Cow::Borrowed(text))) => package::embedded_syntax(text),
                    _ => None,
                };
                let file = db.add_file(package::source_path_text(&module.file), text);
                if let Some(bytes) = syntax {
                    db.load_syntax(file, bytes);
                }
                modules.push(LayoutModule { path: module.path.clone(), file });
            }
            db.layout.packages.push(LayoutPackage {
                name: package.name.clone(),
                dir: package.dir.clone(),
                deps: package.deps.clone(),
                root_module: package.root_module,
                official: official
                    .iter()
                    .filter(|name| !package.deps.iter().any(|(dep, _)| dep == *name))
                    .cloned()
                    .collect(),
                edition: package.edition,
                library: if overridden { Library::No } else { library_kind(package) },
                link_libs: package.link_libs.clone(),
                content: None,
                extra: false,
                modules,
            });
        }
        db.layout.entry_module = workspace.entry_module;
        if db.on_libraries() {
            db.add_bundle();
            db.load_library_syntax();
        }
        if !db.options.no_cache
            && let Some(path) = db.options.keep_in.clone()
        {
            db.check_cache.set_one_run();
            db.identity = db.describe();
            db.kept = crate::keep::open(&path, &mut db);
        }
        Ok(db)
    }

    /// Whether the program is checked on top of its checked libraries (`spec/ctlib.md`, CL11).
    fn on_libraries(&self) -> bool {
        self.options.lazy_methods || !self.options.no_cache
    }

    /// The chain of the program's libraries (`spec/ctlib.md`, CL13).
    fn library_chain(&self) -> library::Chain {
        self.layout.library_chain(|file| {
            let file = &self.files[file.0 as usize];
            (&file.path, &file.text)
        })
    }

    /// Puts every official package of the bundle that comes with the compiler into the layout, the ones the program
    /// does not use included, so the program's chain is the bundle's and it reads their libraries instead of checking
    /// any (`spec/ctlib.md`, CL17). The packages it adds take their text and syntax trees from their libraries.
    ///
    /// Nothing changes when the program uses no official package, when there is no bundle, or when the chain would
    /// not be the bundle's: an official package the bundle lacks, one with other features or edited sources, or
    /// another package of the same name. The program then has the chain it would have without a bundle.
    fn add_bundle(&mut self) {
        let official = |p: &LayoutPackage| p.library == Library::Bundled && p.name != "std";
        if !self.layout.packages.iter().any(official) {
            return;
        }
        let Some(std_key) = self.library_chain().keys.first().cloned() else { return };
        let Some(bundle) = library::bundle(&std_key) else { return };
        let bundled = |name: &str| bundle.layers.iter().any(|layer| layer.name == name);
        if self.layout.packages.iter().any(|p| official(p) && !bundled(&p.name)) {
            return;
        }
        let missing: Vec<&library::BundleLayer> =
            (bundle.layers.iter()).filter(|layer| !self.layout.packages.iter().any(|p| p.name == layer.name)).collect();
        // The layout with the packages added, before any of their files: its chain must be the bundle's.
        let mut planned = self.layout.clone();
        for layer in &missing {
            let Some(edition) = carrot_sema::Edition::parse(&layer.edition) else { return };
            planned.packages.push(LayoutPackage {
                name: layer.name.clone(),
                dir: None,
                deps: Vec::new(),
                root_module: layer.root_module,
                official: Vec::new(),
                edition,
                library: Library::Bundled,
                link_libs: layer.link_libs.clone(),
                content: Some(layer.content.clone()),
                extra: true,
                modules: Vec::new(),
            });
        }
        let first = self.layout.packages.len();
        for (offset, layer) in missing.iter().enumerate() {
            let position = |name: &str| planned.packages.iter().position(|p| p.name == name);
            let deps: Option<Vec<(String, usize)>> =
                layer.deps.iter().map(|(used, name)| Some((used.clone(), position(name)?))).collect();
            let Some(deps) = deps else { return };
            planned.packages[first + offset].deps = deps;
        }
        let chain = planned.library_chain(|file| {
            let file = &self.files[file.0 as usize];
            (&file.path, &file.text)
        });
        let keys = bundle.layers.iter().map(|layer| &layer.key);
        if chain.keys.len() < bundle.layers.len() || !chain.keys.iter().zip(keys).all(|(a, b)| a == b) {
            return;
        }
        let mut libraries = Vec::with_capacity(missing.len());
        for layer in &missing {
            let Some(library) = library::open(&layer.name, &layer.key).and_then(|mut file| file.package()) else {
                return;
            };
            libraries.push(library);
        }
        for (offset, library) in libraries.into_iter().enumerate() {
            let mut modules = Vec::with_capacity(library.module_count());
            for module in library.modules() {
                let path = package::source_path_text(&carrot_diag::resolve_portable(module.file()));
                let file = self.add_file(path, Arc::from(module.source()));
                if let Some(syntax) = module.syntax() {
                    self.load_syntax(file, syntax);
                }
                modules.push(LayoutModule { path: module.path(), file });
            }
            planned.packages[first + offset].modules = modules;
        }
        self.layout = planned;
    }

    /// Gives the files of every stored library their syntax trees, so nothing of it is parsed (`spec/ctlib.md`, CL7).
    /// A library's key covers the text of its files, so the trees are the ones the parser would make.
    fn load_library_syntax(&mut self) {
        let chain = self.library_chain();
        for (&index, key) in chain.order.iter().zip(&chain.keys) {
            let package = &self.layout.packages[index];
            let files: Vec<FileId> = package.modules.iter().map(|m| m.file).collect();
            if files.iter().all(|file| self.files[file.0 as usize].parsed.is_some()) {
                continue;
            }
            // The chain was built in this order, so nothing after a missing library is there.
            let Some(library) = library::open(&package.name, key).and_then(|mut file| file.package()) else { break };
            if library.module_count() != files.len() {
                continue;
            }
            for (file, module) in files.into_iter().zip(library.modules()) {
                if let Some(syntax) = module.syntax() {
                    self.load_syntax(file, syntax);
                }
            }
        }
    }

    /// The files of the packages that are checked with the program, whose trees and bodies no library keeps.
    pub(crate) fn program_files(&self) -> Vec<usize> {
        let entry = self.layout.entry_package;
        let packages = self.layout.packages.iter().enumerate();
        let program = packages.filter(|(index, package)| *index == entry || package.library == Library::No);
        program.flat_map(|(_, package)| package.modules.iter().map(|m| m.file.0 as usize)).collect()
    }

    /// The slot of the file at `path`.
    pub(crate) fn slot_of(&self, path: &str) -> Option<usize> {
        self.by_path.get(path).copied()
    }

    /// What the kept bodies depend on beside the texts of the program's own files: the options, the packages and the
    /// ids of their files, and the libraries, whose keys cover their texts.
    fn describe(&self) -> String {
        let options = Options { jobs: 0, keep_in: None, ..self.options.clone() };
        let described = format!("{options:?}\n{:?}\n{:?}\n{:?}", self.layout, self.paths(), self.library_chain().keys);
        carrot_sha256::hex(described.as_bytes())
    }

    /// Gives file `file` the syntax tree encoded in `bytes`, as if its text had been parsed.
    pub(crate) fn load_syntax(&mut self, file: FileId, bytes: &'static [u8]) {
        let slot = &mut self.files[file.0 as usize];
        let ast = carrot_ctlib::ast_codec::pending_file(bytes, file);
        slot.parsed = Some(Rc::new(Parsed { text: slot.text.clone(), ast, diags: Vec::new() }));
        self.counters.decoded += 1;
    }

    fn add_file(&mut self, path: String, text: Arc<str>) -> FileId {
        let id = self.sources.add_shared(path.clone(), text.clone());
        debug_assert_eq!(id.0 as usize, self.files.len());
        self.by_path.insert(path.clone(), self.files.len());
        self.files.push(FileSlot { path, analyzed: text.clone(), text, parsed: None });
        id
    }

    /// Sets the text of a file of the program. Returns whether it changed. The path is the one diagnostics show.
    /// Panics when the program has no such file: the set of files is the package layout, which does not change.
    pub fn set_file(&mut self, path: &str, text: &str) -> bool {
        let Some(&slot) = self.by_path.get(path) else { panic!("`{path}` is not a file of this program") };
        let file = &mut self.files[slot];
        if &*file.text == text {
            return false;
        }
        file.text = Arc::from(text);
        self.sources.set_text(FileId(slot as u32), file.text.clone());
        // An edited package is checked with the program (`spec/ctlib.md`, CL13).
        for package in &mut self.layout.packages {
            if package.modules.iter().any(|m| m.file.0 as usize == slot) {
                package.library = Library::No;
            }
        }
        true
    }

    /// The current text of a file of the program.
    pub fn file_text(&self, path: &str) -> Option<&str> {
        self.by_path.get(path).map(|&slot| &*self.files[slot].text)
    }

    /// The current text of a file of the program as a shared handle, without copying.
    pub fn file_text_rc(&self, path: &str) -> Option<Arc<str>> {
        self.by_path.get(path).map(|&slot| self.files[slot].text.clone())
    }

    /// The path of every file of the program, in module order.
    pub fn file_paths(&self) -> Vec<&str> {
        self.files.iter().map(|f| f.path.as_str()).collect()
    }

    /// The id of a file of the program.
    pub fn file_id(&self, path: &str) -> Option<FileId> {
        self.by_path.get(path).map(|&slot| FileId(slot as u32))
    }

    /// The source map of the current texts: what diagnostics render against.
    pub fn sources(&self) -> &SourceMap {
        &self.sources
    }

    pub fn options(&self) -> &Options {
        &self.options
    }

    /// Every file of the program with its package and module path (`navigate::ModuleInfo`).
    pub fn modules(&self) -> Vec<crate::navigate::ModuleInfo> {
        let mut out = Vec::new();
        // The official packages the program only has because of the bundle are not the program's (CL17).
        for (index, package) in self.layout.packages.iter().enumerate().filter(|(_, p)| !p.extra) {
            for module in &package.modules {
                out.push(crate::navigate::ModuleInfo {
                    path: self.files[module.file.0 as usize].path.clone(),
                    package: index,
                    module: module.path.clone(),
                });
            }
        }
        out
    }

    /// The edition of the package that holds the file at `path` (`spec/fix.md`, FX11): how a tool writes code into
    /// it, such as the parameters and the call of an extracted function (`spec/reference-parameters.md`, BP12). A
    /// path no package holds is at the default edition.
    pub fn edition_of(&self, path: &str) -> carrot_sema::Edition {
        self.layout
            .packages
            .iter()
            .find(|p| p.modules.iter().any(|m| self.files[m.file.0 as usize].path == path))
            .map(|p| p.edition)
            .unwrap_or_default()
    }

    /// The packages of the program, in the order [`crate::navigate::ModuleInfo::package`] indexes them.
    pub fn packages(&self) -> Vec<crate::navigate::PackageInfo> {
        self.layout
            .packages
            .iter()
            .enumerate()
            // The packages the bundle added come last, so the others keep their indices (CL17).
            .filter(|(_, package)| !package.extra)
            .map(|(index, package)| crate::navigate::PackageInfo {
                name: package.name.clone(),
                dir: package.dir.clone(),
                deps: package.deps.clone(),
                root_file: package
                    .root_module
                    .and_then(|m| package.modules.get(m))
                    .map(|m| self.files[m.file.0 as usize].path.clone()),
                is_entry: index == self.layout.entry_package,
                embedded: package
                    .modules
                    .first()
                    .is_some_and(|m| self.files[m.file.0 as usize].path.starts_with("<std>")),
            })
            .collect()
    }

    /// A handle for cancelling the analysis in progress from another thread.
    pub fn cancel_handle(&self) -> CancelHandle {
        self.cancel.clone()
    }

    pub fn set_budget(&mut self, budget: Budget) {
        self.budget = budget;
    }

    /// What the last analysis did, query by query.
    pub fn stats(&self) -> &RevisionStats {
        &self.last
    }

    /// What every analysis so far did, summed.
    pub fn counters(&self) -> &Counters {
        &self.counters
    }

    /// How many checked bodies the database remembers.
    pub fn remembered_bodies(&self) -> usize {
        self.check_cache.len()
    }

    /// Forgets every memoized result. The inputs stay.
    pub fn forget(&mut self) {
        self.check_cache.clear();
        self.memory.clear();
        for file in &mut self.files {
            file.parsed = None;
        }
    }

    /// What a build needs to make the program of the libraries the checked program uses, after [`Db::into_parts`].
    pub fn libraries(&self) -> Libraries {
        Libraries { layout: self.layout.clone(), options: self.options.clone() }
    }

    /// The libraries of the program and what making their code needs, without checking the program. `None` when the
    /// parser reports anything: a full analysis then says what.
    #[allow(clippy::type_complexity)]
    pub fn into_libraries(mut self) -> Option<(Libraries, SourceMap, Vec<(FileId, ast::File)>)> {
        let parsed = self.parse_all().ok()?;
        if parsed.iter().any(|p| !p.diags.is_empty()) {
            return None;
        }
        drop(parsed);
        let libraries = self.libraries();
        let (sources, parsed) = self.into_parts();
        Some((libraries, sources, parsed))
    }

    /// Takes the source map and the parsed files out of the database, consuming it. A batch tool that has its
    /// answer (the command line driver) keeps the trees for its later stages; the memo is dropped with the rest.
    pub fn into_parts(mut self) -> (SourceMap, Vec<(FileId, ast::File)>) {
        let trees = self
            .files
            .iter_mut()
            .enumerate()
            .map(|(slot, file)| {
                let parsed = file.parsed.take().expect("every file is parsed before into_parts");
                // The database is the only owner at this point, so the tree moves rather than copying.
                let ast = match Rc::try_unwrap(parsed) {
                    Ok(parsed) => parsed.ast,
                    Err(parsed) => parsed.ast.clone(),
                };
                (FileId(slot as u32), ast)
            })
            .collect();
        (self.sources, trees)
    }

    fn poll(&self) -> Result<(), Cancelled> {
        if self.cancel.is_cancelled() { Err(Cancelled) } else { Ok(()) }
    }

    /// The syntax of `slot`, from the memo when its text is the one that was parsed. A change inside one function
    /// body reparses only that body (`reparse`); any other change reparses the file.
    fn parse(&mut self, slot: usize) -> Rc<Parsed> {
        let file = &self.files[slot];
        if let Some(parsed) = &file.parsed
            && (Arc::ptr_eq(&parsed.text, &file.text) || parsed.text == file.text)
        {
            self.last.files_reused += 1;
            return parsed.clone();
        }
        let id = FileId(slot as u32);
        let text = file.text.clone();
        let path = file.path.clone();
        // Taken, not copied: when nothing else holds the old tree, the body reparse changes it in place. Either way
        // the slot gets a new tree below.
        let old = self.files[slot].parsed.take();
        if let Some(old) = old
            && let Some(ast) = reparse::reparse_body(id, old, &text)
        {
            self.counters.body_reparses += 1;
            self.last.bodies_reparsed.push(path);
            let parsed = Rc::new(Parsed { text, ast, diags: Vec::new() });
            self.files[slot].parsed = Some(parsed.clone());
            return parsed;
        }
        let mut diags = Diagnostics::default();
        let ast = carrot_syntax::parse(id, &text, &mut diags);
        self.counters.parses += 1;
        self.last.files_parsed.push(path);
        let parsed = Rc::new(Parsed { text, ast, diags: diags.into_vec() });
        self.files[slot].parsed = Some(parsed.clone());
        parsed
    }

    /// Parses every file whose memo is out of date, in parallel when there is more than one and more than one
    /// worker (`Options::jobs`, then `CARROT_JOBS`, then the machine's parallelism; 1 keeps it sequential). The
    /// workers take the next unparsed file from a shared counter, so one long file does not hold up a fixed share
    /// of the others. The diagnostics come back in file order, so a parallel run is identical to a sequential one.
    fn parse_all(&mut self) -> Result<Vec<Rc<Parsed>>, Cancelled> {
        // Files never parsed (a cold start) are independent and parsed together; a file that changed since it was
        // parsed is one editor edit, handled one at a time by `parse`, which tries the body-only reparse first.
        let stale: Vec<usize> = (0..self.files.len()).filter(|&slot| self.files[slot].parsed.is_none()).collect();
        let total_bytes: usize = stale.iter().map(|&slot| self.files[slot].text.len()).sum();
        // Spawning parser threads only pays off when there is enough source to amortize thread creation and per-thread
        // allocator arenas (issue #1120).
        const PARALLEL_PARSE_MIN_BYTES: usize = 256 * 1024;
        let jobs = if total_bytes >= PARALLEL_PARSE_MIN_BYTES { job_count(stale.len(), self.options.jobs) } else { 1 };
        if jobs > 1 {
            let texts: Vec<(FileId, &str)> =
                stale.iter().map(|&slot| (FileId(slot as u32), &*self.files[slot].text)).collect();
            let next = std::sync::atomic::AtomicUsize::new(0);
            let slots: Vec<std::sync::Mutex<Option<(ast::File, Diagnostics)>>> =
                texts.iter().map(|_| std::sync::Mutex::new(None)).collect();
            std::thread::scope(|scope| {
                for _ in 0..jobs {
                    scope.spawn(|| {
                        loop {
                            let index = next.fetch_add(1, Ordering::Relaxed);
                            let Some(&(id, text)) = texts.get(index) else { break };
                            let mut diags = Diagnostics::default();
                            let ast = carrot_syntax::parse(id, text, &mut diags);
                            *slots[index].lock().expect("a parser thread panicked") = Some((ast, diags));
                        }
                    });
                }
            });
            let results = slots
                .into_iter()
                .map(|slot| slot.into_inner().expect("a parser thread panicked").expect("every file is parsed"));
            for (&slot, (ast, diags)) in stale.iter().zip(results) {
                let file = &self.files[slot];
                let parsed = Rc::new(Parsed { text: file.text.clone(), ast, diags: diags.into_vec() });
                self.counters.parses += 1;
                self.last.files_parsed.push(file.path.clone());
                self.files[slot].parsed = Some(parsed);
            }
        }
        let mut out = Vec::with_capacity(self.files.len());
        for slot in 0..self.files.len() {
            self.poll()?;
            out.push(self.parse(slot));
        }
        Ok(out)
    }

    /// The syntax tree of a file, parsed if its text changed since it was last parsed.
    pub fn syntax(&mut self, path: &str) -> Option<Rc<Parsed>> {
        let slot = *self.by_path.get(path)?;
        Some(self.parse(slot))
    }

    /// The edits that turn the texts the check results were last moved to into the current texts, one per file.
    fn pending_edits(&mut self) -> Vec<Edit> {
        let mut edits = Vec::new();
        for (slot, file) in self.files.iter_mut().enumerate() {
            if Arc::ptr_eq(&file.analyzed, &file.text) || *file.analyzed == *file.text {
                continue;
            }
            edits.push(diff_edit(FileId(slot as u32), &file.analyzed, &file.text));
            file.analyzed = file.text.clone();
        }
        edits
    }

    /// Analyzes the program as it is now: parses what changed, checks what the changes can affect, and returns every
    /// diagnostic plus the typed program. Everything an earlier analysis computed that the changes cannot affect is
    /// reused; the answer is always what a from-scratch run gives.
    pub fn analyze(&mut self) -> Result<Analysis, Cancelled> {
        self.revision += 1;
        self.counters.analyses += 1;
        self.last = RevisionStats::default();
        let result = self.analyze_inner();
        if result.is_err() {
            // The canceller has made its point; the next analysis is a new request.
            self.cancel.0.store(false, Ordering::Relaxed);
        }
        result
    }

    fn analyze_inner(&mut self) -> Result<Analysis, Cancelled> {
        self.poll()?;
        // Move what the cache remembers to the new texts first, so it is consistent whatever happens next.
        let edits = self.pending_edits();
        self.check_cache.apply_edits(&edits, &self.sources);
        self.memory.apply_edits(&edits);
        let mut news = !edits.is_empty();
        let mut kept = self.kept.take();
        match &mut kept {
            Some(kept) => news |= !kept.read_bodies(&mut self.check_cache, &mut self.memory, &edits, &self.sources),
            None => news = true,
        }

        let parse_start = std::time::Instant::now();
        let parsed = self.parse_all()?;
        self.last.timings.parse = parse_start.elapsed();
        let mut diags = Diagnostics::default();
        for p in &parsed {
            let mut file_diags = Diagnostics::default();
            for d in &p.diags {
                file_diags.push(d.clone());
            }
            diags.absorb(file_diags);
        }
        // A file with syntax errors is not type checked, but the other modules are, against the declarations its
        // tree kept (`spec/check.md`, CK4). Everything checked from here on comes after the syntax errors, and the
        // follow-on errors among it are dropped once the checks have run.
        let syntax_errors = diags.has_errors();
        let checked_from = diags.len();
        let broken: Vec<FileId> = parsed
            .iter()
            .enumerate()
            .filter(|(_, p)| p.diags.iter().any(|d| d.severity == Severity::Error))
            .map(|(slot, _)| FileId(slot as u32))
            .collect();

        // The checks of a file with syntax errors are not reported, and neither are the follow-on errors of the
        // names such a file declares (`follow_on`, CK4). The syntax errors themselves are kept.
        let names: BTreeSet<String> = broken
            .iter()
            .flat_map(|&file| {
                let tree = &parsed[file.0 as usize];
                declared_names(&tree.text, file, &tree.ast.unparsed)
            })
            .collect();

        // A program with syntax errors is checked without the cache. Its answers belong to a partial tree, so they
        // must not replace the answers of the last checked program, which the next edit can still reuse.
        let cache_wanted = !self.options.no_cache;
        self.check_cache.set_enabled(cache_wanted && !syntax_errors);

        // A package the parser reports anything about is not a library: the report belongs to this program.
        for package in &mut self.layout.packages {
            if package.modules.iter().any(|m| !parsed[m.file.0 as usize].diags.is_empty()) {
                package.library = Library::No;
            }
        }
        let packages = sema_packages(&self.layout, |file| &parsed[file.0 as usize].ast);
        self.check_cache.set_cancel(Some(self.cancel.0.clone()));
        // A debug build records error trace frames; `--release` records none (`spec/errors.md`, ERR7).
        let on_libraries = self.on_libraries();
        let checked = carrot_sema::check_cached_with(
            &packages,
            self.layout.entry_package,
            self.layout.entry_module,
            self.options.mode,
            !self.options.release,
            &self.sources,
            &mut diags,
            &mut self.check_cache,
            on_libraries.then_some(carrot_check::check_bodies),
        );
        self.check_cache.set_enabled(cache_wanted);
        let Some(mut program) = checked else { return Err(Cancelled) };
        let stats = self.check_cache.stats();
        self.counters.bodies_checked += stats.checked.len();
        self.counters.bodies_reused += stats.reused;
        self.last.bodies_checked = stats.distinct_checked();
        self.last.body_checks = stats.checked.len();
        self.last.bodies_reused = stats.reused;
        self.last.passes = stats.passes;
        self.last.timings.resolve = stats.resolve_time;
        self.last.timings.check_bodies = stats.check_bodies_time;
        self.poll()?;

        // The memory checks run even when type checking failed, to report every error in the program.
        let memory_start = std::time::Instant::now();
        let mut memory = Diagnostics::default();
        self.memory.check(&mut program, self.check_cache.body_keys(), &mut memory, &mut self.last);
        self.last.timings.memory_checks = memory_start.elapsed();
        self.counters.memory_checked += self.last.memory_checked.len();
        self.counters.memory_reused += self.last.memory_reused;
        diags.absorb(memory);
        // What the next process reuses is written before evaluation rewrites the program. A partial program left the
        // memo alone, and the file too.
        if let Some(path) = &self.options.keep_in
            && cache_wanted
            && !syntax_errors
            && (news || self.check_cache.has_news() || !self.last.memory_checked.is_empty())
        {
            crate::keep::save(path, self, &program, kept.as_ref());
        }
        self.poll()?;
        let mut diags = follow_on::retain_checked(diags, checked_from, &broken, &names, &self.sources);

        // Compile-time evaluation runs only on a program every check accepted (`spec/const-eval.md`, CE1). With
        // syntax errors there is no such program: it is never evaluated, and it is not returned (its tree is
        // partial).
        let target = carrot_tir::target::current();
        if !diags.has_errors() {
            let const_start = std::time::Instant::now();
            let options = const_options(&self.options);
            if target.is_wasm() {
                self.gate_native_abi_assertions(&mut program, &parsed);
            }
            carrot_interp::evaluate(&mut program, options, &mut diags);
            self.last.timings.const_eval = const_start.elapsed();
        }
        if target.is_wasm() && !diags.has_errors() {
            use carrot_check::wasm::Module;
            let mut modules = vec![Module::Dependency; parsed.len()];
            for (id, package) in self.layout.packages.iter().enumerate() {
                for module in &package.modules {
                    modules[module.file.0 as usize] = if id == self.layout.entry_package {
                        for item in &parsed[module.file.0 as usize].ast.items {
                            let span = match item {
                                ast::Item::Extern(block) => block.abi_span,
                                ast::Item::ExternFn(func)
                                    if func.abi == "js" && target.triple() == "wasm32-unknown-unknown" => continue,
                                ast::Item::ExternFn(func) => func.abi_span,
                                _ => continue,
                            };
                            diags.error(
                                carrot_diag::Code::WASM_NATIVE_FFI,
                                span,
                                format!("native C ABI declarations are not supported on target `{}`", target.triple()),
                            );
                        }
                        Module::Entry
                    } else if package.name == "std" && package.dir.is_none() {
                        match module.path.last().map(String::as_str) {
                            Some("task" | "thread" | "channel" | "parallel" | "concurrency") => Module::Concurrency,
                            Some("net") => Module::Network,
                            Some("dylib" | "pty") => Module::NativeService,
                            Some("reactor") => Module::Reactor,
                            _ => Module::Std,
                        }
                    } else if package.name == "mmap" && package.library == Library::Bundled {
                        Module::NativeService
                    } else {
                        Module::Dependency
                    };
                }
            }
            carrot_check::wasm::check(&program, &modules, &self.sources, target.triple(), &mut diags);
        }
        drop(packages);
        self.check_cache.evict(self.budget.bodies);
        let (program, partial) = if syntax_errors { (None, Some(program)) } else { (Some(program), None) };
        Ok(Analysis { diagnostics: diags, program, partial, revision: self.revision, files: self.paths() })
    }

    /// These three bundled binding packages describe their native OS ABIs. The generated private unit assertions
    /// must keep checking those layouts on native targets, but a WASM build can read their declarations through
    /// an unused branch or transitive dependency (for example `mmap -> sys`). Their layout cannot be checked
    /// against a different, 32-bit ABI: let the WASM capability pass report reachable native use at its source.
    fn gate_native_abi_assertions(&self, program: &mut Program, parsed: &[Rc<Parsed>]) {
        let assertions: BTreeSet<(FileId, u32, u32)> = self
            .layout
            .packages
            .iter()
            .filter(|p| p.library == Library::Bundled && matches!(p.name.as_str(), "linux" | "macos" | "windows"))
            .flat_map(|p| &p.modules)
            .filter(|m| self.sources.get(m.file).text.starts_with("// Generated by `carrot bindgen` from `"))
            .flat_map(|m| &parsed[m.file.0 as usize].ast.items)
            .filter_map(|item| match item {
                ast::Item::Const(c) if native_layout_assertion(c) => {
                    let span = c.name.span;
                    Some((span.file, span.lo, span.hi))
                }
                _ => None,
            })
            .collect();
        if assertions.is_empty() {
            return;
        }
        for constant in &mut program.consts {
            if constant.kind == carrot_tir::ConstKind::Const
                && constant.value.ty == carrot_tir::Ty::Unit
                && assertions.contains(&(constant.span.file, constant.span.lo, constant.span.hi))
            {
                constant.value.kind = carrot_tir::ExprKind::Unit;
                constant.locals.clear();
            }
        }
    }

    /// The path of every file, in module order.
    fn paths(&self) -> Vec<String> {
        self.files.iter().map(|f| f.path.clone()).collect()
    }
}

/// Only the exact private, generated layout guards are inapplicable on the WASM ABI. Keep any unrelated
/// constants (including assertions in handwritten modules) subject to the ordinary rules.
fn native_layout_assertion(c: &ast::ConstDecl) -> bool {
    use ast::ExprKind as K;
    let (method, message) = if c.name.name.ends_with("_SIZE_CHECK") {
        ("size", " must have size ")
    } else if c.name.name.ends_with("_ALIGN_CHECK") {
        ("align", " must have alignment ")
    } else {
        return false;
    };
    if c.is_priv
        && c.kind == ast::ConstKind::Const
        && let K::If { cond, then_block, else_expr: Some(other) } = &c.value.kind
        && then_block.stmts.is_empty()
        && let K::Binary(ast::BinOp::Eq, checked, expected) = &cond.kind
        && matches!(expected.kind, K::Int(_))
        && let K::Call(callee, args) = &checked.kind
        && args.is_empty()
        && let K::Field(base, name) = &callee.kind
        && name.name == method
        && matches!(base.kind, K::Name { .. })
        && let K::Block(block) = &other.kind
        && let [ast::Stmt::Expr(fail)] = block.stmts.as_slice()
        && let K::Call(callee, args) = &fail.kind
        && let K::Name { name, args: types } = &callee.kind
        && name.name == "panic"
        && types.is_empty()
        && let [arg] = args.as_slice()
        && let K::Str(text) = &arg.expr.kind
    {
        text.contains(message) && text.ends_with(", as in the C header")
    } else {
        false
    }
}

fn const_options(options: &Options) -> carrot_interp::Options {
    carrot_interp::Options {
        overflow_checks: options.overflow_checks,
        debug_assertions: options.debug_assertions,
        steps: options.const_steps.unwrap_or(carrot_interp::DEFAULT_STEPS),
        every_const: options.every_const,
    }
}

/// The libraries of a checked program (`spec/ctlib.md`, CL13), apart from the program that uses them.
pub struct Libraries {
    layout: Layout,
    options: Options,
}

/// One library of a checked program, as its compiled code depends on it (`spec/ctlib.md`, CL14, CL16).
#[derive(Clone, Debug)]
pub struct Layer {
    pub package: String,
    /// The key of its `.ctlib` file, which covers it and every library before it.
    pub key: String,
    /// The hash of its own content, and of what another package can see of it.
    pub content: String,
    pub interface: String,
    /// The libraries before it that it depends on, directly or through others, by their place in the chain. `std`
    /// is always one. Its archive takes from theirs only, so it is the same whatever else the chain holds.
    pub deps: Vec<usize>,
    /// Whether the program has the library only because the bundle of the official packages does (`spec/ctlib.md`,
    /// CL17): nothing the program uses depends on it, so its archive is not linked.
    pub extra: bool,
}

impl Libraries {
    /// Whether the first `layers` libraries are every package the program's own uses.
    pub fn covers_dependencies(&self, layers: usize) -> bool {
        layers + 1 == self.layout.packages.len()
    }

    /// The libraries of the program, in the order of their chain.
    pub fn layers(&self, sources: &SourceMap) -> Vec<Layer> {
        let chain = self.layout.library_chain(|file| {
            let file = sources.get(file);
            (&file.path, &file.text)
        });
        let place = |package: usize| chain.order.iter().position(|&i| i == package);
        let mut closures: Vec<Vec<usize>> = Vec::with_capacity(chain.order.len());
        for (layer, &index) in chain.order.iter().enumerate() {
            let mut deps: BTreeSet<usize> = BTreeSet::new();
            if layer > 0 {
                deps.insert(0);
            }
            for (_, dep) in &self.layout.packages[index].deps {
                if let Some(at) = place(*dep).filter(|&at| at < layer) {
                    deps.insert(at);
                    deps.extend(closures[at].iter().copied());
                }
            }
            closures.push(deps.into_iter().collect());
        }
        (chain.order.iter().zip(chain.keys).zip(chain.contents).zip(closures))
            .map(|(((&index, key), content), deps)| {
                let package = &self.layout.packages[index];
                // `std` is part of the compiler, so nothing distinguishes its interface from its content.
                let interface = match package.name.as_str() {
                    "std" => content.clone(),
                    name => library::Inputs::of(name, &key).map(|inputs| inputs.interface).unwrap_or_else(|| {
                        let modules = (package.modules.iter())
                            .map(|m| {
                                carrot_ctlib::index_module(
                                    m.path.clone(),
                                    String::new(),
                                    sources.get(m.file).text.to_string(),
                                )
                            })
                            .collect::<Vec<_>>();
                        carrot_sha256::to_hex(&carrot_ctlib::package_hashes(&modules).0)
                    }),
                };
                Layer { package: package.name.clone(), key, content, interface, deps, extra: package.extra }
            })
            .collect()
    }

    /// The packages among `functions` (indices of `program`'s) whose body is not part of the package's interface:
    /// what holds a copy of one depends on the package's whole content (CL16). `std` and the program's own package
    /// are left out.
    pub fn private_bodies(
        &self,
        program: &Program,
        functions: impl Iterator<Item = usize>,
        parsed: &[(FileId, ast::File)],
    ) -> BTreeSet<String> {
        let mut packages = BTreeSet::new();
        let mut private: HashMap<FileId, BTreeSet<(u32, u32)>> = HashMap::new();
        for index in functions {
            let function = &program.functions[index];
            let file = function.span.file;
            let Some((_, package)) = (self.layout.packages.iter().enumerate())
                .filter(|(i, p)| *i != self.layout.entry_package && p.name != "std")
                .find(|(_, p)| p.modules.iter().any(|m| m.file == file))
            else {
                continue;
            };
            if packages.contains(&package.name) {
                continue;
            }
            let spans =
                private.entry(file).or_insert_with(|| carrot_ctlib::private_body_spans(&parsed[file.0 as usize].1));
            // A function the compiler made from a declaration has the declaration's place, which no body encloses.
            let close = function.body.close;
            if spans.iter().any(|&(lo, hi)| lo <= close.lo && close.hi <= hi) {
                packages.insert(package.name.clone());
            }
        }
        packages
    }

    /// The program of the library `layer` alone, its place in the chain, ready for code generation (`spec/ctlib.md`,
    /// CL14). `parsed` and `sources` are what [`Db::into_parts`] returned. On failure, the errors the library reports
    /// without a program.
    pub fn program(
        &self,
        layer: usize,
        parsed: &[(FileId, ast::File)],
        sources: &SourceMap,
    ) -> Result<Program, String> {
        let packages = sema_packages(&self.layout, |file| &parsed[file.0 as usize].1);
        let mut diags = Diagnostics::default();
        let Some(mut program) = carrot_sema::library_program(
            &packages,
            layer,
            !self.options.release,
            sources,
            carrot_check::check_bodies,
            &mut diags,
        ) else {
            return Err("the package does not check as a library".to_string());
        };
        carrot_check::check(&mut program, &mut diags);
        if !diags.has_errors() {
            let options = carrot_interp::Options { every_const: true, ..const_options(&self.options) };
            carrot_interp::evaluate(&mut program, options, &mut diags);
        }
        // A warning belongs to the program that reaches the body, which only reports it if it checks the body itself.
        if diags.is_empty() { Ok(program) } else { Err(diags.render(sources)) }
    }
}

/// What `package` is to the builds that use it: the embedded `std` (no directory, and every module served from the
/// embedded library) and the packages in the directory of the official ones (`spec/packages.md`, PKG16) come with the
/// compiler, and any other package on disk is a dependency. The entry package is checked as itself whatever it is.
fn library_kind(package: &package::PackageFiles) -> Library {
    let embedded = package.name == "std"
        && !package.modules.is_empty()
        && package.modules.iter().all(|m| matches!(m.text, Some(std::borrow::Cow::Borrowed(_))));
    let official = |dir: &PathBuf| {
        package::official_root()
            .and_then(|root| root.canonicalize().ok())
            .is_some_and(|root| dir.canonicalize().is_ok_and(|dir| dir.starts_with(&root)))
    };
    match &package.dir {
        None if embedded => Library::Bundled,
        None => Library::No,
        Some(dir) if official(dir) => Library::Bundled,
        Some(_) => Library::Dependency,
    }
}

/// The packages the checker reads: the layout over the parsed trees.
fn sema_packages<'a>(layout: &Layout, ast: impl Fn(FileId) -> &'a ast::File + Copy) -> Vec<carrot_sema::Package<'a>> {
    layout
        .packages
        .iter()
        .enumerate()
        .map(|(id, package)| carrot_sema::Package {
            name: package.name.clone(),
            is_root: id == layout.entry_package,
            edition: package.edition,
            deps: package.deps.clone(),
            root_module: package.root_module,
            official: package.official.clone(),
            library: package.library,
            content: package.content.clone(),
            link_libs: package.link_libs.clone(),
            modules: package
                .modules
                .iter()
                .map(|module| carrot_sema::Module {
                    file: module.file,
                    path: module.path.clone(),
                    ast: ast(module.file),
                })
                .collect(),
        })
        .collect()
}

/// How many workers to parse `files` files with: at most one per file, never zero. `jobs` (from `-j`) wins, then
/// `CARROT_JOBS` overrides the machine's parallelism, and 1 keeps the run sequential (useful for comparing output
/// and for measuring).
fn job_count(files: usize, jobs: usize) -> usize {
    let available = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    let requested = if jobs > 0 { jobs } else { env_jobs().unwrap_or(0) };
    workers(files, available, requested)
}

/// `CARROT_JOBS`, when it is a number.
pub fn env_jobs() -> Option<usize> {
    std::env::var("CARROT_JOBS").ok().and_then(|v| v.trim().parse::<usize>().ok())
}

/// The worker count for a run, from the file count, the machine, and the request (0 is "whatever the machine
/// has", capped at 4 by default so parser threads do not create excess allocator arenas; issue #1120).
fn workers(files: usize, available: usize, requested: usize) -> usize {
    if files <= 1 {
        return 1;
    }
    let workers = if requested == 0 { available.min(4) } else { requested };
    workers.max(1).min(files)
}

/// The smallest single replacement that turns `old` into `new`: what is left after the common prefix and suffix.
pub(crate) fn diff_edit(file: FileId, old: &str, new: &str) -> Edit {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let mut prefix = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    // Do not split a multi-byte character: keep the prefix on a boundary of both texts.
    while prefix > 0 && !(old.is_char_boundary(prefix) && new.is_char_boundary(prefix)) {
        prefix -= 1;
    }
    let max_suffix = a.len().min(b.len()) - prefix;
    let mut suffix = a.iter().rev().zip(b.iter().rev()).take(max_suffix).take_while(|(x, y)| x == y).count();
    while suffix > 0 && !(old.is_char_boundary(a.len() - suffix) && new.is_char_boundary(b.len() - suffix)) {
        suffix -= 1;
    }
    let (lo, hi) = (prefix, a.len() - suffix);
    let new_hi = b.len() - suffix;
    let newlines = |text: &str| text.bytes().filter(|&c| c == b'\n').count();
    let end_line = new[..new_hi].bytes().filter(|&c| c == b'\n').count();
    Edit {
        file,
        lo: lo as u32,
        hi: hi as u32,
        new_len: (new_hi - prefix) as u32,
        lines_changed: newlines(&old[lo..hi]) != newlines(&new[prefix..new_hi]),
        end_line: end_line as u32,
    }
}

#[cfg(test)]
mod tests {
    use super::workers;

    #[test]
    fn the_worker_count_respects_the_request_and_the_file_count() {
        assert_eq!(workers(0, 8, 0), 1);
        assert_eq!(workers(1, 8, 0), 1);
        assert_eq!(workers(4, 8, 0), 4);
        assert_eq!(workers(64, 8, 0), 4, "default parser threads are capped at 4");
        assert_eq!(workers(64, 8, 1), 1, "CARROT_JOBS=1 is sequential");
        assert_eq!(workers(64, 8, 3), 3);
        assert_eq!(workers(2, 8, 99), 2, "never more workers than files");
    }
}
