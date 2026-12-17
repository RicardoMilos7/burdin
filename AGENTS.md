# Carrot agent guide

Carrot is a personal, AI-assisted experiment in building a native-compiled language with Rust-level memory safety, no
garbage collector, and value semantics. The compiler is written in Rust and stays in Rust. This file is the shared
working agreement for any AI agent contributing to the repository; `CLAUDE.md` is the Claude-specific entry point.

Behavior is defined by `tests/`, `spec/grammar.md`, and `spec/memory-rules.md`, in that order. If this file and a spec
disagree about behavior, the spec wins and the disagreement should be raised instead of guessed.

## Read order

1. `tests/README.md` — the test format, the error-code registry, and the 16 settled decisions.
2. `spec/grammar.md`, `spec/memory-rules.md` — syntax and the exact memory semantics.
3. `spec/stdlib.md`, `spec/derives.md`, `spec/format.md`, `spec/errors.md`, `spec/arguments.md`,
   `spec/extensions.md`, `spec/operators.md`, `spec/allocators.md`, `spec/tasks.md`, `spec/channels.md`, `spec/shared.md`, `spec/parallel.md`, `spec/build-scripts.md`, `spec/bindgen.md`, `spec/rust-interop.md`, `spec/diagnostics.md`, `spec/query.md`, `spec/lsp.md`, `spec/packages.md`, `spec/serialization.md`, `spec/toml.md`, `spec/crypto.md`, `spec/x509.md`, `spec/args.md`, `spec/tls.md`, `spec/databases.md`, `spec/toolchain.md`, `spec/watch.md`, `spec/build-tool.md`, `spec/profiles.md`, `spec/url.md`, `spec/dns.md`, `spec/mime.md`, `spec/checksum.md`, `spec/semver.md`, `spec/jwt.md`, `spec/oauth.md`, `spec/graphics.md`, `spec/http2.md`, `spec/quic.md`, `spec/grpc.md`, `spec/window.md`, `spec/metrics.md` — the standard-library
   surface, the exact derived members, formatting, error handling, default and named arguments, extension methods,
   operator overloading with `Index`/`IndexMut`, allocators and `Shared<T>`, tasks and threads, channels and `select`, shared state (`Send`, `Sync`, atomics, locks), `build.ct`, `carrot bindgen`, the JSON and SARIF diagnostic formats, the query-based compiler library, the language server, dependencies with `carrot.lock` and `carrot add`, and the toolchain manager.
4. `spec/stage1-subset.md` — the milestone list and its decisions. `spec/iterators.md`, `spec/existentials.md`,
   `spec/test-runner.md`, and `spec/bench.md` describe the iteration protocol, `any`/`impl`, `carrot test`, and
   `carrot bench`.
5. `spec/stage0-subset.md` (complete).
6. The GitHub roadmap and milestones for what is planned.

The files in this repository are the only maintained copies. Documents hosted on claude.ai are historical: they are
not updated and may disagree with the repository.

## Commands

The conformance runner and the ported checks are the Carrot test driver in `tests/driver/`. Build it once
after building the compiler: `target/ci/carrot build tests/driver -o target/carrot_test_driver` (the
`target/debug/carrot` spelling works too). CI builds it in every job right after the compiler build.

```
target/carrot_test_driver               run the conformance tests (parallel by default; build it first, see below)
target/carrot_test_driver m05 -v        one milestone, with diffs
target/carrot_test_driver --release     release profile (skips debug-only tests)
target/carrot_test_driver check_tests             validate directives and error codes (Python 3; no compiler needed)
target/carrot_test_driver check_e9000             check the E9000 audit against the compiler (no compiler needed)
target/carrot_test_driver check_unit_tests        check the front-end unit tests and their CI coverage (no compiler needed)
target/carrot_test_driver check_ci                validate the CI workflow, its caches, and the pinned Rust toolchain (no compiler needed)
target/carrot_test_driver check_deps              audit the dependency pins and licenses (no compiler needed)
target/carrot_test_driver check_platform          check the host triple and 64-bit isize/usize (needs a built driver)
target/carrot_test_driver check_platform_support  check the platform support page against CI and binary-safe output (needs a built driver)
target/carrot_test_driver check_cross             check `--target`: the six targets' objects, the target facts, the per-platform runtime layouts, and the cross link (needs a built driver)
target/carrot_test_driver check_docs              check documentation links and the driver contract (needs a built driver)
target/carrot_test_driver check_skill             check every code block in the agent skill (skills/carrot) against the compiler
bun run check:examples                   in website/: compile and run the website's examples and Carrot code blocks (needs Bun and a built carrot)
bun run check:links                      in website/: check every internal link of the built site
target/carrot_test_driver check_website           check the built site has every documentation route and its landmarks
target/carrot_test_driver check_debug_info        check -g's DWARF, line table, and a gdb breakpoint (needs a built driver)
target/carrot_test_driver check_debug_printers    check the panic hook, the symbolized frames, the gdb/lldb printers, the Natvis file, and `carrot debug`
target/carrot_test_driver check_dap               check `carrot dap`, the debug adapter, against a stub backend
target/carrot_test_driver check_codegen_opt       check drop-flag elimination, bounds-check elision, shared glue, and 64 KiB arrays
target/carrot_test_driver check_build_flags       check --version, --strip's size budget, --lto, and PGO
target/carrot_test_driver check_parallel          check parallel parsing and deterministic diagnostics
target/carrot_test_driver check_diagnostics       check color, width, formats, error limits, and ordering (needs a built driver)
target/carrot_test_driver check_error_docs        check the error-code reference and `carrot explain` (needs a built driver)
target/carrot_test_driver check_test_runner       check `carrot test` attributes, parallelism, output, isolation, and discovery
target/carrot_test_driver check_mutate            check `carrot test --mutate`: survivors, killed mutants, `#[no_mutate]`, JSON, and `--mutate-baseline`
target/carrot_test_driver check_testing_features  check testing enhancements (#1217-#1236): tags, focus, scheduling, skips, cases_from, files, doc outputs, fmt
target/carrot_test_driver check_source_tests      run the `test` items in std/src and packages/*/src (--release too), in copies
target/carrot_test_driver check_lint              check `carrot lint`: the documented lints, the fixtures in tests/lint, `--fix`, levels, the manifest, and
                                         that std and every official package lint clean
target/carrot_test_driver check_doc               check `carrot doc`: the site and its golden pages, links and their diagnostics, JSON, coverage, and output
target/carrot_test_driver check_fmt               check `carrot fmt`: golden outputs, idempotence, --check, --stdin, --range, grouping
target/carrot_test_driver check_build_scripts     check build-script caching, declared inputs, `--emit-deps`, and `bindgen`
target/carrot_test_driver check_bindgen           check `carrot bindgen`: golden modules, compiled and run, wrappers, `--export`, and E0263
target/carrot_test_driver check_rust_interop      check Rust interop: the fixture crate's golden shim and module, layout checks, `[rust.crates]` builds, and E0264 (needs cargo)
target/carrot_test_driver check_new               check `carrot new`: the generated package, refusals, invalid names, and the command line
target/carrot_test_driver check_packages          check `carrot add` and `carrot.lock`: path and git dependencies, golden files, `--locked`, checksums
target/carrot_test_driver check_lockfiles         check every committed carrot.lock under packages/, tests/, and benches/ is current
target/carrot_test_driver check_features          check dependency tables, features, and targets: selection, unification, dev-dependencies, `cfg` tables, the generated `features` module, and the potential-graph lockfile
target/carrot_test_driver check_json              check the `json` official package: the tests/json fixtures, the implicit `use json` load, and its official pin
target/carrot_test_driver check_toml              check the `toml` official package: the tests/toml fixtures, the implicit `use toml` load, and its official pin
target/carrot_test_driver check_crypto            check the `crypto` official package: known-answer vectors, error messages, the implicit `use crypto` load, and its official pin
target/carrot_test_driver check_math              check the `math` official package: known-answer fixtures (tests/math), the runner, the implicit `use math` load, and its official pin
target/carrot_test_driver check_simd              check portable SIMD: integer oracle, IEEE edges, debug/release/interpreter, six targets, official pin, ten examples
target/carrot_test_driver check_bignum            check the `bignum` official package: known-answer fixtures (tests/bignum), the runner, the implicit `use bignum` load, and its official pin
target/carrot_test_driver check_encoding          check std's encodings: the tests/encoding fixtures (RFC 4648, base58, percent sets, errors) and random vectors against Python
target/carrot_test_driver check_compress          check the `compress` official package: reference vectors and checksums (tests/compress), round trips read by reference decoders, the implicit `use compress` load, and its official pin
target/carrot_test_driver check_archive           check the `archive` official package: archives from Info-ZIP, 7-Zip, GNU tar, Python, and RAR (tests/archive), the writers read by Python, the implicit `use archive` load, and its official pin
target/carrot_test_driver check_tempfile          check the `tempfile` official package: the persisted fixture, owner-only modes, removal on drop, and its official pin
target/carrot_test_driver check_mmap              check the `mmap` official package: the mapped fixture's hash, writable maps, truncation, and the view-lifetime errors
target/carrot_test_driver check_filelock          check the `filelock` official package: a holder, `try_lock`, and a waiting `lock` in three processes
target/carrot_test_driver check_html              check the `html` official package: the golden trees (tests/html/tree), the sanitizer fixtures, and its official pin
target/carrot_test_driver check_markdown          check the `markdown` official package: the CommonMark and GFM examples (tests/markdown), spans, goldens, the safe modes, and its official pin
target/carrot_test_driver check_template          check the `template` official package: the cases in tests/template, the escaping corpus, and its official pin
target/carrot_test_driver check_url               check the `url` official package: the WPT urltestdata.json cases (tests/url), the implicit `use url` load, and its official pin
target/carrot_test_driver check_mime              check the `mime` official package: media types, extension lookup, sniffing, HTTP multipart (tests/mime), the implicit `use mime` load, and its official pin
target/carrot_test_driver check_checksum          check the `checksum` official package: CRC-32/32C/64, Adler-32, xxHash, FNV-1a, SipHash, wyhash (tests/checksum), the implicit `use checksum` load, and its official pin
target/carrot_test_driver check_semver            check the `semver` official package: versions, precedence, requirements and `||` (tests/semver), the implicit `use semver` load, and its official pin
target/carrot_test_driver check_jwt               check the `jwt` official package: JWS, JWE, JWK/JWKS, JWT claims, RFC 7515/7516/7520/7638 vectors (tests/jwt), the implicit `use jwt` load, and its official pin
target/carrot_test_driver check_oauth             check the `oauth` official package: OAuth 2.0 flows, PKCE, OIDC discovery/ID-token/UserInfo, loopback listener, mock auth server, and its official pin
target/carrot_test_driver check_graphics          check the `graphics` official package: paths, fills, strokes, gradients, rasterizer, SVG parsing/rendering, image comparison, and fixtures (#619)
target/carrot_test_driver check_window            check the `window` official package: window lifecycle, DPI, input events, clipboard, raw GPU handles, keycode vectors (tests/window), and its official pin
target/carrot_test_driver check_x509              check the `x509` official package: OpenSSL-made fixtures (tests/x509), generated objects read back by OpenSSL, the implicit `use x509` load, and its official pin
target/carrot_test_driver check_args              check the `args` official package: parse, derive, help, completion, and man-page fixtures (tests/args), exit statuses, shell syntax checks, the implicit `use args` load, and its official pin
target/carrot_test_driver check_link              check the `[link]` manifest table: a dependency's libraries reach the link by name, target tables, and the manifest errors
target/carrot_test_driver check_tls               check the `tls` official package: test certificates, conformance program, declared OpenSSL symbols, README examples, the implicit `use tls` load, and its pin
target/carrot_test_driver check_databases         check the database packages: their tests and scripted servers, the official pin, and the live tests in tests/db_live against real servers
target/carrot_test_driver check_toolchain         check the toolchain manager and the `carrot` proxy against fixture releases (needs rustc and curl)
target/carrot_test_driver check_check             check `carrot check`: fixtures and goldens, equivalence with a build over the conformance suite, no codegen
target/carrot_test_driver check_inspect           check `carrot expand` (goldens, and every m17/m19/m20/m21 expansion re-checked and run), `--emit`, `carrot asm`, `carrot bloat`, `check --print-instances`
target/carrot_test_driver check_bench             check `carrot bench`: measurement, statistics, formats, selection, baselines, and `--profile-time`
target/carrot_test_driver check_lsp               check `carrot lsp`: the driver's server, a test run through a lens, and the editor files
target/carrot_test_driver check_repl              check `carrot repl`: the golden sessions, :ir, and :compile
target/carrot_test_driver check_scripts           check single-file scripts: the shebang, the inline manifest, and the cache
target/carrot_test_driver check_tui                check terminal widgets, ANSI diffs, events, examples, and raw-mode restoration
target/carrot_test_driver check_watch             check `carrot watch`: reruns on edits, ignored files, `run` restarts, changed-modules-first `test`
target/carrot_test_driver check_cli               check the command surface: every command's help, the golden command list, unknown commands
target/carrot_test_driver check_verbosity          check `-q`/`--quiet` and `-v`/`--verbose` on build, run, and check: the golden quiet errors, the phases and codegen units
target/carrot_test_driver check_ctlib             check that builds with the checked and compiled libraries say and do what builds from source do (spec/ctlib.md, CL18)
target/carrot_test_driver check_profiles          check named build profiles: inheritance, settings, overflow, debug info, per-package overrides
target/carrot_test_driver check_release           check the release workflow, archives, checksums, installers, and version policy
target/carrot_test_driver build_release   build, smoke-test, and package one release target (--verify-reproducible)
cargo fmt --all --check            formatting
cargo clippy --all-targets -- -D warnings
cargo test                         unit tests
cargo test -p carrot_lsp           the language server's JSON-RPC integration tests (no LLVM)
cargo test -p carrot_dap           the debug adapter's scripted-peer tests (no LLVM, no debugger)
cargo bench -p carrot_bench        compiler benchmarks (lex, parse, sema, codegen)
cargo bench -p carrot_bench -- --smoke   benchmark budgets CI runs
cargo bench -p carrot_bench -- --save FILE       record a benchmark baseline
cargo bench -p carrot_bench -- --baseline FILE   compare with a baseline (exit 1 on a regression)
target/carrot_test_driver bench_regression        benchmark regression check CI runs (advisory, issue #446)
target/carrot_test_driver fuzz                    long lexer/parser fuzzing session (the scheduled CI job; issue #447)
target/carrot_test_driver fuzz --seconds 60       a short local session; found inputs go to fuzz-out/crashes/
```

Development happens in WSL Ubuntu first. Every check and test tool under `tests/` is Python 3, so it behaves the
same on every host (invoke it with `python3` on Unix and `python` on Windows); the remaining shell scripts
(`install.sh` and the CI helpers) run from Git Bash on Windows.

## Working rules

- **Tests are the spec.** Never change a test to make it pass. If a test is wrong, explain why and ask; changing the
  spec means updating the spec file and the tests first, then the code.
- **Every change ships with tests.** A behavior change is done when a test demonstrates it and CI runs it, not when it
  compiles. Register a new diagnostic in `tests/README.md` before using it.
- **Work one milestone at a time**, in order. A milestone is done when its folder and every earlier folder pass in
  debug and release.
- **Stay inside the current stage.** Stage 0 is complete; stage 1 is the current plan. Do not implement stage 2 or
  stage 3 features early. Reserved words stay reserved until their milestone.
- **Diagnostics are part of the product.** Every error has a registry code, a span, and reports at the line the tests
  mark. Report every error in a file, not just the first. Write diagnostics for readability (`cargo`/`gleam` snippet
  style, `#1046` / `#1067`):
  - Label the primary span (`label(span, "...")`) with the short phrase that sits under the `^` underline, and label
    every related location (declarations, moves, active loans, expected-type origins, conflicting items) with a
    secondary `label` or spanned `note` so the renderer prints its snippet — never write `file:line:col:` in prose.
  - Keep the core explanation inline (with the spec rule ID when relevant); never send the reader to another command for
    the one fact that explains the error.
  - Attach a `Suggestion` (`suggest_safe` when mechanical for `carrot fix`, `suggest_with` otherwise) whenever a concrete
    edit exists, so the CLI diff and editor quick fixes share it; use `help(...)` for non-edit advice.
- **Keep the checker local.** Memory checks look at one function body at a time, from signatures only. No whole-program
  analysis and no lifetime annotations.
- **Prefer simple and correct over clever.** The compiler will be read and extended for a long time.
- **Carrot can call C directly.** An `extern "C" { ... }` block declares a C function (libc, a system call wrapper, or
  an OS API such as `copy_file_range`, `fcopyfile`, or a Win32 function), and `std` calls it inside `unsafe`. Behind a
  compile-time `if target.os == Os.Linux` (`spec/const-eval.md`, CE4) only the target's branch is generated, so a
  symbol that exists on one system is never referenced on the others (`std/src/path.ct`'s `access`/`_access`,
  `std/src/fs.ct`'s copy calls). Reach for this before adding a compiler primitive (`__name`, which needs `carrot_tir`,
  `carrot_sema`, `carrot_interp`, and `carrot_codegen` changes): a new primitive is for what C cannot express from
  Carrot, such as filling a `String` in place or reading a platform struct whose layout differs per target.
- **The crate layout is not fixed.** The map below is the current shape, not a constraint. When a milestone needs a new
  responsibility with its own boundary (an LSP server, a package resolver, a formatter), add a new crate under
  `crates/` for it and extend the workspace rather than piling code into an existing crate. Keep the one-way dependency
  direction: syntax to sema to check to codegen, `carrot_tir` as the shared vocabulary, `carrot_diag` under everything,
  and nothing before codegen touching LLVM. Update this file's map when a crate is added, removed, or renamed.
- **Use the `carrot` skill when writing Carrot.** Load `skills/carrot` before writing or editing Carrot (`.ct`) code.
- **Format Carrot files before committing.** Run `carrot fmt` on any `.ct` files you create or edit (and verify with
  `carrot fmt --check`) before committing so CI formatting checks stay green.
- **Lint Carrot files before committing.** Run `carrot lint` on any modified packages (`std` or `packages/*`) and fix
  all lint warnings before committing so `carrot_test_driver check_lint` stays green.
- **Update the docs with the code.** The relevant `spec/*.md` changes in the same
  milestone as the behavior, and so does the website (next rule).
- **Document every public item in `std` and official packages with runnable examples.** Every public item (functions,
  types, enums, methods, interfaces) added or modified in `std/` or `packages/*/` must have a `///` doc comment and
  at least one runnable ``` doc example so `target/carrot_test_driver check_std_docs` and `carrot doc` stay green.
- **Every change needs website documentation.** The website in `website/` (Astro, published to GitHub
  Pages) is the user-facing documentation: the guides, the reference, and the examples in `website/src/content/docs/`.
  Every user-visible change (new syntax, semantics, standard-library APIs, CLI commands/flags, diagnostics, package
  behavior, or editor features) **must** include documentation in `website/src/content/docs/` in the same PR—creating
  a new guide page or section when introducing a feature and updating any affected reference pages (`reference/cli.md`,
  `reference/standard-library.md`, `reference/status.md`, `reference/language-spec.md`). A feature that is not finished
  yet is recorded in `reference/status.md` as a limitation. Every Carrot example uses a `carrot` code block checked by
  `bun run check:examples` (only use `carrot fragment` for an illustration that cannot stand alone), and internal changes
  with no user-visible effect need no page. Run `bun run check:examples` and `bun run check:links` in `website/` before
  finishing.

## Definition of done

### A change

- The behavior is implemented (or the decision is written down).
- A test proves it: conformance, unit, CLI, integration, or a benchmark, depending on the area.
- New diagnostic codes are registered in `tests/README.md` first.
- Every user-visible change includes website documentation in `website/src/content/docs/` (see "Every change needs
  website documentation"), and `bun run check:examples` passes.
- Modified `.ct` files are formatted with `carrot fmt` (`carrot fmt --check` passes).
- Modified packages pass `carrot lint` with no warnings.
- Public items in `std/` and `packages/*/` have `///` doc comments with runnable examples (`check_std_docs` passes for
  `std`).
- The suite passes in debug and release.
- The closing comment names the test paths and the exact command(s) that pass, plus any manual verification.

### A milestone

- [ ] Every test in its folder and every earlier folder passes in debug and release.
- [ ] `.github/workflows/ci.yml` lists the finished milestone's folder.
- [ ] The relevant `spec/*.md` is updated (rule IDs and test lists included).
- [ ] The website pages in `website/src/content/docs/` describe the milestone's user-visible behavior, and
      `bun run check:examples` in `website/` passes.
- [ ] `cargo fmt --all --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` pass.
- [ ] Every issue in the milestone is closed with its verification result, and the GitHub milestone is closed.

## Verification by area

| Area | Required evidence |
| --- | --- |
| Language / runtime behavior | Conformance tests in `tests/<milestone>/`: `//@ run` with exact `//>` output, `//@ compile-fail` with `//~ E....`, `//@ run-abort`, `//@ exit-code`, `//@ carrot-test` |
| Compiler internals | Rust unit tests in the owning crate plus an end-to-end conformance test |
| Diagnostics | Compile-fail test with the registry code; golden message test where wording matters |
| Driver / CLI / build tool | Black-box tests with fixture packages, success and failure paths, golden output where stable |
| LSP / editors | JSON-RPC integration tests over stdio, grammar fixtures, manual checklist for packaging |
| Performance | Benchmark with before/after numbers plus a correctness test that behavior (including panics) is unchanged |
| Documentation | Snippets that compile/run, commands run from a clean checkout, link checks |
| Release / infrastructure | CI check or script; a rehearsal checklist for installers and external services |
| Decisions | The rule written in `spec/` plus the tests that witness it, before implementation |

## Issue workflow

- Every GitHub issue ends with a `## Verification` section. If it is missing, add it before starting.
- **Every issue an agent creates gets labels when it is created.** Pick them from the repository's existing labels
  (`gh label list`): a type (`bug`, `enhancement`, `documentation`, `question`, `decision`), the area it touches
  (`compiler`, `memory-model`, `stdlib`, `tooling`, `testing`, `runtime`, `infrastructure`), and the stage when it
  belongs to one (`stage-1`, `stage-2`, `stage-3`, `stage-0-gap`, `when-wanted`). Do not invent new labels.
- **Every pull request states which issue it closes**, in the body, with a closing keyword and the issue number
  (`Closes #12`), one line per issue when it closes several. A PR that closes no issue says why in its body instead of
  leaving it unstated.
- Decision issues are closed only when the rule and its tests land; implementation follows in the feature issue.
- Close an issue only with a comment naming the test paths and the command(s) that pass.
- Process rules (this file, the close-out checklist, CI policy, changelog policy) are not issues. They live here and in
  `CLAUDE.md`; an issue that only states a rule should be folded into this file and closed.
- The milestones and the roadmap are the plan of record; `spec/stage1-subset.md` is the written rationale.

## Repository map

```
README.md                 the entry point: building, hello world, and the driver contract
CLAUDE.md                 Claude-specific entry point and working rules
AGENTS.md                 this shared working agreement
spec/                     grammar, memory rules, standard-library surface, derives, constant evaluation, the linter, the
                          documentation generator, the query library, the language server, stage 0 scope, stage 1 plan
website/                  the user-facing site (Astro): guides, reference, and examples in
                          `src/content/docs/`; checked by `bun run check:examples` and `bun run check:links`
docs/                     the user-facing error-code reference (checked against tests/README.md), the diagnostics-for-tools
                          reference and JSON schema (docs/diagnostics.md, docs/diagnostic.schema.json), the lint
                          reference (docs/lints.md, checked by carrot_test_driver check_lint), the platform support matrix
                          and known limitations, and the version/release policy (docs/releasing.md)
install.sh, install.ps1   the one-line installers for Unix and Windows, with SHA-256 verification
.github/workflows/        ci.yml (pull requests and main; each OS split into small parallel parts: Rust checks, command checks, and conformance groups) and release.yml (tag, nightly schedule, or manual dry run)
tests/                    conformance suite, README with the format and error codes, and the release scripts
crates/                   carrot_diag, carrot_syntax, carrot_tir, carrot_sema,
                          carrot_check, carrot_interp, carrot_codegen, carrot_driver, carrot_fmt (the formatter),
                          carrot_lint (the linter), carrot_doc (the documentation generator),
                          carrot_query (the query-based compiler library),
                          carrot_pkg (the package resolver: git dependencies, `carrot.lock`, `carrot add`),
                          carrot_toolchain (`carrot toolchain` and the `carrot` proxy), carrot_sha256 (SHA-256),
                          carrot_ctlib (the `.ctlib` compiled-library format, spec/ctlib.md),
                          carrot_lsp (the language server behind `carrot lsp`),
                          carrot_refactor (the refactoring engine: `carrot ssr` and `carrot refactor`, spec/refactor.md),
                          carrot_json (the JSON value and framing both protocol servers share),
                          carrot_dap (the debug adapter behind `carrot dap`),
                          carrot_repl (the REPL behind `carrot repl`),
                          carrot_inspect (`carrot expand`, `asm`, `bloat`, and the instance report),
                          carrot_bench (generated inputs and `cargo bench` targets),
                          carrot_fuzz (lexer/parser fuzzing and the committed corpus)
std/                      the standard library, written in Carrot
benches/std/              `carrot bench` measurements of the standard library, one module per `std` module (issue #1038):
                          `carrot bench benches/std --save-baseline <name>`, then `--baseline <name>` after a change
editors/                  the VS Code extension and the Neovim and Helix setup for `carrot lsp`
debuggers/                the pretty-printers: gdb (`gdb/`, embedded in a `-g` binary, `spec/debug.md` DBG6), lldb
                          (`lldb/`, written beside the session, DBG7), and the Windows Natvis file (`windows/`, DBG8)
```
