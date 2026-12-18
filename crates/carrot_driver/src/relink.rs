//! Builds that only link again (`spec/ctlib.md`, CL16): when an edit changed nothing but private function bodies of a
//! program's dependencies, the objects of the last build still fit. The front end and code generation run for the
//! edited package alone, and the program is linked with its new archive.
//!
//! A build that links library archives leaves a record beside its fingerprint: the fingerprint's inputs, what the
//! program's own objects depend on in each library, and the objects. Anything a later build cannot match with the
//! record sends it through the whole front end, which is always right.

use crate::library_code::{Archives, Libraries};
use crate::{CompileOptions, Compiled, EntryMode, ExitCode, LinkOptions, Opened, TempDir, artifact, platform};
use carrot_diag::SourceMap;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

/// The first line of a record.
const FORMAT: &str = "carrot-relink-v1";

/// What the objects of a program were compiled from and against.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Record {
    /// The lines of the build's fingerprint (`spec/target.md`, TG3).
    body: Vec<String>,
    /// Per library, its package and interface hash, in the order of the chain.
    interfaces: Vec<(String, String)>,
    /// The libraries whose private bodies are in the objects, and the hash of their content.
    copied: Vec<(String, String)>,
    /// The functions the objects define under names another object could use, and the library functions they use.
    defines: Vec<String>,
    needs: Vec<String>,
    /// The objects were compiled for a program that can start the scheduler of `std.task`.
    runs_tasks: bool,
    /// The file name of each object, and the hash of its contents.
    objects: Vec<(String, String)>,
}

impl Record {
    fn render(&self) -> String {
        let mut lines = vec![FORMAT.to_string()];
        let pairs = |tag: char, list: &[(String, String)]| -> Vec<String> {
            list.iter().map(|(name, hash)| format!("{tag}{hash} {name}")).collect()
        };
        lines.extend(self.body.iter().map(|line| format!("={line}")));
        lines.extend(pairs('i', &self.interfaces));
        lines.extend(pairs('c', &self.copied));
        lines.extend(self.defines.iter().map(|name| format!("+{name}")));
        lines.extend(self.needs.iter().map(|name| format!("-{name}")));
        lines.extend(self.runs_tasks.then(|| "t".to_string()));
        lines.extend(pairs('o', &self.objects));
        // The last line says the record is whole.
        lines.push("end\n".to_string());
        lines.join("\n")
    }

    fn parse(text: &str) -> Option<Record> {
        let mut lines = text.lines();
        if lines.next()? != FORMAT || !text.ends_with("\nend\n") {
            return None;
        }
        let mut record = Record::default();
        for line in lines {
            if line == "end" {
                break;
            }
            let rest = line.get(1..)?;
            let pair = || rest.split_once(' ').map(|(hash, name)| (name.to_string(), hash.to_string()));
            match line.as_bytes()[0] {
                b'=' => record.body.push(rest.to_string()),
                b'i' => record.interfaces.push(pair()?),
                b'c' => record.copied.push(pair()?),
                b'+' => record.defines.push(rest.to_string()),
                b'-' => record.needs.push(rest.to_string()),
                b't' => record.runs_tasks = true,
                b'o' => record.objects.push(pair()?),
                _ => return None,
            }
        }
        Some(record)
    }

    /// The files the build read besides sources: embedded files and what a build script declared.
    fn inputs<'a>(&'a self) -> impl Iterator<Item = &'a str> + 'a {
        self.body.iter().filter_map(|line| line.strip_prefix("input ")?.split_once(' ').map(|(_, path)| path))
    }

    /// Whether a build with the fingerprint `body` differs from the recorded one only in the texts of `sources`.
    fn differs_only_in(&self, body: &str, sources: &HashSet<String>) -> bool {
        fn fixed(line: &&str, sources: &HashSet<String>) -> bool {
            let name = line.strip_prefix("source ").and_then(|rest| rest.split_once(' ')).map(|(_, name)| name);
            !name.is_some_and(|name| sources.contains(name))
        }
        let recorded = self.body.iter().map(String::as_str).filter(|line| fixed(line, sources));
        recorded.eq(body.lines().filter(|line| fixed(line, sources)))
    }

    /// Whether the objects link with `archives`, the archives of the libraries as they are now.
    fn links_with(&self, archives: &Archives) -> bool {
        archives.layers.len() == self.interfaces.len()
            && self.needs.iter().all(|name| archives.functions.contains(name))
            // A library that has come to use an instance the program also made would define its symbol twice.
            && !self.defines.iter().any(|name| archives.functions.contains(name))
            // Code that can run in a task polls the scheduler; the objects' does only when it was needed.
            && (self.runs_tasks || !archives.runs_tasks)
            && archives.embedded.iter().all(|path| self.inputs().any(|input| same_file(input, path)))
            && (self.copied.iter())
                .all(|(name, hash)| archives.layers.iter().any(|l| l.package == *name && l.content == *hash))
    }
}

fn same_file(a: &str, b: &str) -> bool {
    a == b || matches!((Path::new(a).canonicalize(), Path::new(b).canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Records the build of `plan`, whose program was compiled into `emitted` and links `archives`. Without them, or when
/// a package of the program is not a library, there is nothing a later build could reuse. A failure is ignored: the
/// next build compiles the program again.
pub(crate) fn record(
    plan: &artifact::Plan,
    program: &carrot_tir::Program,
    emitted: &carrot_codegen::Emitted,
    libraries: Option<&Libraries<'_>>,
    archives: Option<&Archives>,
) {
    let path = plan.relink_path();
    let _ = std::fs::remove_file(&path);
    let (Some(libraries), Some(archives)) = (libraries, archives) else { return };
    // `std` is the first library, and it only changes with the compiler.
    if archives.layers.len() < 2
        || program.main.is_none()
        || !libraries.checked.covers_dependencies(archives.layers.len())
    {
        return;
    }
    let bodies = emitted.compiled.iter().copied().chain(program.evaluated.iter().map(|f| f.0));
    let copied = libraries.checked.private_bodies(program, bodies, libraries.parsed);
    let mut objects = Vec::new();
    for (index, object) in emitted.objects.iter().enumerate() {
        let Ok(bytes) = std::fs::read(object) else { return };
        let name = object_name(&path, index);
        if std::fs::write(plan.objects.join(&name), &bytes).is_err() {
            return;
        }
        objects.push((name, carrot_sha256::hex(&bytes)));
    }
    let record = Record {
        body: plan.body().lines().map(str::to_string).collect(),
        interfaces: archives.layers.iter().map(|l| (l.package.clone(), l.interface.clone())).collect(),
        copied: (archives.layers.iter().filter(|l| copied.contains(&l.package)))
            .map(|l| (l.package.clone(), l.content.clone()))
            .collect(),
        defines: own_functions(program, emitted),
        needs: emitted.library_needs.clone(),
        runs_tasks: emitted.runs_tasks,
        objects,
    };
    let _ = carrot_query::library::store(&path, |staged| {
        std::fs::write(staged, record.render()).map_err(|e| e.to_string())
    });
}

/// The functions the objects of `emitted` define under `carrot.` names another object could use.
pub(crate) fn own_functions(program: &carrot_tir::Program, emitted: &carrot_codegen::Emitted) -> Vec<String> {
    let owned = |i: usize| program.precompiled.as_ref().is_some_and(|p| p.owner(i).is_some());
    emitted
        .compiled
        .iter()
        .filter(|&&i| !owned(i) && !program.functions[i].exported)
        .map(|&i| program.functions[i].name.clone())
        .collect()
}

/// The name of the copy of object `index` that the record at `path` keeps.
fn object_name(path: &Path, index: usize) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    format!("{stem}.relink.{index}.{}", if platform::windows() { "obj" } else { "o" })
}

/// What became of a try to link only.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Attempt {
    Linked(Compiled),
    /// The whole build has to run.
    Full(Opened),
}

/// Builds the opened target by linking the last build's objects with the libraries as they are now, when nothing but
/// private bodies of the libraries changed since.
pub(crate) fn attempt(
    target: &Path,
    output_dir: &Path,
    output: Option<&Path>,
    options: &CompileOptions,
    mut opened: Opened,
) -> Result<Attempt, ExitCode> {
    let Some((plan, record)) = matching(target, options, &opened) else { return Ok(Attempt::Full(opened)) };
    let output = match output {
        Some(path) => path.to_path_buf(),
        None => output_dir.join(&opened.loaded.stem).with_extension(platform::exe_extension()),
    };
    if output.is_dir() {
        return Ok(Attempt::Full(opened));
    }
    let blocked = |error| crate::antivirus_error(&plan.exe, error);
    if plan.is_fresh().map_err(blocked)? {
        if options.verbose {
            eprintln!("phase cache: the executable is up to date, so codegen and link are skipped");
        }
        crate::copy_executable(&plan.exe, &output)?;
        return Ok(Attempt::Linked(Compiled::program(output)));
    }
    // The database gives its trees away here; a build that has to run whole reads the files again.
    let (db, query_options) = (opened.db, opened.query_options.clone());
    let linked = db.into_libraries().and_then(|(checked, sources, parsed)| {
        link_again(
            &plan,
            &record,
            options,
            &Libraries { checked: &checked, parsed: &parsed },
            &sources,
            &opened.rust_libs,
            &opened.loaded,
        )
    });
    if let Some(staged) = linked {
        let published = artifact::cache_result(plan.publish(&staged)).map_err(|error| {
            let _ = std::fs::remove_file(&staged);
            blocked(error)
        })?;
        if published.is_some() {
            crate::copy_executable(&plan.exe, &output)?;
            return Ok(Attempt::Linked(Compiled::program(output)));
        }
        let _ = std::fs::remove_file(&staged);
    }
    opened.db = match carrot_query::Db::from_workspace(&opened.loaded, &Default::default(), query_options) {
        Ok(db) => db,
        Err(message) => {
            eprintln!("error: {message}");
            return Err(ExitCode::from(1));
        }
    };
    Ok(Attempt::Full(opened))
}

/// The plan of the build and the record of the last one, when only private bodies of libraries can differ between
/// the two.
fn matching(target: &Path, options: &CompileOptions, opened: &Opened) -> Option<(artifact::Plan, Record)> {
    let special = options.mode != EntryMode::Build
        || options.profile_alloc
        || options.profile_cpu
        || options.lto
        || options.const_steps.is_some()
        || options.emit_deps.is_some()
        || crate::timings::is_active()
        || std::env::var_os("CARROT_NO_LIBRARY_CODE").is_some()
        || std::env::var_os("CARROT_CODEGEN_UNITS").is_some()
        || crate::library::dir_is_library(target);
    if special {
        return None;
    }
    let sources = opened.db.sources();
    let plan = |inputs: &[String]| {
        artifact::Plan::for_build(&opened.loaded, &opened.files, sources, inputs, &opened.rust_libs, "", options)
    };
    let record = Record::parse(&std::fs::read_to_string(plan(&[])?.relink_path()).ok()?)?;
    // The embedded files are known only after a check; the ones of the last build are still the program's when
    // nothing else changed, and `links_with` looks at the libraries'.
    let package_dir = opened.loaded.packages[opened.loaded.entry_package].dir.clone()?;
    let inputs: Vec<String> =
        record.inputs().map(|path| package_dir.join(path).to_string_lossy().to_string()).collect();
    if !opened.script_inputs.iter().all(|input| inputs.iter().any(|path| same_file(input, path))) {
        return None;
    }
    let plan = plan(&inputs)?;
    let entry = opened.loaded.entry_package;
    let dependencies = opened.loaded.packages.iter().enumerate().filter(|(i, _)| *i != entry).map(|(_, p)| p);
    let changeable: HashSet<String> = dependencies
        .flat_map(|p| &p.modules)
        .filter(|m| m.text.is_none())
        .filter_map(|m| artifact::fingerprint_name(&package_dir, &m.file))
        .collect();
    if !record.differs_only_in(plan.body(), &changeable) {
        return None;
    }
    let interfaces = opened.db.libraries().layers(sources).into_iter().map(|l| (l.package, l.interface));
    interfaces.eq(record.interfaces.iter().cloned()).then_some((plan, record))
}

/// Links the recorded objects with the archives of `libraries` into the plan's staging file.
fn link_again(
    plan: &artifact::Plan,
    record: &Record,
    options: &CompileOptions,
    libraries: &Libraries<'_>,
    sources: &SourceMap,
    rust_libs: &[String],
    loaded: &carrot_query::package::Workspace,
) -> Option<PathBuf> {
    // The linker reads copies: another build of the package may replace the recorded objects meanwhile.
    let dir = TempDir::new().ok()?;
    let mut objects = Vec::new();
    for (name, hash) in &record.objects {
        let bytes = std::fs::read(plan.objects.join(name)).ok()?;
        if carrot_sha256::hex(&bytes) != *hash {
            return None;
        }
        let path = dir.path.join(name);
        std::fs::write(&path, bytes).ok()?;
        objects.push(path);
    }
    let opts = carrot_codegen::Options {
        opt_level: options.profile.opt_level,
        debug_assertions: options.profile.debug_assertions,
        overflow_checks: options.profile.overflow_checks,
        jobs: options.jobs,
        ..Default::default()
    };
    let archives = libraries.archives(record.interfaces.len(), false, sources, &opts, options.verbose)?;
    if !record.links_with(&archives) {
        if options.verbose {
            eprintln!("phase cache: the dependencies no longer fit the program's objects");
        }
        return None;
    }
    let version_script = crate::write_version_script(&dir.path, &archives, &record.defines, &record.needs).ok()?;
    objects.extend(archives.paths);
    crate::native::append_objects(&mut objects, loaded, &dir.path, None).ok()?;
    let staged = plan.staging().ok()?;
    let libs: Vec<String> = options.link_libs.iter().chain(rust_libs).cloned().collect();
    let started = std::time::Instant::now();
    let link_options = LinkOptions { drop_unused: true, version_script, ..LinkOptions::program(options) };
    if let Err(message) = crate::link(&objects, &staged, &libs, &link_options) {
        if options.verbose {
            eprintln!("phase link: the last build's objects do not link again: {message}");
        }
        let _ = std::fs::remove_file(&staged);
        return None;
    }
    if options.verbose {
        eprintln!("phase cache: only private bodies of dependencies changed, so the program is only linked");
        eprintln!("phase link: {}", crate::format_ms(started.elapsed()));
    }
    Some(staged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Record {
        let text = |s: &str| s.to_string();
        Record {
            body: vec![
                text("profile debug"),
                text("source 11 src/main.ct"),
                text("source 22 /dep/a b.ct"),
                text("input 33 data.txt"),
            ],
            interfaces: vec![(text("std"), text("s")), (text("dep"), text("d"))],
            copied: vec![(text("dep"), text("content"))],
            defines: vec![text("main"), text("std.list.List<(u8, str)>.push")],
            needs: vec![text("dep.f")],
            runs_tasks: false,
            objects: vec![(text("app.relink.0.o"), text("44"))],
        }
    }

    fn archives() -> Archives {
        let layer = |package: &str, content: &str| carrot_query::Layer {
            package: package.to_string(),
            key: String::new(),
            content: content.to_string(),
            interface: String::new(),
            deps: Vec::new(),
            extra: false,
        };
        Archives {
            paths: Vec::new(),
            functions: ["dep.f".to_string()].into(),
            layers: vec![layer("std", "s"), layer("dep", "content")],
            runs_tasks: false,
            embedded: Vec::new(),
            uses: Vec::new(),
            exported: HashSet::new(),
        }
    }

    #[test]
    fn a_record_reads_back_and_a_cut_one_does_not() {
        let text = record().render();
        assert_eq!(Record::parse(&text), Some(record()));
        assert_eq!(Record::parse(&Record { runs_tasks: true, ..record() }.render()).map(|r| r.runs_tasks), Some(true));
        assert_eq!(Record::parse(&text[..text.len() - 4]), None);
        assert_eq!(Record::parse(&text.replacen("v1", "v0", 1)), None);
    }

    #[test]
    fn only_a_dependencys_source_may_differ() {
        let dependency: HashSet<String> = ["/dep/a b.ct".to_string()].into();
        let body = "profile debug\nsource 11 src/main.ct\nsource 22 /dep/a b.ct\ninput 33 data.txt\n";
        assert!(record().differs_only_in(body, &dependency));
        assert!(record().differs_only_in(&body.replace("22", "99"), &dependency));
        assert!(!record().differs_only_in(&body.replace("11", "99"), &dependency), "the program's own source");
        assert!(!record().differs_only_in(&body.replace("debug", "fast"), &dependency), "a setting");
        assert!(!record().differs_only_in(&body.replace("33", "99"), &dependency), "an embedded file");
    }

    #[test]
    fn the_objects_link_only_with_libraries_that_still_fit_them() {
        assert!(record().links_with(&archives()));
        let mut gone = archives();
        gone.functions.clear();
        assert!(!record().links_with(&gone), "a function the objects call is gone");
        let mut twice = archives();
        twice.functions.insert("std.list.List<(u8, str)>.push".to_string());
        assert!(!record().links_with(&twice), "a function the objects define is in an archive");
        let tasks = Archives { runs_tasks: true, ..archives() };
        assert!(!record().links_with(&tasks), "the objects do not poll");
        assert!(Record { runs_tasks: true, ..record() }.links_with(&tasks));
        let mut body = archives();
        body.layers[1].content = "edited".to_string();
        assert!(!record().links_with(&body), "the objects hold a copy of an edited body");
        let embeds = Archives { embedded: vec!["new.txt".to_string()], ..archives() };
        assert!(!record().links_with(&embeds), "a library embeds a file the build did not read");
    }
}
