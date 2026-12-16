//! `carrot install`: builds a package's binary targets into `<root>/bin` and adds `<root>/bin` to `PATH`
//! (`spec/build-tool.md`, `spec/packages.md`, issue #348).

use crate::{CompileOptions, DiagnosticOptions, EntryMode, cli, platform, profile};
use carrot_query::lockfile::GitRef;
use carrot_query::package::{self, FeatureRequest, Manifest, ResolvedBin};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::process::Command;
use std::process::ExitCode;

const INSTALLED_FILE: &str = "installed.toml";

/// Where the package to install comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Source {
    Path(PathBuf),
    Git { url: String, reference: GitRef },
}

/// Parsed command-line options for `carrot install`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct InstallArgs {
    source: Option<Source>,
    package: Option<String>,
    version: Option<String>,
    bins: Vec<String>,
    all_bins: bool,
    root: Option<PathBuf>,
    profile: String,
    force: bool,
    locked: bool,
    offline: bool,
    list: bool,
    no_modify_path: bool,
    quiet: bool,
    verbose: bool,
    jobs: Option<usize>,
}

/// One installed package record stored in `<root>/installed.toml`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct InstalledRecord {
    name: String,
    version: Option<String>,
    source: String,
    bins: Vec<String>,
}

/// `carrot install`: entry point from `main.rs`.
pub(crate) fn run(argv: &[String]) -> ExitCode {
    let args = match parse(argv) {
        Ok(Some(args)) => args,
        Ok(None) => {
            cli::print_help("install");
            return ExitCode::SUCCESS;
        }
        Err(msg) => return cli::usage_error("install", &msg),
    };
    let root = match resolve_root(args.root.as_deref()) {
        Ok(root) => root,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::from(1);
        }
    };
    if args.list {
        return list_installed(&root);
    }
    let Some(source) = &args.source else {
        let pkg = args.package.as_deref().unwrap_or("");
        eprintln!(
            "error: cannot install `{pkg}`: there is no package registry yet; pass `--path <dir>` or `--git <url>`"
        );
        return ExitCode::from(1);
    };
    let (pkg_dir, source_label) = match materialize_source(source, args.offline, args.quiet) {
        Ok(found) => found,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::from(1);
        }
    };
    if !pkg_dir.join("carrot.toml").is_file() {
        eprintln!("error: {} is not a package: it has no carrot.toml", package::source_path_text(&pkg_dir));
        return ExitCode::from(1);
    }
    let manifest = match package::parse_manifest(&pkg_dir.join("carrot.toml")) {
        Ok(m) => m,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::from(1);
        }
    };
    if let Some(expected_ver) = &args.version
        && let Err(msg) = check_version(&manifest, expected_ver)
    {
        eprintln!("error: {msg}");
        return ExitCode::from(1);
    }
    let all_targets = match package::discover_bin_targets(&pkg_dir, &manifest) {
        Ok(targets) => targets,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::from(1);
        }
    };
    let selected = match select_bins(&manifest.name, &all_targets, &args.bins, args.all_bins) {
        Ok(selected) => selected,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::from(1);
        }
    };
    let bin_dir = root.join("bin");
    if let Err(e) = std::fs::create_dir_all(&bin_dir) {
        eprintln!("error: cannot create {}: {e}", package::source_path_text(&bin_dir));
        return ExitCode::from(1);
    }
    if !args.force {
        for bin in &selected {
            let dest = installed_exe_path(&bin_dir, &bin.name);
            if dest.exists() {
                eprintln!(
                    "error: binary `{}` already exists in {}; pass `--force` to overwrite it",
                    bin.name,
                    package::source_path_text(&bin_dir)
                );
                return ExitCode::from(1);
            }
        }
    }
    let resolved_profile = match profile::resolve_for_command("install", &pkg_dir, Some(&args.profile), "release", None)
    {
        Ok(p) => p,
        Err(code) => return code,
    };
    let diagnostics = DiagnosticOptions { quiet: args.quiet, ..DiagnosticOptions::default() };
    let options = CompileOptions {
        profile: resolved_profile,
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
        mode: EntryMode::Build,
        diagnostics: &diagnostics,
        const_steps: None,
        emit_deps: None,
        report_clean: false,
        run_build_scripts: true,
        locked: args.locked,
        features: FeatureRequest::default(),
        offline: args.offline,
        jobs: crate::jobs_or_default(args.jobs),
        sanitize: Default::default(),
        fuzz_target: None,
        verbose: args.verbose,
    };
    let mut installed_names = Vec::with_capacity(selected.len());
    for bin in &selected {
        let dest = installed_exe_path(&bin_dir, &bin.name);
        let stage = bin_dir.join(format!(".{}.tmp-{}", bin.name, std::process::id()));
        if !args.quiet {
            println!("Compiling {} ({})...", bin.name, args.profile);
        }
        if let Err(code) = crate::compile_bin(&pkg_dir, &bin_dir, Some(&stage), &options, Some(&bin.name)) {
            let _ = std::fs::remove_file(&stage);
            return code;
        }
        if let Err(e) = replace_file(&stage, &dest) {
            let _ = std::fs::remove_file(&stage);
            eprintln!("error: cannot install {}: {e}", package::source_path_text(&dest));
            return ExitCode::from(1);
        }
        let exe_file_name =
            dest.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| bin.name.clone());
        if !args.quiet {
            println!("Installed {} -> {}", bin.name, package::source_path_text(&dest));
        }
        installed_names.push(exe_file_name);
    }
    if let Err(msg) = record_install(&root, &manifest, &source_label, &installed_names) {
        eprintln!("warning: could not update {}: {msg}", package::source_path_text(&root.join(INSTALLED_FILE)));
    }
    if !args.quiet {
        ensure_on_path(&bin_dir, args.no_modify_path || args.root.is_some());
    }
    ExitCode::SUCCESS
}

/// `carrot uninstall <package> [--root <dir>]` removes the binaries recorded by `carrot install`.
pub(crate) fn run_uninstall(argv: &[String]) -> ExitCode {
    let mut name = None;
    let mut root_arg = None;
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "-h" | "--help" => {
                cli::print_help("uninstall");
                return ExitCode::SUCCESS;
            }
            "--root" => {
                i += 1;
                let Some(value) = argv.get(i) else {
                    eprintln!("error: `--root` requires a directory");
                    return ExitCode::from(2);
                };
                root_arg = Some(PathBuf::from(value));
            }
            arg if arg.starts_with("--root=") => root_arg = Some(PathBuf::from(&arg["--root=".len()..])),
            arg if arg.starts_with('-') => {
                eprintln!("error: unknown option `{arg}` for `carrot uninstall`");
                return ExitCode::from(2);
            }
            arg if name.is_none() => name = Some(arg.to_string()),
            arg => {
                eprintln!("error: unexpected argument `{arg}` for `carrot uninstall`");
                return ExitCode::from(2);
            }
        }
        i += 1;
    }
    let Some(name) = name else {
        eprintln!("error: `carrot uninstall` requires a package name");
        return ExitCode::from(2);
    };
    let root = match resolve_root(root_arg.as_deref()) {
        Ok(root) => root,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(1);
        }
    };
    let records_path = root.join(INSTALLED_FILE);
    let mut records = match read_installed(&records_path) {
        Ok(records) => records,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(1);
        }
    };
    let Some(record) = records.get(&name) else {
        eprintln!("error: package `{name}` is not installed");
        return ExitCode::from(1);
    };
    let bin_dir = root.join("bin");
    for bin in &record.bins {
        let file = Path::new(bin);
        if file.components().count() != 1 || file.file_name().and_then(|s| s.to_str()) != Some(bin.as_str()) {
            eprintln!("error: invalid installed binary name `{bin}` in {}", package::source_path_text(&records_path));
            return ExitCode::from(1);
        }
        let path = bin_dir.join(file);
        if path.exists()
            && let Err(error) = std::fs::remove_file(&path)
        {
            eprintln!("error: cannot remove {}: {error}", package::source_path_text(&path));
            return ExitCode::from(1);
        }
    }
    records.remove(&name);
    if let Err(error) = write_installed(&records_path, &records) {
        eprintln!("error: {error}");
        return ExitCode::from(1);
    }
    println!("Uninstalled {name}");
    ExitCode::SUCCESS
}

/// Parses `carrot install` arguments. Returns `Ok(None)` when `--help` was requested.
fn parse(argv: &[String]) -> Result<Option<InstallArgs>, String> {
    if argv.iter().any(|a| a == "-h" || a == "--help") {
        return Ok(None);
    }
    let mut package: Option<String> = None;
    let mut path: Option<PathBuf> = None;
    let mut git: Option<String> = None;
    let mut branch: Option<String> = None;
    let mut tag: Option<String> = None;
    let mut rev: Option<String> = None;
    let mut version: Option<String> = None;
    let mut bins: Vec<String> = Vec::new();
    let mut all_bins = false;
    let mut root: Option<PathBuf> = None;
    let mut profile = "release".to_string();
    let mut force = false;
    let mut locked = false;
    let mut offline = false;
    let mut list = false;
    let mut no_modify_path = false;
    let mut quiet = false;
    let mut verbose = false;
    let mut jobs: Option<usize> = None;

    let mut i = 0;
    while i < argv.len() {
        let arg = &argv[i];
        let next_value = |flag: &str, idx: &mut usize| -> Result<String, String> {
            if let Some((_, val)) = flag.split_once('=') {
                return Ok(val.to_string());
            }
            *idx += 1;
            argv.get(*idx).cloned().ok_or_else(|| format!("`{flag}` requires a value"))
        };
        if arg == "--list" {
            list = true;
        } else if arg == "--bins" {
            all_bins = true;
        } else if arg == "-f" || arg == "--force" {
            force = true;
        } else if arg == "--locked" {
            locked = true;
        } else if arg == "--offline" {
            offline = true;
        } else if arg == "--no-modify-path" {
            no_modify_path = true;
        } else if arg == "-q" || arg == "--quiet" {
            quiet = true;
        } else if arg == "-v" || arg == "--verbose" {
            verbose = true;
        } else if arg == "--path" || arg.starts_with("--path=") {
            path = Some(PathBuf::from(next_value(arg, &mut i)?));
        } else if arg == "--git" || arg.starts_with("--git=") {
            git = Some(next_value(arg, &mut i)?);
        } else if arg == "--branch" || arg.starts_with("--branch=") {
            branch = Some(next_value(arg, &mut i)?);
        } else if arg == "--tag" || arg.starts_with("--tag=") {
            tag = Some(next_value(arg, &mut i)?);
        } else if arg == "--rev" || arg.starts_with("--rev=") {
            rev = Some(next_value(arg, &mut i)?);
        } else if arg == "--version" || arg.starts_with("--version=") {
            version = Some(next_value(arg, &mut i)?);
        } else if arg == "--bin" || arg.starts_with("--bin=") {
            bins.push(next_value(arg, &mut i)?);
        } else if arg == "--root" || arg.starts_with("--root=") {
            root = Some(PathBuf::from(next_value(arg, &mut i)?));
        } else if arg == "--profile" || arg.starts_with("--profile=") {
            profile = next_value(arg, &mut i)?;
        } else if arg == "-j" || arg == "--jobs" || arg.starts_with("--jobs=") {
            let val = next_value(arg, &mut i)?;
            let parsed: usize = val.parse().map_err(|_| format!("invalid `--jobs` count `{val}`"))?;
            if parsed == 0 {
                return Err("`--jobs` must be at least 1".to_string());
            }
            jobs = Some(parsed);
        } else if let Some(rest) = arg.strip_prefix("-j")
            && !rest.is_empty()
        {
            let parsed: usize = rest.parse().map_err(|_| format!("invalid `-j` count `{rest}`"))?;
            if parsed == 0 {
                return Err("`-j` must be at least 1".to_string());
            }
            jobs = Some(parsed);
        } else if arg.starts_with('-') {
            return Err(format!("unknown option `{arg}`"));
        } else if package.is_none() {
            package = Some(arg.clone());
        } else {
            return Err(format!("unexpected argument `{arg}`"));
        }
        i += 1;
    }

    if quiet && verbose {
        return Err("`-q`/`--quiet` and `-v`/`--verbose` cannot be used together".to_string());
    }
    if path.is_some() && git.is_some() {
        return Err("`--path` and `--git` cannot be used together".to_string());
    }
    let ref_count = usize::from(branch.is_some()) + usize::from(tag.is_some()) + usize::from(rev.is_some());
    if ref_count > 1 {
        return Err("at most one of `--branch`, `--tag`, and `--rev` may be given".to_string());
    }
    if ref_count > 0 && git.is_none() {
        return Err("`--branch`, `--tag`, and `--rev` require `--git`".to_string());
    }
    if !bins.is_empty() && all_bins {
        return Err("`--bin` and `--bins` cannot be used together".to_string());
    }
    if list {
        if path.is_some() || git.is_some() || package.is_some() {
            return Err("`--list` takes no package, `--path`, or `--git`".to_string());
        }
        return Ok(Some(InstallArgs {
            source: None,
            package: None,
            version,
            bins,
            all_bins,
            root,
            profile,
            force,
            locked,
            offline,
            list,
            no_modify_path,
            quiet,
            verbose,
            jobs,
        }));
    }
    if let Some(pkg) = &package {
        if path.is_some() || git.is_some() {
            return Err("do not pass a positional package name together with `--path` or `--git`".to_string());
        }
        if pkg == "." || pkg == ".." || pkg.contains('/') || pkg.contains('\\') {
            return Err(format!("to install from a local directory, pass `--path {pkg}`"));
        }
    }
    let source = if let Some(dir) = path {
        Some(Source::Path(dir))
    } else if let Some(url) = git {
        if url.is_empty() {
            return Err("`--git` requires a non-empty URL".to_string());
        }
        let reference = if let Some(b) = branch {
            GitRef::Branch(b)
        } else if let Some(t) = tag {
            GitRef::Tag(t)
        } else if let Some(r) = rev {
            GitRef::Rev(r)
        } else {
            GitRef::DefaultBranch
        };
        Some(Source::Git { url, reference })
    } else if package.is_some() {
        None
    } else {
        return Err("specify `--path <dir>`, `--git <url>`, or `--list`".to_string());
    };

    Ok(Some(InstallArgs {
        source,
        package,
        version,
        bins,
        all_bins,
        root,
        profile,
        force,
        locked,
        offline,
        list,
        no_modify_path,
        quiet,
        verbose,
        jobs,
    }))
}

/// Resolves the install root: `--root`, `CARROT_INSTALL_ROOT`, or `CARROT_HOME` / platform home.
fn resolve_root(explicit: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(root) = explicit {
        return Ok(root.to_path_buf());
    }
    if let Some(env_root) = std::env::var_os("CARROT_INSTALL_ROOT").filter(|v| !v.is_empty()) {
        return Ok(PathBuf::from(env_root));
    }
    package::home_dir()
        .ok_or_else(|| "cannot find the Carrot install root: set CARROT_HOME or pass `--root`".to_string())
}

fn materialize_source(source: &Source, offline: bool, quiet: bool) -> Result<(PathBuf, String), String> {
    match source {
        Source::Path(dir) => {
            let canonical = dir.canonicalize().map_err(|e| format!("cannot open {}: {e}", dir.display()))?;
            let label = format!("path+{}", package::source_path_text(&canonical));
            Ok((canonical, label))
        }
        Source::Git { url, reference } => {
            if offline {
                return Err(format!("cannot fetch `{url}` with `--offline`"));
            }
            if !quiet {
                println!("Fetching {url}...");
            }
            let commit = carrot_pkg::git::resolve(url, reference)?;
            let dir = carrot_pkg::git::checkout(url, &commit)?;
            let label = format!("git+{url}#{commit}");
            Ok((dir, label))
        }
    }
}

fn check_version(manifest: &Manifest, expected: &str) -> Result<(), String> {
    let Some(actual) = manifest.version.as_deref() else {
        return Err(format!("package `{}` has no `[package] version`, expected `{expected}`", manifest.name));
    };
    if actual == expected || expected.strip_prefix('=') == Some(actual) {
        return Ok(());
    }
    Err(format!("package `{}` has version `{actual}`, which does not match `--version {expected}`", manifest.name))
}

fn select_bins(
    pkg_name: &str,
    all: &[ResolvedBin],
    requested: &[String],
    _all_bins: bool,
) -> Result<Vec<ResolvedBin>, String> {
    if all.is_empty() {
        return Err(format!("package `{pkg_name}` has no binary targets to install"));
    }
    if requested.is_empty() {
        return Ok(all.to_vec());
    }
    let mut selected = Vec::with_capacity(requested.len());
    for name in requested {
        let Some(found) = all.iter().find(|b| b.name == *name) else {
            let known: Vec<&str> = all.iter().map(|b| b.name.as_str()).collect();
            return Err(format!(
                "package `{pkg_name}` has no binary target `{name}`; available binaries: {}",
                known.join(", ")
            ));
        };
        if !selected.iter().any(|b: &ResolvedBin| b.name == found.name) {
            selected.push(found.clone());
        }
    }
    Ok(selected)
}

fn installed_exe_path(bin_dir: &Path, name: &str) -> PathBuf {
    let mut path = bin_dir.join(name);
    let ext = platform::exe_extension();
    if !ext.is_empty() {
        path.set_extension(ext);
    }
    path
}

fn replace_file(src: &Path, dest: &Path) -> std::io::Result<()> {
    if dest.exists() {
        let _ = std::fs::remove_file(dest);
    }
    std::fs::rename(src, dest)
}

fn list_installed(root: &Path) -> ExitCode {
    let records = match read_installed(&root.join(INSTALLED_FILE)) {
        Ok(records) => records,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::from(1);
        }
    };
    if records.is_empty() {
        println!("No packages installed");
        return ExitCode::SUCCESS;
    }
    for rec in records.values() {
        let ver = rec.version.as_deref().unwrap_or("0.0.0");
        println!("{} v{ver} ({}):", rec.name, rec.source);
        for bin in &rec.bins {
            println!("    {bin}");
        }
    }
    ExitCode::SUCCESS
}

fn record_install(root: &Path, manifest: &Manifest, source: &str, bins: &[String]) -> Result<(), String> {
    let path = root.join(INSTALLED_FILE);
    let mut records = read_installed(&path).unwrap_or_default();
    let entry = records.entry(manifest.name.clone()).or_insert_with(|| InstalledRecord {
        name: manifest.name.clone(),
        version: manifest.version.clone(),
        source: source.to_string(),
        bins: Vec::new(),
    });
    entry.version = manifest.version.clone();
    entry.source = source.to_string();
    for b in bins {
        if !entry.bins.contains(b) {
            entry.bins.push(b.clone());
        }
    }
    write_installed(&path, &records)
}

fn write_installed(path: &Path, records: &BTreeMap<String, InstalledRecord>) -> Result<(), String> {
    let mut out = String::from("# Installed binaries managed by `carrot install`.\n");
    for rec in records.values() {
        out.push_str("\n[[package]]\n");
        out.push_str(&format!("name = \"{}\"\n", escape_toml(&rec.name)));
        if let Some(ver) = &rec.version {
            out.push_str(&format!("version = \"{}\"\n", escape_toml(ver)));
        }
        out.push_str(&format!("source = \"{}\"\n", escape_toml(&rec.source)));
        let list: Vec<String> = rec.bins.iter().map(|b| format!("\"{}\"", escape_toml(b))).collect();
        out.push_str(&format!("bins = [{}]\n", list.join(", ")));
    }
    std::fs::write(path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn read_installed(path: &Path) -> Result<BTreeMap<String, InstalledRecord>, String> {
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut map = BTreeMap::new();
    let mut current: Option<InstalledRecord> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[package]]" {
            if let Some(rec) = current.take()
                && !rec.name.is_empty()
            {
                map.insert(rec.name.clone(), rec);
            }
            current =
                Some(InstalledRecord { name: String::new(), version: None, source: String::new(), bins: Vec::new() });
            continue;
        }
        let Some(rec) = current.as_mut() else { continue };
        let Some((key, val)) = line.split_once('=') else { continue };
        let (key, val) = (key.trim(), val.trim());
        match key {
            "name" => rec.name = unquote(val),
            "version" => rec.version = Some(unquote(val)),
            "source" => rec.source = unquote(val),
            "bins" => {
                let inner = val.trim_start_matches('[').trim_end_matches(']');
                rec.bins = inner.split(',').map(|s| unquote(s.trim())).filter(|s| !s.is_empty()).collect();
            }
            _ => {}
        }
    }
    if let Some(rec) = current.take()
        && !rec.name.is_empty()
    {
        map.insert(rec.name.clone(), rec);
    }
    Ok(map)
}

fn escape_toml(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn unquote(s: &str) -> String {
    let trimmed = s.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        trimmed[1..trimmed.len() - 1].replace("\\\"", "\"").replace("\\\\", "\\")
    } else {
        trimmed.to_string()
    }
}

/// Ensures `bin_dir` is on the user's `PATH`, modifying the user's Windows Registry `Path` or Unix shell startup file
/// unless `skip_modify` or `CARROT_NO_MODIFY_PATH` is set.
fn ensure_on_path(bin_dir: &Path, skip_modify: bool) {
    let display_dir = package::source_path_text(bin_dir);
    if path_contains_dir(std::env::var_os("PATH").as_deref(), bin_dir) {
        return;
    }
    let no_modify = skip_modify || std::env::var_os("CARROT_NO_MODIFY_PATH").is_some_and(|v| !v.is_empty());
    if no_modify {
        eprintln!("warning: be sure to add `{display_dir}` to your PATH to be able to run the installed binaries");
        return;
    }
    #[cfg(windows)]
    {
        match add_user_path_windows(&display_dir) {
            Ok(true) => println!(
                "Added {display_dir} to your user PATH; open a new terminal to run installed binaries from anywhere"
            ),
            Ok(false) => {}
            Err(_) => {
                eprintln!(
                    "warning: be sure to add `{display_dir}` to your PATH to be able to run the installed binaries"
                );
            }
        }
    }
    #[cfg(unix)]
    {
        match add_user_path_unix(&display_dir) {
            Ok(Some(profile)) => {
                println!(
                    "Added {display_dir} to PATH in {}; open a new shell to run installed binaries from anywhere",
                    profile.display()
                );
            }
            Ok(None) => {}
            Err(_) => {
                eprintln!(
                    "warning: be sure to add `{display_dir}` to your PATH to be able to run the installed binaries"
                );
            }
        }
    }
}

fn path_contains_dir(path_var: Option<&std::ffi::OsStr>, dir: &Path) -> bool {
    let Some(path_var) = path_var else { return false };
    let target = normalize_path_entry(&package::source_path_text(dir));
    std::env::split_paths(path_var).any(|entry| {
        let norm = normalize_path_entry(&package::source_path_text(&entry));
        if cfg!(windows) { norm.eq_ignore_ascii_case(&target) } else { norm == target }
    })
}

fn normalize_path_entry(entry: &str) -> String {
    let trimmed = entry.trim().trim_end_matches(['/', '\\']);
    if cfg!(windows) { trimmed.replace('/', "\\") } else { trimmed.to_string() }
}

/// Appends `dir` to a Windows `Path` registry value if not already present. Returns `None` when already present.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn with_windows_path_entry(current: &str, dir: &str) -> Option<String> {
    let target = normalize_path_entry(dir);
    let already = current
        .split(';')
        .filter(|e| !e.trim().is_empty())
        .any(|e| normalize_path_entry(e).eq_ignore_ascii_case(&target));
    if already {
        return None;
    }
    let trimmed = current.trim_end_matches(';');
    if trimmed.is_empty() { Some(dir.to_string()) } else { Some(format!("{trimmed};{dir}")) }
}

#[cfg(windows)]
fn add_user_path_windows(dir: &str) -> Result<bool, String> {
    const KEY: &str = "([Microsoft.Win32.Registry]::CurrentUser).OpenSubKey('Environment', $true)";
    let read_script = format!("$k = {KEY}; $k.GetValue('Path', '', 'DoNotExpandEnvironmentNames')");
    let output = Command::new("powershell")
        .args(["-NoProfile", "-Command", &read_script])
        .output()
        .map_err(|e| format!("cannot run powershell: {e}"))?;
    if !output.status.success() {
        return Err("cannot read user PATH".into());
    }
    let current = String::from_utf8_lossy(&output.stdout).trim_end_matches(['\r', '\n']).to_string();
    let Some(updated) = with_windows_path_entry(&current, dir) else {
        return Ok(false);
    };
    let write_script = format!(
        "$k = {KEY}; $k.SetValue('Path', $env:CARROT_INSTALL_PATH, [Microsoft.Win32.RegistryValueKind]::ExpandString); $k.Close()"
    );
    let status = Command::new("powershell")
        .args(["-NoProfile", "-Command", &write_script])
        .env("CARROT_INSTALL_PATH", &updated)
        .status()
        .map_err(|e| format!("cannot run powershell: {e}"))?;
    if !status.success() {
        return Err("cannot write user PATH".into());
    }
    Ok(true)
}

#[cfg(unix)]
fn add_user_path_unix(dir: &str) -> Result<Option<PathBuf>, String> {
    let home = std::env::var_os("HOME").map(PathBuf::from).ok_or("HOME is not set")?;
    let shell = std::env::var("SHELL").unwrap_or_default();
    let (profile, line) = unix_profile_and_line(&home, &shell, dir).ok_or("unknown shell")?;
    append_unix_path_line(&profile, dir, &line).map(|added| if added { Some(profile) } else { None })
}

#[cfg_attr(not(unix), allow(dead_code))]
fn unix_profile_and_line(home: &Path, shell: &str, dir: &str) -> Option<(PathBuf, String)> {
    let name = Path::new(shell).file_name().and_then(|n| n.to_str()).unwrap_or("");
    match name {
        "zsh" => Some((home.join(".zshrc"), format!("export PATH=\"{dir}:$PATH\""))),
        "bash" => {
            let file = if cfg!(target_os = "macos") { ".bash_profile" } else { ".bashrc" };
            Some((home.join(file), format!("export PATH=\"{dir}:$PATH\"")))
        }
        "fish" => Some((
            home.join(".config/fish/config.fish"),
            format!("contains -- \"{dir}\" $PATH; or set -gx PATH \"{dir}\" $PATH"),
        )),
        _ => None,
    }
}

#[cfg_attr(not(unix), allow(dead_code))]
fn append_unix_path_line(profile: &Path, dir: &str, line: &str) -> Result<bool, String> {
    let existing = std::fs::read_to_string(profile).unwrap_or_default();
    if existing.contains(dir) {
        return Ok(false);
    }
    if let Some(parent) = profile.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let mut updated = existing;
    if !updated.is_empty() && !updated.ends_with('\n') {
        updated.push('\n');
    }
    updated.push('\n');
    updated.push_str(line);
    updated.push('\n');
    std::fs::write(profile, updated).map_err(|e| format!("cannot write {}: {e}", profile.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn parse_accepts_path_git_version_and_bin_flags() {
        let parsed =
            parse(&argv(&["--path", "./app", "--version", "0.1.0", "--bin", "cli", "--force"])).unwrap().unwrap();
        assert_eq!(parsed.source, Some(Source::Path(PathBuf::from("./app"))));
        assert_eq!(parsed.version.as_deref(), Some("0.1.0"));
        assert_eq!(parsed.bins, vec!["cli"]);
        assert!(parsed.force);

        let git = parse(&argv(&["--git", "https://example.com/repo.git", "--tag", "v1.0", "--no-modify-path"]))
            .unwrap()
            .unwrap();
        assert_eq!(
            git.source,
            Some(Source::Git {
                url: "https://example.com/repo.git".to_string(),
                reference: GitRef::Tag("v1.0".to_string())
            })
        );
        assert!(git.no_modify_path);
    }

    #[test]
    fn parse_rejects_conflicting_and_incomplete_flags() {
        assert!(parse(&argv(&[])).unwrap_err().contains("--path"));
        assert!(parse(&argv(&["."])).unwrap_err().contains("--path ."));
        assert!(parse(&argv(&["--path", "a", "--git", "b"])).unwrap_err().contains("cannot be used together"));
        assert!(parse(&argv(&["--tag", "v1"])).unwrap_err().contains("require `--git`"));
        assert!(parse(&argv(&["--bin", "a", "--bins"])).unwrap_err().contains("cannot be used together"));
        assert!(parse(&argv(&["-q", "-v", "--path", "a"])).unwrap_err().contains("cannot be used together"));
    }

    #[test]
    fn windows_path_helper_appends_once() {
        let current = r"C:\Tools;C:\Users\u\bin";
        assert_eq!(
            with_windows_path_entry(current, r"C:\Users\u\AppData\Roaming\carrot\bin").as_deref(),
            Some(r"C:\Tools;C:\Users\u\bin;C:\Users\u\AppData\Roaming\carrot\bin")
        );
        assert_eq!(with_windows_path_entry(current, r"c:\users\u\bin\"), None);
    }

    #[test]
    fn unix_profile_helper_writes_once() {
        let dir = std::env::temp_dir().join(format!("carrot-install-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (profile, line) = unix_profile_and_line(&dir, "/bin/zsh", "/opt/carrot/bin").unwrap();
        assert!(append_unix_path_line(&profile, "/opt/carrot/bin", &line).unwrap());
        assert!(!append_unix_path_line(&profile, "/opt/carrot/bin", &line).unwrap());
        let text = std::fs::read_to_string(&profile).unwrap();
        assert!(text.contains("export PATH=\"/opt/carrot/bin:$PATH\""));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn installed_manifest_round_trips() {
        let dir = std::env::temp_dir().join(format!("carrot-installed-toml-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let manifest =
            package::parse_manifest_text("[package]\nname = \"app\"\nversion = \"0.2.0\"\n", Path::new("carrot.toml"))
                .unwrap();
        record_install(&dir, &manifest, "path+/tmp/app", &["app".to_string(), "tool".to_string()]).unwrap();
        let read = read_installed(&dir.join(INSTALLED_FILE)).unwrap();
        let rec = read.get("app").unwrap();
        assert_eq!(rec.version.as_deref(), Some("0.2.0"));
        assert_eq!(rec.bins, vec!["app", "tool"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
