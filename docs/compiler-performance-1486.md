# #1486: Experimental Cranelift development backend

The optional `cranelift` Cargo feature adds native Linux scalar compilation to
`carrot build --backend cranelift` and `carrot run --backend cranelift`. `carrot run --jit`
uses Cranelift in a child process without producing an object or invoking the system linker.
LLVM remains the only release backend. On x86-64 Linux, a feature-enabled driver tries Cranelift
AOT automatically for a conservative subset of standalone dev programs. `--backend llvm`
always selects LLVM; JIT is never automatic.

This is a checkpoint, not a backend parity claim. It supports a single source file, scalar data and
references, control flow, direct calls and literal output. Explicit selection also supports nonempty local
arrays of plain scalar elements initialized with list literals, with constant in-range reads and writes.
The limit is 4 KiB per array and 16 KiB per function. Whole-array copies and assignments are supported
between same-type named locals; they do not alias. Dynamic indices are limited to the separate
canonical-runtime AOT probe described below. Repeat syntax, aggregate expressions, array parameters
and returns still require LLVM. An element can be borrowed as a scalar place. Explicit
Cranelift rejects programs outside the checked subset. Automatic selection falls back
within the same checked frontend and uses a separate executable cache key. It is narrower than
explicit mode: local arrays, potentially trapping integer operations, assertions, early or repeated
output, and deep or recursive calls use LLVM to preserve runtime behaviour. Package builds, broad runtime and FFI coverage, full panic
backtraces and `carrot test --jit` are not implemented here. See the native macOS preview below and the
[Windows MSVC x64 preview](cranelift-windows-preview.md) for bare AOT on other hosts.

## Explicit-mode measurements

These measurements predate automatic selection and use checked arithmetic and assertions.
The conservative automatic policy does not select Cranelift for these exact fixtures.

Linux x86_64, AMD EPYC 9V74, LLVM 23.1.8, Cranelift 0.125.4, Rust 1.100.0. All modes ran on
the same feature-enabled driver, built in Rust's `ci` profile with CI debug info disabled.
Each case used one job, nine rotating trials, warmed compiler caches and a source edit per trial.
Every run checked the same expected stdout. Measured wall time includes compilation and the small
program's execution. Values below are medians, with no samples removed.

| Fixture | LLVM | Cranelift AOT | Cranelift JIT |
| --- | ---: | ---: | ---: |
| 8 scalar functions | 84.17 ms | 48.42 ms | 47.40 ms |
| 120 scalar functions | 117.68 ms | 77.08 ms | 78.67 ms |
| Peak RSS, 8 functions | 86.98 MiB | 77.99 MiB | 77.90 MiB |
| Peak RSS, 120 functions | 92.06 MiB | 80.91 MiB | 80.84 MiB |

Median paired wall-time changes against LLVM were -42.0% and -31.2% for AOT, and -49.8% and -33.7%
for JIT, on the 8- and 120-function fixtures respectively. Individual startup samples varied;
this does not show a consistent JIT advantage over Cranelift AOT. It also does not measure large
package builds, cached runs of an unchanged executable, or the execution speed of larger programs.
A three-trial confirmation on the integrated branch's 120-function build measured 114.29 ms
for LLVM, 78.77 ms for AOT, and 75.33 ms for JIT, with the same checked output.

```sh
cargo build --locked --profile ci -p carrot_driver --features cranelift
python3 crates/carrot_bench/compare_development.py target/ci/carrot /tmp/carrot-clif-small.json --functions 8
python3 crates/carrot_bench/compare_development.py target/ci/carrot /tmp/carrot-clif-large.json --functions 120
```

Seven focused backend tests and three driver integration tests exercised codegen parity, computed
reference evaluation order, short writes, unsupported program rejection, and execution of actual
JIT output without a system C compiler. Full conformance and release-backend replacement were
not part of this checkpoint.

## Automatic selection on x86-64 Linux

The x86-64 GNU/Linux release packager enables the backend; source builds can enable the same
behavior with `--features cranelift`. Eligible standalone dev builds then use Cranelift AOT
automatically. The automatic subset is narrower than the explicit preview: it excludes
potentially trapping arithmetic, recursion, nonterminal output and other cases with different
runtime behavior. The ordinary checked front end runs once; a declined program continues
through LLVM. Use `--backend llvm` to override selection. Release builds and tests still use
LLVM, and JIT is never automatic.

An eligible workload of 120 bounded bitwise functions and a String/formatting workload that
must fall back were tested against explicit LLVM in the same binary. Every run matched stdout,
and the verbose runs confirmed which backend was actually selected. The stronger repeat ran
nine alternating pairs on one pinned Linux CPU with warm libraries, and two alternating cold
pairs with fresh Carrot caches. These fixtures differ from the explicit-preview fixtures above.

| Workload and cache state | Explicit LLVM | Automatic mode | Median paired change |
| --- | ---: | ---: | ---: |
| Eligible scalar, warm edit-and-run | 84.83 ms | 50.39 ms | -41.4% |
| Eligible scalar, unchanged file | 11.01 ms | 10.95 ms | -0.2% |
| LLVM fallback, warm edit-and-run | 79.82 ms | 79.65 ms | -0.2% |
| LLVM fallback, unchanged file | 11.94 ms | 11.18 ms | -4.7% |
| Eligible scalar, cold | 10.45 s | 1.23 s | -88.2% |
| LLVM fallback, cold | 10.11 s | 10.19 s | +0.8% |

All nine eligible warm edited runs improved. The unchanged and fallback timings vary at these
scales; these tests check that the existing warm cache and LLVM fallback still work, not that
the fallback got faster. The eligible cold result avoids building the native std archive; it is
not an isolated codegen comparison. Drivers using a bundled archive won't have the same baseline.

```sh
taskset -c 2 python3 crates/carrot_bench/compare_automatic_backend.py   target/ci/carrot /tmp/carrot-auto-warm.json --rounds 9
taskset -c 2 python3 crates/carrot_bench/compare_automatic_backend.py   target/ci/carrot /tmp/carrot-auto-cold.json --rounds 2 --cold-only
```

All seven focused backend tests and five CLI tests passed, including automatic selection,
explicit LLVM, same-output fallback, and unchanged-file cache reuse without invoking a
linker. JIT for `carrot test` and full backend parity remain open.
The release packager was compiled, the CI and required all-feature offline dependency audits passed,
and the explicit AOT/JIT smoke source ran on the feature-enabled driver. A complete packaged
archive and cross-platform release reproducibility run were not performed in this check.

## Local Copy arrays and CI parity

Explicit Cranelift AOT and JIT now run the same bounded local-array fixture as LLVM,
checking initialization order, scalar mutation and element borrows. On one pinned Linux
x86-64 CPU, with one compiler job and nine rotating warm edit-and-run trials, median
wall time was **77.21 ms for LLVM, 41.78 ms for Cranelift AOT, and 37.13 ms for JIT**.
The median paired changes were −44.7% and −52.0% respectively. Median peak RSS
was 87.0, 77.9, and 77.5 MiB. All trials checked the same stdout and the expected
backend trace. This is compile-and-run latency for one small fixture, not a standalone
program throughput measurement or a reason to enable array support automatically.

```sh
taskset -c 2 python3 crates/carrot_bench/compare_development.py \
  target/ci/carrot /tmp/carrot-clif-arrays.json --jobs 1 --rounds 9 \
  --source crates/carrot_driver/tests/dev_backend_cases/local_arrays.ct \
  --expected-line 'array parity'
```

The existing Linux x86-64 CI step now exercises exact output, status, and backend
selection for six positive fixtures, plus explicit rejection of two checked programs
still outside the preview. All nine focused backend tests and twelve CLI tests passed
locally. The hosted CI job was not run for this checkpoint.

Named local array copies and assignments add independent stack storage, not borrowed
aliases or an aggregate calling convention. The copy fixture checks small and larger
snapshots, assignment and self-assignment, and preservation of floating-point bits.
In the same nine-trial warm edit-and-run comparison, medians were **78.88 ms LLVM,
42.94 ms Cranelift AOT, and 37.63 ms Cranelift JIT** (paired changes −46.6% and −52.9%).
The exact-output and backend checks passed; all 11 backend tests and the added
end-to-end array-copy case passed locally. This is coverage of a new source fixture,
not a speedup over the previous Cranelift version, which could not compile it.

## Canonical process runtime probe

On native x86-64 GNU/Linux, an internal AOT-only experiment
(`CARROT_CRANELIFT_RUNTIME_EXPERIMENT=1` with explicit `--backend cranelift`)
links typed helpers from Carrot's existing process runtime. User code is still
generated by Cranelift; the small separate runtime object currently uses the LLVM emitter.
The probe matches ordinary stdout and stderr buffering/flush behavior and the literal
panic header, source snippet, and exit status in the focused fixtures. It does not provide
full frame walking or panic diagnostics for checked arithmetic. Automatic AOT and JIT
do not select the canonical runtime experiment.

Nine rotating warm edit-and-run trials on one pinned Linux x86-64 CPU, one compiler
job, one feature-enabled driver, and the same checked output per backend:

| Fixture | LLVM | Bare Cranelift AOT | Canonical-runtime Cranelift AOT |
| --- | ---: | ---: | ---: |
| Repeated literal output | 77.30 ms | 41.91 ms | 45.99 ms |
| 120 bitwise functions and literal output | 86.31 ms | 47.87 ms | 52.08 ms |

The canonical path was about 39–40% faster than LLVM by paired wall time, but
about 9% slower than bare AOT. Median peak RSS increased about 10 MiB over bare
AOT, close to the LLVM build. Neither comparison is compiled-program throughput
or a general backend parity claim. Runtime support is generated afresh in these
measurements; the cost is why this remains an explicit experiment.

```sh
taskset -c 2 python3 -B crates/carrot_bench/compare_canonical_runtime.py \
  target/ci/carrot /tmp/carrot-canonical-runtime.json
```

The canonical probe also supports dynamic `usize` indices into directly named local
scalar arrays. It evaluates the index once, performs the unsigned extent check before
forming the address, and uses the existing runtime bounds error on failure. Tests
compare read, write, compound assignment, and element borrowing; out-of-range diagnostics
preserve the complete index, including the full-width 64-bit value. Bare AOT, automatic
selection, and JIT still do not accept dynamic indices.

On the exact dynamic array parity fixture, nine alternating warm edit-and-run trials
measured **80.07 ms LLVM versus 49.73 ms canonical Cranelift AOT** (median paired
−39.8%, with exact output and backend checks). Median peak RSS was 87.5 and 88.3 MiB
respectively. This measures the new coverage of a small program, not the throughput
of heavier array workloads. The benchmark command above includes this fixture.

## Native macOS bare AOT preview

A feature-enabled source build accepts explicit `--backend cranelift` for a
standalone dev source on native x86-64 or ARM64 macOS. It emits Mach-O using the
host Darwin calling convention and uses the existing native linker. The bare
preview has the same restricted source coverage as the Linux bare AOT path.
Cranelift JIT remains Linux-only, and automatic selection and release packaging are
unchanged. The separate canonical-runtime AOT probe can be selected explicitly on
these Mac targets as well. It uses the existing Darwin process runtime for buffered
output and bounds panics; this does not add native unwind/frame parity.

The existing macOS CI unit job checks that LLVM and explicit Cranelift both
produce linked native Mach-O executables with equal outputs. The Linux object
test is not a native macOS run; it checks serialized x86-64 Mach-O object headers,
entry ABI, imports and relocations. Native Apple linking and execution are
pending the CI run.

## Literal-backed immutable string views

The canonical-runtime AOT path supports a local immutable `str` backed by a literal,
including copies to other immutable locals and forwarding to `print`, `println`,
`eprint`, and `eprintln`. It keeps a view as a pointer plus byte length, without
allocation. Mutable views, arbitrary argument/return types, and owned strings
still require LLVM. The Linux differential test checks shadowing, UTF-8 bytes,
embedded NULs, and stdout/stderr output. The same fixture is wired into the
existing native Mac and Windows parity tests.

Nine rotating warm edit-and-run trials on one pinned Linux x64 CPU gave
**80.80 ms LLVM vs. 47.94 ms canonical Cranelift AOT** (−41.2% paired).
Peak RSS was 87.3 vs. 88.0 MiB. This is coverage of a new source fixture,
not a new speedup for programs previously supported by Cranelift.

## Small checked Result values

The explicit canonical-runtime AOT path supports the standard Copy
`Result<(), i32>` as an owned immutable local or a private Cranelift return
value. Construction evaluates each payload once. An exhaustive unguarded
`Ok`/`Err` match preserves the tag even for `Err(0)` and keeps signed payloads
intact. This private representation is not the LLVM or C aggregate ABI.
Owned immutable parameters in direct Cranelift-to-Cranelift calls now use the
same private encoding and the callee initializes its own storage. Borrowed
or mutable parameters, mutable storage, foreign ABI calls, drop glue, and
`AnyError` are outside this preview; `carrot test --jit` is still not implemented.

The Linux differential checks compare both outcomes with LLVM, including the
Unit payload's side effect, and reject larger and borrowed Result forms before
execution. The same positive fixture is in the existing native Mac and Windows
CI harnesses; no native result is claimed here.

Nine alternating warm edit-and-run pairs on a pinned Linux x64 CPU gave medians
**81.91 ms LLVM vs. 47.18 ms canonical Cranelift AOT** (−41.0% paired).
Peak RSS was 87.8 vs. 88.2 MiB. This is coverage of a new source fixture, not a
general aggregate-memory or runtime speedup. The benchmark command above now
includes the small Result case.

The identical private encoding also supports standard Copy `Option<i32>`. The
zero-field `None` and `Some(0)` stay distinct, and the Some payload preserves every
bit of the signed integer. The same ownership and ABI restrictions as for the
small Result apply. Linux checks compare exact LLVM output and verify that bare
AOT and JIT reject the fixture; the Mac and Windows CI harnesses reuse it.

Across nine alternating warm edit-and-run trials on one pinned Linux x64 CPU,
the Option fixture measured **82.51 ms LLVM vs. 48.80 ms canonical Cranelift AOT**
(−39.9% median paired), with similar peak process RSS (88.1 vs. 88.3 MiB).

The direct-call fixture also passes copies of named values and temporary
Result/Option values. Nine pinned Linux x64 warm edit-and-run pairs measured
**79.16 ms LLVM vs. 47.04 ms canonical Cranelift AOT** (−39.9% median paired),
with similar peak process RSS. Native Mac and Windows fixtures use the same
source, but native execution remains pending CI.

For the same exact small Result, `?` now propagates the checked error without
running subsequent statements. The compiler-generated match can bind the Unit
success payload without allocating storage for it. The error branch returns the
original signed payload. This does not enable owned `AnyError` or test JIT.

The propagation fixture measured **77.60 ms LLVM vs. 47.21 ms canonical
Cranelift AOT** across nine alternating pinned Linux x64 warm edit-and-run pairs
(−40.0% median paired), with similar peak process RSS. Both success and early
return stdout matched LLVM exactly. Native macOS and Windows test sources
reuse the fixture; execution awaits CI.
