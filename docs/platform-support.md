# Platform support and known limitations

Carrot is a personal experiment, not a production compiler, and it makes no stability promise. This page records
the operating systems and architectures it supports and tests, which runtime features the test suite exercises on
each one, and the gaps that are known today. Behavior is defined by the conformance suite and the specifications;
this page describes how far that evidence reaches.

The page is checked in CI. `carrot_test_driver check_platform_support` requires the support matrix to match the jobs in
[`.github/workflows/ci.yml`](../.github/workflows/ci.yml), every test named below to exist, every script it names to
be a CI step, its checked example to compile and print the documented output, and binary-safe standard output and
file I/O to hold byte-for-byte on the running platform. `carrot_test_driver check_docs` checks the
links. When a platform, a check, or a gap changes, update this page in the same change.

## Support matrix

| OS | Architecture | Target triple | Support | Evidence |
| --- | --- | --- | --- | --- |
| Linux | x86-64 | `x86_64-unknown-linux-gnu` | Tested | `linux` job on `ubuntu-24.04`: m01-m24 and s2_tasks, s2_channels, s2_shared, and s2_io in the debug and release profiles, every check script, LLVM 23 from apt.llvm.org, `cc` (gcc and glibc) linking, and lld as the automatically chosen linker |
| macOS | arm64 | `aarch64-apple-darwin` | Tested | `macos` job on `macos-latest` (Apple Silicon): the same suite and scripts, Homebrew `llvm@23`, and Apple `cc` (clang and libSystem) linking |
| Windows | x86-64 | `x86_64-pc-windows-msvc` | Tested | `windows` job on `windows-latest` (MSVC): the same suite and scripts, LLVM 23 from the official archive, `lld-link` or `link.exe` run directly, a `CARROT_CC=cl` rerun of m01 and m11, and a hello world linked with `LIB` and `INCLUDE` cleared |
| Linux | arm64 | `aarch64-unknown-linux-gnu` | Untested | The compiler uses the host triple and `carrot_test_driver check_platform` recognizes the host, but no CI job runs the suite there |
| macOS | x86-64 | `x86_64-apple-darwin` | Untested | Same: the `macos` job runs on Apple Silicon, and no job runs the suite on Intel |
| Windows | arm64 | `aarch64-pc-windows-msvc` | Untested | Same; the official LLVM 23 Windows archive that CI uses is x86-64, so a native arm64 LLVM build would come first |
| WASI Preview 1 | wasm32 | `wasm32-wasi` | Preview target | [WASI conformance](../tests/wasm/README.md) runs portable programs and tests under Wasmtime in Linux CI; this is not a native host or full standard library port |
| Browser | wasm32 | `wasm32-unknown-unknown` | Preview target | [Browser conformance](../tests/wasm_browser_compiler/README.md) checks Node and headless Chromium on Linux; the freestanding module needs a JavaScript loader, not WASI |
| other OS or 32-bit | — | — | Unsupported | `carrot_test_driver check_platform` reports a skip, and nothing in the build or the suite exercises it |

The compiler targets the host it runs on unless `--target <triple>` names another of the six platforms above
(`spec/cross-compilation.md`): `carrot build --target` writes that platform's object file and links it with a clang
driver and sysroot the user supplies, and no CI job runs those six native cross-target artifacts directly. The separate WASI Preview 1 suite runs
the produced WebAssembly command under a WASI runtime; its capabilities and limitations are in
[the WASI specification](../spec/wasm.md). The browser target instead uses a freestanding module and an ES module loader;
see [the browser specification](../spec/wasm-browser.md) for available APIs and current restrictions. "Tested" means the full conformance suite (m01-m24 and the stage 2 folders) passes in the
debug and release profiles and every check script runs on that host in CI. "Untested" means the code path is expected to work because nothing
in it is architecture-specific, but no job proves it, so a failure there is not a CI regression. "Unsupported" means
no claim at all.

## What each platform proves

| Runtime feature | Checked by | Linux x86-64 | macOS arm64 | Windows x86-64 |
| --- | --- | --- | --- | --- |
| Language, runtime, and code generation (m01-m24) | `tests/driver` (debug and release) | yes | yes | yes |
| Host triple and 64-bit `usize`/`isize` | `carrot_test_driver check_platform` | yes | yes | yes |
| Binary-safe standard output and file I/O | `carrot_test_driver check_platform_support`, `std/src/io.ct` | yes | yes | yes |
| Buffered output flushed on return, `process.exit`, and panics | `tests/m02_basics/panic_flushes_stdout.ct`, `tests/m09_stdlib/exit_code.ct` | yes | yes | yes |
| Panic message and backtrace | `tests/m02_basics/panic_backtrace.ct` | yes; names in debug | yes; names in debug | yes; addresses only |
| Stack-overflow guard | `tests/m02_basics/stack_overflow_aborts.ct` | yes (SIGSEGV) | yes (SIGSEGV) | yes (vectored handler, 64 KiB stack guarantee) |
| `carrot test` runner | `carrot_test_driver check_test_runner` | yes | yes | yes |
| `-g` debug information | `carrot_test_driver check_debug_info` | yes (DWARF; gdb when installed) | yes (DWARF in `.dSYM`; gdb when installed) | metadata only; no PDB |
| `--strip` and the size budget | `carrot_test_driver check_build_flags` | yes | yes | flags only; no size budget |
| `--lto`, `--pgo-generate`, `--pgo-use` | `carrot_test_driver check_build_flags` | yes, with an LLVM driver | yes, with an LLVM driver | `--lto`/`--pgo-generate` rejected by `cl`; `--pgo-use` untested |
| Linker choice (`CARROT_LD`, `mold`/`wild`/`lld`) | `carrot_test_driver check_linker` | yes (lld installed, mold simulated; sanitizer and fuzz builds keep the platform linker) | explicit `CARROT_LD` only (ld64 stays the platform linker) | `lld-link` when installed, otherwise `link.exe`; another `CARROT_LD` is a usage error |
| Diagnostics formats, color, width, and limits | `carrot_test_driver check_diagnostics` | yes | yes | yes |
| Error-code reference and `carrot explain` | `carrot_test_driver check_error_docs` | yes | yes | yes |
| C bridge (`extern "C"`, `CPtr`, `CString`) | `tests/m08_modules/extern_libc.ct`, `tests/m08_modules/unit/src/cstr_roundtrip.ct` | yes | yes | yes |
| `--sanitize` (SAN1-SAN6) | `carrot_test_driver check_sanitizers` | yes; `address`, `leak`, `thread`, and `undefined` | `undefined` only; `address`, `leak`, and `thread` are a usage error | `undefined` only |
| `carrot fuzz` (libFuzzer) | `carrot_test_driver check_fuzz` | yes | no; a usage error | no; a usage error |
| `carrot test --interpret` | `carrot_test_driver check_interpret` | yes | yes | yes |
| `carrot bindgen` (libclang loaded at run time) | `carrot_test_driver check_bindgen` | yes; goldens, wrappers, and the C-to-Carrot round trip | yes; goldens and wrappers | yes; the generated modules are compiled and run (the goldens assume a non-MSVC C ABI) |
| LLVM C API (`--link-lib LLVM-C`) | `tests/m11_llvm/llvm_return_42.ct` | yes | yes | yes, with `LLVM-C.dll` on `PATH` |
| Parallel parsing and deterministic diagnostics | `carrot_test_driver check_parallel` | yes | yes | yes |
| Lexer/parser fuzzing | `cargo test --workspace` in every job; `carrot_test_driver fuzz` in the scheduled `fuzz` job | corpus replay and the long session | corpus replay | corpus replay |
| Tasks, channels, shared state | `tests/s2_tasks`, `tests/s2_channels`, `tests/s2_shared` (debug and release, stress tests repeated) | yes | yes | yes |
| Sockets, the file helper pool, and timers | `tests/s2_io` (debug and release, stress tests repeated) | yes | yes | yes |

The `windows` job runs every script in the table through Git Bash. `carrot_test_driver check_platform_support` is the check
that these columns stay true: it fails when a script or a conformance test named here disappears, when a script
stops being a CI step, or when a milestone it names leaves the workflow's conformance run.

## Sanitizers

`--sanitize=<list>` (`spec/sanitizers.md`) is available where LLVM ships the runtime library. Asking for one that the
host lacks is a usage error that names the host and this table.

| Sanitizer | Linux x86-64 and arm64 | macOS arm64 and x86-64 | Windows |
| --- | --- | --- | --- |
| `address` | yes (leaks reported at exit too) | no | no |
| `leak` | yes | no | no |
| `thread` | yes | no | no |
| `undefined` | yes | yes | yes |

`address`, `leak`, and `thread` link with clang and its compiler-rt runtimes (`libclang-rt-23-dev` on Debian and
Ubuntu, included in Homebrew `llvm@23`); `undefined` is checks in the generated code and needs no runtime.
`carrot_test_driver check_sanitizers` runs one program per bug class from `tests/sanitize/` in every CI job, checking the reports
where the host has the sanitizer and the usage error where it does not, and the scheduled sanitizer step in the
`linux` job runs m01-m24 under `--sanitize=address`. The Windows MSVC toolchain has an AddressSanitizer of its own,
which Carrot does not use yet.

macOS gets `undefined` only. Apple's AddressSanitizer and ThreadSanitizer runtimes are dynamic (Darwin has no static
one), and a dynamic runtime looks for the address of its shadow memory at startup, walking the process's VM regions.
For a Carrot binary on the macOS runners that search does not finish: the program prints the runtime's first
initialization line and then hangs before `main`, with or without this project's own signal handling. Until the
runtime starts there, `--sanitize=address`, `--sanitize=thread`, and `carrot fuzz` are usage errors on macOS rather
than a hang, and `undefined` — the checks Carrot generates itself — still runs.

## Known limitations

### Windows

- **Linking needs the MSVC build tools and a Windows SDK.** Install Build Tools for Visual Studio with the
  "Desktop development with C++" workload, which includes both. A Developer Command Prompt is not needed: when `LIB`
  is not set, the driver finds the installation through `VCINSTALLDIR` or `vswhere.exe`, takes its default MSVC tools
  version and the newest Windows SDK (or the ones `WindowsSDKVersion` names), passes their `libd` (or `librm64`)
  directories to the linker as `/LIBPATH:`, and runs `lld-link`, or that installation's `link.exe`, unless `CARROT_CC`
  names a compiler driver to link through (`spec/build-tool.md`, BT13).
  Without an installation, the link fails with an error that says what is missing and how to install it (issue #826).
- **No source-level debugging and no symbolized backtraces.** `-g` emits LLVM debug metadata, but MSVC's `link.exe`
  keeps no DWARF sections in the image and the driver produces no PDB, so a debugger has no source lines and a
  panic backtrace prints bare addresses. `carrot_test_driver check_debug_info` skips its DWARF-section and gdb checks on
  Windows, and `tests/m02_basics/panic_backtrace_names.ct` is skipped there. The metadata is still emitted
  (`--emit-ir` shows it), so the gap is the debug-information format (CodeView/PDB), not the front end.
- **`--lto` and `--pgo-generate` need an LLVM compiler driver.** MSVC `cl` rejects both, and the Windows CI job does
  not set `CARROT_CC=clang`, so neither path is tested there. `--pgo-use` compiles the profile through `opt` and
  `llc` and then links normally; it is not exercised on Windows either.
- **The size budget is not enforced.** `--strip` maps to `/OPT:REF /OPT:ICF` and the program runs the same, but
  `carrot_test_driver check_build_flags` enforces its 144 KiB and 512 KiB budgets only on Linux and macOS.
- **Exit statuses are truncated to 8 bits**, and an abort is only required to be abnormal. `carrot run` passes a
  Windows status through after truncation (a non-zero status stays non-zero); the `//@ run-abort` tests assert an
  abnormal end on every platform rather than a particular status, because POSIX's SIGABRT status has no Windows
  equivalent.
- **The terminal path of the output buffer is not exercised.** Standard output is block buffered, and line
  buffered when fd 1 is a terminal. CI always redirects stdout to a pipe or a file, so the `_isatty(1)` decision
  and the line-buffered path are untested everywhere.
- **MinGW and clang-cl are untested in CI.** The driver recognizes an MSVC-style driver by its name (`cl` or `cl.exe`)
  and passes MSVC arguments; another Windows toolchain is neither supported nor tested.
- **Binary mode is implemented and checked.** The runtime switches fds 0-2 with `_setmode` and opens files with
  `rb`/`wb`, so there is no newline translation. `carrot_test_driver check_platform_support` proves both on the Windows job
  by inspecting the raw bytes. The conformance suite alone could not: a text-mode round-trip through the same API,
  and the runner's `\r\n` normalization of stdout, hide the translation.

### `carrot bindgen`

- **libclang is a run-time dependency of that one command.** Nothing else in the compiler links or loads it. The
  CI Linux job installs `libclang-23-dev`, the macOS job gets it with Homebrew's `llvm@23`, and the Windows job with
  the official LLVM 23 archive; a machine without it can build, run, test, format, and lint Carrot, and only
  `carrot bindgen` reports where it looked (exit 2).
- **The golden modules are compared on Linux and macOS only.** They assume a 64-bit, non-MSVC C ABI; the Windows job
  compiles and runs the generated modules instead, which is what checks their declarations and layout assertions.
- **The C-to-Carrot round trip is tested on Linux only.** The executable exports its symbols (`-rdynamic`), which is
  how the C shared library `carrot_test_driver check_bindgen` builds finds the Carrot functions; the same setup is not wired
  for Mach-O and not for MSVC's linker.

### arm64

- **Only macOS arm64 is tested end to end.** The `macos` job proves the target triple, the LLVM backend, the C
  bridge, and the runtime on arm64, and `carrot_test_driver check_platform` asserts that the emitted triple starts with the
  host architecture and that `usize`/`isize` are 64-bit.
- **Linux arm64 and Windows arm64 are untested.** The driver uses the host triple and `carrot_test_driver check_platform`
  recognizes `aarch64`, so no code change is expected, but no job runs the suite there. Windows arm64 would also
  need an arm64 LLVM build; the official archive that CI uses ships x86-64 binaries.
- **macOS x86-64 (Intel) is untested.** `macos-latest` is Apple Silicon, so the Intel path through the same
  toolchain and libc is not exercised.

### Untested libc assumptions

The runtime is generated LLVM IR that calls libc directly, and linking is delegated to the platform's C compiler
driver. Only these libc and CRT implementations are tested:

| Platform | Libc / CRT | Exercised by |
| --- | --- | --- |
| Ubuntu 24.04 | glibc (gcc as `cc`) | `linux` job |
| macOS | libSystem (Apple clang as `cc`) | `macos` job |
| Windows | MSVC UCRT (`cl`) | `windows` job |

Assumptions that only those implementations back:

- **Symbolized backtraces** use `backtrace` and `backtrace_symbols_fd` on Unix. A libc without them fails to link;
  glibc and macOS libSystem provide them, and musl and other libcs are untested.
- **The stack-overflow guard** uses `pthread_getattr_np` and `pthread_attr_getstack` on Linux and
  `pthread_get_stackaddr_np` on macOS, together with `sigaltstack`. These are glibc and libSystem calls; another
  pthread implementation is untested. Windows uses `AddVectoredExceptionHandler` and `SetThreadStackGuarantee`
  instead: the system's default guarantee leaves the filter only a few kilobytes once the exception dispatcher has
  run, so the guard reserves 64 KiB for its own flush and write before it installs the filter.
- **File paths go through `fopen` as bytes.** On Windows that is the CRT's ANSI path API, so a non-ASCII path
  depends on the active code page; UTF-8 paths are not guaranteed to work and are not tested.
- **Output and arguments are bytes.** UTF-8 output is written with `write`/`_write`, and `env.args()` returns the
  CRT's narrow `argv`. A Windows console decodes the output in its active code page, and a non-ASCII argument
  depends on the same code page; neither is tested, because CI redirects output and passes ASCII arguments.
- **`process.run` uses `system`**, so the command is interpreted by the host shell (`/bin/sh -c` or `cmd.exe /C`);
  quoting, built-ins, and available commands differ. The tests use `exit N`, which both shells provide.
- **Allocation, string, and output calls** are `malloc`, `realloc`, `free`, `memcpy`, `memcmp`, `strlen`,
  `write`/`_write`, and `abort`; the test dispatcher reads its index with `atoi`. These are portable C, but only
  the CRTs above are exercised.
- **The stack guard covers the main thread only.** The tasks of stage 1 (not implemented) would need their own
  guard.
- **Static linking, musl, BSD, and other Unix systems are untested.** The link step is the platform `cc` with its
  default flags, so its behavior there is unknown.

### Tasks and threads

`std.task` and `std.thread` (stage 2.1, `spec/tasks.md`) sit on a small runtime written as LLVM IR text
(`crates/carrot_codegen/src/taskrt/`): POSIX threads, locks, and `mmap`-ed task stacks with an inline-assembly
context switch on Linux and macOS (x86-64 and arm64), and threads, slim locks, and fibers on Windows. The Linux
x86-64 path is the one that has been run; the macOS, arm64, and Windows paths follow the same contracts but their first
run is the CI jobs for those platforms, and `tests/s2_tasks` is the check. Constants that differ per system (the
`mmap` flags, the layout of `stack_t`, the name of the processor-count query) are filled in per target by
`taskrt.rs`.

`std.channel` (stage 2.2, `spec/channels.md`) adds no runtime of its own: a channel is Carrot code that waits through the
scheduler's lock, parking, and condition variable, so it runs wherever tasks do. `tests/s2_channels` is its check, and
its stress tests run 20 times in every CI job's debug and release profiles.

The atomics, `Mutex<T>`, `RwLock<T>`, and the atomic `Shared<T>` count (stage 2.3, `spec/shared.md`) use LLVM's atomic
instructions, which every supported target lowers natively, and the scheduler's lock and waiters, so they run wherever
tasks do. `tests/s2_shared` is their check, and its stress tests run 20 times in every CI job's debug and release
profiles.

The reactor of stage 2.4 (`spec/io.md`) has one implementation per family: `epoll` with an `eventfd` on Linux,
`kqueue` with an `EVFILT_USER` event on macOS, and a completion port with a `WSAPoll` readiness wait and a loopback
UDP wakeup on Windows (`crates/carrot_codegen/src/taskrt/reactor_*.ll`). The socket calls use the platform's C
library (Winsock on Windows, where `ws2_32` is linked), and the helper pool and timers are the same code everywhere.
Each backend is exercised by the CI job for its family: `tests/s2_io` runs in the Linux, macOS, and Windows jobs, and
its stress tests run 20 times in each job's debug and release profiles.

### Not platform-specific

Language-level gaps and correctness issues that apply everywhere are tracked in [`spec/e9000-audit.md`](../spec/e9000-audit.md) (for example, moving a non-`Copy` value through a runtime index is rejected with E9000). They are not repeated here.

## The checked example

A `usize` is 64 bits on every supported platform, which is how the runtime sizes pointers, lengths, and indexes:

<!-- check-docs: stdout=18446744073709551615 -->
```carrot
fn main() {
    let max: usize = 18446744073709551615
    println(max.to_string())
}
```
<!-- /check-docs -->

`carrot_test_driver check_platform_support` compiles and runs this program on every CI job and compares the output, and
`carrot_test_driver check_platform` asserts the same width through a literal that only a 64-bit type can hold.

## Checking a host

From a clean checkout, after `cargo build`:

```console
$ target/carrot_test_driver check_platform_support
$ target/carrot_test_driver check_platform
$ target/carrot_test_driver
```

`carrot_test_driver check_platform_support` checks this page, binary-safe output and file I/O, and the example above;
`carrot_test_driver check_platform` checks the host triple and the pointer width; `tests/driver` runs the conformance
suite in the debug profile (add `--release` for the release profile). CI runs all three, and the suite in both
profiles, on every platform. The console blocks on this page are illustrative; the scripts are the checked part.
