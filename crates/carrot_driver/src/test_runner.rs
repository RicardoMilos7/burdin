//! `carrot test`: compile the selected packages in test mode and run each `test` block in its own process, and
//! build and run the doc tests of their doc comments.
//!
//! The observable contract is `spec/test-runner.md` and the `carrot test` section of the root `README.md`:
//! tests run concurrently (`-j`, default: the number of CPUs), each in a fresh working directory with a clean
//! environment, its output is captured and shown only when it fails, and the report is deterministic: failures and
//! the summary are printed in declaration order after every test has finished. Which tests run is decided in
//! `select`; what is printed or written is in `report`; the doc tests are in `doc_tests`.

mod doc_tests;
mod mutate;
mod report;
pub(crate) mod select;
pub(crate) mod snapshots;

use crate::package::{self, Workspace};
use crate::workspace;
use crate::{Args, CompileOptions, EntryMode, Site, TempDir, TestFormat, compile};
use carrot_tir::{TestAttrs, TestEntry};
use doc_tests::{DocAttrs, DocExample};
use select::FailedRecord;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The per-test timeout when neither `--timeout` nor `timeout(ms)` says otherwise. A test that hangs would
/// otherwise block the runner forever.
const DEFAULT_TIMEOUT_MS: u64 = 60_000;
/// A test that runs at least this long is listed as slow unless `--slow-threshold` says otherwise.
const DEFAULT_SLOW_MS: u64 = 5_000;
/// How often a running test is checked against its deadline.
const POLL_INTERVAL: Duration = Duration::from_millis(5);

/// One test of a compiled package: everything needed to select, list, run, and report it.
struct TestCase {
    pub(super) package: String,
    /// The dotted module path inside the package; empty for the package's entry file.
    pub(super) module: String,
    /// The enclosing `group "name"` chain (issue #1228); empty for top-level tests.
    pub(super) groups: Vec<String>,
    /// The name written in `test "name"`, or `<owner> (line N)` for a doc test.
    pub(super) name: String,
    /// The test's identity inside its package: `<module>.<name>`, or `<name>` for an empty module.
    pub(super) local: String,
    /// The name the report shows: `<name>`, or `<package>::<name>` when more than one package runs.
    pub(super) display: String,
    /// The full path filters match and `--exact` compares: `local`, prefixed with `<package>::` when more than one
    /// package runs.
    pub(super) path: String,
    pub(super) file: String,
    pub(super) line: u32,
    /// How the test runs.
    pub(super) run: Run,
    pub(super) attrs: Attrs,
}

/// How one test runs: a `test` block of a compiled package, or a doc test with its own program. The doc tests of
/// the plan hold a `DocExample` until the build turns them into executables or decided outcomes.
#[derive(Clone, Debug)]
enum Run {
    /// A `test` block: the package's test binary and the dispatcher index that selects it.
    Block { exe: PathBuf, index: usize },
    /// A doc test that still needs its program built (the plan holds these until the build decides them).
    Doc(DocExample),
    /// A doc test whose program is built: ready for its process, which takes no index argument.
    DocExe(PathBuf),
    /// `--fuzz-replay`: a fuzz target run on one saved input. The dispatcher index selects the target and the
    /// input file is its second argument (`spec/fuzz.md`, FZ6).
    Replay { exe: PathBuf, index: usize, input: PathBuf },
}

/// The attributes a test runs by, one shape for `test` blocks and one for doc blocks (`Attrs::doc` selects the
/// doc shape, whose attributes are the doc block's). A `test` block's come from `tir::TestAttrs`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Attrs {
    pub(super) ignore: bool,
    pub(super) ignore_reason: Option<String>,
    pub(super) timeout_ms: Option<u64>,
    pub(super) should_panic: bool,
    pub(super) should_panic_message: Option<String>,
    pub(super) should_fail: bool,
    pub(super) tags: Vec<String>,
    pub(super) resources: Vec<carrot_tir::ResourceLock>,
    pub(super) serial: Option<carrot_tir::SerialMode>,
    pub(super) only: bool,
    pub(super) retries: u64,
    pub(super) long: bool,
    pub(super) pass_env: Vec<String>,
    pub(super) only_if_env: Vec<String>,
    pub(super) only_if_command: Vec<String>,
    pub(super) skip_if_env: Vec<String>,
    pub(super) skip_if_command: Vec<String>,
    pub(super) compile_skip_reason: Option<String>,
    pub(super) should_not_compile: Option<carrot_tir::ShouldNotCompile>,
    pub(super) virtual_time: bool,
    pub(super) deterministic_seed: Option<u64>,
    pub(super) property_cases: Option<u64>,
    /// A doc test: the attributes below are its, and `should_fail` and `timeout_ms` never apply.
    pub(super) doc: bool,
    pub(super) no_run: bool,
    pub(super) compile_fail: bool,
    pub(super) compile_fail_code: Option<String>,
    pub(super) expected_output: Option<(String, bool)>,
}

impl Attrs {
    /// The attributes of a `test` block.
    fn of_block(attrs: &TestAttrs) -> Attrs {
        Attrs {
            ignore: attrs.ignore,
            ignore_reason: attrs.ignore_reason.clone(),
            timeout_ms: attrs.timeout_ms,
            should_panic: attrs.should_panic,
            should_panic_message: attrs.should_panic_message.clone(),
            should_fail: attrs.should_fail,
            tags: attrs.tags.clone(),
            resources: attrs.resources.clone(),
            serial: attrs.serial.clone(),
            only: attrs.only,
            retries: attrs.retries,
            long: attrs.long,
            pass_env: attrs.pass_env.clone(),
            only_if_env: attrs.only_if_env.clone(),
            only_if_command: attrs.only_if_command.clone(),
            skip_if_env: attrs.skip_if_env.clone(),
            skip_if_command: attrs.skip_if_command.clone(),
            compile_skip_reason: attrs.compile_skip_reason.clone(),
            should_not_compile: attrs.should_not_compile.clone(),
            virtual_time: attrs.virtual_time,
            deterministic_seed: attrs.deterministic_seed,
            property_cases: attrs.property_cases,
            doc: false,
            no_run: false,
            compile_fail: false,
            compile_fail_code: None,
            expected_output: None,
        }
    }

    /// The attributes of a doc block.
    fn of_doc(attrs: &DocAttrs) -> Attrs {
        Attrs {
            ignore: attrs.ignore,
            should_panic: attrs.should_panic,
            doc: true,
            no_run: attrs.no_run,
            compile_fail: attrs.compile_fail,
            compile_fail_code: attrs.compile_fail_code.clone(),
            expected_output: attrs.expected_output.clone(),
            ..Attrs::default()
        }
    }
}

/// A selected test. An ignored test is reported but not run; a runnable one has the timeout that applies to it.
struct Planned {
    pub(super) case: TestCase,
    pub(super) ignored: bool,
    pub(super) timeout: Option<Duration>,
}

/// The selected tests in declaration order (packages in build order), with what selection left out.
struct Plan {
    pub(super) tests: Vec<Planned>,
    /// How many selected tests are skipped because of `[ignore]`.
    pub(super) ignored: usize,
    /// How many tests the name filters, `--skip`, `--failed`, or `--shard` left out.
    pub(super) filtered_out: usize,
}

/// Outcome of a single dynamic subtest recorded via `CARROT_SUBTESTS` (#1229).
#[derive(Clone, Debug)]
pub(super) struct SubtestOutcome {
    pub(super) name: String,
    pub(super) passed: bool,
    pub(super) message: String,
}

/// What one test process did. `note` explains a failure the output alone does not (a timeout, or an unmet
/// `should_panic`/`should_fail`).
#[derive(Default)]
struct Outcome {
    pub(super) passed: bool,
    pub(super) stdout: Vec<u8>,
    pub(super) stderr: Vec<u8>,
    pub(super) note: Option<String>,
    pub(super) duration: Duration,
    /// When the test was skipped at compile time or runtime (`skip()`, `assume()`, `#[only_if]`, `--short`, #1230).
    pub(super) skipped: Option<String>,
    /// When the test passed only after retrying via `#[retries(n)]` (#1222).
    pub(super) flaky: bool,
    /// When `--fail-fast` or a failing `#[before_all]` prevented the test from starting (#1227, #1231).
    pub(super) not_run: bool,
    /// Summary of failures under `--repeat N` (e.g. `"3/10 failed"`, #1222).
    pub(super) repeat_summary: Option<String>,
    /// Dynamic subtests recorded during this test (#1229).
    pub(super) subtests: Vec<SubtestOutcome>,
}

/// One compiled package: its test binary and the tests inside it.
struct CompiledPackage {
    name: String,
    exe: PathBuf,
    tests: Vec<TestEntry>,
    sites: Vec<Site>,
    /// `#[before_all]` / `#[after_all]` hooks in dispatcher order (`-(idx + 1)`, #1231).
    hooks: Vec<carrot_tir::TestHookEntry>,
    /// With `--fuzz-replay`, each fuzz target, where it is declared, and its saved inputs in name order; empty
    /// otherwise.
    replays: Vec<(carrot_tir::FuzzEntry, Site, Vec<PathBuf>)>,
}

/// How a test process ended. The dispatcher returns 0 for `Ok` and 1 for `Err`; anything else is an abort or a
/// signal. A test that calls `process.exit(n)` with another value is treated as an abort too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ending {
    Success,
    ReturnedError,
    Abnormal,
}

fn ending_of(code: Option<i32>) -> Ending {
    match code {
        Some(0) => Ending::Success,
        Some(1) => Ending::ReturnedError,
        _ => Ending::Abnormal,
    }
}

fn ending(status: &ExitStatus) -> Ending {
    ending_of(status.code())
}

pub(crate) fn run(args: &Args) -> ExitCode {
    if let Some(ref test_name) = args.test_target {
        let pkg_dir = &args.target;
        let target = match crate::targets::find_by_name(pkg_dir, crate::targets::TargetKind::Test, test_name) {
            Ok(t) => t,
            Err(msg) => {
                eprintln!("error: {msg}");
                return ExitCode::from(1);
            }
        };
        let stage_root =
            carrot_query::workspace::target_dir(pkg_dir).join("carrot").join(&args.profile.dir).join("targets");
        let staged = match crate::targets::stage_wrapper(pkg_dir, &target, &stage_root) {
            Ok(dir) => dir,
            Err(msg) => {
                eprintln!("error: {msg}");
                return ExitCode::from(1);
            }
        };
        let mut single = args.clone();
        single.target = staged;
        single.test_target = None;
        single.doc_only = false;
        single.scope = crate::workspace::Scope::Standalone;
        return run(&single);
    }
    if args.mutate {
        return mutate::run(args);
    }
    if args.interpret {
        return run_interpreted(args);
    }
    if let Err(code) = crate::sync_dependencies(&args.target, args.locked, args.offline, args.diagnostics.quiet) {
        return code;
    }
    let workspace = match load_selection(args, EntryMode::Test) {
        Ok(workspace) => workspace,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(1);
        }
    };
    let selected = match select_packages(args, &workspace) {
        Ok(selected) => selected,
        Err(message) => {
            return crate::cli::usage_error("test", &message);
        }
    };
    // `--failed` reads what the previous run left under the package's `target` directory, so it needs a package.
    let record_path = failed_record_path(&workspace, args);
    if args.failed && record_path.is_none() {
        return crate::cli::usage_error(
            "test",
            "`--failed` needs a package directory to keep its record in, not a single file",
        );
    }
    let previous = record_path.as_deref().and_then(FailedRecord::load);

    // One temporary directory holds every test binary and every doc test's package. Each package is compiled as
    // its own entry package, so its tests see their own package's private items and are checked with their own
    // `main` rules.
    let binaries = match TempDir::new() {
        Ok(dir) => dir,
        Err(e) => {
            eprintln!("error: cannot create a temporary directory: {e}");
            return ExitCode::from(2);
        }
    };
    let options = CompileOptions {
        profile: args.profile.clone(),
        debug: args.debug,
        profile_alloc: false,
        profile_cpu: false,
        strip: args.strip,
        lto: args.lto,
        pgo_generate: args.pgo_generate,
        pgo_use: args.pgo_use.as_deref(),
        emit_ir: args.emit_ir.as_deref(),
        emit: None,
        check_only: false,
        incremental: true,
        link_libs: &args.link_libs,
        mode: EntryMode::Test,
        diagnostics: &args.diagnostics,
        const_steps: args.const_steps,
        emit_deps: None,
        report_clean: false,
        run_build_scripts: true,
        locked: args.locked,
        features: args.features.clone(),
        offline: args.offline,
        jobs: crate::jobs_or_default(args.jobs),
        sanitize: args.sanitize,
        fuzz_target: None,
        verbose: false,
    };
    // `--doc` runs only the doc tests, so no `test` block is compiled.
    let mut compiled = Vec::new();
    if !args.doc_only {
        for &index in &selected {
            let package = &workspace.packages[index];
            let target = package_target(&workspace, args, index);
            let exe = binaries.path.join(&package.name).with_extension(crate::platform::exe_extension());
            match compile(&target, &binaries.path, Some(&exe), &options) {
                Ok(built) => {
                    let replays = if args.fuzz_replay {
                        let root = crate::fuzz_runner::fuzz_root(&target, package.dir.as_deref());
                        built
                            .fuzzes
                            .into_iter()
                            .zip(built.fuzz_sites)
                            .map(|(fuzz, site)| {
                                let inputs = saved_inputs(&crate::fuzz_runner::dirs(&root, &fuzz.name).artifacts);
                                (fuzz, site, inputs)
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };
                    compiled.push(CompiledPackage {
                        name: package.name.clone(),
                        exe,
                        tests: built.tests,
                        sites: built.test_sites,
                        hooks: built.test_hooks,
                        replays,
                    })
                }
                Err(code) => return code,
            }
            // Discover and compile integration tests under `tests/` (issue #349); `--lib` runs only the
            // library's own tests, so they are skipped here (BT11).
            if !args.lib_only
                && let Some(ref pkg_dir) = package.dir
            {
                let stage_root = binaries.path.join("targets");
                for int_test in crate::targets::discover(pkg_dir, crate::targets::TargetKind::Test) {
                    let staged = match crate::targets::stage_wrapper(pkg_dir, &int_test, &stage_root) {
                        Ok(dir) => dir,
                        Err(msg) => {
                            eprintln!("error: {msg}");
                            return ExitCode::from(1);
                        }
                    };
                    let int_exe = binaries
                        .path
                        .join(format!("{}_test_{}", package.name, int_test.name))
                        .with_extension(crate::platform::exe_extension());
                    match compile(&staged, &binaries.path, Some(&int_exe), &options) {
                        Ok(built) => compiled.push(CompiledPackage {
                            name: format!("{}::tests::{}", package.name, int_test.name),
                            exe: int_exe,
                            tests: built.tests,
                            sites: built.test_sites,
                            hooks: built.test_hooks,
                            replays: Vec::new(),
                        }),
                        Err(code) => return code,
                    }
                }
            }
        }
    }

    // The doc tests of the selected packages, read from their doc comments: they run together with the `test`
    // blocks, or alone with `--doc`. `--lib` excludes them (BT11).
    let examples = if args.lib_only { Vec::new() } else { doc_tests::collect(&workspace, &selected) };
    let package_names: Vec<String> = selected.iter().map(|&index| workspace.packages[index].name.clone()).collect();
    let cases = merge_cases(
        discover(&compiled, selected.len() > 1),
        doc_tests::cases(&examples, selected.len() > 1),
        &package_names,
    );
    // Reject leftover `#[only]` focus annotations under `--ci` or `CI=true` (#1221).
    let in_ci = args.ci || std::env::var("CI").is_ok_and(|v| v == "true" || v == "1");
    if in_ci && cases.iter().any(|c| c.attrs.only) {
        eprintln!("error: `#[only]` focus annotation is not allowed under `--ci` / `CI=true`");
        return ExitCode::from(1);
    }
    let discovered: Vec<(String, String)> =
        cases.iter().map(|case| (case.package.clone(), case.local.clone())).collect();
    // `--failed` with no record at all has nothing to narrow by, so every test is selected.
    let narrowing = if args.failed { previous.as_ref() } else { None };
    if args.failed {
        match &previous {
            None => eprintln!("note: no record of a previous run was found; running every selected test"),
            Some(record) if record.is_empty() => eprintln!("note: the previous run had no failed tests"),
            Some(_) => {}
        }
    }
    // Apply `[test]` defaults from `carrot.toml` (#1221, #1227): default `exclude-tags`, `parallel`/`jobs`,
    // and warn on unknown tags when `[test] tags = [...]` is declared.
    let mut effective_args = args.clone();
    let mut declared_tags: Vec<String> = Vec::new();
    for &index in &selected {
        if let Some(dir) = workspace.packages[index].dir.as_deref()
            && let Ok(cfg) = package::test_config(dir)
        {
            for t in cfg.tags {
                if !declared_tags.contains(&t) {
                    declared_tags.push(t);
                }
            }
            for t in cfg.exclude_tags {
                if !effective_args.exclude_tags.contains(&t) {
                    effective_args.exclude_tags.push(t);
                }
            }
            if effective_args.jobs.is_none() && !effective_args.sequential {
                if cfg.parallel == Some(false) {
                    effective_args.sequential = true;
                    effective_args.jobs = Some(1);
                } else if let Some(j) = cfg.jobs {
                    effective_args.jobs = Some(j);
                }
            }
        }
    }
    if !declared_tags.is_empty() {
        let mut warned: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut check_tag = |tag: &str| {
            if !declared_tags.iter().any(|d| d == tag) && warned.insert(tag.to_string()) {
                if let Some(suggestion) = closest_tag(tag, &declared_tags) {
                    eprintln!("warning: unknown test tag `{tag}` (did you mean `{suggestion}`?)");
                } else {
                    eprintln!("warning: unknown test tag `{tag}` (not listed in `[test] tags`)");
                }
            }
        };
        for c in &cases {
            for t in &c.attrs.tags {
                check_tag(t);
            }
        }
        for t in &args.tags {
            check_tag(t);
        }
        for t in &args.exclude_tags {
            check_tag(t);
        }
    }
    let mut plan = select::plan_tests(&effective_args, cases, narrowing, default_timeout(&effective_args));
    if plan.tests.is_empty() && (!args.filters.is_empty() || !args.skip.is_empty() || !args.tags.is_empty()) {
        eprintln!("note: no test matches the filters");
    }

    if args.list {
        match args.format {
            TestFormat::Human => report::print_list_human(&plan),
            TestFormat::Json => report::print_list_json(&plan),
        }
        return ExitCode::SUCCESS;
    }

    let run_seed = args
        .seed
        .unwrap_or_else(|| SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos() as u64).unwrap_or(1));
    if args.seed.is_some() {
        eprintln!("note: test seed = {run_seed}");
    }

    let stream = (args.format == TestFormat::Json).then_some(report::Stream { verbose: args.verbose });
    if let Some(stream) = &stream {
        stream.suite_started(&plan, &package_names);
        for planned in plan.tests.iter().filter(|planned| planned.ignored) {
            stream.test_ignored(planned);
        }
    }
    // The outcomes a test has before any process runs: a doc test that failed to build, compile-time or runtime
    // `#[only_if]`/`#[skip_if]`/`--short` skips, or `#[should_not_compile]` tests.
    let mut prefilled: Vec<Option<Outcome>> = (0..plan.tests.len()).map(|_| None).collect();
    for (index, planned) in plan.tests.iter().enumerate() {
        if planned.ignored {
            continue;
        }
        if let Some(reason) = pre_skip_reason(args, &planned.case.attrs) {
            let outcome = Outcome { passed: true, skipped: Some(reason), ..Outcome::default() };
            if let Some(stream) = &stream {
                stream.test_finished(planned, &outcome);
            }
            prefilled[index] = Some(outcome);
            continue;
        }
        if let Some(snc) = &planned.case.attrs.should_not_compile {
            if let Some(stream) = &stream {
                stream.test_started(planned);
            }
            let outcome = check_should_not_compile(snc, &options);
            if let Some(stream) = &stream {
                stream.test_finished(planned, &outcome);
            }
            prefilled[index] = Some(outcome);
        }
    }
    let doc_indices: Vec<usize> = plan
        .tests
        .iter()
        .enumerate()
        .filter(|(i, planned)| !planned.ignored && prefilled[*i].is_none() && matches!(planned.case.run, Run::Doc(_)))
        .map(|(index, _)| index)
        .collect();
    if !doc_indices.is_empty() {
        let built =
            match doc_tests::build(&binaries.path, &doc_indices, &plan.tests, &options, args.jobs, stream.as_ref()) {
                Ok(built) => built,
                Err(code) => return code,
            };
        for (index, built) in built {
            match built {
                doc_tests::Built::Exe(exe) => plan.tests[index].case.run = Run::DocExe(exe),
                doc_tests::Built::Done(outcome) => prefilled[index] = Some(outcome),
            }
        }
    }
    let mut runnable: Vec<usize> = plan
        .tests
        .iter()
        .enumerate()
        .filter(|(i, planned)| {
            !planned.ignored
                && prefilled[*i].is_none()
                && matches!(planned.case.run, Run::Block { .. } | Run::DocExe(_) | Run::Replay { .. })
        })
        .map(|(index, _)| index)
        .collect();
    if let Some(opt_seed) = args.shuffle {
        let shuffle_seed = opt_seed.unwrap_or(run_seed);
        eprintln!("note: shuffling tests with seed {shuffle_seed}");
        shuffle_indices(&mut runnable, shuffle_seed);
    }
    let shared_dir = binaries.path.join("shared");
    let _ = std::fs::create_dir_all(&shared_dir);
    // Run `#[before_all]` hooks once per (package, module) scope that has runnable tests (#1231).
    let active_scopes: std::collections::HashSet<(String, String)> =
        runnable.iter().map(|&i| (plan.tests[i].case.package.clone(), plan.tests[i].case.module.clone())).collect();
    let mut failed_scopes: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    let mut ran_before_all_scopes: std::collections::HashSet<(String, String)> = std::collections::HashSet::new();
    for pkg in &compiled {
        for (h_idx, hook) in pkg.hooks.iter().enumerate() {
            if hook.kind != carrot_tir::TestHookKind::BeforeAll {
                continue;
            }
            let scope = (pkg.name.clone(), hook.module.clone());
            if !active_scopes.contains(&scope) || failed_scopes.contains(&scope) {
                continue;
            }
            ran_before_all_scopes.insert(scope.clone());
            if let Err(err) = run_hook_process(&pkg.exe, h_idx, &hook.name, &shared_dir) {
                eprintln!("error: #[before_all] `{}` failed:\n{err}", hook.name);
                failed_scopes.insert(scope);
            }
        }
    }
    if !failed_scopes.is_empty() {
        runnable.retain(|&i| {
            let scope = (plan.tests[i].case.package.clone(), plan.tests[i].case.module.clone());
            if failed_scopes.contains(&scope) {
                let outcome = Outcome {
                    passed: false,
                    not_run: true,
                    note: Some("#[before_all] hook failed".to_string()),
                    ..Outcome::default()
                };
                if let Some(stream) = &stream {
                    stream.test_finished(&plan.tests[i], &outcome);
                }
                prefilled[i] = Some(outcome);
                false
            } else {
                true
            }
        });
    }
    // A WASI runner gets access only to protocol outputs, not the directory containing modules to run.
    let capture_dir = if crate::platform::wasi() {
        let path = binaries.path.join("capture");
        if let Err(error) = std::fs::create_dir(&path) {
            eprintln!("error: cannot create test capture directory {}: {error}", path.display());
            return ExitCode::from(2);
        }
        path
    } else {
        binaries.path.clone()
    };
    let started = Instant::now();
    let outcomes = match execute(
        &effective_args,
        &plan,
        &runnable,
        effective_args.jobs,
        &capture_dir,
        &shared_dir,
        run_seed,
        stream.as_ref(),
        prefilled,
    ) {
        Ok(outcomes) => outcomes,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(2);
        }
    };
    // Always run `#[after_all]` hooks for scopes that had active tests or ran `#[before_all]` (#1231).
    let mut after_all_failed = false;
    for pkg in &compiled {
        for (h_idx, hook) in pkg.hooks.iter().enumerate() {
            if hook.kind != carrot_tir::TestHookKind::AfterAll {
                continue;
            }
            let scope = (pkg.name.clone(), hook.module.clone());
            if !active_scopes.contains(&scope) && !ran_before_all_scopes.contains(&scope) {
                continue;
            }
            if let Err(err) = run_hook_process(&pkg.exe, h_idx, &hook.name, &shared_dir) {
                eprintln!("error: #[after_all] `{}` failed:\n{err}", hook.name);
                after_all_failed = true;
            }
        }
    }
    // Snapshots are compared after every test has finished, so `--review` asks its questions in declaration order
    // and an accepted snapshot counts before the report is printed.
    let mut outcomes = outcomes;
    let settled = match snapshots::settle(&plan.tests, &mut outcomes, &capture_dir, args.snapshots) {
        Ok(settled) => settled,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(2);
        }
    };
    for updated in &settled.updated {
        eprintln!("note: updated {updated}");
    }
    let slow_ms = args.slow_ms.unwrap_or(DEFAULT_SLOW_MS);
    let summary = report::summarize(&plan, &outcomes, slow_ms, started.elapsed());
    // A snapshot file no test checked is stale, which only a run of every test of the selected packages can tell.
    let complete = args.filters.is_empty()
        && args.skip.is_empty()
        && !args.failed
        && args.shard.is_none()
        && !args.ignored_only
        && !args.doc_only
        && summary.ignored == 0
        && summary.failed == 0;
    if complete {
        let sources: Vec<PathBuf> = selected
            .iter()
            .flat_map(|&index| workspace.packages[index].modules.iter())
            .filter(|module| module.text.is_none())
            .map(|module| module.file.clone())
            .collect();
        for path in snapshots::stale(&sources, &settled.touched) {
            eprintln!("warning: stale snapshot {}: no test of this run checked it", path.display());
        }
    }
    match &stream {
        Some(stream) => stream.suite_finished(&plan, &summary),
        None => report::print_human(&plan, &outcomes, &summary, args.verbose),
    }

    let fail_flaky = args.fail_on_flaky && summary.flaky > 0;
    let fail_skip = args.fail_on_skip && summary.skipped > 0;
    let mut exit = if summary.failed == 0 && !fail_flaky && !fail_skip && !after_all_failed {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    };
    if let Some(path) = &args.junit
        && let Err(error) = report::write_junit(path, &plan, &outcomes, &summary, args.verbose)
    {
        eprintln!("error: {error}");
        exit = ExitCode::from(2);
    }
    if let Some(path) = &record_path {
        let ids = |wanted: bool| -> Vec<(String, String)> {
            plan.tests
                .iter()
                .zip(&outcomes)
                .filter(|(_, outcome)| {
                    outcome
                        .as_ref()
                        .is_some_and(|o| !o.flaky && !o.not_run && o.skipped.is_none() && o.passed == wanted)
                })
                .map(|(planned, _)| (planned.case.package.clone(), planned.case.local.clone()))
                .collect()
        };
        let record = FailedRecord::updated(previous.as_ref(), &package_names, &discovered, &ids(true), &ids(false));
        if let Err(e) = record.save(path) {
            eprintln!("warning: cannot write {}: {e}", path.display());
        }
    }
    exit
}

/// The per-test timeout that applies when a test has no `timeout(ms)` of its own.
fn default_timeout(args: &Args) -> Option<Duration> {
    match args.timeout_ms {
        Some(0) => None,
        Some(ms) => Some(Duration::from_millis(ms)),
        None => Some(Duration::from_millis(DEFAULT_TIMEOUT_MS)),
    }
}

/// Where `--failed` keeps its record: `<package>/target/carrot/<profile>/test-failed.txt`, next to the build-script
/// output. A single-file target has no package directory, so it keeps none.
fn failed_record_path(workspace: &Workspace, args: &Args) -> Option<PathBuf> {
    let dir = shared_dir(workspace, args)?;
    let profile = &args.profile.dir;
    Some(carrot_query::workspace::target_dir(&dir).join("carrot").join(profile).join("test-failed.txt"))
}

/// The packages a run loads: the build of the target, or, for a selection of workspace members (WS11), the members
/// together as the build's roots, so one report covers them and a package two members reach is loaded once.
pub(crate) fn load_selection(args: &Args, mode: EntryMode) -> Result<Workspace, String> {
    match &args.scope {
        workspace::Scope::Standalone => package::load_selected(&args.target, mode, &args.features),
        workspace::Scope::Members { members, .. } => {
            let dirs: Vec<PathBuf> = members.iter().map(|member| member.dir.clone()).collect();
            package::load_members(&dirs, mode, &args.features)
        }
    }
}

/// The directory a run keeps its shared outputs in (the failed-test record, the benchmark baselines): the workspace
/// root for a selection of members (WS11), otherwise the entry package's own directory, when it has one.
pub(crate) fn shared_dir(workspace: &Workspace, args: &Args) -> Option<PathBuf> {
    workspace::shared_root(&args.scope).or_else(|| workspace.packages[workspace.entry_package].dir.clone())
}

/// `carrot test --interpret` (`spec/test-runner.md`, IN1-IN6): checks each package and runs its `test` blocks in
/// the interpreter instead of compiling them. A test that needs C or the operating system is skipped, with the
/// reason; a test that trips one of the strict checks fails at the source line that tripped it.
fn run_interpreted(args: &Args) -> ExitCode {
    let workspace = match load_selection(args, EntryMode::Test) {
        Ok(workspace) => workspace,
        Err(message) => {
            eprintln!("error: {message}");
            return ExitCode::from(1);
        }
    };
    let selected = match select_packages(args, &workspace) {
        Ok(selected) => selected,
        Err(message) => return crate::cli::usage_error("test", &message),
    };
    let options = CompileOptions {
        profile: args.profile.clone(),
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
        incremental: true,
        link_libs: &[],
        mode: EntryMode::Test,
        diagnostics: &args.diagnostics,
        const_steps: args.const_steps,
        emit_deps: None,
        report_clean: false,
        run_build_scripts: true,
        locked: args.locked,
        features: args.features.clone(),
        offline: args.offline,
        jobs: 1,
        sanitize: Default::default(),
        fuzz_target: None,
        verbose: false,
    };
    let compile_options = CompileOptions { link_libs: args.link_libs.as_slice(), ..options };
    let interp_options = carrot_interp::Options {
        every_const: true,
        overflow_checks: args.profile.overflow_checks,
        debug_assertions: args.profile.debug_assertions,
        steps: args.const_steps.unwrap_or(carrot_interp::DEFAULT_STEPS),
    };
    let qualify = selected.len() > 1;
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut skipped = 0usize;
    for &index in &selected {
        let package_name = workspace.packages[index].name.clone();
        let target = package_target(&workspace, args, index);
        let front = match crate::front_end(&target, &compile_options, &crate::SourceOverrides::new()) {
            Ok(front) => front,
            Err(code) => return code,
        };
        if front.diags.has_errors() {
            crate::report_errors("test", &target, &front.diags, &front.sources, &args.diagnostics, None);
            return ExitCode::from(1);
        }
        let Some(program) = front.program else {
            eprintln!("error: {} produced no program", target.display());
            return ExitCode::from(1);
        };
        let site = |span: carrot_diag::Span| {
            let file = front.sources.get(span.file);
            (file.path.clone(), file.line_col(span.lo))
        };
        for test in &program.tests {
            let local =
                if test.module.is_empty() { test.name.clone() } else { format!("{}.{}", test.module, test.name) };
            let path = if qualify { format!("{package_name}::{local}") } else { local };
            let display = if qualify { format!("{package_name}::{}", test.name) } else { test.name.clone() };
            if !select::name_selected(args, &path) {
                continue;
            }
            if args.list {
                let suffix = if test.attrs.ignore { " [ignore]" } else { "" };
                println!("{path}{suffix}");
                continue;
            }
            if test.attrs.ignore && !args.include_ignored {
                skipped += 1;
                println!("SKIP {display} ([ignore])");
                continue;
            }
            match carrot_interp::interpret_test(&program, test.func, interp_options) {
                carrot_interp::Interpreted::Passed => {
                    passed += 1;
                    if args.verbose {
                        println!("PASS {display} (interpreted)");
                    }
                }
                carrot_interp::Interpreted::Skipped(reason) => {
                    skipped += 1;
                    println!("SKIP {display} ({reason})");
                }
                carrot_interp::Interpreted::Failed(message, span) => {
                    failed += 1;
                    let (file, (line, column)) = site(span);
                    println!("---- test \"{display}\" failed ----");
                    println!("{file}:{line}:{column}: {message}");
                    println!("FAIL {display}");
                }
            }
        }
    }
    if args.list {
        return ExitCode::SUCCESS;
    }
    let mut line = format!("test result: {passed} passed, {failed} failed");
    if skipped > 0 {
        line.push_str(&format!(", {skipped} skipped"));
    }
    println!("{line}");
    if failed > 0 { ExitCode::from(1) } else { ExitCode::SUCCESS }
}

/// Every test of the compiled packages, in build order and then declaration order. When more than one package runs,
/// names are qualified with the package.
fn discover(compiled: &[CompiledPackage], qualify: bool) -> Vec<TestCase> {
    let mut cases = Vec::new();
    for package in compiled {
        for (index, test) in package.tests.iter().enumerate() {
            let grouped_name = if test.groups.is_empty() {
                test.name.clone()
            } else {
                format!("{}::{}", test.groups.join("::"), test.name)
            };
            let local = if test.module.is_empty() {
                grouped_name.clone()
            } else if test.groups.is_empty() {
                format!("{}.{}", test.module, test.name)
            } else {
                format!("{}::{grouped_name}", test.module)
            };
            let (display, path) = if qualify {
                (format!("{}::{grouped_name}", package.name), format!("{}::{local}", package.name))
            } else {
                (grouped_name, local.clone())
            };
            let (file, line) = package.sites.get(index).map(|site| (site.file.clone(), site.line)).unwrap_or_default();
            cases.push(TestCase {
                package: package.name.clone(),
                module: test.module.clone(),
                groups: test.groups.clone(),
                name: test.name.clone(),
                local,
                display,
                path,
                file,
                line,
                run: Run::Block { exe: package.exe.clone(), index },
                attrs: Attrs::of_block(&test.attrs),
            });
        }
        // `--fuzz-replay`: one case per saved input of each fuzz target, named `fuzz <target>: <file>`. The
        // dispatcher numbers the fuzz targets after the tests.
        for (j, (fuzz, site, inputs)) in package.replays.iter().enumerate() {
            for input in inputs {
                let file_name = input.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                let name = format!("fuzz {}: {file_name}", fuzz.name);
                let local = if fuzz.module.is_empty() { name.clone() } else { format!("{}.{name}", fuzz.module) };
                let (display, path) = if qualify {
                    (format!("{}::{name}", package.name), format!("{}::{local}", package.name))
                } else {
                    (name.clone(), local.clone())
                };
                cases.push(TestCase {
                    package: package.name.clone(),
                    module: fuzz.module.clone(),
                    groups: Vec::new(),
                    name,
                    local,
                    display,
                    path,
                    file: site.file.clone(),
                    line: site.line,
                    run: Run::Replay { exe: package.exe.clone(), index: package.tests.len() + j, input: input.clone() },
                    attrs: Attrs::default(),
                });
            }
        }
    }
    cases
}

/// The saved inputs of one fuzz target, `fuzz/artifacts/<name>/`, in name order. Hidden files (an editor's or a
/// file manager's) are not inputs; a missing directory has none.
fn saved_inputs(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut inputs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .filter(|path| !path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.')))
        .collect();
    inputs.sort();
    // The test process runs in its own directory, so the input is named by an absolute path.
    inputs.into_iter().map(|path| std::path::absolute(&path).unwrap_or(path)).collect()
}

/// The tests of a run in report order: each selected package's `test` blocks and then its doc tests, package by
/// package. `blocks` and `docs` are each in package order already; this only interleaves the two lists.
fn merge_cases(blocks: Vec<TestCase>, docs: Vec<TestCase>, packages: &[String]) -> Vec<TestCase> {
    let mut blocks = blocks.into_iter().peekable();
    let mut docs = docs.into_iter().peekable();
    let mut cases = Vec::new();
    for package in packages {
        while blocks.peek().is_some_and(|case| &case.package == package) {
            cases.push(blocks.next().expect("peeked"));
        }
        while docs.peek().is_some_and(|case| &case.package == package) {
            cases.push(docs.next().expect("peeked"));
        }
    }
    cases.extend(blocks);
    cases.extend(docs);
    cases
}

/// The packages `-p`/`--workspace` select, in build order (the entry package first, then its dependencies). The
/// embedded standard library has no directory and is never selected.
pub(crate) fn select_packages(args: &Args, workspace: &Workspace) -> Result<Vec<usize>, String> {
    if let workspace::Scope::Members { members, .. } = &args.scope {
        // The members are the build's roots, loaded from their directories, in workspace order (WS6).
        return members
            .iter()
            .map(|member| {
                workspace
                    .packages
                    .iter()
                    .position(|package| package.dir.as_deref() == Some(member.dir.as_path()))
                    .ok_or_else(|| format!("member `{}` is not in this build", member.name))
            })
            .collect();
    }
    if !args.packages.is_empty() {
        let mut selected = Vec::new();
        for name in &args.packages {
            let index = workspace
                .packages
                .iter()
                .position(|package| &package.name == name)
                .ok_or_else(|| format!("no package named `{name}` in this build"))?;
            if index != workspace.entry_package && workspace.packages[index].dir.is_none() {
                return Err(format!("package `{name}` is embedded and cannot be tested"));
            }
            if !selected.contains(&index) {
                selected.push(index);
            }
        }
        selected.sort_unstable();
        Ok(selected)
    } else if args.workspace {
        Ok((0..workspace.packages.len())
            .filter(|&index| index == workspace.entry_package || workspace.packages[index].dir.is_some())
            .collect())
    } else {
        Ok(vec![workspace.entry_package])
    }
}

pub(crate) fn package_target(workspace: &Workspace, args: &Args, index: usize) -> PathBuf {
    // A member is built from its own directory: the target names the workspace, which may be a virtual root.
    if index == workspace.entry_package && !matches!(args.scope, workspace::Scope::Members { .. }) {
        args.target.clone()
    } else {
        workspace.packages[index].dir.clone().expect("a selected dependency package has a directory")
    }
}

/// Runs the runnable tests with `jobs` workers. The returned vector is indexed like `plan.tests`; an entry that
/// already has an outcome (a doc test decided without a process) keeps it, and ignored entries stay `None`. With a
/// JSON `stream`, each test's start and end are reported as it happens. An error means the runner itself failed (a
/// test binary could not be started).
/// Reader-writer resource & serial lock scheduler for concurrent test workers (#1221, #1227).
struct ResourceScheduler {
    state: Mutex<HashMap<String, i32>>, // > 0 = reader count, -1 = exclusive writer
    cv: Condvar,
}

impl ResourceScheduler {
    fn new() -> Self {
        Self { state: Mutex::new(HashMap::new()), cv: Condvar::new() }
    }

    fn locks_for(case: &TestCase) -> Vec<(String, bool)> {
        // `(resource_key, is_write)`
        let mut locks = Vec::new();
        match &case.attrs.serial {
            Some(s) if !s.within_module => locks.push(("__global_serial__".to_string(), true)),
            Some(_) => {
                locks.push(("__global_serial__".to_string(), false));
                locks.push((format!("__module::{}::{}", case.package, case.module), true));
            }
            None => locks.push(("__global_serial__".to_string(), false)),
        }
        for r in &case.attrs.resources {
            locks.push((format!("res::{}", r.name), !r.read));
        }
        locks
    }

    fn acquire(&self, locks: &[(String, bool)]) {
        let mut map = self.state.lock().unwrap();
        loop {
            let ok = locks.iter().all(|(k, write)| {
                let cur = map.get(k).copied().unwrap_or(0);
                if *write { cur == 0 } else { cur >= 0 }
            });
            if ok {
                for (k, write) in locks {
                    let entry = map.entry(k.clone()).or_insert(0);
                    if *write {
                        *entry = -1;
                    } else {
                        *entry += 1;
                    }
                }
                return;
            }
            map = self.cv.wait(map).unwrap();
        }
    }

    fn release(&self, locks: &[(String, bool)]) {
        let mut map = self.state.lock().unwrap();
        for (k, write) in locks {
            if let Some(entry) = map.get_mut(k) {
                if *write {
                    *entry = 0;
                } else {
                    *entry = (*entry - 1).max(0);
                }
            }
        }
        self.cv.notify_all();
    }
}

/// Checks pre-execution skip conditions (`compile_skip_reason`, `--short` + `#[long]`, `#[only_if]`, `#[skip_if]`, #1230).
fn pre_skip_reason(args: &Args, attrs: &Attrs) -> Option<String> {
    if let Some(reason) = &attrs.compile_skip_reason {
        return Some(reason.clone());
    }
    if args.short && attrs.long {
        return Some("skipped in --short mode".to_string());
    }
    for var in &attrs.only_if_env {
        if std::env::var_os(var).is_none() {
            return Some(format!("only_if(env: \"{var}\")"));
        }
    }
    for var in &attrs.skip_if_env {
        if std::env::var_os(var).is_some() {
            return Some(format!("skip_if(env: \"{var}\")"));
        }
    }
    for cmd in &attrs.only_if_command {
        if !command_on_path(cmd) {
            return Some(format!("only_if(command: \"{cmd}\")"));
        }
    }
    for cmd in &attrs.skip_if_command {
        if command_on_path(cmd) {
            return Some(format!("skip_if(command: \"{cmd}\")"));
        }
    }
    None
}

fn command_on_path(cmd: &str) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else { return false };
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(cmd);
        if candidate.is_file() {
            return true;
        }
        #[cfg(windows)]
        if dir.join(format!("{cmd}.exe")).is_file() {
            return true;
        }
    }
    false
}

/// Deterministic Fisher-Yates shuffle with SplitMix64 (#1227).
fn shuffle_indices(indices: &mut [usize], seed: u64) {
    let mut state = if seed == 0 { 0x9e3779b97f4a7c15 } else { seed };
    let mut next_u64 = || {
        state = state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    };
    for i in (1..indices.len()).rev() {
        let j = (next_u64() as usize) % (i + 1);
        indices.swap(i, j);
    }
}

#[allow(clippy::too_many_arguments)]
fn execute(
    args: &Args,
    plan: &Plan,
    runnable: &[usize],
    jobs: Option<usize>,
    capture_dir: &Path,
    shared_dir: &Path,
    run_seed: u64,
    stream: Option<&report::Stream>,
    prefilled: Vec<Option<Outcome>>,
) -> Result<Vec<Option<Outcome>>, String> {
    let outcomes: Vec<Option<Outcome>> = prefilled;
    if runnable.is_empty() {
        return Ok(outcomes);
    }
    let jobs = jobs.unwrap_or_else(default_jobs).min(runnable.len()).max(1);
    let next = AtomicUsize::new(0);
    let failures_seen = AtomicUsize::new(0);
    let scheduler = ResourceScheduler::new();
    let outcomes = Mutex::new(outcomes);
    let failure = Mutex::new(None::<String>);
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            scope.spawn(|| {
                loop {
                    let slot = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&plan_index) = runnable.get(slot) else { break };
                    let planned = &plan.tests[plan_index];
                    if let Some(limit) = args.fail_fast
                        && failures_seen.load(Ordering::Relaxed) >= limit
                    {
                        let outcome = Outcome { not_run: true, ..Outcome::default() };
                        if let Some(stream) = stream {
                            stream.test_finished(planned, &outcome);
                        }
                        outcomes.lock().unwrap()[plan_index] = Some(outcome);
                        continue;
                    }
                    let locks = ResourceScheduler::locks_for(&planned.case);
                    scheduler.acquire(&locks);
                    if let Some(stream) = stream {
                        stream.test_started(planned);
                    }
                    let res = run_with_policy(args, planned, capture_dir, shared_dir, run_seed, plan_index);
                    scheduler.release(&locks);
                    match res {
                        Ok(outcome) => {
                            if !outcome.passed && outcome.skipped.is_none() && !outcome.not_run {
                                failures_seen.fetch_add(1, Ordering::Relaxed);
                            }
                            if let Some(stream) = stream {
                                stream.test_finished(planned, &outcome);
                            }
                            outcomes.lock().unwrap()[plan_index] = Some(outcome);
                        }
                        Err(error) => {
                            *failure.lock().unwrap() = Some(error);
                            break;
                        }
                    }
                }
            });
        }
    });
    if let Some(error) = failure.into_inner().unwrap() {
        return Err(error);
    }
    Ok(outcomes.into_inner().unwrap())
}

/// Applies `--repeat`, `--repeat-until-fail`, and `#[retries(n)]` around `run_one` (#1222).
fn run_with_policy(
    args: &Args,
    planned: &Planned,
    capture_dir: &Path,
    shared_dir: &Path,
    run_seed: u64,
    slot: usize,
) -> Result<Outcome, String> {
    if let Some(repeat) = args.repeat {
        let mut fails = 0usize;
        let mut last_fail: Option<Outcome> = None;
        let mut last_ok: Option<Outcome> = None;
        let mut total_dur = Duration::ZERO;
        let mut ran = 0usize;
        for attempt in 0..repeat {
            ran += 1;
            let out = run_one(args, planned, capture_dir, shared_dir, run_seed.wrapping_add(attempt as u64), slot)?;
            total_dur += out.duration;
            if !out.passed && out.skipped.is_none() {
                fails += 1;
                last_fail = Some(out);
                if args.repeat_until_fail {
                    break;
                }
            } else {
                last_ok = Some(out);
            }
        }
        if let Some(mut fail) = last_fail {
            fail.duration = total_dur;
            fail.repeat_summary = Some(format!("{fails}/{ran} failed"));
            return Ok(fail);
        }
        let mut ok = last_ok.unwrap_or_default();
        ok.duration = total_dur;
        return Ok(ok);
    }
    // `--explore N` on `#[deterministic]` tests runs N seeds to search for a failing interleaving (#1224).
    if let Some(explore_n) = args.explore
        && planned.case.attrs.deterministic_seed.is_some()
    {
        let mut total_dur = Duration::ZERO;
        let mut last_ok = Outcome { passed: true, ..Outcome::default() };
        for s in 0..explore_n {
            let seed = run_seed.wrapping_add(s as u64);
            let out = run_one(args, planned, capture_dir, shared_dir, seed, slot)?;
            total_dur += out.duration;
            if !out.passed && out.skipped.is_none() {
                let mut fail = out;
                fail.duration = total_dur;
                let note = format!(
                    "failed under --explore on seed {seed}{}",
                    fail.note.as_deref().map(|n| format!(": {n}")).unwrap_or_default()
                );
                fail.note = Some(note);
                return Ok(fail);
            }
            last_ok = out;
        }
        last_ok.duration = total_dur;
        return Ok(last_ok);
    }
    let max_retries = if args.no_retries { 0 } else { planned.case.attrs.retries };
    let first = run_one(args, planned, capture_dir, shared_dir, run_seed, slot)?;
    if first.passed || first.skipped.is_some() || max_retries == 0 {
        return Ok(first);
    }
    let mut total_dur = first.duration;
    let mut last = first;
    for attempt in 1..=max_retries {
        let next = run_one(args, planned, capture_dir, shared_dir, run_seed.wrapping_add(attempt), slot)?;
        total_dur += next.duration;
        if next.passed && next.skipped.is_none() {
            let mut flaky = next;
            flaky.flaky = true;
            flaky.duration = total_dur;
            return Ok(flaky);
        }
        last = next;
    }
    last.duration = total_dur;
    Ok(last)
}

fn default_jobs() -> usize {
    std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)
}

/// Runs one test process in a fresh directory with a clean environment and captures its output.
fn run_one(
    args: &Args,
    planned: &Planned,
    capture_dir: &Path,
    shared_dir: &Path,
    run_seed: u64,
    slot: usize,
) -> Result<Outcome, String> {
    let Planned { case, timeout, .. } = planned;
    let TestCase { display, attrs, run, .. } = case;
    // A doc test's process takes no dispatcher index: the program is the test.
    let (exe, argument) = match run {
        Run::Block { exe, index } => (exe, Some(index.to_string())),
        Run::Replay { exe, index, .. } => (exe, Some(index.to_string())),
        Run::DocExe(exe) => (exe, None),
        Run::Doc(_) => unreachable!("the doc build decided or compiled every planned doc test"),
    };
    let work = TempDir::new().map_err(|e| format!("cannot create a temporary directory: {e}"))?;
    let stdout_path = capture_dir.join(format!("capture-{slot}.out"));
    let stderr_path = capture_dir.join(format!("capture-{slot}.err"));
    let soft_path = capture_dir.join(format!("soft-{slot}.txt"));
    let skip_path = capture_dir.join(format!("skip-{slot}.txt"));
    let subtests_path = capture_dir.join(format!("subtests-{slot}.txt"));
    let _ = std::fs::remove_file(&soft_path);
    let _ = std::fs::remove_file(&skip_path);
    let _ = std::fs::remove_file(&subtests_path);
    let stdout_file =
        std::fs::File::create(&stdout_path).map_err(|e| format!("cannot create {}: {e}", stdout_path.display()))?;
    let stderr_file =
        std::fs::File::create(&stderr_path).map_err(|e| format!("cannot create {}: {e}", stderr_path.display()))?;
    let mut command = if crate::platform::browser() { crate::browser_wasm::program(exe)? } else { Command::new(exe) };
    isolate(&mut command, &work.path, display);
    if matches!(run, Run::Block { .. }) {
        command.env("CARROT_SNAPSHOTS", snapshots::record_path(capture_dir, slot));
        command.env("CARROT_SOFT_FAILURES", &soft_path);
        command.env("CARROT_TEST_SKIP", &skip_path);
        command.env("CARROT_SUBTESTS", &subtests_path);
        command.env("CARROT_TEST_SEED", run_seed.to_string());
        command.env("CARROT_TEST_SHARED", shared_dir);
        if args.short {
            command.env("CARROT_TEST_SHORT", "1");
        }
        if args.update_golden || std::env::var_os("CARROT_UPDATE").is_some() {
            command.env("CARROT_UPDATE", "1");
        }
        for var in &attrs.pass_env {
            if let Some(val) = std::env::var_os(var) {
                command.env(var, val);
            }
        }
    }
    if crate::platform::wasi() {
        let cache = shared_dir.with_file_name("wasmtime-host-cache");
        command = crate::wasm::test(exe, &work.path, &[&work.path, capture_dir, shared_dir], &cache, &command)?;
    }
    command
        .current_dir(&work.path)
        .stdin(Stdio::null())
        .stdout(Stdio::from(stdout_file))
        .stderr(Stdio::from(stderr_file));
    if let Some(argument) = argument {
        command.arg(argument);
    }
    if let Run::Replay { input, .. } = run {
        command.arg(input);
    }
    let start = Instant::now();
    let mut child = command.spawn().map_err(|e| format!("cannot run {}: {e}", exe.display()))?;
    let mut timed_out_after = None;
    let status = match *timeout {
        None => child.wait().map_err(|e| format!("cannot wait for {}: {e}", exe.display()))?,
        Some(limit) => loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(e) => return Err(format!("cannot wait for {}: {e}", exe.display())),
            }
            if start.elapsed() >= limit {
                timed_out_after = Some(limit.as_millis());
                let _ = child.kill();
                break child.wait().map_err(|e| format!("cannot wait for {}: {e}", exe.display()))?;
            }
            std::thread::sleep(POLL_INTERVAL);
        },
    };
    let duration = start.elapsed();
    let stdout = std::fs::read(&stdout_path).unwrap_or_default();
    let mut stderr = std::fs::read(&stderr_path).unwrap_or_default();
    // Runtime skip via `skip(...)` / `t.skip(...)` / `assume(...)` exits with code 10 (#1230).
    if timed_out_after.is_none() && status.code() == Some(10) && skip_path.exists() {
        let reason = std::fs::read_to_string(&skip_path).unwrap_or_else(|_| "skipped".to_string());
        return Ok(Outcome { passed: true, stdout, stderr, duration, skipped: Some(reason), ..Outcome::default() });
    }
    let mut note = match timed_out_after {
        Some(ms) => Some(format!("timed out after {ms} ms")),
        None => match run {
            Run::Block { .. } => verdict(ending(&status), attrs, &String::from_utf8_lossy(&stderr)).err(),
            Run::DocExe(_) => doc_verdict(
                ending(&status),
                attrs,
                &stdout,
                &mut stderr,
                args.update_golden,
                &planned.case.file,
                planned.case.line,
            )
            .err(),
            Run::Replay { input, .. } => replay_verdict(&status, input).err(),
            Run::Doc(_) => unreachable!("the doc build decided every planned doc test"),
        },
    };
    // Parse dynamic subtests from `CARROT_SUBTESTS` (#1229); detect any subtest that started without finishing (panic).
    let subtests = parse_subtests_file(&subtests_path);
    if subtests.iter().any(|s| !s.passed && s.message.contains("panicked")) && note.is_none() {
        note = Some("a subtest panicked".to_string());
    }
    // Soft assertions (#1218): if any `check` / `check_eq` recorded failures, append them and fail the test.
    if let Ok(soft) = std::fs::read_to_string(&soft_path)
        && !soft.trim().is_empty()
    {
        if !stderr.is_empty() && !stderr.ends_with(b"\n") {
            stderr.push(b'\n');
        }
        stderr.extend_from_slice(soft.as_bytes());
        if note.is_none() {
            let count = soft.lines().count();
            note = Some(format!("{count} soft assertion(s) failed"));
        }
    }
    Ok(Outcome { passed: note.is_none(), stdout, stderr, note, duration, subtests, ..Outcome::default() })
}

/// Whether a fuzz replay passed: the target must finish on the input (FZ6). A panic or a sanitizer report is the
/// failure the input was saved for; status 4 is the dispatcher's "cannot read the input".
fn replay_verdict(status: &std::process::ExitStatus, input: &Path) -> Result<(), String> {
    match status.code() {
        Some(0) => Ok(()),
        Some(4) => Err(format!("cannot read the saved input {}", input.display())),
        _ => Err(format!("the fuzz target still fails on {}", input.display())),
    }
}

/// Whether a doc test's ending satisfies its attributes: the example must exit 0, or abort when it is
/// `should_panic`, and match any `// Output:` or `// Unordered output:` comment (#1235).
#[allow(clippy::too_many_arguments)]
fn doc_verdict(
    ending: Ending,
    attrs: &Attrs,
    stdout: &[u8],
    stderr: &mut Vec<u8>,
    update_golden: bool,
    source_file: &str,
    source_line: u32,
) -> Result<(), String> {
    if attrs.should_panic {
        return match ending {
            Ending::Abnormal => Ok(()),
            Ending::Success => Err("expected the example to panic, but it passed".to_string()),
            Ending::ReturnedError => Err("expected a panic abort, but the example exited with status 1".to_string()),
        };
    }
    match ending {
        Ending::Success => {
            if let Some((expected, unordered)) = &attrs.expected_output {
                let actual_raw = String::from_utf8_lossy(stdout).replace("\r\n", "\n");
                let mut actual_lines: Vec<&str> = actual_raw.split('\n').map(|l| l.trim_end()).collect();
                while actual_lines.last().is_some_and(|l| l.is_empty()) {
                    actual_lines.pop();
                }
                let mut expected_lines: Vec<&str> = expected.split('\n').map(|l| l.trim_end()).collect();
                while expected_lines.last().is_some_and(|l| l.is_empty()) {
                    expected_lines.pop();
                }
                let matches = if *unordered {
                    let mut a = actual_lines.clone();
                    let mut e = expected_lines.clone();
                    a.sort_unstable();
                    e.sort_unstable();
                    a == e
                } else {
                    actual_lines == expected_lines
                };
                if !matches {
                    if update_golden && update_doc_output_in_file(source_file, source_line, *unordered, &actual_lines) {
                        eprintln!("note: updated doc output in {source_file}:{source_line}");
                        return Ok(());
                    }
                    let diff = format!(
                        "expected output:\n{}\nactual output:\n{}\n",
                        expected_lines.join("\n"),
                        actual_lines.join("\n")
                    );
                    stderr.extend_from_slice(diff.as_bytes());
                    return Err("doc test output did not match".to_string());
                }
            }
            Ok(())
        }
        // The output (a panic message) is the explanation.
        Ending::ReturnedError | Ending::Abnormal => Err(String::new()),
    }
}

/// Rewrites the `/// // Output:` (or `/// // Unordered output:`) lines inside a doc comment near `source_line`
/// when `carrot test --update-golden` is passed (#1235).
fn update_doc_output_in_file(path: &str, start_line: u32, unordered: bool, actual_lines: &[&str]) -> bool {
    let Ok(text) = std::fs::read_to_string(path) else {
        return false;
    };
    let eol = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.lines().collect();
    let header = if unordered { "// Unordered output:" } else { "// Output:" };
    let search_from = (start_line as usize).saturating_sub(1).min(lines.len());
    let mut header_idx = None;
    for (idx, line) in lines.iter().enumerate().skip(search_from) {
        let trimmed = line.trim_start();
        if !trimmed.starts_with("///") && !trimmed.starts_with("//!") {
            break;
        }
        let body = trimmed.trim_start_matches("///").trim_start_matches("//!").trim();
        if body.eq_ignore_ascii_case(header) {
            header_idx = Some(idx);
            break;
        }
    }
    let Some(h_idx) = header_idx else {
        return false;
    };
    // Detect the comment prefix (indentation + `/// ` or `//! `).
    let raw_header = lines[h_idx];
    let prefix = if let Some(pos) = raw_header.find("///") {
        format!("{}/// ", &raw_header[..pos])
    } else if let Some(pos) = raw_header.find("//!") {
        format!("{}//! ", &raw_header[..pos])
    } else {
        return false;
    };
    // Find where the old output lines end (at the closing ``` or end of doc comment).
    let mut end_idx = h_idx + 1;
    while end_idx < lines.len() {
        let trimmed = lines[end_idx].trim_start();
        if !trimmed.starts_with("///") && !trimmed.starts_with("//!") {
            break;
        }
        let body = trimmed.trim_start_matches("///").trim_start_matches("//!").trim();
        if body.starts_with("```") {
            break;
        }
        end_idx += 1;
    }
    let mut rebuilt: Vec<String> = Vec::with_capacity(lines.len() + actual_lines.len());
    for line in &lines[..=h_idx] {
        rebuilt.push((*line).to_string());
    }
    for out_line in actual_lines {
        if out_line.is_empty() {
            rebuilt.push(format!("{prefix}//"));
        } else {
            rebuilt.push(format!("{prefix}// {out_line}"));
        }
    }
    for line in &lines[end_idx..] {
        rebuilt.push((*line).to_string());
    }
    let mut out = rebuilt.join(eol);
    if text.ends_with('\n') {
        out.push_str(eol);
    }
    std::fs::write(path, out).is_ok()
}

/// Runs a `#[before_all]` or `#[after_all]` hook in its own process via negative dispatcher index `-(idx + 1)` (#1231).
fn run_hook_process(exe: &Path, hook_idx: usize, name: &str, shared_dir: &Path) -> Result<(), String> {
    let mut cmd = if crate::platform::browser() { crate::browser_wasm::program(exe)? } else { Command::new(exe) };
    cmd.env("CARROT_TEST_SHARED", shared_dir);
    let work = if crate::platform::wasi() {
        let work = TempDir::new().map_err(|error| format!("cannot create hook working directory: {error}"))?;
        let cache = shared_dir.with_file_name("wasmtime-host-cache");
        cmd = crate::wasm::test(exe, &work.path, &[shared_dir], &cache, &cmd)?;
        Some(work)
    } else {
        None
    };
    cmd.arg((-(hook_idx as i32 + 1)).to_string());
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let output = cmd.output().map_err(|e| format!("cannot run hook `{name}`: {e}"))?;
    drop(work);
    if output.status.success() {
        Ok(())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let msg = if !stderr.trim().is_empty() {
            stderr.trim().to_string()
        } else if !stdout.trim().is_empty() {
            stdout.trim().to_string()
        } else {
            format!("exited with status {}", output.status)
        };
        Err(msg)
    }
}

/// Parses `CARROT_SUBTESTS` (`event\tname\tmessage` lines) and detects any subtest that panicked (#1229).
fn parse_subtests_file(path: &Path) -> Vec<SubtestOutcome> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    let mut started: Vec<String> = Vec::new();
    let mut finished: HashMap<String, (bool, String)> = HashMap::new();
    for line in content.lines() {
        let mut parts = line.splitn(3, '\t');
        let Some(event) = parts.next() else { continue };
        let Some(name) = parts.next() else { continue };
        let msg = parts.next().unwrap_or("").replace("\\n", "\n");
        match event {
            "start" => {
                if !started.iter().any(|s| s == name) {
                    started.push(name.to_string());
                }
            }
            "pass" => {
                finished.insert(name.to_string(), (true, msg));
            }
            "fail" => {
                finished.insert(name.to_string(), (false, msg));
            }
            _ => {}
        }
    }
    started
        .into_iter()
        .map(|name| match finished.remove(&name) {
            Some((passed, message)) => SubtestOutcome { name, passed, message },
            None => SubtestOutcome { name, passed: false, message: "panicked during subtest".to_string() },
        })
        .collect()
}

/// Checks a `#[should_not_compile]` test independently using the compiler front end so its errors never break
/// the rest of the package (#1225).
fn check_should_not_compile(snc: &carrot_tir::ShouldNotCompile, options: &CompileOptions) -> Outcome {
    let start = Instant::now();
    let Ok(tmp) = TempDir::new() else {
        return Outcome {
            passed: false,
            note: Some("cannot create temp dir for should_not_compile check".to_string()),
            duration: start.elapsed(),
            ..Outcome::default()
        };
    };
    let check_file = tmp.path.join("snc_check.ct");
    // Build a standalone source containing non-test declarations from the module plus the body under test.
    let mut preamble = String::new();
    if let Ok(orig) = std::fs::read_to_string(&snc.module_file) {
        // Keep `use`, `struct`, `enum`, `fn`, `interface`, `const`, `type`, `annotation` lines outside `test` blocks.
        let mut in_test = false;
        let mut depth = 0i32;
        for line in orig.lines() {
            let trimmed = line.trim();
            if !in_test && (trimmed.starts_with("test \"") || trimmed.starts_with("group \"")) {
                in_test = true;
                depth = 0;
            }
            if in_test {
                for ch in line.chars() {
                    if ch == '{' {
                        depth += 1;
                    } else if ch == '}' {
                        depth -= 1;
                        if depth <= 0 {
                            in_test = false;
                        }
                    }
                }
                continue;
            }
            if trimmed.starts_with("#[should_not_compile") {
                continue;
            }
            preamble.push_str(line);
            preamble.push('\n');
        }
    }
    let body = if snc.body_source.trim().is_empty() { "{}".to_string() } else { snc.body_source.clone() };
    let source = format!("{preamble}\nfn main() {body}\n");
    if std::fs::write(&check_file, &source).is_err() {
        return Outcome {
            passed: false,
            note: Some("cannot write temp file for should_not_compile check".to_string()),
            duration: start.elapsed(),
            ..Outcome::default()
        };
    }
    match crate::front_end_diagnostics(&check_file, EntryMode::Build, options) {
        Ok(()) => Outcome {
            passed: false,
            note: Some("expected the test not to compile, but it compiled".to_string()),
            duration: start.elapsed(),
            ..Outcome::default()
        },
        Err((codes, rendered)) => {
            let code_ok = snc.code.as_ref().is_none_or(|c| codes.iter().any(|got| got == c));
            let msg_ok = snc.message.as_ref().is_none_or(|m| rendered.contains(m));
            if code_ok && msg_ok {
                Outcome { passed: true, stderr: rendered.into_bytes(), duration: start.elapsed(), ..Outcome::default() }
            } else {
                let mut reason = String::new();
                if let Some(expected) = &snc.code
                    && !code_ok
                {
                    reason = format!("expected error `{expected}`, but got {:?}", codes);
                } else if let Some(msg) = &snc.message
                    && !msg_ok
                {
                    reason = format!("expected diagnostic containing `{msg}`");
                }
                Outcome {
                    passed: false,
                    stderr: rendered.into_bytes(),
                    note: Some(reason),
                    duration: start.elapsed(),
                    ..Outcome::default()
                }
            }
        }
    }
}

/// A test process starts with an empty environment. `PATH` stays so `process.run` can find commands; the temporary
/// directory variables point at the test's own directory, so a program that creates temporary files cleans them up
/// with it. On Windows the variables the C runtime needs to start are kept. `CARROT_TEST` names the running test.
fn isolate(command: &mut Command, workdir: &Path, display: &str) {
    command.env_clear();
    for (name, value) in isolation_env(workdir, "CARROT_TEST", display) {
        command.env(name, value);
    }
}

/// A bench or test process starts with an empty environment plus these variables (`name` is `CARROT_TEST` for a
/// test and `CARROT_BENCH` for a bench).
pub(crate) fn isolation_env(
    workdir: &Path,
    name: &'static str,
    display: &str,
) -> Vec<(&'static str, std::ffi::OsString)> {
    let mut vars = vec![
        ("TMPDIR", workdir.as_os_str().to_owned()),
        ("TMP", workdir.as_os_str().to_owned()),
        ("TEMP", workdir.as_os_str().to_owned()),
        (name, std::ffi::OsString::from(display)),
    ];
    if let Some(path) = std::env::var_os("PATH") {
        vars.push(("PATH", path));
    }
    #[cfg(windows)]
    for name in [
        "SystemRoot",
        "SystemDrive",
        "windir",
        "ComSpec",
        "PATHEXT",
        "NUMBER_OF_PROCESSORS",
        "PROCESSOR_ARCHITECTURE",
        "OS",
    ] {
        if let Some(value) = std::env::var_os(name) {
            vars.push((name, value));
        }
    }
    vars
}

/// Whether the test's ending satisfies its attributes. A doc test has its own verdict (`doc_verdict`): it is an
/// ordinary program, so no dispatcher exit status applies.
fn verdict(ending: Ending, attrs: &Attrs, stderr: &str) -> Result<(), String> {
    if attrs.should_panic {
        return match ending {
            Ending::Abnormal => match &attrs.should_panic_message {
                Some(message) if !stderr.contains(message) => {
                    Err(format!("the expected panic message `{message}` was not printed to stderr"))
                }
                _ => Ok(()),
            },
            Ending::Success => Err("expected the test to panic, but it passed".to_string()),
            Ending::ReturnedError => Err("expected a panic abort, but the test returned an error".to_string()),
        };
    }
    if attrs.should_fail {
        return match ending {
            Ending::ReturnedError => Ok(()),
            Ending::Success => Err("expected the test to fail, but it passed".to_string()),
            Ending::Abnormal => Err("expected a returned error, but the test aborted".to_string()),
        };
    }
    match ending {
        Ending::Success => Ok(()),
        // The output (a panic message, or nothing for a returned `Err`) is the explanation.
        Ending::ReturnedError | Ending::Abnormal => Err(String::new()),
    }
}

/// Returns the closest declared tag (edit distance <= 2) for typo warnings (#1221).
fn closest_tag<'a>(tag: &str, declared: &'a [String]) -> Option<&'a str> {
    let mut best: Option<(&str, usize)> = None;
    for cand in declared {
        let d = edit_distance(tag, cand);
        if d <= 2 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((cand.as_str(), d));
        }
    }
    best.map(|(s, _)| s)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0usize; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::package::PackageFiles;

    fn args(target: &str) -> Args {
        Args { command: "test".to_string(), target: PathBuf::from(target), ..Args::default() }
    }

    fn package(name: &str, dir: Option<&str>) -> PackageFiles {
        PackageFiles {
            name: name.to_string(),
            dir: dir.map(PathBuf::from),
            modules: Vec::new(),
            deps: Vec::new(),
            build_allow: Vec::new(),
            link_libs: Vec::new(),
            lib: Vec::new(),
            lint: Vec::new(),
            rust: Default::default(),
            edition: Default::default(),
            root_module: None,
        }
    }

    fn workspace(entry: usize, packages: Vec<PackageFiles>) -> Workspace {
        Workspace { packages, entry_package: entry, entry_module: 0, stem: "entry".to_string() }
    }

    fn attrs() -> Attrs {
        Attrs::default()
    }

    #[test]
    fn default_selection_is_the_entry_package() {
        let ws = workspace(0, vec![package("app", Some("app")), package("lib", Some("lib")), package("std", None)]);
        assert_eq!(select_packages(&args("app"), &ws).unwrap(), vec![0]);
    }

    #[test]
    fn workspace_selection_keeps_packages_on_disk() {
        let ws = workspace(0, vec![package("app", Some("app")), package("lib", Some("lib")), package("std", None)]);
        let mut args = args("app");
        args.workspace = true;
        assert_eq!(select_packages(&args, &ws).unwrap(), vec![0, 1]);
    }

    #[test]
    fn named_packages_are_checked() {
        let ws = workspace(0, vec![package("app", Some("app")), package("lib", Some("lib")), package("std", None)]);
        let mut args = args("app");
        args.packages = vec!["lib".to_string(), "lib".to_string()];
        assert_eq!(select_packages(&args, &ws).unwrap(), vec![1]);

        let mut missing = args.clone();
        missing.packages = vec!["nope".to_string()];
        assert!(select_packages(&missing, &ws).unwrap_err().contains("no package named `nope`"));

        let mut embedded = args.clone();
        embedded.packages = vec!["std".to_string()];
        assert!(select_packages(&embedded, &ws).unwrap_err().contains("embedded"));
    }

    #[test]
    fn endings_follow_the_dispatcher_exit_codes() {
        assert_eq!(ending_of(Some(0)), Ending::Success);
        assert_eq!(ending_of(Some(1)), Ending::ReturnedError);
        assert_eq!(ending_of(Some(2)), Ending::Abnormal);
        assert_eq!(ending_of(None), Ending::Abnormal);
    }

    #[test]
    fn should_panic_requires_an_abort_and_the_message() {
        let mut with_message = attrs();
        with_message.should_panic = true;
        with_message.should_panic_message = Some("boom".to_string());
        assert!(verdict(Ending::Abnormal, &with_message, "panic: boom\n").is_ok());
        assert!(verdict(Ending::Abnormal, &with_message, "panic: other\n").is_err());
        assert!(verdict(Ending::Success, &with_message, "").is_err());
        assert!(verdict(Ending::ReturnedError, &with_message, "").is_err());

        let mut plain = attrs();
        plain.should_panic = true;
        assert!(verdict(Ending::Abnormal, &plain, "").is_ok());
    }

    #[test]
    fn should_fail_requires_a_returned_error() {
        let mut fail = attrs();
        fail.should_fail = true;
        assert!(verdict(Ending::ReturnedError, &fail, "").is_ok());
        assert!(verdict(Ending::Success, &fail, "").is_err());
        assert!(verdict(Ending::Abnormal, &fail, "").is_err());
    }

    #[test]
    fn a_normal_test_passes_only_on_success() {
        assert!(verdict(Ending::Success, &attrs(), "").is_ok());
        assert_eq!(verdict(Ending::ReturnedError, &attrs(), ""), Err(String::new()));
        assert_eq!(verdict(Ending::Abnormal, &attrs(), ""), Err(String::new()));
    }

    #[test]
    fn a_doc_test_passes_on_a_clean_exit_and_panics_only_when_asked() {
        // A doc test is an ordinary program: exit 0 is the only success, and a returned error is a failure.
        let mut err = Vec::new();
        assert!(doc_verdict(Ending::Success, &attrs(), b"", &mut err, false, "", 0).is_ok());
        assert_eq!(doc_verdict(Ending::ReturnedError, &attrs(), b"", &mut err, false, "", 0), Err(String::new()));
        assert_eq!(doc_verdict(Ending::Abnormal, &attrs(), b"", &mut err, false, "", 0), Err(String::new()));
        // `should_panic` needs the abort; the exit status a dispatcher would give means nothing here.
        let mut panics = attrs();
        panics.should_panic = true;
        assert!(doc_verdict(Ending::Abnormal, &panics, b"", &mut err, false, "", 0).is_ok());
        assert_eq!(
            doc_verdict(Ending::Success, &panics, b"", &mut err, false, "", 0),
            Err("expected the example to panic, but it passed".to_string())
        );
        assert_eq!(
            doc_verdict(Ending::ReturnedError, &panics, b"", &mut err, false, "", 0),
            Err("expected a panic abort, but the example exited with status 1".to_string())
        );
    }

    #[test]
    fn isolation_keeps_only_the_defined_variables() {
        let workdir = Path::new("/tmp/carrot-test-dir");
        let vars = isolation_env(workdir, "CARROT_TEST", "one");
        let find = |name: &str| vars.iter().find(|(key, _)| *key == name).map(|(_, value)| value.clone());
        assert_eq!(find("TMPDIR"), Some(workdir.as_os_str().to_owned()));
        assert_eq!(find("TMP"), Some(workdir.as_os_str().to_owned()));
        assert_eq!(find("TEMP"), Some(workdir.as_os_str().to_owned()));
        assert_eq!(find("CARROT_TEST"), Some(std::ffi::OsString::from("one")));
        assert_eq!(find("PATH"), std::env::var_os("PATH"));
        // A variable the parent has is not passed through: the command clears the environment first.
        let parent = std::env::vars_os().find(|(key, _)| {
            key.to_str().is_some_and(|key| {
                !matches!(
                    key,
                    "PATH"
                        | "TMPDIR"
                        | "TMP"
                        | "TEMP"
                        | "CARROT_TEST"
                        | "SystemRoot"
                        | "SystemDrive"
                        | "windir"
                        | "ComSpec"
                        | "PATHEXT"
                        | "NUMBER_OF_PROCESSORS"
                        | "PROCESSOR_ARCHITECTURE"
                        | "OS"
                )
            })
        });
        if let Some((key, _)) = parent {
            assert!(
                find(&key.to_string_lossy()).is_none(),
                "{} leaked into the test environment",
                key.to_string_lossy()
            );
        }
    }

    fn entry(name: &str, module: &str) -> TestEntry {
        TestEntry {
            name: name.to_string(),
            module: module.to_string(),
            groups: Vec::new(),
            span: carrot_diag::Span::new(carrot_diag::FileId(0), 0, 0),
            func: carrot_tir::FuncId(0),
            body: carrot_tir::FuncId(0),
            attrs: TestAttrs::default(),
        }
    }

    fn compiled(name: &str, tests: Vec<TestEntry>) -> CompiledPackage {
        let sites = tests.iter().map(|_| Site { file: format!("{name}/src/main.ct"), line: 3 }).collect();
        CompiledPackage {
            name: name.to_string(),
            exe: PathBuf::from(format!("{name}-bin")),
            tests,
            sites,
            hooks: Vec::new(),
            replays: Vec::new(),
        }
    }

    #[test]
    fn discovery_builds_the_full_path_of_each_test() {
        let one = discover(&[compiled("app", vec![entry("plain", ""), entry("deep", "geometry.shapes")])], false);
        let paths: Vec<_> = one.iter().map(|case| (case.display.as_str(), case.path.as_str())).collect();
        assert_eq!(paths, [("plain", "plain"), ("deep", "geometry.shapes.deep")]);
        let index = match &one[1].run {
            Run::Block { index, .. } => *index,
            _ => panic!("a test block runs from the package's binary"),
        };
        assert_eq!((one[1].file.as_str(), one[1].line, index), ("app/src/main.ct", 3, 1));

        // With more than one package both names carry the package, and the module stays in the path.
        let two = discover(
            &[compiled("app", vec![entry("plain", "")]), compiled("lib", vec![entry("deep", "geometry")])],
            true,
        );
        let paths: Vec<_> = two.iter().map(|case| (case.display.as_str(), case.path.as_str())).collect();
        assert_eq!(paths, [("app::plain", "app::plain"), ("lib::deep", "lib::geometry.deep")]);
        assert_eq!(two[1].local, "geometry.deep");
    }

    /// A doc test case built by hand, standing in for what `doc_tests::cases` builds from a doc comment.
    fn doc_case(package: &str, module: &str, name: &str) -> TestCase {
        let local = if module.is_empty() { name.to_string() } else { format!("{module}.{name}") };
        TestCase {
            package: package.to_string(),
            module: module.to_string(),
            groups: Vec::new(),
            name: name.to_string(),
            local: local.clone(),
            display: name.to_string(),
            path: local,
            file: "src/lib.ct".to_string(),
            line: 12,
            run: Run::Doc(doc_tests::DocExample {
                package: package.to_string(),
                module: module.to_string(),
                owner: name.to_string(),
                file: "src/lib.ct".to_string(),
                line: 12,
                attrs: doc_tests::DocAttrs::default(),
                dep: doc_tests::Dep::None,
                lines: Vec::new(),
                fence: (0, 0),
                text: std::sync::Arc::new(String::new()),
            }),
            attrs: Attrs { doc: true, ..Attrs::default() },
        }
    }

    #[test]
    fn blocks_and_doc_tests_interleave_by_package() {
        let blocks = discover(
            &[compiled("app", vec![entry("plain", "")]), compiled("lib", vec![entry("deep", "geometry")])],
            false,
        );
        let docs = vec![
            doc_case("app", "", "Point (line 3)"),
            doc_case("lib", "geometry", "Shape (line 9)"),
            doc_case("lib", "", "later (line 20)"),
        ];
        let cases = merge_cases(blocks, docs, &["app".to_string(), "lib".to_string()]);
        let names: Vec<&str> = cases.iter().map(|case| case.display.as_str()).collect();
        assert_eq!(names, ["plain", "Point (line 3)", "deep", "Shape (line 9)", "later (line 20)"]);
        // A package with no doc tests, and doc tests of a package with no test blocks, keep their order.
        let docs2 = vec![doc_case("app", "", "Point (line 3)")];
        let blocks2 = discover(&[compiled("lib", vec![entry("deep", "geometry")])], false);
        let cases2 = merge_cases(blocks2, docs2, &["app".to_string(), "lib".to_string()]);
        let names2: Vec<&str> = cases2.iter().map(|case| case.display.as_str()).collect();
        assert_eq!(names2, ["Point (line 3)", "deep"]);
    }

    #[test]
    fn the_failed_record_lives_under_the_package_target_directory() {
        let ws = workspace(0, vec![package("app", Some("app")), package("std", None)]);
        let path = failed_record_path(&ws, &args("app")).unwrap();
        assert_eq!(path, Path::new("app").join("target").join("carrot").join("debug").join("test-failed.txt"));
        let release = Args { release: true, profile: crate::profile::Profile::release(), ..args("app") };
        assert!(failed_record_path(&ws, &release).unwrap().ends_with("release/test-failed.txt"));
        // A single-file target has no directory to keep a record in.
        let single = workspace(0, vec![package("one", None)]);
        assert_eq!(failed_record_path(&single, &args("one.ct")), None);
    }
}
