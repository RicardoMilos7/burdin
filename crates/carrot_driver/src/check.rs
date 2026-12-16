//! `carrot check`: type-check only (`spec/check.md`). The command runs the same front end as `carrot build` (build
//! scripts, parsing, name resolution and type checking, the memory checks, and compile-time evaluation) and stops
//! before code generation, so it needs no LLVM work and no linker. It prints the same diagnostics, in the same
//! formats, and exits 0 exactly when `carrot build` would get as far as code generation.
//!
//! With `-p`, `--workspace`, or `--exclude` it checks the selected members of a workspace in one run and prints one
//! report for all of them (`spec/check.md`, CK14; issue #785).
//!
//! It also renders the ownership facts the memory checks recorded (`spec/check.md`, CK10-CK11; issue #587): the
//! source of each function with margin annotations (`--explain-ownership`), the same facts as JSON, and a
//! step-by-step trace for a memory error (`--explain`).

use crate::workspace::{self, Scope};
use crate::{
    CheckStats, CompileOptions, DiagnosticOptions, EntryMode, FrontEnd, SourceOverrides, check_summary_json,
    flag_without_value, front_end, jobs_or_default, option_value, parse_diagnostic_option, parse_jobs, print_warnings,
    report_errors,
};
use carrot_diag::{Diagnostic, DiagnosticFormat, Diagnostics, FileId, Json, SourceMap, Span};
use carrot_query::workspace::Member;
use carrot_query::{Convention, FunctionOwnership, OwnershipEventInfo, OwnershipEventKind};
use carrot_tir::{Function, MOVED_DEREF, Program};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum OwnershipFormat {
    #[default]
    Text,
    Json,
}

#[derive(Debug, Default)]
struct CheckArgs {
    target: PathBuf,
    release: bool,
    /// `--profile <name>` (`spec/profiles.md`).
    profile_name: Option<String>,
    /// `-O<n>`: the optimization level that replaces the profile's `opt-level` (`spec/profiles.md`, BP4).
    opt_level: Option<crate::profile::OptLevel>,
    tests: bool,
    /// `--all-targets`: check every target of the package (BT11).
    all_targets: bool,
    /// `--bin <name>`: check only this binary target (BT11).
    bin_target: Option<String>,
    /// `--bins`: check every binary target (BT11).
    bins: bool,
    /// `--lib`: check only the library target (BT11); checked like `--tests`.
    lib_only: bool,
    /// `--locked`: refuse to update `carrot.lock`.
    locked: bool,
    /// `--features`, `--no-default-features`, and `--all-features` (`spec/packages.md`, PKG31).
    features: carrot_query::package::FeatureRequest,
    /// `--offline`: fetch no git package (`spec/packages.md`, PKG24).
    offline: bool,
    /// `--target <triple>`: check the program as it is for that platform (`spec/cross-compilation.md`, XC11).
    cross: Option<carrot_tir::target::Target>,
    /// `--print-instances`: print the monomorphization report after a clean check.
    print_instances: bool,
    const_steps: Option<u64>,
    jobs: Option<usize>,
    diagnostics: DiagnosticOptions,
    explain_ownership: bool,
    explain: bool,
    function: Option<String>,
    /// `--format`: `human`/`text` or `json`, for `--print-instances` and `--explain-ownership`.
    format: Option<OwnershipFormat>,
    /// `-v`/`--verbose`: print each phase of the check with its time (`spec/build-tool.md`).
    verbose: bool,
    /// `-p <name>`: check this member of the workspace (`spec/workspaces.md`, WS6).
    packages: Vec<String>,
    /// `--workspace`: check every member of the workspace.
    workspace: bool,
    /// `--exclude <name>`: with `--workspace`, leave this member out.
    exclude: Vec<String>,
}

impl CheckArgs {
    /// Whether the command line selects members of a workspace (CK14). Without a flag the target is one package.
    fn selects(&self) -> bool {
        self.workspace || !self.packages.is_empty() || !self.exclude.is_empty()
    }
}

fn parse(argv: &[String]) -> Result<CheckArgs, String> {
    let mut args = CheckArgs::default();
    let mut target = None;
    let mut it = argv.iter();
    while let Some(raw) = it.next() {
        let (a, inline) = match raw.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            // `-j4` is `-j 4`, as in cargo and make.
            _ if raw.len() > 2 && raw.starts_with("-j") => ("-j", Some(&raw[2..])),
            // `-O2` is `-O 2` (`spec/profiles.md`, BP4).
            _ if raw.len() > 2 && raw.starts_with("-O") => ("-O", Some(&raw[2..])),
            _ => (raw.as_str(), None),
        };
        if parse_diagnostic_option(&mut it, inline, a, &mut args.diagnostics)? {
            continue;
        }
        match a {
            "--release" => args.release = flag_without_value(a, inline)?,
            "--profile" => args.profile_name = Some(option_value(&mut it, inline, a, "a profile name")?),
            "-O" => {
                let value = option_value(&mut it, inline, a, "an optimization level from 0 to 3")?;
                crate::profile::set_opt_level(&mut args.opt_level, crate::profile::parse_opt_level(&value)?)?;
            }
            "--tests" => args.tests = flag_without_value(a, inline)?,
            "--all-targets" => args.all_targets = flag_without_value(a, inline)?,
            "--bin" => args.bin_target = Some(option_value(&mut it, inline, a, "a binary target name")?),
            "--bins" => args.bins = flag_without_value(a, inline)?,
            "--lib" => args.lib_only = flag_without_value(a, inline)?,
            "--frozen" => {
                let frozen = flag_without_value(a, inline)?;
                args.locked = frozen;
                if frozen {
                    args.offline = true;
                }
            }
            "-p" | "--package" => args.packages.push(option_value(&mut it, inline, a, "a package name")?),
            "--workspace" => args.workspace = flag_without_value(a, inline)?,
            "--exclude" => args.exclude.push(option_value(&mut it, inline, a, "a member name")?),
            "--locked" => args.locked = flag_without_value(a, inline)?,
            "--features" => {
                let list = option_value(&mut it, inline, a, "a list of features")?;
                args.features.items.extend(carrot_query::features::split_request(&list));
            }
            "--no-default-features" => args.features.no_default_features = flag_without_value(a, inline)?,
            "--all-features" => args.features.all_features = flag_without_value(a, inline)?,
            "--offline" => args.offline = flag_without_value(a, inline)?,
            "--target" => {
                let triple = option_value(&mut it, inline, a, "a target triple")?;
                args.cross = Some(carrot_tir::target::Target::parse(&triple)?);
            }
            "--print-instances" => args.print_instances = flag_without_value(a, inline)?,
            "--explain-ownership" => args.explain_ownership = flag_without_value(a, inline)?,
            "--explain" => args.explain = flag_without_value(a, inline)?,
            "-q" | "--quiet" => args.diagnostics.quiet = flag_without_value(a, inline)?,
            "-v" | "--verbose" => args.verbose = flag_without_value(a, inline)?,
            "-j" | "--jobs" => args.jobs = Some(parse_jobs(&mut it, inline, a)?),
            "--fn" => args.function = Some(option_value(&mut it, inline, a, "a function name")?),
            "--format" => {
                let value = option_value(&mut it, inline, a, "`text` or `json`")?;
                args.format = Some(match value.as_str() {
                    "human" | "text" => OwnershipFormat::Text,
                    "json" => OwnershipFormat::Json,
                    _ => return Err(format!("`--format` takes `human`, `text`, or `json`, got `{value}`")),
                });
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
    if args.format.is_some() && !args.print_instances && !args.explain_ownership {
        return Err("`--format` is only valid with `--print-instances` or `--explain-ownership`".to_string());
    }
    if args.function.is_some() && !args.explain_ownership {
        return Err("`--fn` needs `--explain-ownership`".to_string());
    }
    if args.verbose && args.diagnostics.quiet {
        return Err("`--quiet` and `--verbose` conflict: choose one".to_string());
    }
    // Target selection (BT11, issue #355).
    if args.bin_target.is_some() && args.bins {
        return Err(
            "`--bin <name>` and `--bins` cannot be used together: one names a target, the other takes all of them"
                .to_string(),
        );
    }
    if args.lib_only && (args.bin_target.is_some() || args.bins) {
        return Err("`--lib` and `--bin`/`--bins` cannot be used together: select one kind of target".to_string());
    }
    if args.all_targets && (args.bin_target.is_some() || args.bins || args.lib_only) {
        return Err(
            "`--all-targets` already selects every target: it cannot combine with `--bin`, `--bins`, or `--lib`"
                .to_string(),
        );
    }
    if args.all_targets && args.tests {
        return Err("`--all-targets` already checks the test targets: it cannot combine with `--tests`".to_string());
    }
    if (args.all_targets || args.bins || args.bin_target.is_some())
        && (args.print_instances || args.explain_ownership || args.explain)
    {
        return Err("`--all-targets`, `--bins`, and `--bin` check several programs: they cannot combine with \
             `--print-instances`, `--explain-ownership`, or `--explain`, which look at one program"
            .to_string());
    }
    args.target = target.ok_or("missing target file")?;
    if args.release {
        match &args.profile_name {
            Some(name) if name != "release" => {
                return Err(format!("`--release` is `--profile release`; it conflicts with `--profile {name}`"));
            }
            Some(_) => {}
            None => args.profile_name = Some("release".to_string()),
        }
    }
    Ok(args)
}

pub(crate) fn run(argv: &[String]) -> ExitCode {
    let started = Instant::now();
    let args = match parse(argv) {
        Ok(a) => a,
        Err(message) => return crate::cli::usage_error("check", &message),
    };
    carrot_tir::target::set(args.cross);
    // The selection flags pick members of the workspace the target belongs to, as for `carrot build` (CK14). Without
    // one the target is the package to check, and a virtual root is rejected when it is loaded (WS8).
    let scope = if args.selects() {
        let flags = workspace::Flags { packages: &args.packages, workspace: args.workspace, exclude: &args.exclude };
        match workspace::choose(&args.target, flags, false) {
            Ok(scope) => scope,
            Err(workspace::Failure::Usage(message)) => return crate::cli::usage_error("check", &message),
            Err(workspace::Failure::Error(message)) => {
                eprintln!("error: {message}");
                return ExitCode::from(1);
            }
        }
    } else {
        Scope::Standalone
    };
    let profile = match crate::profile::resolve_for_command(
        "check",
        &args.target,
        args.profile_name.as_deref(),
        "dev",
        args.opt_level,
    ) {
        Ok(profile) => profile,
        Err(code) => return code,
    };
    let options = CompileOptions {
        profile,
        debug: false,
        profile_alloc: false,
        profile_cpu: false,
        strip: false,
        lto: false,
        pgo_generate: false,
        pgo_use: None,
        emit_ir: None,
        emit: None,
        check_only: true,
        incremental: true,
        link_libs: &[],
        mode: if args.tests || args.lib_only { EntryMode::Test } else { EntryMode::Build },
        diagnostics: &args.diagnostics,
        const_steps: args.const_steps,
        emit_deps: None,
        // A CI gate gets a log even when the package is clean, like `carrot build` (`spec/diagnostics.md`, DG11).
        report_clean: true,
        run_build_scripts: true,
        locked: args.locked,
        features: args.features.clone(),
        offline: args.offline,
        jobs: jobs_or_default(args.jobs),
        sanitize: Default::default(),
        fuzz_target: None,
        verbose: args.verbose,
    };
    match scope {
        Scope::Standalone => {
            if args.all_targets || args.bins || args.bin_target.is_some() {
                let flag_word = if args.all_targets {
                    "--all-targets"
                } else if args.bins {
                    "--bins"
                } else {
                    "--bin"
                };
                check_target_list(&args.target, &args.target, flag_word, &args, &options, started)
            } else if args.lib_only && !has_library_target(&args.target) {
                eprintln!(
                    "error: {} has no library target to check with `--lib`: there is no src/lib.ct, no \
                     src/<package>.ct, and no `[lib]` table",
                    args.target.display()
                );
                ExitCode::from(1)
            } else {
                check_one(&args.target, &args.target, &args, &options, started)
            }
        }
        Scope::Members { members, named, .. } => {
            if args.all_targets || args.bins || args.bin_target.is_some() {
                let flag_word = if args.all_targets {
                    "--all-targets"
                } else if args.bins {
                    "--bins"
                } else {
                    "--bin"
                };
                let mut failed = false;
                for member in &members {
                    let code =
                        check_target_list(&member.dir, Path::new(&member.name), flag_word, &args, &options, started);
                    if code != ExitCode::SUCCESS {
                        failed = true;
                    }
                }
                if failed { ExitCode::from(1) } else { ExitCode::SUCCESS }
            } else {
                check_members(&members, &named, &args, &options, started)
            }
        }
    }
}

/// Whether `dir` has a library target `--lib` can check (BT11): a `src/lib.ct`, a `src/<package>.ct`, or a
/// `[lib]` table.
fn has_library_target(dir: &Path) -> bool {
    if crate::library::dir_is_library(dir) || dir.join("src/lib.ct").is_file() {
        return true;
    }
    let manifest_path = dir.join("carrot.toml");
    match carrot_query::package::parse_manifest(&manifest_path) {
        Ok(manifest) => dir.join("src").join(format!("{}.ct", manifest.name)).is_file(),
        Err(_) => false,
    }
}

/// One target of `carrot check --all-targets`/`--bins`/`--bin` (BT11): a directory to check, the binary to
/// select in it, and the entry mode that target is checked in.
struct CheckTarget {
    label: String,
    dir: PathBuf,
    bin: Option<String>,
    mode: EntryMode,
}

/// Checks the targets the selection flags name, in order, continuing past a failure: each target's own
/// diagnostics are printed by its check, and a closing line names the targets that failed (BT11).
fn check_target_list(
    target: &Path,
    label: &Path,
    flag_word: &str,
    args: &CheckArgs,
    options: &CompileOptions,
    started: Instant,
) -> ExitCode {
    let mut targets: Vec<CheckTarget> = Vec::new();
    if let Some(ref bin) = args.bin_target {
        targets.push(CheckTarget {
            label: format!("bin {bin}"),
            dir: target.to_path_buf(),
            bin: Some(bin.clone()),
            mode: EntryMode::Build,
        });
    } else {
        let bins = match crate::package_bin_targets(target) {
            Ok(bins) => bins,
            Err(message) => {
                eprintln!("error: {message}");
                return ExitCode::from(1);
            }
        };
        if args.bins || args.all_targets {
            for bin in &bins {
                targets.push(CheckTarget {
                    label: format!("bin {}", bin.name),
                    dir: target.to_path_buf(),
                    bin: Some(bin.name.clone()),
                    mode: EntryMode::Build,
                });
            }
        }
        if args.all_targets {
            let stage_root =
                carrot_query::workspace::target_dir(target).join("carrot").join(&options.profile.dir).join("targets");
            for (kind, mode) in [
                (crate::targets::TargetKind::Example, EntryMode::Build),
                (crate::targets::TargetKind::Test, EntryMode::Test),
                (crate::targets::TargetKind::Bench, EntryMode::Bench),
            ] {
                for discovered in crate::targets::discover(target, kind) {
                    let label = format!("{} {}", kind.label(), discovered.name);
                    match crate::targets::stage_wrapper(target, &discovered, &stage_root) {
                        Ok(staged) => targets.push(CheckTarget { label, dir: staged, bin: None, mode }),
                        Err(message) => eprintln!("error: {message}"),
                    }
                }
            }
            if targets.is_empty() && crate::library::dir_is_library(target) {
                targets.push(CheckTarget {
                    label: "lib".to_string(),
                    dir: target.to_path_buf(),
                    bin: None,
                    mode: EntryMode::Test,
                });
            }
        }
    }
    if targets.is_empty() {
        let what = if args.bins { "binary targets" } else { "targets" };
        eprintln!("error: {} has no {what} to check with `{flag_word}`", label.display());
        return ExitCode::from(1);
    }
    let human = matches!(args.diagnostics.format, DiagnosticFormat::Human | DiagnosticFormat::Short);
    let many = targets.len() > 1;
    let mut failed: Vec<String> = Vec::new();
    for check in &targets {
        if many && human && !args.diagnostics.quiet {
            eprintln!("checking {} ({})", check.label, label.display());
        }
        let mut one = options.clone();
        one.mode = check.mode;
        let code = check_one_bin(&check.dir, Path::new(&check.label), args, &one, started, check.bin.as_deref());
        if code != ExitCode::SUCCESS {
            failed.push(check.label.clone());
        }
    }
    if failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "error: `carrot check {flag_word}`: {} of {} targets failed: {}",
            failed.len(),
            targets.len(),
            failed.join(", ")
        );
        ExitCode::from(1)
    }
}

/// Checks one package or file and prints its report. `label` names it in the closing line.
fn check_one(target: &Path, label: &Path, args: &CheckArgs, options: &CompileOptions, started: Instant) -> ExitCode {
    check_one_bin(target, label, args, options, started, None)
}

/// [`check_one`] for one binary target of a package (`--bin`/`--bins`/`--all-targets`, BT11).
fn check_one_bin(
    target: &Path,
    label: &Path,
    args: &CheckArgs,
    options: &CompileOptions,
    started: Instant,
    bin: Option<&str>,
) -> ExitCode {
    let front = match crate::front_end_bin(target, options, &SourceOverrides::new(), bin) {
        Ok(front) => front,
        Err(code) => return code,
    };
    let stats = CheckStats { files: source_files(&front).count(), started };
    // The JSON format ends with the check summary (CK12), so nothing may follow it on standard error: the trace of
    // `--explain` is text, and the JSON diagnostics already carry its rule ID, help, and related locations.
    let json = args.diagnostics.format == DiagnosticFormat::Json;
    if front.diags.has_errors() {
        report_errors("check", label, &front.diags, &front.sources, &args.diagnostics, Some(stats));
        if args.explain && !json {
            explain_memory(&front);
        }
        if args.explain_ownership {
            show_ownership(&front, args);
        }
        crate::forget_on_exit(front);
        return ExitCode::from(1);
    }
    let shown = print_warnings(&front.diags, &front.sources, &args.diagnostics, options.report_clean);
    if json {
        eprint!("{}", check_summary_json(&front.diags, shown, args.diagnostics.error_limit, stats));
    }
    if args.print_instances {
        let program = front.program.as_ref().expect("no errors means checking produced a program");
        let files = &front.files;
        let is_std = |file: carrot_diag::FileId| files.get(file.0 as usize).is_some_and(|(_, embedded)| *embedded);
        let report = carrot_inspect::instances::build(program, &front.sources, &is_std);
        let text = if args.format == Some(OwnershipFormat::Json) {
            carrot_inspect::instances::render_json(&report)
        } else {
            carrot_inspect::instances::render_human(&report)
        };
        print!("{text}");
    }
    if args.explain_ownership {
        show_ownership(&front, args);
    }
    crate::forget_on_exit(front);
    ExitCode::SUCCESS
}

/// Whether a member has something a plain check can check: an entry point (`src/main.ct`, `src/bin/*.ct`, `[[bin]]`)
/// or a static or shared `[lib]`, the members `carrot build` builds (WS9). A manifest that cannot be read counts, so
/// loading the member reports why.
fn has_entry(dir: &Path) -> bool {
    crate::package_bin_targets(dir).map_or(true, |bins| !bins.is_empty()) || crate::library::dir_is_library(dir)
}

/// Checks the selected members of a workspace in one run (CK14): each member's front end runs in workspace order, and
/// their diagnostics are printed together as one report, sorted as one check's are, with a diagnostic two members
/// share (an error in a library both check) printed once. A member that cannot be loaded prints its error and fails
/// the run, and the other members are still checked.
fn check_members(
    members: &[Member],
    named: &[String],
    args: &CheckArgs,
    options: &CompileOptions,
    started: Instant,
) -> ExitCode {
    // Plain text between JSON lines or in front of a SARIF log would break the reader, so the notes are left out.
    let notes =
        !args.diagnostics.quiet && matches!(args.diagnostics.format, DiagnosticFormat::Human | DiagnosticFormat::Short);
    let mut entries = Vec::new();
    for member in members {
        // `--tests` (and `--lib`, checked the same way) checks a library the way `carrot test` loads it, so
        // every member has something to check (CK5, BT11).
        if args.tests || args.lib_only || has_entry(&member.dir) {
            entries.push(member);
        } else if named.contains(&member.name) {
            eprintln!(
                "error: `{}` has no src/main.ct to check, and `-p` names it; `--tests` checks a library",
                member.name
            );
            return ExitCode::from(1);
        } else if notes {
            eprintln!("note: skipped {}: it has no src/main.ct (`--tests` checks it)", member.name);
        }
    }
    let [first, rest @ ..] = entries.as_slice() else {
        eprintln!("error: no selected package has a src/main.ct to check; `--tests` checks a library");
        return ExitCode::from(1);
    };
    if rest.is_empty() {
        return check_one(&first.dir, Path::new(&first.name), args, options, started);
    }
    if args.print_instances || args.explain_ownership || args.explain {
        return crate::cli::usage_error(
            "check",
            "`--print-instances`, `--explain-ownership`, and `--explain` look at one program: select one package \
             with `-p` (this check selects several)",
        );
    }
    let mut merged = Merged::default();
    let mut failed: Vec<&str> = Vec::new();
    let mut unloaded = false;
    let mut reached = false;
    let mut files: BTreeSet<PathBuf> = BTreeSet::new();
    for member in &entries {
        // A member that cannot be loaded has printed its error already.
        let Ok(front) = front_end(&member.dir, options, &SourceOverrides::new()) else {
            unloaded = true;
            continue;
        };
        reached = true;
        files.extend(source_files(&front).map(Path::to_path_buf));
        if front.diags.has_errors() {
            failed.push(&member.name);
        }
        merged.add(&front.diags, &front.sources);
        crate::forget_on_exit(front);
    }
    let Merged { diags, sources, .. } = merged;
    // A run where no member reached the checks stops like a single check that could not load its package: its errors
    // are printed, and there is no summary (CK12).
    if !reached {
        return ExitCode::from(1);
    }
    let stats = CheckStats { files: files.len(), started };
    if diags.has_errors() {
        let label = failed.join(", ");
        report_errors("check", Path::new(&label), &diags, &sources, &args.diagnostics, Some(stats));
        return ExitCode::from(1);
    }
    let shown = print_warnings(&diags, &sources, &args.diagnostics, options.report_clean);
    if args.diagnostics.format == DiagnosticFormat::Json {
        eprint!("{}", check_summary_json(&diags, shown, args.diagnostics.error_limit, stats));
    }
    if unloaded { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

/// The diagnostics of several front ends in one [`SourceMap`]: a file two members read (by its path) is added once,
/// so the same mistake has the same span and [`Diagnostics::absorb`] keeps one copy of it.
#[derive(Default)]
struct Merged {
    diags: Diagnostics,
    sources: SourceMap,
    by_path: HashMap<String, FileId>,
}

impl Merged {
    fn add(&mut self, diags: &Diagnostics, sources: &SourceMap) {
        let mut list: Vec<Diagnostic> = diags.iter().cloned().collect();
        // The files the diagnostics point into, added in the member's own order, so a member's diagnostics keep the
        // order a check of that member alone prints them in.
        let mut used = BTreeSet::new();
        for diagnostic in &mut list {
            diagnostic.for_each_span_mut(&mut |span| {
                used.insert(span.file.0);
            });
        }
        let mut ids = HashMap::new();
        for id in used {
            let file = sources.get(FileId(id));
            let merged = *self
                .by_path
                .entry(file.path.clone())
                .or_insert_with(|| self.sources.add_shared(file.path.clone(), file.text.clone()));
            ids.insert(id, merged);
        }
        let mut moved = Diagnostics::default();
        for mut diagnostic in list {
            diagnostic.for_each_span_mut(&mut |span| span.file = ids[&span.file.0]);
            moved.push(diagnostic);
        }
        self.diags.absorb(moved);
    }
}

/// The source files a check read: every module of every package on disk. The embedded standard library and a
/// generated module (text the build script produced) are not files the package has, so they are not counted
/// (`spec/check.md`, CK12).
fn source_files(front: &FrontEnd) -> impl Iterator<Item = &Path> {
    front
        .loaded
        .packages
        .iter()
        .flat_map(|package| &package.modules)
        .filter(|module| module.text.is_none())
        .map(|module| module.file.as_path())
}

// ---- ownership events (--explain-ownership) -------------------------------------------------------------

/// The functions one `--explain-ownership` run shows: the source functions of the entry package, in source order.
/// The embedded standard library, generic instantiations, and compiler-generated items are left out.
fn ownership_functions<'a>(
    front: &'a FrontEnd,
    filter: Option<&str>,
) -> Vec<(&'a Function, FunctionOwnership, String)> {
    let Some(program) = &front.program else { return Vec::new() };
    let mut out: Vec<(&Function, FunctionOwnership, String)> = Vec::new();
    let bodies = program
        .functions
        .made()
        .map(|(_, f)| f)
        .filter(|f| !f.symbolic)
        .chain(program.closures.iter().map(|c| &c.func));
    for function in bodies {
        // Skip the compiler's own items: a generic instance, a test wrapper.
        let generated = function.name.rsplit('.').next().is_some_and(|name| name.starts_with("__"));
        if function.span.lo >= function.span.hi || function.name.contains('<') || generated {
            continue;
        }
        let path = front.sources.get(function.span.file).path.clone();
        if path.starts_with("<std>") {
            continue;
        }
        if !filter.is_none_or(|want| name_matches(&function.name, want)) {
            continue;
        }
        let ownership = carrot_query::function_ownership(function, &path);
        out.push((function, ownership, path));
    }
    out.sort_by(|a, b| (a.2.as_str(), a.0.span.lo, a.0.span.hi).cmp(&(b.2.as_str(), b.0.span.lo, b.0.span.hi)));
    out
}

/// Whether `--fn` names `name`: the qualified name, the source name after the last `.`, or the declaration name
/// before any type arguments.
fn name_matches(name: &str, want: &str) -> bool {
    let base = name.split('<').next().unwrap_or(name);
    name == want || base == want || base.rsplit('.').next() == Some(want)
}

/// `place` as the annotation writes it: `a`, `p.n`, `h.*.n`.
fn place_text(local: &str, path: &[usize]) -> String {
    let mut out = local.to_string();
    for step in path {
        out.push('.');
        if *step == MOVED_DEREF {
            out.push('*');
        } else {
            out.push_str(&step.to_string());
        }
    }
    out
}

fn convention_text(convention: Convention) -> &'static str {
    match convention {
        Convention::Read => "read",
        Convention::Mut => "mut",
        Convention::Own => "own",
    }
}

/// The text of one event in the annotated source. `Declare` is left out: the `let` that binds the name already
/// says it, and it only matters to the step-by-step trace.
fn event_text(event: &OwnershipEventInfo) -> Option<String> {
    // A drop with no local is a temporary the statement leaves behind (DR5).
    let place = event.local.as_deref().map(|local| place_text(local, &event.path));
    match &event.kind {
        OwnershipEventKind::Declare => None,
        OwnershipEventKind::Move { target } => {
            let mut text = format!("move {}", place?);
            if let Some(target) = target {
                text.push_str(" -> ");
                text.push_str(target);
            }
            Some(text)
        }
        OwnershipEventKind::Copy => Some(format!("copy {}", place?)),
        OwnershipEventKind::BorrowRead => Some(format!("borrow (read) {}", place?)),
        OwnershipEventKind::BorrowMut => Some(format!("borrow (mut) {}", place?)),
        OwnershipEventKind::Drop { conditional } => Some(format!(
            "drop {}{}",
            place.unwrap_or_else(|| "temporary".to_string()),
            if *conditional { " (conditional)" } else { "" }
        )),
        OwnershipEventKind::DropFlag => Some(format!("drop flag {}", place?)),
        OwnershipEventKind::CallArg { parameter, convention } => {
            Some(format!("call arg `{parameter}`: {}", convention_text(*convention)))
        }
        OwnershipEventKind::Clone { derived } => {
            Some(format!("clone {}{}", place?, if *derived { " (derived)" } else { "" }))
        }
    }
}

fn show_ownership(front: &FrontEnd, args: &CheckArgs) {
    let functions = ownership_functions(front, args.function.as_deref());
    match args.format.unwrap_or_default() {
        OwnershipFormat::Text => show_ownership_text(&functions, &front.sources),
        OwnershipFormat::Json => show_ownership_json(&functions, &front.sources),
    }
}

fn show_ownership_text(functions: &[(&Function, FunctionOwnership, String)], sources: &SourceMap) {
    for (index, (function, ownership, path)) in functions.iter().enumerate() {
        if index > 0 {
            println!();
        }
        let file = sources.get(function.span.file);
        let start = file.line_col(function.span.lo).0;
        let end = file.line_col(function.span.hi.saturating_sub(1)).0.max(start);
        let label = if function.name.starts_with("closure.") { "closure" } else { ownership.function.as_str() };
        println!("fn {label} ({path}:{start}):");
        // One entry per line for the events inside the function, in source order.
        let mut notes: BTreeMap<u32, Vec<String>> = BTreeMap::new();
        for event in &ownership.events {
            let Some(text) = event_text(event) else { continue };
            let line = file.line_col(event.at.lo).0;
            if (start..=end).contains(&line) {
                notes.entry(line).or_default().push(text);
            }
        }
        for line in start..=end {
            println!("{line:>4} | {}", file.line_text(line));
            if let Some(texts) = notes.get(&line) {
                for text in texts {
                    println!("     | {text}");
                }
            }
        }
    }
}

fn kind_name(kind: &OwnershipEventKind) -> &'static str {
    match kind {
        OwnershipEventKind::Declare => "declare",
        OwnershipEventKind::Move { .. } => "move",
        OwnershipEventKind::Copy => "copy",
        OwnershipEventKind::BorrowRead | OwnershipEventKind::BorrowMut => "borrow",
        OwnershipEventKind::Drop { .. } => "drop",
        OwnershipEventKind::DropFlag => "drop_flag",
        OwnershipEventKind::CallArg { .. } => "call_arg",
        OwnershipEventKind::Clone { .. } => "clone",
    }
}

fn event_json(event: &OwnershipEventInfo, sources: &SourceMap, file: carrot_diag::FileId) -> Json {
    let mut out = Json::object();
    out.set("kind", Json::str(kind_name(&event.kind)));
    out.set("span", carrot_diag::span_json(sources, Span::new(file, event.at.lo, event.at.hi)));
    if let Some(local) = &event.local {
        out.set("local", Json::str(local.as_str()));
    }
    out.set("path", Json::Arr(event.path.iter().map(|step| Json::Num(*step as u64)).collect()));
    match &event.kind {
        OwnershipEventKind::Move { target } => {
            if let Some(target) = target {
                out.set("target", Json::str(target.as_str()));
            }
        }
        OwnershipEventKind::BorrowRead => out.set("mutable", Json::Bool(false)),
        OwnershipEventKind::BorrowMut => out.set("mutable", Json::Bool(true)),
        OwnershipEventKind::Drop { conditional } => out.set("conditional", Json::Bool(*conditional)),
        OwnershipEventKind::CallArg { parameter, convention } => {
            out.set("parameter", Json::str(parameter.as_str()));
            out.set("convention", Json::str(convention_text(*convention)));
        }
        OwnershipEventKind::Clone { derived } => out.set("derived", Json::Bool(*derived)),
        OwnershipEventKind::Declare | OwnershipEventKind::Copy | OwnershipEventKind::DropFlag => {}
    }
    out
}

fn show_ownership_json(functions: &[(&Function, FunctionOwnership, String)], sources: &SourceMap) {
    let items: Vec<Json> = functions
        .iter()
        .map(|(function, ownership, _)| {
            let mut out = Json::object();
            out.set("function", Json::str(ownership.function.as_str()));
            out.set("span", carrot_diag::span_json(sources, function.span));
            out.set(
                "events",
                Json::Arr(
                    ownership.events.iter().map(|event| event_json(event, sources, function.span.file)).collect(),
                ),
            );
            out
        })
        .collect();
    println!("[");
    for (index, item) in items.iter().enumerate() {
        let mut text = String::new();
        item.write(&mut text);
        if index + 1 < items.len() {
            text.push(',');
        }
        println!("{text}");
    }
    println!("]");
}

// ---- step-by-step memory explanations (--explain) -------------------------------------------------------

/// The rule ID in `spec/memory-rules.md` for a memory error code. These are the codes a value's path explains;
/// a positional rule (`SC`) or a convention marker (`CV`) has no path of moves and borrows.
fn memory_rule(code: &str) -> Option<&'static str> {
    Some(match code {
        "E0100" => "MV2",
        "E0101" => "MV7",
        "E0103" => "MV5",
        "E0104" => "MV3",
        "E0110" => "EX1",
        "E0111" => "RF3",
        "E0121" => "RT3",
        "E0122" => "RT2",
        "E0123" => "RT5",
        _ => return None,
    })
}

/// The first backticked name in a diagnostic message (`use of moved value \`t\`` gives `t`).
fn message_local(message: &str) -> Option<&str> {
    let start = message.find('`')? + 1;
    let end = message[start..].find('`')? + start;
    Some(&message[start..end])
}

/// The innermost function or closure whose source contains `span`.
fn innermost(program: &Program, span: Span) -> Option<&Function> {
    let mut best: Option<&Function> = None;
    for function in
        program.functions.made().map(|(_, f)| f).filter(|f| !f.symbolic).chain(program.closures.iter().map(|c| &c.func))
    {
        let s = function.span;
        if s.file == span.file
            && s.lo <= span.lo
            && span.lo < s.hi
            && best.is_none_or(|b| s.hi - s.lo < b.span.hi - b.span.lo)
        {
            best = Some(function);
        }
    }
    best
}

/// The local a move or borrow event at `span` concerns, for a message that does not name it.
fn event_local_at(function: &Function, span: Span) -> Option<String> {
    function
        .memory
        .events
        .iter()
        .find(|event| {
            event.span == span
                && matches!(
                    event.kind,
                    carrot_tir::OwnershipEventKind::Move { .. }
                        | carrot_tir::OwnershipEventKind::BorrowRead
                        | carrot_tir::OwnershipEventKind::BorrowMut
                )
        })
        .and_then(|event| event.local)
        .and_then(|id| function.locals.get(id.0).map(|local| local.name.clone()))
}

/// One step of a value's path, for the trace: its creation, a move, a borrow, or a clone.
fn trace_step(function: &Function, event: &carrot_tir::OwnershipEvent) -> Option<String> {
    let local = event.local.and_then(|id| function.locals.get(id.0))?;
    let place = place_text(&local.name, &event.path);
    Some(match &event.kind {
        carrot_tir::OwnershipEventKind::Declare => format!("created `{place}`"),
        carrot_tir::OwnershipEventKind::Move { target } => match target {
            Some(target) => format!("moved `{place}` -> {target}"),
            None => format!("moved `{place}`"),
        },
        carrot_tir::OwnershipEventKind::Copy => format!("copied `{place}`"),
        carrot_tir::OwnershipEventKind::BorrowRead => format!("borrowed `{place}`"),
        carrot_tir::OwnershipEventKind::BorrowMut => format!("borrowed `{place}` exclusively"),
        carrot_tir::OwnershipEventKind::Clone { .. } => format!("cloned `{place}`"),
        _ => return None,
    })
}

fn explain_memory(front: &FrontEnd) {
    let Some(program) = &front.program else { return };
    let sources = &front.sources;
    for diagnostic in front.diags.iter() {
        let Some(rule) = memory_rule(diagnostic.code.0) else { continue };
        let file = sources.get(diagnostic.span.file);
        let (line, column) = file.line_col(diagnostic.span.lo);
        eprintln!();
        eprintln!(
            "trace for {}:{}:{}: {}[{}]: {}",
            file.path,
            line,
            column,
            diagnostic.severity.as_str(),
            diagnostic.code.0,
            diagnostic.message
        );
        eprintln!("  rule: spec/memory-rules.md {rule}");
        let function = innermost(program, diagnostic.span);
        let local = message_local(&diagnostic.message)
            .map(str::to_string)
            .or_else(|| function.and_then(|f| event_local_at(f, diagnostic.span)));
        let mut traced = Vec::new();
        if let (Some(function), Some(local)) = (function, local.as_deref()) {
            for event in &function.memory.events {
                if event.span.lo > diagnostic.span.lo {
                    break;
                }
                // The move a failed `let` would have made is recorded after the error is reported at the same
                // span; it is what fails, not a step that precedes the failure.
                if event.span == diagnostic.span && diagnostic.code.0 == "E0100" {
                    continue;
                }
                let name = event.local.and_then(|id| function.locals.get(id.0)).map(|l| l.name.as_str());
                if name != Some(local) {
                    continue;
                }
                let Some(text) = trace_step(function, event) else { continue };
                let at = sources.get(event.span.file);
                let (l, c) = at.line_col(event.span.lo);
                eprintln!("  {text} at {}:{}:{}", at.path, l, c);
                traced.push(event.span);
            }
        }
        for note in &diagnostic.notes {
            if note.span.is_some_and(|span| traced.contains(&span)) {
                continue;
            }
            match note.span {
                Some(span) => {
                    let at = sources.get(span.file);
                    let (l, c) = at.line_col(span.lo);
                    eprintln!("  note at {}:{}:{}: {}", at.path, l, c, note.message);
                }
                None => eprintln!("  note: {}", note.message),
            }
        }
        eprintln!("  fails here: {}:{}:{}", file.path, line, column);
        if let Some(fix) = carrot_diag::explain_fix(diagnostic.code.0) {
            eprintln!("  fix: {fix}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn argv(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn a_target_alone_checks_like_a_plain_build() {
        let args = parse(&argv(&["app"])).unwrap();
        assert_eq!(args.target, PathBuf::from("app"));
        assert!(!args.release && !args.tests);
        assert_eq!(args.const_steps, None);
        assert!(!args.explain_ownership && !args.explain);
        assert_eq!(args.format, None);
    }

    #[test]
    fn options_and_diagnostics_flags_are_read_in_any_order() {
        let args = parse(&argv(&["--tests", "app", "--release", "--const-steps=50", "--error-limit", "3"])).unwrap();
        assert!(args.release && args.tests);
        assert_eq!(args.const_steps, Some(50));
        assert_eq!(args.diagnostics.error_limit, Some(3));
    }

    #[test]
    fn ownership_and_trace_options_are_read() {
        let args = parse(&argv(&["app", "--explain-ownership", "--fn", "main", "--format=json"])).unwrap();
        assert!(args.explain_ownership);
        assert_eq!(args.function.as_deref(), Some("main"));
        assert_eq!(args.format, Some(OwnershipFormat::Json));
        assert!(parse(&argv(&["app", "--explain"])).unwrap().explain);
        assert_eq!(parse(&argv(&["app", "--explain-ownership"])).unwrap().format, None);
    }

    #[test]
    fn workspace_selection_flags_are_read() {
        let args = parse(&argv(&["root", "-p", "app", "--package=lib"])).unwrap();
        assert_eq!(args.packages, ["app", "lib"]);
        assert!(args.selects() && !args.workspace);
        let args = parse(&argv(&["root", "--workspace", "--exclude", "old", "--tests"])).unwrap();
        assert!(args.workspace && args.tests && args.selects());
        assert_eq!(args.exclude, ["old"]);
        assert!(!parse(&argv(&["root"])).unwrap().selects());
        assert!(parse(&argv(&["root", "--workspace=yes"])).unwrap_err().contains("takes no value"));
        assert!(parse(&argv(&["root", "-p"])).unwrap_err().contains("package name"));
    }

    #[test]
    fn usage_errors() {
        assert!(parse(&argv(&[])).unwrap_err().contains("missing target"));
        assert!(parse(&argv(&["a", "b"])).unwrap_err().contains("unexpected argument `b`"));
        assert!(parse(&argv(&["a", "--bogus"])).unwrap_err().contains("unknown option `--bogus`"));
        assert!(parse(&argv(&["a", "--release=yes"])).unwrap_err().contains("takes no value"));
        assert!(parse(&argv(&["a", "--const-steps", "0"])).unwrap_err().contains("positive number"));
        assert!(parse(&argv(&["a", "--diagnostic-format", "xml"])).unwrap_err().contains("unknown diagnostic format"));
        assert!(
            parse(&argv(&["a", "--format", "xml", "--explain-ownership"]))
                .unwrap_err()
                .contains("`human`, `text`, or `json`")
        );
        assert!(parse(&argv(&["a", "--fn", "main"])).unwrap_err().contains("needs `--explain-ownership`"));
        assert!(parse(&argv(&["a", "--format", "json"])).unwrap_err().contains("--print-instances"));
        // `--format` serves `--print-instances` too: `human` is its default form.
        let instances = parse(&argv(&["a", "--print-instances", "--format", "human"])).unwrap();
        assert!(instances.print_instances && instances.format == Some(OwnershipFormat::Text));
        // Options of the other commands are not accepted here.
        assert!(parse(&argv(&["a", "--emit-ir", "x.ll"])).unwrap_err().contains("unknown option"));
        assert!(parse(&argv(&["a", "-o", "x"])).unwrap_err().contains("unknown option"));
    }
}
