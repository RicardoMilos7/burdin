# Carrot

Carrot is a personal, AI-assisted experiment in building a native-compiled language with Rust-level memory safety, no
garbage collector, and value semantics. It is not for production. The compiler is written in Rust and stays in Rust:
stage 0 is the core subset, and stage 1 adds the rest of the core language to the same Rust compiler. Carrot is not
bootstrapped into itself. A self-hosted compiler may be reconsidered once the language is more mature and at least its
core features are complete, but it is not planned.

Read `AGENTS.md` for the shared
working agreement: the definition of done, the verification policy, the milestone close-out checklist, and the issue
workflow. Process rules live in `AGENTS.md`; behavior lives in `tests/` and `spec/`.

## Sources of truth, in this order

The portable SIMD package is specified in [`spec/simd.md`](spec/simd.md) (SIMD1–SIMD5).

The files in this repository are the only maintained copies. Documents hosted on claude.ai are historical: they are
not updated and may disagree with the repository.

1. `tests/` is the conformance suite and the most precise statement of behavior. Read `tests/README.md` first: it defines
   the test format, the error-code registry, and the 16 settled language decisions.
2. `spec/grammar.md` is the syntax of stage 0. `spec/memory-rules.md` is the exact semantics of moves, conventions,
   exclusivity, references, and drops, with rule IDs and the tests that cover each. `spec/stdlib.md` is the standard
   library surface (names and signatures), `spec/iterators.md` is the iteration protocol (`Iterator<T>`/
   `Iterable<T>`, `iter()`/`into_iter()`, user `for`, the adapters, and ranges), `spec/format.md` is interpolation,
   `Display`/`Debug`, the format specifiers, and the output functions, `spec/derives.md` is the exact
   behavior of `Copy`, `Clone`, `Eq`, `Ord`, `Hash`, and `Default`, `spec/existentials.md` is the behavior of `any`
   and `impl` existential types, object safety, boxing, and downcasts, `spec/errors.md` is `error` declarations, the
   dynamic `Error`, `Result<T>`, `context`, traces, and `main(): Result<T>`, `spec/arguments.md` is default and named
   arguments, `spec/extensions.md` is extension methods and their resolution order, `spec/operators.md` is operator
   overloading and `Index`/`IndexMut`, `spec/const-eval.md` is compile-time evaluation (`const`
   evaluation, compile-time `if` conditions, materializable values, the step budget, and `embed`), `spec/globals.md` is global variables: `static` and
   `static mut` (issue #485, GL1-GL8), `spec/reflection.md` is `Type.fields`/`variants`/`name`,
   `x.{name}`, and user `derive` declarations, `spec/const-generics.md` is const parameters, const arguments, and array
   lengths, `spec/type-aliases.md` is generic type aliases, `spec/impls.md` is impl blocks for specific instances,
   `Drop` on a generic type, and the built-in interfaces on one, `spec/reference-parameters.md` is the move to
   reference parameters and owned-by-default parameters at edition 2027 (issue #1250, BP1-BP14; edition 2027 is the
   default, and `std`, the packages, the tests, and the website are migrated), `spec/associated-types.md` is associated types
   (`type Name`, `type Name = Ty`, projections, monomorphization, and object safety), `spec/allocators.md` is allocator parameters,
   default type parameters, `Arena`, `Shared<T>`, and the checking allocator in `carrot test`, `spec/test-runner.md`
   is the behavior of `carrot test`, `spec/bench.md` is the behavior of `carrot bench` (bench items, the harness,
   statistics, baselines, `black_box`, and the profiler hook), `spec/fuzz.md` is the behavior of `carrot fuzz`
   (fuzz items, the libFuzzer build, the corpus and artifacts, and `carrot test --fuzz-replay`), `spec/sanitizers.md`
   is `--sanitize` (AddressSanitizer, ThreadSanitizer, LeakSanitizer, the undefined checks, and the platforms),
   statistics, baselines, `black_box`, and the profiler hook), `spec/fmt.md` is the behavior of `carrot fmt` (the one style, comments, `use`
   sorting, doc-comment code blocks, and the command line), `spec/tasks.md` is tasks, the scheduler, scoped tasks, panics in tasks, and
   threads, `spec/channels.md` is `Channel<T>` and `select`, `spec/shared.md` is `Send`, `Sync`, atomics, `Mutex<T>`, `RwLock<T>`, and
   the atomic `Shared<T>`, `spec/parallel.md` is parallel iteration (`std.parallel`: sources, adapters, consumers, order, splitting, and the `Sync` closure), `spec/io.md` is the reactor, the helper pool, `blocking` extern functions, sockets, name
   resolution, timers, and the public readiness wait on a raw descriptor (IO9), `spec/build-scripts.md` is `build.ct`, dependency grants, generated
   modules, caching, and the `bindgen` a script may invoke, `spec/bindgen.md` is `carrot bindgen`: libclang, the
   import rules, layout checks, wrappers, and `--export`; `spec/rust-interop.md` is Rust interop: rustdoc JSON, the C-ABI
   shim, `[rust.crates]`, the pinned toolchain, and the layout checks; `spec/fix.md` is the suggestion model, `carrot fix`, and editions;
   `spec/cross-compilation.md` is `--target <triple>`: the six targets, the target facts, the per-platform runtime
   layouts, the cross link (`CARROT_CC_<TRIPLE>`, `CARROT_SYSROOT_<TRIPLE>`), and what it does not support;
   `spec/refactor.md` is `carrot ssr` and the refactorings (`carrot refactor`, the language server's structural search
   and extract/inline actions); `spec/lint.md` is `carrot lint` (the `[lint]` table,
   suppression comments, and `--fix`); `spec/doc.md` is `carrot doc`, the doc comments, the Markdown subset,
   intra-doc links and their diagnostics, the site and its search, the JSON schema, and the coverage report;
   `spec/check.md` is `carrot check`, the type-check-only command (what it shares with a build, and `--tests`);
   `spec/inspect.md` is the inspection commands: `carrot expand`, `--emit`, `carrot asm`, `carrot bloat`, and
   `carrot check --print-instances`;
   `spec/diagnostics.md` is the versioned JSON diagnostic format, the SARIF log, and the links to the error
   reference; `spec/query.md` is the query-based compiler library: the memo, its granularity, cancellation, the
   budget, the tool API, the parity between the library and the command line, and methods created on demand (QL12);
   `spec/ctlib.md` is the `.ctlib` compiled-library format: the container, validation, the symbol index, the
   interface and implementation hashes, the embedded `std.ctlib`, checking each library once and loading only what a program
   uses, the archives of compiled code, relinking, the `std` and the official packages a release comes with, and the portable names of their files; and `spec/lsp.md` is `carrot lsp`,
   the language server: transport, lifecycle, positions, packages, every feature, the editor targets, and their tests,
   `spec/repl.md` is `carrot repl`, the session model, the meta-commands, and the editor, `spec/scripts.md` is
   single-file scripts, the shebang, the inline manifest, and the binary cache, `spec/packages.md` is path, git, and
   official packages (`use <name>`; never declared in `carrot.toml`), `carrot.lock`, `--locked`, and `carrot add`,
   `spec/serialization.md` is the
   serialization framework: the data model, `Serialize`/`Deserialize` and the format-side `Serializer`/`Deserializer`,
   path-aware errors, the derives, and the test format, `spec/toml.md` is the TOML 1.0.0 package: the subset it reads,
   the canonical form it writes, the framework mapping, the strict reader, and its errors with their locations,
   `spec/http-client.md` is the `http` package: URLs, headers, requests, the body framings, redirects, timeouts,
   retries, and connection reuse (and that `https` is not supported), `spec/crypto.md` is the `crypto` package: the
   hashes, HMAC, HKDF, PBKDF2, ChaCha20-Poly1305, AES-GCM, X25519, and Ed25519 it provides in pure Carrot, what each
   reports, and why it is an experiment, not a security claim, `spec/math.md` is the `math` package: the integer, scalar,
   statistics, vector, and matrix functions over `f64`, and which bad inputs panic and which give `Option.None`, `spec/bignum.md`
   is the `bignum` package: `BigUint`, `BigInt`, `Rational`, the 128-bit `Decimal` and the arbitrary-precision
   `BigDecimal`, their operators, rounding modes, text forms, and errors, `spec/compress.md`
   is the `compress` package: the formats, their one-shot and streaming forms, the checksums, the errors, and the
   fixtures, `spec/archive.md` is the `archive` package: ZIP, tar, and RAR (RAR written stored), encryption, RAR
   volumes, unpacking and its path rule, links, and the errors, `spec/tempfile.md` is the `tempfile` package: temporary files and
   directories, their names and permissions, and persisting by atomic rename, `spec/mmap.md` is the `mmap` package: memory
   maps, their views, and what a truncated mapped file does, `spec/filelock.md` is the `filelock` package: advisory
   file locks, `spec/html.md` is the `html` package: the tolerant parser (a subset of WHATWG), queries, escaping, and the
   default-deny sanitizer, `spec/markdown.md` is the `markdown` package: CommonMark 0.31.2 and GFM, source spans, and
   safe HTML, `spec/template.md` is the `template` package: the Jinja-like syntax, contextual auto-escaping, and
   errors with a place, `spec/x509.md`
   is the `x509` package: DER, `derive Asn1`, PEM, keys, certificates, CRLs, CSRs, PKCS#12 import, RFC 5280 path
   validation, and certificate generation, and why it is an experiment, not a security claim, `spec/args.md` is the `args`
   package: the `Command`/`Arg` builder, the parsing rules, environment fallbacks, the help and error texts, `derive Args`,
   and the completion scripts and manual pages generated from the command, `spec/tls.md` is the `tls` package: OpenSSL 3 through the
   C bridge as the backend, the memory-BIO engine, configuration and verification, certificates and keys, the stream,
   errors, and linking (the decision, issue #322), `spec/url.md` is the `url` package: the WHATWG parser and
serializer, hosts and IDNA, component accessors and setters, and form parsing (issue #547), `spec/dns.md` is the
`dns` package: the wire codec and compression, record types, resolver configuration, TTL cache, UDP/TCP/DoT/DoH
transports, and Happy Eyeballs ordering (issue #552),
`spec/databases.md` is the database packages: the `db` interface,
   values, rows, errors, the pool and the statement cache, the network layer, and the SQLite, PostgreSQL, MySQL,
   SQL Server, Redis, and MongoDB drivers (issue #269),
   `spec/toolchain.md` is the toolchain manager: `carrot
   toolchain`, the `carrot` proxy, `carrot-toolchain.toml`, components, and `self update`/`uninstall`, and `spec/debug.md` is debugging: the
   panic hook, symbolized panic frames, variable lifetimes, the gdb/lldb printers, the Windows Natvis file,
   `carrot debug`, and the `carrot dap` debug adapter, and `spec/watch.md` is `carrot watch` and `--watch`: what is
   watched, the debounce, restarting `run`, and the changed-modules-first `test` run; `spec/build-tool.md` is the
   build tool's command surface, the Cargo commands it does not copy, and the exit statuses; `spec/profiles.md`
   is named build profiles (`dev`, `release`, `test`, `bench`, and custom), their inheritance, settings, and
   per-package overrides; and `spec/workspaces.md` is workspaces: members, default members, excludes, the selection
   flags, inherited fields and dependencies, and the workspace lockfile.
3. `spec/stage0-subset.md` is what stage 0 must support, what it must not, and the 11 milestones (all complete).
   `spec/stage1-subset.md` is the stage 1 plan: what each milestone adds, the decisions it needs, and the
   roadmaps for later stages.

If these disagree, stop and say so. Do not pick one silently.

## Working rules

- **Do not change a test to make it pass.** A test is the spec. If you think a test is wrong, explain why and ask. Changing
  the spec means updating the spec file and the tests first, then the code.
- **Every change ships with tests.** A behavior change is done when a test demonstrates it and CI runs it, not when it
  compiles. Register new diagnostics in `tests/README.md` before using them. `AGENTS.md` has the full definition of done;
  every issue in the GitHub plan carries a `## Verification` section saying how it is proven.
- **Work one milestone at a time**, in order (`spec/stage0-subset.md` for stage 0, `spec/stage1-subset.md` for stage 1).
  A milestone is done when all tests in its folder and all earlier folders pass in debug and release.
- **Stay inside the current stage.** Stage 0 is complete; stage 1 is the current plan. Do not implement deferred features
  (stage 2 tasks, tooling, ecosystem) early, even when it would be convenient. Reserved words must still be rejected.
- **Diagnostics are part of the product.** Every error has a code from the registry in `tests/README.md`, a source span, and
  reports at the line the tests mark. Report every error in a file, not just the first. Follow the diagnostic-writing
  rules in `AGENTS.md` (label the primary span and every related location so source snippets render cleanly, keep the
  explanation inline, and attach `Suggestion` edits for concrete fixes).
- **Keep the checker local.** Memory checks look at one function body at a time, from signatures only. No whole-program
  analysis and no lifetime annotations.
- **Prefer simple and correct over clever.** This compiler will be read and extended for a long time, so keep it plain
  and easy to follow.

## Commands

The conformance runner is the Carrot test driver in `tests/driver/`: build it once with
`target/ci/carrot build tests/driver -o target/carrot_test_driver`.

```
target/carrot_test_driver               run the conformance tests against the compiler (CARROT=path overrides the compiler binary)
target/carrot_test_driver m05 -v        only milestone 5, with diffs for failures
target/carrot_test_driver check_tests             check test directives and error codes (Python 3; no compiler needed)
target/carrot_test_driver check_e9000             check the E9000 audit against the compiler (no compiler needed)
target/carrot_test_driver check_unit_tests        check the front-end unit tests and their CI coverage (no compiler needed)
target/carrot_test_driver check_deps              audit the dependency pins and licenses (no compiler needed)
target/carrot_test_driver check_docs              check documentation links and the driver contract (needs a built driver)
target/carrot_test_driver check_skill             check every code block in the agent skill (skills/carrot) against the compiler
target/carrot_test_driver check_debug_info        check -g, the line table, and a gdb breakpoint (needs a built driver)
target/carrot_test_driver check_debug_printers    check the panic hook, symbolized frames, the gdb/lldb printers, the Natvis file, and `carrot debug`
target/carrot_test_driver check_dap               check `carrot dap` against a stub backend
target/carrot_test_driver check_codegen_opt       check drop-flag elimination, bounds-check elision, shared glue, and 64 KiB arrays
target/carrot_test_driver check_build_flags       check --version, --strip's size budget, --lto, and PGO
target/carrot_test_driver check_parallel          check parallel parsing and deterministic diagnostics
target/carrot_test_driver check_diagnostics       check color, width, formats, error limits, and ordering (needs a built driver)
target/carrot_test_driver check_error_docs        check the error-code reference and `carrot explain` (needs a built driver)
target/carrot_test_driver check_test_runner       check `carrot test` attributes, parallelism, output, isolation, and discovery
target/carrot_test_driver check_source_tests      run the `test` items in std/src and packages/*/src (--release too), in copies
target/carrot_test_driver check_fuzz              check `carrot fuzz` and `carrot test --fuzz-replay` (needs clang and
                                         libFuzzer's runtime)
target/carrot_test_driver check_interpret         check `carrot test --interpret`: one fixture per strict-check class,
                                         and std code run in the interpreter
target/carrot_test_driver check_lint              check `carrot lint`: the documented lints, the fixtures in tests/lint, `--fix`, levels, the manifest, and
                                         that std and every official package lint clean
target/carrot_test_driver check_fix               check `carrot fix`: suggestions, rounds, conflicts, the dirty tree, and `--migrate`
target/carrot_test_driver check_ssr               check `carrot ssr`: patterns, type constraints, resolution, search, and skipped matches
target/carrot_test_driver check_refactor          check `carrot refactor`: every refactoring and its refusal
target/carrot_test_driver check_doc               check `carrot doc`: the site and its golden pages, links, JSON, coverage, and the output rules
target/carrot_test_driver check_fmt               check `carrot fmt`: golden outputs, idempotence, --check, --stdin, --range, grouping
target/carrot_test_driver check_sanitizers        check `--sanitize`: one program per bug class under tests/sanitize/
                                         (needs clang and compiler-rt)
target/carrot_test_driver check_build_scripts     check build-script caching, declared inputs, `--emit-deps`, and `bindgen`
target/carrot_test_driver check_bindgen           check `carrot bindgen`: golden modules, compiled and run, wrappers, `--export`, and E0263
target/carrot_test_driver check_rust_interop      check Rust interop: the fixture crate's golden shim and module, layout checks, `[rust.crates]` builds, and E0264 (needs cargo)
target/carrot_test_driver check_new               check `carrot new`: the generated package, refusals, invalid names, and the command line
target/carrot_test_driver check_packages          check `carrot add` and `carrot.lock`: path and git dependencies, golden files, `--locked`, checksums
target/carrot_test_driver check_lockfiles         check every committed carrot.lock under packages/, tests/, and benches/ is current
target/carrot_test_driver check_workspace         check workspaces: members, default members, excludes, the selection flags, inherited
                                         fields, and one lockfile at the root
target/carrot_test_driver check_features          check dependency tables, features, and targets: selection, unification, dev-dependencies, `cfg` tables, the generated `features` module, and the potential-graph lockfile
target/carrot_test_driver check_json              check the `json` official package: the tests/json fixtures, the implicit `use json` load, and its official pin
target/carrot_test_driver check_toml              check the `toml` official package: the tests/toml fixtures, the implicit `use toml` load, and its official pin
target/carrot_test_driver check_crypto            check the `crypto` official package: ~500 known-answer vectors (tests/crypto), the error messages, the implicit `use crypto` load, and its official pin
target/carrot_test_driver check_math              check the `math` official package: ~2,400 known-answer cases (tests/math), the runner, the implicit `use math` load, and its official pin
target/carrot_test_driver check_bignum            check the `bignum` official package: ~5,000 known-answer cases (tests/bignum), the runner, the implicit `use bignum` load, and its official pin
target/carrot_test_driver check_encoding          check std's encodings: the tests/encoding fixtures (RFC 4648, base58, percent sets, errors) and random vectors against Python
target/carrot_test_driver check_compress          check the `compress` official package: ~550 reference vectors and checksums (tests/compress), round trips read by reference decoders, the implicit `use compress` load, and its official pin
target/carrot_test_driver check_archive           check the `archive` official package: ~40 archives from Info-ZIP, 7-Zip, GNU tar, Python, and RAR (tests/archive), the writers read by Python, the implicit `use archive` load, and its official pin
target/carrot_test_driver check_tempfile          check the `tempfile` official package: the persisted fixture (tests/tempfile), owner-only modes, removal on drop, and its official pin
target/carrot_test_driver check_mmap              check the `mmap` official package: the mapped fixture's hash (tests/mmap), writable maps, truncation, the view-lifetime errors, and its official pin
target/carrot_test_driver check_filelock          check the `filelock` official package: a holder, `try_lock`, and a waiting `lock` in three processes, and its official pin
target/carrot_test_driver check_html              check the `html` official package: the golden trees (tests/html/tree), the sanitizer fixtures (tests/html/sanitize), and its official pin
target/carrot_test_driver check_markdown          check the `markdown` official package: the 652 CommonMark and the GFM examples (tests/markdown), spans, golden trees, the safe modes, the XSS corpus, and its official pin
target/carrot_test_driver check_template          check the `template` official package: the cases in tests/template/cases, the escaping corpus, the implicit `use template` load, and its official pin
target/carrot_test_driver check_url               check the `url` official package: the WPT urltestdata.json cases (tests/url), the implicit `use url` load, and its official pin
target/carrot_test_driver check_x509              check the `x509` official package: ~160 OpenSSL-made fixtures (tests/x509), generated objects read back by OpenSSL, the implicit `use x509` load, and its official pin
target/carrot_test_driver check_args              check the `args` official package: the parse, derive, help, completion, and man-page fixtures (tests/args), exit statuses, shell syntax checks, the implicit `use args` load, and its official pin
target/carrot_test_driver check_link              check the `[link]` manifest table: a dependency's libraries reach the link by name, target tables, and the manifest errors (needs a built driver)
target/carrot_test_driver check_tls               check the `tls` official package: the committed test certificates, the conformance program (clients and servers over 127.0.0.1), the declared OpenSSL symbols, the README's examples, the implicit `use tls` load, and its official pin (needs OpenSSL 3 to link)
target/carrot_test_driver check_databases         check the database packages: each package's tests (scripted servers included), the official pin, and the live tests in tests/db_live when CARROT_TEST_<DB> names a server (needs libsqlite3)
target/carrot_test_driver check_toolchain         check the toolchain manager and the `carrot` proxy against fixture releases (needs rustc and curl)
target/carrot_test_driver check_check             check `carrot check`: fixtures and goldens, equivalence with a build over the conformance suite, no codegen
target/carrot_test_driver check_inspect           check `carrot expand` (goldens, and every m17/m19/m20/m21 expansion re-checked and run), `--emit`, `carrot asm`, `carrot bloat`, `check --print-instances`
target/carrot_test_driver check_bench             check `carrot bench`: measurement, statistics, formats, selection, baselines, and `--profile-time`
target/carrot_test_driver check_lsp               check `carrot lsp`: the driver's server, a test run through a lens, and the editor files
target/carrot_test_driver check_repl              check `carrot repl`: the golden sessions, :ir, and :compile
target/carrot_test_driver check_scripts           check single-file scripts: the shebang, the inline manifest, and the cache
target/carrot_test_driver check_watch             check `carrot watch`: reruns on edits, ignored files, `run` restarts, changed-modules-first `test`
target/carrot_test_driver check_cli               check the command surface: every command's help, the golden command list, unknown commands
target/carrot_test_driver check_verbosity          check `-q`/`--quiet` and `-v`/`--verbose` on build, run, and check: the golden quiet errors, the phases and codegen units
target/carrot_test_driver check_ctlib             check that builds with the checked and compiled libraries say and do what builds from source do (spec/ctlib.md, CL18)
target/carrot_test_driver check_profiles          check named build profiles: inheritance, settings, overflow, debug info, per-package overrides
target/carrot_test_driver check_target            check the target directory's artifact cache: the layout, fingerprints, invalidation, the failure paths (spec/target.md)
target/carrot_test_driver check_cross             check `--target`: the six targets' objects, the target facts, the per-platform runtime layouts, and the cross link (spec/cross-compilation.md)
target/carrot_test_driver check_release           check the release workflow, archives, checksums, installers, and version policy
python3 tests/build_release.py           build, smoke-test, and package one release target (--verify-reproducible)
target/carrot_test_driver check_platform_support  check the platform support page against CI and binary-safe output (needs a built driver)
target/carrot_test_driver fuzz                    long lexer/parser fuzzing session; the scheduled CI job runs it (issue #447)
cargo test --workspace                   the Rust unit and integration tests, including `carrot_query` and the
                                         driver's parity test (`crates/carrot_driver/tests/parity.rs`)
cargo test -p carrot_lsp                 the language server's JSON-RPC integration tests, against `carrot-lsp` (no LLVM)
cargo test -p carrot_dap                 the debug adapter's scripted-peer tests (no LLVM, no debugger)
```

The test scripts are Python 3 and run unchanged on every platform (invoke them with `python3` on Unix and `python`
on Windows); on Windows the shell scripts that remain (`install.sh` and the CI helpers) run from Git Bash. The
conformance runner expects `carrot build`, `carrot run`, and `carrot test` as described at the top of
`tests/driver`.

## Layout

```
README.md                 the entry point: building, hello world, and the driver contract
CLAUDE.md                 the Claude-specific entry point and working rules
AGENTS.md                 the shared working agreement: definition of done, close-out checklist, verification policy
Cargo.toml                workspace
crates/
  carrot_diag/              spans, diagnostics, error codes
  carrot_syntax/            lexer, parser (parser/: items, types, statements, patterns, expressions), syntax tree
  carrot_tir/               the typed tree every later stage reads: types, expressions, programs, signatures, and the
                            questions about types (`TypeDefs`: Copy, Clone, Drop) and places
  carrot_sema/              name resolution and type checking, modules and imports, monomorphization of generics,
                            exhaustiveness (declare, imports, impls, instances, resolve, bodies, validate; fncx/
                            checks one function body)
  carrot_check/             return-origin, move, and borrow checks over the typed tree (spec/memory-rules.md)
  carrot_interp/            the interpreter over the typed tree: `const` evaluation, compile-time `if` conditions,
                            `carrot repl`, and `carrot test --interpret` (spec/const-eval.md)
  carrot_lint/              the linter (`carrot lint`, spec/lint.md): syntax-tree lints (names, imports, unused and
                            unreachable code, dead code, `else` on a local enum) and typed-tree lints (clones, copies,
                            `mut`, allocations in loops), suppression comments, levels, and the `--fix` edits; reads
                            what the compiler built and changes nothing
  carrot_codegen/           LLVM backend (emit/: one file per theme) and the generated runtime; taskrt/ holds the task
                            runtime (threads, locks, context switch) as LLVM IR text, linked in only when used
  carrot_fmt/               the formatter behind `carrot fmt`: its own lossless layout parser, the document printer,
                            comment and `use` handling, doc-comment code blocks, and the checks of its own output
                            (spec/fmt.md); it depends only on carrot_diag and carrot_syntax
  carrot_bindgen/           `carrot bindgen` (spec/bindgen.md): libclang loaded at run time (`clang.rs`), the C
                            header walk (`parse.rs`), macro evaluation (`macros.rs`), the module's rendering
                            (`model.rs`), and C's spelling of an exported type (`export.rs`); depends only on libc
  carrot_rustgen/           the generator behind `carrot bindgen --rust` (spec/rust-interop.md): rustdoc JSON parsing
                            (`rustdoc.rs`), the exposed API and its classification (`api.rs`), and the Carrot module and shim
                            source (`render.rs`); it depends only on carrot_json and runs no tool, so the driver runs cargo
                            around it (`rust_interop.rs`, `rust_build.rs`)
  carrot_doc/               the documentation generator behind `carrot doc`: doc comments and signatures from the syntax
                            trees, intra-doc link resolution, the HTML site with search, the versioned JSON schema, and
                            the coverage report (spec/doc.md); it depends only on carrot_diag and carrot_syntax
  carrot_query/             the query-based compiler library (spec/query.md): the database of file texts, the parse
                            memo and the body-only reparse, the check cache's orchestration, cancellation and the
                            budget, the tool API (syntax tree with trivia, resolve/type/signature/ownership at a
                            position), the package loader (`package.rs`), and the `carrot.lock` format
                            (`lockfile.rs`); the driver and a language server share it, and it never links LLVM
  carrot_pkg/               the package resolver (spec/packages.md): git dependencies and their cache (`git.rs`),
                            resolution, the checksum, and keeping `carrot.lock` current or `--locked` (`resolve.rs`),
                            `carrot add`'s manifest edit (`add.rs`), and SHA-256 (`sha256.rs`); it depends on
                            carrot_query and carrot_syntax, runs only `git`, and the driver is its only caller
  carrot_toolchain/         the toolchain manager and the `carrot` proxy (spec/toolchain.md): names and versions
                            (`version.rs`), the home, settings, and receipt (`home.rs`), releases, resumable verified
                            downloads, and unpacking (`dist.rs`), installs and components (`install.rs`), selection and
                            `carrot-toolchain.toml` (`select.rs`), the proxy (`proxy.rs`), the commands (`cli.rs`,
                            `selfcmd.rs`); it links no compiler crate and no LLVM, only carrot_json and carrot_sha256
  carrot_sha256/            SHA-256, shared by the package resolver and the toolchain manager
  carrot_ctlib/             the `.ctlib` compiled-library format (spec/ctlib.md): the zero-copy container with its
                            string table and sorted symbol index (`format.rs`), the module index and the interface
                            and implementation hashes (`index.rs`), and the codec of syntax trees and typed trees
                            (`codec.rs`, `ast_codec.rs`, `tir_codec.rs`); `carrot_query`'s build script embeds
                            `std.ctlib`, and `carrot_sema` (`library.rs`, `snapshot.rs`) keeps the checked libraries
  carrot_json/              the JSON value, its parser, and the `Content-Length` framing: shared by the language
                            server and the debug adapter
  carrot_dap/               the debug adapter behind `carrot dap` (spec/debug.md, DBG11): the lldb-dap child
                            (`backend.rs`), the `target` build and formatter import (`launch.rs`), and the four
                            augmentations (`adapter.rs`); its `carrot-dap` binary is the same server without LLVM
  carrot_refactor/          the refactoring engine behind `carrot ssr` and `carrot refactor` (spec/refactor.md):
                            structural search and replace, extract, inline, change signature, and move item, over
                            carrot_query; every result is checked before it is returned
  carrot_lsp/               the language server behind `carrot lsp` (spec/lsp.md): positions and URIs
                            (`text.rs`), one query database per package (`project.rs`),
                            the loop, lifecycle, cancellation, and progress (`server.rs`), and the features (`diagnostics.rs`,
                            `nav.rs`, `edit.rs`, `outline.rs`, `actions.rs`); its `carrot-lsp` binary is the same server
                            without LLVM, which the integration tests in `tests/` drive over JSON-RPC
  carrot_repl/              the REPL behind `carrot repl` (spec/repl.md): the session model and the input classifier
                            (`text.rs`), the check-evaluate-print flow and the meta-commands (`lib.rs`), completion
                            (`complete.rs`), the raw terminal (`terminal.rs`), the line editor with history
                            (`editor.rs`), and the highlighter (`highlight.rs`); it never links LLVM, and the driver
                            hands it `:compile` and `:ir`
  carrot_inspect/           the inspection commands (spec/inspect.md): the source expander behind `carrot expand`
                            (`expand.rs`), the monomorphization report (`instances.rs`), the assembly view (`asm.rs`),
                            the binary-size analysis and the ELF/Mach-O/COFF symbol reader behind `carrot bloat`
                            (`bloat.rs`, `object.rs`), and the typed-tree dump of `--emit tir` (`tir.rs`); it reads
                            what the compiler built, never links LLVM, and the driver is its only caller
  carrot_driver/            the `carrot` binary: build, run, test, bench, check, expand, asm, bloat, fmt, lint, doc, bindgen, new, add, repl, lsp; it runs its
                            front end through `carrot_query`, and keeps build scripts (`build.rs`), the bench runner
                            (`bench_runner.rs`), the linker choice (`linker.rs`), the bindgen command line
                            (`bindgen.rs`), and the export header built from the checked program (`export.rs`)
  carrot_bench/             generated benchmark inputs and the `cargo bench` targets for lexing, parsing, name
                            resolution and type checking, code generation, and the query library's keystroke edits
  carrot_fuzz/              deterministic lexer/parser fuzzing, the `carrot-fuzz-syntax` binary, and the committed
                            corpus the replay test parses (issue #447)
std/                      the standard library, written in Carrot
benches/std/              `carrot bench` measurements of the standard library, one module per `std` module (issue #1038):
                          `carrot bench benches/std --save-baseline <name>`, then `--baseline <name>` after a change
packages/                 the official packages, each an ordinary Carrot package reached with `use <name>`; they ship
                          with the compiler (spec/packages.md, PKG15-PKG18); `tests/packages/official` has the fixtures
                          the tests use instead
editors/                  the VS Code extension (vscode/) and the Neovim and Helix setup for `carrot lsp`
debuggers/                the printers and visualizers (spec/debug.md, DBG6-DBG8): gdb (embedded in a `-g` binary),
                          lldb (written beside the session), and the Windows Natvis file
install.sh, install.ps1   the one-line installers for Unix and Windows, with SHA-256 verification
docs/                     the user-facing error-code reference (checked by carrot_test_driver check_error_docs), the
                          diagnostics-for-tools reference and the JSON schema (docs/diagnostics.md,
                          docs/diagnostic.schema.json, checked by carrot_test_driver check_diagnostics), the lint
                          reference (docs/lints.md, checked by carrot_test_driver check_lint), the platform
                          support matrix and known limitations (checked by carrot_test_driver check_platform_support), and the
                          version/release policy (docs/releasing.md)
.github/workflows/        ci.yml (pull requests and main; each OS split into small parallel parts: Rust checks, command checks, and conformance groups) and release.yml (tag, nightly schedule, or manual dry run)
spec/                     grammar, memory rules, standard-library surface, iteration protocol, derives, extension
                          methods, test runner, the query library, stage 0 scope, stage 1 plan
tests/                    conformance tests and scripts
```

Data flows one way: `carrot_syntax` to `carrot_sema` to `carrot_check` to `carrot_interp` to `carrot_codegen`, with
`carrot_tir` as the shared vocabulary and `carrot_diag` under everything. `carrot_query` sits beside the stages: it
drives them for a whole package, memoizes what an edit cannot affect, and is the one front end the driver and a tool
share. `carrot_lsp` is such a tool: it depends on `carrot_query`, `carrot_fmt`, `carrot_lint`, `carrot_syntax`, and
`carrot_diag`, never on LLVM, and the driver calls it for `carrot lsp`. `carrot_lint` is a side branch: it reads the
syntax tree and the typed tree the compiler built, depends on `carrot_syntax`, `carrot_tir`, and `carrot_diag` only, and
is called from the driver, never from the compiler stages. `carrot_bindgen` is another: it depends on nothing in the
compiler (only libc, for loading libclang), and the driver calls it for `carrot bindgen`. `carrot_check`, `carrot_interp`, and
`carrot_codegen` depend only on `carrot_tir` (and `carrot_diag`), not on sema. Keep everything before codegen free of
LLVM so the checks can be tested without a backend. There is no MIR (`carrot_mir`), decided in milestone 20 (issue
#158): sema monomorphizes, the checks read the typed tree, and the interpreter (`carrot_interp`) evaluates the same tree and
rewrites it before code generation.

## Toolchain

Rust is pinned by `rust-toolchain.toml` to an exact stable version with the `clippy` and `rustfmt` components (currently
`1.100.0`; edition 2024), so `cargo fmt --all --check` and `cargo clippy --all-targets -- -D warnings` give the same
verdict on a clean machine. Bump the version deliberately, together with a `cargo fmt --all` pass;
`carrot_test_driver check_ci` fails if the pin, its components, or CI's verification step goes missing. **LLVM 23** through
`inkwell` 0.11 (feature `llvm23-1-no-llvm-linking`), and the system C compiler driver as the linker against libc (`cc`
on Linux and macOS; on Windows `lld-link` or MSVC `link.exe` runs directly; `CARROT_CC` and `CARROT_LD` override, see
`spec/build-tool.md`, BT13). `crates/carrot_codegen/build.rs` links the shared LLVM
library on every platform: the static LLVM archives in the official Windows release are built with the static CRT and
crash when linked into the Rust binary, which uses the dynamic CRT. On Windows/MSVC the compiler links `LLVM-C.lib`, so
`LLVM-C.dll` must be on `PATH` for `carrot`, `carrot test`, and programs built with `--link-lib LLVM-C`.
There is no C runtime: `carrot_codegen/src/runtime.rs` generates `main`, output, panics, string allocation and
conversions, and heap allocation as LLVM IR that calls libc directly.
Platforms: Linux, macOS, Windows; x86-64 and arm64.

External Rust crates are exact-pinned, committed in `Cargo.lock`, and reviewed in `tests/dependencies.txt`:
`carrot_test_driver check_deps` enforces the permissive-license policy and the pins (see `docs/dependencies.md`).

**Development happens in WSL Ubuntu 26.04 first** (decided). The repository stays on `F:`; build and test from WSL at
`/mnt/f/projects/carrot-lang`. Packages: `build-essential llvm-23-dev libpolly-23-dev clang-23 libzstd-dev zlib1g-dev`, and
Rust through rustup in `~/.cargo`. From PowerShell, run WSL commands with `wsl -d Ubuntu -e bash -lc '...'` (`-e` so the
outer shell does not expand `$?`), and keep Windows entries out of `PATH` inside WSL.

Windows builds are covered by the `windows` CI job (issue #12). Locally, install LLVM 23 from the official
`clang+llvm-23.1.7-x86_64-pc-windows-msvc.tar.xz` archive, set `LLVM_SYS_231_PREFIX` to it, put its `bin` on `PATH`,
and run from a Visual Studio Developer Command Prompt so `cl` is on `PATH` (or set `CARROT_CC`). `tests/driver`
runs with Python 3 from any shell, Git Bash included.

Diagnostics that are not in the registry: `E9000` means "not implemented in this compiler yet". After stage 0 it marks
constructs that belong to stage 1 or later; each one gets a real diagnostic when its milestone arrives. Every site is
listed with its owning milestone and issue in [`spec/e9000-audit.md`](spec/e9000-audit.md), and
`carrot_test_driver check_e9000` fails when a site is unassigned or belongs to a milestone that has shipped.
