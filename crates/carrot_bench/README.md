# Compiler performance benchmarks

Use `cargo bench -p carrot_bench` for generated frontend, codegen, and incremental-query workloads.
Use `compare_driver.py` for end-to-end comparisons of two built Carrot drivers on the same Linux machine:

```sh
CARROT_PACKAGES="$PWD/packages" python3 crates/carrot_bench/compare_driver.py \
  --baseline /path/to/baseline/carrot --candidate /path/to/candidate/carrot \
  --profile release --jobs 6 --pairs 5 --output /tmp/carrot-performance.json
```

The default source imports `http`, `json`, and `regex`, parses a URL without contacting a server, and prints
a fixed result. Both drivers must produce the exact expected stdout with a successful exit and no stderr.
Use `--source` and `--expected` for a different deterministic file fixture. Use the same LLVM, Rust profile,
package sources, link toolchain, and thread count for both drivers; record the exact revisions separately.
The script is a Linux helper for local comparisons, not a required dependency to build or run Carrot.

Each sample builds once with a fresh `CARROT_HOME` and target directory, then repeats the build with
those caches available. These are **Carrot** cold and warm runs; the OS page cache is not cleared. The
warm run still enters the compiler if the executable is not cacheable. Samples run serially and the
order alternates baseline/candidate and candidate/baseline. The JSON reports raw verbose logs, elapsed and
CPU time, maximum RSS in KiB, and phase timings. RSS is Linux's per-build high-water mark, not a sum
of the concurrent memory of all processes. A missing phase is not a zero-duration phase.

Do at least one baseline-versus-baseline run to assess noise, then compare paired medians and ranges rather
than the fastest individual run. Phase timings can overlap when compilation runs in parallel. Do not treat
a codegen-phase speedup as a runtime improvement; use `carrot bench benches/std` for runtime checks,
and the matching conformance suites to check behavior.
