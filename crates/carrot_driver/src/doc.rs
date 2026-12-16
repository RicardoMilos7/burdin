//! `carrot doc`: documentation generated from `///` comments (`spec/doc.md`). The command compiles the package the way
//! `carrot lint` does (so a package that does not compile has no documentation), builds the documented API from the
//! syntax trees with `carrot_doc`, and writes a static HTML site, a JSON document, or a coverage report.

use crate::workspace;
use crate::{
    CompileOptions, DiagnosticOptions, EntryMode, FrontEnd, SourceOverrides, TempDir, flag_without_value, front_end,
    jobs_or_default, option_value, parse_color, parse_format, parse_jobs, parse_number, render_options,
};
use carrot_diag::{DiagnosticFormat, Severity};
use std::collections::BTreeSet;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The marker file that says a directory holds a site `carrot doc` wrote, and which files it wrote.
const MARKER: &str = ".carrot-doc";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Html,
    Json,
}

struct DocArgs {
    target: PathBuf,
    /// `--std`: document the standard library the compiler carries; there is no target.
    std: bool,
    out: Option<PathBuf>,
    format: Format,
    private: bool,
    coverage: bool,
    deny_warnings: bool,
    diagnostics: DiagnosticOptions,
    const_steps: Option<u64>,
    /// `-j`: the most parser threads.
    jobs: Option<usize>,
    /// `-p`, `--workspace`, and `--exclude`: which members of the workspace to document (`spec/workspaces.md`, WS12).
    packages: Vec<String>,
    workspace: bool,
    exclude: Vec<String>,
    /// `--serve`: after writing the site, serve it on `127.0.0.1` until stopped (DC26).
    serve: bool,
    /// `--port`: the port to serve on; left out (or 0), a free port the system picks.
    port: Option<u16>,
    /// `--open`: open the served site in the default browser.
    open: bool,
}

fn parse(argv: &[String]) -> Result<DocArgs, String> {
    let mut args = DocArgs {
        target: PathBuf::new(),
        std: false,
        out: None,
        format: Format::Html,
        private: false,
        coverage: false,
        deny_warnings: false,
        diagnostics: DiagnosticOptions::default(),
        const_steps: None,
        jobs: None,
        packages: Vec::new(),
        workspace: false,
        exclude: Vec::new(),
        serve: false,
        port: None,
        open: false,
    };
    let mut target = None;
    let mut it = argv.iter();
    while let Some(raw) = it.next() {
        let (a, inline) = match raw.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            // `-j4` is `-j 4`, as in cargo and make.
            _ if raw.len() > 2 && raw.starts_with("-j") => ("-j", Some(&raw[2..])),
            _ => (raw.as_str(), None),
        };
        match a {
            "-o" | "--out" => args.out = Some(PathBuf::from(option_value(&mut it, inline, a, "a path")?)),
            "--output-format" => {
                args.format = match option_value(&mut it, inline, a, "html or json")?.as_str() {
                    "html" => Format::Html,
                    "json" => Format::Json,
                    other => return Err(format!("unknown output format `{other}` (expected html or json)")),
                };
            }
            "-j" | "--jobs" => args.jobs = Some(parse_jobs(&mut it, inline, a)?),
            "--std" => args.std = flag_without_value(a, inline)?,
            "-p" | "--package" => args.packages.push(option_value(&mut it, inline, a, "a package name")?),
            "--workspace" => args.workspace = flag_without_value(a, inline)?,
            "--exclude" => args.exclude.push(option_value(&mut it, inline, a, "a member name")?),
            "--serve" => args.serve = flag_without_value(a, inline)?,
            "--open" => args.open = flag_without_value(a, inline)?,
            "--port" => {
                let value = option_value(&mut it, inline, a, "a port number")?;
                let port: u16 = value
                    .parse()
                    .map_err(|_| format!("`--port` needs a port number from 0 to 65535, got `{value}`"))?;
                args.port = Some(port);
            }
            "--private" => args.private = flag_without_value(a, inline)?,
            "--coverage" => args.coverage = flag_without_value(a, inline)?,
            "--deny-warnings" => args.deny_warnings = flag_without_value(a, inline)?,
            "--diagnostic-format" => {
                args.diagnostics.format = parse_format(&option_value(&mut it, inline, a, "a value")?)?;
            }
            "--color" => args.diagnostics.color = parse_color(&option_value(&mut it, inline, a, "a value")?)?,
            "--no-color" => {
                flag_without_value(a, inline)?;
                args.diagnostics.color = crate::ColorChoice::Never;
            }
            "--width" => {
                let value = option_value(&mut it, inline, a, "a number")?;
                args.diagnostics.width = Some(parse_number(a, &value)?);
            }
            "--error-limit" => {
                let value = option_value(&mut it, inline, a, "a number")?;
                let limit = parse_number(a, &value)?;
                args.diagnostics.error_limit = (limit > 0).then_some(limit);
            }
            "--const-steps" => {
                let value = option_value(&mut it, inline, a, "a number of steps")?;
                let steps: u64 = value
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("`--const-steps` needs a positive number of steps, got `{value}`"))?;
                args.const_steps = Some(steps);
            }
            _ if a.starts_with('-') => return Err(format!("unknown option `{a}`")),
            _ if target.is_none() => target = Some(PathBuf::from(a)),
            _ => return Err(format!("unexpected argument `{a}`")),
        }
    }
    if args.std {
        if let Some(target) = target {
            return Err(format!(
                "`--std` documents the standard library and takes no target, got `{}`",
                target.display()
            ));
        }
        if !args.packages.is_empty() || args.workspace || !args.exclude.is_empty() {
            return Err("`--std` documents the standard library and selects no workspace members".to_string());
        }
    } else {
        args.target = target.ok_or("missing target file")?;
    }
    if args.coverage && args.out.is_some() {
        return Err("`--coverage` prints a report and does not take `-o`".to_string());
    }
    if args.serve {
        if args.coverage {
            return Err("`--serve` serves the site and does not take `--coverage`".to_string());
        }
        if args.format == Format::Json {
            return Err("`--serve` serves the html site and does not take `--output-format json`".to_string());
        }
    } else if args.port.is_some() || args.open {
        let flag = if args.port.is_some() { "--port" } else { "--open" };
        return Err(format!("`{flag}` needs `--serve`"));
    }
    Ok(args)
}

pub(crate) fn run(argv: &[String]) -> ExitCode {
    let args = match parse(argv) {
        Ok(a) => a,
        Err(message) => return crate::cli::usage_error("doc", &message),
    };
    if args.std {
        return document(&args.target, &args);
    }
    let flags = workspace::Flags { packages: &args.packages, workspace: args.workspace, exclude: &args.exclude };
    let scope = match workspace::choose(&args.target, flags, false) {
        Ok(scope) => scope,
        Err(workspace::Failure::Usage(message)) => return crate::cli::usage_error("doc", &message),
        Err(workspace::Failure::Error(message)) => {
            eprintln!("error: {message}");
            return ExitCode::from(1);
        }
    };
    let workspace::Scope::Members { members, .. } = scope else {
        return document(&args.target, &args);
    };
    // `--serve` serves one site, so it needs one package (DC26).
    if args.serve && members.len() > 1 {
        return crate::cli::usage_error(
            "doc",
            "`--serve` serves one site: select one package with `-p` (this selects several)",
        );
    }
    // `-o` names one place, so it needs one package (WS12).
    if args.out.is_some() && members.len() > 1 {
        return crate::cli::usage_error(
            "doc",
            "`-o` names one place: select one package with `-p` (this selects several)",
        );
    }
    // Each selected member gets its own site (or report), and the command reports the first failure (WS12).
    let mut status = ExitCode::SUCCESS;
    for member in &members {
        let code = document(&member.dir, &args);
        if code != ExitCode::SUCCESS && status == ExitCode::SUCCESS {
            status = code;
        }
    }
    status
}

/// Documents the package in `target`: checks it, then writes its site, its JSON, or its coverage report.
fn document(target: &Path, args: &DocArgs) -> ExitCode {
    let options = CompileOptions {
        profile: crate::profile::Profile::dev(),
        debug: false,
        profile_alloc: false,
        profile_cpu: false,
        strip: false,
        lto: false,
        pgo_generate: false,
        pgo_use: None,
        emit_ir: None,
        emit: None,
        check_only: false,
        incremental: false,
        link_libs: &[],
        // A library package has no `main`, and the `test` blocks are not part of the documented interface.
        mode: EntryMode::Test,
        diagnostics: &args.diagnostics,
        const_steps: args.const_steps,
        emit_deps: None,
        report_clean: false,
        run_build_scripts: true,
        locked: false,
        features: Default::default(),
        offline: false,
        jobs: jobs_or_default(args.jobs),
        sanitize: Default::default(),
        fuzz_target: None,
        verbose: false,
    };
    // The standard library is documented through an empty program that loads it beside itself: the compiler's own
    // copy is the package, and there is no other way to name it. The directory lives as long as the front end.
    let (_scratch, target, shown) = if args.std {
        let scratch = match TempDir::new() {
            Ok(dir) => dir,
            Err(e) => {
                eprintln!("error: cannot create a temporary directory: {e}");
                return ExitCode::from(2);
            }
        };
        let file = scratch.path.join("std_doc.ct");
        if let Err(e) = std::fs::write(&file, "// The program `carrot doc --std` loads the standard library beside.\n")
        {
            eprintln!("error: cannot write {}: {e}", file.display());
            return ExitCode::from(2);
        }
        (Some(scratch), file, "the standard library".to_string())
    } else {
        (None, target.to_path_buf(), target.display().to_string())
    };
    let front = match front_end(&target, &options, &SourceOverrides::new()) {
        Ok(f) => f,
        Err(code) => return code,
    };
    let render = render_options(&args.diagnostics, std::io::stderr().is_terminal());
    if front.diags.has_errors() {
        let rendered = front.diags.render_with(&front.sources, &render);
        eprint!("{}", rendered.text);
        let errors = front.diags.iter().filter(|d| d.severity == Severity::Error).count();
        let s = if errors == 1 { "" } else { "s" };
        eprintln!("error: could not check {shown} ({errors} error{s}); fix them before documenting");
        return ExitCode::from(1);
    }
    let packages = packages_of(&front);
    let entry = if args.std {
        packages
            .iter()
            .position(|p| p.name == "std" && p.is_std)
            .expect("the compiler always carries the standard library")
    } else {
        front.loaded.entry_package
    };
    let input = carrot_doc::Input { sources: &front.sources, packages, entry, private: args.private };
    if args.coverage {
        let (rows, missing) = carrot_doc::coverage(&input);
        print!("{}", carrot_doc::render_coverage(input.packages[input.entry].name, &rows, &missing));
        return ExitCode::SUCCESS;
    }
    let (api, diags) = carrot_doc::build(&input);
    // The compiler's warnings are not repeated here: they are `carrot build`'s to report.
    let rendered = diags.render_with(&front.sources, &render);
    eprint!("{}", rendered.text);
    let warnings = diags.iter().count();
    if render.format == DiagnosticFormat::Json {
        eprintln!("{{\"type\":\"doc-summary\",\"warnings\":{warnings}}}");
    }
    match args.format {
        Format::Json => {
            let text = carrot_doc::json::render(&api, &front.sources);
            match &args.out {
                Some(path) => {
                    if let Err(e) = std::fs::write(path, text) {
                        eprintln!("error: cannot write {}: {e}", path.display());
                        return ExitCode::from(2);
                    }
                    eprintln!("doc: wrote {}", path.display());
                }
                None => print!("{text}"),
            }
        }
        Format::Html => {
            let out = args.out.clone().unwrap_or_else(|| default_out(&target, args.std));
            let pages = carrot_doc::html::render(&api);
            match write_site(&out, &pages) {
                Ok(()) => eprintln!("doc: wrote {} files to {}", pages.len(), out.display()),
                Err(message) => {
                    eprintln!("error: {message}");
                    return ExitCode::from(2);
                }
            }
            if args.serve && !(warnings > 0 && args.deny_warnings) {
                // The compiler's trees are not needed while serving: free them before the server starts.
                drop((front, api, pages));
                return crate::serve::serve(&out, args.port.unwrap_or(0), args.open);
            }
        }
    }
    if warnings > 0 && args.deny_warnings {
        eprintln!(
            "error: {warnings} warning{} in doc comments (--deny-warnings)",
            if warnings == 1 { "" } else { "s" }
        );
        crate::forget_on_exit((front, api));
        return ExitCode::from(1);
    }
    crate::forget_on_exit((front, api));
    ExitCode::SUCCESS
}

/// `carrot std [-o <dir>] [--port <n>] [--open]`: the standard library's site, written to a cache directory and
/// served on `127.0.0.1` (DC27). It is `carrot doc --std --serve` with the site kept out of the working directory.
pub(crate) fn run_std(argv: &[String]) -> ExitCode {
    let mut forwarded = vec!["--std".to_string(), "--serve".to_string()];
    let mut out = None;
    let mut it = argv.iter();
    while let Some(raw) = it.next() {
        let (a, inline) = match raw.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            _ => (raw.as_str(), None),
        };
        match a {
            "-o" | "--out" => match option_value(&mut it, inline, a, "a directory") {
                Ok(dir) => out = Some(dir),
                Err(message) => return crate::cli::usage_error("std", &message),
            },
            "--port" => match option_value(&mut it, inline, a, "a port number") {
                Ok(port) if port.parse::<u16>().is_ok() => forwarded.extend(["--port".to_string(), port]),
                Ok(port) => {
                    let message = format!("`--port` needs a port number from 0 to 65535, got `{port}`");
                    return crate::cli::usage_error("std", &message);
                }
                Err(message) => return crate::cli::usage_error("std", &message),
            },
            "--open" => match flag_without_value(a, inline) {
                Ok(_) => forwarded.push("--open".to_string()),
                Err(message) => return crate::cli::usage_error("std", &message),
            },
            _ if a.starts_with('-') => return crate::cli::usage_error("std", &format!("unknown option `{a}`")),
            _ => {
                return crate::cli::usage_error(
                    "std",
                    &format!("`carrot std` serves the standard library and takes no target, got `{a}`"),
                );
            }
        }
    }
    let out = out.map(PathBuf::from).unwrap_or_else(std_cache_dir);
    if let Err(e) = std::fs::create_dir_all(&out) {
        eprintln!("error: cannot create {}: {e}", out.display());
        return ExitCode::from(2);
    }
    forwarded.extend(["-o".to_string(), crate::source_path_text(&out)]);
    run(&forwarded)
}

/// Where `carrot std` keeps the site: `<CARROT_HOME>/cache/doc/std-<version>`, or the same name under the system's
/// temporary directory when there is no home. Every run rewrites it, so it always matches this compiler.
fn std_cache_dir() -> PathBuf {
    let name = format!("std-{}", env!("CARGO_PKG_VERSION"));
    match carrot_query::package::home_dir() {
        Some(home) => home.join("cache").join("doc").join(name),
        None => std::env::temp_dir().join("carrot-doc").join(name),
    }
}

/// `<package>/target/doc` for a package directory, `target/doc` beside the file for a single file, and
/// `target/doc/std` in the working directory for `--std`.
fn default_out(target: &Path, std: bool) -> PathBuf {
    if std {
        return PathBuf::from("target").join("doc").join("std");
    }
    let base =
        if target.is_dir() { target.to_path_buf() } else { target.parent().map(Path::to_path_buf).unwrap_or_default() };
    base.join("target").join("doc")
}

/// Reads the programs under a package's `examples/` directory (`spec/doc.md`, DC28): each subdirectory is one example
/// (its `.ct` files under `src/`, or in the directory itself when it has no `src/`), and each `.ct` file directly in
/// `examples/` is one. A directory without a `.ct` file is not an example. The entry file (`main.ct`) comes first,
/// then the others by path. A package directory is one with a `carrot.toml`, so a single file's folder has none.
fn read_examples(package_dir: &Path) -> Vec<carrot_doc::Example> {
    let root = package_dir.join("examples");
    if !package_dir.join("carrot.toml").is_file() {
        return Vec::new();
    }
    let Ok(entries) = std::fs::read_dir(&root) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()).map(str::to_string) else { continue };
        if file_name.starts_with('.') {
            continue;
        }
        if path.is_dir() {
            let base = if path.join("src").is_dir() { path.join("src") } else { path.clone() };
            let mut files = Vec::new();
            collect_bd_files(&base, &path, &mut files);
            if files.is_empty() {
                continue;
            }
            files.sort_by(|a, b| {
                let entry = |f: &carrot_doc::ExampleFile| !f.path.rsplit('/').next().is_some_and(|n| n == "main.ct");
                (entry(a), &a.path).cmp(&(entry(b), &b.path))
            });
            out.push(carrot_doc::Example { name: file_name, readme: read_package_readme(&path), files });
        } else if let Some(name) = file_name.strip_suffix(".ct")
            && let Ok(source) = std::fs::read_to_string(&path)
        {
            out.push(carrot_doc::Example {
                name: name.to_string(),
                readme: None,
                files: vec![carrot_doc::ExampleFile { path: file_name.clone(), source }],
            });
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Collects the `.ct` files under `dir` (skipping hidden entries and `target`), naming each relative to `rel_to`.
fn collect_bd_files(dir: &Path, rel_to: &Path, out: &mut Vec<carrot_doc::ExampleFile>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name == "target" {
            continue;
        }
        if path.is_dir() {
            collect_bd_files(&path, rel_to, out);
        } else if name.ends_with(".ct")
            && let Ok(source) = std::fs::read_to_string(&path)
        {
            let rel = path.strip_prefix(rel_to).unwrap_or(&path);
            out.push(carrot_doc::ExampleFile { path: crate::source_path_text(rel).replace('\\', "/"), source });
        }
    }
}

/// Reads `README.md` (or `readme.md`) from a package directory, when present.
fn read_package_readme(dir: &Path) -> Option<String> {
    for name in ["README.md", "readme.md"] {
        let path = dir.join(name);
        if let Ok(text) = std::fs::read_to_string(&path)
            && !text.trim().is_empty()
        {
            return Some(text);
        }
    }
    None
}

/// The loaded packages in the form `carrot_doc` reads. The entry package's modules leave out what a build script
/// generated under its `target` directory; the file paths are relative to the package directory.
fn packages_of(front: &FrontEnd) -> Vec<carrot_doc::PackageInput<'_>> {
    let mut out = Vec::new();
    let mut first = 0usize;
    for (index, package) in front.loaded.packages.iter().enumerate() {
        let is_entry = index == front.loaded.entry_package;
        let generated = package.dir.as_ref().map(|d| carrot_query::workspace::target_dir(d));
        let mut modules = Vec::new();
        for (m, module) in package.modules.iter().enumerate() {
            let skip =
                module.text.is_some() && is_entry || generated.as_ref().is_some_and(|g| module.file.starts_with(g));
            if skip {
                continue;
            }
            let (file, ast) = &front.parsed[first + m];
            let file_name = module.file.file_name().map(PathBuf::from).unwrap_or_else(|| module.file.clone());
            let relative = match &package.dir {
                Some(dir) => module.file.strip_prefix(dir).unwrap_or(&module.file).to_path_buf(),
                // The compiler's own copy of the standard library: its files sit in `std/src/`.
                None if module.text.is_some() => Path::new("src").join(file_name),
                None => file_name,
            };
            let is_root = match package.root_module {
                Some(root) => root == m,
                None => is_entry && m == front.loaded.entry_module,
            };
            modules.push(carrot_doc::ModuleInput {
                file: *file,
                path: &module.path,
                ast,
                file_path: crate::source_path_text(&relative).replace('\\', "/"),
                is_root,
            });
        }
        let readme = package.dir.as_deref().and_then(read_package_readme);
        let examples =
            if is_entry { package.dir.as_deref().map(read_examples).unwrap_or_default() } else { Vec::new() };
        out.push(carrot_doc::PackageInput {
            name: &package.name,
            deps: &package.deps,
            modules,
            is_std: !package.modules.is_empty() && package.modules.iter().all(|m| m.text.is_some()),
            readme,
            examples,
        });
        first += package.modules.len();
    }
    out
}

/// Writes the site into `out`: every page, then removes the files an earlier run wrote that this one did not. A
/// directory that already holds other files is refused, so `-o .` cannot overwrite a project.
fn write_site(out: &Path, pages: &[carrot_doc::html::Page]) -> Result<(), String> {
    let marker = out.join(MARKER);
    let previous: BTreeSet<String> = match std::fs::read_to_string(&marker) {
        Ok(text) => text.lines().map(str::to_string).collect(),
        Err(_) => {
            let occupied = std::fs::read_dir(out).map(|mut d| d.next().is_some()).unwrap_or(false);
            if occupied {
                return Err(format!(
                    "{} is not empty and was not written by `carrot doc`; choose another directory with -o",
                    out.display()
                ));
            }
            BTreeSet::new()
        }
    };
    let mut written = BTreeSet::new();
    for page in pages {
        let path = out.join(&page.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
        }
        std::fs::write(&path, &page.text).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        written.insert(page.path.clone());
    }
    for stale in previous.difference(&written) {
        let path = out.join(stale);
        let _ = std::fs::remove_file(&path);
        // Remove the directories that are now empty, up to the output directory.
        let mut dir = path.parent();
        while let Some(d) = dir {
            if d == out || std::fs::remove_dir(d).is_err() {
                break;
            }
            dir = d.parent();
        }
    }
    let listing: Vec<&str> = written.iter().map(String::as_str).collect();
    std::fs::write(&marker, listing.join("\n") + "\n")
        .map_err(|e| format!("cannot write {}: {e}", marker.display()))?;
    Ok(())
}
