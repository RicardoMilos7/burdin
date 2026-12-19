//! The archives of the libraries' compiled code (`spec/ctlib.md`, CL14, CL16): one per library of a program, found in
//! the cache, or made once by compiling every function of the library.

use crate::{TempDir, archive, build, format_ms, platform};
use carrot_codegen::LibraryCode;
use carrot_diag::{FileId, SourceMap};
use carrot_query::{Layer, library};
use carrot_sha256::Sha256;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;

/// The checked libraries of one front-end run.
pub(crate) struct Libraries<'a> {
    pub(crate) checked: &'a carrot_query::Libraries,
    pub(crate) parsed: &'a [(FileId, carrot_syntax::ast::File)],
}

/// The archives a program links, and the functions they define for it.
pub(crate) struct Archives {
    /// In link order: each library before the ones it uses.
    pub(crate) paths: Vec<PathBuf>,
    pub(crate) functions: HashSet<String>,
    /// The libraries they are of, in the order of the chain.
    pub(crate) layers: Vec<Layer>,
    /// Whether a library other than the first can start the scheduler of `std.task`.
    pub(crate) runs_tasks: bool,
    /// The files the libraries embed.
    pub(crate) embedded: Vec<String>,
    /// Per archive, the functions it defines followed by those of earlier ones it uses, and what each of the first
    /// uses ([`Manifest::uses`]).
    pub(crate) uses: Vec<(Vec<String>, Vec<Vec<usize>>)>,
    /// The functions they define under a plain C name.
    pub(crate) exported: HashSet<String>,
}

impl Archives {
    /// The linker version script of a program whose objects define `defines` and use the library functions `needs`.
    /// `-rdynamic` exports every function of every archive member the link takes, and the linker keeps what is
    /// exported; with the script it exports the Carrot functions the program reaches, as in a build from source, so
    /// a panic backtrace can name them.
    pub(crate) fn version_script(&self, defines: &[String], needs: &[String]) -> String {
        let mut places: HashMap<&str, (usize, usize)> = HashMap::new();
        for (archive, (names, uses)) in self.uses.iter().enumerate() {
            places.extend(names.iter().zip(uses).enumerate().map(|(i, (name, _))| (name.as_str(), (archive, i))));
        }
        let mut reached: BTreeSet<&str> = defines.iter().chain(needs).map(String::as_str).collect();
        let mut pending: Vec<&str> = needs.iter().map(String::as_str).collect();
        while let Some(name) = pending.pop() {
            let Some(&(archive, i)) = places.get(name) else { continue };
            let (names, uses) = &self.uses[archive];
            pending.extend(
                uses[i]
                    .iter()
                    .filter_map(|&to| names.get(to))
                    .filter(|name| reached.insert(name.as_str()))
                    .map(String::as_str),
            );
        }
        // A name between quotes is not a pattern. One with a quote has no spelling there, and is left out. So is a C
        // symbol, which the script does not hide: `lld` refuses a script that names a symbol nothing defines.
        let spelled =
            reached.iter().filter(|name| !name.contains(['"', '\\', '\n']) && !self.exported.contains(**name));
        let names: String = spelled.map(|name| format!("    \"carrot.{name}\";\n")).collect();
        let global = if names.is_empty() { String::new() } else { format!("  global:\n{names}") };
        format!("{{\n{global}  local:\n    carrot.*;\n}};\n")
    }
}

/// What an archive holds and what it was made from besides its key, kept in a text file beside it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Manifest {
    /// The library functions the archive defines, and those of earlier libraries it uses.
    defines: Vec<String>,
    needs: Vec<String>,
    /// What each function of `defines` uses, as indices of `defines` followed by `needs`. Only on Linux.
    uses: Vec<Vec<usize>>,
    /// The functions of `defines` whose symbol is a plain C name. Only on Linux.
    exported: Vec<String>,
    /// Each file an `embed` of the library read, and the hash of its contents.
    embedded: Vec<(String, String)>,
    /// The earlier libraries whose private bodies are in the archive, and the hash of their content: compile-time
    /// evaluation ran one, or the archive holds a copy of one that cannot be called from another object.
    copied: Vec<(String, String)>,
    /// Whether the library's code can start the scheduler of `std.task`.
    runs_tasks: bool,
}

impl Manifest {
    fn render(&self) -> String {
        let mut text = String::new();
        let pairs = |tag: char, list: &[(String, String)]| {
            list.iter().map(|(name, hash)| format!("{tag}{hash} {name}\n")).collect::<String>()
        };
        text.extend(self.defines.iter().map(|name| format!("+{name}\n")));
        text.extend(self.needs.iter().map(|name| format!("-{name}\n")));
        for uses in &self.uses {
            let places: Vec<String> = uses.iter().map(usize::to_string).collect();
            text.push_str(&format!(">{}\n", places.join(" ")));
        }
        text.extend(self.exported.iter().map(|name| format!("x{name}\n")));
        text.push_str(&pairs('e', &self.embedded));
        text.push_str(&pairs('c', &self.copied));
        if self.runs_tasks {
            text.push_str("tasks\n");
        }
        text
    }

    fn parse(text: &str) -> Option<Manifest> {
        let mut manifest = Manifest::default();
        for line in text.lines() {
            if line == "tasks" {
                manifest.runs_tasks = true;
                continue;
            }
            let rest = line.get(1..)?;
            let pair = || rest.split_once(' ').map(|(hash, name)| (name.to_string(), hash.to_string()));
            match line.as_bytes()[0] {
                b'+' => manifest.defines.push(rest.to_string()),
                b'-' => manifest.needs.push(rest.to_string()),
                b'>' => manifest.uses.push(rest.split_whitespace().map(str::parse).collect::<Result<_, _>>().ok()?),
                b'x' => manifest.exported.push(rest.to_string()),
                b'e' => manifest.embedded.push(pair()?),
                b'c' => manifest.copied.push(pair()?),
                _ => return None,
            }
        }
        Some(manifest)
    }

    /// Whether the archive is right for a program whose earlier libraries are `before`, which define `functions`.
    fn fits(&self, before: &[Layer], functions: &HashSet<String>) -> bool {
        self.needs.iter().all(|name| functions.contains(name))
            && self.embedded.iter().all(|(path, hash)| library::content_hash(path).as_ref() == Some(hash))
            && self.copied.iter().all(|(name, hash)| before.iter().any(|l| l.package == *name && l.content == *hash))
    }
}

/// The functions among `names` that have their plain C symbol.
fn exported_functions(program: &carrot_tir::Program, names: &[String]) -> Vec<String> {
    let names: HashSet<&String> = names.iter().collect();
    program
        .functions
        .made()
        .filter(|(_, f)| f.exported && names.contains(&f.name))
        .map(|(_, f)| f.name.clone())
        .collect()
}

/// An archive in the cache.
struct Stored {
    path: PathBuf,
    manifest: Manifest,
}

type SavedArchive = Result<(Stored, std::time::Duration), String>;

/// What the cache has under a key.
enum Lookup {
    Missing,
    /// The library does not compile on its own: a program compiles what it uses of it.
    Refused,
    Found(Stored),
}

/// The first line of the manifest of a library that does not compile on its own.
const REFUSED: &str = "refused";

fn lookup(stem: &str) -> Lookup {
    let Some(text) = library::library_file(&format!("{stem}.code")).and_then(|path| std::fs::read_to_string(path).ok())
    else {
        return Lookup::Missing;
    };
    if text.starts_with(REFUSED) {
        return Lookup::Refused;
    }
    match (Manifest::parse(&text), library::library_file(&archive_name(stem, &text))) {
        (Some(manifest), Some(path)) if path.is_file() => {
            library::mark_used(&path);
            if let Some(manifest_path) = library::library_file(&format!("{stem}.code")) {
                library::mark_used(&manifest_path);
            }
            Lookup::Found(Stored { path, manifest })
        }
        _ => Lookup::Missing,
    }
}

/// The name of the archive the manifest `text` is of. Two builds can make different archives for one key at the same
/// time, so each has a name of its own, and the manifest that is stored last decides.
fn archive_name(stem: &str, text: &str) -> String {
    let extension = if platform::windows() { "lib" } else { "a" };
    format!("{stem}-{}.{extension}", &carrot_sha256::hex(text.as_bytes())[..8])
}

fn hash_parts<'a>(parts: impl IntoIterator<Item = &'a str>) -> String {
    let mut key = Sha256::new();
    for part in parts {
        key.update(part.as_bytes());
        key.update(b"\0");
    }
    key.finish_hex()
}

/// One library archive scheduled for parallel compilation.
struct PlannedLibrary {
    layer_index: usize,
    stem: String,
    program: carrot_tir::Program,
    options: carrot_codegen::Options,
    _dir: TempDir,
    object: PathBuf,
    started: std::time::Instant,
}

enum LayerPlan {
    Extra,
    Cached(Stored),
    Build(usize),
}

struct ArchivePlan {
    layers: Vec<Layer>,
    entries: Vec<LayerPlan>,
    pending: Vec<PlannedLibrary>,
    predicted_functions: HashSet<String>,
}

/// Writes `manifest` and the archive of `emitted.objects` into the library cache for `stem`.
fn store_archive(
    checked: &carrot_query::Libraries,
    parsed: &[(FileId, carrot_syntax::ast::File)],
    before: &[Layer],
    stem: &str,
    program: &carrot_tir::Program,
    emitted: &carrot_codegen::Emitted,
) -> Result<Stored, String> {
    let store = |stem: &str, text: &str| {
        let path = library::library_file(&format!("{stem}.code")).ok_or("the library cache is off")?;
        library::store(&path, |staged| std::fs::write(staged, text).map_err(|e| e.to_string()))
    };
    let bodies = emitted.compiled.iter().copied().chain(program.evaluated.iter().map(|f| f.0));
    let copied = checked.private_bodies(program, bodies, parsed);
    let embedded = program.build_inputs.iter();
    let manifest = Manifest {
        needs: emitted.library_needs.clone(),
        uses: emitted.library_uses.clone(),
        exported: match platform::linux() {
            true => exported_functions(program, &emitted.library_functions),
            false => Vec::new(),
        },
        // By portable name, so an archive made elsewhere still fits (`spec/ctlib.md`, CL19).
        embedded: embedded
            .filter_map(|p| Some((carrot_diag::portable_path(p).into_owned(), library::content_hash(p)?)))
            .collect(),
        copied: (before.iter().filter(|l| copied.contains(&l.package)))
            .map(|l| (l.package.clone(), l.content.clone()))
            .collect(),
        runs_tasks: emitted.runs_tasks,
        defines: emitted.library_functions.clone(),
    };
    let text = manifest.render();
    let path = library::library_file(&archive_name(stem, &text)).ok_or("the library cache is off")?;
    // The manifest goes last: an archive is used only when its manifest names it.
    library::store(&path, |staged| archive(&emitted.objects, staged))?;
    store(stem, &text)?;
    Ok(Stored { path, manifest })
}

impl Libraries<'_> {
    /// Plans the archives for the first `count` libraries of the chain in chain order without running LLVM.
    fn plan_archives(
        &self,
        count: usize,
        checking: bool,
        sources: &SourceMap,
        opts: &carrot_codegen::Options,
        verbose: bool,
    ) -> ArchivePlan {
        let mut layers = self.checked.layers(sources);
        let mut defined: Vec<HashSet<String>> = Vec::new();
        let mut entries: Vec<LayerPlan> = Vec::new();
        let mut pending: Vec<PlannedLibrary> = Vec::new();
        let mut predicted_functions: HashSet<String> = HashSet::new();
        let mut through = 0;

        let store_refused = |stem: &str| {
            if let Some(path) = library::library_file(&format!("{stem}.code")) {
                let _ = library::store(&path, |staged| std::fs::write(staged, REFUSED).map_err(|e| e.to_string()));
            }
        };

        for index in 0..count.min(layers.len()) {
            // The program does not link the archive of a library the bundle of the official packages gave it, which
            // nothing it uses depends on (CL17); the run that makes the bundle makes every archive.
            if layers[index].extra && !library::make_bundle() {
                defined.push(HashSet::new());
                entries.push(LayerPlan::Extra);
                through = index + 1;
                continue;
            }
            // An archive takes only from the libraries it depends on, so it is the same in every chain (CL14).
            let functions: HashSet<String> =
                layers[index].deps.iter().flat_map(|&dep| defined[dep].iter().cloned()).collect();
            let (layer, before) = (&layers[index], &layers[..index]);
            // The key of `std` stands for the target and everything else every library is checked under.
            let flags = format!(
                "{} {} {checking} {} {}",
                layers[0].key,
                opts.opt_level.number(),
                opts.debug_assertions,
                opts.overflow_checks
            );
            let fingerprint = build::compiler_fingerprint();
            // The library itself, and what it can see of the ones before it: an edit inside a private body of one of
            // those leaves this archive as it is (CL16).
            let key = hash_parts(
                [fingerprint.as_str(), &flags, &layer.package, &layer.content]
                    .into_iter()
                    .chain(before.iter().flat_map(|l| [l.package.as_str(), &l.interface]))
                    .chain(carrot_codegen::direct_archives_requested().then_some("direct-archive-experimental-v1")),
            );
            let stem = library::file_stem(&layer.package, &key);
            let stale = match lookup(&stem) {
                Lookup::Refused => break,
                Lookup::Found(stored) if stored.manifest.fits(before, &functions) => {
                    let defs: HashSet<String> = stored.manifest.defines.iter().cloned().collect();
                    predicted_functions.extend(defs.iter().cloned());
                    defined.push(defs);
                    entries.push(LayerPlan::Cached(stored));
                    through = index + 1;
                    continue;
                }
                Lookup::Found(_) => true,
                Lookup::Missing => false,
            };
            let started = std::time::Instant::now();
            if library::state_only_in_bundle(&layer.package, &layer.key) {
                if verbose {
                    eprintln!(
                        "phase library code `{}`: not kept: its checked state is only in the bundle of the official packages",
                        layer.package
                    );
                }
                break;
            }
            let program = match self.checked.program(before.len(), self.parsed, sources) {
                Ok(program) => program,
                Err(message) => {
                    store_refused(&stem);
                    if verbose {
                        eprintln!("phase library code `{}`: not kept: {message}", layer.package);
                    }
                    break;
                }
            };
            // An archive that is right for other versions of the earlier libraries keeps its place, and this one is
            // stored under everything it was made from.
            let stem = if stale {
                let embedded = library::Inputs::of(&layer.package, &layer.key).unwrap_or_default().embedded;
                let hashes = embedded.iter().map(|(_, hash)| hash.as_str());
                let key = hash_parts([key.as_str(), &layer.key].into_iter().chain(hashes));
                let stem = library::file_stem(&layer.package, &key);
                if let Lookup::Found(stored) = lookup(&stem)
                    && stored.manifest.fits(before, &functions)
                {
                    let defs: HashSet<String> = stored.manifest.defines.iter().cloned().collect();
                    predicted_functions.extend(defs.iter().cloned());
                    defined.push(defs);
                    entries.push(LayerPlan::Cached(stored));
                    through = index + 1;
                    continue;
                }
                stem
            } else {
                stem
            };
            let dir = match TempDir::new() {
                Ok(dir) => dir,
                Err(e) => {
                    if verbose {
                        eprintln!("phase library code `{}`: not kept: {e}", layer.package);
                    }
                    break;
                }
            };
            let object = dir.path.join(if platform::windows() { "library.obj" } else { "library.o" });
            let options = carrot_codegen::Options {
                opt_level: opts.opt_level,
                debug_assertions: opts.debug_assertions,
                overflow_checks: opts.overflow_checks,
                jobs: opts.jobs,
                library_code: LibraryCode::Build { checking, layer: before.len() },
                library_functions: functions,
                local_prefix: format!("carrot.lib.{stem}"),
                ..Default::default()
            };
            let defines: HashSet<String> = carrot_codegen::library_defines(&program, &options).into_iter().collect();
            predicted_functions.extend(defines.iter().cloned());
            defined.push(defines);
            let pending_idx = pending.len();
            pending.push(PlannedLibrary { layer_index: index, stem, program, options, _dir: dir, object, started });
            entries.push(LayerPlan::Build(pending_idx));
            through = index + 1;
        }
        layers.truncate(through);
        ArchivePlan { layers, entries, pending, predicted_functions }
    }

    /// Assembles [`Archives`] from `plan` and the built `stored` results for `plan.pending`.
    fn assemble_archives(plan: ArchivePlan, mut built: Vec<Option<Stored>>) -> Option<Archives> {
        let mut layers = plan.layers;
        let mut made = Archives {
            paths: Vec::new(),
            functions: HashSet::new(),
            layers: Vec::new(),
            runs_tasks: false,
            embedded: Vec::new(),
            uses: Vec::new(),
            exported: HashSet::new(),
        };
        let mut through = 0;
        for (index, entry) in plan.entries.into_iter().enumerate() {
            let stored = match entry {
                LayerPlan::Extra => {
                    through = index + 1;
                    continue;
                }
                LayerPlan::Cached(stored) => stored,
                LayerPlan::Build(pending_idx) => match built[pending_idx].take() {
                    Some(stored) => stored,
                    None => break,
                },
            };
            through = index + 1;
            made.paths.insert(0, stored.path);
            made.functions.extend(stored.manifest.defines.iter().cloned());
            made.runs_tasks |= index > 0 && stored.manifest.runs_tasks;
            let embedded = stored.manifest.embedded.into_iter();
            made.embedded.extend(embedded.map(|(path, _)| carrot_diag::resolve_portable(&path).display().to_string()));
            let names = stored.manifest.defines.into_iter().chain(stored.manifest.needs).collect();
            made.exported.extend(stored.manifest.exported);
            made.uses.push((names, stored.manifest.uses));
        }
        layers.truncate(through);
        made.layers = layers;
        (!made.paths.is_empty()).then_some(made)
    }

    /// The archives to link a program with that is checked on top of the first `count` libraries of the chain, each
    /// made now when this is the first build to need it, compiled in parallel in one shared thread pool (issue #1522).
    /// `None` when the build compiles the libraries' functions itself, because not even the first archive can be made
    /// or kept; `-v` says why.
    pub(crate) fn archives(
        &self,
        count: usize,
        checking: bool,
        sources: &SourceMap,
        opts: &carrot_codegen::Options,
        verbose: bool,
    ) -> Option<Archives> {
        let plan = self.plan_archives(count, checking, sources, opts, verbose);
        let built = self.compile_pending(&plan, sources, opts.jobs, verbose);
        Self::assemble_archives(plan, built)
    }

    /// Compiles every pending library in `plan` in one shared thread pool, writing each archive and manifest as it
    /// finishes.
    fn compile_pending(
        &self,
        plan: &ArchivePlan,
        sources: &SourceMap,
        threads: usize,
        verbose: bool,
    ) -> Vec<Option<Stored>> {
        if plan.pending.is_empty() {
            return Vec::new();
        }
        let jobs: Vec<carrot_codegen::CompileJob<'_>> = plan
            .pending
            .iter()
            .map(|p| carrot_codegen::CompileJob {
                program: &p.program,
                sources,
                module_name: "library",
                object: p.object.clone(),
                opts: &p.options,
            })
            .collect();
        let layers = &plan.layers;
        let meta: Vec<(usize, &str, std::time::Instant)> =
            plan.pending.iter().map(|p| (p.layer_index, p.stem.as_str(), p.started)).collect();
        let stored: std::sync::Mutex<Vec<Option<SavedArchive>>> =
            std::sync::Mutex::new((0..plan.pending.len()).map(|_| None).collect());
        let batch_result = crate::timings::codegen_batch(
            &jobs,
            threads,
            |idx| (layers[meta[idx].0].package.as_str(), "archive"),
            |idx, program, res| {
                let (layer_index, stem, started) = meta[idx];
                let before = &layers[..layer_index];
                let saved = match res {
                    Ok(emitted) => {
                        if verbose && emitted.direct_archive_units > 0 {
                            eprintln!(
                                "  direct archive `{}`: {} unit(s)",
                                layers[layer_index].package, emitted.direct_archive_units
                            );
                        }
                        store_archive(self.checked, self.parsed, before, stem, program, emitted)
                            .map(|s| (s, started.elapsed()))
                    }
                    Err(e) => Err(e.clone()),
                };
                stored.lock().expect("a codegen thread panicked")[idx] = Some(saved);
            },
        );
        if let Err(message) = batch_result
            && verbose
        {
            eprintln!("phase library code: not kept: {message}");
        }
        stored
            .into_inner()
            .expect("a codegen thread panicked")
            .into_iter()
            .enumerate()
            .map(|(idx, entry)| {
                let package = &plan.layers[plan.pending[idx].layer_index].package;
                match entry {
                    Some(Ok((s, took))) => {
                        if verbose {
                            eprintln!("phase library code `{package}`: {}", format_ms(took));
                        }
                        Some(s)
                    }
                    Some(Err(message)) => {
                        if verbose {
                            eprintln!("phase library code `{package}`: not kept: {message}");
                        }
                        None
                    }
                    None => None,
                }
            })
            .collect()
    }

    /// Plans the library archives for `program` and compiles any missing archives together with `program` in one
    /// shared thread pool (issue #1522). Returns `(archives, emitted, codegen_elapsed)`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn archives_and_program(
        &self,
        count: usize,
        checking: bool,
        program: &carrot_tir::Program,
        sources: &SourceMap,
        stem: &str,
        object: &std::path::Path,
        opts: &mut carrot_codegen::Options,
        verbose: bool,
    ) -> Result<(Option<Archives>, carrot_codegen::Emitted, std::time::Duration), String> {
        let plan = self.plan_archives(count, checking, sources, opts, verbose);
        let has_archives = plan.entries.iter().any(|e| !matches!(e, LayerPlan::Extra));
        let can_link = has_archives && carrot_codegen::symbols_are_apart(program, &plan.predicted_functions);
        if !can_link {
            // Still build the archives if `make_bundle` is set (CL17), then compile the program inline.
            if library::make_bundle() {
                let _ = self.compile_pending(&plan, sources, opts.jobs, verbose);
            }
            let started = std::time::Instant::now();
            let emitted = carrot_codegen::emit_object_timed(program, sources, stem, object, opts)?;
            return Ok((None, emitted, started.elapsed()));
        }

        opts.library_code = LibraryCode::Link;
        opts.library_functions = plan.predicted_functions.clone();

        if plan.pending.is_empty() {
            let archives = Self::assemble_archives(plan, Vec::new());
            let started = std::time::Instant::now();
            let emitted = carrot_codegen::emit_object_timed(program, sources, stem, object, opts)?;
            return Ok((archives, emitted, started.elapsed()));
        }

        let prog_idx = plan.pending.len();
        let mut jobs: Vec<carrot_codegen::CompileJob<'_>> = plan
            .pending
            .iter()
            .map(|p| carrot_codegen::CompileJob {
                program: &p.program,
                sources,
                module_name: "library",
                object: p.object.clone(),
                opts: &p.options,
            })
            .collect();
        jobs.push(carrot_codegen::CompileJob {
            program,
            sources,
            module_name: stem,
            object: object.to_path_buf(),
            opts,
        });

        let layers = &plan.layers;
        let meta: Vec<(usize, &str, std::time::Instant)> =
            plan.pending.iter().map(|p| (p.layer_index, p.stem.as_str(), p.started)).collect();
        let stored: std::sync::Mutex<Vec<Option<SavedArchive>>> =
            std::sync::Mutex::new((0..plan.pending.len()).map(|_| None).collect());
        let prog_started = std::time::Instant::now();
        let prog_elapsed: std::sync::Mutex<Option<std::time::Duration>> = std::sync::Mutex::new(None);
        let mut results = crate::timings::codegen_batch(
            &jobs,
            opts.jobs,
            |idx| if idx == prog_idx { (stem, "program") } else { (layers[meta[idx].0].package.as_str(), "archive") },
            |idx, program, res| {
                if idx == prog_idx {
                    *prog_elapsed.lock().expect("a codegen thread panicked") = Some(prog_started.elapsed());
                    return;
                }
                let (layer_index, stem, started) = meta[idx];
                let before = &layers[..layer_index];
                let saved = match res {
                    Ok(emitted) => {
                        if verbose && emitted.direct_archive_units > 0 {
                            eprintln!(
                                "  direct archive `{}`: {} unit(s)",
                                layers[layer_index].package, emitted.direct_archive_units
                            );
                        }
                        store_archive(self.checked, self.parsed, before, stem, program, emitted)
                            .map(|s| (s, started.elapsed()))
                    }
                    Err(e) => Err(e.clone()),
                };
                stored.lock().expect("a codegen thread panicked")[idx] = Some(saved);
            },
        )?;
        let built: Vec<Option<Stored>> = stored
            .into_inner()
            .expect("a codegen thread panicked")
            .into_iter()
            .enumerate()
            .map(|(idx, entry)| {
                let package = &plan.layers[plan.pending[idx].layer_index].package;
                match entry {
                    Some(Ok((s, took))) => {
                        if verbose {
                            eprintln!("phase library code `{package}`: {}", format_ms(took));
                        }
                        Some(s)
                    }
                    Some(Err(message)) => {
                        if verbose {
                            eprintln!("phase library code `{package}`: not kept: {message}");
                        }
                        None
                    }
                    None => None,
                }
            })
            .collect();
        let all_ok = built.iter().all(Option::is_some);
        let archives = Self::assemble_archives(plan, built);
        if all_ok {
            let emitted = results.pop().expect("program job result")?;
            let elapsed =
                prog_elapsed.into_inner().expect("a codegen thread panicked").unwrap_or_else(|| prog_started.elapsed());
            return Ok((archives, emitted, elapsed));
        }
        // Rare fallback: a library archive failed to write, so recompile the program with only the archives that
        // succeeded (or inline if none did).
        if let Some(archives) = &archives {
            opts.library_code = LibraryCode::Link;
            opts.library_functions = archives.functions.clone();
        } else {
            opts.library_code = LibraryCode::Inline;
            opts.library_functions.clear();
        }
        let started = std::time::Instant::now();
        let emitted = carrot_codegen::emit_object_timed(program, sources, stem, object, opts)?;
        Ok((archives, emitted, started.elapsed()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layer(package: &str, content: &str) -> Layer {
        let text = |s: &str| s.to_string();
        Layer {
            package: text(package),
            key: text("k"),
            content: text(content),
            interface: text("i"),
            deps: Vec::new(),
            extra: false,
        }
    }

    #[test]
    fn a_manifest_reads_back_and_fits_only_the_libraries_it_was_made_with() {
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        let manifest = Manifest {
            defines: vec!["app.f".to_string(), "std.vec.List<(i32, str)>.push".to_string()],
            needs: vec!["std.vec.grow".to_string()],
            uses: vec![vec![1, 2], Vec::new()],
            exported: vec!["app.f".to_string()],
            embedded: Vec::new(),
            copied: vec![pair("geometry", "abc")],
            runs_tasks: true,
        };
        assert_eq!(Manifest::parse(&manifest.render()), Some(manifest.clone()));
        let with_input = Manifest { embedded: vec![pair("no such file", "def")], ..manifest.clone() };
        assert_eq!(Manifest::parse(&with_input.render()), Some(with_input.clone()));
        assert_eq!(Manifest::parse("what is this"), None);

        let defined: HashSet<String> = ["std.vec.grow".to_string()].into();
        let before = [layer("std", "s"), layer("geometry", "abc")];
        assert!(manifest.fits(&before, &defined));
        assert!(!manifest.fits(&before, &HashSet::new()), "a function it uses is gone");
        assert!(!manifest.fits(&[layer("geometry", "other")], &defined), "a body it holds a copy of changed");
        assert!(!with_input.fits(&before, &defined), "a file it embeds changed");
    }

    #[test]
    fn a_program_exports_its_functions_and_what_it_reaches_in_the_archives() {
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let archives = Archives {
            paths: Vec::new(),
            functions: HashSet::new(),
            layers: Vec::new(),
            runs_tasks: false,
            embedded: Vec::new(),
            uses: vec![
                (names(&["std.a", "std.b", "std.unused", "std.c"]), vec![vec![1], vec![0], vec![3], Vec::new()]),
                (names(&["dep.f", "dep.g", "std.b", "c_name"]), vec![vec![2, 3], vec![0]]),
            ],
            exported: ["c_name".to_string()].into(),
        };
        let script = archives.version_script(&names(&["main"]), &names(&["dep.f"]));
        let expected = ["main", "dep.f", "std.a", "std.b"];
        for name in expected {
            assert!(script.contains(&format!("\"carrot.{name}\";")), "{name} is not in {script}");
        }
        assert_eq!(script.matches('"').count(), expected.len() * 2, "{script}");
        assert!(script.contains("local:\n    carrot.*;"), "{script}");
    }
}
