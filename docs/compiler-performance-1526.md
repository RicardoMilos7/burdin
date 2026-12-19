# #1526: Limit final-program library inliner copies

Optimized builds previously lowered every reachable small archived function for LLVM's inliner. Keep small bodies
reached directly from code the program owns and allow one further, smaller helper layer. Do not recursively expand
the new helpers into more archive bodies. The executable still links the real library definitions. Building the archives themselves retains the
previous policy, as do unoptimized builds. The verbose count is the number of copies emitted, not the number of
successful LLVM inline decisions.

## Compiler measurements

Linux x86_64, AMD EPYC 9V74, nine visible CPUs, Rust 1.100.0, LLVM 23.1.8. Both drivers were built with Rust's
`ci` profile and `CARGO_PROFILE_CI_DEBUG=0`. The control is Carrot main `ffe9af19b2e8`. Three alternating pairs
ran against the same checkout of the HTTP/JSON/regex fixture, offline, with `CARROT_JOBS=6`. Every compiled binary
produced the exact expected output. Cold builds start with fresh Carrot caches; warm builds reuse library archives
but still showed both codegen and link phases. The OS page cache is not cleared.

| Metric | Baseline median | Candidate median | Median paired change |
| --- | ---: | ---: | ---: |
| Cold build | 8.128 s | 8.305 s | +0.8% |
| Cold program codegen phase | 261.47 ms | 169.30 ms | -35.9% |
| Warm build | 398.08 ms | 286.21 ms | -26.5% |
| Warm program codegen phase | 202.81 ms | 102.34 ms | -49.5% |
| Warm driver max RSS | 129.43 MiB | 126.60 MiB | -2.0% |

Every paired warm build improved (23.4%–54.6% less elapsed time). Cold total elapsed ranged from 6.7% faster to
2.6% slower, so there is no reliable cold end-to-end speedup claim. Cold CPU time and RSS were effectively
unchanged. Individual phase times can overlap with archive compilation. The candidate reported 51 copied bodies in
each warm build. Earlier, more aggressive variants regressed a Unicode runtime probe; neither is included here.

```sh
CARROT_PACKAGES="$PWD/packages" python3 crates/carrot_bench/compare_driver.py \
  --baseline /path/to/main/carrot --candidate /path/to/updated/carrot \
  --profile release --jobs 6 --pairs 3 --output /tmp/compare-1526.json
```

## Runtime and correctness checks

Eight release-mode `benches/std` probes ran on one pinned CPU in baseline/candidate/candidate/baseline order.
They cover byte indexing, integer formatting and radix parsing, map upserts, path parsing, and ASCII comparison.
All 32 benchmark executions completed. One run of radix parsing was an outlier (+14.5%); a separate reverse-order
repeat with 30 samples per case did not reproduce it. In that repeat, radix parsing was 0.5% and 1.8% faster,
map upserts 0.5% and 1.5% faster, and ASCII comparison 0.7% and 1.5% slower. This is a startup/build-time
optimization, not a claim that generated programs run faster or that every workload is unchanged.

```sh
cargo test --locked --offline --profile ci -p carrot_codegen \
  --lib emit::library_code::tests
cargo test --locked --offline --profile ci -p carrot_driver --test library_code \
  release_reports_archive_imports_and_runs_the_linked_program
taskset -c 2 carrot bench --release --offline --sample-count 24 --warmup 120 --sample-time 8 \
  --timeout 15000 --format json benches/std 'Bytes.get 1 MiB' 'file_name' 'extension' \
  'components windows' 'i32.parse_radix 1M' 'fmt i64 padded 1M' 'upsert 1M integer keys' \
  'eq_ignore_ascii_case 4 KiB'
```

All four focused codegen tests and the release driver regression passed. The driver regression verifies an
archive-linked executable's output and the presence of the copy metric. Successful inline-decision counts and
the full debug/release conformance and reproducibility jobs were not measured in this checkpoint.
