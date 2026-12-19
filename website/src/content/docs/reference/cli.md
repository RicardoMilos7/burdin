---
title: Command line
description: Every carrot command, what it does, and where to read more. Output from carrot --help for the installed version.
---

The `carrot` program builds, runs, tests, checks, formats, and documents Carrot code. Every command takes a single `.ct`
file or a package directory (one with a `carrot.toml`), unless it says otherwise.

```console
$ carrot --help
$ carrot help build
```

`carrot help <command>` prints the full options of one command, and `carrot commands` lists every command in alphabetical
order.

## Building and running

On Windows, if antivirus software blocks or removes an executable during a cache check or publication
(Windows error 225 or 226), Carrot stops with exit code 2 and reports the affected path. Check Windows
Security’s Protection history for the detection details.

| Command | What it does |
| --- | --- |
| `build` | Compile a file or package into an executable. `-o` names the output, `--release` selects the release profile. |
| `run` | Build a program and run it. |
| `check` | Type-check a program and run the memory checks, without generating code. It is the fastest way to see errors. |
| `clean` | Remove a package's build output. With `--cache`, also remove its caches. |
| `debug` | Build a program with debug information and start a debugger on it. |
| `profile` | Sample a program's CPU time and write an interactive SVG flame graph, folded stacks, Speedscope JSON, or pprof protobuf (`spec/profile.md`). |
| `watch` | Rerun `check`, `build`, `test`, or `run` whenever the sources change. |
| `repl` | Start an interactive session that checks and runs what you type. |

```console
$ carrot run hello.ct
$ carrot run --profile-alloc hello.ct
$ carrot run --profile-alloc-flamegraph alloc.folded hello.ct
$ carrot build -o hello hello.ct
$ carrot check .
```

Development, release, and test builds for the same target reuse the checked libraries when the dependencies and
features are unchanged. Switching to `--release` still compiles optimized library code, but does not check the
libraries again. Release builds still omit error trace frames.

### Experimental development backend

On native Linux, a compiler built with `cargo build -p carrot_driver --features cranelift` can opt in
to Cranelift for standalone scalar programs:

```console
$ carrot build --backend cranelift -o hello hello.ct
$ carrot run --backend cranelift hello.ct
$ carrot run --jit hello.ct
```

The JIT runs in a child process and skips system linking. This is a limited dev-mode experiment,
not selected automatically. A feature-enabled driver on x86-64 Linux can select Cranelift AOT by default
for simple standalone dev programs. It uses LLVM when the program needs unsupported runtime behaviour.
`--backend llvm` pins LLVM, and release builds and tests still use LLVM.

### Experimental direct library archives

On native Linux, `CARROT_EXPERIMENTAL_DIRECT_ARCHIVES=1` opts eligible multi-member libraries into
direct code generation. Each member is lowered from the checked program instead of reading the
whole archive's LLVM bitcode. This targets fresh archive builds, not executable cache hits.

```console
$ CARROT_EXPERIMENTAL_DIRECT_ARCHIVES=1 carrot build --release -v app.ct
```

The legacy path remains the default; cross builds, unsupported archives, and builds forced through
the whole-module route keep it. The experiment uses separate archive cache keys. Verbose output
names archives actually lowered directly.
It can change how code is optimized, so benchmark runtime-sensitive applications before shipping them.

### Profiling allocations

`carrot run --profile-alloc` installs the tracking allocation profiler as the default allocator (implying `-g` for
symbolized Carrot call stacks) and prints a report to standard error at exit: total allocations and bytes, peak live
memory and when it occurred, top call sites by bytes, short-lived allocations in loops, and leaks. Pass
`--profile-alloc-flamegraph <path>` to also write folded stacks (`frame1;frame2;... <bytes>`) for flame-graph viewers
such as `flamegraph.pl`, `inferno`, or `speedscope`.

### Building for another platform

`carrot build --target <triple>` builds for a platform other than the one you are on, and `carrot check --target
<triple>` checks the program as it is there. The targets are `x86_64` or `aarch64` with `unknown-linux-gnu`,
`apple-darwin`, or `pc-windows-msvc`. `target.os` and `target.arch` report the target, so a compile-time `if` on them
keeps the target's code.

```console
$ carrot build --target aarch64-unknown-linux-gnu --emit obj,asm -o hello hello.ct
$ CARROT_CC=clang CARROT_SYSROOT=/opt/aarch64-sysroot \
    carrot build --target aarch64-unknown-linux-gnu -o hello hello.ct
```

The link needs a clang driver and the target's system root, which you provide: `CARROT_CC_<TRIPLE>` or `CARROT_CC`
names the driver (`<TRIPLE>` is the triple in capitals with `_` for `-`, such as `CARROT_CC_AARCH64_UNKNOWN_LINUX_GNU`),
and `CARROT_SYSROOT_<TRIPLE>` or `CARROT_SYSROOT` names the root. The linker is lld unless `CARROT_LD` names another. A
Windows target links with `clang-cl` and the Windows SDK. Without a cross toolchain, `--emit obj` still writes the
object file. A program built for another platform cannot be run, tested, or benchmarked by Carrot, so `--target` is
only for `build` and `check`; it does not combine with `--sanitize`, profile-guided optimization, or a `[rust.crates]`
package. See `spec/cross-compilation.md` for the exact rules.

### Selecting features

`build`, `run`, `check`, `test`, `bench`, and `fuzz` accept `--features <list>` (comma- or space-separated, repeatable),
`--no-default-features`, and `--all-features` to select `[features]` of the entry package (`watch` passes them through).
Single-file `.ct` targets have no manifest and reject feature flags. See [packages and modules](/guide/packages-and-modules/#features).

### Build timing reports

`carrot build -v` prints phase and codegen-unit times. It also reports `library inliner copies`: the number of
archive-owned function bodies lowered for potential inlining, counting each copy in each codegen unit. Optimized
builds import small bodies directly reached from the program and at most one more layer of smaller helpers. Calls
that remain out of line use the optimized library archive. The copy count is not a count of successful LLVM inline decisions.

`carrot build --timings` writes a per-unit timing report recording compilation phases (`dependencies`, `load`,
`build scripts`, `parse and check` with its sub-phases, `codegen` with per-unit times, and `link`), cache hits, and
generic monomorphization counts:

```console
$ carrot build --timings
$ carrot build --timings=chrome-trace --timings-out build.trace.json
```

By default, `--timings` (or `--timings=json`) writes `<target_dir>/carrot-timings.json`, and `--timings=chrome-trace`
writes `<target_dir>/carrot-timings.trace.json` in Chrome Trace Event Format (loadable in `chrome://tracing` and
Perfetto). `--timings-out <file>` overrides the output path. See `spec/build-tool.md` (BT12).

## Testing and measuring

| Command | What it does |
| --- | --- |
| `test` | Build and run the `test` blocks of a file or package. |
| `bench` | Build and measure the `bench` blocks, with statistics and baselines. |
| `fuzz` | Build a `fuzz` target with libFuzzer and AddressSanitizer, and fuzz it. |

```console
$ carrot test .
$ carrot test --list .
```

## Code quality and changes

| Command | What it does |
| --- | --- |
| `fmt` | Format source files in the one style Carrot uses. There are no options to choose from. |
| `lint` | Report common mistakes and style issues, and with `--fix`, apply the safe fixes. |
| `fix` | Apply the machine-applicable fixes of the compiler and the linter across a package. With `--migrate`, also move the package to the next edition. |
| `ssr` | Structural search and replace: match a pattern written as Carrot code across a package. |
| `refactor` | Extract a function, inline one, change a signature, or move an item. |

## Packages and dependencies

| Command | What it does |
| --- | --- |
| `new` | Create a new package in a new directory. |
| `init` | Create a package in an existing directory. |
| `add` | Add a path or git dependency to `carrot.toml`, for example `carrot add geo --path ../geo`; with `--git`, `--subdir <dir>` selects a monorepo subdirectory and `--branch`, `--tag`, or `--rev` pins the reference. `--dev`, `--optional`, `--version <req>`, `--features <list>`, and `--no-default-features` choose the table and extras. Official packages are not added: `use json` loads one. |
| `remove` | Remove a dependency's line from `carrot.toml` and update `carrot.lock`, for example `carrot remove geo`. |
| `vendor` | Copy the git dependencies into `vendor/` for offline builds. |
| `update` | Update one or all dependencies in `carrot.lock` within their requirements. |
| `tree` | Print the dependency tree of a package (`--depth`, `--duplicates`, `--invert`, `--edges`). |
| `metadata` | Emit machine-readable JSON metadata (`--format-version 1`, `--no-deps`) for editors and tooling. |
| `login` | Save a registry authentication token in `<CARROT_HOME>/credentials.toml`. |
| `logout` | Remove a saved registry token, or all saved tokens. |
| `publish` | Validate metadata, package, and publish a package to a registry (`--dry-run` lists the files it would upload, `--allow-dirty` publishes from a dirty tree, `--registry`, `--token`). A breaking API change under a patch or minor bump warns but still publishes. |
| `yank` | Mark a published package version as yanked (or unyanked with `--undo`). |
| `search` | Search the package registry (`--limit`, `--registry`). |
| `owner` | Add, remove, or list owners for a package in a local registry. |
| `info` | Show a package's latest non-yanked registry version, checksum, description, and owners. |
| `install` | Build and install a package's binary targets into `<root>/bin` and add `<root>/bin` to `PATH`. |
| `uninstall` | Remove a package's installed binaries and install record. |
| `package` | Write the package's reproducible archive to `target/package`. |
| `bindgen` | Generate a Carrot module from a C header (`--include-header`, `-I`, `-D`, `--wrappers`) or a Rust crate, or a C header from a package (`--export`). |
| `interop` | Generate a typed local-process JSON dispatcher, `bindings.json` contract, and client bindings for annotated functions (`--lang python`, `javascript`, `csharp`, `swift`, or `kotlin`; `--module`, `--source`, `--out`). |

## Documentation and inspection

| Command | What it does |
| --- | --- |
| `doc` | Generate the documentation of a package as a site (including `README.md` and top-of-file module comments), with search, JSON, and a coverage report. `carrot doc . --serve` also serves the site on `127.0.0.1` (`--port <n>` picks the port, otherwise a free one; `--open` opens a browser). |
| `std` | Serve the standard library's documentation on `127.0.0.1` for offline lookup: `carrot std --open`. |
| `explain` | Print the reference entry for an error code or lint, such as `carrot explain E0100` or `carrot explain unused_variables`. |
| `expand` | Print the source after compile-time evaluation, derives, default arguments, and operators. |
| `asm` | Print the assembly or LLVM IR of one function, next to its source. |
| `bloat` | Report the size of each function, module, package, and generic in the executable. |

## Editors

| Command | What it does |
| --- | --- |
| `lsp` | Run the language server on standard input and output. The [editor setup](/getting-started/editors/) uses it. |
| `dap` | Run the debug adapter on standard input and output. |

## Shell completions and manual pages

`carrot completions <shell>` prints the completion script for `bash`, `zsh`, `fish`, or `powershell`. It completes
commands, their short aliases, every option, and the values of options with a fixed set of choices.

```console
$ carrot completions bash > ~/.local/share/bash-completion/completions/carrot
$ carrot completions zsh > "${fpath[1]}/_carrot"
$ carrot completions fish > ~/.config/fish/completions/carrot.fish
$ carrot completions powershell | Out-String | Invoke-Expression
```

`carrot man` prints the manual page of `carrot` in roff, and `carrot man build` the page of one command. `carrot man
--out <dir>` writes `carrot.1` and a `carrot-<command>.1` for every command, ready to copy into a `man1` directory.

```console
$ carrot man --out ~/.local/share/man/man1
$ man carrot-build
```

## Examples, integration tests, and benches

A package can place auxiliary targets under `examples/`, `tests/`, and `benches/` (`<name>.ct` or `<name>/main.ct`).
When the package has `src/lib.ct`, each target imports the package's public library API with `use <package>.<item>`:

- `carrot build --example <name>` (or `--examples` for all) builds example executables into `target/carrot/<profile>/examples/`.
- `carrot run --example <name> [-- <args>...]` builds and runs the named example.
- `carrot test` discovers and runs integration tests under `tests/` alongside unit and doc tests; `carrot test --test <name>` runs one integration test target, `carrot test --doc` only the doc tests, and `carrot test --lib` only the library's own `test` blocks.
- `carrot bench` discovers and measures benchmark targets under `benches/`; `carrot bench --bench <name>` runs one benchmark target.
- `carrot build --bin <name>` (and `carrot run --bin <name>`, `carrot check --bin <name>`) acts on one binary target; `--bins` acts on every binary; `--all-targets` on every target a command builds or checks. With `--all-targets` every target is attempted and a closing line names those that failed.

## Configuration and environment variables

Settings are read with the following precedence (highest to lowest):

1. CLI flags (`-j`, `--offline`, `--registry`, `--color` / `--no-color`, `--token`)
2. Environment variables (`CARROT_TARGET_DIR`, `CARROT_JOBS`, `CARROT_OFFLINE`, `CARROT_REGISTRY`, `CARROT_COLOR` / `NO_COLOR`, `CARROT_REGISTRY_TOKEN`)
3. `CARROT_CONFIG` (explicit path to a `config.toml` file)
4. Project `.carrot/config.toml` (package or workspace root)
5. User `<CARROT_HOME>/config.toml`
6. Built-in defaults

Supported tables in `config.toml`: `[build]` (`target-dir`, `jobs`), `[net]` (`offline`), `[term]` (`color`), `[registry]` (`default`, `token`), and `[source.*]`.

## Incremental builds

A command that checks a package keeps what it checked under `target/carrot/incremental/`. The next `carrot check`,
`build`, `run`, or `test` parses only the files that changed and checks only the functions that changed. There is nothing
to start or configure, and no background process. Changing a declaration (a signature, a type, or an import) checks every
function again.

`carrot build -v` shows how many function bodies were checked and how many were kept. `carrot clean` removes the kept
files, and `CARROT_INCREMENTAL=0` turns them off for one command.

## Choosing the linker

Carrot links with the fastest linker it finds:

| Platform | Default | Others |
| --- | --- | --- |
| Linux | `mold`, then `lld`, then the system linker | `CARROT_LD=wild` |
| macOS | Apple's `ld` | `CARROT_LD=lld` |
| Windows | `lld-link`, then MSVC `link.exe` | `CARROT_LD=link` |

To get `lld-link` on Windows, install LLVM and put its `bin` folder on `PATH`, or add the *C++ Clang tools for Windows*
component to Visual Studio.

`CARROT_LD` names a linker, and `CARROT_LD=platform` goes back to the platform's own. `CARROT_CC` names the C compiler
driver to link through (`cc` by default; Windows uses none unless you set it).

## All commands

Every subcommand listed by `carrot --help` (run `carrot help <command>` for its flags):

| Command | Alias | Summary |
| --- | --- | --- |
| `carrot build` | `b` | Compile a file or package into an executable |
| `carrot run` | `r` | Build a program and run it |
| `carrot test` | `t` | Build and run the `test` blocks of a file or package |
| `carrot check` | `c` | Type-check and run memory checks without generating code |
| `carrot new` | `n` | Create a new package directory |
| `carrot init` | `i` | Create a package in an existing directory |
| `carrot add` | `a` | Add a path or git dependency to `carrot.toml` |
| `carrot remove` | `rm` | Remove a dependency from `carrot.toml` and update `carrot.lock` |
| `carrot fmt` | `f` | Format source files |
| `carrot lint` | `l` | Report common mistakes and style issues, and fix them |
| `carrot fix` | `fx` | Apply machine-applicable compiler and lint fixes |
| `carrot doc` | `d` | Generate documentation for a package |
| `carrot std` | — | Serve the standard library's documentation on localhost |
| `carrot bench` | `bn` | Build and measure `bench` blocks |
| `carrot watch` | `w` | Rerun `check`, `build`, `test`, or `run` on source changes |
| `carrot repl` | `rp` | Start an interactive session |
| `carrot debug` | `dbg` | Build with debug info and launch a debugger |
| `carrot profile` | — | Sample CPU time and write a flame graph or profile |
| `carrot fuzz` | `fz` | Build and run a `fuzz` target with libFuzzer and ASan |
| `carrot clean` | `cl` | Remove build outputs (and caches with `--cache`) |
| `carrot ssr` | `s` | Structural search and replace across a package |
| `carrot refactor` | `rf` | Extract, inline, change a signature, or move an item |
| `carrot expand` | `xp` | Print source after constants, derives, defaults, and operators |
| `carrot asm` | `as` | Print assembly or LLVM IR of one function with its source |
| `carrot bloat` | `bl` | Report binary size by function, module, package, and generic |
| `carrot explain` | `ex` | Print the reference entry for an error code or lint |
| `carrot package` | `pk` | Write a reproducible package archive to `target/package` |
| `carrot vendor` | `v` | Copy git dependencies into `vendor/` for offline builds |
| `carrot install` | `in` | Build and install binary targets into `<root>/bin` |
| `carrot update` | `up` | Update dependencies in `carrot.lock` within requirements |
| `carrot tree` | `tr` | Print the dependency tree of a package |
| `carrot metadata` | `md` | Emit machine-readable JSON metadata for tooling |
| `carrot login` | `lg` | Save a registry authentication token |
| `carrot logout` | `lo` | Remove saved registry credentials |
| `carrot publish` | `pb` | Validate, package, and publish to a registry |
| `carrot yank` | `yk` | Mark a published version as yanked (or `--undo`) |
| `carrot search` | `sr` | Search the package registry |
| `carrot owner` | — | Manage owners of a local registry package |
| `carrot info` | — | Show registry package information |
| `carrot uninstall` | — | Remove installed package binaries |
| `carrot bindgen` | `bg` | Generate bindings from a C header or Rust crate, or export a C header |
| `carrot interop` | — | Generate a typed dispatcher and client bindings for annotated functions |
| `carrot lsp` | — | Run the language server on stdin/stdout |
| `carrot dap` | — | Run the debug adapter on stdin/stdout |
| `carrot commands` | — | List every command alphabetically |
| `carrot completions` | — | Print shell completion scripts (`bash`, `zsh`, `fish`, `powershell`) |
| `carrot man` | — | Print manual pages in roff format |
| `carrot help` | `h` | Print help for a command |

## Where to read more

The complete behavior of each command is in the repository's specification:
[build tool](https://github.com/RicardoMilos7/carrot/blob/main/spec/build-tool.md),
[check](https://github.com/RicardoMilos7/carrot/blob/main/spec/check.md),
[test runner](https://github.com/RicardoMilos7/carrot/blob/main/spec/test-runner.md),
[formatter](https://github.com/RicardoMilos7/carrot/blob/main/spec/fmt.md),
[lint](https://github.com/RicardoMilos7/carrot/blob/main/spec/lint.md), and
[packages](https://github.com/RicardoMilos7/carrot/blob/main/spec/packages.md). The
[language reference](/reference/language-spec/) lists every specification file.
