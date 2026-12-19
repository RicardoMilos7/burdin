# #1524: Avoid one-member archive bitcode round trips

A library with only one codegen unit still applies the existing split policy for naming, linkage and
per-function sections, but it no longer serializes and reads its own bitcode just to reach another LLVM
context. The optimizer, object cache input, object path and library manifest policy are retained.
Multi-unit archives are unchanged by this checkpoint.

## Measured result

Linux x86_64, AMD EPYC 9V74, LLVM 23.1.8, Rust 1.100.0. Compiler drivers built with the Rust `ci`
profile and `CARGO_PROFILE_CI_DEBUG=0`. Control: the #1526 checkpoint; candidate: the same driver
with this one-member path. Three alternating pairs used release mode, one worker, the same source
and a fresh Carrot cache per sample. A standard-library-only build ran **before** timing each sample.
Every timed build produced 24 new local archives, verified to have exactly one member each, and did
not rebuild `std`. Every executable printed the expected `27613`.

| Build metric | Control median | Candidate median | Median paired change |
| --- | ---: | ---: | ---: |
| Elapsed time, new local archives | 4.401 s | 4.144 s | -5.4% |
| CPU time, new local archives | 4.395 s | 4.136 s | -5.7% |
| Peak RSS, new local archives | 354.82 MiB | 353.84 MiB | -0.02% |

All three paired builds took less elapsed time (5.2%–6.4%). Peak memory was effectively unchanged.
The repeated, fully cached build is a no-op control, not a measure of this change. This result is for
many **small** libraries, not large archives, fresh standard-library builds, or every Carrot program.

See [the reproducible fixture and command](../crates/carrot_bench/fixtures/small-archives.md).
Five split tests passed, including a comparison of the pre-optimization bitcode cache input between
the original-context and round-trip paths at O0, O1 and O3, for both ordinary and archive builds.
An earlier attempt to clone and prune each multi-unit module serially passed its split tests but was
rejected: on the separate HTTP/JSON/regex workload it roughly doubled cold build time and used more RAM.
