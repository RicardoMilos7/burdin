---
title: Command line
description: Every burdin command, what it does, and where to read more. Output from burdin --help for the installed version.
---

The `burdin` program builds, runs, tests, checks, formats, and documents Burdin code. Every command takes a single `.bd`
file or a package directory (one with a `burdin.toml`), unless it says otherwise.

```console
$ burdin --help
$ burdin help build
```

`burdin help <command>` prints the full options of one command, and `burdin commands` lists every command in alphabetical
order.

## Building and running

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
$ burdin run hello.bd
$ burdin run --profile-alloc hello.bd
$ burdin run --profile-alloc-flamegraph alloc.folded hello.bd
$ burdin build -o hello hello.bd
$ burdin check .
```

### Profiling allocations

`burdin run --profile-alloc` installs the tracking allocation profiler as the default allocator (implying `-g` for
symbolized Burdin call stacks) and prints a report to standard error at exit: total allocations and bytes, peak live
memory and when it occurred, top call sites by bytes, short-lived allocations in loops, and leaks. Pass
`--profile-alloc-flamegraph <path>` to also write folded stacks (`frame1;frame2;... <bytes>`) for flame-graph viewers
such as `flamegraph.pl`, `inferno`, or `speedscope`.

### Building for another platform

`burdin build --target <triple>` builds for a platform other than the one you are on, and `burdin check --target
<triple>` checks the program as it is there. The targets are `x86_64` or `aarch64` with `unknown-linux-gnu`,
`apple-darwin`, or `pc-windows-msvc`. `target.os` and `target.arch` report the target, so a compile-time `if` on them
keeps the target's code.

```console
$ burdin build --target aarch64-unknown-linux-gnu --emit obj,asm -o hello hello.bd
$ BURDIN_CC=clang BURDIN_SYSROOT=/opt/aarch64-sysroot \
    burdin build --target aarch64-unknown-linux-gnu -o hello hello.bd
```

The link needs a clang driver and the target's system root, which you provide: `BURDIN_CC_<TRIPLE>` or `BURDIN_CC`
names the driver (`<TRIPLE>` is the triple in capitals with `_` for `-`, such as `BURDIN_CC_AARCH64_UNKNOWN_LINUX_GNU`),
and `BURDIN_SYSROOT_<TRIPLE>` or `BURDIN_SYSROOT` names the root. The linker is lld unless `BURDIN_LD` names another. A
Windows target links with `clang-cl` and the Windows SDK. Without a cross toolchain, `--emit obj` still writes the
object file. A program built for another platform cannot be run, tested, or benchmarked by Burdin, so `--target` is
only for `build` and `check`; it does not combine with `--sanitize`, profile-guided optimization, or a `[rust.crates]`
package. See `spec/cross-compilation.md` for the exact rules.

### Selecting features

`build`, `run`, `check`, `test`, `bench`, and `fuzz` accept `--features <list>` (comma- or space-separated, repeatable),
`--no-default-features`, and `--all-features` to select `[features]` of the entry package (`watch` passes them through).
Single-file `.bd` targets have no manifest and reject feature flags. See [packages and modules](/guide/packages-and-modules/#features).

## Testing and measuring

| Command | What it does |
| --- | --- |
| `test` | Build and run the `test` blocks of a file or package. |
| `bench` | Build and measure the `bench` blocks, with statistics and baselines. |
| `fuzz` | Build a `fuzz` target with libFuzzer and AddressSanitizer, and fuzz it. |

```console
$ burdin test .
$ burdin test --list .
```

## Code quality and changes

| Command | What it does |
| --- | --- |
| `fmt` | Format source files in the one style Burdin uses. There are no options to choose from. |
| `lint` | Report common mistakes and style issues, and with `--fix`, apply the safe fixes. |
| `fix` | Apply the machine-applicable fixes of the compiler and the linter across a package. With `--migrate`, also move the package to the next edition. |
| `ssr` | Structural search and replace: match a pattern written as Burdin code across a package. |
| `refactor` | Extract a function, inline one, change a signature, or move an item. |

## Packages and dependencies

| Command | What it does |
| --- | --- |
| `new` | Create a new package in a new directory. |
| `init` | Create a package in an existing directory. |
| `add` | Add a path or git dependency to `burdin.toml`, for example `burdin add geo --path ../geo`. Official packages are not added: `use json` loads one. |
| `vendor` | Copy the git dependencies into `vendor/` for offline builds. |
| `update` | Update one or all dependencies in `burdin.lock` within their requirements. |
| `tree` | Print the dependency tree of a package (`--depth`, `--duplicates`, `--invert`, `--edges`). |
| `metadata` | Emit machine-readable JSON metadata (`--format-version 1`, `--no-deps`) for editors and tooling. |
| `login` | Save a registry authentication token in `<BURDIN_HOME>/credentials.toml`. |
| `publish` | Validate metadata, package, and publish a package to a registry (`--dry-run`, `--registry`, `--token`). |
| `yank` | Mark a published package version as yanked (or unyanked with `--undo`). |
| `search` | Search the package registry (`--limit`, `--registry`). |
| `install` | Build and install a package's binary targets into `<root>/bin` and add `<root>/bin` to `PATH`. |
| `package` | Write the package's reproducible archive to `target/package`. |
| `bindgen` | Generate a Burdin module from a C header (`--include-header`, `-I`, `-D`, `--wrappers`) or a Rust crate, or a C header from a package (`--export`). |

## Documentation and inspection

| Command | What it does |
| --- | --- |
| `doc` | Generate the documentation of a package as a site (including `README.md` and top-of-file module comments), with search, JSON, and a coverage report. `burdin doc . --serve` also serves the site on `127.0.0.1` (`--port <n>` picks the port, otherwise a free one; `--open` opens a browser). |
| `std` | Serve the standard library's documentation on `127.0.0.1` for offline lookup: `burdin std --open`. |
| `explain` | Print the reference entry for an error code or lint, such as `burdin explain E0100` or `burdin explain unused_variables`. |
| `expand` | Print the source after compile-time evaluation, derives, default arguments, and operators. |
| `asm` | Print the assembly or LLVM IR of one function, next to its source. |
| `bloat` | Report the size of each function, module, package, and generic in the executable. |

## Editors

| Command | What it does |
| --- | --- |
| `lsp` | Run the language server on standard input and output. The [editor setup](/getting-started/editors/) uses it. |
| `dap` | Run the debug adapter on standard input and output. |

## Shell completions and manual pages

`burdin completions <shell>` prints the completion script for `bash`, `zsh`, `fish`, or `powershell`. It completes
commands, their short aliases, every option, and the values of options with a fixed set of choices.

```console
$ burdin completions bash > ~/.local/share/bash-completion/completions/burdin
$ burdin completions zsh > "${fpath[1]}/_burdin"
$ burdin completions fish > ~/.config/fish/completions/burdin.fish
$ burdin completions powershell | Out-String | Invoke-Expression
```

`burdin man` prints the manual page of `burdin` in roff, and `burdin man build` the page of one command. `burdin man
--out <dir>` writes `burdin.1` and a `burdin-<command>.1` for every command, ready to copy into a `man1` directory.

```console
$ burdin man --out ~/.local/share/man/man1
$ man burdin-build
```

## Examples, integration tests, and benches

A package can place auxiliary targets under `examples/`, `tests/`, and `benches/` (`<name>.bd` or `<name>/main.bd`).
When the package has `src/lib.bd`, each target imports the package's public library API with `use <package>.<item>`:

- `burdin build --example <name>` (or `--examples` for all) builds example executables into `target/burdin/<profile>/examples/`.
- `burdin run --example <name> [-- <args>...]` builds and runs the named example.
- `burdin test` discovers and runs integration tests under `tests/` alongside unit and doc tests; `burdin test --test <name>` runs one integration test target.
- `burdin bench` discovers and measures benchmark targets under `benches/`; `burdin bench --bench <name>` runs one benchmark target.

## Configuration and environment variables

Settings are read with the following precedence (highest to lowest):

1. CLI flags (`-j`, `--offline`, `--registry`, `--color` / `--no-color`, `--token`)
2. Environment variables (`BURDIN_TARGET_DIR`, `BURDIN_JOBS`, `BURDIN_OFFLINE`, `BURDIN_REGISTRY`, `BURDIN_COLOR` / `NO_COLOR`, `BURDIN_REGISTRY_TOKEN`)
3. `BURDIN_CONFIG` (explicit path to a `config.toml` file)
4. Project `.burdin/config.toml` (package or workspace root)
5. User `<BURDIN_HOME>/config.toml`
6. Built-in defaults

Supported tables in `config.toml`: `[build]` (`target-dir`, `jobs`), `[net]` (`offline`), `[term]` (`color`), `[registry]` (`default`, `token`), and `[source.*]`.

## Where to read more

The complete behavior of each command is in the repository's specification:
[build tool](https://github.com/RicardoMilos7/burdin/blob/main/spec/build-tool.md),
[check](https://github.com/RicardoMilos7/burdin/blob/main/spec/check.md),
[test runner](https://github.com/RicardoMilos7/burdin/blob/main/spec/test-runner.md),
[formatter](https://github.com/RicardoMilos7/burdin/blob/main/spec/fmt.md),
[lint](https://github.com/RicardoMilos7/burdin/blob/main/spec/lint.md), and
[packages](https://github.com/RicardoMilos7/burdin/blob/main/spec/packages.md). The
[language reference](/reference/language-spec/) lists every specification file.
