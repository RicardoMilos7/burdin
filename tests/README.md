# Carrot stage 0 conformance tests

These programs are the target for the stage 0 compiler (Rust, LLVM backend), covering
[the stage 0 subset](../spec/stage0-subset.md) and the language specifications in `spec/`. Each folder is one milestone; a
milestone is done when every test in its folder and in all earlier folders passes.

Stage 1 starts at `m12_closures`, stage 2 starts at `s2_tasks`, and stage 3 starts at `s3_bench`.

## Layout

`tests/simd/` contains the portable SIMD package's Python-generated integer known
answers, all supported types and lane counts, IEEE edge cases, and panic cases. `tests/dns/` holds the DNS package's
wire known answers, name/config/cache/Happy Eyeballs fixtures, and resolv.conf samples.
`carrot_test_driver check_simd` (or `python3 tests/check_simd.py`) runs them in debug,
release, and both interpreter profiles, checks six targets' vector IR and assembly,
the implicit official package pin, and all ten scalar/SIMD example programs.

```
tests/
  m01_hello/           hello world, lexer, syntax errors
  m02_basics/          integers, control flow, functions, panics
  m03_typecheck/       inference and type errors
  m04_data/            structs, tuples, enums, match
  m05_ownership/       moves, Drop, Heap
  m06_conventions/     mut/own, exclusivity, references, views
  m07_generics/        generics, interfaces, derives
  m08_modules/         files as modules, priv, extern "C", unsafe
  m09_stdlib/          Option, Result, ?, String, List, Map, I/O
  m10_test_runner/     `test` blocks and `carrot test`
  m11_llvm/            building, verifying, emitting, and running LLVM modules from Carrot
  m12_closures/        closures, captures, closure types and bounds
  m13_iterators/       the iteration protocol, adapters, ranges, user `for` loops, generic interfaces and their default methods
  m14_format/          interpolation, `Display`/`Debug`, format specifiers, `format`, output
  m15_any/             `any`/`impl` existentials, boxing, dispatch, downcast
  m16_errors/          `error` declarations, messages, `from`, dynamic `AnyError`, `context`, traces, `main`
  m17_arguments/       default arguments, named arguments at call sites, conventions and evaluation order
  m18_extension/       extension methods, resolution order, imports, shadowing diagnostics
  m19_operators/       operator overloading, Eq/Ord, Index/IndexMut, built-in regressions
  m20_const/           const evaluation, compile-time `if` conditions, purity, the step budget, materializable values
  m21_reflect/         reflection members, user derives, const generics, embed, generic aliases, impls for
                       specific instances
  m22_build/           build.ct, dependency grants, generated modules, the minimal bindgen, Rust crates through `[rust.crates]`
  m23_allocators/      allocator parameters, Arena, Shared<T>, leak detection, allocator-aware containers
  m24_stdlib/          the standard-library roundout: Ordering, containers, text, numbers, I/O, time, random
  s2_tasks/            stage 2.1: tasks, the work-stealing scheduler, `yield`, scoped tasks, threads
  s2_channels/         stage 2.2: `Channel<T>`, send/receive, closing, `select`, and their stress tests
  s2_shared/           stage 2.3: atomic `Shared<T>`, `Mutex<T>`, `RwLock<T>`, atomics, derived `Send`/`Sync`, and
                       their stress tests
  s2_io/               stage 2.4: the reactor, timers, the file helper pool, `blocking` extern functions, TCP and
                       UDP sockets, name resolution, and their stress tests
  s3_bench/            stage 3: `bench` blocks, `black_box`, and `carrot bench` (spec/bench.md)
  s3_parser/           stage 3: streaming parser combinators and byte spans (spec/parser.md)
  s3_parallel/         stage 3: parallel iteration in `std.parallel` (`spec/parallel.md`): ordered pipelines, owned and
                       borrowed sources, `par_iter_mut`, nested pipelines, stress, `Send`/`Sync` and compile-time evaluation errors,
                       a panic abort, a leak check under `carrot test`, the scaling bench, stable parallel sort, scoped OS
                       threads, streaming producers, expansion, fallible consumers, and map/set collection
  s3_glob/             stage 3: glob syntax and case modes, recursive walks, ignore rules and overrides,
                       task ordering, symbolic links and junctions, and per-entry errors (spec/glob.md)
  s3_concurrency/      stage 3: deadlines, timers, cancellation, bounded work, synchronization, broadcast and
                       watch channels, token-bucket and retry fixtures, and parallel list processing (spec/concurrency.md)
  s3_subprocess/       stage 3: subprocess pipes, pipelines, deadlines, process-tree cleanup, and PTYs (spec/subprocess.md)
  s3_graphics/         stage 3: the graphics package (spec/graphics.md): `fixtures` renders SVG path data and reference
                       images from `tests/graphics/` through the fixture program; the package's own cases and fixtures
                       are in `packages/graphics/src/tests.ct` and run by `carrot_test_driver check_graphics`
  s3_scripts/          stage 3: the shebang line of a single-file script and its inline dependency manifest
  s3_serialize/        stage 3: the serialization framework's data model, error paths, test format, and the
                       `Serialize`/`Deserialize` derives (spec/serialization.md); the format packages' own cases are
                       `test` items in `packages/<name>/src/<name>.ct` (see "Tests in the sources")
  s3_dns/              stage 3: the conformance case of the `dns` package (`s3_dns/fixtures`): the wire codec, name
                       presentation, resolv.conf samples, TTL cache, Happy Eyeballs order, and in-process UDP/TCP
                       lookups from `tests/dns/` (spec/dns.md)
  s3_http/             stage 3: the conformance case of the `http` package (`s3_http/client`, a package that depends on
                       it with `http = true`), run against a scripted server in the same program (spec/http-client.md)
  s3_proxy/            stage 3: the `proxy` package (spec/proxy.md): the `http` client over HTTP `CONNECT`, SOCKS5,
                       SOCKS4a, HTTPS through `CONNECT`, and `HTTP_PROXY`/`NO_PROXY`, against in-process servers;
                       its vectors are in `tests/proxy/` and run by `carrot_test_driver check_proxy`
  s3_math/             stage 3: the `math` package (spec/math.md): `compile_shape` (E0003 for mismatched matrix
                       shapes); its end-to-end and panic cases are `test` items in `packages/math/src/math.ct`, and its
                       about 2,400 known-answer cases are in `tests/math/` and run by `carrot_test_driver check_math`
  s3_compress/         stage 3: the `compress` package (spec/compress.md): `streams` (vectors from the reference
                       encoders, every encoder and streaming writer, the checksums' published answers, and damage)
                       and `decode_only` (E0002 for an encoder a decode-only format does not have); its fixtures are in
                       `tests/compress/` and run by `carrot_test_driver check_compress`
  s3_archive/          stage 3: the `archive` package (spec/archive.md): `roundtrip` (ZIP and tar written and read,
                       a `.tar.gz` through compress, a RAR 5 archive, and unsafe paths refused) and `read_only` (E0002:
                       RAR is written stored, so its options have no compression level); its archives from the reference tools are in `tests/archive/` and run
                       by `carrot_test_driver check_archive`
  s3_tls/              stage 3: the `tls` package (spec/tls.md): `s3_tls/link` (the package's manifest links the system
                       OpenSSL 3 and a client runs over memory BIOs) and `s3_tls/conformance` (certificates, keys, and
                       configurations, then clients and servers in one process over 127.0.0.1: verification, versions,
                       mutual TLS, truncation, timeouts; its test certificates are committed under `src/certs` and made
                       by `carrot_test_driver regen_tls`); needs OpenSSL's development files installed (`libssl-dev`,
                       `brew install openssl@3`)
  s3_tui/              stage 3: replay terminal input, render a selected row, and compare consecutive frames (spec/tui.md)
  s3_db/               stage 3: the database packages (spec/databases.md): `s3_db/drivers` runs SQLite end to end
                       through a pool, and the postgres and mysql drivers against scripted servers in the same program
                       (logins with known password hashes, the extended protocol and its statement cache, result sets,
                       and errors); needs the SQLite library (`libsqlite3-dev`); the live tests against real servers
                       are `tests/db_live/` and run by `carrot_test_driver check_databases`
  target_typing/       target-typed initializers `.name`, `.name(args)`, and `.{ ... }`, whose type is the expected type
                       of their position (spec/target-typing.md): run and compile-fail programs
  edition2027/         edition 2027's reference parameters (spec/reference-parameters.md, BP1-BP14): `x: T` owns, `&T` and
                       `&mut T` borrow, the `&self`/`&mut self` receivers, call sites written as the parameter takes them,
                       the `own`/`mut` errors, the 2026 deprecations, and the 2026/2027 call bridge between path dependencies
```

Stage 3 also has black-box checks for driver commands and tools under `tests/`.

A test for a design question that is still open can be marked `//@ undecided: question`. The runner skips it.
Put it in the folder of the milestone it belongs to, and remove the directive once the question is settled.

A test is either one `.ct` file (compiled as a one-file package whose root is that file) or a directory
that is a package (`carrot.toml` plus `src/`).

## Directives

Directives are line comments at any position in the root file.

| Directive | Meaning |
| --- | --- |
| `//@ run` | Compile and run. Exit code must be 0 (or `exit-code`). Stdout must equal the `//>` lines, in order. |
| `//> text` | One expected stdout line. The text after `//> ` is exact, with no trailing space. |
| `//@ run-abort` | Compile and run. The process must end abnormally (panic abort, non-zero exit). Stdout before the abort must equal the `//>` lines. |
| `//@ stderr: text` | Stderr must contain `text`. May repeat; all must match. |
| `//@ compile-fail` | Compilation must fail. The set of (line, code) diagnostics must equal the `//~` markers exactly. |
| `//@ test-compile-fail` | Like `compile-fail`, but the package is compiled in test mode (`carrot test`), so diagnostics inside `test` items and their attributes are reported. |
| `//~ E0000` | At the end of a line: that line must carry that diagnostic. Several markers per file are allowed. |
| `//@ carrot-test passed=N failed=M` | Run `carrot test` on the package. Counts must match. |
| `//@ carrot-test passed=N failed=M ignored=I` | The same, with I tests marked `[ignore]`. `carrot_test_driver check_tests` checks that N + M + I is the number of `test` items the file or package declares, so a test that is dropped or not discovered fails before anything runs. |
| `//@ failed-test: name` | That test must be reported as failed. May repeat. |
| `//@ bench-compile-fail` | Like `compile-fail`, but the package is compiled in bench mode (`carrot bench`), so diagnostics inside `bench` items are reported (`spec/bench.md`). |
| `//@ carrot-bench measured=N failed=M` | Run `carrot bench` on the package. Counts must match. |
| `//@ failed-bench: name` | That bench must be reported as failed. May repeat. |
| `//@ exit-code: N` | Expected exit code with `run`. |
| `//@ args: a b` | Command-line arguments passed after the program name. |
| `//@ stdin: text` | One line of standard input for a `run`/`run-abort` test, followed by `\n`. May repeat; the lines are joined in file order. `\n`, `\r`, and `\\` are escapes. |
| `//@ stdin-eof: text` | Text appended after the `stdin` lines with no terminator. May repeat. A test with neither directive reads an empty standard input. |
| `//@ debug-only` | Skip in release profile (overflow checks). |
| `//@ release-only` | Skip in debug profile (`debug_assert` is dropped in release). |
| `//@ skip-platform: os` | Skip on that host: `linux`, `macos`, or `windows`; several may be listed. |
| `//@ skip-sanitize: name` | Skip under `--sanitize` naming that sanitizer: `address`, `leak`, `thread`, or `undefined`; several may be listed (`spec/sanitizers.md`, SAN7). |
| `//@ link-lib: NAME` | Extra library to link. |
| `//@ undecided: text` | Skipped; documents an open design question. |
| `//@ keep-run: reason` | A `run` or `run-abort` program in a converted folder (see [Unit packages](#unit-packages)) that stays a program, and why: its subject is the whole program's output, panic text, or exit. A program with `stdin`, `stdin-eof`, `args`, or `exit-code` needs no reason. |
| `//@ suggest: E0000 applicability: message` | One suggestion the test's diagnostics carry: the diagnostic's code, the applicability (`machine-applicable`, `maybe-incorrect`, `has-placeholders`, or `unspecified`), and the exact message. May repeat; the suggestions of the test must be exactly these. The runner then applies every suggestion's edits to a copy and checks it with `carrot check` (`spec/fix.md`, FX12). The code must be listed under "Codes with suggestions". |
| `//@ fixed-error: E0000` | With `suggest`: one error the copy with the suggestions applied still reports. May repeat. Without any, the copy must check cleanly. |

A file with no directive is outside the suite. The fixtures under `tests/interpret/` are like that: they are read
by `carrot_test_driver check_interpret`, and their `//~ interpret-error: <text>` markers name the line and message a
`carrot test --interpret` run must report (`spec/test-runner.md`, IN2-IN5). The conformance runner ignores them, as
it ignores `tests/sanitize/` and `tests/fuzz/`.

The runner sets `CARROT_TESTS_DIR` to the tests directory so cases can read shared fixtures.
Runner rules: run each test in a fresh empty temporary directory as the working directory; give standard input
the `//@ stdin:`/`//@ stdin-eof:` bytes (an empty pipe when neither is present, so a test never waits for input);
compare stdout after normalizing `\r\n` to `\n`; every `compile-fail` file must report all of its errors (no
stopping at the first error) and no others. The `test` item's attributes (`[ignore]`, `[timeout(ms)]`,
`[should_panic]`, `[should_fail]`) and the `carrot test` flags are specified in
[`spec/test-runner.md`](../spec/test-runner.md).

## Tests in the sources

The tests of the standard library and of the official packages live in their sources, next to the code they test:
the tests of `List` are `test` items at the end of `std/src/list.ct`, the time types' are in `std/src/time.ct`, and the
`regex` package's are in `packages/regex/src/regex.ct` (issues #940 and #941). A test's helpers are `priv`.
`carrot_test_driver check_source_tests` copies `std/` and each `packages/<name>/` to a temporary directory and runs their `test`
items with `carrot test`, in debug and with `--release`, under the checking allocator; it also fails when a test is
not discovered. The doc examples are checked by `carrot_test_driver check_std_docs` and the package scripts instead.

```
target/carrot_test_driver check_source_tests              # std and every official package that has tests
target/carrot_test_driver check_source_tests std regex    # only these
target/carrot_test_driver check_source_tests --release    # optimized
target/carrot_test_driver check_source_tests --list       # the test count of each library
```

Most of the run-and-compare programs of `m24_stdlib`, `s3_serialize`, `s3_math`, `s3_crypto`, and `s3_regex` became
`test` items this way (issue #1145). What such a program printed goes through `testout`, a module of `priv` helpers
(`std/src/testout.ct`, and a copy in each package that needs it): `testout.line(format(...))` records a line, and the
test ends with `assert_eq(testout.taken(), testout.lines([...]))?`, the program's expected lines. A program that printed
from a `Drop` runs its body in a `priv fn run_<name>()`, so the drops come before the compare. A program that panicked is
a `should_panic` test with its expected message. In a `test` item (or a `Result` helper that propagates `AssertError`),
an assertion returns `Result<(), AssertError>`, and discarding it is E0306; a helper returning `()` keeps the
panicking assertions (`spec/errors.md`, ERR9), and `testout.check` / `testout.check_eq` remain available in `std`. The
programs that stay need what a `test` item cannot give:
standard input, arguments, an exit status, a platform, a profile (`debug-only`, `release-only`), or the real standard
output or error.

A change to an official package's files changes its checksum, so the `carrot.lock` of each conformance package that uses
it is re-pinned by its next build and committed with the change.

## Unit packages

Behavior that a `test` item can observe is tested with `test` items run by `carrot test`, not with programs whose
stdout is compared (issue #1145). A test of a library item goes in that library's source ([Tests in the
sources](#tests-in-the-sources)); a test of the language itself, which has no source file, goes in a unit package.
Each such folder has one *unit package*, `<folder>/unit`: a `carrot.toml`, a `src/lib.ct` that carries the
folder's one `//@ carrot-test passed=N failed=0` directive, and one module per topic in `src/` (usually named after the
program it replaced, so `m02_basics/while_let.ct` became `m02_basics/unit/src/while_let.ct`). The conformance runner
runs it like any other `carrot-test` case, in debug and in release, so every test also runs under the checking
allocator: a test that leaks fails (`spec/allocators.md`, AL9). An official package's unit package reaches the package
with `use <name>`, as a program would.

The rules for a conversion:

- A test asserts what the program printed: each `//>` line becomes at least one `assert`, `assert_eq`, or `assert_ne`,
  with the same value, and a `run-abort` program becomes a `[should_panic("text")]` test with its `stderr` text. A
  value that has no `Eq` is compared through its formatted text, `"{value:?}".as_str()`. The intent stays; only the
  way of observing it changes.
- What a `Drop` printed is recorded in the package's `droplog` module (a `static mut` log, empty at the start of each
  test because each test is its own process) and compared in order.
- A program whose subject is the program itself stays one: the panic message, location, and backtrace, stdout and
  stderr text from `print` and `eprintln`, standard input, arguments, and the exit status. It carries
  `//@ keep-run: reason` (or `stdin`, `stdin-eof`, `args`, or `exit-code`). `compile-fail` tests, `//@ suggest` tests,
  and the `carrot test` fixtures that test the runner stay as they are.
- The converted program is deleted in the same change, so nothing is checked twice.
- The `run` programs of `m17_arguments`, `m19_operators`, `m20_const`, and `m21_reflect` also feed
  `carrot_test_driver check_inspect`, which expands each one, compiles the expansion, and compares its output with the
  program's. They stay programs until that check reads unit packages too.

The folders with a unit package. *All* means every `run` and `run-abort` program has moved, so
`carrot_test_driver check_tests` reports a program left in the folder that has no `keep-run` reason; *new tests* means the
package holds new tests while the folder's programs have not moved yet.

| Folder | Unit package | Programs moved |
| --- | --- | --- |
| `m02_basics` | `m02_basics/unit` | all |
| `m03_typecheck` | `m03_typecheck/unit` | all |
| `m04_data` | `m04_data/unit` | all |
| `m05_ownership` | `m05_ownership/unit` | all |
| `m06_conventions` | `m06_conventions/unit` | all |
| `m07_generics` | `m07_generics/unit` | all |
| `m08_modules` | `m08_modules/unit` | all |
| `m09_stdlib` | `m09_stdlib/unit` | all |
| `m12_closures` | `m12_closures/unit` | all |
| `m13_iterators` | `m13_iterators/unit` | all |
| `m14_format` | `m14_format/unit` | all |
| `m15_any` | `m15_any/unit` | all |
| `m16_errors` | `m16_errors/unit` | all |
| `m18_extension` | `m18_extension/unit` | all |
| `m23_allocators` | `m23_allocators/unit` | all |
| `array_patterns` | `array_patterns/unit` | all |
| `compound_assign` | `compound_assign/unit` | all |
| `edition2027` | `edition2027/unit` | new tests |
| `int128` | `int128/unit` | all |
| `rest_patterns` | `rest_patterns/unit` | all |
| `s2_io` | `s2_io/unit` | all |
| `s2_shared` | `s2_shared/unit` | all |
| `s2_tasks` | `s2_tasks/unit` | all |
| `struct_update` | `struct_update/unit` | all |
| `target_typing` | `target_typing/unit` | all |

The `run` programs of `m01_hello`, `m10_test_runner`, `m11_llvm`, `m22_build`, and the `s3_*` tool folders test
whole programs, the runner, the linker, or a build script, so they have no unit package. The remaining programs of
`m24_stdlib`, `s2_channels`, and `s3_parallel` read standard input, depend on a profile or a platform, or are
repeated stress runs; the rest of those folders moved into the std sources.

## Running the tests

The conformance runner is a Carrot program (`tests/driver/`, issue #1446). Build it once after building
the compiler, then invoke the binary (no Python needed for the suite or the ported checks):

```
target/ci/carrot build tests/driver -o target/carrot_test_driver
target/carrot_test_driver                # every test, debug profile
target/carrot_test_driver m05 m06        # only paths containing m05 or m06
target/carrot_test_driver -v drop_order  # show diffs and compiler output for failures
target/carrot_test_driver --release      # release profile (skips debug-only tests)
target/carrot_test_driver --list         # list tests and their kinds
target/carrot_test_driver -j 4           # four tests at a time (default: CPU count, at most 8)
target/carrot_test_driver -n 20 s2_channels/stress   # run each selected test 20 times; one failing run fails it
CARROT=/path/to/carrot target/carrot_test_driver  # choose the compiler driver
target/carrot_test_driver check_tests              # check directives and error codes (no compiler needed)
target/carrot_test_driver check_e9000              # check the E9000 audit and its milestone owners (no compiler needed)
target/carrot_test_driver check_ci                 # check the CI workflow and the Rust toolchain pin (no compiler needed)
target/carrot_test_driver check_platform           # check the host triple and 64-bit isize/usize (needs a built driver)
target/carrot_test_driver check_platform_support   # check the platform support page against CI and binary-safe output (needs a built driver)
target/carrot_test_driver check_docs               # check documentation links and the driver contract (needs a built driver)
target/carrot_test_driver check_skill              # check the agent skill's code blocks against the compiler (needs a built driver)
target/carrot_test_driver check_deps               # dependency, pin, and license audit (no compiler needed)
target/carrot_test_driver check_debug_info         # -g: DWARF, line table, and a gdb breakpoint when gdb is installed
target/carrot_test_driver check_codegen_opt        # drop-flag elimination, bounds-check elision, shared glue
target/carrot_test_driver check_build_flags        # --version, --strip's budget, --lto, and PGO
target/carrot_test_driver check_parallel           # parallel parsing and deterministic diagnostics
target/carrot_test_driver check_diagnostics        # check color, width, formats, error limits, and ordering (needs a built driver)
target/carrot_test_driver check_error_docs         # check the error-code reference and `carrot explain` (needs a built driver)
target/carrot_test_driver check_test_runner        # check `carrot test` attributes, parallelism, output, isolation, discovery
target/carrot_test_driver check_build_scripts      # check build-script caching, declared inputs, --emit-deps, and bindgen
target/carrot_test_driver check_check              # check `carrot check`: fixtures and goldens, the conformance suite, no codegen
```

CI runs every finished milestone in both profiles, so a milestone is done only when its folder passes in debug and
release. The release run skips tests marked `//@ debug-only`, and a debug run skips tests marked `//@ release-only`.
The `carrot test` features themselves (attributes,
`-j`, output capture, isolation, `-p`/`--workspace`) are checked black-box by `carrot_test_driver check_test_runner`, with
fixtures under `tests/runner/` that carry no `//@` directives and are therefore not conformance tests.

The compiler and runtime work of issue #421 is covered in two places. The observable runtime behavior has conformance
tests: `m02_basics/panic_backtrace.ct` (both profiles), `m02_basics/panic_backtrace_names.ct` (debug-only, Linux
and macOS),
`m02_basics/stack_overflow_aborts.ct`, and the existing flush tests
(`m02_basics/panic_flushes_stdout.ct`, `m09_stdlib/exit_code.ct`). The flags and code-generation effects have the
four scripts above: they read the `--emit-ir` text (drop flags, bounds checks, glue) and compare parallel and
sequential diagnostics. `CARROT_JOBS=1` forces sequential parsing for a comparison; the default is the machine's
parallelism. `carrot_test_driver check_parallel` also checks parallel code generation: the same executable with any `-j`, and
the code-generation-heavy milestones with `CARROT_CODEGEN_UNITS=8`, which splits every program into eight units.
`CARROT_CODEGEN_UNITS=8 target/carrot_test_driver` runs the whole suite that way.

`check_codegen_opt` measures safepoint loop versioning with 200 scans per sample. It warms both executables,
then alternates their order across seven pairs and compares their median times; the task-enabled program must
remain within 1.25 times the baseline. Both programs must produce the exact expected scan count on every run.
The longer, interleaved samples limit scheduling and CPU-frequency bias on shared CI runners.

The DNS TCP-fallback fixture (`s3_dns/fixtures/src/main.ct`) reserves TCP and UDP sockets on the same port
together, retrying up to 32 candidate ports on address-in-use or permission-denied errors (including reserved
Windows ports). Every run starts with an occupied TCP candidate to exercise the retry, then checks that the
reserved TCP and UDP ports match before testing the DNS response. Windows additionally exercises an occupied
UDP candidate; Unix UDP sockets permit address reuse. Retry candidates are scattered through the ephemeral
port range so sequential TCP allocation cannot keep selecting a block reserved for UDP. Other bind errors fail
immediately.

The runner finds the compiler driver in `CARROT`, then `target/{ci,debug,release}/carrot`, then `PATH`. See the
[README command overview](../README.md#everyday-commands) for `carrot build`, `carrot run`, and `carrot test`.
The runner expects the driver contract summarized at the top of `tests/driver/src/runner.ct`: diagnostics as
`path:LINE:COL: error[E0000]: message`, and a `test result: N passed, M failed` line plus `FAIL <name>` lines from
`carrot test`. If the real driver differs, change the section marked in that file. The exit code is 0 only when every
test passes. The runner runs tests in parallel by default; `-j N` sets the worker count, and results are printed in
the same order either way.

### All Python test scripts migrated (issue #1446)

Every `tests/check_*.py` black-box check, `tests/run_tests.py`, `tests/pkgcheck.py`, `tests/build_release.py`,
`tests/harness.py`, and every `tests/*/regenerate.py` fixture generator is now part of `carrot_test_driver`
(`tests/driver/src/`), with no `.py` files remaining under `tests/`:

- **Checks and conformance runner:** `carrot_test_driver` (`tests/driver/src/`) runs the conformance suite and
  all `check_*` commands directly in Carrot.
- **Release packager:** `carrot_test_driver build_release` (`tests/driver/src/build_release.ct`) builds,
  smoke-tests, packages, and checksums release archives.
- **Fixture generators:** `regen_tls`, `regen_uuid`, `regen_x509`, `gen_encoding_reference`, `gen_int_std`,
  `gen_atomic_std`, and the independent-oracle generators `regen_crypto`, `regen_bignum`, `regen_math`,
  `regen_compress`, `regen_archive` (which keep their external oracles as embedded snippets in
  `tests/driver/src/programs/*.txt` so expected values stay independent of the package under test).
- **Fuzzing:** `carrot_test_driver fuzz` drives the long fuzzing session for the scheduled CI job.

## Benchmarks

The compiler benchmarks are not part of the conformance run:

```
cargo bench -p carrot_bench                       # medians per stage and size
cargo bench -p carrot_bench -- --smoke            # the time budgets CI runs
cargo bench -p carrot_bench -- lex                # only cases whose name contains `lex`
cargo bench -p carrot_bench -- --save bench.txt   # record the medians as a baseline
cargo bench -p carrot_bench -- --baseline bench.txt   # compare; exit 1 when a case is over the threshold
target/carrot_test_driver bench_regression         # the advisory check CI runs
```

`crates/carrot_bench` generates its inputs, so a size is the only parameter of a measurement. A baseline is a
plain text file of `case<TAB>median nanoseconds` lines, and `--threshold` sets the percentage (default 25) a case
may get slower before `--baseline` reports it. CI keeps the baseline in `actions/cache`, keyed by the runner OS
and architecture, the pinned toolchain, and `Cargo.lock`, so only numbers from the same kind of machine are
compared; a push to main records a new baseline, and a pull request compares against the last main run on that
platform.

## Dependencies and licenses

[`dependencies.txt`](dependencies.txt) is the reviewed record of every external crate: one
`name<TAB>version<TAB>license<TAB>why` line per crate in `Cargo.lock`. `carrot_test_driver check_deps` fails when the
lockfile and the record disagree, when a crate has no checksum, when a direct requirement is not an exact
`=x.y.z` pin, or when a license is outside the permissive policy stated at the top of that file. It also
re-reads each crate's license and proves the lockfile is current with `cargo metadata --locked --offline`;
a missing registry cache makes that verification a note, unless `CARROT_DEPS_REQUIRE_METADATA=1` (which
every CI job sets, after `cargo build`). The policy and the review are
[`docs/dependencies.md`](../docs/dependencies.md).

## Error codes

The registry the tests use. The compiler adopts these numbers (or the tests are updated). Every code also has a
user-facing entry in [the error-code reference](../docs/error-codes.md), which `carrot_test_driver check_error_docs` checks
against this table and whose examples it compiles; `carrot explain <code>` prints the entry.

`E9000` is not a registry code: it means "not implemented in this compiler yet". Every remaining site is assigned
to a milestone in [`spec/e9000-audit.md`](../spec/e9000-audit.md), and `carrot_test_driver check_e9000` fails when a site is
unassigned, stale, or owned by a milestone that has shipped.

| Code | Meaning |
| --- | --- |
| E0001 | Syntax error (lexing or parsing); at edition 2027, a `mut` parameter, a `mut self` receiver, or a `mut` argument marker (`spec/reference-parameters.md`, BP1, BP3, BP4), and before it a `&self` or `&mut self` receiver |
| E0002 | Unknown name (variable, function, type, module, or imported item); a `break` or `continue` label that no enclosing loop has (`spec/grammar.md`, rule 8.9); at edition 2027, `own` (BP1) |
| E0003 | Type mismatch; at edition 2027, an argument not written as its parameter takes it: a plain place for `&T` or `&mut T`, a borrow of the other kind, or a `&x` for a `T` (BP3) |
| E0004 | Wrong number of arguments |
| E0005 | Assignment to an immutable binding, or mutation through a read-only parameter |
| E0006 | Non-exhaustive `match` (reported at the `match` line) |
| E0007 | A name is declared or imported more than once (type, interface, function, constant, test, type parameter, field, variant, member, or import); a loop label that repeats the label of an enclosing loop |
| E0008 | Literal out of range for its type |
| E0009 | A declaration depends on itself: a constant (also through the calls of its compile-time evaluation), a type alias, or a type that contains itself |
| E0010 | A second `..` in one pattern: a tuple, tuple-variant, or struct pattern (`spec/rest-patterns.md`, RP3) |
| E0011 | A `..` in a pattern that stands for no element or field, so it ignores nothing (RP4) |
| E0012 | In a struct pattern, a `..` before a field, or a field after a `..` (RP3) |
| E0013 | A second `..base` in one struct literal (`spec/struct-update.md`, SU1) |
| E0014 | `..base` in a struct literal followed by a field or a separator, so it is not the last item (SU1) |
| E0015 | `..base` on a struct-like enum variant: struct update is for structs only (SU7) |
| E0016 | A `..name` in a pattern that is not an array or slice pattern: a tuple has no rest binding (`spec/array-patterns.md`, AP6) |
| E0100 | Use of a moved or possibly moved value |
| E0101 | Move out of borrowed content (for example returning a read-only parameter by value) |
| E0103 | Partial move out of a type that implements `Drop` |
| E0104 | Value moved in a previous loop iteration |
| E0110 | Exclusivity violation in a call (a `mut` argument also reachable through another argument) |
| E0111 | Conflicting borrow (write, `&mut`, or move while a reference is still used later; a place a scoped task borrows stays borrowed until its scope body ends, and a mutable borrow in a task started in a loop conflicts with itself) |
| E0113 | Mutable use of an immutable place: a `mut` argument or `&mut` taken from an immutable binding |
| E0114 | Missing `mut` marker at the call site for a `mut` parameter |
| E0115 | `mut` marker on an argument whose parameter is not `mut` |
| E0120 | Reference or view stored in a struct field, enum variant, or collection |
| E0121 | Returned reference or view derives from more than one parameter (reported at the signature) |
| E0122 | Returned reference or view points to a local |
| E0123 | A view stored in a binding outlives the storage it borrows from (a temporary or a local of an inner block) |
| E0130 | Derive requirement not met (reported at the offending field or derive clause), or `Copy` written as an impl block instead of `: Copy` |
| E0131 | A `Drop` implementation that is not exactly one method named `drop` |
| E0140 | Interface implementation is missing a method (reported at the `impl` line) |
| E0141 | Interface bound or `requires` not satisfied, a generic body uses an operation its bounds do not provide, or a user type has no implementation of an operator or `Index`/`IndexMut` interface |
| E0142 | Orphan rule violation |
| E0143 | Two implementations of one interface for one generic type that apply to a common instance |
| E0144 | Interface implementation's associated type bindings are wrong: a missing binding, a name the interface does not declare, or a binding in a block with no interface |
| E0145 | An associated type projection that cannot be resolved: no interface declares that associated type, or more than one does and none is named |
| E0150 | Use of a `priv` item from another package |
| E0160 | `?` used in a function whose return type is not `Option` or `Result` |
| E0161 | Operation that requires `unsafe` used outside `unsafe` |
| E0162 | Type or convention not allowed in an `extern "C"` declaration (parameters and results are C-compatible scalars, function pointers, or repr(C) records; also invalid union storage or packed references) |
| E0163 | Invalid `extern` declaration: a runtime-reserved symbol, a generic function, or a signature that conflicts with an earlier declaration of the symbol |
| E0164 | Unsupported C representation or packing alignment |
| E0170 | Invalid test attribute: an unknown name, a repeated attribute, a value the attribute does not take, or `should_panic` with `should_fail` |
| E0171 | A closure whose captures or result would outlive the storage they borrow: a second-class closure used as an owned one, a closure returning a view, or a task of `Scope.spawn` that borrows a local of the scope body or is passed by name |
| E0172 | An invalid snapshot assertion: an inline snapshot `@"..."` anywhere but the second argument of `assert_snapshot`, or an `assert_snapshot` call that is not a value, an optional inline snapshot, and an optional `display:` given a `bool` literal |
| E0173 | An invalid `fuzz` block: a parameter list other than exactly one `[u8]` parameter, a result type, or two fuzz blocks of one package with the same name |
| E0180 | Type arguments given to a type that declares no type parameters |
| E0181 | Generic instantiation recursion limit reached: a generic type or function instantiates itself past the type-nesting limit or the instantiation budget |
| E0190 | Format specifier that is malformed or does not apply to the formatted value |
| E0191 | Placeholder naming an argument the call does not have |
| E0192 | Argument of a format call that the format string does not use |
| E0193 | Value in a placeholder whose type does not implement `Display` (`Debug` for `{:?}`) |
| E0194 | A format call with arguments whose format string is not a string literal |
| E0195 | An argument used by more than one placeholder of a format call that is neither a place nor `Copy`, so it cannot be evaluated once |
| E0200 | `any` or `impl` applied to something that is not an interface (a type, a type parameter, or a built-in bound such as `Copy`) |
| E0201 | `impl Interface` outside a parameter list and a return type (a local annotation, a field, an element, a bound, or an `extern` signature); a return type is reported too until #926 lands |
| E0202 | An interface that cannot be used as `any` because it is not object-safe |
| E0205 | The concrete type of an `impl Interface` return cannot be found: the body's returns depend on the function itself, or it never returns a value |
| E0210 | Invalid `error` declaration: a `from` variant that is not a tuple variant with exactly one field, `from` on a generic error enum, or a message placeholder that does not name a payload field |
| E0211 | Two conversions into one type take the same source type: two variants of one error enum, or two `From` or two `TryFrom` blocks |
| E0212 | An error conversion is missing: `?` between two error types with no `From` block, an implicit conversion into `AnyError` from a type that does not implement `Error`, or `.context` on a `Result` whose error type is not an error type |
| E0213 | Invalid default argument: a default before a required parameter, on a `mut` parameter, in an interface signature or an `extern` declaration, or depending on a type parameter |
| E0214 | Invalid named argument: a name no parameter has, a parameter named more than once, a positional argument after a named one, or a name on a callee that takes none |
| E0215 | Warning: an extension method is shadowed by a method of its receiver type; calls use the method |
| E0216 | Invalid extension method declaration: no `self` first parameter, or a receiver path with type arguments on a segment other than the type, or a `where` clause naming something that is not one of its type parameters |
| E0220 | Invalid compile-time construct: `break` or `continue` leaving an unrolled reflection loop (`for` over `Type.fields` or `Type.variants`), or a `static` named in a `const` initializer |
| E0221 | A `const` or default argument whose type cannot be materialized in the program (a `List`, `Map`, `Heap`, `any`, closure, reference, slice, C type, or iterator, or an aggregate holding one) |
| E0222 | Compile-time evaluation panicked |
| E0224 | An impure operation (output, files, the environment, processes, or C) during compile-time evaluation |
| E0225 | Compile-time evaluation exceeded its step budget or its call depth |
| E0226 | A `const assert` whose condition is false (spec/const-eval.md, CE13) |
| E0230 | Invalid reflection: `Type.fields` or `Type.variants` on a type that is not a struct, an enum, or a tuple (a number, `bool`, `str`, an array, ...), or `Type.len` on a type that is not an array |
| E0231 | A name the reflection members reserve (`name`, `size`, `align`, `fields`, `variants`, `kind`, `path`, `params`, `len`) used for an associated function or an enum variant |
| E0232 | Invalid computed name: in `x.{name}`, `Type.{name}(p)`, or `Type.{name} { ... }` the name is not a string literal, the `name` of a reflection loop variable, or a `str` const parameter; a `for` entry of a struct literal is not over a reflection list; or `item.Type` (or a variant's `fields`) is on something that is not the variable of an unrolled reflection loop |
| E0234 | An interface after a struct's or enum's name that the declaration cannot implement: it has a method with no default body (`Drop`, `From`, `Display`, ...) |
| E0235 | Invalid annotation declaration: an unknown target in `on`, a non-annotation or self-reference in `requires`/`conflicts`, a `requires` cycle, or a field type that is not a scalar, `str`, enum without payloads, or array/`Option` of those |
| E0236 | Invalid annotation use or query: an unknown annotation (or ordinary type) in `#[Name]`, an annotation on a position its `on` list excludes, an annotation written twice on one declaration, or `has<A>`/`get<A>` where `A` is not an annotation |
| E0237 | Annotation rule violated: an annotation written without one it `requires`, or two annotations written together that `conflicts` forbids |
| E0240 | `embed` could not read its file: it is missing, unreadable, or (for `str`) not valid UTF-8 text |
| E0241 | Invalid `embed` use: the path is not a string literal, is absolute, or has `..`, or the expected `[u8; N]` is not the file's length |
| E0250 | Invalid const generic declaration or argument: a type where a value is expected or the other way round, a const parameter of a type that is not an integer, `bool`, `char`, or `str`, a value that does not fit, a local variable as an argument, or a `where` predicate on a function with no const parameters or on a method |
| E0251 | A const expression (an array length or const argument) that cannot be computed: an unknown name, overflow, a division by zero, a length out of range, or an operator on a string |
| E0252 | A const generic argument that cannot be inferred from the call |
| E0253 | A `where` predicate of a generic function is false for the arguments of a call |
| E0260 | Invalid build configuration: a dependency has a `build.ct` that the entry package's `[build] allow` list does not name, or the list names a package that is not a dependency |
| E0261 | A build script failed: it did not compile, could not be run, or ended with a non-zero status |
| E0262 | Invalid generated modules: a generated path is not a module name, a generated module repeats a source module's name, or the output directory cannot be read |
| E0263 | A declaration `carrot bindgen --export` cannot put in a C header: a name C reserves, two C names that collide, a generic struct, a struct held by value that is not `repr(C)`, or a field that is not a C identifier |
| E0264 | Rust interop failed: an invalid `[rust]` table, a `[rust.crates]` path with no crate, a toolchain that is not the pinned one, a `cargo` or rustdoc failure, or a shim that did not build (including a failed layout check) |
| E0265 | Invalid library configuration: a `[lib]` key or `kind` that is not known or not a string, a `c-header` that is not a relative path or that a `source` library has, or a static or shared library with a `src/main.ct` (spec/library.md, LB1 and LB4) |
| E0270 | An allocator-aware container whose allocator type does not implement `Allocator` |
| E0271 | Invalid default type parameter: a parameter without a default after one with a default, a const parameter's default, or a default on a declaration that takes none (a function, an interface, or a type alias) |
| E0272 | A container with a stored allocator created with `new`, `from_iter`, or `from`, which have no allocator value to store; it is made with `new_in` |
| E0280 | A value that is not `Send` (or not `Sync`) given to something that needs it: a task or thread whose closure moves or borrows one, a `Channel<T>` of one, or a call whose type argument misses a `Send` or `Sync` bound. The message names the field or capture that makes it so |
| E0281 | An invalid `Send` or `Sync` implementation: one not written `unsafe`, an `unsafe` block for an interface other than `Send`, `Sync`, `Iterator`, or `DoubleEndedIterator`, or one that gives a method |
| E0290 | An invalid `blocking` marker: on a declaration that is not an `extern "C"` function, on a variadic declaration, or two declarations of one C symbol that disagree about it |
| E0291 | An invalid serialization derive annotation: an unknown `rename_all` / `rename_all_fields` case convention, duplicate serialized or deserialized field/variant names after renaming or aliasing, `#[transparent]` on a struct without exactly one non-skipped field, conflicting enum representation annotations (`#[tag]` with `#[untagged]`, `#[content]` without `#[tag]`), `#[other]` on a non-unit variant or repeated, or an empty function/type path |
| E0300 | A `#!` shebang line anywhere but the first line of a file |
| E0301 | Warning: a form the package's edition deprecates and the next edition removes; the fix writes the replacement (`spec/fix.md`, FX11). In the edition that removes the form, a use is E0002 with the same fix |
| E0302 | A `static` or `static mut` declaration in a function body; a static is a module item (`spec/globals.md`, GL1) |
| E0303 | A `static` whose type is not plain data: it owns memory, or has a destructor, so it would have to be dropped (`spec/globals.md`, GL2) |
| E0304 | A borrow of a `static mut`, shared, mutable, or a method's `self`: no reference may alias it (`spec/globals.md`, GL4) |
| E0305 | A bare `Some`, `None`, `Ok`, or `Err`, as an expression, a call, a function value, or a pattern: `Option` and `Result` are enums whose variants are written `Option.Some(x)` or `.Some(x)` (`spec/target-typing.md`, TT15) |
| E0306 | A test-mode assertion (or a call returning `Result<(), AssertError>`) whose `Result` is discarded without `?`, `match`, `.unwrap()`, or `let _ = ...` (`spec/errors.md`, ERR9) |
| E0310 | A reachable native task, thread, channel or scheduler operation on WebAssembly (WA6) |
| E0311 | A reachable native socket or networking operation on WebAssembly (WA6) |
| E0312 | A reachable child-process or pipe operation on WebAssembly, where only exiting the current program is supported (WA6) |
| E0313 | A reachable native dynamic-library, terminal or memory-map operation on WebAssembly (WA6) |
| E0314 | A native C ABI declaration, call, or library linkage on WebAssembly (WA6) |
| E0315 | An OS file, environment, console input or synchronous sleep operation on browser WebAssembly (WB6) |

Target-typed initializers (`spec/target-typing.md`, TT12) add no code: their errors are E0001, E0002, and E0003, which
are registered above.

### Codes without a compile-fail test

Every code in the registry above needs a `//~` marker in at least one conformance test. A code that cannot be
witnessed by a compile-fail test (for example, a rule only a passing test can show) is listed here with the reason;
`carrot_test_driver check_tests` fails when a registered code is in neither place, and when a row
here names an unknown code, a code that already has a test, or no reason.

| Code | Why it has no compile-fail test |
| --- | --- |
| E0215 | A warning, so compilation continues. `m18_extension/shadowed_method.ct`, `shadowed_builtin_method.ct`, and `shadowed_interface_method.ct` assert it with `//@ stderr: warning[E0215]`. |
| E0263 | Reported by `carrot bindgen --export`, which checks a package after the compiler is done; the conformance runner only builds and runs programs. `carrot_test_driver check_bindgen` runs the fixture in `tests/bindgen/export_invalid` and checks every report. |
| E0265 | Reported by `carrot build` and `carrot check` from the package's manifest, before any source is checked for a library (spec/library.md, LB1 and LB4). The conformance runner builds programs, not library packages. `carrot_test_driver check_library` runs the fixtures in `tests/library/with_main` and the invalid manifests and checks every report. |
| E0301 | A warning, so compilation continues. `m24_stdlib/unimplemented_deprecated` asserts it with `//@ stderr: warning[E0301]`, and `carrot_test_driver check_fix` migrates a package that uses the deprecated form. At edition 2026 it is also the deprecation of the parameter and receiver conventions and of the call sites edition 2027 changes (`edition2027/deprecated_2026`, `edition2027/deprecated_2026_receivers`, `tests/fix/migrate_2027`). |

### Codes with suggestions

The diagnostics that carry a suggestion (`spec/fix.md`, FX1 and FX12), and what it does. Every code here needs at
least one `//@ suggest:` test, and every code in a `//@ suggest:` directive must be here; `carrot_test_driver check_tests`
checks both. A machine-applicable suggestion is one `carrot fix` applies on its own.

| Code | Suggestion | Applicability | Tests |
| --- | --- | --- | --- |
| E0001 | At edition 2027, a `mut` argument marker becomes `&mut` (or is deleted where the parameter takes a value), and a `mut` parameter or `mut self` becomes `&mut T` or `&mut self` | machine-applicable | `edition2027/call_site_errors`, `edition2027/convention_errors` |
| E0002 | The one name in scope a misspelled name is close to; the one `use` that imports an unknown name from another module of the package; and for a function an edition removed, its replacement | machine-applicable | `m03_typecheck/suggest_misspelled_name.ct`, `suggest_misspelled_function.ct`, `m08_modules/suggest_missing_import`, `m24_stdlib/edition_2026_removes_unimplemented` |
| E0002 | At edition 2027, deleting `own` | machine-applicable | `edition2027/convention_errors` |
| E0003 | Removing the parentheses from a call of a constant that takes no arguments (`target.os()` to `target.os`, issue #398) | machine-applicable | `m20_const/suggest_target_fact_call.ct` |
| E0003 | At edition 2027, the `&` or `&mut` an argument is missing, the borrow of the right kind in place of the wrong one, or removing the `&` from an argument for a parameter that takes a value (BP3) | machine-applicable | `edition2027/call_site_errors` |
| E0003 | Dereference a cloned shared reference before cloning when the exact owned referent type is expected and implements `Clone` | maybe-incorrect | `edition2027/ref_clone_mismatch` |
| E0005 | `mut` on the binding an assignment writes | machine-applicable | `m06_conventions/suggest_mut_on_assigned_binding.ct` |
| E0100 | `.clone()` at the move, when the moved value's type is `Clone` | maybe-incorrect | `m05_ownership/suggest_clone_before_move.ct` |
| E0113 | `mut` on the binding a `mut` argument or `&mut` borrows | machine-applicable | `m06_conventions/suggest_mut_on_borrowed_binding`, `edition2027/exclusive_args` |
| E0114 | the missing `mut` marker at the call | machine-applicable | `m06_conventions/suggest_mut_marker` |
| E0115 | removing a `mut` marker the parameter does not take | machine-applicable | `m06_conventions/suggest_remove_mut_marker` |
| E0301 | the replacement of a deprecated form | machine-applicable | `m24_stdlib/unimplemented_deprecated`, `edition2027/deprecated_2026` |
| E0305 | `Option.` or `Result.` before a bare `Some`, `None`, `Ok`, or `Err` | machine-applicable | `target_typing/bare_prelude_names.ct` |
| E0306 | `?` after a discarded test-mode assertion (or `Result<(), AssertError>` call) | machine-applicable | `m10_test_runner/assert_discarded_result.ct` |

## Decisions the tests encode

These were the 16 open assumptions of the original suite. Issue #21 settled them in sub-issues #22-#40: each is now a
language decision recorded in `spec/`, and the tests below (and the decision tests in the next section) are its
executable form. The design document leaves them open; where a rule says "deviation", stage 0 deliberately differs.

1. **Call sites.** At edition 2027, the default (decision 41), a call writes what the parameter takes: `f(x)` for
   `x: T`, which moves (or copies) the value, `f(&x)` for `x: &T`, and `f(&mut x)` for `x: &mut T`; any other form
   is E0003 with the borrow that fits (`spec/reference-parameters.md`, BP3). A receiver takes no marker. Before 2027
   (a package that names `edition = "2024"` or `"2026"`), a named `mut` parameter is passed with a `mut` marker
   (`push(mut list, 1)`); a missing marker is E0114 and a marker on a non-`mut` (including `own`) parameter is E0115.
   An `own` parameter is passed plainly and moves the value. A read-only parameter is passed plainly and borrows. A
   `mut self` receiver takes no marker (a marker there is a syntax error, E0001). `spec/grammar.md` 8.4,
   `spec/memory-rules.md` CV2-CV4.
2. **One implicit coercion.** A `String` passed where `str` is expected is borrowed as a `str` and stays usable.
   This is the only implicit conversion, and it applies at every position that has a `str` type (call arguments,
   `Option.Some`/`Result.Ok`/`Result.Err` payloads, `assert_eq`, `mem.replace`, a `let` annotation, assignment, `return` and a function's
   tail, an array or tuple element, and a struct-literal field of a generic struct instantiated with `str`); it does
   not look inside another type (`Option<String>` is not `Option<str>`). A comparison borrows the `String` operand
   as before. There are no `&mut T`-to-`&T`, `&T`-to-`&mut T`, `&String`-to-`str`, or user-defined conversions.
   `spec/memory-rules.md` IC1.
3. **Views are copyable.** `str`, `[T]`, `&T`, and `CPtr<T>` can be used many times without a derive. `&mut T` cannot
   be copied: assigning it moves it (E0100), while passing it to `&mut` or dereferencing reborrows it.
   `spec/memory-rules.md` RF4.
4. **String literals are static views.** A function may return a literal as `str` whatever its parameters are, in a
   tail expression, `return`, block, `if` branch, or `match` arm. A `str` constant whose value is a literal is static
   too. Any other returned view or reference must derive from exactly one parameter.
   `spec/memory-rules.md` RT1-RT4.
5. **Pattern bindings** from a borrowed scrutinee are read-only places usable like plain values (no explicit `&`):
   assigning to one is E0005 and moving out of one is E0101. `*h` dereferences a `Heap<T>`; on an owned `Heap<T>`,
   `*h` moves the whole pointee out and frees the allocation, and a field of the pointee (`(*h).a`) is a tracked
   partial move (issue #58). `spec/memory-rules.md` MV6, MV8.
6. **Loops.** `for x in list` (and arrays and slices) borrows the collection for the whole loop, so it is still usable
   afterwards, and gives a read-only element place usable like a value. Maps use `for (k, v) in map` (also a borrow).
   `for c in s.chars()`. Mutating the collection in the body is E0111. Ranges are ordinary values of
   `Range<T>`/`RangeInclusive<T>` (issue #53), iterated by `for i in r` without borrowing `r`.
   `spec/memory-rules.md` IT1-IT3. `for x in mut xs` (issue #709) borrows exclusively and yields `&mut T`;
   `spec/memory-rules.md` IT15.
7. **Library names and signatures.** The surface is written down with signatures in `spec/stdlib.md`: numeric
   methods, `String` and `str` methods and slicing, `List`, `Map`, `Heap`, `Option`/`Result`, file, process, and
   environment functions, the C bridge names, and `unreachable()`. Unknown names are E0002 and wrong arities E0004.
8. **`main`** takes no parameters and returns unit in stage 0; either violation is E0003. Stage 1's
   `fn main(): Result<...>` (m16) prints the returned error chain to stderr and exits non-zero.
   `spec/stage0-subset.md`, `spec/stage1-subset.md`.
9. **Panics** print the message, file, line, and column to stderr, flush stdout first, and abort with a non-zero
   status; no drops run. `spec/memory-rules.md` DR10.
10. **File I/O is binary-safe** on Windows (no newline translation) and treats text as UTF-8 bytes without
    normalization. `spec/stdlib.md`.
11. **`Drop`** is `Type: Drop { fn drop(mut self) { ... } }` and nothing else: `mut self` and a unit return are
    required (E0003), and `Drop` cannot be derived (E0234) or combined with `Copy` (E0130).
    `spec/grammar.md`, `spec/memory-rules.md` DR8.
12. **Integer literals** have no suffixes (E0001 if one is written). Their type comes from context, else the other
    operand of a binary operator, else `i32` (`f64` for floats). `/` and `%` truncate toward zero.
    `spec/grammar.md`, `spec/stage0-subset.md`.
13. **Syntax shape.** Struct fields and enum variants may be separated by a comma or a line break; the tests and the
    recommended style put one per line, and the parser accepts both. Struct literals use commas. Items need no
    separators. `spec/grammar.md` "Declaration layout".
14. **Temporaries** are dropped in reverse creation order at the end of the statement that created them, and reading a
    field of a temporary does not extend its life. A block's tail-expression temporaries drop before its locals.
    `spec/memory-rules.md` DR5.
15. **Derives** provide `hash(self): u64` (FNV-1a, exact values pinned), a static `default()` for structs, and the
    documented `Eq`/`Ord` field and variant orders. `spec/derives.md`. Collections compare by their elements in
    order (issue #928): `List<T>` has `==` when `T` does, like `Map` and `Set`, `PriorityHeap` derives `Eq` over its
    list, and `Deque` implements `Eq` in `std`. `List` keeps its `Hash`, which agrees with its `==`. `Eq`/`Ord` are one name for the derive and
    the interface (issue #918; the former `PartialEq`/`PartialOrd` are gone): `Ord` implies `Eq` in the derive and in the
    bound, and an `Eq`/`Ord` block on a type that derives the same one is E0007.
16. **Exclusivity works on places.** A place is a local or parameter followed by struct fields (`p.a`, `o.inner.b`).
    Different places do not overlap, so `swap_vals(mut p.a, mut p.b)` is allowed. A place never continues through
    indexing, a `Heap` dereference, a reference dereference, or a method call, so `xs[0].a` and `xs[1].a` are one
    place and are rejected (E0110), as is a whole value together with one of its fields.
    `spec/memory-rules.md` EX1-EX3.

## Stage 1 decisions

These extend the list above; they are settled in `spec/` and witnessed by the stage 1 tests.

17. **Closures.** A closure is `|a, b| expr` and has one of the compiler-known interface types `Fn(A, B): R`,
    `FnMut(A, B): R`, or `FnOnce(A, B): R`. It captures whole variables: by borrow when used in place, by move when
    an owned closure type is expected (a written annotation, field, return, or closure-interface parameter). A
    closure with a borrow capture is second-class and cannot escape; its captures are loans held until the closure's
    last use. Its kind follows the body: `FnOnce` if it moves a captured value out, `FnMut` if it mutates one, else
    `Fn`; a value may be used at a lower capability (`Fn` as `FnMut` as `FnOnce`). Calling borrows `Fn` shared,
    `FnMut` exclusively, and moves `FnOnce`. The representation is a boxed capture record behind a code pointer, so
    closure values are never `Copy`, `Clone`, or derived. A non-generic function, a built-in function, or a tuple variant
    constructor such as `Msg.Edit` or `Option.Some` becomes a captureless `Fn` closure when the context expects one. The
    expected closure type fixes its type arguments (CL11). `Type.name` of a non-generic struct or enum is a function
    value too, its receiver the first parameter, and `local.name` read without a call is the closure
    `|args| local.name(args)` (CL11, method values).
    `spec/grammar.md` section 4, `spec/memory-rules.md` CL1-CL11, `tests/m12_closures/`.

18. **Iteration.** `std` declares `interface Iterator<T> { fn next(mut self): Option<T> }` and the marker
    `interface Iterable<T> { }`. The compiler knows the protocol for arrays, slices, `List`, `Map`, and
    ranges: `iter()` borrows and yields `T` when it is `Copy` and `&T` otherwise (a map yields `(&K, &V)`), while
    `into_iter()` consumes and yields owned items (a map yields `(K, V)`). `for` over a user type uses `iter()` when
    the type is `Iterable<T>` and the iterator value directly when it is an `Iterator<T>`; a type that is both is
    iterated through `iter()`, because `for` borrows its source. The loop lowers to `let mut __iter = e; loop { match
    __iter.next() { .Some(pattern) => body, .None => break } }`, keeps the stage 0 binding/drop/`break` semantics, and
    requires the pattern to match every item. The lazy adapters (`map`, `filter`, `take`, `skip`, `fold`, `count`,
    `any`, `all`, `find`, `to_list`) are default methods that allocate nothing, and the eager `List` methods borrow
    the list and return owned results. A chain is second-class and may not be stored (E0120) or kept past a
    temporary's statement (E0123). `spec/iterators.md` IT4-IT12, `tests/m13_iterators/`.
19. **Formatting is checked and lowered at compile time.** A string literal's `{...}` placeholders are part of the
    type-checked program: `{expr}` holds an expression evaluated where the string is, `{}` and `{n}` name the
    arguments of the enclosing `format`/`print`/`println`/`eprint`/`eprintln` call, and `{{`/`}}` are literal
    braces. The checker reports a missing argument (E0191), an unused one (E0192), a value that does not implement
    `Display`/`Debug` (E0193), a specifier that does not apply (E0190), and a call with arguments whose format
    string is not a literal (E0194); the compiler then lowers the string to `Formatter` calls, so no format string
    is parsed at run time. An argument used by two placeholders is evaluated once (a place by borrowing, a `Copy`
    value by copying), and one that is neither a place nor `Copy` is E0195. A literal with a placeholder is a
    `String` and one without is a `str` (issue #923; `spec/format.md` FM1). `Display` and `Debug` are ordinary `std` interfaces implemented by the compiler for the
    built-in types and by an impl block (or `struct T: Debug`) for a user type. A one-argument output call takes no
    format string, so stage 0 calls are unchanged. `spec/format.md` FM1-FM10, `tests/m14_format/`.
20. **Existential types.** `any Interface` is an owned two-word heap box `{data, vtable}`; a concrete value is boxed
    implicitly wherever an expected type is known (an annotation, an argument, a return, a field, an element, a
    `Option.Some`/`Result.Ok`/`Result.Err` payload, a match arm). `any I` satisfies `I` and every interface `I requires` and converts to `any J` for each such `J`, is never
    `Copy`, `Clone`, `Eq`, `Ord`, `Hash`, or `Default`, and calls `I`'s methods through the vtable (so `any Display`
    prints through it). It is allowed only for an object-safe `I`: no generic method, no method without a `self`
    receiver, no `own self`, no `Self` outside the receiver, no view return, and object-safe `requires` interfaces
    (E0202). `impl Interface` is accepted in a parameter list and as a return type (E0201 anywhere else; the compiler reports a
    return type as E0201 until #926) and is sugar for one hidden generic parameter with the interface as its bound. `x.is<T>(): bool` and `x.downcast<T>(): Option<T>` are
    compiler-known on `any I`, written with member type arguments; the downcast consumes the box. The boxed type
    must implement the interface (E0141) and be first-class (E0120). A primitive's or built-in container's
    compiler-provided `Display`/`Debug` implementation is boxable: its vtable entry is a generated thunk (AN14);
    E0204 is retired. A `match` on an `any I` has type arms `name: T` and requires a catch-all (AN15; E0006 without one).
    `spec/existentials.md` AN1-AN15, `tests/m15_any/`.

21. **Errors.** `error enum` is an ordinary enum plus generated impls: `Display` from each variant's message
    template (whose placeholders name payload fields), `Error` (the std marker interface, which requires
    `Display`), and one `From<Source>` per `from` variant (a tuple variant with exactly one field). `Result<T>`
    is `Result<T, AnyError>`, where `std.AnyError` is an owned box (`any Error`) plus the recorded trace frames. An
    error type is boxed implicitly wherever `AnyError` is expected; `?` converts through `from` or into the dynamic
    error; `.context("...")` wraps the source and keeps the chain; `is`/`downcast` inspect the box. Debug builds
    record creation and propagation frames; release builds record none. `fn main(): Result<T>` prints an `Result.Err`
    with `Display` to stderr and exits 1. In a `carrot test` build, `assert`/`assert_eq` return a typed
    `AssertError` carrying the call text, the values, and the location, and the test binary prints it when the
    test fails.
    `spec/errors.md` ERR1-ERR10, `tests/m16_errors/`.

22. **Default and named arguments.** A parameter written `name: Type = expr` may be omitted at the call site. A
    default is a compile-time constant expression checked and evaluated once at the declaration with the same rules
    as `const` (parameters, `self`, and locals are not in scope; any pure expression of a materializable type is
    accepted, E0221 if not materializable, E0222/E0224/E0225 on compile-time panic/impurity/budget), it cannot
    depend on a type parameter, and only trailing parameters may have one; a `mut` parameter, an interface method
    signature, and an `extern` declaration cannot declare one (E0213). A call may write `name: value` for any
    function, method, interface method, associated function, or generic function/method; positional arguments fill
    the leading parameters and may not follow a named one, an unknown or repeated name is E0214, and a missing
    required argument is E0004. Built-in functions and methods, constructors, closure values, and `extern`
    declarations take no named arguments. Every written argument is evaluated left to right in source order, after
    any method receiver; omitted defaults are compile-time constants with no side effects.
    `spec/arguments.md` AG1-AG7, `tests/m17_arguments/`.

23. **Extension methods.** `fn Type.name(self, ...)` at module scope declares a method on any type name in scope,
    local, imported, or built-in; the receiver's type arguments declare its type parameters (`fn List<T>.sum(self)`),
    and a `<...>` after the method name adds method-level ones. `self` must be first, and `mut self`/`own self`
    follow the method conventions. An extension is visible in its declaring module and in modules that import it by
    name (`use text.shout`, `use text.{shout}`), and `use text` brings every extension the module declares or
    re-exports (only a package's root module re-exports, with a `use` that is not `priv use`); `use text.shout as
    yell` brings one under another method name. Other modules' imports are not re-exported, and `priv` is package-private (E0150, and a `priv` extension of another package is not brought by
    a module import). `x.f()` tries the type's methods first (inherent and interface, and the methods the compiler
    provides for built-in types) and a visible extension last; a same-named extension always loses and gets E0215
    at its declaration. Two different extension declarations under one method name in one module are E0007 at the
    `use`; an extension without `self`, a malformed receiver path, and a `where` naming a non-parameter are E0216.
    An extension has an associated form, `Type.name(recv, args)`, reached only when `Type` has no function of that
    name, with the receiver as the first argument and no marker on it (EX9). `spec/extensions.md` EX1-EX9,
    `tests/m18_extension/`.

24. **Operator overloading and `Index`.** The operator interfaces are the ordinary `std` interfaces `Add`, `Sub`,
    `Mul`, `Div`, `Rem`, `BitAnd`, `BitOr`, `BitXor`, `Neg`, `Not`, `Eq`, `Ord`, `Index<T>`, and
    `IndexMut<T>` in `std.ops`, visible through the prelude. Both operands of an operator have the same type, and a
    type implements each interface at most once. The stage 0 built-in rule and a derived `Eq`/`Ord` are always tried
    first (a derive is the type's own `Eq`/`Ord` implementation, so a block of the same interface next to it is E0007, issue #918); a
    user struct or enum then uses its interface implementation, and a type parameter its bounds. Comparisons
    use the `Eq`/`Ord` interfaces, which the derives implement. `Index<T>`/`IndexMut<T>` name the element type, take a `usize`, and return `&T`/`&mut T`, so
    `x[i]` is a place; a write (assignment, `&mut x[i]`, `mut x[i]`, or an index inside a written place) selects
    `index_mut` and needs a mutable receiver. A literal never adopts a user type, so `v + 1` is E0003. A missing
    operator or index implementation is E0141, `index_mut` through an immutable place is E0113, and moving a
    non-`Copy` element out is E0101. The shifts are not overloadable, and `&&`, `||`, and `=` remain non-overloadable.
    Compound assignment on a user type takes its operator from the interface (issue #277, CA5; decision 35).
    `spec/operators.md` OP1-OP14, `tests/m19_operators/`. OP14 (issue #936) is the one built-in mixed-type pair: `String + str`
    and the comparisons between a `String` and a `str` (either order); every other pair stays same-type.

25. **Constant evaluation.** The constant-evaluation engine interprets the checked typed tree; there is no MIR (issue
    #158, #159 not chosen). It runs after the memory checks and before code generation, in its own crate
    (`carrot_interp`), and behaves like compiled code of the same profile (overflow panics in debug and wraps in
    release). A `const` initializer is any materializable expression (scalars, `str`, `String`, and tuples, arrays,
    structs, enums, `Option`, `Result`, and ranges of those; E0221), evaluated once in declaration order; a cycle
    through calls is E0009. An `if` whose condition is built only from literals, `const` items, operators, enum
    variant paths, and the constants of the `target`, `build`, and `features` modules keeps only the taken branch in the
    generated code (both branches are still checked). Evaluation is pure (E0224 for output, files, the environment, processes, and C), panics
    are E0222, and each evaluation has a budget of 10,000,000 steps (`--const-steps N`), a call depth of 512, and
    E0225 beyond either limit. Conditional compilation asks generated constants, never a function or an attribute
    (issue #398): `target.os`, `target.arch`, and the other `target` facts name the compilation target, `build.profile`
    (a `Profile` enum) and `build.profile_name` the profile, `build.debug` its `debug-assertions`, and `features.<name>` an enabled feature (CE4a). The `comptime`
    expressions, parameters, `comptime if`/`for`, and `comptime assert` this decision first listed were removed (E0223
    is retired); a macro system is planned. `const assert(cond, "message")`, at module level or in a body, is a
    compile-time assertion on the same engine (issue #1206): a false condition is E0226, and in a generic body it is
    evaluated per instance. `spec/const-eval.md` CE1-CE13, `tests/m20_const/`.

26. **Reflection and user derives.** Reflection is compile-time members of every type: `Type.name` and `.path`
    (`str`), `.size`, `.align`, and `.len` (`usize`), `.kind` (`TypeKind`), `.fields` (an array of the standard
    library's `FieldInfo`, with offsets, visibility, and doc comments), `.variants` (an array of `VariantInfo`),
    `.params` (`ParamInfo`), and the type-valued `T.Element` and `item.Type` (issues #1209, #1213). A struct has no
    variants and an enum no fields (both empty arrays), a tuple's elements are its fields, any other type has
    neither (E0230), and a function without `self` or a variant with a member's name is E0231. A condition on facts
    the checker knows (`kind`, `implements<T, I>()`, loop-variable members) keeps only the branch it selects, which
    alone is checked (RFL11-RFL12).
    `for item in Type.fields` (or `.variants`) is unrolled while the body is checked (the iterable is literally
    `Type.fields` or `Type.variants`), with `item.name`,
    `item.type_name`, `item.index`, `item.arity` as literals. `x.{name}` is a field access whose name is a string
    literal or `item.name` (E0232 otherwise). A struct literal's entry `for f in Type.fields { .{f.name}: value }`
    stands for one field per item, `Type.{v.name} { ... }` builds a variant named while compiling, and the pattern
    `Type.{v.name}(p)` binds its payload for `p.{f.name}` (RFL13-RFL14, issues #1210, #1211). Interfaces whose
    methods all have default bodies (and default associated constants, `const N: usize = Self.fields.len()`, read as
    `Type.N`, `spec/associated-types.md` AT8) can be derived directly via `struct T: Name` (with `where P: Name` on
    each type parameter), and reflection in those default bodies sees each implementing type. `E0233` is retired.
    `spec/reflection.md`, `tests/m21_reflect/`.

27. **Const generics and `embed`.** `const N: usize` (an integer, `bool`, `char`, or `str` type) is a generic
    parameter of a struct, enum, or function; its argument is a literal, a name, or `{ expr }`. A generic function's
    `where` clause may test its const parameters with `bool` predicates, evaluated at compile time for each call's
    instance (E0253 when false, E0222 when they panic). A const argument is a value in
    `Ty::Const`, so instances, inference, and keys work as for types. Array lengths (`[T; R * C]`, `[0; N]`) are
    const expressions over numbers, const parameters, and constants (E0250 for a type/value mix-up, E0251 when the
    expression cannot be computed, E0252 for an argument nothing determines). `embed("path")` is the contents of a
    file read at compile time, as `str`, with the expected type `[u8; N]` as bytes of that length, or with the
    expected type `[u8]` as a static byte view with no length written (`embed_slice`; RT4). The file is a build input
    (`--emit-deps`), a missing one is E0240 and a bad path or length E0241. `spec/const-generics.md` CG1-CG11,
    `spec/const-eval.md` CE12, `tests/m21_reflect/`.

28. **Generic aliases, impls for specific instances, and built-in interfaces on generic types.** `type Pair<T> =
    (T, T)` is a template expanded where it is used; an alias is the aliased type, so an `impl` block may be written
    through one (`spec/type-aliases.md` AL1-AL6). The arguments of an impl block are a pattern: every name
    in them that is not a type stands for what it matches (`Stack<i32>`, `Pair<i32, B>`, `Holder<List<T>>`), and
    the impl covers the instances it matches. The later of two overlapping impls of one interface is E0143;
    two methods of one name on one instance are E0007. `Drop` on a generic type covers every instance, so its
    header has no concrete arguments and no `where` clause (E0131). A derive on a generic type holds for the
    instances whose parts allow it; `Eq`, `Ord`, `Clone`, `Default`, `Hash`, and `Debug` can also be written by hand
    (with E0007 if also derived), while `Copy` is derive-only (E0130, issue #1191).
    `spec/impls.md` IM1-IM9, `tests/m21_reflect/`.

29. **Build scripts.** `build.ct` sits next to `carrot.toml` and is compiled and run by the driver before the
    package's sources are read. The package's own script is trusted; a dependency's script runs only when the
    **entry package's** manifest names it in `[build] allow`, because running a script is arbitrary code execution
    (E0260 otherwise, and for an allow entry that names no dependency). The script is an ordinary Carrot program
    compiled in the build's profile and run with the package directory as its working directory and `argv[1]`,
    the output directory as `argv[2]`, and the driver's own directory first on `PATH`. Its stdout and stderr go to
    the compiler's stderr. The output directory is `<package>/target/carrot/<profile>`; the driver clears its `src/`
    before a run, and every `.ct` file under it becomes a module of the package under its path relative to `src/`
    (E0262 when it repeats a source module). A script failure is E0261 at the entry package's first source line. The
    driver reruns the script only when the script, the manifest, the compiler binary, or an input changed; the
    inputs are the files the script lists in `<out>/inputs` plus the files its `embed` calls read, and the cache key
    records their contents per package and profile. `carrot bindgen <header> --out <file>` is the minimal C
    declaration generator a script may invoke: functions as `extern "C"`, `repr(C)` structs, typedefs, enums and
    object-like `#define`s. `spec/build-scripts.md` BS1-BS8, `tests/m22_build/`.

30. **Allocators, arenas, and `Shared`.** The allocator is an ordinary value and an ordinary generic parameter:
    `std.alloc.Allocator` has `allocate`, `reallocate`, and `deallocate` (all `mut self`), and
    `List<T, A = Global>`, `Map<K, V, A = Global>`, and `Heap<T, A = Global>` take it as their last type
    argument. `Global` is zero-sized and stored nowhere, so the stage 0 spellings and layouts are unchanged;
    any other allocator (`Arena`) is stored in the container as a field the container owns. A container with a
    stored allocator is made with `new_in`, which moves the allocator value in; `new` exists only for `Global`,
    and using it where an allocator would have to be stored is E0272; an allocator argument or value that does
    not implement `Allocator` is E0270. A type may give its trailing type parameters defaults
    (`struct Buffer<A: Allocator = Global>`), resolved where the type is declared; a non-trailing default, a
    const parameter's default, and a default on a function, interface, or alias are E0271. An inherent or
    `Drop` impl written with no arguments covers every instance, defaults included. `Arena` is a first-class
    bump allocator with 4096-byte blocks, `bytes_allocated`, and `reset`; dropping it frees every block, and it
    is not second-class, because every safe way to get an arena-backed buffer makes the container own the
    arena. Dropping a container frees its buffer through its allocator and then drops the allocator; cloning
    requires the allocator to be `Clone` and allocates the copy through the cloned value; owning iterators
    carry the allocator. A container asks its allocator for the stored value's alignment, from 1 to 16 (`u128`
    storage is requested at 16), and `Arena` pads its bump pointer to it. `Shared<T>` is a non-atomic reference-counted cell `{count, value}` from `Global`:
    `.clone()` shares it, `.get()` reads it, `.strong_count()` counts, the last owner drops the value and frees
    the cell; it is `Clone` for every `T` and never `Copy`, and stage 2 makes the count atomic and adds `Send`.
    A `carrot test` build uses a checking allocator with a 48-byte header: a double free panics, and an
    allocation still live when an otherwise passing test returns is reported (`test leak: ...`,
    `allocated at path:line:column`) and fails that test. At compile time containers are modeled, `Shared` is a
    transient model of its value, and explicit allocation is impure (E0224).
    `spec/allocators.md` AL1-AL10, `tests/m23_allocators/`, `tests/runner/leaks/`.

31. **Derived interfaces follow the name.** A struct, enum, or error enum lists the interfaces it implements by
    itself after its name and generic parameters: `struct Pair<T>: Copy, Clone, Eq repr(C) { ... }`, with `,`
    between names and before `repr(C)`. A name may be a built-in derive, a `derive` declaration, or an interface
    whose methods all have default bodies (the declaration then implements it as an empty `Type: Iface {}` would).
    On a generic type each type parameter needs the interface too, as for every derive. An interface with a method
    that has no default (`Drop`, `From`, `Display`, ...) is E0234; a name that is none of these is E0002. The old
    `derives (...)` clause is gone and `derives` is an ordinary identifier, so the old form is a syntax error
    (E0001). Issue #825; `spec/grammar.md`, `spec/derives.md`, `m07_generics/unit/src/derive_default_interface`,
    `derive_default_bound`, `derive_not_derivable`, `derives_old_syntax`, `m05_ownership/drop_derive`.

32. **Break values.** `break` may carry a value from a `loop` (`let x = loop { break 42 }`), and `break` with no
    value is `break ()`. The loop's type is the expected type when the context gives one, otherwise the type of the
    first `break` value, and `!` when nothing breaks out. Every break of one loop must give the same type. A
    `while` or `for` can end by its condition or its items, so it gives back `()` and takes no break value:
    `break 1` there is E0003. A labeled `break` carries its value to the loop it names. The value is computed
    before the scopes being left are dropped, and its view origin joins the loop's result (RT2/RT5: a view of a
    loop-body local is E0123 or E0122 when it escapes). Issue #276; `spec/grammar.md` rule 8.10,
    `spec/memory-rules.md` DR6, RT2, and RT5, `m02_basics/unit/src/break_value`, `m02_basics/break_value_errors`,
    `m05_ownership/break_value_moves`, `m05_ownership/unit/src/break_value_drops`, `m06_conventions/break_value_view`.

33. **Method-level type parameters.** A method, associated function, or extension method declares parameters of its
    own with `<...>` after its name. The impl block's parameters stay in scope in the method's signature and body
    (`Pair<A>.zip<U>` uses `A`), and their bounds are the impl header's. The method's parameters are inferred from
    the arguments, the receiver, the closure bounds, and the expected type; each is checked against its bounds
    (E0141) and monomorphized per instantiation. A parameter that nothing determines is E0003, a const parameter
    E0252, and an interface with a generic method is not object-safe (E0202). A repeated name in the list is
    E0007. An explicit type-argument list seeds the inference (TA1-TA5). Issue #391; `spec/arguments.md` GM1-GM6,
    `m07_generics/unit/src/generic_methods`, `generic_methods_errors`, `duplicate_type_parameter`,
    `m18_extension/unit/src/method_type_params`.
34. **Declaration generation (removed).** A module-scope `comptime generate { ... }` block (issue #280) was removed with
    `comptime`; E0242 and E0243 are retired and their numbers are never reused. A macro system is planned to replace it.
35. **Compound assignment.** `place op= value` for `+= -= *= /= %= &= |= ^= <<= >>=` on the built-in integers, floats,
    and `bool`, and `+=`/`-=` with an integer offset on a raw C pointer. The value is evaluated first, then the place
    once, and the operator has the binary operator's rules. On a user type or a type parameter, `a op= b` stores
    `a op b` in `a` through the operator's interface (`Add` for `+=`, and so on), with no interface of its own; a
    missing one is E0141, and `<<=`/`>>=` on a user type are E0003. The order is the same there: the value first,
    then the place once (CA5, issue #920). Rules CA1-CA6 in `spec/compound-assignment.md`;
    `compound_assign/`, `fmt/compound_assign`, and `m19_operators/compound_assignment`.
36. **Globals.** Carrot has global variables, declared at module scope with `static` (immutable) and `static mut`
    (writable, only in `unsafe` code), with the rules of `spec/globals.md` GL1-GL8 (issue #485). A static's value is
    computed at compile time and stored before `main` runs; its type is plain data (no memory owned, no destructor),
    so it is never dropped; a `static mut` may not be borrowed (E0304). A `static` in a function body is E0302. A
    `const` remains the value copied into each use. Tests: `m20_const/static_values`, `static_mut`,
    `static_view`, `static_in_block`, `static_string`, `static_drop`, `static_assign`, `static_move`,
    `static_mut_safe`, `static_mut_borrow`, `static_in_const`, `static_const_init`, `static_array_len`,
    `const_global`, and `s2_tasks/unit/src/static_in_task`. A lazily initialized process-wide cell (`Once`, `Lazy`) is not
    part of this decision; it is a later issue.
37. **Rest patterns.** `..` in a tuple or tuple-variant pattern stands for the elements it does not name, anywhere in
    the list, at most once; in a struct pattern it is last and stands for the fields it does not name. The parts it
    stands for are wildcards: they bind nothing, move nothing, and stay in an owned scrutinee (dropped with it), and
    `..` never changes exhaustiveness. A `..` that stands for nothing is E0011, a second one is E0010, and a struct
    pattern's `..` out of place is E0012. `Pair { .. }` and `(..)` are accepted and bind nothing. A struct pattern
    without `..` may leave fields out, as before. Rules RP1-RP7 in `spec/rest-patterns.md`; `rest_patterns/`.
    Array and slice patterns, with their own rest forms, are decision 39.
38. **Struct update.** `Pair { left: 1, ..base }` sets the named fields and takes every other field from `base`, which
    must have the literal's type exactly. The named values are evaluated first, in source order, then the base. A
    base that is a place gives up only the non-`Copy` fields it takes (a partial move); a temporary base is held by
    the literal and its untaken fields drop with it. A `Drop` type may be a base, but a non-`Copy` field may not be
    taken from it (E0103). The base is the last item, once (E0013, E0014), and a variant's fields cannot be taken from
    one (E0015). Rules SU1-SU10 in `spec/struct-update.md`; `struct_update/`, with a two-package fixture for privacy.
39. **Array and slice patterns.** `[p, ..]` destructures a fixed-size array `[T; n]` or a slice view `[T]`, in `let`,
    `match`, `if let`, `while let`, `for`, and closure parameters. A `..` or `..name` inside the brackets stands for the
    elements the pattern does not name, as a tuple's rest does; `..name` binds an array of those elements on an array
    and a view `[T]` of them on a slice (E0016 for a named rest anywhere else). A pattern on an array names its length
    (E0003 otherwise, and E0011 and E0010 for the rest). A slice pattern is refutable unless it is `[..]` or `[..name]`,
    and a `match` over slices is exhaustive when every length is covered. A pattern on an owned array moves only the
    elements it binds, by constant index; a pattern on a slice takes views, so it never moves out of one. The choices
    are rules AP1-AP12 in `spec/array-patterns.md`; `array_patterns/`, with the compile-fail codes E0003, E0006,
    E0010, E0011, and E0016.
40. **Operators read through references to scalars.** A built-in operator reads an operand of type `&T` or `&mut T`
    through the reference when `T` (after every reference) is an integer, a float, `bool`, or `char`, as if `*` were
    written: `&i32 + i32`, `&i32 < &i32`, `-r`, `r << 2`, `f && g`, and the value of `total += r` (issue #1249). The
    place of an assignment is never read through (`m += 1` on a `&mut i32` is E0003; write `*m += 1`), a reference to
    any other type keeps the same-type rule (E0003), and no other position converts: IC1 stays the only implicit
    conversion. Operator impls for references (Rust's `Add<&i32> for i32`) and keeping `*` everywhere were the options
    not chosen. `spec/operators.md` OP15, `m19_operators/ref_operands_read_through`, `ref_operands_not_scalar`.
41. **Reference parameters replace the conventions (implemented; edition 2027 is the default).** At edition 2027 a parameter `x: T`
    owns its argument (today's `own`), `x: &T` and `x: &mut T` borrow, receivers are `self` (moves), `&self`, and
    `&mut self`, call sites write `f(x)`, `f(&x)`, and `f(&mut x)`, and `own`, the `mut` convention, and the `mut`
    argument marker are removed (issue #1250). References stay out of struct and enum fields, `str` and `[T]` stay the
    borrowed views (IC1 unchanged), and the checker stays local. The change reaches code through edition 2027 with
    `carrot fix --migrate` and a cross-edition call bridge. Edition 2027 is the default for a one-file target and a
    manifest without an `edition` line (#1273), so the suite is written in it; the tests that pin the older rules
    (decision 1 before 2027, the bridge, the deprecations) are packages that name their edition.
    `spec/reference-parameters.md` BP1-BP14 and its plan.

## Review of the expected outputs

The expected outputs and diagnostics were written by hand before the compiler existed, so a passing test only
proves that the implementation matches the expectation. Issue #20 reviewed every test against
[the grammar](../spec/grammar.md),
[the memory rules](../spec/memory-rules.md), [the stage 0 subset](../spec/stage0-subset.md), and the decisions
above on 2026-11-14. Each milestone folder was read in full. No expectation was found to encode an accidental
behavior, so no test was changed; the behavior the tests pin where the design is silent, defers a feature, or
deliberately differs is recorded below.

The counts in the table are the 134 tests issue #20 reviewed, a snapshot from 2026-11-14. Issue #21 then added the
decision tests in the next section, and later issues added more to the same folders, so the table is not the current
count. The current stage 0 count is 294: the tests in folders `m01_*` through `m11_*`, every kind (run, compile-fail,
run-abort, carrot-test, test-compile-fail), decision tests included. `target/carrot_test_driver --list m01_ m02_ m03_
m04_ m05_ m06_ m07_ m08_ m09_ m10_ m11_` prints them; fixtures outside those folders are not counted.

| Folder | Tests | What was reviewed |
| --- | --- | --- |
| `m01_hello` | 5 | comments and layout, escapes, E0001 syntax errors |
| `m02_basics` | 10 | arithmetic and casts, short-circuiting, control flow, recursion, the three abort paths |
| `m03_typecheck` | 10 | inference from context, `as`, E0002/E0003/E0004/E0005/E0008 |
| `m04_data` | 9 | structs, methods, tuples, aliases, enums, patterns, E0006 exhaustiveness |
| `m05_ownership` | 18 | moves, reassignment, partial and conditional moves, drop order and flags, `Heap` |
| `m06_conventions` | 43 | `mut`/`own`, exclusivity, borrows, views, return origins, E0120/E0121/E0122 |
| `m07_generics` | 12 | monomorphization, bounds, interfaces, defaults, `requires`, derives, E0140/E0141/E0142 |
| `m08_modules` | 6 | files and folders as modules, `use`, `priv` in and across packages, `extern "C"`, E0150/E0161 |
| `m09_stdlib` | 15 | `Option`/`Result`/`?`, `String`, `List`, `Map`, file I/O, process and environment |
| `m10_test_runner` | 5 | `test` blocks, counts, failed names, abort recovery, stripping from builds |
| `m11_llvm` | 1 | the LLVM C API through `extern "C"` and `CPtr`; target initialization, host object emission, linking with the host C compiler, and execution |
| **Total** | **134** | |

### Decision tests (issue #21)

The tests added when the 16 decisions were settled. Every decision also links to the `spec/` section that states the
rule; the existing tests listed in that section remain the main coverage, and these fill the gaps.

| Decision | Tests added |
| --- | --- |
| 1. Call-site markers (#22) | `m06_conventions/unit/src/call_site_markers`, `receiver_mut_marker`, `own_mut_marker` |
| 2. One implicit conversion (#23) | `m06_conventions/unit/src/string_str_conversion`, `m06_conventions/unit/src/let_string_to_str`, `mut_ref_to_shared_ref`, `ref_string_to_str`, `string_to_slice` |
| 3. Views are copyable (#24) | `m06_conventions/unit/src/views_are_copy`, `mut_ref_move_then_use` |
| 4. Static literals (#25) | `m06_conventions/unit/src/static_literals`, `const_is_not_a_place` |
| 5. Pattern bindings and `*h` (#26) | `m05_ownership/unit/src/heap_move_whole_then_field`, `m05_ownership/match_borrowed_binding_readonly`, `match_borrowed_binding_move` |
| 6. `for` borrows; ranges (#27) | `m06_conventions/unit/src/for_borrow_forms`, `m06_conventions/unit/src/range_forms`, `for_mutate_array`, `for_mutate_map`, `for_binding_readonly` |
| 7a. Numeric and `String` names (#28) | `std/src/text`, `unknown_stdlib_names` |
| 7b. `List`, `Map`, `Heap` names (#29) | `m09_stdlib/unknown_stdlib_names` (and the existing `list_ops`, `map_ops`) |
| 7c. File, process, environment names (#30) | `std/src/io`, `m09_stdlib/unit/src/std_helpers`, `unknown_stdlib_names` |
| 7d. C bridge names (#31) | `m08_modules/cptr_null_arguments`, `m08_modules/unit/src/cstr_roundtrip`, `extern_signature` |
| 8. `main` returns unit (#32) | `m02_basics/main_returns_value`, `main_takes_parameter` |
| 9. Panic output and flush (#33) | `m02_basics/panic_reports_location`, `panic_runs_no_drops` |
| 10. Binary-safe file I/O (#34) | `std/src/io` |
| 11. `Drop` declaration (#35) | `m05_ownership/drop_signature`, `drop_derive` |
| 12. Literals and division (#36) | `m02_basics/unit/src/division`, `m02_basics/literal_suffix`, `m02_basics/unit/src/literal_inference` |
| 13. Declaration layout (#37) | `m04_data/unit/src/declaration_layout` |
| 14. Temporary drop timing (#38) | `m05_ownership/unit/src/drop_block_tail` |
| 15. Derive outputs (#39) | `m07_generics/unit/src/derive_values` |
| 16. Exclusivity places (#40) | the existing `m06_conventions/exclusivity_*` and `m06_conventions/unit/src/disjoint_field_borrows` |

Settling them also fixed four implementation gaps: `Drop` now rejects a read-only or `own` receiver (E0003),
`CPtr.null` rejects arguments (E0004), `<`/`<=`/`>`/`>=` work on `str` and `String` (they previously crashed in
code generation; `std/src/text`), and an invalid `extern "C"` type or convention has its own code, E0162
(`m08_modules/extern_signature`).

## Intentional choices and deviations

A **deviation** is a place where stage 0
deliberately does something the initial design did not, or does not yet, require. The other entries are choices the
tests now pin. Features that are only deferred have no tests here; the complete list is in
[the stage 0 subset](../spec/stage0-subset.md). Code quoted below comes from tests that compile and run; the one
illustrative fragment, the `Drop` declaration with `...`, is marked as such in decision 11.

### Language and memory

- **Read-only parameters are borrowed; returning one by value needs `own`.** The design's
  `fn max<T: Ord>(a: T, b: T): T` sketches a signature, but a read-only parameter is a borrow in stage 0, so the test
  writes `fn max_of<T: Ord>(own a: T, own b: T): T` (`m07_generics/unit/src/generic_functions.ct`). Returning a read-only
  parameter is E0101 (`m06_conventions/move_out_of_readonly_param.ct`; CV1, RT2).
- **One implicit conversion (deviation).** A `String` passed where `str` is expected is borrowed as a `str`; no other
  conversion is implicit, and it applies at every position that has a `str` type. The design says "no implicit conversions".
  Decision 2; [memory rules](../spec/memory-rules.md) IC1; `m06_conventions/unit/src/str_views.ct`,
  `m06_conventions/unit/src/string_str_conversion.ct`, `std/src/text.ct`.
- **Views are copyable without deriving `Copy` (deviation).** `&T`, `str`, `[T]`, and `CPtr<T>` are Copy; `&mut T` is
  not. The design makes copying explicit except for `Copy` types and does not derive `Copy` on these. Decision 3;
  `m06_conventions/unit/src/references_basic.ct`, `m06_conventions/unit/src/views_are_copy.ct`, `m06_conventions/unit/src/str_views.ct`, `m06_conventions/unit/src/slice_views.ct`; RF4.
- **String literals are static views (an exception).** A function may return a literal from any parameter list, the
  one exception to the single-source rule, and a `str` constant of a literal is static too. Decision 4;
  `m06_conventions/unit/src/return_literal_ok.ct`, `m06_conventions/unit/src/static_literals.ct`; RT4.
- **Borrowed pattern bindings are read-only places used like values.** No `&` is written on a binding from a borrowed
  scrutinee, and `*h` on an owned `Heap<T>` moves the whole pointee out and frees it. A field of the pointee
  (`(*h).a`) is tracked as a partial move of the `Heap` (issue #58). Decision 5;
  `m06_conventions/unit/src/match_borrowed_binding.ct`, `m05_ownership/match_borrowed_binding_readonly.ct`,
  `m05_ownership/unit/src/heap_tree_eval.ct`, `m05_ownership/unit/src/heap_move_whole_then_field.ct`, `m05_ownership/unit/src/move_heap_field.ct`; MV6, MV8.
- **`for` borrows its collection for the whole loop.** The design's `for` runs through a borrowing iterator, and
  stage 0 makes the borrow last until the loop ends, so a `mut` call on the same collection in the body is E0111.
  Decision 6; `m09_stdlib/for_borrows_list.ct`, `m06_conventions/unit/src/for_borrow_forms.ct`. Appending while iterating
  returns with the stage 1 iteration protocol.
- **Owned parameters drop after locals, in reverse declaration order.** The design fixes the order of locals and
  fields but not parameters. DR3; `m05_ownership/unit/src/drop_params_and_let_underscore.ct`.
- **Derived `Ord` orders enum variants by declaration.** The design's `Ord` rule covers field order; it does not
  define variant order. `m07_generics/unit/src/derives.ct` pins `Low < Mid < High`.
- **`Drop` is spelled as an interface block.** `Type: Drop { fn drop(mut self) { ... } }`. `mut self` and a unit
  return are required (E0003), and `Drop` cannot be derived. Decision 11; every `m05_ownership` drop test,
  `drop_signature.ct`, `drop_derive.ct`.
- **Derive method forms.** `Hash` provides `hash(self): u64` with the exact FNV-1a values in
  [the derives spec](../spec/derives.md), `Default` a static `default()` for structs, and `Eq`/`Ord` the comparison
  operators with fields in declaration order and variants in declaration order. Decision 15;
  `m07_generics/unit/src/derives.ct`, `m07_generics/unit/src/derive_values.ct`.
- **No MIR (deviation).** The design's compiler architecture has a MIR; the compiler checks the typed tree
  (`carrot_tir`) and interprets that same tree for constant evaluation, with no `carrot_mir` (`spec/const-eval.md`, CE1;
  `spec/stage1-subset.md`, decision 6; issue #159 closed as not chosen). The header and RF2 of
  [the memory rules](../spec/memory-rules.md) now say so.
- **Borrow liveness is conservative (deviation in precision).** The rule is "until the last use", but stage 0
  computes it per top-level statement, so any use inside a loop keeps a loan live for the whole loop. This rejects
  some programs the design would allow; it never accepts a conflicting one. RF2;
  `m06_conventions/unit/src/borrow_ends_at_last_use.ct` pins the last-use rule.
- **`main` returns unit (deviation).** A parameter or a non-unit return type is E0003. `fn main(): Result<()>` and
  printing a returned error are stage 1 (m16 prints the error chain to stderr and exits non-zero). Decision 8;
  every `//@ run` test, `m02_basics/main_returns_value.ct`, `main_takes_parameter.ct`.
- **`unsafe` gates C calls and every `CPtr` value.** Calling an `extern` function, an `unsafe fn`, or an `unsafe`
  interface method requires `unsafe`, and so does creating, holding, passing, moving, dereferencing, testing,
  comparing, offsetting, or casting a `CPtr`. Inside `unsafe` the memory rules still apply. US;
  `m08_modules/cptr_requires_unsafe.ct`, `m08_modules/unit/src/cptr_operations.ct`, `m08_modules/unit/src/unsafe_fn.ct`,
  `unsafe_fn_call_requires_unsafe.ct`, `m07_generics/unit/src/unsafe_interface_method.ct`.
- **A stored view may not outlive its source.** A second-class value in a `let` or assignment may derive only from
  static data, a parameter, or a local of the same or an enclosing block; a temporary or an inner-block local is
  E0123. Match/`if let`/`for` pattern bindings are exempt because their source lives to the end of the statement.
  RT5; `m06_conventions/unit/src/view_lifetime_ok.ct`, `m06_conventions/unit/src/view_of_earlier_local_ok.ct`,
  `view_outlives_temporary.ct`, `view_outlives_inner_local.ct`, `view_outlives_string.ct`.
- **Ranges are ordinary values.** `a..b` is `Range<T>`, `a..=b` is `RangeInclusive<T>`; the endpoints are integers
  of the same type, and the type is `Copy`, `Clone`, `Eq`, and droppable like a two-field struct. A stored range is
  evaluated once and iterated with `for i in r` without borrowing it. Issue #53; [standard library](../spec/stdlib.md),
  `m06_conventions/unit/src/range_values.ct`, `m06_conventions/unit/src/range_forms.ct`, `m06_conventions/unit/src/for_borrow_forms.ct`.
- **Array and slice patterns are stage 1 (deviation).** The design lists arrays under destructuring; stage 0 matches
  structs, enums, tuples, literals, and ranges. No test uses array patterns (issue #486).
- **No `pub`; a package's root re-exports, and every module is reachable (deviation).** The design allows `priv`
  on modules and checks that public signatures use public types. Carrot has no `pub` keyword: an item is public
  unless it is `priv`, and `pub` before an item is E0001 with an edit that deletes it (`pub_rejected`). A dependency's
  root module is reachable as `use <package>` and its other modules by their paths (`dependency_modules`). A `use` in
  the root re-exports what it imports and `priv use` does not; other modules' imports are private to them
  (`m08_modules/reexports`, `reexports_hidden`). A re-export never widens a package-private item, and a public
  signature or field may not name a package-private type (E0150; `public_signature_leaks.ct`).
- **`as` also converts `char` to an integer.** The design says `as` converts between numeric types; stage 0 follows
  Rust and allows `c as i32` (`m09_stdlib/unit/src/tokenizer.ct`, `m02_basics/unit/src/casts_and_numeric_methods.ct`).
- **The linter is separate from the compiler.** The design's warnings (`else` on a same-package enum, "use `.iter()`")
  are `carrot lint` lints (stage 3), not compiler warnings: `carrot build` and `carrot test` never print them and no
  conformance test depends on one. Lints have their own codes, `L0000`-`L0017`, which are not part of the `E` registry
  below; [`docs/lints.md`](../docs/lints.md) lists them and `carrot_test_driver check_lint` runs the fixtures under `tests/lint/`
  (`//~ L0000` markers, like the `//~ E0000` markers of the conformance tests, but read by that script, not by
  `run_tests.py`).
- **`carrot doc` has two codes of its own.** `D0001` (an intra-doc link that names nothing) and `D0002` (a link to a
  `priv` item) are warnings the documentation generator reports, and neither is part of the `E` registry or the lint
  codes; the fixtures under `tests/doc/links/` mark them with `//~ D0001`, and `carrot_test_driver check_doc` (not
  `run_tests.py`) runs them. The JSON schema version is `format_version: 1`.

### Errors and testing

- **Error types are real.** `Result<T>` is `Result<T, AnyError>` (a boxed dynamic error), and `Result<T, E>` names a
  typed error; `error enum` declarations generate their `Display`, `Error`, and `From` impls, `.context(...)`
  keeps a chain, and debug builds record trace frames. `spec/errors.md` ERR1-ERR10; `m16_errors/*`.
- **`?` converts through `from` or into the dynamic `AnyError`.** An `error enum` variant written `from` registers the
  conversion automatically, a hand-written `Type: From<Source>` block still works, and an error type converts into
  `Result<T>`'s dynamic error without a block (`m16_errors/unit/src/error_from_conversion.ct`, `m16_errors/error_missing_conversion.ct`).
  The stage 0 hand-written example remains in `m09_stdlib/unit/src/question_and_from.ct`.
- **`assert` has two modes.** In a normal build it panics; in a `carrot test` build the prelude binds
  `test_assert`/`test_assert_eq`/`test_assert_ne`, which build a typed `AssertError` carrying the call text,
  the values, the formatted message, and the location, so a failed test is reported with its message instead of
  aborting. `assert_ne` and the message forms (`assert(cond, "text {x}")`) are compiler-lowered builtins; the
  `debug_assert*` forms are dropped from a release build without evaluating their arguments. The design describes
  the test form only. Decision 9, `spec/errors.md` ERR9, `m10_test_runner/*`, `m16_errors/assert_typed.ct`.
- **No leak-detecting allocator (deviation).** The design runs every test under one; allocators are stage 1, so no
  test asserts that a leaked allocation fails. `spec/stage0-subset.md`.
- **Panic wording is chosen by the runtime.** The design requires a message, the file, and the line; it does not fix
  the text. The abort tests match substrings (`division by zero`, `out of bounds`, `overflow`, the `panic` argument,
  and the file name). `m02_basics/*_aborts.ct`.

### Standard library and C bridge

- **Names and signatures are the tests' choices.** The design names some operations and says `Option`/`Result`
  follow Rust "and so on"; stage 0's exact surface is [the standard-library spec](../spec/stdlib.md), including the
  signatures the tests exercise. In particular `List.last` and `Map.get` return `Option<&T>`/`Option<&V>`, `List.pop`
  returns `Option<T>`, `List.remove` and `Map.remove` return owned values, and `List.contains` takes a value.
  Unknown names are E0002 and wrong arities E0004.
- **`String` length is byte-based, and slicing keeps the text valid UTF-8.** `s.len()` is bytes and `chars()` iterates
  Unicode scalar values. `s[a..b]` on `str` or `String` panics unless both ends are character boundaries (issue #916),
  so a `str` is always valid UTF-8; `get(a, b)` is the `Option.None` form. The design says UTF-8 but does not define `len`.
  `std/src/text.ct`, `std/src/io.ct`, `std/src/text.ct`, `m24_stdlib/string_slice_const_aborts`; decision 7.
- **`String` and `str` compare by bytes.** `==`/`!=` and `<`/`<=`/`>`/`>=` require both operands to have the same
  type; there is no conversion in an operator. `List<String>.sort()` uses the same order.
  `std/src/text.ct`; [standard library](../spec/stdlib.md).
- **`Map` is a hash table; its iteration order is unspecified.** The design names a hash map, and the implementation
  is open addressing with linear probing in the map's three-word buffer: a zero hash marks an empty slot, growth
  rehashes at a 3/4 load factor, and removal shifts the rest of the probe cluster back. Any type with `==` is a key
  (no `Hash` requirement): integers, floats, text, tuples, structs, enums, `Option`, `Result`, and ranges hash
  structurally. Iteration scans the slots, so tests sum or sort instead of depending on order
  (`std/src/map.ct`, `m09_stdlib/unit/src/word_count.ct`).
- **`Option` and `Result` expose a subset (deviation).** The tests use `unwrap`, `expect`, `is_some`, `is_none`,
  `orelse`, and `?` (and `is_ok`/`is_err` exist); the design's `map`, `and_then`, `unwrap_or`, `ok_or`, and the rest
  are not implemented until stage 1 (issue #481). `std/src/option.ct`.
- **Only `wrapping_*` and `checked_*` exist.** The design also lists `saturating_*` and `overflowing_*`; the stage 0
  subset narrows the set. `m02_basics/unit/src/casts_and_numeric_methods.ct`.
- **128-bit integers arrived after stage 0 (issue #273).** Stage 0 stops at `i64`/`u64`, as the stage 0 subset says.
  `i128` and `u128` are now implemented; the rules are in `spec/int128.md` (I128-1 to I128-13), and `tests/int128/`
  and the two checks in `carrot_test_driver check_bindgen` witness them.
- **File I/O is binary-safe.** No newline translation on Windows and no UTF-8 normalization. Decision 10;
  `std/src/io.ct`.
- **`env.args()` puts the program name first.** The design names `std.env.args()` but not its contents. Decision 7;
  `m09_stdlib/env_args.ct`.
- **C bridge surface.** `CPtr<T>` (with `null`, `is_null`, load/store through `*p`, `==`/`!=`, offsets `p ± n` and
  `p - q`, and casts to/from integers and other `CPtr` types), `CChar` (`i8`), `CSize` (`usize`), `CVoid` (only
  behind a pointer), `CString` (with a deep `clone`), `CStr` (an alias for `CPtr<CChar>`), `CString.from(str)`,
  `.as_ptr()`, `CPtr.null()` (no arguments), and `CStr.to_string(ptr): String`. `struct Name repr(C)` has the C field
  order/padding/alignment and reports it with `Type.size()`/`Type.align()`. `extern "C"` parameters and results are
  integers, floats, and `CPtr`; `...` passes extra C-ABI arguments; `extern "C" fn` exports a Carrot function under
  its plain symbol. C-compatible `repr(C)` records cross by value (CA1–CA3), C `_Bool` is declared `u8`,
  and C `char` is `CChar`. Issues #72-#76, #489, #490; [standard library](../spec/stdlib.md);
  `m08_modules/unit/src/cptr_operations.ct`, `m08_modules/c_abi_structs.ct`, `m08_modules/c_out_parameter.ct`, `m08_modules/unit/src/cstring_clone.ct`,
  `export_c_abi`, `extern_signature.ct`, `export_c_abi_invalid.ct`.
- **`CStr` stays an alias and is not a view type (issue #83).** It is the same type as `CPtr<CChar>`, a
  first-class `Copy` value that may be stored in a field and returned without an origin rule. There is no implicit
  conversion in either direction (`str`/`String`/`CString` to `CStr` is E0003, and `CStr` to `str`/`String` is
  E0003), no string method on it (`p.to_string()` and `p.len()` are E0002), and only the explicit
  `CString.from(s).as_ptr()` and the associated `CStr.to_string(p)` conversions. The `CString` must outlive the
  pointer, because a `CPtr` is not a tracked view. [Standard library](../spec/stdlib.md), SC1;
  `m08_modules/unit/src/cstr_is_an_alias.ct`, `m08_modules/cstr_no_implicit_conversion.ct`, `m08_modules/cstr_is_not_a_str.ct`.

### Not covered yet

These are absences, not deviations; they are listed so the next review does not mistake silence for a decision. No
test currently exercises: release-mode wrapping (the runner can only skip a test in release, not change its
expectation), out-of-range shift panics, a `main(): Result<()>` (stage 1), bounds panics for `List`/`Map`/slice
indexing (only arrays are covered), `priv` methods, `match` on `bool` or `char`, struct patterns that omit fields,
moving through a runtime index (E9000, assigned to Stage 1 in `spec/e9000-audit.md`).
C function pointers, union and packed layouts, aggregate ABI, foreign callbacks, and shared-library loading
are covered by `tests/c_bridge/` (via `check_bindgen` and Linux `check_sanitizers`) and `m08_modules/c_*`.
