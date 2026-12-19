//! The `carrot` command: `build`, `run`, `test`, `bench`, `check`, `expand`, `asm`, `bloat`, `fmt`, `lint`, `doc`,
//! `debug`, `explain`, `bindgen`, `new`, `add`, `repl`, `lsp`, and `dap`. The command tree and its help are declared with
//! clap in `cli.rs`.
//! The contract is documented in `README.md` at the repository root (`The driver contract`) and summarized at the
//! top of tests/driver.

mod add;
mod alloc_profile;
mod artifact;
mod asm;
mod bench_runner;
mod bindgen;
mod bloat;
mod browser_wasm;
mod build;
mod check;
mod clean;
mod cli;
mod completions;
mod cpu_profile;
mod debug;
mod dev_backend;
mod doc;
mod emit;
mod expand;
mod export;
mod fix;
mod fmt;
mod fuzz_runner;
mod install;
mod library;
mod library_code;
mod linker;
mod lint;
mod migrate;
mod msvc;
mod native;
mod new;
mod pack;
mod pkg_query;
mod platform;
mod profile;
mod refactor;
mod registry;
mod relink;
mod remove;
mod repl;
mod rust_build;
mod rust_interop;
mod sanitize;
mod scripts;
mod serve;
mod targets;
mod test_runner;
mod timings;
mod vendor;
mod wasm;
mod watch;
mod workspace;

use carrot_diag::{Code, DiagnosticFormat, Diagnostics, RenderOptions, Rule, SourceMap, Span, Tool};
pub(crate) use carrot_query::EntryMode;
pub(crate) use carrot_query::package;
pub(crate) use carrot_query::package::source_path_text;
use std::ffi::OsString;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::sync::atomic::{AtomicBool, Ordering};

/// True for one-shot commands (`check`, `build`, `run`, `doc`, `expand`, `asm`, `bloat`, `bindgen`, `test`,
/// `bench`, `fuzz`, `debug`) whose process exits right after the command finishes. Long-lived commands (`lsp`,
/// `repl`, `watch`) and multi-member workspace builds leave this false so memory is reclaimed normally (issue #1117).
static ONE_SHOT: AtomicBool = AtomicBool::new(false);

pub(crate) fn set_one_shot(enabled: bool) {
    ONE_SHOT.store(enabled, Ordering::Relaxed);
}

/// Skips dropping `value` in a one-shot command: the OS reclaims the process memory at exit, avoiding ~15–20% of a
/// check's wall time spent walking `drop_glue` over the AST and TIR trees (issue #1117).
pub(crate) fn forget_on_exit<T>(value: T) {
    if ONE_SHOT.load(Ordering::Relaxed) {
        std::mem::forget(value);
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Args {
    pub(crate) command: String,
    pub(crate) target: PathBuf,
    /// `--release`: the `release` profile. Kept alongside `profile` because a few link and PGO decisions still
    /// ask whether the build is the optimized `release` one.
    pub(crate) release: bool,
    pub(crate) backend: Option<dev_backend::Backend>,
    pub(crate) jit: bool,
    /// `--profile <name>`: the requested profile name, resolved against the package's manifest into `profile`.
    pub(crate) profile_name: Option<String>,
    /// `-O<n>`: the optimization level that replaces the profile's `opt-level` (`spec/profiles.md`, BP4).
    pub(crate) opt_level: Option<profile::OptLevel>,
    /// The resolved profile (`spec/profiles.md`).
    pub(crate) profile: profile::Profile,
    /// `--locked`: refuse to update `carrot.lock` (`spec/packages.md`, PKG8).
    pub(crate) locked: bool,
    /// `--features`, `--no-default-features`, and `--all-features`: the features the entry package enables
    /// (`spec/packages.md`, PKG29, PKG31).
    pub(crate) features: carrot_query::package::FeatureRequest,
    /// `--offline`: fetch no git package; read it from the cache or `vendor/` (`spec/packages.md`, PKG24).
    pub(crate) offline: bool,
    /// Emit source-level debug information (DWARF in the object and the executable).
    pub(crate) debug: bool,
    /// Pass the linker's strip option (Unix `-s`; with MSVC, optimize for size).
    pub(crate) strip: bool,
    /// Emit LLVM bitcode and link with `-flto`; needs an LLVM compiler driver.
    pub(crate) lto: bool,
    /// `--target <triple>`: build for another platform (`spec/cross-compilation.md`). `None` builds for the host.
    pub(crate) cross: Option<carrot_tir::target::Target>,
    /// Instrument the program for profile-guided optimization.
    pub(crate) pgo_generate: bool,
    /// `--tests`: compile the package's `test` blocks and the test dispatcher instead of `main`, the
    /// way `carrot test` builds a test binary (`spec/test-runner.md`). The debug adapter uses it to launch a single
    /// test (`spec/debug.md`, DBG11).
    pub(crate) tests: bool,
    /// `--example <name>`: build or run one example under `examples/` (issue #349).
    pub(crate) example: Option<String>,
    /// `--examples`: build every example under `examples/` (issue #349).
    pub(crate) examples: bool,
    /// `--test <name>`: run one integration test target under `tests/` (issue #349).
    pub(crate) test_target: Option<String>,
    /// `--bench <name>`: run one benchmark target under `benches/` (issue #349).
    pub(crate) bench_target: Option<String>,
    /// `--bin <name>`: build, run, or check only the named binary target (BT11, issue #355).
    pub(crate) bin_target: Option<String>,
    /// `--bins`: build or check every binary target (BT11).
    pub(crate) bins: bool,
    /// `--all-targets`: build or check every target of the package (BT11).
    pub(crate) all_targets: bool,
    /// `--lib`: build only the library target (`build`), or run only the library's own tests (`test`) (BT11).
    pub(crate) lib_only: bool,
    /// Use a profile (`*.profraw` or `*.profdata`) for profile-guided optimization.
    pub(crate) pgo_use: Option<PathBuf>,
    pub(crate) output: Option<PathBuf>,
    pub(crate) emit_ir: Option<PathBuf>,
    /// `--emit <kinds>`: the artifacts to write next to the output (`carrot build` only).
    pub(crate) emit: Vec<emit::EmitKind>,
    /// `--intel` or `--att`: the dialect of `--emit asm`.
    pub(crate) asm_syntax: carrot_codegen::AsmSyntax,
    pub(crate) link_libs: Vec<String>,
    pub(crate) program_args: Vec<String>,
    pub(crate) diagnostics: DiagnosticOptions,
    /// The step budget of each compile-time evaluation (`spec/const-eval.md`, CE8). `None` keeps the default.
    pub(crate) const_steps: Option<u64>,
    /// Where to list the files `embed` read (`--emit-deps`).
    pub(crate) emit_deps: Option<PathBuf>,
    /// `--timings[=json|chrome-trace]`: write a per-unit build timing report (`spec/build-tool.md`, BT12).
    pub(crate) timings: Option<timings::TimingsFormat>,
    /// `--timings-out <path>`: explicit output path for the timing report.
    pub(crate) timings_out: Option<PathBuf>,
    /// `-j`: the most threads (and, for `carrot test`, test processes) at once. `None` is the default.
    pub(crate) jobs: Option<usize>,
    // `carrot test` only.
    pub(crate) verbose: bool,
    /// `-p <name>` and `--package <name>`: the packages to build, run, test, or bench (`spec/workspaces.md`, WS6).
    pub(crate) packages: Vec<String>,
    /// `--workspace`: every member of the workspace the target belongs to.
    pub(crate) workspace: bool,
    /// `--exclude <name>`: a member `--workspace` leaves out.
    pub(crate) exclude: Vec<String>,
    /// What the command runs on, decided from the selection flags and the target after parsing (`workspace.rs`).
    pub(crate) scope: workspace::Scope,
    pub(crate) ignored_only: bool,
    pub(crate) include_ignored: bool,
    /// The positional filters and every `--filter`: a test runs when its full path matches any of them.
    pub(crate) filters: Vec<String>,
    /// `--exact`: filters and skip patterns must equal the full path.
    pub(crate) exact: bool,
    /// `--skip`: a test whose full path matches any of these is left out.
    pub(crate) skip: Vec<String>,
    /// `--failed`: run only the tests that failed in the previous run.
    pub(crate) failed: bool,
    /// `--shard i/n`, with `i` counted from 1.
    pub(crate) shard: Option<(usize, usize)>,
    /// Milliseconds; `Some(0)` disables the timeout. `None` keeps the default.
    pub(crate) timeout_ms: Option<u64>,
    /// Milliseconds a test may run before the summary lists it as slow; `Some(0)` disables the list.
    pub(crate) slow_ms: Option<u64>,
    /// `--list`: print the selected tests instead of running them.
    pub(crate) list: bool,
    /// `--doc`: run only the doc tests, the Carrot code blocks of doc comments (`spec/test-runner.md`).
    pub(crate) doc_only: bool,
    /// `--format`: the report format of `carrot test`.
    pub(crate) format: TestFormat,
    /// `--junit`: where to write the JUnit XML report.
    pub(crate) junit: Option<PathBuf>,
    /// `--sanitize`: the sanitizers to build with (`spec/sanitizers.md`).
    pub(crate) sanitize: carrot_codegen::Sanitizers,
    /// `--bless` or `--review`: what happens to a snapshot that is missing or differs.
    pub(crate) snapshots: test_runner::snapshots::SnapshotMode,
    /// `carrot test --fuzz-replay`: run each fuzz target on its saved crash inputs (`spec/fuzz.md`, FZ6).
    pub(crate) fuzz_replay: bool,
    /// `carrot test --interpret`: run the tests in the interpreter instead of compiling them
    /// (`spec/test-runner.md`, IN1).
    pub(crate) interpret: bool,
    /// `--tag <name>`: run only tests carrying any of these tags (#1221).
    pub(crate) tags: Vec<String>,
    /// `--exclude-tag <name>`: skip tests carrying any of these tags (#1221).
    pub(crate) exclude_tags: Vec<String>,
    /// `--ci`: reject leftover `#[only]` focus annotations (#1221).
    pub(crate) ci: bool,
    /// `--sequential`: readable alias for `-j 1` (#1227).
    pub(crate) sequential: bool,
    /// `--fail-fast[=N]`: stop starting new tests after N failures (#1227).
    pub(crate) fail_fast: Option<usize>,
    /// `--shuffle[=SEED]`: randomize test start order while keeping deterministic report order (#1227).
    pub(crate) shuffle: Option<Option<u64>>,
    /// `--repeat N`: run every selected test N times (#1222).
    pub(crate) repeat: Option<usize>,
    /// `--repeat-until-fail`: repeat until the first failure (#1222).
    pub(crate) repeat_until_fail: bool,
    /// `--no-retries`: disable `#[retries(n)]` (#1222).
    pub(crate) no_retries: bool,
    /// `--fail-on-flaky`: fail the run when any test is flaky (#1222).
    pub(crate) fail_on_flaky: bool,
    /// `--seed <n>`: seed passed to tests via `CARROT_TEST_SEED` (#1222).
    pub(crate) seed: Option<u64>,
    /// `--short`: skip `#[long]` tests and set `std.testing.short()` (#1230).
    pub(crate) short: bool,
    /// `--fail-on-skip`: fail the run if any test is skipped (#1230).
    pub(crate) fail_on_skip: bool,
    /// `--update-golden`: update golden files and doc-test `// Output:` blocks (#1234, #1235).
    pub(crate) update_golden: bool,
    /// `--explore N`: run N seeds on `#[deterministic]` tests (#1224).
    pub(crate) explore: Option<usize>,
    /// `--mutate`: run mutation testing (#1226).
    pub(crate) mutate: bool,
    /// `--mutate-timeout <ms>`: timeout for mutated test runs (#1226).
    pub(crate) mutate_timeout_ms: Option<u64>,
    /// `--mutate-baseline <path>`: baseline JSON file of known surviving mutants (#1226).
    pub(crate) mutate_baseline: Option<PathBuf>,
    // `carrot fuzz` only.
    /// The fuzz target to run: the positional argument after the target.
    pub(crate) fuzz_name: Option<String>,
    /// `--max-time <seconds>`: stop fuzzing after this long.
    pub(crate) max_time: Option<u64>,
    /// `--minimize <file>`: shrink this crashing input instead of fuzzing.
    pub(crate) minimize: Option<PathBuf>,
    // `carrot bench` only.
    /// `--save-baseline <name>`: store the measurements under the package's target directory.
    pub(crate) save_baseline: Option<String>,
    /// `--baseline <name>`: compare each measurement with the named saved baseline.
    pub(crate) baseline: Option<String>,
    /// `--fail-on-regression <percent>`: with `--baseline`, a bench this much slower than its baseline, beyond
    /// noise, fails the run.
    pub(crate) fail_on_regression: Option<f64>,
    /// `--profile-time <seconds>`: run one selected bench in a loop for this long without measuring.
    pub(crate) profile_time: Option<f64>,
    /// `--warmup <ms>`: how long the warmup of each bench runs.
    pub(crate) warmup_ms: Option<u64>,
    /// `--sample-count <n>`: how many samples each bench takes.
    pub(crate) sample_count: Option<u32>,
    /// `--sample-time <ms>`: the target duration of one sample.
    pub(crate) sample_time_ms: Option<u64>,
    /// `--profile-alloc`: install the tracking allocation profiler and print a report at exit (`carrot run`).
    pub(crate) profile_alloc: bool,
    /// `--profile-alloc-flamegraph <path>`: also write the folded flame-graph stacks to this file.
    pub(crate) profile_alloc_flamegraph: Option<PathBuf>,
}

/// The report format of `carrot test` (`--format`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum TestFormat {
    #[default]
    Human,
    Json,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct DiagnosticOptions {
    pub(crate) format: DiagnosticFormat,
    pub(crate) color: ColorChoice,
    /// `None` uses `COLUMNS`, then 80; `Some(0)` disables wrapping.
    pub(crate) width: Option<usize>,
    /// `None` prints every diagnostic; `Some(0)` also means every diagnostic.
    pub(crate) error_limit: Option<usize>,
    /// `-q`/`--quiet`: print only the errors. Warnings and the notes that are not part of an error are left out,
    /// in every format; the results a command asks for (a program's output, `--print-instances`) are unchanged.
    pub(crate) quiet: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum ColorChoice {
    #[default]
    Auto,
    Always,
    Never,
}

/// The build metadata `carrot --version` prints, in a fixed order: the version and release channel, the host target,
/// the LLVM library the compiler is linked against, the git commit, and the profile.
pub(crate) fn version_text() -> String {
    format!(
        "carrot {}
channel: {}
target: {}
llvm: {}
commit: {}
profile: {}",
        env!("CARROT_VERSION"),
        env!("CARROT_CHANNEL"),
        env!("CARROT_TARGET"),
        carrot_codegen::llvm_version(),
        env!("CARROT_GIT_COMMIT"),
        env!("CARROT_PROFILE"),
    )
}

fn parse_args(argv: &[String]) -> Result<Args, String> {
    let mut it = argv.iter();
    let command = it.next().ok_or("missing command")?.clone();
    if !matches!(command.as_str(), "build" | "run" | "test" | "bench" | "fuzz") {
        return Err(format!("unknown command `{command}`"));
    }
    let mut args = Args { command, ..Args::default() };
    let mut target = None;
    while let Some(raw) = it.next() {
        // Long options accept `--option value` and `--option=value`.
        let (a, inline) = match raw.split_once('=') {
            Some((flag, value)) if flag.starts_with("--") => (flag, Some(value)),
            // `-j4` is `-j 4`, as in cargo and make.
            _ if raw.len() > 2 && raw.starts_with("-j") => ("-j", Some(&raw[2..])),
            // `-O2` is `-O 2` (`spec/profiles.md`, BP4).
            _ if raw.len() > 2 && raw.starts_with("-O") => ("-O", Some(&raw[2..])),
            _ => (raw.as_str(), None),
        };
        match a {
            "--release" => args.release = flag_without_value(a, inline)?,
            "--backend" if matches!(args.command.as_str(), "build" | "run") => {
                let name = option_value(&mut it, inline, a, "a backend name")?;
                if args.backend.replace(dev_backend::Backend::parse(&name)?).is_some() {
                    return Err("`--backend` takes one backend".to_string());
                }
            }
            "--jit" if args.command == "run" => args.jit = flag_without_value(a, inline)?,
            "--profile" => args.profile_name = Some(option_value(&mut it, inline, a, "a profile name")?),
            "-O" => {
                let value = option_value(&mut it, inline, a, "an optimization level from 0 to 3")?;
                profile::set_opt_level(&mut args.opt_level, profile::parse_opt_level(&value)?)?;
            }
            "-g" | "--debug-info" => args.debug = flag_without_value(a, inline)?,
            "--strip" => args.strip = flag_without_value(a, inline)?,
            "--lto" => args.lto = flag_without_value(a, inline)?,
            "--target" => {
                let triple = option_value(&mut it, inline, a, "a target triple")?;
                args.cross = Some(carrot_tir::target::Target::parse(&triple)?);
            }
            "--tests" => args.tests = flag_without_value(a, inline)?,
            "--example" => args.example = Some(option_value(&mut it, inline, a, "an example name")?),
            "--examples" => args.examples = flag_without_value(a, inline)?,
            "--test" => args.test_target = Some(option_value(&mut it, inline, a, "a test target name")?),
            "--bench" => args.bench_target = Some(option_value(&mut it, inline, a, "a bench target name")?),
            "--bin" => args.bin_target = Some(option_value(&mut it, inline, a, "a binary target name")?),
            "--bins" => args.bins = flag_without_value(a, inline)?,
            "--all-targets" => args.all_targets = flag_without_value(a, inline)?,
            "--lib" => args.lib_only = flag_without_value(a, inline)?,
            "--locked" => args.locked = flag_without_value(a, inline)?,
            // `--frozen` is `--locked` plus `--offline` (PKG52): the build may neither rewrite the lockfile
            // nor touch the network.
            "--frozen" => {
                let frozen = flag_without_value(a, inline)?;
                args.locked = frozen;
                if frozen {
                    args.offline = true;
                }
            }
            "--features" => {
                let list = option_value(&mut it, inline, a, "a list of features")?;
                args.features.items.extend(carrot_query::features::split_request(&list));
            }
            "--no-default-features" => args.features.no_default_features = flag_without_value(a, inline)?,
            "--all-features" => args.features.all_features = flag_without_value(a, inline)?,
            "--offline" => args.offline = flag_without_value(a, inline)?,
            "--pgo-generate" => args.pgo_generate = flag_without_value(a, inline)?,
            "--pgo-use" => args.pgo_use = Some(option_value(&mut it, inline, a, "a profile path")?.into()),
            "-o" => args.output = Some(option_value(&mut it, inline, a, "a path")?.into()),
            "--emit-ir" => args.emit_ir = Some(option_value(&mut it, inline, a, "a path")?.into()),
            "--emit" => args.emit = emit::parse_kinds(&option_value(&mut it, inline, a, "a list of kinds")?)?,
            "--intel" => {
                flag_without_value(a, inline)?;
                args.asm_syntax = carrot_codegen::AsmSyntax::Intel;
            }
            "--att" => {
                flag_without_value(a, inline)?;
                args.asm_syntax = carrot_codegen::AsmSyntax::Att;
            }
            "--link-lib" => args.link_libs.push(option_value(&mut it, inline, a, "a name")?),
            "--sanitize" => {
                args.sanitize = sanitize::parse(&option_value(&mut it, inline, a, "a list of sanitizers")?)?
            }
            "--diagnostic-format" => {
                args.diagnostics.format = parse_format(&option_value(&mut it, inline, a, "a value")?)?;
            }
            "--color" => {
                args.diagnostics.color = parse_color(&option_value(&mut it, inline, a, "a value")?)?;
            }
            "--no-color" => {
                flag_without_value(a, inline)?;
                args.diagnostics.color = ColorChoice::Never;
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
            "-j" | "--jobs" => args.jobs = Some(parse_jobs(&mut it, inline, a)?),
            "-v" | "--verbose" => args.verbose = flag_without_value(a, inline)?,
            "-q" | "--quiet" => args.diagnostics.quiet = flag_without_value(a, inline)?,
            "--timings" => {
                let format = match inline {
                    Some(v) => timings::TimingsFormat::parse(v)?,
                    None => timings::TimingsFormat::Json,
                };
                args.timings = Some(format);
            }
            "--timings-out" => {
                args.timings_out = Some(option_value(&mut it, inline, a, "a file path")?.into());
            }
            "-p" | "--package" => args.packages.push(option_value(&mut it, inline, a, "a package name")?),
            "--workspace" => args.workspace = flag_without_value(a, inline)?,
            "--exclude" => args.exclude.push(option_value(&mut it, inline, a, "a member name")?),
            "--ignored" => args.ignored_only = flag_without_value(a, inline)?,
            "--include-ignored" => args.include_ignored = flag_without_value(a, inline)?,
            "--filter" => args.filters.push(option_value(&mut it, inline, a, "a text")?),
            "--exact" => args.exact = flag_without_value(a, inline)?,
            "--skip" => args.skip.push(option_value(&mut it, inline, a, "a pattern")?),
            "--failed" => args.failed = flag_without_value(a, inline)?,
            "--shard" => args.shard = Some(parse_shard(&option_value(&mut it, inline, a, "`<i>/<n>`")?)?),
            "--list" => args.list = flag_without_value(a, inline)?,
            "--doc" => args.doc_only = flag_without_value(a, inline)?,
            "--format" => args.format = parse_test_format(&option_value(&mut it, inline, a, "a value")?)?,
            "--junit" => args.junit = Some(option_value(&mut it, inline, a, "a path")?.into()),
            "--bless" => {
                flag_without_value(a, inline)?;
                args.snapshots = test_runner::snapshots::SnapshotMode::Bless;
            }
            "--review" => {
                flag_without_value(a, inline)?;
                args.snapshots = test_runner::snapshots::SnapshotMode::Review;
            }
            "--fuzz-replay" => args.fuzz_replay = flag_without_value(a, inline)?,
            "--interpret" => args.interpret = flag_without_value(a, inline)?,
            "--tag" => args.tags.push(option_value(&mut it, inline, a, "a tag name")?),
            "--exclude-tag" => args.exclude_tags.push(option_value(&mut it, inline, a, "a tag name")?),
            "--ci" => args.ci = flag_without_value(a, inline)?,
            "--sequential" => {
                flag_without_value(a, inline)?;
                args.sequential = true;
                args.jobs = Some(1);
            }
            "--fail-fast" => {
                let n = match inline {
                    Some(v) => v
                        .parse::<usize>()
                        .ok()
                        .filter(|n| *n > 0)
                        .ok_or_else(|| format!("`--fail-fast` needs a positive count, got `{v}`"))?,
                    None => 1,
                };
                args.fail_fast = Some(n);
            }
            "--shuffle" => {
                let seed = match inline {
                    Some(v) => {
                        Some(v.parse::<u64>().map_err(|_| format!("`--shuffle` needs an integer seed, got `{v}`"))?)
                    }
                    None => None,
                };
                args.shuffle = Some(seed);
            }
            "--repeat" => {
                let value = option_value(&mut it, inline, a, "a positive repeat count")?;
                let n: usize = value
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("`--repeat` needs a positive count, got `{value}`"))?;
                args.repeat = Some(n);
            }
            "--repeat-until-fail" => args.repeat_until_fail = flag_without_value(a, inline)?,
            "--no-retries" => args.no_retries = flag_without_value(a, inline)?,
            "--fail-on-flaky" => args.fail_on_flaky = flag_without_value(a, inline)?,
            "--seed" => {
                let value = option_value(&mut it, inline, a, "an integer seed")?;
                let s: u64 = value.parse().map_err(|_| format!("`--seed` needs an integer seed, got `{value}`"))?;
                args.seed = Some(s);
            }
            "--short" => args.short = flag_without_value(a, inline)?,
            "--fail-on-skip" => args.fail_on_skip = flag_without_value(a, inline)?,
            "--update-golden" => args.update_golden = flag_without_value(a, inline)?,
            "--explore" => {
                let value = option_value(&mut it, inline, a, "a positive seed count")?;
                let n: usize = value
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("`--explore` needs a positive count, got `{value}`"))?;
                args.explore = Some(n);
            }
            "--mutate" => args.mutate = flag_without_value(a, inline)?,
            "--mutate-timeout" => {
                let value = option_value(&mut it, inline, a, "a number of milliseconds")?;
                let ms: u64 = value
                    .parse()
                    .map_err(|_| format!("`--mutate-timeout` needs a number of milliseconds, got `{value}`"))?;
                args.mutate_timeout_ms = Some(ms);
            }
            "--mutate-baseline" => args.mutate_baseline = Some(option_value(&mut it, inline, a, "a path")?.into()),
            "--max-time" => {
                let value = option_value(&mut it, inline, a, "a number of seconds")?;
                let seconds: u64 = value
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("`--max-time` needs a positive number of seconds, got `{value}`"))?;
                args.max_time = Some(seconds);
            }
            "--minimize" => args.minimize = Some(option_value(&mut it, inline, a, "a path")?.into()),
            "--slow-threshold" => {
                let value = option_value(&mut it, inline, a, "a number of milliseconds")?;
                let ms: u64 = value
                    .parse()
                    .map_err(|_| format!("`--slow-threshold` needs a number of milliseconds, got `{value}`"))?;
                args.slow_ms = Some(ms);
            }
            "--emit-deps" => args.emit_deps = Some(option_value(&mut it, inline, a, "a path")?.into()),
            "--const-steps" => {
                let value = option_value(&mut it, inline, a, "a number of steps")?;
                let steps: u64 = value
                    .parse()
                    .ok()
                    .filter(|n| *n > 0)
                    .ok_or_else(|| format!("`--const-steps` needs a positive number of steps, got `{value}`"))?;
                args.const_steps = Some(steps);
            }
            "--timeout" => {
                let value = option_value(&mut it, inline, a, "a number of milliseconds")?;
                let ms: u64 =
                    value.parse().map_err(|_| format!("`--timeout` needs a number of milliseconds, got `{value}`"))?;
                args.timeout_ms = Some(ms);
            }
            "--" => {
                args.program_args.extend(it.by_ref().cloned());
            }
            "--save-baseline" => {
                args.save_baseline = Some(option_value(&mut it, inline, a, "a name")?);
            }
            "--baseline" => args.baseline = Some(option_value(&mut it, inline, a, "a name")?),
            "--fail-on-regression" => {
                let value = option_value(&mut it, inline, a, "a percentage")?;
                let percent: f64 =
                    value.parse().map_err(|_| format!("`--fail-on-regression` needs a percentage, got `{value}`"))?;
                if !(percent.is_finite() && percent >= 0.0) {
                    return Err(format!("`--fail-on-regression` needs a non-negative percentage, got `{value}`"));
                }
                args.fail_on_regression = Some(percent);
            }
            "--profile-time" => {
                let value = option_value(&mut it, inline, a, "a number of seconds")?;
                let seconds: f64 =
                    value.parse().map_err(|_| format!("`--profile-time` needs a number of seconds, got `{value}`"))?;
                if !(seconds.is_finite() && seconds > 0.0) {
                    return Err(format!("`--profile-time` needs a positive number of seconds, got `{value}`"));
                }
                args.profile_time = Some(seconds);
            }
            "--profile-alloc" => {
                args.profile_alloc = flag_without_value(a, inline)?;
            }
            "--profile-alloc-flamegraph" => {
                let value = option_value(&mut it, inline, a, "a file path")?;
                args.profile_alloc = true;
                args.profile_alloc_flamegraph = Some(PathBuf::from(value));
            }
            "--warmup" => {
                let value = option_value(&mut it, inline, a, "a number of milliseconds")?;
                let ms: u64 =
                    value.parse().map_err(|_| format!("`--warmup` needs a number of milliseconds, got `{value}`"))?;
                args.warmup_ms = Some(ms);
            }
            "--sample-count" => {
                let value = option_value(&mut it, inline, a, "a number of samples")?;
                let n: u32 =
                    value.parse().map_err(|_| format!("`--sample-count` needs a number of samples, got `{value}`"))?;
                if n == 0 {
                    return Err("`--sample-count` must be at least 1".to_string());
                }
                args.sample_count = Some(n);
            }
            "--sample-time" => {
                let value = option_value(&mut it, inline, a, "a number of milliseconds")?;
                let ms: u64 = value
                    .parse()
                    .map_err(|_| format!("`--sample-time` needs a number of milliseconds, got `{value}`"))?;
                args.sample_time_ms = Some(ms);
            }
            _ if a.starts_with('-') => return Err(format!("unknown option `{a}`")),
            _ if target.is_none() => target = Some(PathBuf::from(a)),
            // `carrot test <target> <filter>...`: the arguments after the target are name filters. `carrot bench`
            // takes the same positional filters.
            _ if args.command == "test" || args.command == "bench" => args.filters.push(a.to_string()),
            // `carrot fuzz <target> <name>`.
            _ if args.command == "fuzz" && args.fuzz_name.is_none() => args.fuzz_name = Some(a.to_string()),
            _ => return Err(format!("unexpected argument `{a}`")),
        }
    }
    if args.release {
        match &args.profile_name {
            Some(name) if name != "release" => {
                return Err(format!("`--release` is `--profile release`; it conflicts with `--profile {name}`"));
            }
            Some(_) => {}
            None => args.profile_name = Some("release".to_string()),
        }
    }
    if args.pgo_generate && args.pgo_use.is_some() {
        return Err("`--pgo-generate` and `--pgo-use` are different builds; choose one".to_string());
    }
    if let Some(target) = args.cross {
        if args.command != "build" && !(target.is_wasm() && matches!(args.command.as_str(), "run" | "test")) {
            return Err("`--target` is only valid for `carrot build` and `carrot check`, or for `carrot run` and \
                        `carrot test` with a WebAssembly target"
                .to_string());
        }
        if target.is_wasm() {
            let prohibited = [
                (args.jit, "--jit"),
                (args.backend == Some(dev_backend::Backend::Cranelift), "--backend cranelift"),
                (!args.link_libs.is_empty(), "--link-lib"),
                (args.profile_alloc, "--profile-alloc"),
                (args.interpret, "--interpret"),
                (args.mutate, "--mutate"),
                (args.fuzz_replay, "--fuzz-replay"),
            ];
            if let Some((_, flag)) = prohibited.into_iter().find(|(requested, _)| *requested) {
                return Err(format!("`{flag}` is not supported with `--target {}`", target.triple()));
            }
        }
        if args.sanitize != carrot_codegen::Sanitizers::default() || args.pgo_generate || args.pgo_use.is_some() {
            return Err(
                "`--target` cannot be combined with `--sanitize` or profile-guided optimization: their runtimes \
                        and profiles belong to the host"
                    .to_string(),
            );
        }
    }
    if args.lto && (args.pgo_generate || args.pgo_use.is_some()) {
        return Err("`--lto` cannot be combined with profile-guided optimization".to_string());
    }
    if args.sanitize != carrot_codegen::Sanitizers::default() {
        if args.command == "bench" {
            return Err("`--sanitize` is only valid for `carrot build`, `carrot run`, and `carrot test`".to_string());
        }
        if args.lto || args.pgo_generate || args.pgo_use.is_some() {
            return Err("`--sanitize` cannot be combined with `--lto` or profile-guided optimization".to_string());
        }
        // A combination error is reported first: it does not depend on the host, so the same command line fails the
        // same way everywhere (`--interpret` runs no compiled code).
        if args.interpret {
            return Err("`--interpret` runs no compiled code, so `--sanitize` does not apply".to_string());
        }
        sanitize::check_platform(&args.sanitize, std::env::consts::OS, std::env::consts::ARCH)?;
    }
    if !args.emit.is_empty() && args.command != "build" {
        return Err("`--emit` is only valid for `carrot build`".to_string());
    }
    if (args.timings.is_some() || args.timings_out.is_some()) && args.command != "build" {
        return Err("`--timings` is only valid for `carrot build`".to_string());
    }
    if args.timings_out.is_some() && args.timings.is_none() {
        args.timings = Some(timings::TimingsFormat::Json);
    }
    if args.asm_syntax != carrot_codegen::AsmSyntax::Default && !args.emit.contains(&emit::EmitKind::Asm) {
        return Err("`--intel` and `--att` only apply to `--emit asm`".to_string());
    }
    args.target = target.ok_or("missing target file")?;
    if args.command == "fuzz" {
        if args.fuzz_name.is_none() {
            return Err("missing the fuzz target's name: `carrot fuzz <target> <name>`".to_string());
        }
        if args.sanitize != carrot_codegen::Sanitizers::default()
            || args.lto
            || args.pgo_generate
            || args.pgo_use.is_some()
        {
            return Err(
                "`carrot fuzz` builds with libFuzzer and AddressSanitizer; `--sanitize`, `--lto`, and PGO do not apply"
                    .to_string(),
            );
        }
        if args.tests || args.output.is_some() || !args.emit.is_empty() || args.emit_ir.is_some() {
            return Err(
                "`carrot fuzz` builds and runs its own binary; `--tests`, `-o`, and `--emit` do not apply".to_string()
            );
        }
    } else if args.max_time.is_some() || args.minimize.is_some() {
        return Err("`--max-time` and `--minimize` are only valid for `carrot fuzz`".to_string());
    }
    if args.fuzz_replay && args.command != "test" {
        return Err("`--fuzz-replay` is only valid for `carrot test`".to_string());
    }
    if args.interpret && args.command != "test" {
        return Err("`--interpret` is only valid for `carrot test`".to_string());
    }
    if args.interpret && args.fuzz_replay {
        return Err("`--interpret` runs the tests, and a fuzz replay needs a compiled program; choose one".to_string());
    }
    if args.interpret && args.snapshots != test_runner::snapshots::SnapshotMode::Check {
        return Err("`--bless` and `--review` need a compiled run; `--interpret` cannot write snapshots".to_string());
    }
    if args.interpret
        && (args.junit.is_some()
            || args.shard.is_some()
            || args.failed
            || args.slow_ms.is_some()
            || args.doc_only
            || args.format != TestFormat::Human)
    {
        return Err("`--interpret` does not take `--doc`, `--junit`, `--shard`, `--failed`, `--slow-threshold`, or \
             `--format`; run the tests compiled for those"
            .to_string());
    }
    let tests = args.command == "test";
    let benches = args.command == "bench";
    if (args.profile_alloc || args.profile_alloc_flamegraph.is_some()) && args.command != "run" {
        return Err("`--profile-alloc` and `--profile-alloc-flamegraph` are only valid for `carrot run`".to_string());
    }
    if args.diagnostics.quiet && !matches!(args.command.as_str(), "build" | "run") {
        return Err("`--quiet` is only valid for `carrot build`, `carrot run`, and `carrot check`".to_string());
    }
    if args.verbose && args.command == "fuzz" {
        return Err("`--verbose` is only valid for `carrot build`, `carrot run`, `carrot check`, `carrot test`, and \
             `carrot bench`"
            .to_string());
    }
    if args.verbose && args.diagnostics.quiet {
        return Err("`--quiet` and `--verbose` conflict: choose one".to_string());
    }
    if !tests && !benches {
        if !args.filters.is_empty() {
            return Err("`--filter` is only valid for `carrot test` and `carrot bench`".to_string());
        }
        if args.exact || !args.skip.is_empty() {
            return Err("`--exact` and `--skip` are only valid for `carrot test` and `carrot bench`".to_string());
        }
        if args.list {
            return Err("`--list` is only valid for `carrot test` and `carrot bench`".to_string());
        }
        if args.format != TestFormat::Human {
            return Err("`--format` is only valid for `carrot test` and `carrot bench`".to_string());
        }
        if args.timeout_ms.is_some() {
            return Err("`--timeout` is only valid for `carrot test` and `carrot bench`".to_string());
        }
    }
    if !tests {
        if args.ignored_only || args.include_ignored {
            return Err("`--ignored` and `--include-ignored` are only valid for `carrot test`".to_string());
        }
        if args.failed || args.shard.is_some() || args.junit.is_some() {
            return Err("`--failed`, `--shard`, and `--junit` are only valid for `carrot test`".to_string());
        }
        if args.slow_ms.is_some() {
            return Err("`--slow-threshold` is only valid for `carrot test`".to_string());
        }
        if args.doc_only {
            return Err("`--doc` is only valid for `carrot test`".to_string());
        }
        if args.snapshots != test_runner::snapshots::SnapshotMode::Check {
            return Err("`--bless` and `--review` are only valid for `carrot test`".to_string());
        }
    }
    if !benches {
        if args.save_baseline.is_some()
            || args.baseline.is_some()
            || args.fail_on_regression.is_some()
            || args.profile_time.is_some()
            || args.warmup_ms.is_some()
            || args.sample_count.is_some()
            || args.sample_time_ms.is_some()
        {
            return Err("`--save-baseline`, `--baseline`, `--fail-on-regression`, `--profile-time`, `--warmup`, \
                 `--sample-count`, and `--sample-time` are only valid for `carrot bench`"
                .to_string());
        }
    } else if !args.program_args.is_empty() {
        return Err("`carrot bench` takes no program arguments: the runner starts the measured program".to_string());
    }
    if argv.iter().any(|a| a == "--bless") && argv.iter().any(|a| a == "--review") {
        return Err(
            "`--bless` and `--review` cannot be used together: one accepts every snapshot, the other asks".to_string()
        );
    }
    if args.list && args.junit.is_some() {
        return Err("`--list` and `--junit` cannot be used together: a listing has no results".to_string());
    }
    if args.fail_on_regression.is_some() && args.baseline.is_none() {
        return Err("`--fail-on-regression` needs `--baseline <name>` to compare with".to_string());
    }
    if args.profile_time.is_some() && (args.list || args.save_baseline.is_some() || args.baseline.is_some()) {
        return Err(
            "`--profile-time` runs one bench for a profiler and produces no measurements; it cannot be combined with `--list`, `--save-baseline`, or `--baseline`"
                .to_string(),
        );
    }
    if args.ignored_only && args.include_ignored {
        return Err("`--ignored` and `--include-ignored` cannot be used together".to_string());
    }
    if args.command == "fuzz" && (!args.packages.is_empty() || args.workspace || !args.exclude.is_empty()) {
        return Err("`-p`, `--workspace`, and `--exclude` are only valid for `carrot build`, `carrot run`, \
             `carrot test`, and `carrot bench`"
            .to_string());
    }
    if args.workspace && !args.packages.is_empty() {
        return Err("`-p` and `--workspace` cannot be used together".to_string());
    }
    // Target selection (BT11, issue #355): which flags name a target, and how they combine.
    if args.bin_target.is_some() && !matches!(args.command.as_str(), "build" | "run") {
        return Err("`--bin` is only valid for `carrot build` and `carrot run` (for `carrot check`, see its own \
             `--bin`)"
            .to_string());
    }
    if args.bins && args.command != "build" {
        return Err("`--bins` is only valid for `carrot build` (for `carrot check`, see its own `--bins`)".to_string());
    }
    if args.all_targets && args.command != "build" {
        return Err("`--all-targets` is only valid for `carrot build` and `carrot check`".to_string());
    }
    if args.lib_only && !matches!(args.command.as_str(), "build" | "test") {
        return Err("`--lib` is only valid for `carrot build`, `carrot test`, and `carrot check`".to_string());
    }
    if args.bin_target.is_some() && args.bins {
        return Err(
            "`--bin <name>` and `--bins` cannot be used together: one names a target, the other takes all of them"
                .to_string(),
        );
    }
    if args.bin_target.is_some() && (args.example.is_some() || args.examples) {
        return Err(
            "`--bin` and `--example`/`--examples` cannot be used together: select one kind of target".to_string()
        );
    }
    if args.bins && (args.example.is_some() || args.examples) {
        return Err(
            "`--bins` and `--example`/`--examples` cannot be used together: select one kind of target".to_string()
        );
    }
    if args.all_targets
        && (args.bin_target.is_some() || args.bins || args.lib_only || args.example.is_some() || args.examples)
    {
        return Err(
            "`--all-targets` already selects every target: it cannot combine with `--bin`, `--bins`, `--lib`, \
             or `--example`/`--examples`"
                .to_string(),
        );
    }
    if args.lib_only && (args.bin_target.is_some() || args.bins) {
        return Err("`--lib` and `--bin`/`--bins` cannot be used together: select one kind of target".to_string());
    }
    if args.command == "build" && args.lib_only && args.tests {
        return Err("`--lib` and `--tests` cannot be used together: one builds the library, the other the test \
             dispatcher"
            .to_string());
    }
    if args.command == "run" && (args.bins || args.all_targets || args.lib_only) {
        return Err("`carrot run` runs one program: `--bins`, `--all-targets`, and `--lib` select several targets; \
             name one with `--bin`"
            .to_string());
    }
    if tests && args.lib_only && (args.doc_only || args.test_target.is_some()) {
        return Err("`--lib`, `--doc`, and `--test` select different test targets: choose one".to_string());
    }
    Ok(args)
}

/// Handles one of the diagnostics options shared by every command (`--diagnostic-format`, `--color`, `--no-color`,
/// `--width`, `--error-limit`). Returns whether `option` was one of them.
pub(crate) fn parse_diagnostic_option(
    it: &mut std::slice::Iter<'_, String>,
    inline: Option<&str>,
    option: &str,
    diagnostics: &mut DiagnosticOptions,
) -> Result<bool, String> {
    match option {
        "--diagnostic-format" => diagnostics.format = parse_format(&option_value(it, inline, option, "a value")?)?,
        "--color" => diagnostics.color = parse_color(&option_value(it, inline, option, "a value")?)?,
        "--no-color" => {
            flag_without_value(option, inline)?;
            diagnostics.color = ColorChoice::Never;
        }
        "--width" => {
            let value = option_value(it, inline, option, "a number")?;
            diagnostics.width = Some(parse_number(option, &value)?);
        }
        "--error-limit" => {
            let value = option_value(it, inline, option, "a number")?;
            let limit = parse_number(option, &value)?;
            diagnostics.error_limit = (limit > 0).then_some(limit);
        }
        _ => return Ok(false),
    }
    Ok(true)
}

/// `-j <n>`/`--jobs <n>`, shared by every command that compiles or formats: a positive number of threads.
pub(crate) fn parse_jobs(
    it: &mut std::slice::Iter<'_, String>,
    inline: Option<&str>,
    option: &str,
) -> Result<usize, String> {
    let value = option_value(it, inline, option, "a number of jobs")?;
    let n: usize = value.parse().map_err(|_| format!("`-j` needs a number of jobs, got `{value}`"))?;
    if n == 0 {
        return Err("`-j` must be at least 1".to_string());
    }
    Ok(n)
}

/// The thread count a command runs with: `-j`, then `CARROT_JOBS`, then `[build].jobs` in `.carrot/config.toml`,
/// then 0 for the machine's parallelism.
pub(crate) fn jobs_or_default(jobs: Option<usize>) -> usize {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    carrot_query::config::CarrotConfig::load_or_default(&cwd).effective_jobs(jobs)
}

/// Whether offline mode is active: `--offline`, then `CARROT_OFFLINE`, then `[net].offline` in `.carrot/config.toml`.
pub(crate) fn effective_offline(cli_offline: bool, dir: &Path) -> bool {
    carrot_query::config::CarrotConfig::load_or_default(dir).effective_offline(cli_offline)
}

/// `CARROT_CODEGEN_UNITS`: split code generation into exactly this many units instead of choosing by size. The
/// conformance suite runs with it set to check that a split program behaves like an unsplit one.
fn env_codegen_units() -> Option<usize> {
    std::env::var("CARROT_CODEGEN_UNITS").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| *n > 0)
}

/// The value of an option: the part after `=` when written inline, otherwise the next argument.
fn option_value(
    it: &mut std::slice::Iter<'_, String>,
    inline: Option<&str>,
    option: &str,
    what: &str,
) -> Result<String, String> {
    match inline {
        Some(value) => Ok(value.to_string()),
        None => it.next().cloned().ok_or_else(|| format!("`{option}` needs {what}")),
    }
}

/// A flag that takes no value; `--release=yes` is a usage error rather than being ignored.
fn flag_without_value(option: &str, inline: Option<&str>) -> Result<bool, String> {
    match inline {
        Some(_) => Err(format!("`{option}` takes no value")),
        None => Ok(true),
    }
}

pub(crate) fn parse_format(value: &str) -> Result<DiagnosticFormat, String> {
    match value {
        "human" => Ok(DiagnosticFormat::Human),
        "short" => Ok(DiagnosticFormat::Short),
        "json" => Ok(DiagnosticFormat::Json),
        "sarif" => Ok(DiagnosticFormat::Sarif),
        _ => Err(format!("unknown diagnostic format `{value}` (expected human, short, json, or sarif)")),
    }
}

fn parse_test_format(value: &str) -> Result<TestFormat, String> {
    match value {
        "human" => Ok(TestFormat::Human),
        "json" => Ok(TestFormat::Json),
        _ => Err(format!("unknown test format `{value}` (expected human or json)")),
    }
}

/// `--shard <i>/<n>`: the i-th of n slices, counted from 1.
fn parse_shard(value: &str) -> Result<(usize, usize), String> {
    let bad = || format!("`--shard` needs `<i>/<n>` with 1 <= i <= n, got `{value}`");
    let (index, count) = value.split_once('/').ok_or_else(bad)?;
    let index: usize = index.parse().map_err(|_| bad())?;
    let count: usize = count.parse().map_err(|_| bad())?;
    if index == 0 || count == 0 || index > count {
        return Err(bad());
    }
    Ok((index, count))
}

pub(crate) fn parse_color(value: &str) -> Result<ColorChoice, String> {
    match value {
        "auto" => Ok(ColorChoice::Auto),
        "always" => Ok(ColorChoice::Always),
        "never" => Ok(ColorChoice::Never),
        _ => Err(format!("unknown color choice `{value}` (expected auto, always, or never)")),
    }
}

pub(crate) fn parse_number(option: &str, value: &str) -> Result<usize, String> {
    value.parse::<usize>().map_err(|_| format!("`{option}` needs a non-negative number, got `{value}`"))
}

/// The compiler runs on a thread with a large stack: the interpreter recurses once per nested expression
/// and call it evaluates, up to the call depth `spec/const-eval.md` (CE8) allows.
const COMPILER_STACK: usize = 1 << 30;

fn main() -> ExitCode {
    match std::thread::Builder::new().name("carrot".into()).stack_size(COMPILER_STACK).spawn(driver_main) {
        Ok(handle) => handle.join().unwrap_or(ExitCode::from(101)),
        Err(e) => {
            eprintln!("error: cannot start the compiler thread: {e}");
            ExitCode::from(2)
        }
    }
}

/// `carrot lsp`: the language server on standard input and output (`spec/lsp.md`). The exit code is the protocol's:
/// 0 after `shutdown` and `exit`, 1 when the client exits without shutting down or the input closes first.
fn lsp(args: &[String]) -> ExitCode {
    if let Some(other) = args.iter().find(|a| *a != "--stdio") {
        return cli::usage_error(
            "lsp",
            &format!("unknown argument `{other}` for `carrot lsp` (it speaks LSP on standard input and output)"),
        );
    }
    ExitCode::from(carrot_lsp::serve_stdio() as u8)
}

/// `carrot dap`: the Debug Adapter Protocol server on standard input and output (`spec/debug.md`, DBG11). It
/// forwards to lldb-dap and builds a launch request's `target` with this very executable.
fn dap(args: &[String]) -> ExitCode {
    if let Some(other) = args.iter().find(|a| *a != "--stdio") {
        return cli::usage_error(
            "dap",
            &format!("unknown argument `{other}` for `carrot dap` (it speaks DAP on standard input and output)"),
        );
    }
    let driver = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("carrot"));
    ExitCode::from(carrot_dap::serve_stdio_with_driver(driver) as u8)
}

fn driver_main() -> ExitCode {
    let mut argv: Vec<String> = std::env::args().skip(1).collect();
    // The toolchain manager's proxy handles `toolchain` and `+toolchain` before it runs a compiler, so reaching here
    // means this compiler was run directly (`spec/toolchain.md` TC9).
    if let Some(first) = argv.first().filter(|a| *a == "toolchain" || a.starts_with('+')) {
        eprintln!(
            "error: `carrot {first}` belongs to the toolchain manager, and this carrot is a compiler run directly, not \
             the manager's proxy; install Carrot with install.sh or install.ps1 to manage toolchains"
        );
        return ExitCode::from(2);
    }
    let jit_child = argv.first().is_some_and(|arg| arg == dev_backend::JIT_CHILD);
    if jit_child {
        argv[0] = "run".to_string();
    }
    let command = match cli::route(&argv) {
        cli::Route::Exit(code) => return code,
        cli::Route::Command(command) => command,
    };
    // From here on the command's name is its canonical one (`r` is `run`), and an omitted target is `.`.
    argv[0] = command.clone();
    let argv = cli::with_default_target(argv);
    let rest = &argv[1..];
    match command.as_str() {
        "fmt" => return fmt::run(rest),
        "check" if !watch::asks_for_watch(rest) => {
            set_one_shot(true);
            return check::run(rest);
        }
        "asm" => {
            set_one_shot(true);
            return asm::run(rest);
        }
        "bloat" => {
            set_one_shot(true);
            return bloat::run(rest);
        }
        "expand" => {
            set_one_shot(true);
            return expand::run(rest);
        }
        "explain" => return explain(rest),
        "commands" => return cli::commands(rest),
        "completions" => return completions::run_completions(rest),
        "man" => return completions::run_man(rest),
        "bindgen" => {
            set_one_shot(true);
            return bindgen::run(rest);
        }
        "lint" => return lint::run(rest),
        "fix" => return fix::run(rest),
        "ssr" => return refactor::run_ssr(rest),
        "refactor" => return refactor::run_refactor(rest),
        "doc" => {
            set_one_shot(true);
            return doc::run(rest);
        }
        "std" => {
            set_one_shot(true);
            return doc::run_std(rest);
        }
        "debug" => {
            set_one_shot(true);
            return debug::run(rest);
        }
        "profile" => {
            set_one_shot(true);
            return cpu_profile::run(rest);
        }
        "new" => return new::run(rest),
        "init" => return new::run_init(rest),
        "add" => return add::run(rest),
        "remove" => return remove::run(rest),
        "clean" => return clean::run(rest),
        "package" => return pack::run(rest),
        "vendor" => return vendor::run(rest),
        "install" => return install::run(rest),
        "uninstall" => return install::run_uninstall(rest),
        "update" => return pkg_query::run_update(rest),
        "tree" => return pkg_query::run_tree(rest),
        "audit" => return pkg_query::run_audit(rest),
        "deny" => return pkg_query::run_deny(rest),
        "metadata" => return pkg_query::run_metadata(rest),
        "login" => return registry::run_login(rest),
        "logout" => return registry::run_logout(rest),
        "owner" => return registry::run_owner(rest),
        "info" => return registry::run_info(rest),
        "publish" => return registry::run_publish(rest),
        "yank" => return registry::run_yank(rest),
        "search" => return registry::run_search(rest),
        "lsp" => return lsp(rest),
        "dap" => return dap(rest),
        "repl" => return repl::run(rest),
        "watch" => return watch::run_watch(rest),
        "build" | "run" | "test" | "check" if watch::asks_for_watch(rest) => return watch::run_flagged(&command, rest),
        _ => {}
    }
    let mut args = match parse_args(&argv) {
        Ok(a) => a,
        Err(msg) => return cli::usage_error(&command, &msg),
    };
    // The platform to build for, before anything reads a target fact (`spec/cross-compilation.md`, XC2).
    carrot_tir::target::set(args.cross);
    // The profile is read before the scope: a member build reuses the target's profile.
    if matches!(args.command.as_str(), "build" | "run" | "test" | "bench") {
        let flags = workspace::Flags { packages: &args.packages, workspace: args.workspace, exclude: &args.exclude };
        let graph = matches!(args.command.as_str(), "test" | "bench");
        match workspace::choose(&args.target, flags, graph) {
            Ok(scope) => args.scope = scope,
            Err(workspace::Failure::Usage(message)) => return cli::usage_error(&args.command, &message),
            Err(workspace::Failure::Error(message)) => {
                eprintln!("error: {message}");
                return ExitCode::from(1);
            }
        }
    }
    let default_profile = match command.as_str() {
        "test" => "test",
        "bench" => "bench",
        _ => "dev",
    };
    let profile = match profile::resolve_for_command(
        &command,
        &args.target,
        args.profile_name.as_deref(),
        default_profile,
        args.opt_level,
    ) {
        Ok(profile) => profile,
        Err(code) => return code,
    };
    args.profile = profile;
    let emit = (!args.emit.is_empty()).then(|| emit::Emit {
        kinds: args.emit.clone(),
        asm_syntax: args.asm_syntax,
        skip_link: false,
    });
    let options = CompileOptions {
        profile: args.profile.clone(),
        debug: args.debug || args.profile_alloc,
        profile_alloc: args.profile_alloc,
        profile_cpu: false,
        strip: args.strip,
        lto: args.lto,
        pgo_generate: args.pgo_generate,
        pgo_use: args.pgo_use.as_deref(),
        emit_ir: args.emit_ir.as_deref(),
        emit: emit.as_ref(),
        check_only: false,
        incremental: true,
        link_libs: &args.link_libs,
        mode: if args.tests { EntryMode::Test } else { EntryMode::Build },
        diagnostics: &args.diagnostics,
        const_steps: args.const_steps,
        emit_deps: args.emit_deps.as_deref(),
        report_clean: args.command == "build",
        run_build_scripts: true,
        locked: args.locked,
        features: args.features.clone(),
        offline: effective_offline(args.offline, &args.target),
        jobs: jobs_or_default(args.jobs),
        sanitize: args.sanitize,
        fuzz_target: None,
        verbose: args.verbose && matches!(args.command.as_str(), "build" | "run"),
    };
    if jit_child || args.jit || args.backend == Some(dev_backend::Backend::Cranelift) {
        return dev_backend::dispatch(&args, &options, &argv, jit_child);
    }
    match args.command.as_str() {
        "build" => build(&args, &options),
        "run" => run(&args, &options),
        "bench" => bench_runner::run(&args),
        "fuzz" => fuzz_runner::run(&args),
        _ => test_runner::run(&args),
    }
}

/// `carrot explain`: prints the reference entry for one error code or lint, or lists them. The text comes from the
/// same pages `carrot_test_driver check_error_docs` and `carrot_test_driver check_lint` compile examples from (issues #437, #781).
fn explain(args: &[String]) -> ExitCode {
    match args {
        [] => {
            print!("{}", code_list());
            ExitCode::SUCCESS
        }
        [code] => match explain_section(code) {
            Some(section) => {
                println!("{section}");
                if let Some(url) = carrot_diag::explain_url(code) {
                    println!("\nOnline: {url}");
                }
                ExitCode::SUCCESS
            }
            None => cli::usage_error("explain", &format!("unknown error code or lint `{code}`")),
        },
        _ => cli::usage_error("explain", "`explain` takes one error code or lint"),
    }
}

/// The section of the error reference for `code`, as `carrot explain` prints it: the page
/// `carrot_test_driver check_error_docs` checks, read through `carrot_diag` so the REPL's `:explain` prints the same text.
fn explain_section(code: &str) -> Option<String> {
    carrot_diag::explain_section(code)
}

/// Every heading in the reference, one per line, as `E0001: Syntax error`.
fn code_list() -> String {
    carrot_diag::code_list()
}

/// `carrot build`: one executable per selected package that has a `src/main.ct` (`spec/workspaces.md`, WS9). A
/// package outside a workspace is built as before, into the working directory. A member's executable goes under its
/// own `target/carrot/<profile>/`. The first build that fails stops the command.
fn build(args: &Args, options: &CompileOptions) -> ExitCode {
    if let Some(format) = args.timings {
        let out_path = args.timings_out.clone().unwrap_or_else(|| timings::default_output_path(&args.target, format));
        timings::begin(format, out_path, options.profile.name.clone());
    }
    let code = build_inner(args, options);
    match timings::finish() {
        Ok(Some(path)) => {
            if !args.diagnostics.quiet {
                eprintln!("timings: wrote {}", path.display());
            }
            code
        }
        Ok(None) => code,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::from(1)
        }
    }
}

fn build_inner(args: &Args, options: &CompileOptions) -> ExitCode {
    if args.example.is_some() || args.examples {
        return build_examples(args, options);
    }
    if args.all_targets {
        return build_all_targets(args, options);
    }
    let workspace::Scope::Members { members, named, .. } = &args.scope else {
        set_one_shot(true);
        if args.lib_only {
            if library::dir_is_library(&args.target) {
                return match compile(&args.target, Path::new("."), args.output.as_deref(), options) {
                    Ok(_) => ExitCode::SUCCESS,
                    Err(code) => code,
                };
            }
            eprintln!(
                "error: {} has no library target to build with `--lib`: `--lib` builds a `[lib]` package's \
                 artifact (spec/library.md); use `carrot check --lib` to check the library modules of a \
                 package without one",
                args.target.display()
            );
            return ExitCode::from(1);
        }
        if let Some(ref bin_name) = args.bin_target {
            return match compile_bin(&args.target, Path::new("."), args.output.as_deref(), options, Some(bin_name)) {
                Ok(_) => ExitCode::SUCCESS,
                Err(code) => code,
            };
        }
        if args.target.is_dir() && args.target.join("carrot.toml").is_file() {
            match package_bin_targets(&args.target) {
                Ok(bins) if bins.len() > 1 || args.bins => {
                    if bins.is_empty() {
                        eprintln!("error: {} has no binary targets to build with `--bins`", args.target.display());
                        return ExitCode::from(1);
                    }
                    if args.output.is_some() && bins.len() > 1 {
                        return cli::usage_error(
                            "build",
                            "`-o` names one file, and this package has multiple binary targets",
                        );
                    }
                    for bin in &bins {
                        let output = (bins.len() == 1).then_some(args.output.as_deref()).flatten();
                        if let Err(code) = compile_bin(&args.target, Path::new("."), output, options, Some(&bin.name)) {
                            return code;
                        }
                    }
                    return ExitCode::SUCCESS;
                }
                Ok(bins) if bins.len() == 1 => {
                    return match compile_bin(
                        &args.target,
                        Path::new("."),
                        args.output.as_deref(),
                        options,
                        Some(&bins[0].name),
                    ) {
                        Ok(_) => ExitCode::SUCCESS,
                        Err(code) => code,
                    };
                }
                Ok(_) => {}
                Err(message) => {
                    eprintln!("error: {message}");
                    return ExitCode::from(1);
                }
            }
        }
        return match compile_bin_with_policy(
            &args.target,
            Path::new("."),
            args.output.as_deref(),
            options,
            None,
            dev_backend::automatic_requested(args, options),
        ) {
            Ok(_) => ExitCode::SUCCESS,
            Err(code) => code,
        };
    };
    // `--bin` and `--lib` name one kind of target in every selected member (BT11).
    if args.bin_target.is_some() || args.lib_only {
        let profile = &options.profile.dir;
        set_one_shot(true);
        for member in members {
            let out_dir = carrot_query::workspace::target_dir(&member.dir).join("carrot").join(profile).join("bin");
            if let Err(e) = std::fs::create_dir_all(&out_dir) {
                eprintln!("error: cannot create {}: {e}", package::source_path_text(&out_dir));
                return ExitCode::from(1);
            }
            let result = if let Some(ref bin_name) = args.bin_target {
                compile_bin(&member.dir, &out_dir, None, options, Some(bin_name))
            } else if library::dir_is_library(&member.dir) {
                compile(&member.dir, &out_dir, None, options)
            } else {
                eprintln!(
                    "error: `{}` has no library target to build with `--lib`: `--lib` builds a `[lib]` \
                     package's artifact (spec/library.md)",
                    member.name
                );
                return ExitCode::from(1);
            };
            if let Err(code) = result {
                return code;
            }
        }
        return ExitCode::SUCCESS;
    }
    let mut entries = Vec::new();
    for member in members {
        // A member builds when it has a binary target (`src/main.ct`, `src/bin/*.ct`, `[[bin]]`), or a static or shared `[lib]` (`spec/library.md`, LB10).
        let bins = package_bin_targets(&member.dir).unwrap_or_default();
        if !bins.is_empty() || library::dir_is_library(&member.dir) {
            entries.push((member, bins));
        } else if named.contains(&member.name) {
            eprintln!("error: `{}` has no src/main.ct to build, and `-p` names it", member.name);
            return ExitCode::from(1);
        } else if !options.diagnostics.quiet {
            eprintln!("note: skipped {}: it has no src/main.ct", member.name);
        }
    }
    if entries.is_empty() {
        eprintln!("error: no selected package has a src/main.ct to build");
        return ExitCode::from(1);
    }
    let total_outputs: usize = entries.iter().map(|(_, bins)| bins.len().max(1)).sum();
    let one_file = args.output.is_some() || args.emit_ir.is_some() || args.emit_deps.is_some();
    if one_file && total_outputs > 1 {
        return cli::usage_error(
            "build",
            "`-o`, `--emit-ir`, and `--emit-deps` name one file: select one package with `-p` (this build selects several)",
        );
    }
    // The profile is the one resolved from the target: a workspace root defines the profiles its members build with
    // (`spec/profiles.md`, `spec/workspaces.md`).
    let profile = &options.profile.dir;
    for (member, bins) in entries {
        let out_dir = carrot_query::workspace::target_dir(&member.dir).join("carrot").join(profile).join("bin");
        if let Err(e) = std::fs::create_dir_all(&out_dir) {
            eprintln!("error: cannot create {}: {e}", package::source_path_text(&out_dir));
            return ExitCode::from(1);
        }
        if bins.is_empty() {
            if let Err(code) = compile(&member.dir, &out_dir, args.output.as_deref(), options) {
                return code;
            }
        } else {
            for bin in bins {
                if let Err(code) = compile_bin(&member.dir, &out_dir, args.output.as_deref(), options, Some(&bin.name))
                {
                    return code;
                }
            }
        }
    }
    ExitCode::SUCCESS
}

/// `carrot build --all-targets` (BT11): every binary, every example, and a `[lib]` package's artifact, in
/// member order for a workspace. Each target is built even when an earlier one failed — its diagnostics are
/// printed by its own compile — and the run ends with one summary naming the targets that failed.
fn build_all_targets(args: &Args, options: &CompileOptions) -> ExitCode {
    set_one_shot(true);
    let profile = &options.profile.dir;
    let mut failed: Vec<String> = Vec::new();
    let mut total = 0usize;
    if let workspace::Scope::Members { members, .. } = &args.scope {
        if args.output.is_some() {
            return cli::usage_error("build", "`-o` names one file: it cannot combine with `--all-targets`");
        }
        for member in members {
            let out_dir = carrot_query::workspace::target_dir(&member.dir).join("carrot").join(profile).join("bin");
            let (built, bad) = build_all_targets_in(options, &member.dir, &out_dir);
            total += built;
            failed.extend(bad);
        }
    } else {
        if args.output.is_some() {
            return cli::usage_error("build", "`-o` names one file: it cannot combine with `--all-targets`");
        }
        let (built, bad) = build_all_targets_in(options, &args.target, Path::new("."));
        total = built;
        failed = bad;
    }
    if total == 0 && failed.is_empty() {
        eprintln!("error: {} has no targets to build with `--all-targets`", args.target.display());
        return ExitCode::from(1);
    }
    if failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        eprintln!(
            "error: `carrot build --all-targets`: {} of {total} targets failed: {}",
            failed.len(),
            failed.join(", ")
        );
        ExitCode::from(1)
    }
}

/// Builds every buildable target of one package (BT11): its binaries into `bins_out`, its examples beside
/// them, and its `[lib]` artifact when it is a library package. Returns how many targets were attempted and
/// the labels of those that failed.
fn build_all_targets_in(options: &CompileOptions, pkg_dir: &Path, bins_out: &Path) -> (usize, Vec<String>) {
    let mut total = 0usize;
    let mut failed: Vec<String> = Vec::new();
    let bins = match package_bin_targets(pkg_dir) {
        Ok(bins) => bins,
        Err(message) => {
            eprintln!("error: {message}");
            return (0, vec![format!("package {}", pkg_dir.display())]);
        }
    };
    if let Err(e) = std::fs::create_dir_all(bins_out) {
        eprintln!("error: cannot create {}: {e}", bins_out.display());
        return (0, vec![format!("package {}", pkg_dir.display())]);
    }
    for bin in &bins {
        total += 1;
        if compile_bin(pkg_dir, bins_out, None, options, Some(&bin.name)).is_err() {
            failed.push(format!("bin {}", bin.name));
        }
    }
    if library::dir_is_library(pkg_dir) {
        total += 1;
        if compile(pkg_dir, bins_out, None, options).is_err() {
            failed.push("lib".to_string());
        }
    }
    let target_root = carrot_query::workspace::target_dir(pkg_dir).join("carrot").join(&options.profile.dir);
    let stage_root = target_root.join("targets");
    let examples_out = target_root.join("examples");
    for example in targets::discover(pkg_dir, targets::TargetKind::Example) {
        total += 1;
        let label = format!("example {}", example.name);
        let staged = match targets::stage_wrapper(pkg_dir, &example, &stage_root) {
            Ok(dir) => dir,
            Err(message) => {
                eprintln!("error: {message}");
                failed.push(label);
                continue;
            }
        };
        if let Err(e) = std::fs::create_dir_all(&examples_out) {
            eprintln!("error: cannot create {}: {e}", examples_out.display());
            failed.push(label);
            continue;
        }
        let out_path = examples_out.join(&example.name).with_extension(platform::exe_extension());
        if compile(&staged, &examples_out, Some(&out_path), options).is_err() {
            failed.push(label);
        }
    }
    (total, failed)
}

pub(crate) fn package_bin_targets(dir: &Path) -> Result<Vec<package::ResolvedBin>, String> {
    let manifest_path = dir.join("carrot.toml");
    if !manifest_path.is_file() {
        return Ok(Vec::new());
    }
    let manifest = package::parse_manifest(&manifest_path)?;
    package::discover_bin_targets(dir, &manifest)
}

fn run(args: &Args, options: &CompileOptions) -> ExitCode {
    // `carrot run` runs one program, so the selection must name exactly one member (WS10).
    if let workspace::Scope::Members { members, .. } = &args.scope {
        let [member] = members.as_slice() else {
            let names: Vec<&str> = members.iter().map(|member| member.name.as_str()).collect();
            return cli::usage_error(
                "run",
                &format!(
                    "`carrot run` runs one program: select one package with `-p` (this selects {})",
                    names.join(", ")
                ),
            );
        };
        if !member.dir.join("src").join("main.ct").is_file() {
            eprintln!("error: `{}` has no src/main.ct to run", member.name);
            return ExitCode::from(1);
        }
        let mut single = args.clone();
        single.target = member.dir.clone();
        single.scope = workspace::Scope::Standalone;
        return run(&single, options);
    }
    // A one-file target that makes itself a script runs from a content-addressed cache (`spec/scripts.md`, SC5).
    if let Some(code) = scripts::run_script(args, options) {
        return code;
    }
    // `--example <name>`: stage, build, and run one example under `examples/` (issue #349).
    if let Some(ref ex_name) = args.example {
        return run_example(args, options, ex_name);
    }
    // A library has no entry point to run; `carrot build` writes its artifact (`spec/library.md`, LB3).
    // `--bin <name>` names a binary of a package that is also a library's source, so it runs that binary.
    if args.bin_target.is_none() && library::dir_is_library(&args.target) {
        eprintln!(
            "error: {} has no entry point: it is a library, and `carrot build` writes its artifact",
            args.target.display()
        );
        return ExitCode::from(1);
    }
    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: cannot create a temporary directory: {e}");
            return ExitCode::from(2);
        }
    };
    set_one_shot(true);
    let exe = match compile_bin_with_policy(
        &args.target,
        &dir.path,
        None,
        options,
        args.bin_target.as_deref(),
        dev_backend::automatic_requested(args, options),
    ) {
        Ok(compiled) => compiled.exe,
        Err(code) => return code,
    };
    let trace_path = args.profile_alloc.then(|| dir.path.join("alloc_profile.bin"));
    let mut cmd = match program_command(&exe) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(2);
        }
    };
    cmd.args(&args.program_args);
    if let Some(ref trace) = trace_path {
        cmd.env("CARROT_ALLOC_PROFILE_OUT", trace);
    }
    let status = match cmd.status() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot run {}: {e}", exe.display());
            return ExitCode::from(2);
        }
    };
    if let Some(ref trace) = trace_path
        && let Err(e) = alloc_profile::finish(trace, args.profile_alloc_flamegraph.as_deref())
    {
        eprintln!("error: {e}");
        return ExitCode::from(2);
    }
    ExitCode::from(exit_code_of(status))
}

/// Builds one (`--example <name>`) or all (`--examples`) example targets under `examples/` (issue #349).
fn build_examples(args: &Args, options: &CompileOptions) -> ExitCode {
    let pkg_dir = &args.target;
    let selected = if let Some(ref name) = args.example {
        match targets::find_by_name(pkg_dir, targets::TargetKind::Example, name) {
            Ok(t) => vec![t],
            Err(msg) => {
                eprintln!("error: {msg}");
                return ExitCode::from(1);
            }
        }
    } else {
        let all = targets::discover(pkg_dir, targets::TargetKind::Example);
        if all.is_empty() {
            eprintln!("error: no examples found under `{}`", pkg_dir.join("examples").display());
            return ExitCode::from(1);
        }
        all
    };
    let target_root = carrot_query::workspace::target_dir(pkg_dir).join("carrot").join(&options.profile.dir);
    let stage_root = target_root.join("targets");
    let out_dir = target_root.join("examples");
    if let Err(e) = std::fs::create_dir_all(&out_dir) {
        eprintln!("error: cannot create {}: {e}", out_dir.display());
        return ExitCode::from(2);
    }
    set_one_shot(true);
    for ex in &selected {
        let staged = match targets::stage_wrapper(pkg_dir, ex, &stage_root) {
            Ok(dir) => dir,
            Err(msg) => {
                eprintln!("error: {msg}");
                return ExitCode::from(1);
            }
        };
        let out_path =
            args.output.clone().unwrap_or_else(|| out_dir.join(&ex.name).with_extension(platform::exe_extension()));
        if let Err(code) = compile(&staged, &out_dir, Some(&out_path), options) {
            return code;
        }
    }
    ExitCode::SUCCESS
}

/// Stages, builds, and runs `--example <name>` (issue #349).
fn run_example(args: &Args, options: &CompileOptions, name: &str) -> ExitCode {
    let pkg_dir = &args.target;
    let ex = match targets::find_by_name(pkg_dir, targets::TargetKind::Example, name) {
        Ok(t) => t,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::from(1);
        }
    };
    let stage_root =
        carrot_query::workspace::target_dir(pkg_dir).join("carrot").join(&options.profile.dir).join("targets");
    let staged = match targets::stage_wrapper(pkg_dir, &ex, &stage_root) {
        Ok(dir) => dir,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::from(1);
        }
    };
    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: cannot create a temporary directory: {e}");
            return ExitCode::from(2);
        }
    };
    set_one_shot(true);
    let exe = match compile(&staged, &dir.path, None, options) {
        Ok(compiled) => compiled.exe,
        Err(code) => return code,
    };
    let mut cmd = match program_command(&exe) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(2);
        }
    };
    cmd.args(&args.program_args);
    match cmd.status() {
        Ok(s) => ExitCode::from(exit_code_of(s)),
        Err(e) => {
            eprintln!("error: cannot run {}: {e}", exe.display());
            ExitCode::from(2)
        }
    }
}

pub(crate) fn program_command(exe: &Path) -> Result<Command, String> {
    if platform::wasi() {
        wasm::program(exe)
    } else if platform::browser() {
        browser_wasm::program(exe)
    } else {
        Ok(Command::new(exe))
    }
}

pub(crate) fn exit_code_of(status: std::process::ExitStatus) -> u8 {
    if let Some(code) = status.code() {
        // Windows exit codes are 32-bit; keep a failure a failure when truncating.
        let low = (code & 0xff) as u8;
        return if code != 0 && low == 0 { 1 } else { low };
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        if let Some(signal) = status.signal() {
            return 128u8.wrapping_add(signal as u8);
        }
    }
    1
}

/// The options of one compilation.
#[derive(Clone)]
pub(crate) struct CompileOptions<'a> {
    /// The resolved build profile: optimization level, debug info, assertions, overflow checks, and panic
    /// strategy (`spec/profiles.md`).
    pub(crate) profile: profile::Profile,
    /// Emit source-level debug information.
    pub(crate) debug: bool,
    /// Install the allocation-profiling tracking allocator (`carrot run --profile-alloc`).
    pub(crate) profile_alloc: bool,
    pub(crate) profile_cpu: bool,
    /// Strip the executable.
    pub(crate) strip: bool,
    /// Emit bitcode and link with `-flto`.
    pub(crate) lto: bool,
    /// Instrument for PGO.
    pub(crate) pgo_generate: bool,
    /// Use this profile for PGO.
    pub(crate) pgo_use: Option<&'a Path>,
    pub(crate) emit_ir: Option<&'a Path>,
    /// The artifacts `--emit` asked for (`spec/inspect.md`, INS7); `None` writes none.
    pub(crate) emit: Option<&'a emit::Emit>,
    /// No code is generated from the checked program, and nothing shows the value of a constant.
    pub(crate) check_only: bool,
    /// Reuse what the last command checked of the package, and keep what this one checks (`spec/query.md`, QL13): the
    /// commands that build or check a package do, and the ones that only read it write nothing in it.
    pub(crate) incremental: bool,
    pub(crate) link_libs: &'a [String],
    /// `carrot test`: declare and check the package's `test` blocks, and emit the test dispatcher instead of
    /// `main`. `carrot bench` does the same for `bench` blocks (`EntryMode::Bench`).
    pub(crate) mode: EntryMode,
    /// How diagnostics are rendered (format, color, width, and limit).
    pub(crate) diagnostics: &'a DiagnosticOptions,
    /// The step budget of each compile-time evaluation; `None` is the default (`spec/const-eval.md`, CE8).
    pub(crate) const_steps: Option<u64>,
    /// Where to list the files `embed` read; `None` writes nothing.
    pub(crate) emit_deps: Option<&'a Path>,
    /// Write a SARIF log even when the build found nothing (`carrot build` only).
    pub(crate) report_clean: bool,
    /// Run the package's `build.ct` (and its granted dependencies' scripts) before reading sources. A build
    /// script's own compilation passes `false`, so a script cannot run another script (BS3).
    pub(crate) run_build_scripts: bool,
    /// `--locked`: a `carrot.lock` that does not match the manifests is an error instead of being rewritten
    /// (`spec/packages.md`, PKG8).
    pub(crate) locked: bool,
    /// The features the entry package enables (`spec/packages.md`, PKG29).
    pub(crate) features: carrot_query::package::FeatureRequest,
    /// `--offline`: a git package comes from the cache or `vendor/`, and nothing is fetched (PKG24).
    pub(crate) offline: bool,
    /// The most threads parsing and code generation use (`-j`); 0 is the machine's parallelism.
    pub(crate) jobs: usize,
    /// The sanitizers to instrument for and link (`--sanitize`, `spec/sanitizers.md`).
    pub(crate) sanitize: carrot_codegen::Sanitizers,
    /// With [`EntryMode::Fuzz`], the fuzz target the binary is built for (`spec/fuzz.md`, FZ3).
    pub(crate) fuzz_target: Option<&'a str>,
    /// `-v` on `carrot build` and `carrot run`: print each phase of the compilation and each codegen unit, with its
    /// time, to standard error (`spec/build-tool.md`). Quiet output (`-q`) is in the diagnostic options.
    pub(crate) verbose: bool,
}

/// What a successful compilation produced: the executable, its `test` blocks and `bench` blocks (empty for a
/// normal build), and the files a build script declared as its inputs (empty when there was no script).
pub(crate) struct Compiled {
    pub(crate) exe: PathBuf,
    pub(crate) tests: Vec<carrot_tir::TestEntry>,
    /// Where each test is declared, in the order of `tests`.
    pub(crate) test_sites: Vec<Site>,
    /// `#[before_all]` / `#[after_all]` hooks in dispatcher order (#1231).
    pub(crate) test_hooks: Vec<carrot_tir::TestHookEntry>,
    /// The `bench` blocks of a bench build, empty for every other build.
    pub(crate) benches: Vec<carrot_tir::BenchEntry>,
    /// Where each bench is declared, in the order of `benches`.
    pub(crate) bench_sites: Vec<Site>,
    /// The `fuzz` targets of a test or fuzz build, empty for every other build (`spec/fuzz.md`).
    pub(crate) fuzzes: Vec<carrot_tir::FuzzEntry>,
    /// Where each fuzz target is declared, in the order of `fuzzes`.
    pub(crate) fuzz_sites: Vec<Site>,
    pub(crate) build_inputs: Vec<String>,
}

impl Compiled {
    /// A program built without its front end: nothing but the executable is known of it.
    pub(crate) fn program(exe: PathBuf) -> Compiled {
        Compiled {
            exe,
            tests: Vec::new(),
            test_sites: Vec::new(),
            test_hooks: Vec::new(),
            benches: Vec::new(),
            bench_sites: Vec::new(),
            fuzzes: Vec::new(),
            fuzz_sites: Vec::new(),
            build_inputs: Vec::new(),
        }
    }
}

/// The source file and line a `test` or `bench` block is declared at.
pub(crate) struct Site {
    pub(crate) file: String,
    pub(crate) line: u32,
}

/// Everything the front end produced: the loaded packages, the parsed files, the type-checked program, and the
/// diagnostics (errors and warnings) of parsing, checking, and compile-time evaluation.
pub(crate) struct FrontEnd {
    pub(crate) loaded: package::Workspace,
    /// One entry per source file, indexed by `FileId`: the file's path and whether it is embedded in the driver.
    pub(crate) files: Vec<(PathBuf, bool)>,
    /// The parsed files, in `FileId` order.
    pub(crate) parsed: Vec<(carrot_diag::FileId, carrot_syntax::ast::File)>,
    /// The checked libraries among `loaded`, to compile their code apart (`spec/ctlib.md`, CL14).
    pub(crate) libraries: carrot_query::Libraries,
    pub(crate) sources: SourceMap,
    /// `None` when a file has syntax errors: the other modules are still checked and reported, but the tree is partial.
    pub(crate) program: Option<carrot_tir::Program>,
    pub(crate) diags: Diagnostics,
    pub(crate) script_inputs: Vec<String>,
    /// The shim libraries of the bound Rust crates, which the program links after `--link-lib`'s.
    pub(crate) rust_libs: Vec<String>,
    /// Recorded front-end phase timings when `carrot build --timings` is active.
    pub(crate) phases: Vec<timings::PhaseTiming>,
}

/// `-v`: the wall time of each phase of one compilation, printed to standard error as the phase ends. Made at the
/// start of a sequence of phases; each [`Phases::mark`] ends the phase that began at the previous mark.
pub(crate) struct Phases {
    enabled: bool,
    record: bool,
    last: std::time::Instant,
    phase_start: std::time::Duration,
    recorded: Vec<timings::PhaseTiming>,
}

impl Phases {
    pub(crate) fn start(enabled: bool) -> Phases {
        let record = timings::is_active();
        Phases {
            enabled,
            record,
            last: std::time::Instant::now(),
            phase_start: if record { timings::session_elapsed() } else { std::time::Duration::ZERO },
            recorded: Vec::new(),
        }
    }

    /// Ends the phase `name`, and with `-v` prints how long it took.
    pub(crate) fn mark(&mut self, name: &'static str) {
        let now = std::time::Instant::now();
        let dur = now - self.last;
        if self.enabled {
            eprintln!("phase {name}: {}", format_ms(dur));
        }
        if self.record {
            self.recorded.push(timings::PhaseTiming {
                name,
                start: self.phase_start,
                duration: dur,
                subphases: Vec::new(),
                codegen_units: Vec::new(),
            });
            self.phase_start = timings::session_elapsed();
        }
        self.last = now;
    }

    pub(crate) fn attach_subphases(&mut self, subphases: Vec<timings::SubPhaseTiming>) {
        if let Some(last) = self.recorded.last_mut() {
            last.subphases = subphases;
        }
    }

    pub(crate) fn into_recorded(self) -> Vec<timings::PhaseTiming> {
        self.recorded
    }
}

/// A duration as milliseconds with two decimals, for `-v`: `12.34 ms`.
pub(crate) fn format_ms(duration: std::time::Duration) -> String {
    format!("{:.2} ms", duration.as_secs_f64() * 1000.0)
}

/// Resolves the dependencies of a package directory and brings its `carrot.lock` up to date before the package is
/// loaded (`spec/packages.md`, PKG8): git dependencies are fetched into the cache, and with `locked` a lockfile that
/// would change is an error. A one-file target has no lockfile. Errors are printed; the exit status is 1.
pub(crate) fn sync_dependencies(target: &Path, locked: bool, offline: bool, quiet: bool) -> Result<(), ExitCode> {
    if !target.join("carrot.toml").is_file() {
        return Ok(());
    }
    let offline = effective_offline(offline, target);
    match carrot_pkg::resolve::sync_with(target, carrot_pkg::resolve::Mode { locked, offline, quiet }) {
        Ok(_) => Ok(()),
        Err(message) => {
            eprintln!("error: {message}");
            Err(ExitCode::from(1))
        }
    }
}

/// Seeds a doc test's generated package `dir` from the documented package's pinned resolution and writes its own
/// `carrot.lock`, without touching the project's lockfile (#1783). Resolution uses the project lockfile as its
/// pins, so git dependencies stay on the documented package's commits and `--locked`/`--offline` still apply.
fn seed_doc_lock(dir: &Path, project_dir: &Path, options: &CompileOptions) -> Result<(), ExitCode> {
    let project_lock_dir = report_error(carrot_query::workspace::lock_dir(project_dir))?;
    let seed = report_error(carrot_query::lockfile::read(&project_lock_dir))?;
    let offline = effective_offline(options.offline, project_dir);
    let mode = carrot_pkg::resolve::Mode { locked: options.locked, offline, quiet: options.diagnostics.quiet };
    let resolution = report_error(carrot_pkg::resolve::resolve_with(dir, None, seed.as_ref(), mode))?;
    if !mode.quiet {
        for warning in &resolution.warnings {
            eprintln!("warning: {warning}");
        }
    }
    let lock_dir = report_error(carrot_query::workspace::lock_dir(dir))?;
    report_error(carrot_pkg::resolve::write(&lock_dir, &resolution.lock))
}

/// Prints a dependency-resolution error and turns it into the command's exit status.
fn report_error<T>(result: Result<T, String>) -> Result<T, ExitCode> {
    result.map_err(|message| {
        eprintln!("error: {message}");
        ExitCode::from(1)
    })
}

/// Replacement texts for source files, by path: `carrot lint --fix` checks the program it is about to write.
pub(crate) type SourceOverrides = std::collections::HashMap<PathBuf, String>;

/// Loads, parses, and checks `target` and returns what that produced, errors included. `Err` means the package could
/// not be loaded or read at all (already reported). Nothing is printed for diagnostics: the caller decides.
///
/// The parsing and checking is the query library's (`carrot_query::Db`), the same code a language server runs, so
/// the command line and a tool cannot disagree about a program (`spec/query.md`, QL4).
pub(crate) fn front_end(
    target: &Path,
    options: &CompileOptions,
    overrides: &SourceOverrides,
) -> Result<FrontEnd, ExitCode> {
    front_end_bin(target, options, overrides, None)
}

/// Like [`front_end`], for a doc test package whose lockfile is seeded from `project_dir`'s pinned resolution
/// (`spec/test-runner.md`, "Building one doc test"; #1783).
pub(crate) fn front_end_seeded(
    target: &Path,
    options: &CompileOptions,
    overrides: &SourceOverrides,
    project_dir: &Path,
) -> Result<FrontEnd, ExitCode> {
    seed_doc_lock(target, project_dir, options)?;
    open_front_end_impl(target, options, overrides, None, true)?.check(options)
}

/// Checks `target` through the compiler front end without printing to stderr, returning `Ok(())` when it compiles
/// cleanly or `Err((error_codes, rendered_text))` when it fails. Used by `#[should_not_compile]` tests (#1225).
pub(crate) fn front_end_diagnostics(
    target: &Path,
    mode: EntryMode,
    options: &CompileOptions,
) -> Result<(), (Vec<String>, String)> {
    let mut diag_opts = options.diagnostics.clone();
    diag_opts.color = ColorChoice::Never;
    let mut opts = options.clone();
    opts.mode = mode;
    opts.diagnostics = &diag_opts;
    match front_end(target, &opts, &SourceOverrides::default()) {
        Ok(fe) => {
            if fe.diags.has_errors() {
                let mut codes = Vec::new();
                for d in fe.diags.iter().filter(|d| d.severity == carrot_diag::Severity::Error) {
                    let c = d.code.0.to_string();
                    if !codes.contains(&c) {
                        codes.push(c);
                    }
                }
                let rendered = fe.diags.render_with(&fe.sources, &render_options(opts.diagnostics, false)).text;
                Err((codes, rendered))
            } else {
                Ok(())
            }
        }
        Err(_) => Err((Vec::new(), "front end failed to load target".to_string())),
    }
}

pub(crate) fn front_end_bin(
    target: &Path,
    options: &CompileOptions,
    overrides: &SourceOverrides,
    bin: Option<&str>,
) -> Result<FrontEnd, ExitCode> {
    open_front_end(target, options, overrides, bin)?.check(options)
}

/// Where the front end keeps what it checked of the package in `target` for its next run (`spec/query.md`, QL13): one
/// file for each way to check the package. `None` for a single file, and when `CARROT_INCREMENTAL` is `0`.
fn incremental_file(
    target: &Path,
    loaded: &package::Workspace,
    query: &carrot_query::Options,
    options: &CompileOptions,
    bin: Option<&str>,
) -> Option<PathBuf> {
    if !target.join("carrot.toml").is_file() || std::env::var_os("CARROT_INCREMENTAL").is_some_and(|v| v == "0") {
        return None;
    }
    let name = &loaded.packages[loaded.entry_package].name;
    let kind = if query.mode == EntryMode::Build { "build" } else { "test" };
    let checks = carrot_query::Options { jobs: 0, ..query.clone() };
    let triple = carrot_tir::target::current().triple();
    let way = carrot_sha256::hex(format!("{checks:?}\n{:?}\n{bin:?}\n{triple}", options.features).as_bytes());
    let dir = carrot_query::workspace::target_dir(target).join("carrot").join("incremental");
    Some(dir.join(format!("{name}-{kind}-{}.ctincr", &way[..16])))
}

/// A target with its dependencies resolved, its build scripts run, and its files read, before anything is checked.
pub(crate) struct Opened {
    loaded: package::Workspace,
    /// Per file, its path and whether it is held in memory, in `FileId` order.
    files: Vec<(PathBuf, bool)>,
    db: carrot_query::Db,
    query_options: carrot_query::Options,
    script_inputs: Vec<String>,
    rust_libs: Vec<String>,
    phases: Phases,
}

pub(crate) fn open_front_end(
    target: &Path,
    options: &CompileOptions,
    overrides: &SourceOverrides,
    bin: Option<&str>,
) -> Result<Opened, ExitCode> {
    open_front_end_impl(target, options, overrides, bin, false)
}

fn open_front_end_impl(
    target: &Path,
    options: &CompileOptions,
    overrides: &SourceOverrides,
    bin: Option<&str>,
    dependencies_synced: bool,
) -> Result<Opened, ExitCode> {
    // A library is checked the way `carrot check --tests` checks one: its `main` is not required, and its tests are
    // checked (`spec/library.md`, LB3). Only a build or a check asks for that; `test`, `bench`, and `fuzz` already do.
    let mode = if bin.is_none() && options.mode == EntryMode::Build && library::dir_is_library(target) {
        EntryMode::Test
    } else {
        options.mode
    };
    if options.verbose {
        eprintln!("compiling {}", target.display());
    }
    let mut phases = Phases::start(options.verbose);
    if !dependencies_synced {
        sync_dependencies(target, options.locked, options.offline, options.diagnostics.quiet)?;
        phases.mark("dependencies");
    }
    let mut loaded = match package::load_selected_bin(target, mode, &options.features, bin) {
        Ok(loaded) => loaded,
        Err(message) => {
            eprintln!("error: {message}");
            return Err(ExitCode::from(1));
        }
    };
    phases.mark("load");
    if platform::webassembly() {
        for package in &loaded.packages {
            if !package.link_libs.is_empty() || rust_build::has_crates(package) {
                let (feature, sections): (_, &[_]) = if !package.link_libs.is_empty() {
                    ("native libraries", &["[link]", ".link]"])
                } else {
                    ("Rust shims", &["[rust.crates]"])
                };
                let mut failure = build::Failure::new(
                    Code::WASM_NATIVE_FFI,
                    format!(
                        "target `{}` cannot link {feature} (required by package `{}`)",
                        carrot_tir::target::current().triple(),
                        package.name
                    ),
                );
                if let Some((path, line)) = package.dir.as_deref().and_then(|dir| build::manifest_line(dir, sections)) {
                    failure = failure.with_manifest(path, line, "native link requested here");
                }
                report_build_failure(&loaded, failure, options);
                return Err(ExitCode::from(1));
            }
        }
    }
    // Build scripts run first: a generated module must exist before the modules are read (`spec/build-scripts.md`,
    // BS3-BS4). A script's own compilation sets this flag to false, so there is no recursion.
    let mut script_inputs: Vec<String> = Vec::new();
    let mut rust_libs: Vec<String> = Vec::new();
    if options.run_build_scripts {
        match build::run(&mut loaded, options.profile.clone(), options) {
            Ok(outcome) => {
                script_inputs = outcome.inputs;
                rust_libs = outcome.link_libs;
                if platform::is_cross() && loaded.packages.iter().any(rust_build::has_crates) {
                    // The shim is built by `cargo` for the host (`spec/cross-compilation.md`, XC12).
                    eprintln!(
                        "error: `--target` does not work with Rust interop: a `[rust.crates]` shim is built for the \
                         host, not for `{}`",
                        carrot_tir::target::current().triple()
                    );
                    return Err(ExitCode::from(1));
                }
            }
            Err(failure) => {
                report_build_failure(&loaded, failure, options);
                return Err(ExitCode::from(1));
            }
        }
    }
    phases.mark("build scripts");

    // An override of a package's manifest is read for its edition: `carrot fix --migrate` checks the package under
    // the edition it is about to write before it writes anything (`spec/fix.md`, FX10).
    for package in &mut loaded.packages {
        let Some(dir) = &package.dir else { continue };
        let manifest = dir.join("carrot.toml");
        if let Some(text) = overrides.get(&manifest) {
            match package::parse_manifest_text(text, &manifest) {
                Ok(parsed) => package.edition = parsed.edition,
                Err(message) => {
                    eprintln!("error: {message}");
                    return Err(ExitCode::from(1));
                }
            }
        }
    }
    // One file per module, in module order: the ids the source map hands out are the ids `files` indexes.
    let mut file_info: Vec<(PathBuf, bool)> = Vec::new();
    for package in &loaded.packages {
        for module in &package.modules {
            file_info.push((module.file.clone(), module.text.is_some()));
        }
    }
    let mut query_options = carrot_query::Options {
        mode,
        release: !options.profile.debug_assertions,
        overflow_checks: options.profile.overflow_checks,
        debug_assertions: options.profile.debug_assertions,
        const_steps: options.const_steps,
        // A run asks once and exits: what it checked is worth keeping only on disk, for the next one.
        no_cache: true,
        jobs: options.jobs,
        // Methods of `std` instances that nothing names are not created (`spec/query.md`, QL12); `--emit` shows the
        // whole typed program, so it keeps them.
        lazy_methods: options.emit.is_none(),
        every_const: !options.check_only,
        keep_in: None,
    };
    if options.incremental && overrides.is_empty() && options.emit.is_none() {
        query_options.keep_in = incremental_file(target, &loaded, &query_options, options, bin);
        query_options.no_cache = query_options.keep_in.is_none();
    }
    match carrot_query::Db::from_workspace(&loaded, overrides, query_options.clone()) {
        Ok(db) => Ok(Opened { loaded, files: file_info, db, query_options, script_inputs, rust_libs, phases }),
        Err(message) => {
            eprintln!("error: {message}");
            Err(ExitCode::from(1))
        }
    }
}

impl Opened {
    /// Checks the program.
    fn check(self, options: &CompileOptions) -> Result<FrontEnd, ExitCode> {
        let Opened { loaded, files: file_info, mut db, query_options: _, script_inputs, rust_libs, mut phases } = self;
        // Nothing cancels a batch run, so the only failure here is a bug in the database itself.
        let analysis = match db.analyze() {
            Ok(analysis) => analysis,
            Err(cancelled) => {
                eprintln!("error: {cancelled}");
                return Err(ExitCode::from(1));
            }
        };
        phases.mark("parse and check");
        if options.verbose || timings::is_active() {
            let stats = db.stats();
            let t = stats.timings;
            if options.verbose {
                eprintln!("  parse ({} files): {}", stats.files_parsed.len(), format_ms(t.parse));
                eprintln!("  resolve: {}", format_ms(t.resolve));
                eprintln!(
                    "  check bodies ({} checked, {} cached): {}",
                    stats.body_checks,
                    stats.bodies_reused,
                    format_ms(t.check_bodies),
                );
                eprintln!("  memory checks: {}", format_ms(t.memory_checks));
                eprintln!("  const eval: {}", format_ms(t.const_eval));
            }
            if timings::is_active() {
                phases.attach_subphases(vec![
                    timings::SubPhaseTiming {
                        name: "parse",
                        duration: t.parse,
                        files: Some(stats.files_parsed.len()),
                        checked: None,
                        cached: None,
                    },
                    timings::SubPhaseTiming {
                        name: "resolve",
                        duration: t.resolve,
                        files: None,
                        checked: None,
                        cached: None,
                    },
                    timings::SubPhaseTiming {
                        name: "check bodies",
                        duration: t.check_bodies,
                        files: None,
                        checked: Some(stats.body_checks),
                        cached: Some(stats.bodies_reused),
                    },
                    timings::SubPhaseTiming {
                        name: "memory checks",
                        duration: t.memory_checks,
                        files: None,
                        checked: None,
                        cached: None,
                    },
                    timings::SubPhaseTiming {
                        name: "const eval",
                        duration: t.const_eval,
                        files: None,
                        checked: None,
                        cached: None,
                    },
                ]);
            }
        }
        let libraries = db.libraries();
        let (sources, parsed) = db.into_parts();
        Ok(FrontEnd {
            loaded,
            files: file_info,
            parsed,
            libraries,
            sources,
            program: analysis.program,
            diags: analysis.diagnostics,
            script_inputs,
            rust_libs,
            phases: phases.into_recorded(),
        })
    }
}

/// Compiles `target` into an executable: `output` when given, otherwise `<output_dir>/<package name>`. On failure
/// the diagnostics are already printed. With [`EntryMode::Test`] or [`EntryMode::Bench`], the package's `test` or
/// `bench` blocks are compiled instead of its `main`.
pub(crate) fn compile(
    target: &Path,
    output_dir: &Path,
    output: Option<&Path>,
    options: &CompileOptions,
) -> Result<Compiled, ExitCode> {
    compile_bin(target, output_dir, output, options, None)
}

pub(crate) fn compile_bin(
    target: &Path,
    output_dir: &Path,
    output: Option<&Path>,
    options: &CompileOptions,
    bin: Option<&str>,
) -> Result<Compiled, ExitCode> {
    compile_bin_with_policy(target, output_dir, output, options, bin, false)
}

fn compile_bin_with_policy(
    target: &Path,
    output_dir: &Path,
    output: Option<&Path>,
    options: &CompileOptions,
    bin: Option<&str>,
    automatic_cranelift: bool,
) -> Result<Compiled, ExitCode> {
    let record_timings = timings::is_active();
    let unit_start = if record_timings { timings::session_elapsed() } else { std::time::Duration::ZERO };
    let unit_instant = std::time::Instant::now();
    if record_timings {
        timings::clear_pending();
    }
    // Pre-front-end freshness check (`spec/target.md`, TG4; issue #1122): if every input recorded in the fingerprint
    // still matches on disk and the cached executable is intact, skip the front end, codegen, and link.
    if let Some(hit) = artifact::try_fast_hit_bin(target, options, bin) {
        let hit = hit.map_err(|(path, error)| antivirus_error(&path, error))?;
        let out_path = match output {
            Some(path) => path.to_path_buf(),
            None => output_dir.join(&hit.stem).with_extension(platform::exe_extension()),
        };
        if out_path.is_dir() {
            eprintln!("error: the output path `{}` is a directory; pass `-o <file>`", out_path.display());
            return Err(ExitCode::from(2));
        }
        if options.verbose {
            eprintln!("compiling {}", target.display());
            eprintln!("phase cache: the executable is up to date, so the front end, codegen, and link are skipped");
        }
        if !options.diagnostics.quiet && !hit.warnings.is_empty() {
            eprint!("{}", hit.warnings);
        }
        copy_executable(&hit.cached_exe, &out_path)?;
        if record_timings {
            timings::record_unit(timings::UnitTiming {
                target: package::source_path_text(target),
                name: bin.map_or_else(|| hit.stem.clone(), String::from),
                kind: if target.is_file() { "file" } else { "bin" },
                cached: true,
                cache_kind: Some("pre-check"),
                start: unit_start,
                duration: unit_instant.elapsed(),
                phases: Vec::new(),
                generic_instances: timings::GenericInstancesSummary::default(),
            });
        }
        return Ok(Compiled::program(out_path));
    }
    let opened = open_front_end(target, options, &SourceOverrides::new(), bin)?;
    // Only a dependency's private bodies changed: the program's own code is up to date (`spec/ctlib.md`, CL16).
    let opened = match relink::attempt(target, output_dir, output, options, opened)? {
        relink::Attempt::Linked(compiled) => return Ok(compiled),
        relink::Attempt::Full(opened) => opened,
    };
    let FrontEnd {
        loaded,
        files,
        parsed,
        libraries,
        sources,
        program,
        diags,
        script_inputs,
        rust_libs,
        phases: front_phases,
    } = opened.check(options)?;
    if diags.has_errors() {
        report_errors("compile", target, &diags, &sources, options.diagnostics, None);
        forget_on_exit((loaded, files, parsed, sources, program, diags, script_inputs, rust_libs));
        return Err(ExitCode::from(1));
    }
    let mut program = program.expect("no errors means checking produced a program");
    if options.mode == EntryMode::Fuzz {
        let name = options.fuzz_target.unwrap_or_default();
        match program.fuzzes.iter().position(|fuzz| fuzz.name == name) {
            Some(index) => program.fuzz_target = Some(index),
            None => {
                let names: Vec<String> = program.fuzzes.iter().map(|fuzz| format!("`{}`", fuzz.name)).collect();
                let known = if names.is_empty() { "it has none".to_string() } else { names.join(", ") };
                eprintln!("error: {} has no fuzz target `{name}`; its targets: {known}", target.display());
                return Err(ExitCode::from(2));
            }
        }
    }
    // A build system watching `--emit-deps` must rebuild when a header the script declared changes too.
    program.build_inputs.extend(script_inputs);
    let mut deps = String::new();
    for input in &program.build_inputs {
        deps.push_str(input);
        deps.push('\n');
    }
    if let Some(path) = options.emit_deps {
        write_artifact(path, &deps)?;
    }
    // Warnings do not stop compilation, but they are printed before the build goes on (`spec/extensions.md`,
    // EX4: a shadowed extension method). They render like errors, with the `warning` severity.
    print_warnings(&diags, &sources, options.diagnostics, options.report_clean);
    let recorded_warnings = if diags.is_empty() {
        String::new()
    } else {
        let human = RenderOptions {
            format: DiagnosticFormat::Human,
            color: false,
            width: 0,
            error_limit: None,
            hyperlinks: false,
            ..RenderOptions::default()
        };
        diags.render_with(&sources, &human).text
    };

    // The `[lib]` table says what this package writes: a library's artifact, or (the default) a program (`spec/library.md`).
    // A test, bench, or fuzz build is always a program, whatever the package's `[lib]` table says.
    let library = match library::validate(&loaded.packages[loaded.entry_package]) {
        Ok(library) if options.mode == EntryMode::Build => library,
        Ok(_) => None,
        Err(failure) => {
            report_build_failure(&loaded, failure, options);
            return Err(ExitCode::from(1));
        }
    };
    if platform::webassembly() && library.is_some() {
        report_build_failure(
            &loaded,
            build::Failure::new(Code::WASM_NATIVE_FFI, "WebAssembly targets do not produce native library artifacts"),
            options,
        );
        return Err(ExitCode::from(1));
    }
    let output = match (output, &library) {
        (Some(path), _) => path.to_path_buf(),
        (None, Some(library)) => output_dir.join(library::file_name(library.kind, &loaded.stem)),
        (None, None) => output_dir.join(&loaded.stem).with_extension(platform::exe_extension()),
    };
    // `carrot build app` from the package's parent directory would otherwise ask the linker to replace the package
    // directory with a file.
    if output.is_dir() {
        eprintln!("error: the output path `{}` is a directory; pass `-o <file>`", output.display());
        return Err(ExitCode::from(2));
    }
    if let Some(emit) = options.emit {
        if emit.wants(emit::EmitKind::Deps) {
            write_artifact(&emit.path(&output, emit::EmitKind::Deps), &deps)?;
        }
        if emit.wants(emit::EmitKind::Tir) {
            let is_std = |file: carrot_diag::FileId| files.get(file.0 as usize).is_some_and(|(_, embedded)| *embedded);
            let text = carrot_inspect::tir::dump(&program, &sources, &is_std);
            write_artifact(&emit.path(&output, emit::EmitKind::Tir), &text)?;
        }
    }
    match &library {
        Some(library) => {
            // A program is cached in the target directory and copied to where it was asked for; a library is written
            // there the same way, though it is not cached (`spec/library.md`, LB3 and LB11).
            let bin = carrot_query::workspace::target_dir(target).join("carrot").join(&options.profile.dir).join("bin");
            if let Err(e) = std::fs::create_dir_all(&bin) {
                eprintln!("error: cannot create {}: {e}", bin.display());
                return Err(ExitCode::from(2));
            }
            let staged = bin.join(library::file_name(library.kind, &loaded.stem));
            write_library(&program, &sources, &loaded, &staged, options, &rust_libs, library.kind)?;
            if staged != output
                && let Err(e) = std::fs::copy(&staged, &output)
            {
                eprintln!("error: cannot write {}: {e}", output.display());
                return Err(ExitCode::from(2));
            }
        }
        None if automatic_cranelift
            && rust_libs.is_empty()
            && dev_backend::try_automatic(&program, &sources, &loaded, &output, options)? => {}
        None => {
            let libraries = library_code::Libraries { checked: &libraries, parsed: &parsed };
            write_executable(
                &program,
                &sources,
                &loaded,
                &files,
                &output,
                options,
                &rust_libs,
                &recorded_warnings,
                &libraries,
            )?
        }
    }
    if let Some(header) = library.as_ref().and_then(|library| library.c_header.as_deref()) {
        write_c_header(target, header, options)?;
    }
    if record_timings {
        let is_std = |file: carrot_diag::FileId| files.get(file.0 as usize).is_some_and(|(_, embedded)| *embedded);
        let report = carrot_inspect::instances::build(&program, &sources, &is_std);
        let generic_instances = timings::GenericInstancesSummary::from_report(&report);
        let (backend_phases, post_check_cached) = timings::take_pending();
        let mut phases = front_phases;
        phases.extend(backend_phases);
        let kind = if library.is_some() {
            "lib"
        } else if target.is_file() {
            if target.components().any(|c| c.as_os_str() == "examples") { "example" } else { "file" }
        } else {
            "bin"
        };
        timings::record_unit(timings::UnitTiming {
            target: package::source_path_text(target),
            name: bin.map_or_else(|| loaded.stem.clone(), String::from),
            kind,
            cached: post_check_cached,
            cache_kind: post_check_cached.then_some("post-check"),
            start: unit_start,
            duration: unit_instant.elapsed(),
            phases,
            generic_instances,
        });
    }
    let site = |span: carrot_diag::Span| {
        let file = sources.get(span.file);
        Site { file: file.path.clone(), line: file.line_col(span.lo).0 }
    };
    let test_sites = program.tests.iter().map(|test| site(test.span)).collect();
    let bench_sites = program.benches.iter().map(|bench| site(bench.span)).collect();
    let fuzz_sites = program.fuzzes.iter().map(|fuzz| site(fuzz.span)).collect();
    let compiled = Compiled {
        exe: output,
        tests: std::mem::take(&mut program.tests),
        test_sites,
        test_hooks: std::mem::take(&mut program.test_hooks),
        benches: std::mem::take(&mut program.benches),
        bench_sites,
        fuzzes: std::mem::take(&mut program.fuzzes),
        fuzz_sites,
        build_inputs: std::mem::take(&mut program.build_inputs),
    };
    // Dropping the syntax trees of every module takes longer than the process has left (issue #1117).
    forget_on_exit((loaded, files, parsed, sources, program, diags, rust_libs));
    Ok(compiled)
}

/// Writes the executable of the checked `program` to `output` (`spec/target.md`, TG4-TG6). A cacheable build copies
/// the cached executable when its fingerprint matches; otherwise it links into a staging file and publishes that as
/// the cache. Every other build links straight into `output`.
#[allow(clippy::too_many_arguments)]
fn write_executable(
    program: &carrot_tir::Program,
    sources: &SourceMap,
    loaded: &package::Workspace,
    files: &[(PathBuf, bool)],
    output: &Path,
    options: &CompileOptions,
    rust_libs: &[String],
    warnings: &str,
    libraries: &library_code::Libraries<'_>,
) -> Result<(), ExitCode> {
    let Some(plan) =
        artifact::Plan::for_build(loaded, files, sources, &program.build_inputs, rust_libs, warnings, options)
    else {
        return emit_program_cached(
            program,
            sources,
            &loaded.stem,
            output,
            options,
            rust_libs,
            loaded,
            None,
            Product::Program,
            Some(libraries),
            None,
            None,
        );
    };
    let blocked = |error| antivirus_error(&plan.exe, error);
    if plan.is_fresh().map_err(blocked)? {
        if options.verbose {
            eprintln!("phase cache: the executable is up to date, so codegen and link are skipped");
        }
        if timings::is_active() {
            timings::mark_post_check_cache_hit();
        }
        return copy_executable(&plan.exe, output);
    }
    let Ok(staged) = plan.staging() else {
        // A cache that cannot be created is not a failed build: link straight into the output, as an uncached
        // build does.
        return emit_program_cached(
            program,
            sources,
            &loaded.stem,
            output,
            options,
            rust_libs,
            loaded,
            None,
            Product::Program,
            Some(libraries),
            None,
            None,
        );
    };
    let objects = carrot_codegen::ObjectCache { dir: plan.objects.clone(), identity: build::compiler_fingerprint() };
    if let Err(code) = emit_program_cached(
        program,
        sources,
        &loaded.stem,
        &staged,
        options,
        rust_libs,
        loaded,
        Some(objects),
        Product::Program,
        Some(libraries),
        warnings.is_empty().then_some(&plan),
        None,
    ) {
        let _ = std::fs::remove_file(&staged);
        return Err(code);
    }
    if artifact::cache_result(plan.publish(&staged))
        .map_err(|error| {
            let _ = std::fs::remove_file(&staged);
            blocked(error)
        })?
        .is_some()
    {
        return copy_executable(&plan.exe, output);
    }
    // A cache that cannot be written is not a failed build: the staged program is the output.
    let result = copy_executable(&staged, output);
    let _ = std::fs::remove_file(&staged);
    result
}

fn antivirus_error(path: &Path, error: std::io::Error) -> ExitCode {
    eprintln!("error: Windows antivirus blocked or removed {}: {error}", path.display());
    ExitCode::from(2)
}

/// What a build links: a program, or a library of one kind (`spec/library.md`, LB3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Product {
    Program,
    Library(library::Kind),
}

/// Writes a static or shared library of the checked `program` to `output` (`spec/library.md`, LB3 and LB9). It is the
/// same code a program is, without an entry point: the objects are archived or linked as a shared library. A library
/// is not stored in the target cache (LB11), so every build writes it again.
fn write_library(
    program: &carrot_tir::Program,
    sources: &SourceMap,
    loaded: &package::Workspace,
    output: &Path,
    options: &CompileOptions,
    rust_libs: &[String],
    kind: library::Kind,
) -> Result<(), ExitCode> {
    let refused = [
        ("--lto", options.lto),
        ("--pgo-generate", options.pgo_generate),
        ("--pgo-use", options.pgo_use.is_some()),
        ("--sanitize", options.sanitize.instruments() || options.sanitize.needs_runtime()),
    ];
    if let Some((flag, _)) = refused.iter().find(|(_, set)| *set) {
        eprintln!("error: `{flag}` does not apply to a library (spec/library.md, LB9)");
        return Err(ExitCode::from(2));
    }
    emit_program_cached(
        program,
        sources,
        &loaded.stem,
        output,
        options,
        rust_libs,
        loaded,
        None,
        Product::Library(kind),
        None,
        None,
        None,
    )
}

/// Writes the C header of a library's exports to `header`, a path relative to the package directory `target`
/// (`spec/library.md`, LB8). It is the header `carrot bindgen --export` writes, and its errors are that command's.
fn write_c_header(target: &Path, header: &str, options: &CompileOptions) -> Result<(), ExitCode> {
    let path = target.join(header);
    if let Some(parent) = path.parent()
        && let Err(e) = std::fs::create_dir_all(parent)
    {
        eprintln!("error: cannot create {}: {e}", parent.display());
        return Err(ExitCode::from(2));
    }
    match export::run(target, &path, None, options.diagnostics) {
        ExitCode::SUCCESS => Ok(()),
        code => Err(code),
    }
}

/// Archives the objects of a static library into `output` (`spec/library.md`, LB7). Unix uses `ar`; with MSVC it is
/// the `lib` tool beside the `cl` the link uses, or the one on `PATH`. An archive from an earlier build is replaced
/// whole, so it cannot keep a member this build no longer has.
pub(crate) fn archive(objects: &[PathBuf], output: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(output);
    let mut args: Vec<OsString> = Vec::new();
    let tool = if platform::is_cross() {
        // GNU `ar` and `lib.exe` cannot index another platform's objects; llvm-ar reads every format.
        args.push("rcs".into());
        args.push(output.into());
        PathBuf::from(
            std::env::var("CARROT_AR").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "llvm-ar".into()),
        )
    } else if cfg!(windows) {
        // `/Brepro` leaves the time out, so the same objects make the same archive.
        args.push("/nologo".into());
        args.push("/Brepro".into());
        args.push(format!("/OUT:{}", output.display()).into());
        msvc_lib_tool()
    } else {
        // `D` leaves the time and the owner out; a distribution may build GNU `ar` to keep them by default (Fedora
        // does). Apple's `ar` has no `D`, and takes `ZERO_AR_DATE` below instead.
        args.push(if cfg!(target_os = "macos") { "rcs" } else { "rcsD" }.into());
        args.push(output.into());
        PathBuf::from("ar")
    };
    // Apple's `ar` writes the time into the archive unless this is set.
    let mut command = Command::new(&tool);
    command.env("ZERO_AR_DATE", "1");
    // `lib` writes each object's path as it was given, so it gets the plain names, from the directory they are in.
    let dir = objects.first().and_then(|object| object.parent());
    match dir.filter(|dir| cfg!(windows) && output.is_absolute() && objects.iter().all(|o| o.parent() == Some(dir))) {
        Some(dir) => {
            args.extend(objects.iter().filter_map(|object| object.file_name().map(OsString::from)));
            run_tool_in(command.current_dir(dir), &args)
        }
        None => {
            args.extend(objects.iter().map(OsString::from));
            run_tool_in(&mut command, &args)
        }
    }
}

/// The MSVC `lib` tool: the one beside the `cl` that the installation's link uses, or `lib.exe` on `PATH`.
fn msvc_lib_tool() -> PathBuf {
    match msvc::discover(&msvc::Probe::from_env()) {
        Ok(toolchain) => toolchain.cl.with_file_name("lib.exe"),
        Err(_) => PathBuf::from("lib.exe"),
    }
}

/// Copies a built executable to where the user asked for it, under the name the linker would have given it. The MSVC
/// linker appends `.exe` to an output name with no extension, so `-o app` is `app.exe` on Windows. Copying a file onto
/// itself is nothing to do. A sibling temporary copy is renamed over the destination so the destination gets a fresh
/// inode: overwriting a signed macOS executable in place invalidates the kernel's code-signing cache and the next
/// launch is killed with SIGKILL.
fn copy_executable(from: &Path, to: &Path) -> Result<(), ExitCode> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let to = if platform::windows() && to.extension().is_none() { to.with_extension("exe") } else { to.to_path_buf() };
    if from == to {
        return Ok(());
    }
    let parent = to.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| Path::new("."));
    let name = to.file_name().map(|n| n.to_string_lossy()).unwrap_or_else(|| "output".into());
    let temporary =
        parent.join(format!(".{name}.carrot-tmp-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
    let result = std::fs::copy(from, &temporary).and_then(|_| std::fs::rename(&temporary, &to));
    if let Err(e) = result {
        let _ = std::fs::remove_file(&temporary);
        eprintln!("error: cannot write {}: {e}", to.display());
        return Err(ExitCode::from(2));
    }
    Ok(())
}

/// Writes one artifact file, reporting a failure the way the driver reports every I/O error.
pub(crate) fn write_artifact(path: &Path, text: &str) -> Result<(), ExitCode> {
    std::fs::write(path, text).map_err(|e| {
        eprintln!("error: cannot write {}: {e}", path.display());
        ExitCode::from(2)
    })
}

/// The per-package codegen flags a profile gives the packages of a build (`spec/profiles.md`, BP7). A package
/// override whose package is not in the build is ignored; the embedded standard library has no directory, so no
/// override can name it.
pub(crate) fn package_flags(
    loaded: &package::Workspace,
    profile: &profile::Profile,
) -> Vec<carrot_codegen::PackageFlags> {
    let mut flags = Vec::new();
    for over in &profile.packages {
        let Some(dir) = loaded.packages.iter().find(|package| package.name == over.package).and_then(|p| p.dir.clone())
        else {
            continue;
        };
        let (overflow_checks, debug_assertions) = profile.package_flags(&over.package);
        // The source map spells a path the way diagnostics do: on Windows the canonical path's verbatim prefix is
        // removed (`source_path_text`), and the prefix comparison has to use the same spelling.
        let dir = PathBuf::from(source_path_text(&dir));
        flags.push(carrot_codegen::PackageFlags { dir, overflow_checks, debug_assertions });
    }
    flags
}

/// Emits the object files of the checked `program` and links them into `output`. This is the half of `compile` after
/// the front end; the doc-test builds (`test_runner/doc_tests.rs`) share it, rendering a failed build themselves
/// instead of printing it here.
pub(crate) fn emit_program(
    program: &carrot_tir::Program,
    sources: &SourceMap,
    stem: &str,
    output: &Path,
    options: &CompileOptions,
    rust_libs: &[String],
    loaded: &package::Workspace,
) -> Result<(), ExitCode> {
    let product = Product::Program;
    emit_program_cached(program, sources, stem, output, options, rust_libs, loaded, None, product, None, None, None)
}

/// The same emission for a doc-test wrapper. Its documented test target was the entry package before wrapping;
/// keep that package's permission to link a bundled native bridge even in a relocated source-test copy (#1729).
/// Only that canonical target directory is carried forward, never an exception for other path dependencies.
#[allow(clippy::too_many_arguments)]
pub(crate) fn emit_doc_test(
    program: &carrot_tir::Program,
    sources: &SourceMap,
    stem: &str,
    output: &Path,
    options: &CompileOptions,
    rust_libs: &[String],
    loaded: &package::Workspace,
    entry: Option<&Path>,
) -> Result<(), ExitCode> {
    emit_program_cached(
        program,
        sources,
        stem,
        output,
        options,
        rust_libs,
        loaded,
        None,
        Product::Program,
        None,
        None,
        entry,
    )
}

/// [`emit_program`] with the object cache of a cacheable build (`spec/target.md`, TG11), and for the product to link:
/// a program, or a library (`spec/library.md`).
#[allow(clippy::too_many_arguments)]
fn emit_program_cached(
    program: &carrot_tir::Program,
    sources: &SourceMap,
    stem: &str,
    output: &Path,
    options: &CompileOptions,
    rust_libs: &[String],
    loaded: &package::Workspace,
    object_cache: Option<carrot_codegen::ObjectCache>,
    product: Product,
    libraries: Option<&library_code::Libraries<'_>>,
    relink: Option<&artifact::Plan>,
    doc_test_entry: Option<&Path>,
) -> Result<(), ExitCode> {
    let fail = |msg: String| {
        eprintln!("error: {msg}");
        ExitCode::from(2)
    };
    let dir = TempDir::new().map_err(|e| fail(format!("cannot create a temporary directory: {e}")))?;
    let extension = if options.lto {
        "bc"
    } else if platform::windows() {
        "obj"
    } else {
        "o"
    };
    let object = dir.path.join(format!("program.{extension}"));
    let pgo_ir = options.pgo_use.map(|_| dir.path.join("program.pgo.ll"));
    let emit = options.emit;
    let artifact = |kind: emit::EmitKind| emit.filter(|e| e.wants(kind)).map(|e| e.path(output, kind));
    let mut opts = carrot_codegen::Options {
        opt_level: options.profile.opt_level,
        debug_assertions: options.profile.debug_assertions,
        overflow_checks: options.profile.overflow_checks,
        package_flags: package_flags(loaded, &options.profile),
        emit_ir: options.emit_ir.map(Path::to_path_buf).or_else(|| artifact(emit::EmitKind::LlvmIr)),
        pgo_ir,
        debug: options.debug || options.profile.debug,
        bitcode: options.lto,
        instrument: options.pgo_generate,
        jobs: options.jobs,
        // One object file is what `--emit obj` promises.
        units: if emit.is_some_and(|e| e.wants(emit::EmitKind::Obj)) { Some(1) } else { env_codegen_units() },
        emit_opt_ir: artifact(emit::EmitKind::LlvmIrOpt),
        emit_bitcode: artifact(emit::EmitKind::LlvmBc),
        emit_asm: artifact(emit::EmitKind::Asm),
        asm_syntax: emit.map_or(Default::default(), |e| e.asm_syntax),
        sanitize: options.sanitize,
        object_cache,
        library_code: carrot_codegen::LibraryCode::Inline,
        library_functions: Default::default(),
        local_prefix: "carrot.cgu".to_string(),
        library: matches!(product, Product::Library(_)),
        profile_alloc: options.profile_alloc,
        profile_cpu: options.profile_cpu,
    };
    // A development build links the code of `std` and the official packages instead of compiling it (CL14),
    // compiling any missing library archives and the program's own codegen units in one shared thread pool (#1522).
    let cg_start = if timings::is_active() { timings::session_elapsed() } else { std::time::Duration::ZERO };
    let (archives, emitted, cg_elapsed) = if let Some(libraries) = libraries
        && opts.can_link_library_code(program)
        && let Some(precompiled) = program.precompiled.as_ref()
    {
        let checking = carrot_codegen::uses_checking_allocator(program);
        libraries
            .archives_and_program(
                precompiled.layers.len(),
                checking,
                program,
                sources,
                stem,
                &object,
                &mut opts,
                options.verbose,
            )
            .map_err(fail)?
    } else {
        // The run that makes the bundle of the official packages makes every archive, whether or not this program,
        // which uses all of them, can link them (CL17).
        if carrot_query::library::make_bundle()
            && let Some(libraries) = libraries
            && let Some(precompiled) = program.precompiled.as_ref()
        {
            let checking = carrot_codegen::uses_checking_allocator(program);
            let _ = libraries.archives(precompiled.layers.len(), checking, sources, &opts, options.verbose);
        }
        // A large program is split into codegen units compiled on several threads, one object each (issue #334).
        let started = std::time::Instant::now();
        let emitted = carrot_codegen::emit_object_timed(program, sources, stem, &object, &opts).map_err(fail)?;
        (None, emitted, started.elapsed())
    };
    if let Some(plan) = relink {
        relink::record(plan, program, &emitted, libraries, archives.as_ref());
    }
    let version_script = match &archives {
        Some(archives) if product == Product::Program => {
            let own = relink::own_functions(program, &emitted);
            write_version_script(&dir.path, archives, &own, &emitted.library_needs).map_err(fail)?
        }
        _ => None,
    };
    let objects = emitted.objects;
    if options.verbose {
        eprintln!("phase codegen: {}", format_ms(cg_elapsed));
        eprintln!("  library inliner copies: {}", emitted.library_copies);
        let units = emitted.unit_times.len();
        for (index, time) in emitted.unit_times.iter().enumerate() {
            eprintln!("  codegen unit {} of {units}: {}", index + 1, format_ms(*time));
        }
    }
    if timings::is_active() {
        timings::push_phase(timings::PhaseTiming {
            name: "codegen",
            start: cg_start,
            duration: cg_elapsed,
            subphases: Vec::new(),
            codegen_units: emitted.unit_times,
        });
    }
    if emit.is_some_and(|e| e.wants(emit::EmitKind::Obj)) {
        for (index, object) in objects.iter().enumerate() {
            let target = emit::object_path(output, index);
            std::fs::copy(object, &target).map_err(|e| fail(format!("cannot write {}: {e}", target.display())))?;
        }
    }
    if emit.is_some_and(|e| e.skip_link) {
        return Ok(());
    }
    let link_start = if timings::is_active() { timings::session_elapsed() } else { std::time::Duration::ZERO };
    let linking = std::time::Instant::now();
    let mut objects = match options.pgo_use {
        Some(profile) => {
            let ir = dir.path.join("program.pgo.ll");
            pgo_object(&dir.path, &ir, profile, options.profile.opt_level).map_err(fail)?;
            vec![dir.path.join(if cfg!(windows) { "program.pgo.obj" } else { "program.pgo.o" })]
        }
        None => objects.into_iter().chain(archives.into_iter().flat_map(|a| a.paths)).collect(),
    };
    // Reachable host foreign interfaces have already been diagnosed. Do not try to build the host
    // shims of merely imported packages with the WASI SDK.
    if !platform::webassembly() {
        native::append_objects(&mut objects, loaded, &dir.path, doc_test_entry).map_err(fail)?;
    }
    let program_options = LinkOptions::program(options);
    let link_opts = LinkOptions {
        // A library's exports are its C symbols already; only a program re-exports its symbols for backtraces.
        export_dynamic: program_options.export_dynamic && product == Product::Program,
        shared: product == Product::Library(library::Kind::Shared),
        drop_unused: opts.library_code == carrot_codegen::LibraryCode::Link,
        version_script,
        ..program_options
    };
    let libs: Vec<String> = options.link_libs.iter().chain(rust_libs).cloned().collect();
    match product {
        Product::Program | Product::Library(library::Kind::Shared) => {
            link(&objects, output, &libs, &link_opts).map_err(fail)?
        }
        Product::Library(library::Kind::Static) => archive(&objects, output).map_err(fail)?,
    }
    let link_elapsed = linking.elapsed();
    if options.verbose {
        eprintln!("phase link: {}", format_ms(link_elapsed));
    }
    if timings::is_active() {
        timings::push_phase(timings::PhaseTiming {
            name: "link",
            start: link_start,
            duration: link_elapsed,
            subphases: Vec::new(),
            codegen_units: Vec::new(),
        });
    }
    Ok(())
}

/// What `carrot check` adds to its JSON summary: the source files it read and the moment it started
/// (`spec/check.md`, CK12).
#[derive(Clone, Copy)]
pub(crate) struct CheckStats {
    pub(crate) files: usize,
    pub(crate) started: std::time::Instant,
}

/// Prints the errors of a failed front end and the closing line, `could not <verb> <target> (N errors)`: `compile`
/// for `build`, `run`, and `test`, `check` for `carrot check`. Everything goes to standard error. `stats` is given by
/// `carrot check`, whose JSON summary is the check summary (CK12) rather than the build's.
pub(crate) fn report_errors(
    verb: &str,
    target: &Path,
    diags: &Diagnostics,
    sources: &SourceMap,
    diagnostics: &DiagnosticOptions,
    stats: Option<CheckStats>,
) {
    let errors;
    let diags = if diagnostics.quiet {
        errors = errors_only(diags);
        &errors
    } else {
        diags
    };
    let options = render_options(diagnostics, std::io::stderr().is_terminal());
    let rendered = diags.render_with(sources, &options);
    eprint!("{}", rendered.text);
    let total = rendered.total;
    let suffix = if total == 1 { "" } else { "s" };
    match options.format {
        DiagnosticFormat::Json => match stats {
            Some(stats) => eprint!("{}", check_summary_json(diags, rendered.shown, options.error_limit, stats)),
            None => eprint!("{}", summary_json(total, rendered.shown, options.error_limit)),
        },
        // A SARIF log is one document, so nothing may follow it.
        DiagnosticFormat::Sarif => {}
        _ => {
            if rendered.shown < total {
                let hidden = total - rendered.shown;
                let plural = if hidden == 1 { "" } else { "s" };
                let limit = options.error_limit.unwrap_or(0);
                eprintln!("note: {hidden} more error{plural} not shown (--error-limit {limit})");
            }
            eprintln!("error: could not {verb} {} ({total} error{suffix})", target.display());
            if options.format == DiagnosticFormat::Human {
                eprintln!("note: for an explanation of an error code, run `carrot explain <code>`");
            }
        }
    }
}

/// Prints the warnings of a front end that found no errors; nothing when there are none. With `report_clean`, a
/// SARIF log is written even when there is nothing to report, so a CI job always has a file to upload
/// (`spec/diagnostics.md`, DG11). Returns how many diagnostics were printed, after the error limit.
pub(crate) fn print_warnings(
    diags: &Diagnostics,
    sources: &SourceMap,
    diagnostics: &DiagnosticOptions,
    report_clean: bool,
) -> usize {
    let render = render_options(diagnostics, std::io::stderr().is_terminal());
    let clean_log = report_clean && render.format == DiagnosticFormat::Sarif;
    if diagnostics.quiet {
        // `-q` leaves the warnings out; a front end that found no errors has nothing else to print.
        if clean_log {
            eprint!("{}", errors_only(diags).render_with(sources, &render).text);
        }
        return 0;
    }
    if diags.has_warnings() || clean_log {
        let rendered = diags.render_with(sources, &render);
        eprint!("{}", rendered.text);
        return rendered.shown;
    }
    0
}

/// The errors among `diags`, in their order: what `-q` prints. The warnings are left out.
fn errors_only(diags: &Diagnostics) -> Diagnostics {
    let mut only = Diagnostics::default();
    for diagnostic in diags.iter().filter(|d| d.severity == carrot_diag::Severity::Error) {
        only.push(diagnostic.clone());
    }
    only
}

/// Reports a build-script failure at the entry package's first source line. The failure is about the package, not
/// a particular expression, so the span is the start of the file the test marks; the message names the script and
/// any note says how to fix it (`spec/build-scripts.md`, BS6).
fn report_build_failure(loaded: &package::Workspace, failure: build::Failure, options: &CompileOptions) {
    let entry = &loaded.packages[loaded.entry_package].modules[loaded.entry_module];
    let text = std::fs::read_to_string(&entry.file).unwrap_or_default();
    let mut sources = SourceMap::default();
    let file = sources.add(source_path_text(&entry.file), text);
    let mut diags = Diagnostics::default();
    let diagnostic = diags.error(failure.code, Span::new(file, 0, 0), failure.message);
    if let Some(manifest) = failure.manifest
        && let Ok(toml_text) = std::fs::read_to_string(&manifest.0)
    {
        let (toml_path, line, label) = *manifest;
        let mut offset = 0usize;
        let mut span_range = (0usize, 0usize);
        for (i, raw_line) in toml_text.split_inclusive('\n').enumerate() {
            if i + 1 == line {
                let trimmed = raw_line.trim_end_matches(&['\r', '\n'][..]);
                let lead = trimmed.len() - trimmed.trim_start().len();
                span_range = (offset + lead, offset + trimmed.len());
                break;
            }
            offset += raw_line.len();
        }
        let toml_file = sources.add(source_path_text(&toml_path), toml_text);
        let toml_span = Span::new(toml_file, span_range.0 as u32, span_range.1 as u32);
        diagnostic.note(toml_span, label);
    }
    if let Some(note) = failure.note {
        diagnostic.note_without_span(note);
    }
    let render = render_options(options.diagnostics, std::io::stderr().is_terminal());
    eprint!("{}", diags.render_with(&sources, &render).text);
}

/// The rendering choices for this run: the format from the command line, color from the choice, the environment,
/// and whether stderr is a terminal, and the width from `--width`, then `COLUMNS`, then 80.
pub(crate) fn render_options(diagnostics: &DiagnosticOptions, stderr_is_terminal: bool) -> RenderOptions {
    let columns = std::env::var("COLUMNS").ok();
    let choice = match diagnostics.color {
        ColorChoice::Auto => {
            let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
            match carrot_query::config::CarrotConfig::load_or_default(&cwd).env_or_config_color().as_deref() {
                Some("always") => ColorChoice::Always,
                Some("never") => ColorChoice::Never,
                _ => ColorChoice::Auto,
            }
        }
        explicit => explicit,
    };
    let color = color_enabled(choice, no_color_requested(), stderr_is_terminal);
    RenderOptions {
        format: diagnostics.format,
        color,
        width: terminal_width(diagnostics.width, columns.as_deref()),
        error_limit: diagnostics.error_limit,
        hyperlinks: color && hyperlinks_supported(&|name| std::env::var(name).ok()),
        tool: if diagnostics.format == DiagnosticFormat::Sarif { sarif_tool() } else { Tool::default() },
    }
}

/// Whether the terminal understands OSC 8 hyperlinks. `FORCE_HYPERLINK` decides when it is set (`0` is off, anything
/// else is on); otherwise a `dumb` terminal and the multiplexers that swallow the sequence say no, and the terminals
/// known to support it say yes. A terminal this list does not know gets plain text, which is always correct.
fn hyperlinks_supported(env: &dyn Fn(&str) -> Option<String>) -> bool {
    if let Some(force) = env("FORCE_HYPERLINK").filter(|value| !value.is_empty()) {
        return force != "0";
    }
    let term = env("TERM").unwrap_or_default();
    if term == "dumb" || term.starts_with("screen") || term.starts_with("tmux") || env("TMUX").is_some() {
        return false;
    }
    if env("WT_SESSION").is_some() || env("KITTY_WINDOW_ID").is_some() || env("KONSOLE_VERSION").is_some() {
        return true;
    }
    if env("VTE_VERSION").and_then(|version| version.parse::<u32>().ok()).is_some_and(|version| version >= 5000) {
        return true;
    }
    if matches!(
        env("TERM_PROGRAM").as_deref(),
        Some("iTerm.app" | "WezTerm" | "vscode" | "ghostty" | "Hyper" | "Tabby" | "rio")
    ) {
        return true;
    }
    term.contains("kitty") || term.contains("alacritty") || term.contains("foot") || term.contains("ghostty")
}

/// The tool a SARIF log names: the compiler's version, and one rule for every error code of the reference and every
/// lint, each with the link to its entry (`spec/diagnostics.md`, DG9).
fn sarif_tool() -> Tool {
    let mut rules = Vec::new();
    // `code_list` prints one `CODE: Name` line per registry code.
    for line in carrot_diag::code_list().lines() {
        let Some((code, name)) = line.split_once(':') else { continue };
        let bytes = code.as_bytes();
        if bytes.len() == 5 && bytes[0] == b'E' && bytes[1..].iter().all(u8::is_ascii_digit) {
            rules.push(Rule {
                id: code.to_string(),
                name: name.trim().to_string(),
                help_uri: carrot_diag::code_url(code),
            });
        }
    }
    let lints = std::iter::once((lint::UNKNOWN_LINT_CODE, lint::UNKNOWN_LINT_NAME))
        .chain(carrot_lint::Lint::ALL.iter().map(|lint| (lint.code(), lint.name())));
    for (code, name) in lints {
        rules.push(Rule { id: code.to_string(), name: name.to_string(), help_uri: carrot_diag::code_url(code) });
    }
    Tool {
        name: "carrot".to_string(),
        version: env!("CARROT_VERSION").to_string(),
        information_uri: carrot_diag::URL_BASE.to_string(),
        rules,
    }
}

/// `--color=always` and `--color=never` are explicit and win over `NO_COLOR`; `auto` colors only a terminal
/// whose environment does not ask for no color.
fn color_enabled(choice: ColorChoice, no_color_env: bool, stderr_is_terminal: bool) -> bool {
    match choice {
        ColorChoice::Always => true,
        ColorChoice::Never => false,
        ColorChoice::Auto => stderr_is_terminal && !no_color_env,
    }
}

/// The no-color.org convention: `NO_COLOR` disables color when it is present and not empty.
fn no_color_requested() -> bool {
    std::env::var_os("NO_COLOR").is_some_and(|value| !value.is_empty())
}

/// The width in characters: `--width` when given, then a positive `COLUMNS`, then 80. Zero disables wrapping.
fn terminal_width(explicit: Option<usize>, columns: Option<&str>) -> usize {
    if let Some(width) = explicit {
        return width;
    }
    columns.and_then(|value| value.trim().parse::<usize>().ok()).filter(|width| *width > 0).unwrap_or(80)
}

/// The final line of `--diagnostic-format=json`: one object with the counts, so a JSON consumer never has to
/// parse the human summary.
fn summary_json(errors: usize, shown: usize, limit: Option<usize>) -> String {
    let limit = limit.map_or_else(|| "null".to_string(), |limit| limit.to_string());
    format!(
        "{{\"type\":\"summary\",\"version\":{},\"errors\":{errors},\"shown\":{shown},\"limit\":{limit}}}\n",
        carrot_diag::JSON_VERSION
    )
}

/// The last line of `carrot check --diagnostic-format=json`, printed on every run that reaches the checks, clean or
/// not (`spec/check.md`, CK12): the error and warning counts, how many diagnostics were shown, the source files read,
/// and the milliseconds the run took. `shown` and `limit` mean what they do in the build's summary.
pub(crate) fn check_summary_json(diags: &Diagnostics, shown: usize, limit: Option<usize>, stats: CheckStats) -> String {
    let limit = limit.map_or_else(|| "null".to_string(), |limit| limit.to_string());
    let elapsed_ms = stats.started.elapsed().as_millis();
    format!(
        "{{\"type\":\"check-summary\",\"version\":{},\"errors\":{},\"warnings\":{},\"shown\":{shown},\"limit\":{limit},\"files\":{},\"elapsed_ms\":{elapsed_ms}}}\n",
        carrot_diag::JSON_VERSION,
        diags.error_count(),
        diags.warning_count(),
        stats.files,
    )
}

/// Runs `--pgo-use`: merges the profile, applies `pgo-instr-use` with `opt`, and compiles the result with `llc`.
/// `opt` is used because the LLVM C API does not expose the pass builder's profile options.
fn pgo_object(dir: &Path, ir: &Path, profile: &Path, level: carrot_codegen::OptLevel) -> Result<(), String> {
    if !profile.is_file() {
        return Err(format!("the profile `{}` does not exist", profile.display()));
    }
    let profdata_tool = llvm_tool("llvm-profdata")
        .ok_or("`--pgo-use` needs `llvm-profdata`; install the LLVM 23 tools or put them on PATH")?;
    let profdata = dir.join("merged.profdata");
    run_tool(&profdata_tool, &["merge".into(), "-o".into(), profdata.clone().into(), profile.into()])?;
    let opt = llvm_tool("opt").ok_or("`--pgo-use` needs `opt`; install the LLVM 23 tools or put them on PATH")?;
    let llc = llvm_tool("llc").ok_or("`--pgo-use` needs `llc`; install the LLVM 23 tools or put them on PATH")?;
    let pipeline =
        if level.optimized() { format!("pgo-instr-use,{}", level.pipeline()) } else { "pgo-instr-use".to_string() };
    let bitcode = dir.join("program.pgo.bc");
    run_tool(
        &opt,
        &[
            format!("-passes={pipeline}").into(),
            format!("-pgo-test-profile-file={}", profdata.display()).into(),
            ir.into(),
            "-o".into(),
            bitcode.clone().into(),
        ],
    )?;
    let object = dir.join(if cfg!(windows) { "program.pgo.obj" } else { "program.pgo.o" });
    run_tool(
        &llc,
        &["-relocation-model=pic".into(), "-filetype=obj".into(), bitcode.into(), "-o".into(), object.into()],
    )
}

/// Runs `tool` with `args`, reporting its output when it fails.
fn run_tool(tool: &Path, args: &[OsString]) -> Result<(), String> {
    run_tool_in(&mut Command::new(tool), args)
}

/// Runs the tool of `command`, which may name the directory to run it in.
fn run_tool_in(command: &mut Command, args: &[OsString]) -> Result<(), String> {
    let tool = PathBuf::from(command.get_program());
    let out = command.args(args).output().map_err(|e| format!("cannot run {}: {e}", tool.display()))?;
    if !out.status.success() {
        return Err(format!(
            "{} failed:\n{}{}",
            tool.display(),
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    Ok(())
}

/// Finds an LLVM command-line tool: `$LLVM_SYS_231_PREFIX/bin/<name>[-23]` first, then the versioned and plain
/// names on `PATH`. A candidate counts only when it runs.
fn llvm_tool(name: &str) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(prefix) = std::env::var_os("LLVM_SYS_231_PREFIX") {
        let bin = PathBuf::from(prefix).join("bin");
        for candidate in [format!("{name}-23"), name.to_string(), format!("{name}-23.1")] {
            let path = bin.join(&candidate);
            candidates.push(path.with_extension(std::env::consts::EXE_EXTENSION));
            candidates.push(path);
        }
    }
    for candidate in [format!("{name}-23"), name.to_string()] {
        candidates.push(PathBuf::from(&candidate));
        if !std::env::consts::EXE_EXTENSION.is_empty() {
            candidates.push(PathBuf::from(format!("{candidate}.{}", std::env::consts::EXE_EXTENSION)));
        }
    }
    candidates.into_iter().find(|candidate| {
        Command::new(candidate).arg("--version").output().map(|out| out.status.success()).unwrap_or(false)
    })
}

/// The link-time choices that change the linker command line.
#[derive(Default)]
struct LinkOptions {
    /// Put the program's symbols in the dynamic symbol table (ELF), for panic backtraces.
    export_dynamic: bool,
    /// Keep source-level debug information (`-g`). On macOS, `link` also writes the `.dSYM` bundle.
    debug: bool,
    /// The objects carry debug information: `-g`, or a profile's `debug = true`.
    debug_sections: bool,
    /// Strip the executable (`--strip`).
    strip: bool,
    /// The input is LLVM bitcode and the linker must run LTO (`--lto`).
    lto: bool,
    /// The program carries profile instrumentation, so the profile runtime must be linked (`--pgo-generate`).
    pgo_generate: bool,
    /// The sanitizer runtimes to link (`--sanitize`, `carrot fuzz`); they need clang as the linker.
    sanitize: carrot_codegen::Sanitizers,
    /// Link a shared library rather than a program: `-shared`, or `/LD` with MSVC (`spec/library.md`, LB7).
    shared: bool,
    /// Leave out the functions nothing reaches: the libraries' archive gives each one a section (`spec/ctlib.md`,
    /// CL15). MSVC's linker does it by default.
    drop_unused: bool,
    /// Which functions `export_dynamic` exports, when the program links library archives.
    version_script: Option<PathBuf>,
}

impl LinkOptions {
    /// How a program built with `options` is linked.
    fn program(options: &CompileOptions) -> LinkOptions {
        LinkOptions {
            export_dynamic: platform::linux(),
            debug: options.debug,
            debug_sections: options.debug || options.profile.debug,
            strip: options.strip,
            lto: options.lto,
            pgo_generate: options.pgo_generate,
            sanitize: options.sanitize,
            shared: false,
            drop_unused: false,
            version_script: None,
        }
    }
}

/// Writes the version script of a program that links `archives` into `dir` ([`library_code::Archives::version_script`]).
/// Only Linux programs export their symbols.
fn write_version_script(
    dir: &Path,
    archives: &library_code::Archives,
    defines: &[String],
    needs: &[String],
) -> Result<Option<PathBuf>, String> {
    if !platform::linux() {
        return Ok(None);
    }
    let path = dir.join("program.version");
    std::fs::write(&path, archives.version_script(defines, needs))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(Some(path))
}

/// Links the object files (which define `main` and the runtime) with libc into the executable `output`.
fn link(objects: &[PathBuf], output: &Path, libs: &[String], opts: &LinkOptions) -> Result<(), String> {
    if platform::webassembly() {
        if !libs.is_empty() || opts.shared {
            return Err("WebAssembly cannot link native libraries or produce a shared library".to_string());
        }
        return if platform::browser() {
            browser_wasm::link(objects, output, opts)
        } else {
            wasm::link(objects, output, opts)
        };
    }
    // `CARROT_LD` names the linker, or forces the compiler driver's own (`linker.rs`, issue #335).
    let carrot_ld = std::env::var("CARROT_LD").ok();
    if opts.sanitize.needs_runtime() {
        // The runtimes are compiler-rt's, which clang links with `-fsanitize=` (`spec/sanitizers.md`, SAN3), and
        // they start up through module constructors, so this link keeps the compiler driver's own linker
        // (`linker.rs`, issue #335).
        let choice = linker::choose_for_runtime(carrot_ld.as_deref())?;
        let cc = sanitize::linker()?;
        let out = Command::new(&cc)
            .args(clang_link_args(objects, output, libs, opts, choice.linker.fuse_ld()))
            .output()
            .map_err(|e| linker_error(&cc, e))?;
        if !out.status.success() {
            return Err(format!(
                "linking failed ({cc}):\n{}{}{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr),
                linker::failure_note(&choice)
            ));
        }
        return Ok(());
    }
    if platform::is_cross() {
        return link_cross(objects, output, libs, opts, carrot_ld.as_deref());
    }
    let named = std::env::var("CARROT_CC").ok();
    let cc = named.clone().unwrap_or_else(|| if cfg!(windows) { "cl".into() } else { "cc".into() });
    let choice = linker::choose(
        is_msvc_style(&cc),
        opts.lto,
        cfg!(target_os = "linux"),
        carrot_ld.as_deref(),
        linker::find_on_path,
    )?;
    let asked = carrot_ld.as_deref().is_some_and(|value| !value.trim().is_empty());
    let msvc_tools = named.is_none() || (is_cl(&cc) && choice.linker.fuse_ld().is_some());
    if cfg!(windows) && msvc_tools && !opts.lto && !opts.pgo_generate {
        return link_msvc(named.as_deref(), objects, output, libs, opts, &choice, asked);
    }
    if is_msvc_style(&cc) && (opts.lto || opts.pgo_generate) {
        return Err(format!(
            "`--lto` and `--pgo-generate` need an LLVM compiler driver, and `{cc}` is not one; \
             set CARROT_CC to clang or clang-cl"
        ));
    }
    // Outside a Developer Command Prompt `LIB` is not set and link.exe cannot find the C runtime, so find the
    // installation and name its library directories (issue #826). clang-cl finds them itself.
    let toolchain = if cfg!(windows) && is_cl(&cc) && !msvc::lib_env_is_set() {
        Some(msvc::discover(&msvc::Probe::from_env())?)
    } else {
        None
    };
    if opts.debug && is_msvc_style(&cc) {
        // `link.exe` embeds the file in the PDB with `/NATVIS:`; it has to exist before the link runs
        // (`spec/debug.md`, DBG8).
        write_natvis(output)?;
    }
    let mut cmd = Command::new(&cc);
    let wild = linker::WildDir::of(&choice)?;
    let fuse = choice.linker.fuse_ld().filter(|_| wild.is_none());
    cmd.args(wild.as_ref().map(linker::WildDir::argument));
    cmd.args(link_args(&cc, objects, output, libs, opts, fuse));
    if let Some(toolchain) = &toolchain {
        cmd.args(toolchain.libpath_args());
    }
    let out = cmd.output().map_err(|e| linker_error(&cc, e))?;
    if !out.status.success() {
        let hint = if opts.lto || opts.pgo_generate {
            "\nnote: linking LLVM bitcode or the profile runtime needs an LLVM compiler driver; set CARROT_CC=clang"
        } else {
            ""
        };
        return Err(format!(
            "linking failed ({cc}):\n{}{}{}{hint}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
            linker::failure_note(&choice)
        ));
    }
    if opts.debug && cfg!(target_os = "macos") && !platform::is_cross() {
        write_dsym(output)?;
    }
    Ok(())
}

/// Links on Windows with the linker itself: `cl` would only start `link.exe`. `cl` is the one `CARROT_CC` named, and
/// `asked` says whether `CARROT_LD` is set.
fn link_msvc(
    cl: Option<&str>,
    objects: &[PathBuf],
    output: &Path,
    libs: &[String],
    opts: &LinkOptions,
    choice: &linker::Choice,
    asked: bool,
) -> Result<(), String> {
    // `LIB` names the libraries in a Developer Command Prompt, which has `cl` on PATH too. Anywhere else both come from
    // the installation (issue #826).
    let on_path = cl.map(PathBuf::from).or_else(|| linker::find_on_path("cl"));
    let toolchain = match &on_path {
        Some(_) if msvc::lib_env_is_set() => None,
        _ => Some(msvc::discover(&msvc::Probe::from_env())?),
    };
    let bundled = || match &toolchain {
        Some(toolchain) => toolchain.lld_link(),
        None => msvc::bundled_lld_link(on_path.as_deref()?),
    };
    let mut args = link_args("cl", objects, output, libs, opts, None);
    let (program, choice) = match linker::lld_link(choice, asked, linker::find_on_path, bundled)? {
        Some(found) => {
            args.extend(lld_link_debug_args(opts));
            found
        }
        None => {
            // The `link.exe` beside `cl`: another program of that name may come first on PATH (Git for Windows has one).
            let cl = toolchain.as_ref().map(|toolchain| toolchain.cl.clone()).or(on_path).unwrap_or_default();
            (cl.with_file_name("link.exe"), choice.clone())
        }
    };
    if opts.debug {
        // The linker embeds the file in the PDB with `/NATVIS:`; it has to exist before the link runs
        // (`spec/debug.md`, DBG8).
        write_natvis(output)?;
    }
    let mut cmd = Command::new(&program);
    cmd.args(msvc::linker_args(args));
    if let Some(toolchain) = &toolchain {
        cmd.args(toolchain.libpath_args());
    }
    let name = program.display().to_string();
    let out =
        cmd.output().map_err(|e| format!("cannot run the linker `{name}`: {e}{}", linker::failure_note(&choice)))?;
    if !out.status.success() {
        return Err(format!(
            "linking failed ({name}):\n{}{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
            linker::failure_note(&choice)
        ));
    }
    Ok(())
}

/// The compiler driver that links for another platform (`spec/cross-compilation.md`, XC8): `CARROT_CC_<TRIPLE>`, then
/// `CARROT_CC`, then the first LLVM driver that starts. The host's `cc` is not a candidate: it targets the host.
fn cross_compiler() -> Result<String, String> {
    let specific = platform::variable("CARROT_CC");
    for name in [specific.as_str(), "CARROT_CC"] {
        if let Some(value) = std::env::var(name).ok().filter(|v| !v.trim().is_empty()) {
            return Ok(value);
        }
    }
    let triple = carrot_tir::target::current().triple();
    ["clang", "clang-23"]
        .into_iter()
        .find(|candidate| {
            Command::new(candidate).arg("--version").output().map(|out| out.status.success()).unwrap_or(false)
        })
        .map(str::to_string)
        .ok_or_else(|| {
            format!(
                "cannot link for `{triple}`: no cross linker was found; set {specific} (or CARROT_CC) to a clang \
                 driver, and {} to the target's system root; `--emit obj` writes an object file but does not skip \
                 linking",
                platform::variable("CARROT_SYSROOT")
            )
        })
}

/// The target's system root for a cross link: `CARROT_SYSROOT_<TRIPLE>`, then `CARROT_SYSROOT`.
fn cross_sysroot() -> Option<String> {
    [platform::variable("CARROT_SYSROOT"), "CARROT_SYSROOT".to_string()]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|v| !v.trim().is_empty()))
}

/// The target and system root for both compilation and linking. An MSVC-style driver (`clang-cl`) takes the
/// Windows SDK root as `/winsysroot`.
fn cross_target_args(cc: &str, sysroot: Option<&str>) -> Vec<OsString> {
    // Modern clang names Preview 1 explicitly and warns on the public legacy spelling.
    let triple = if platform::wasi() { "wasm32-wasip1" } else { carrot_tir::target::current().triple() };
    let mut args: Vec<OsString> = vec![format!("--target={triple}").into()];
    if is_msvc_style(cc) {
        if let Some(root) = sysroot {
            args.push("/winsysroot".into());
            args.push(root.into());
        }
        return args;
    }
    if let Some(root) = sysroot {
        args.push(format!("--sysroot={root}").into());
    }
    args
}

/// A cross link adds `-fuse-ld=` (lld unless `CARROT_LD` names another; the host's own linker cannot link another
/// architecture). An MSVC-style driver picks its linker itself.
fn cross_prefix(cc: &str, sysroot: Option<&str>, carrot_ld: Option<&str>) -> Vec<OsString> {
    let mut args = cross_target_args(cc, sysroot);
    if is_msvc_style(cc) {
        return args;
    }
    let linker = carrot_ld.map(str::trim).filter(|v| !v.is_empty() && !matches!(*v, "platform" | "default"));
    args.push(format!("-fuse-ld={}", linker.unwrap_or("lld")).into());
    args
}

/// Links for another platform (`spec/cross-compilation.md`, XC8). The link runs on the host's compiler driver told to
/// target the other platform; nothing is run, so a failure is the toolchain's, and the message says which one.
fn link_cross(
    objects: &[PathBuf],
    output: &Path,
    libs: &[String],
    opts: &LinkOptions,
    carrot_ld: Option<&str>,
) -> Result<(), String> {
    let triple = carrot_tir::target::current().triple();
    let cc = cross_compiler()?;
    let sysroot = cross_sysroot();
    let mut args = cross_prefix(&cc, sysroot.as_deref(), carrot_ld);
    if is_msvc_style(&cc) {
        if opts.debug {
            write_natvis(output)?;
        }
        args.extend(link_args(&cc, objects, output, libs, opts, None));
    } else {
        // `cross_prefix` already holds the `-fuse-ld=` flag.
        args.extend(clang_link_args(objects, output, libs, opts, None));
    }
    let out = Command::new(&cc).args(&args).output().map_err(|e| linker_error(&cc, e))?;
    if !out.status.success() {
        return Err(format!(
            "linking for `{triple}` failed ({cc}):\n{}{}\nnote: a cross link needs the target's C library and startup \
             files; set {} to the target's system root (spec/cross-compilation.md)",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr),
            platform::variable("CARROT_SYSROOT")
        ));
    }
    Ok(())
}

/// The Windows visualizers, embedded at compile time (`spec/debug.md`, DBG8). `-g` writes them beside the
/// executable and hands them to the linker, which embeds them in the PDB.
const NATVIS: &str = include_str!("../../../debuggers/windows/carrot.natvis");

/// Where `link` writes the Natvis file: `<output>.natvis`, next to the executable.
fn natvis_path(output: &Path) -> PathBuf {
    let mut path = output.as_os_str().to_os_string();
    path.push(".natvis");
    PathBuf::from(path)
}

fn write_natvis(output: &Path) -> Result<(), String> {
    let path = natvis_path(output);
    std::fs::write(&path, NATVIS).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// ld64 keeps DWARF out of the executable and writes a debug map instead; `dsymutil` combines the object's DWARF
/// into `<output>.dSYM`, which is where lldb and other Darwin debuggers read it from.
fn write_dsym(output: &Path) -> Result<(), String> {
    let mut dsym = output.as_os_str().to_os_string();
    dsym.push(".dSYM");
    let dsym = PathBuf::from(dsym);
    let out = Command::new("dsymutil").arg(output).arg("-o").arg(&dsym).output().map_err(|e| {
        format!(
            "cannot run `dsymutil`: {e}; source-level debug information on macOS needs the Xcode command-line tools"
        )
    })?;
    if !out.status.success() {
        return Err(format!("`dsymutil` failed for `{}`:\n{}", output.display(), String::from_utf8_lossy(&out.stderr)));
    }
    Ok(())
}

/// The error for a linker that did not start. A missing `cl` is by far the most common case on Windows: the driver
/// falls back to `cl`, but it is only on `PATH` inside a Developer Command Prompt.
fn linker_error(cc: &str, error: std::io::Error) -> String {
    if error.kind() == std::io::ErrorKind::NotFound {
        format!(
            "cannot find the linker `{cc}` on PATH; run from a Visual Studio Developer Command Prompt \
             (so `cl` is on PATH) or set CARROT_CC"
        )
    } else {
        format!("cannot run the linker `{cc}`: {error} (set CARROT_CC)")
    }
}

/// The linker command line. Split out so the MSVC branch, which cannot run on Linux CI, has unit tests.
/// `fuse` is the `-fuse-ld=` value the linker choice named, if any (`linker.rs`).
fn link_args(
    cc: &str,
    objects: &[PathBuf],
    output: &Path,
    libs: &[String],
    opts: &LinkOptions,
    fuse: Option<&str>,
) -> Vec<OsString> {
    if is_msvc_style(cc) {
        // Only clang-cl gets here with a linker: `cl` starts `link.exe` and nothing else.
        let fuse = fuse.map(|fuse| OsString::from(format!("-fuse-ld={fuse}")));
        // `LLVM-C.lib` lives in the LLVM installation, which is not in the linker's `LIB` path. `LLVM_SYS_231_PREFIX`
        // and `llvm-config` are how the rest of the build finds that installation.
        let llvm_libdir = libs.iter().any(|l| l == "LLVM-C").then(resolve_llvm_c_libdir).flatten();
        let mut args = msvc_link_args(objects, output, libs, llvm_libdir.as_deref());
        let lld = fuse.as_ref().is_some_and(|flag| flag.to_string_lossy().contains("lld"));
        args.splice(1..1, fuse);
        if opts.shared {
            // `/LD` makes a DLL (and its import library) of the `/Fe:` output; it follows `/nologo`.
            args.insert(1, "/LD".into());
        }
        args.extend(msvc_debug_args(output, opts));
        if lld {
            args.extend(lld_link_debug_args(opts));
        }
        if opts.strip {
            // Without `/DEBUG` link.exe writes no debug directory; `/OPT:REF` drops unreferenced sections.
            args.push("/OPT:REF".into());
            args.push("/OPT:ICF".into());
        }
        args
    } else {
        clang_link_args(objects, output, libs, opts, fuse)
    }
}

/// The command line of a compiler driver that is not MSVC-style (`unix_link_args`), with the system libraries of the
/// target in place of Unix's.
fn clang_link_args(
    objects: &[PathBuf],
    output: &Path,
    libs: &[String],
    opts: &LinkOptions,
    fuse: Option<&str>,
) -> Vec<OsString> {
    let mut args = unix_link_args(objects, output, libs, opts, fuse);
    if platform::windows() {
        // The math functions are in the C runtime on Windows; there is no `libm`.
        args.retain(|arg| arg != "-lm");
        args.extend(["-lkernel32", "-lws2_32"].map(OsString::from));
    }
    args
}

/// MSVC's own `cl` or `cl.exe`, bare or as a path (not clang-cl, which finds the libraries itself).
fn is_cl(cc: &str) -> bool {
    let name = cc.rsplit(['/', '\\']).next().unwrap_or(cc);
    name.eq_ignore_ascii_case("cl") || name.eq_ignore_ascii_case("cl.exe")
}

/// `cl` and `cl.exe`, bare or as a path; `clang-cl` accepts the same flags. Both separators are recognized so the
/// check does not depend on the host `Path` semantics.
fn is_msvc_style(cc: &str) -> bool {
    let name = cc.rsplit(['/', '\\']).next().unwrap_or(cc);
    name.eq_ignore_ascii_case("cl")
        || name.eq_ignore_ascii_case("cl.exe")
        || name.eq_ignore_ascii_case("clang-cl")
        || name.eq_ignore_ascii_case("clang-cl.exe")
}

fn msvc_link_args(objects: &[PathBuf], output: &Path, libs: &[String], llvm_libdir: Option<&Path>) -> Vec<OsString> {
    // MSVC: cl only calls link.exe. The object files name no C runtime, so name the static one.
    let mut args: Vec<OsString> = vec!["/nologo".into()];
    args.extend(objects.iter().map(OsString::from));
    args.push(format!("/Fe:{}", output.display()).into());
    args.extend(
        [
            "/link",
            "libcmt.lib",
            "libucrt.lib",
            "libvcruntime.lib",
            // The runtime calls `CaptureStackBackTrace` for panic backtraces and Winsock for sockets. An object
            // emitted by LLVM carries no default-library directives, so name these explicitly; `cl` does not add
            // them for a bare object.
            "kernel32.lib",
            "ws2_32.lib",
        ]
        .map(OsString::from),
    );
    if let Some(dir) = llvm_libdir {
        args.push(format!("/LIBPATH:{}", dir.display()).into());
    }
    for lib in libs {
        if is_library_path(lib) {
            args.push(lib.into());
        } else {
            args.push(format!("{lib}.lib").into());
        }
    }
    args
}

/// The MSVC link arguments a `-g` build adds: `/DEBUG` writes the PDB, and `/NATVIS:` embeds the Carrot
/// visualizers in it so Visual Studio and WinDbg show a `List` as its elements (`spec/debug.md`, DBG8).
/// `/INCREMENTAL:NO` is what `/DEBUG` otherwise turns off: an incremental link makes a function's address a jump
/// thunk, which is not where its return addresses are, so the panic backtrace's frame table would name the wrong
/// functions.
fn msvc_debug_args(output: &Path, opts: &LinkOptions) -> Vec<OsString> {
    if !opts.debug {
        return Vec::new();
    }
    let natvis = natvis_path(output);
    vec!["/DEBUG".into(), "/INCREMENTAL:NO".into(), format!("/NATVIS:{}", natvis.display()).into()]
}

/// What `lld-link` needs to link objects with debug information in a build without `-g` (a profile's `debug = true`):
/// it drops their `.debug_*` sections otherwise, and then misses the symbols in them, where `link.exe` keeps them.
/// `/OPT:REF` is the default that `/DEBUG` turns off.
fn lld_link_debug_args(opts: &LinkOptions) -> Vec<OsString> {
    if opts.debug || !opts.debug_sections {
        return Vec::new();
    }
    vec!["/DEBUG:DWARF".into(), "/OPT:REF".into()]
}

/// Whether a `--link-lib` value names a file (a path, or a library or object file name) rather than a library to look
/// up, so `--link-lib build/wrappers.a` links that file as it is. This is how a C file that `carrot bindgen --wrappers`
/// generated joins the link (`spec/bindgen.md`, BG8).
fn is_library_path(lib: &str) -> bool {
    let lower = lib.to_ascii_lowercase();
    lib.contains(['/', '\\'])
        || [".a", ".o", ".obj", ".lib", ".so", ".dylib", ".dll"].iter().any(|extension| lower.ends_with(extension))
}

fn unix_link_args(
    objects: &[PathBuf],
    output: &Path,
    libs: &[String],
    opts: &LinkOptions,
    fuse: Option<&str>,
) -> Vec<OsString> {
    let mut args: Vec<OsString> = Vec::new();
    if let Some(fuse) = fuse {
        // The compiler driver still supplies the C runtime and the libraries; only the linker is replaced.
        args.push(format!("-fuse-ld={fuse}").into());
    }
    args.push("-o".into());
    args.push(output.into());
    args.extend(objects.iter().map(OsString::from));
    if opts.debug {
        // ld64 keeps debug sections only when the link names -g; GNU ld ignores the flag.
        args.push("-g".into());
    }
    if opts.export_dynamic {
        args.push("-rdynamic".into());
    }
    if let Some(script) = &opts.version_script {
        args.extend(["-Xlinker".into(), "--version-script".into(), "-Xlinker".into(), script.into()]);
    }
    if opts.shared {
        args.push("-shared".into());
    }
    // A compiler driver for Windows links with `link.exe` or `lld-link`, which do it by default.
    if opts.drop_unused && !platform::windows() {
        args.push(if platform::macos() { "-Wl,-dead_strip" } else { "-Wl,--gc-sections" }.into());
    }
    if opts.lto {
        args.push("-flto".into());
    }
    if opts.pgo_generate {
        args.push("-fprofile-instr-generate".into());
    }
    if opts.sanitize.needs_runtime() {
        args.push(format!("-fsanitize={}", opts.sanitize.link_list()).into());
    }
    if opts.strip {
        args.push("-s".into());
        if platform::macos() {
            // `-s` removes the symbol table but Mach-O still exports every global function through the export
            // trie, and `nm` reports those names. A stripped executable needs to export only its entry point.
            args.push("-Wl,-exported_symbol,_main".into());
        }
    }
    for lib in libs {
        if is_library_path(lib) {
            args.push(lib.into());
            continue;
        }
        match resolve_llvm_c(lib) {
            // `LLVM-C` is the C API of the LLVM shared library. Ubuntu installs it as `libLLVM-21.so`, not as
            // `libLLVM-C.so`, so `llvm-config` says which directory and flag to use.
            Some((dir, flag)) => {
                args.push(format!("-L{}", dir.display()).into());
                args.push(format!("-Wl,-rpath,{}", dir.display()).into());
                args.push(flag.into());
            }
            None => args.push(format!("-l{lib}").into()),
        }
    }
    // The float functions (`spec/stdlib.md`, "Float functions") call the C math library. It is a separate
    // library on Linux; macOS folds it into libSystem, where `-lm` still links.
    if !libs.iter().any(|l| l == "m") {
        args.push("-lm".into());
    }
    args
}

/// The directory holding `LLVM-C.lib` on Windows/MSVC, from `LLVM_SYS_231_PREFIX` or `llvm-config`.
fn resolve_llvm_c_libdir() -> Option<PathBuf> {
    if let Some(prefix) = std::env::var_os("LLVM_SYS_231_PREFIX") {
        let dir = PathBuf::from(prefix).join("lib");
        if dir.join("LLVM-C.lib").is_file() {
            return Some(dir);
        }
    }
    llvm_config().map(|(dir, _)| dir).filter(|dir| dir.join("LLVM-C.lib").is_file())
}

/// `--link-lib LLVM-C` on a Unix host: the directory to search and the flag that names the LLVM shared library
/// which exports the C API. Other names are left to the linker's own search path.
fn resolve_llvm_c(name: &str) -> Option<(PathBuf, String)> {
    if name != "LLVM-C" {
        return None;
    }
    let (dir, libs) = llvm_config()?;
    llvm_c_link(&dir, libs)
}

/// Picks the linker flag for the LLVM shared library in `dir`. Linux installs `libLLVM-C.so` or a versioned
/// `libLLVM-23.so`; Homebrew on macOS installs `libLLVM.dylib`. `libs` is what `llvm-config --link-shared --libs`
/// reported, used when the directory listing does not name a single library.
fn llvm_c_link(dir: &Path, libs: Option<String>) -> Option<(PathBuf, String)> {
    for stem in ["LLVM-C", "LLVM"] {
        for extension in ["so", "dylib"] {
            if dir.join(format!("lib{stem}.{extension}")).is_file() {
                return Some((dir.to_path_buf(), format!("-l{stem}")));
            }
        }
    }
    if let Some(flag) = libs {
        return Some((dir.to_path_buf(), flag));
    }
    // The versioned development symlink: `libLLVM-23.so` or `libLLVM-23.dylib` is `-lLLVM-23`.
    let mut found = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let file = entry.file_name().to_string_lossy().to_string();
        if let Some(stem) =
            file.strip_prefix("lib").and_then(|f| f.strip_suffix(".so").or_else(|| f.strip_suffix(".dylib")))
            && stem.starts_with("LLVM-")
        {
            found = Some(format!("-l{stem}"));
            break;
        }
    }
    found.map(|flag| (dir.to_path_buf(), flag))
}

/// The LLVM installation's library directory and the shared-library flag `llvm-config` reports for it. The tool is
/// looked up in `LLVM_SYS_231_PREFIX` (the variable that configures the `inkwell` build) and then on `PATH`, because
/// Homebrew's LLVM is keg-only and its `bin` directory is usually not on `PATH`.
fn llvm_config() -> Option<(PathBuf, Option<String>)> {
    let mut tools = Vec::new();
    if let Some(prefix) = std::env::var_os("LLVM_SYS_231_PREFIX") {
        tools.push(PathBuf::from(prefix).join("bin").join("llvm-config"));
    }
    tools.extend(
        [
            "llvm-config",
            "llvm-config-23",
            "llvm-config-22",
            "llvm-config-21",
            "llvm-config-20",
            "llvm-config-19",
            "llvm-config-18",
            "llvm-config-17",
        ]
        .map(PathBuf::from),
    );
    for tool in tools {
        let Ok(out) = Command::new(&tool).arg("--libdir").output() else { continue };
        if !out.status.success() {
            continue;
        }
        let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
        if !dir.is_dir() {
            continue;
        }
        let libs = Command::new(&tool)
            .args(["--link-shared", "--libs"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| {
                let text = String::from_utf8_lossy(&o.stdout).trim().to_string();
                (text.starts_with("-l") && !text.contains(' ')).then_some(text)
            });
        return Some((dir, libs));
    }
    None
}

/// A uniquely named temporary directory, removed when dropped. The driver and the parallel test runner create
/// these from several threads, so the name includes an atomic counter as well as the process id and the time.
pub(crate) struct TempDir {
    pub(crate) path: PathBuf,
}

impl TempDir {
    pub(crate) fn new() -> std::io::Result<TempDir> {
        use std::sync::atomic::{AtomicU64, Ordering};
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
        for attempt in 0..100u32 {
            let count = COUNTER.fetch_add(1, Ordering::Relaxed);
            let name = format!("carrot-{}-{nanos}-{count}-{attempt}", std::process::id());
            let path = std::env::temp_dir().join(name);
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(TempDir { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(std::io::Error::other("no free temporary directory name"))
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// The page `carrot_diag` embeds, read here directly so the checks below see the same text a release ships.
    const ERROR_DOCS: &str = include_str!("../../../docs/error-codes.md");

    fn as_strings(args: Vec<OsString>) -> Vec<String> {
        args.into_iter().map(|arg| arg.to_string_lossy().into_owned()).collect()
    }

    #[test]
    fn copy_executable_replaces_the_destination() {
        let dir = TempDir::new().unwrap();
        let from = dir.path.join("from");
        let to = dir.path.join("to");
        std::fs::write(&from, b"new program").unwrap();
        std::fs::write(&to, b"old program").unwrap();
        copy_executable(&from, &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"new program");
        let leftovers: Vec<_> = std::fs::read_dir(&dir.path)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains(".carrot-tmp-"))
            .collect();
        assert!(leftovers.is_empty(), "temporary executables left behind: {leftovers:?}");
    }

    #[test]
    fn verbatim_windows_paths_are_spelled_without_the_prefix() {
        // `fs::canonicalize` returns `\\?\C:\...` on Windows; diagnostics and leak sites show the ordinary path.
        assert_eq!(package::strip_verbatim_prefix(r"\\?\C:\a\b.ct"), r"C:\a\b.ct");
        assert_eq!(package::strip_verbatim_prefix(r"\\?\UNC\server\share\a.ct"), r"\\server\share\a.ct");
        assert_eq!(package::strip_verbatim_prefix(r"\\server\share\a.ct"), r"\\server\share\a.ct");
        assert_eq!(package::strip_verbatim_prefix("/a/b.ct"), "/a/b.ct");
    }

    #[test]
    fn version_metadata_has_the_documented_fields() {
        let text = version_text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 6, "{text}");
        assert!(lines[0].starts_with("carrot "), "{text}");
        for prefix in ["channel: ", "target: ", "llvm: ", "commit: ", "profile: "] {
            assert!(lines.iter().any(|line| line.starts_with(prefix)), "missing {prefix}: {text}");
        }
        let channel = lines.iter().find(|line| line.starts_with("channel: ")).unwrap();
        assert!(matches!(&channel["channel: ".len()..], "dev" | "nightly" | "stable"), "unexpected channel: {channel}");
        let llvm = lines.iter().find(|line| line.starts_with("llvm: ")).unwrap();
        assert!(llvm["llvm: ".len()..].split('.').count() == 3, "{llvm}");
    }

    #[test]
    fn msvc_link_args_name_the_static_crt_and_map_libraries_to_lib_files() {
        let args = as_strings(msvc_link_args(
            &[PathBuf::from("program.obj")],
            Path::new("out.exe"),
            &["LLVM-C".to_string()],
            None,
        ));
        assert_eq!(args[0], "/nologo");
        assert!(args.contains(&"/link".to_string()));
        assert!(args.contains(&"libcmt.lib".to_string()));
        assert!(args.contains(&"libucrt.lib".to_string()));
        assert!(args.contains(&"libvcruntime.lib".to_string()));
        assert!(args.contains(&"kernel32.lib".to_string()));
        assert!(args.contains(&"ws2_32.lib".to_string()));
        assert!(args.contains(&"LLVM-C.lib".to_string()));
        assert!(!args.iter().any(|arg| arg.starts_with("/LIBPATH:")));
    }

    #[test]
    fn msvc_link_args_add_the_llvm_library_directory() {
        let args = as_strings(msvc_link_args(
            &[PathBuf::from("program.obj")],
            Path::new("out.exe"),
            &["LLVM-C".to_string()],
            Some(Path::new(r"C:\llvm\lib")),
        ));
        assert!(args.contains(&r"/LIBPATH:C:\llvm\lib".to_string()));
    }

    #[test]
    fn msvc_debug_builds_write_the_pdb_and_embed_the_natvis() {
        let opts = LinkOptions { debug: true, ..Default::default() };
        let args = as_strings(link_args("cl", &[PathBuf::from("program.obj")], Path::new("out.exe"), &[], &opts, None));
        assert!(args.contains(&"/DEBUG".to_string()), "{args:?}");
        assert!(args.contains(&"/INCREMENTAL:NO".to_string()), "{args:?}");
        assert!(args.contains(&"/NATVIS:out.exe.natvis".to_string()), "{args:?}");
        // The visualizers are the repository file, embedded in the driver.
        assert!(NATVIS.contains("<AutoVisualizer"), "the embedded natvis is empty");
        let plain = as_strings(link_args(
            "cl",
            &[PathBuf::from("program.obj")],
            Path::new("out.exe"),
            &[],
            &LinkOptions::default(),
            None,
        ));
        assert!(!plain.iter().any(|arg| arg == "/DEBUG" || arg.starts_with("/NATVIS:")), "{plain:?}");
    }

    #[test]
    fn clang_cl_gets_the_linker_carrot_ld_named() {
        let opts = LinkOptions { shared: true, ..Default::default() };
        let args = |fuse| as_strings(link_args("clang-cl", &["a.obj".into()], Path::new("a.dll"), &[], &opts, fuse));
        assert_eq!(args(Some("lld-link"))[..4], ["/nologo", "/LD", "-fuse-ld=lld-link", "a.obj"]);
        assert_eq!(args(None)[..3], ["/nologo", "/LD", "a.obj"]);
    }

    #[test]
    fn lld_link_keeps_the_debug_sections_a_profile_asks_for() {
        let flags = |debug, debug_sections, fuse| {
            let opts = LinkOptions { debug, debug_sections, ..Default::default() };
            let args = as_strings(link_args("clang-cl", &["a.obj".into()], Path::new("a.exe"), &[], &opts, fuse));
            args.into_iter().filter(|arg| arg.starts_with("/DEBUG")).collect::<Vec<_>>()
        };
        assert_eq!(flags(false, true, Some("lld-link")), ["/DEBUG:DWARF"]);
        assert_eq!(flags(true, true, Some("lld-link")), ["/DEBUG"]);
        assert!(flags(false, true, None).is_empty());
        assert!(flags(false, false, Some("lld-link")).is_empty());
    }

    #[test]
    fn msvc_linker_is_recognized_by_name_or_path() {
        for cc in ["cl", "cl.exe", "CL.EXE", r"C:\VS\bin\cl.exe", "clang-cl", "clang-cl.exe"] {
            assert!(is_msvc_style(cc), "{cc} should use the MSVC command line");
        }
        for cc in ["cc", "cc.exe", "gcc", "clang"] {
            assert!(!is_msvc_style(cc), "{cc} should not use the MSVC command line");
        }
    }

    #[test]
    fn only_msvc_cl_needs_the_library_discovery() {
        for cc in ["cl", "CL.EXE", r"C:\VS\bin\Hostx64\x64\cl.exe"] {
            assert!(is_cl(cc), "{cc} is MSVC's cl");
        }
        for cc in ["clang-cl", "clang-cl.exe", "cc", "clang"] {
            assert!(!is_cl(cc), "{cc} finds its libraries itself");
        }
    }

    /// An empty directory removed when dropped; each test gets its own.
    struct LibDir(PathBuf);

    impl LibDir {
        fn new(name: &str) -> LibDir {
            let path = std::env::temp_dir().join(format!("carrot-link-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir(&path).unwrap();
            LibDir(path)
        }

        fn touch(&self, name: &str) {
            fs::write(self.0.join(name), b"").unwrap();
        }
    }

    impl Drop for LibDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn unix_link_args_use_the_cc_command_line() {
        let args = as_strings(unix_link_args(
            &[PathBuf::from("program.o")],
            Path::new("out"),
            &["m".to_string()],
            &LinkOptions::default(),
            None,
        ));
        assert_eq!(args, ["-o", "out", "program.o", "-lm"]);
    }

    #[test]
    fn a_named_linker_comes_first_on_the_unix_command_line() {
        let args = as_strings(unix_link_args(
            &[PathBuf::from("program.o")],
            Path::new("out"),
            &[],
            &LinkOptions::default(),
            Some("mold"),
        ));
        assert_eq!(args, ["-fuse-ld=mold", "-o", "out", "program.o", "-lm"]);
    }

    #[test]
    fn a_link_lib_that_names_a_file_is_linked_as_it_is() {
        let libs = ["build/wrappers.a".to_string(), "extra.o".to_string(), "z".to_string()];
        let unix = as_strings(unix_link_args(
            &[PathBuf::from("program.o")],
            Path::new("out"),
            &libs,
            &LinkOptions::default(),
            None,
        ));
        assert_eq!(unix, ["-o", "out", "program.o", "build/wrappers.a", "extra.o", "-lz", "-lm"]);
        let msvc = as_strings(msvc_link_args(&[PathBuf::from("program.obj")], Path::new("out.exe"), &libs, None));
        assert!(msvc.contains(&"build/wrappers.a".to_string()), "{msvc:?}");
        assert!(msvc.contains(&"extra.o".to_string()), "{msvc:?}");
        assert!(msvc.contains(&"z.lib".to_string()), "{msvc:?}");
    }

    #[test]
    fn unix_link_args_link_the_math_library_once() {
        // The float functions call libm, so every Unix program links it; naming it again with `--link-lib m`
        // does not repeat the flag.
        let args = as_strings(unix_link_args(
            &[PathBuf::from("program.o")],
            Path::new("out"),
            &[],
            &LinkOptions::default(),
            None,
        ));
        assert_eq!(args, ["-o", "out", "program.o", "-lm"]);
    }

    #[test]
    fn unix_link_args_keep_debug_information() {
        let opts = LinkOptions { debug: true, ..Default::default() };
        let args = as_strings(unix_link_args(&[PathBuf::from("program.o")], Path::new("out"), &[], &opts, None));
        assert!(args.contains(&"-g".to_string()), "{args:?}");
    }

    #[test]
    fn unix_link_args_export_symbols_for_backtraces() {
        let dropping = LinkOptions { drop_unused: true, ..Default::default() };
        let args = as_strings(unix_link_args(&["a.o".into()], Path::new("a"), &[], &dropping, None));
        let flag = if platform::macos() { "-Wl,-dead_strip" } else { "-Wl,--gc-sections" };
        assert_eq!(args.contains(&flag.to_string()), !platform::windows(), "{args:?}");
        let opts = LinkOptions { export_dynamic: true, ..Default::default() };
        let args = as_strings(unix_link_args(&[PathBuf::from("program.o")], Path::new("out"), &[], &opts, None));
        assert!(args.contains(&"-rdynamic".to_string()), "{args:?}");
    }

    #[test]
    fn a_missing_linker_is_reported_with_a_fix() {
        let error = std::io::Error::new(std::io::ErrorKind::NotFound, "not found");
        let message = linker_error("cl", error);
        assert!(message.contains("cannot find the linker `cl` on PATH"), "{message}");
        assert!(message.contains("Developer Command Prompt"), "{message}");
        assert!(message.contains("CARROT_CC"), "{message}");
    }

    #[test]
    fn llvm_c_prefers_the_c_api_library() {
        let dir = LibDir::new("c-api");
        dir.touch("libLLVM.so");
        dir.touch("libLLVM-C.so");
        let (found, flag) = llvm_c_link(&dir.0, None).unwrap();
        assert_eq!(found, dir.0);
        assert_eq!(flag, "-lLLVM-C");
    }

    #[test]
    fn llvm_c_finds_the_homebrew_dylib() {
        let dir = LibDir::new("homebrew");
        dir.touch("libLLVM.dylib");
        let (_, flag) = llvm_c_link(&dir.0, None).unwrap();
        assert_eq!(flag, "-lLLVM");
    }

    #[test]
    fn llvm_c_finds_a_versioned_dylib() {
        let dir = LibDir::new("versioned-dylib");
        dir.touch("libLLVM-21.dylib");
        let (_, flag) = llvm_c_link(&dir.0, None).unwrap();
        assert_eq!(flag, "-lLLVM-21");
    }

    #[test]
    fn llvm_c_falls_back_to_the_llvm_config_flag() {
        let dir = LibDir::new("llvm-config");
        let (_, flag) = llvm_c_link(&dir.0, Some("-lLLVM-21".to_string())).unwrap();
        assert_eq!(flag, "-lLLVM-21");
    }

    #[test]
    fn llvm_c_ignores_other_library_names() {
        let dir = LibDir::new("empty");
        assert!(llvm_c_link(&dir.0, None).is_none());
        assert!(resolve_llvm_c("m").is_none());
    }

    fn parse(words: &[&str]) -> Result<Args, String> {
        let argv: Vec<String> = words.iter().map(|word| word.to_string()).collect();
        parse_args(&argv)
    }

    #[test]
    fn test_options_are_parsed() {
        let args = parse(&[
            "test",
            "app",
            "-j",
            "3",
            "--verbose",
            "-p",
            "lib",
            "--filter",
            "add",
            "--timeout",
            "250",
            "--ignored",
        ])
        .unwrap();
        assert_eq!(args.command, "test");
        assert_eq!(args.target, PathBuf::from("app"));
        assert_eq!(args.jobs, Some(3));
        assert!(args.verbose);
        assert_eq!(args.packages, ["lib"]);
        assert_eq!(args.filters, ["add"]);
        assert_eq!(args.timeout_ms, Some(250));
        assert!(args.ignored_only);
    }

    #[test]
    fn positional_filters_follow_the_target() {
        let args =
            parse(&["test", "app", "geometry", "--filter", "area", "circle", "--exact", "--skip", "slow"]).unwrap();
        assert_eq!(args.target, PathBuf::from("app"));
        assert_eq!(args.filters, ["geometry", "area", "circle"]);
        assert!(args.exact);
        assert_eq!(args.skip, ["slow"]);
        assert!(parse(&["build", "app", "extra"]).unwrap_err().contains("unexpected argument `extra`"));
    }

    #[test]
    fn listing_report_and_selection_options_are_parsed() {
        let args = parse(&[
            "test",
            "app",
            "--list",
            "--format",
            "json",
            "--failed",
            "--shard",
            "2/3",
            "--slow-threshold",
            "100",
        ])
        .unwrap();
        assert!(args.list && args.failed);
        assert_eq!(args.format, TestFormat::Json);
        assert_eq!(args.shard, Some((2, 3)));
        assert_eq!(args.slow_ms, Some(100));
        assert_eq!(parse(&["test", "app", "--junit", "report.xml"]).unwrap().junit, Some(PathBuf::from("report.xml")));
        assert_eq!(parse(&["test", "app", "--format=human"]).unwrap().format, TestFormat::Human);
    }

    #[test]
    fn bad_shards_and_formats_are_rejected() {
        for shard in ["0/3", "4/3", "1/0", "1", "a/b", "1/2/3", "-1/2"] {
            assert!(parse(&["test", "app", "--shard", shard]).unwrap_err().contains("`--shard` needs"), "{shard}");
        }
        assert!(parse(&["test", "app", "--format", "xml"]).unwrap_err().contains("unknown test format"));
        assert!(parse(&["test", "app", "--slow-threshold", "soon"]).unwrap_err().contains("milliseconds"));
        assert!(parse(&["test", "app", "--list", "--junit", "r.xml"]).unwrap_err().contains("cannot be used together"));
    }

    #[test]
    fn the_new_test_options_are_rejected_for_other_commands() {
        for option in [
            ["build", "app", "--list"],
            ["build", "app", "--exact"],
            ["run", "app", "--failed"],
            ["build", "app", "--junit"],
        ] {
            let mut argv = option.to_vec();
            if argv[2] == "--junit" {
                argv.push("r.xml");
            }
            assert!(parse(&argv).unwrap_err().contains("only valid for `carrot test`"), "{argv:?}");
        }
        assert!(parse(&["build", "app", "--skip", "x"]).unwrap_err().contains("only valid for `carrot test`"));
        assert!(parse(&["build", "app", "--shard", "1/2"]).unwrap_err().contains("only valid for `carrot test`"));
        assert!(parse(&["build", "app", "--format", "json"]).unwrap_err().contains("only valid for `carrot test`"));
        assert!(
            parse(&["build", "app", "--slow-threshold", "5"]).unwrap_err().contains("only valid for `carrot test`")
        );
    }

    #[test]
    fn test_options_are_rejected_for_other_commands() {
        assert!(parse(&["fuzz", "app", "target", "--verbose"]).unwrap_err().contains("only valid for `carrot build`"));
        assert!(
            parse(&["fuzz", "app", "target", "--workspace"]).unwrap_err().contains("only valid for `carrot build`")
        );
    }

    #[test]
    fn quiet_and_verbose_are_parsed_for_build_run_and_test() {
        let args = parse(&["build", "app", "-q"]).unwrap();
        assert!(args.diagnostics.quiet && !args.verbose);
        let args = parse(&["run", "app", "--verbose"]).unwrap();
        assert!(args.verbose && !args.diagnostics.quiet);
        assert!(parse(&["build", "app", "--quiet"]).unwrap().diagnostics.quiet);
        assert!(parse(&["build", "app", "-v", "-q"]).unwrap_err().contains("conflict"));
        assert!(parse(&["build", "app", "--quiet=yes"]).unwrap_err().contains("takes no value"));
        // `-v` is the test runner's own verbosity, and `-q` belongs to the commands that compile for output.
        assert!(parse(&["test", "app", "-v"]).unwrap().verbose);
        assert!(parse(&["test", "app", "-q"]).unwrap_err().contains("only valid for `carrot build`"));
        assert!(parse(&["bench", "app", "-q"]).unwrap_err().contains("only valid for `carrot build`"));
    }

    #[test]
    fn selection_flags_are_parsed_for_building_commands() {
        let args = parse(&["build", "root", "--package", "app", "--exclude=lib"]).unwrap();
        assert_eq!(args.packages, ["app"]);
        assert_eq!(args.exclude, ["lib"]);
        assert!(!args.workspace);
        let args = parse(&["run", "root", "-p", "app"]).unwrap();
        assert_eq!(args.packages, ["app"]);
        assert!(parse(&["build", "root", "--workspace", "-p", "app"]).unwrap_err().contains("cannot be used together"));
    }

    #[test]
    fn jobs_apply_to_every_compiling_command() {
        // `-j` limits the compiler's threads for `build` and `run` too, not only the tests `carrot test` runs.
        assert_eq!(parse(&["build", "app", "-j", "2"]).unwrap().jobs, Some(2));
        assert_eq!(parse(&["run", "app", "--jobs=3"]).unwrap().jobs, Some(3));
        assert_eq!(parse(&["build", "app", "-j4"]).unwrap().jobs, Some(4));
        assert!(parse(&["build", "app", "-j", "0"]).unwrap_err().contains("at least 1"));
        assert!(parse(&["build", "app", "-j"]).unwrap_err().contains("needs a number of jobs"));
        assert_eq!(jobs_or_default(Some(5)), 5);
    }

    #[test]
    fn every_codegen_unit_is_linked_in_order() {
        let objects = [PathBuf::from("program.o"), PathBuf::from("program.1.o"), PathBuf::from("program.2.o")];
        let args = as_strings(unix_link_args(&objects, Path::new("out"), &[], &LinkOptions::default(), None));
        assert_eq!(&args[2..5], ["program.o", "program.1.o", "program.2.o"]);
        let objects = [PathBuf::from("program.obj"), PathBuf::from("program.1.obj")];
        let args = as_strings(msvc_link_args(&objects, Path::new("out.exe"), &[], None));
        assert_eq!(&args[..3], ["/nologo", "program.obj", "program.1.obj"]);
    }

    #[test]
    fn conflicting_test_options_are_rejected() {
        assert!(parse(&["test", "app", "-j", "0"]).unwrap_err().contains("at least 1"));
        assert!(parse(&["test", "app", "-j", "many"]).unwrap_err().contains("needs a number"));
        assert!(
            parse(&["test", "app", "--ignored", "--include-ignored"]).unwrap_err().contains("cannot be used together")
        );
        assert!(parse(&["test", "app", "-p", "lib", "--workspace"]).unwrap_err().contains("cannot be used together"));
        assert!(parse(&["test", "app", "--timeout", "soon"]).unwrap_err().contains("milliseconds"));
    }

    #[test]
    fn color_choice_interacts_with_no_color_and_the_terminal() {
        assert!(color_enabled(ColorChoice::Always, true, false));
        assert!(!color_enabled(ColorChoice::Never, false, true));
        assert!(color_enabled(ColorChoice::Auto, false, true));
        assert!(!color_enabled(ColorChoice::Auto, true, true));
        assert!(!color_enabled(ColorChoice::Auto, false, false));
    }

    fn env_of<'a>(pairs: &'a [(&'a str, &'a str)]) -> impl Fn(&str) -> Option<String> + 'a {
        move |name| pairs.iter().find(|(key, _)| *key == name).map(|(_, value)| value.to_string())
    }

    #[test]
    fn hyperlinks_follow_force_hyperlink_then_the_terminal_that_is_running() {
        assert!(!hyperlinks_supported(&env_of(&[])));
        assert!(hyperlinks_supported(&env_of(&[("FORCE_HYPERLINK", "1")])));
        assert!(!hyperlinks_supported(&env_of(&[("FORCE_HYPERLINK", "0"), ("WT_SESSION", "x")])));
        assert!(hyperlinks_supported(&env_of(&[("FORCE_HYPERLINK", "1"), ("TERM", "dumb")])));
        assert!(hyperlinks_supported(&env_of(&[("WT_SESSION", "abc")])));
        assert!(hyperlinks_supported(&env_of(&[("TERM_PROGRAM", "iTerm.app")])));
        assert!(hyperlinks_supported(&env_of(&[("VTE_VERSION", "6800")])));
        assert!(!hyperlinks_supported(&env_of(&[("VTE_VERSION", "4000")])));
        assert!(hyperlinks_supported(&env_of(&[("TERM", "xterm-kitty")])));
        assert!(!hyperlinks_supported(&env_of(&[("TERM", "dumb"), ("WT_SESSION", "abc")])));
        assert!(!hyperlinks_supported(&env_of(&[("TERM", "screen-256color"), ("TERM_PROGRAM", "vscode")])));
        assert!(!hyperlinks_supported(&env_of(&[("TMUX", "/tmp/tmux-0/default,1,0"), ("TERM_PROGRAM", "vscode")])));
    }

    #[test]
    fn the_sarif_tool_lists_every_error_code_and_lint_with_its_link() {
        let tool = sarif_tool();
        let first = &tool.rules[0];
        assert_eq!(first.id, "E0001");
        assert_eq!(first.name, "Syntax error");
        assert_eq!(first.help_uri.as_deref(), Some("https://ricardomilos7.github.io/carrot/errors/E0001"));
        assert!(tool.rules.iter().any(|rule| rule.id == "E0215"));
        let lint = tool.rules.iter().find(|rule| rule.id == "L0007").expect("a rule for the lint");
        assert_eq!(lint.name, "unused_variables");
        assert_eq!(lint.help_uri.as_deref(), Some("https://ricardomilos7.github.io/carrot/lints/L0007"));
        assert!(tool.rules.iter().any(|rule| rule.id == "L0000"));
        assert!(tool.rules.iter().all(|rule| rule.id != "E9000"), "E9000 is not in the reference");
    }

    #[test]
    fn sarif_is_a_diagnostic_format() {
        assert_eq!(parse_format("sarif").unwrap(), DiagnosticFormat::Sarif);
        assert!(parse_format("xml").unwrap_err().contains("human, short, json, or sarif"));
    }

    #[test]
    fn the_check_summary_counts_each_severity_and_keeps_the_field_order() {
        let mut sources = SourceMap::default();
        let file = sources.add("a.ct".to_string(), String::new());
        let span = Span::new(file, 0, 0);
        let mut diags = Diagnostics::default();
        diags.error(carrot_diag::Code("E0003"), span, "one");
        diags.error(carrot_diag::Code("E0003"), span, "two");
        diags.warning(carrot_diag::Code("E0215"), span, "three");
        let stats = CheckStats { files: 3, started: std::time::Instant::now() };
        let line = check_summary_json(&diags, 2, Some(2), stats);
        assert!(line.ends_with('\n'), "the summary is one line");
        let prefix = format!(
            "{{\"type\":\"check-summary\",\"version\":{},\"errors\":2,\"warnings\":1,\"shown\":2,\"limit\":2,\"files\":3,\"elapsed_ms\":",
            carrot_diag::JSON_VERSION
        );
        assert!(line.starts_with(&prefix), "unexpected summary: {line}");
        let elapsed = line[prefix.len()..].trim_end().trim_end_matches('}');
        assert!(elapsed.parse::<u128>().is_ok(), "elapsed_ms is not a number: {elapsed:?}");
        let clean = check_summary_json(&Diagnostics::default(), 0, None, stats);
        assert!(clean.contains("\"limit\":null,\"files\":3,"), "a clean summary has no limit: {clean}");
    }

    #[test]
    fn width_comes_from_the_flag_then_columns_then_the_default() {
        assert_eq!(terminal_width(Some(100), Some("40")), 100);
        assert_eq!(terminal_width(None, Some("40")), 40);
        assert_eq!(terminal_width(None, Some(" 100 ")), 100);
        assert_eq!(terminal_width(None, Some("0")), 80);
        assert_eq!(terminal_width(None, Some("wide")), 80);
        assert_eq!(terminal_width(None, None), 80);
        assert_eq!(terminal_width(Some(0), Some("40")), 0);
    }

    #[test]
    fn parse_args_reads_the_diagnostic_options() {
        let argv: Vec<String> = [
            "build",
            "app.ct",
            "--diagnostic-format",
            "json",
            "--color",
            "always",
            "--width",
            "100",
            "--error-limit",
            "3",
        ]
        .map(String::from)
        .to_vec();
        let args = parse_args(&argv).unwrap();
        assert_eq!(args.diagnostics.format, DiagnosticFormat::Json);
        assert_eq!(args.diagnostics.color, ColorChoice::Always);
        assert_eq!(args.diagnostics.width, Some(100));
        assert_eq!(args.diagnostics.error_limit, Some(3));
        let argv: Vec<String> = ["run", "app.ct", "--no-color", "--error-limit", "0"].map(String::from).to_vec();
        let args = parse_args(&argv).unwrap();
        assert_eq!(args.diagnostics.color, ColorChoice::Never);
        assert_eq!(args.diagnostics.error_limit, None);
    }

    #[test]
    fn parse_args_rejects_bad_diagnostic_values() {
        for argv in [
            ["build", "a.ct", "--diagnostic-format", "xml"],
            ["build", "a.ct", "--color", "sparkles"],
            ["build", "a.ct", "--width", "wide"],
            ["build", "a.ct", "--error-limit", "-1"],
        ] {
            let argv: Vec<String> = argv.map(String::from).to_vec();
            assert!(parse_args(&argv).is_err(), "{argv:?} should be rejected");
        }
    }

    #[test]
    fn the_last_color_flag_wins() {
        let argv: Vec<String> = ["build", "a.ct", "--color", "always", "--no-color"].map(String::from).to_vec();
        assert_eq!(parse_args(&argv).unwrap().diagnostics.color, ColorChoice::Never);
        let argv: Vec<String> = ["build", "a.ct", "--no-color", "--color", "always"].map(String::from).to_vec();
        assert_eq!(parse_args(&argv).unwrap().diagnostics.color, ColorChoice::Always);
    }

    fn is_code(text: &str) -> bool {
        let bytes = text.as_bytes();
        bytes.len() == 5 && bytes[0] == b'E' && bytes[1..].iter().all(u8::is_ascii_digit)
    }

    #[test]
    fn every_registry_code_has_a_checked_reference_section() {
        let registry = include_str!("../../../tests/README.md");
        let mut codes: Vec<&str> = registry
            .lines()
            .filter_map(|line| {
                let rest = line.strip_prefix("| ")?;
                let code = &rest[..rest.find(' ')?];
                is_code(code).then_some(code)
            })
            .collect();
        assert!(codes.len() > 20, "the registry has only {} codes", codes.len());
        codes.sort_unstable();
        codes.dedup();
        for code in &codes {
            let section = explain_section(code).unwrap_or_else(|| panic!("no reference section for {code}"));
            assert!(section.contains(&format!("## {code}:")), "{code} has no heading: {section}");
            assert!(section.contains("**How to fix:**"), "{code} has no fix");
            assert!(section.contains(&format!("//~ {code}")), "{code} prints no checked example");
            assert!(
                ERROR_DOCS.contains(&format!("error-example: {code}"))
                    || ERROR_DOCS.contains(&format!("warning-example: {code}")),
                "{code} has no checked example"
            );
        }
        let listing = code_list();
        let listed: Vec<&str> = listing.lines().filter_map(|line| line.split(':').next()).collect();
        let listed_errors: Vec<&str> = listed.iter().copied().filter(|c| c.starts_with('E')).collect();
        assert_eq!(listed_errors, codes, "the reference must list exactly the registry codes");
        let mut expected_lints: Vec<&str> =
            std::iter::once(lint::UNKNOWN_LINT_CODE).chain(carrot_lint::Lint::ALL.iter().map(|l| l.code())).collect();
        expected_lints.sort_unstable();
        let listed_lints: Vec<&str> = listed.iter().copied().filter(|c| c.starts_with('L')).collect();
        assert_eq!(listed_lints, expected_lints, "the reference must list exactly the registered lints");
        assert!(explain_section("E9999").is_none());
        assert!(explain_section("e0003").is_some(), "codes are accepted in lower case");
        assert!(explain_section("L0007").is_some(), "lint codes are explained");
        assert!(explain_section("l0007").is_some(), "lint codes are accepted in lower case");
        assert!(explain_section("unused_variables").is_some(), "lint names are explained");
        assert!(explain_section("L0000").is_some(), "unknown_lint is explained by code");
        assert!(explain_section("unknown_lint").is_some(), "unknown_lint is explained by name");
        assert_eq!(
            carrot_diag::explain_url("unused_variables").as_deref(),
            Some("https://ricardomilos7.github.io/carrot/lints/L0007")
        );
        assert!(explain_section("no_such_lint").is_none());
    }
}
