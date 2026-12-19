# #1486: Experimental Cranelift development backend

The optional `cranelift` Cargo feature adds native Linux scalar compilation to
`carrot build --backend cranelift` and `carrot run --backend cranelift`. `carrot run --jit`
uses Cranelift in a child process without producing an object or invoking the system linker.
LLVM is still the default, and remains the only release backend.

This is a checkpoint, not a backend parity claim. It supports a single source file, scalar data and
references, control flow, direct calls and literal output. Programs outside the checked subset
are errors, not silent LLVM fallbacks. Package builds, broad runtime and FFI coverage, full panic
backtraces, non-Linux targets, and `carrot test --jit` are not implemented here.

## Measurements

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
