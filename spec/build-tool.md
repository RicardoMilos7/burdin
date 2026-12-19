# The build tool: command surface and Cargo parity

Carrot's build tool is the `carrot` executable. This page records which commands it has, which Cargo commands it
deliberately does not have, and what the command line promises. Issue #338 settled the surface; the behavior of a
command is its own specification (`spec/profiles.md`, `spec/packages.md`, `spec/test-runner.md`, ...). The tests
are `carrot_test_driver check_cli`.

## BT1. The command list

A command is in scope when `carrot <command>` is listed by `carrot --help` and has a `carrot <command> --help` page.
The complete list (`carrot --help` shows it in this order's spirit: the commands used every day first, the specialized
ones last; `carrot commands` lists every command alphabetically):

| Command | What it does | Specification |
| --- | --- | --- |
| `build` | compile a file or package into an executable | `README.md`, "The driver contract" |
| `run` | build and run a program, passing the program's arguments after `--` | `README.md` |
| `test` | build and run the `test` blocks (and doc tests) of a package | `spec/test-runner.md` |
| `bench` | build and measure the `bench` blocks | `spec/bench.md` |
| `fuzz` | build a `fuzz` target with libFuzzer and fuzz it | `spec/fuzz.md` |
| `check` | type-check and run the memory and constant-evaluation checks, without code generation | `spec/check.md` |
| `fmt` | format source files, with one style and nothing to configure | `spec/fmt.md` |
| `lint` | report and fix common mistakes | `spec/lint.md` |
| `fix` | apply the compiler's and the linter's machine-applicable fixes | `spec/fix.md` |
| `ssr` | structural search and replace | `spec/refactor.md` |
| `refactor` | extract, inline, change a signature, or move an item | `spec/refactor.md` |
| `doc` | generate documentation as a site, JSON, or a coverage report, and serve the site with `--serve` | `spec/doc.md` |
| `std` | serve the standard library's documentation on localhost | `spec/doc.md`, DC27 |
| `new` | create a package directory (`--lib` or `--bin`) | `carrot_test_driver check_new` |
| `init` | write a package into an existing directory | `carrot_test_driver check_new` |
| `add` | add a path, git, or official dependency and update `carrot.lock` | `spec/packages.md` |
| `remove` | remove a dependency from `carrot.toml` and update `carrot.lock` | `spec/packages.md`, PKG55 |
| `clean` | remove a package's build output, and with `--cache` the caches | `spec/packages.md`, PKG19 |
| `package` | write the package's reproducible archive to `target/package` | `spec/packages.md`, PKG20-PKG22 |
| `vendor` | copy the git dependencies into `vendor/` for offline builds | `spec/packages.md`, PKG23-PKG24 |
| `install` | build and install a package's binary targets into `<root>/bin` | `spec/packages.md`, `carrot_test_driver check_install` |
| `update` | update one or all dependencies in `carrot.lock` within their requirements | `spec/packages.md`, PKG44 |
| `tree` | print the dependency tree of a package | `spec/packages.md`, PKG45 |
| `metadata` | emit machine-readable JSON metadata for editors and tooling | `spec/packages.md`, PKG46 |
| `login` | save a registry authentication token outside the repository | `spec/packages.md`, PKG47 |
| `logout` | remove one or all saved registry tokens | `spec/packages.md`, PKG59 |
| `publish` | validate, package, and publish a package to a registry | `spec/packages.md`, PKG48 |
| `yank` | mark a published package version as yanked (or unyanked with `--undo`) | `spec/packages.md`, PKG49 |
| `search` | search the package registry | `spec/packages.md`, PKG50 |
| `owner` | add, remove, or list owners of a local registry package | `spec/packages.md`, PKG60 |
| `uninstall` | remove an installed package's binaries | `spec/packages.md`, PKG61 |
| `info` | print the latest package information from a registry | `spec/packages.md`, PKG62 |
| `repl` | start an interactive session | `spec/repl.md` |
| `watch` | rerun `check`, `build`, `test`, or `run` when the sources change | `spec/watch.md` |
| `debug` | build with debug information and start a debugger | `spec/debug.md` |
| `expand` | print the source after constants, derives, default arguments, and operators | `spec/inspect.md` |
| `asm` | print one function's assembly or LLVM IR with its source | `spec/inspect.md` |
| `bloat` | report where a binary's size comes from | `spec/inspect.md` |
| `bindgen` | generate a module from a C header (or a Rust crate), or a C header for a package | `spec/bindgen.md`, `spec/rust-interop.md` |
| `explain` | print the reference entry for an error code | `docs/error-codes.md` |
| `lsp` | run the language server on standard input and output | `spec/lsp.md` |
| `dap` | run the debug adapter on standard input and output | `spec/debug.md` |
| `commands` | list every command with its summary, alphabetically | this page |
| `completions` | print the completion script for bash, zsh, fish, or PowerShell | this page, BT9 |
| `man` | print a manual page in roff, or write all of them to a directory | this page, BT9 |
| `help` | print the help of a command | this page |

The `carrot` **proxy** (`spec/toolchain.md`) adds `toolchain` and `+<toolchain>` before it runs a compiler. A
compiler run directly refuses them with a message naming the proxy.

## BT2. Cargo commands that are planned but not copied yet

These Cargo commands are in the plan, each owned by its issue. Until that lands, the command is an unknown command
(exit status 2, with the closest command suggested), not a silent no-op.

| Cargo command | Carrot plan |
| --- | --- |
| build timing reports | issue #472 |
| `--quiet` and a global `--verbose` output control (the `-v` of `test` and `bench` shows passing output) | issue #799 |

Registry protocols and workspaces have their own entries in `spec/stage1-subset.md`; offline mode landed with
`carrot vendor` (BT1, issue #350). The command surface will grow with the rest, and this table is the list of what
is still missing.

## BT3. What is deliberately not copied from Cargo

- **No plugin or external-subcommand dispatch.** `carrot frobnicate` is an unknown command even if a
  `carrot-frobnicate` executable is on `PATH`. Every command in BT1 is part of the tool.
- **No proc-macros, `links`/`-sys` native-build protocol, or Cargo `build.rs` conventions.** A package's generated
  code comes from `build.ct` (`spec/build-scripts.md`) or from `carrot bindgen`; there is no other native build
  hook.
- **No HTTP registry client.** Dependencies come from a path, a git repository, or the packages bundled with the
  compiler (`spec/packages.md`, PKG2). The registry of PKG56 is a directory of JSON index files and tar archives;
  `publish`/`search`/`yank`/`login` speak to it, an `http(s)://` registry is refused by name, and consuming a
  registry package as a dependency is not part of v1.
- **No `RUSTFLAGS`-style arbitrary compiler flags in config.** The build tool reads `carrot.toml`,
  `.carrot/config.toml` / `<CARROT_HOME>/config.toml`, and the documented environment variables in BT5.
- **No formatting configuration.** `carrot fmt` has one style and no options (`spec/fmt.md`).
- **No `--manifest-path` on build commands.** The target is the positional argument; `carrot add` is the one
  command with `--manifest-path`, because it edits a file (`spec/packages.md`).

## BT4. The command line

- `carrot` with no arguments, `carrot --help`, and `carrot help` print the command list and exit 0. The list is ordered by use: build, run, test, and check first, then package setup, code tidying, measuring, refactoring and inspection, and packaging, bindings, and editor tooling last. `carrot commands` prints the same commands alphabetically and takes no arguments.
- `carrot help <command>` and `carrot <command> --help` print the command's page and exit 0 (`carrot help help`, like
  `carrot help`, prints the command list). `--help` or `-h` after `--` belongs to the program being run, not to
  `carrot`.
- An unknown command, an unknown option, and a missing required argument are usage errors: a message, the
  command's usage line, and ``For more information, try `carrot <command> --help`.``. The exit status is 2.
- `carrot -V`/`--version` prints the version, channel, target, LLVM version, commit, and build profile, and exits
  0. It takes no arguments.
- The options of a command are documented only on that command's page; the root page lists commands and their
  one-line summaries.
- A command that has a target takes it as a positional argument, before any options and before `--`. `--` ends
  `carrot`'s options: `run` and `debug` pass what follows to the program, `fuzz` passes it to libFuzzer.
- The target may be left out, and then it is the working directory: `carrot run` in a package runs it, exactly as
  `carrot run .` does. `build`, `run`, `check`, `lint`, `fix`, `doc`, `debug`, `expand`, `bloat`, and `watch` take
  it so; `ssr` and `refactor` take it after their first word. `test`, `bench`, `asm`, and `fuzz` take a name after
  the target (a test filter, a function, a fuzz target), so their first word is the target only when it names a
  path: a `.ct` file, a word with `/` or `\`, or an existing file or directory. Any other first word is the name,
  and the target is `.`: `carrot test parse` runs the tests whose names contain `parse` in the working package.
  `carrot watch` reads the options after its command word as that command's options.
- Each command has a short alias, which the command accepts wherever its name is accepted and which help shows.
  `carrot r app` is `carrot run app`. The aliases are: `b` build, `r` run, `t` test, `c` check, `n` new, `i` init,
  `a` add, `rm` remove, `f` fmt, `l` lint, `fx` fix, `d` doc, `bn` bench, `w` watch, `rp` repl, `dbg` debug, `fz` fuzz,
  `cl` clean, `s` ssr, `rf` refactor, `xp` expand, `as` asm, `bl` bloat, `ex` explain, `pk` package, `v` vendor,
  `in` install, `up` update, `tr` tree, `md` metadata, `lg` login, `lo` logout, `pb` publish, `yk` yank, `sr` search, `bg` bindgen, and `h` help. The remaining commands have none.
- Long options accept `--option value` and `--option=value`. A flag that takes no value rejects `--flag=value`.
  `-j4` is `-j 4`.

## BT5. Configuration files and environment variables

Configuration is read from `.carrot/config.toml` (project/workspace) and `<CARROT_HOME>/config.toml` (user),
with the following precedence from highest to lowest (issue #351):

1. CLI flags (`-j`/`--jobs`, `--offline`, `--registry`, `--color`/`--no-color`, `--token`).
2. Environment variables (`CARROT_TARGET_DIR`, `CARROT_JOBS`, `CARROT_OFFLINE`, `CARROT_REGISTRY`,
   `CARROT_COLOR` / `NO_COLOR`, `CARROT_REGISTRY_TOKEN`).
3. Explicit config file (`CARROT_CONFIG`, when set).
4. Project config (`<package-or-workspace-root>/.carrot/config.toml`).
5. User config (`<CARROT_HOME>/config.toml`).
6. Built-in defaults (`<root>/target`, machine parallelism, online, no default registry, `auto` color).

Supported tables in `config.toml`: `[build]` (`target-dir`, `jobs`), `[net]` (`offline`), `[term]` (`color`),
`[registry]` (`default`, `token`), and `[source.*]` (`spec/packages.md`, PKG43).

The variables the tool reads are listed on the root help page: `CARROT_CC`, `CARROT_LD`, `CARROT_INCREMENTAL`,
`CARROT_JOBS`, `CARROT_HOME`, `CARROT_CONFIG`, `CARROT_TARGET_DIR`, `CARROT_OFFLINE`, `CARROT_REGISTRY`,
`CARROT_REGISTRY_TOKEN`, `CARROT_COLOR`, `CARROT_CODEGEN_UNITS`, `LLVM_SYS_231_PREFIX`, `COLUMNS`, `FORCE_HYPERLINK`,
and `NO_COLOR`. The build-script environment adds `CARROT`, `CARROT_MANIFEST_DIR`, `CARROT_OUT_DIR`, and
`CARROT_PROFILE` (`spec/build-scripts.md`, BS3); the release build adds `CARROT_VERSION` and `CARROT_CHANNEL`
(`docs/releasing.md`).

## BT6. Exit statuses

| Status | Meaning |
| --- | --- |
| 0 | success |
| 1 | a compile, check, test, lint, doc, or package error; a dependency that cannot be resolved; a manifest or profile error |
| 2 | a usage error, an invalid option value, an unreadable build output directory, or a refused operation such as `carrot new` on an existing path |
| the program's | `carrot run`, `carrot debug`, and `carrot profile` pass the program's exit status through; a signal is `128 + signal` on Unix |
| 101 | the compiler itself panicked (a bug) |

## BT7. One flow through the build commands

`build`, `run`, `test`, and `check` share one front end and one set of diagnostics; they differ only in what they
do after checking (`spec/check.md`, CK1). A package that passes `check` gets as far as code generation in `build`,
and `test` runs the same checked program's test dispatcher. `carrot_test_driver check_cli` builds a fixture package, runs
it, checks it, and tests it in one flow, and checks that the unknown-command and out-of-scope-command behavior of
BT2 holds.

## BT8. Quiet and verbose output

`build`, `run`, and `check` take two flags for what they print besides their results (issue #799):

- `-q`/`--quiet` prints only errors. Warnings and informational notes (such as `note: skipped` for a workspace member
  with no `src/main.ct`) are left out, in every diagnostic format. Errors print as they do without the flag, and a
  SARIF log is still written under `build` and `check`, holding only the errors. A result a command asks for is
  unchanged: a program's output under `run`, and `check --print-instances` or `--explain-ownership`.
- `-v`/`--verbose` prints, to standard error, `compiling <target>`, then each phase of the compilation with its
  wall time, in this order: `dependencies` (the lockfile and git packages), `load` (the package and its modules),
  `build scripts`, `parse and check` (parsing, name resolution, type checking, and the memory checks) followed by
  five indented sub-phase lines — `  parse (<n> files): <t>`, `  resolve: <t>`,
  `  check bodies (<checked> checked, <cached> cached): <t>`, `  memory checks: <t>`, and `  const eval: <t>` — and,
  for `build` and `run` only, `codegen` followed by one `codegen unit <i> of <n>` line per unit, in unit order, and
  `link`. `check` stops after `parse and check` and its sub-phases. A fresh cached executable replaces the skipped
  phases with `phase cache: ...` (skipping the front end, codegen, and link on a pre-check hit, or codegen and link on
  a post-check hit). A failed compilation
  prints the phases that finished, then its errors. The program's output and exit status are unchanged. The unit
  lines do not depend on `-j`: the units are numbered by the split, not by the order their threads finish.
- The two flags conflict (exit status 2). `-q` is valid only for `build`, `run`, and `check`; `-v` is also the test
  and bench runners' flag for their own output, and `carrot fuzz` rejects it. The timings vary from run to run, so
  the checks compare the phase names and the unit numbers, and golden text only for the quiet error output.

The flags change only what is printed: `--error-limit`, `--color`, `--width`, and `--diagnostic-format` keep their
meaning under both.

## BT9. Shell completions and manual pages

Both are generated from the command tree that `carrot --help` renders (`crates/carrot_driver/src/cli.rs`), so a new
command or option appears in them with its help text and there is no second list to keep in step (issue #363). Neither
needs a project, a network, or a toolchain other than the driver, and both write the same bytes on every run.

- `carrot completions <bash|zsh|fish|powershell>` writes the shell's script to standard output. The script completes
  the command names and their aliases, every option of a command (long and short, with the help text where the shell
  shows one), an option's value (a file or directory for a path, the listed words for `a|b|c` and for a fixed set such
  as `--color`), the command after `help` and `man`, the shell after `completions`, and a file or directory for a
  command's target. No shell, a second word, or an unknown shell is a usage error (exit status 2).
- `carrot man [<command>]` writes one manual page in roff to standard output: `carrot(1)` for the tool, or
  `carrot-<command>(1)` for a command (its alias is accepted). A page has NAME, SYNOPSIS, ARGUMENTS, OPTIONS, and the
  command's notes; the `carrot(1)` page lists every command and the environment variables (BT5). `--out <dir>` writes
  `carrot.1` and `carrot-<command>.1` for every command, or only the named page, into the directory (created when
  missing) and prints each path. An unknown command, a second word, or an unknown option is a usage error.
- The scripts are installed by the user; `carrot completions --help` shows where each shell reads them. The manual
  pages are the same text as `carrot help <command>`, so `carrot help` remains the reference when `man` is not
  installed.

## BT10. Examples, integration tests, and benches layout

A package directory may contain auxiliary targets alongside `src/` (issue #349):

- `examples/<name>.ct` or `examples/<name>/main.ct`: built with `carrot build --example <name>` (or `--examples`
  for all) into `<target_dir>/carrot/<profile>/examples/<name>`, and run with `carrot run --example <name> [-- <args>...]`.
- `tests/<name>.ct` or `tests/<name>/main.ct`: integration test targets, discovered automatically by `carrot test`
  and selectable individually with `carrot test --test <name>`.
- `benches/<name>.ct` or `benches/<name>/main.ct`: benchmark targets, discovered automatically by `carrot bench`
  and selectable individually with `carrot bench --bench <name>`.

When the package has `src/lib.ct`, each auxiliary target is compiled against the package as a normal library
dependency, so it imports the package's public API via standard `use <package>.<item>` syntax.

## BT11. Target selection

`build`, `run`, `test`, and `check` select targets — the parts of a package a command acts on — with flags
(issue #355). The defaults, and the per-target error reporting when several targets are built or checked:

- **Defaults.** `build` builds the package's binary targets (every one when it has several `[[bin]]` or
  `src/bin/` targets, else `src/main.ct`), or its `[lib]` artifact when it is a library package. `run` runs
  exactly one program. `check` checks the default target. `test` runs the unit tests, the integration tests of
  BT10, and the doc tests.
- **`--bin <name>` / existence errors.** `build --bin`, `run --bin`, and `check --bin` act on one named binary
  target; an unknown name lists the package's binaries with the closest suggested (PKG58). `build --bins` and
  `check --bins` take every binary (for `build` that is also the default when there are several).
- **`--lib`.** `build --lib` builds only a `[lib]` package's artifact and refuses a package without one;
  `check --lib` checks only the library the way `--tests` checks a library; `test --lib` runs only the
  library's own `test` blocks, skipping integration and doc tests. `test --doc` and `test --test <name>` keep
  their meanings (BT10).
- **`--all-targets`.** `build --all-targets` builds the binaries, the examples, and a `[lib]` artifact;
  integration tests and benches are not build products (they are built by `test` and `bench`). `check
  --all-targets` checks the binaries, the examples, the integration tests, and the benches — the library's
  modules are covered by those checks, and a library-only package is checked as its library. With
  `--all-targets`, every target is attempted even when an earlier one failed: each target's diagnostics print
  as its own check prints them (prefixed by a `checking <target> (<package>)` line in human formats), and the
  run ends with `error: \`carrot build --all-targets\`: <n> of <total> targets failed: <labels>` (likewise for
  `check`), exiting 1. `-o` cannot combine with `--all-targets`.
- **Conflicts are usage errors (exit 2).** `--bin` with `--bins`, either with `--example`/`--examples`,
  `--all-targets` with any single-kind selector, `--lib` with `--bin`/`--bins`, `run` with `--bins`,
  `--all-targets`, or `--lib`, and `test --lib` with `--doc`/`--test` cannot be combined.
- **Workspace selection composes.** With `-p`/`--workspace`, the selection flags apply to every selected
  member in workspace order.

Tests: `crates/carrot_driver/tests/build_tool_issues.rs` (`target_selection_flags`,
`test_lib_runs_only_the_library_tests`), `crates/carrot_driver/tests/build_tool_layout_config.rs` (BT10).

## BT12. Build timing reports

`carrot build` accepts `--timings[=<format>]` and `--timings-out <path>` to write a machine-readable report of
per-unit compile and link times and generic monomorphization counts (issue #472):

- **Formats.** `--timings` and `--timings=json` write a JSON report (`schema_version: 1`). `--timings=chrome-trace`
  writes a Chrome Trace Event Format file (`traceEvents` with `"ph": "X"`, microsecond `ts`/`dur`, and
  `displayTimeUnit: "ms"`), loadable in `chrome://tracing` and Perfetto. Any other format value is a usage error
  (exit 2).
- **Output path.** By default, the report is written to `<target_dir>/carrot-timings.json` (for `json`) or
  `<target_dir>/carrot-timings.trace.json` (for `chrome-trace`), where `<target_dir>` is the workspace or package
  target directory (or the current directory when building a standalone `.ct` file). `--timings-out <path>` writes
  the report to `<path>` instead (implying `--timings=json` when `--timings` is not given). On success, `carrot
  build` prints `timings: wrote <path>` to standard error unless `-q`/`--quiet` is set.
- **Contents.** Each built unit records its target, name, kind (`bin`, `lib`, `example`, or `file`), cache status
  (`cached`, `cache_kind`), start and duration in milliseconds, per-phase timings (`dependencies`, `load`,
  `build scripts`, `parse and check` with its five sub-phases, `codegen` with per-codegen-unit timings, and `link`),
  and `generic_instances` (grouped generic function and type monomorphizations with counts and instance names).
  Workspace builds (`--workspace`, `-p`) and multi-target builds (`--bins`, `--examples`, `--all-targets`) record
  every compiled unit in one report.
- **Shared codegen worker timings.** When newly built library archives and/or the program use a shared codegen
  pool, the JSON report also includes `codegen_batches`. Each batch contains `worker_spans` with job name and
  kind (`archive` or `program`), a one-based worker index, operation, and one-based `cgu_index`/`cgu_total`
  where applicable. `queued_ms` and `start_ms` are offsets since the report began; `queue_ms` covers when work was
  enqueued until a worker picked it up, and `worker_ms` is the wall interval from pickup to operation return.
  The initial queue can wait during remaining batch planning and pool startup. A `prepare_module` operation can
  write a one-unit object itself or enqueue follow-on `split_unit` tasks; a `partition_unit` directly lowers and
  compiles an independent unit. Worker elapsed time is not CPU time and excludes result collection, job
  finalization, archive and manifest writing, and link. The existing per-phase times can include queue delay
  and overlap other workers. `success` describes the worker operation, not the subsequent archive write or link.
  Chrome Trace uses `codegen_worker` events on separate batch/worker lanes, with actual start/duration and
  `queued_us`/`queue_us` in each event's arguments. This is additive to the existing codegen-unit summaries.
  No worker spans are fabricated for standalone codegen or cache hits that skip codegen.
- **Scope and errors.** `--timings` and `--timings-out` are valid only on `carrot build` (usage error, exit 2, on
  other commands). When a build fails, no report is written if compilation fails before any unit finishes; if a
  multi-target build fails after some units finish, the partial report is still written before exiting 1.

Tests: `crates/carrot_driver/tests/build_timings.rs`.

## BT13. The linker

Issues #335 and #1487. A build links with the fastest linker that is installed, and needs no option for it:

| Platform | Default | How it runs |
| --- | --- | --- |
| Linux | `mold`, then `lld`, then the system linker | through `cc`, with `-fuse-ld=` |
| macOS | Apple's `ld` | through `cc` |
| Windows | `lld-link`, then `link.exe` | by itself, with no compiler driver |

- `lld-link` is looked for on `PATH` and then in the Visual Studio installation that the build links against (its C++
  Clang tools component).
- `CARROT_LD` names another linker. On Linux and macOS it is a name (`mold`, `wild`, `lld`, ...), a path, or `platform`
  for the compiler driver's own. `wild` is used only when it is named, because wild 0.11 refuses some symbol names. On
  Windows it is `lld` (or `lld-link`, or its path) or `link` (or `platform`); another name is a usage error. So is `lld`
  when no `lld-link` is found.
- `CARROT_CC` names the C compiler driver that links. On Windows, setting it makes the link go through that driver:
  `cl`, or `clang-cl`, which gets the linker as `-fuse-ld=`. `--lto` and the profile options need a compiler driver, so
  they go through one there too.
- `--lto` refuses `mold` and `wild`, which cannot read LLVM bitcode, and chooses no linker by itself. Sanitizer and fuzz
  builds always keep the compiler driver's linker (`spec/sanitizers.md`).
- A failed link names the linker that was chosen and the variable that changes it.

Tests: `carrot_test_driver check_linker`; the unit tests in `crates/carrot_driver/src/linker.rs` and `msvc.rs`.

## BT14. Experimental Cranelift development backend

A driver built with the optional `cranelift` Cargo feature accepts `--backend cranelift` on
`carrot build` and `carrot run`. `carrot run --jit` selects Cranelift and executes its machine code
in a separate child process, without invoking the system linker. Neither flag silently falls back.
An explicit `--backend llvm` uses LLVM. On x86-64 Linux, a feature-enabled driver tries Cranelift AOT for
supported single-file dev builds without a backend flag. Scripts, packages, instrumented builds, and programs
whose runtime behaviour cannot be preserved use LLVM; the fallback reuses the already checked program. The
standalone run cache distinguishes this automatic policy from explicit LLVM and still skips recompiling an
unchanged file. JIT is never selected automatically. Release builds
remain LLVM-only.

The experiment accepts a standalone Carrot source file and the unoptimized native dev profile.
Explicit bare AOT is available in feature-enabled builds on native Linux and is a preview on
native x86-64 and ARM64 macOS or native x86-64 Windows MSVC. JIT remains Linux-only.
It supports scalar computation, structured control flow, scalar borrowing, direct calls and literal
output. Explicit modes also support bounded local scalar arrays with literal indices, including copies
and assignments between named locals of the same type. This does not add an aggregate calling
convention or dynamic indexing. Packages, statics accessed at run time, most aggregates and runtime services, external
libraries and FFI, program arguments, instrumented builds, cross-compilation, and `carrot test --jit`
are not part of this checkpoint. The same checked front end runs first in each mode. An unsupported
program fails before execution or output-file replacement. Experimental panic diagnostics do not
provide LLVM's full source-level backtrace.

The Linux x86-64 CI step reuses `cargo test --profile ci --locked -p carrot_driver --features cranelift --test dev_backend`.
Its explicit parity cases run the same standalone source with LLVM, Cranelift AOT and JIT. Each mode must match
the fixture's exact stdout and exit status and report only its own codegen or execution phase. The named
unsupported cases instead establish successful LLVM behavior and require an explicit Cranelift diagnostic, exit
status 1, and no program output from either Cranelift mode. Promote a fixture from an unsupported case to the
parity manifest when both Cranelift modes support it; do not skip it or test the automatic fallback in its place.

## Tests

`carrot_test_driver check_cli` checks:

- every command in BT1 is listed by `carrot --help`, and `carrot help <command>` and `carrot <command> --help`
  exit 0 and name the command;
- the root help is the golden command list (summaries and order), and a representative command page is golden;
- an unknown command exits 2 with `unknown command` and a suggestion for a near miss;
- every out-of-scope command in BT2 is rejected as unknown with exit status 2;
- `carrot -V` and `carrot --version build` behave as BT4 says;
- one fixture package goes through `build`, `run`, `check`, and `test` (BT7);
- each completion script names every command, alias, and option of the tree, is deterministic, parses in bash, zsh,
  and fish (when installed), and completes through bash and PowerShell (when installed); `carrot man` pages name every
  option, `new`'s page is golden, `--out` writes one file per page, and groff accepts them without warnings
  (BT9).

`carrot_test_driver check_verbosity` checks BT8 with the fixture packages under `tests/verbosity/`: the quiet output of a
warning-only package and of a failing one (golden text under `tests/verbosity/golden/`), in every format; the phases
and the codegen units of `-v` with `-j 1` and `-j 8`; the cached-executable line; and the usage errors.
