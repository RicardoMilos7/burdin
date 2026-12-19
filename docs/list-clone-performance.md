# Scalar List clone performance

In unoptimized builds, a clone of a nonempty Global list of built-in scalars copies only its
initialized elements with one bounded memory copy. Capacity, allocator size, drop, and empty
list behavior do not change. User-defined types and custom allocators keep the per-element
path. Optimized builds also keep the previous path: an all-profiles experiment regressed
the four-element release workload by 26.3% median paired, despite speeding up dev builds.

The benchmarks time prebuilt binaries, not the compiler. Each case checks stdout and runs
nine alternating pairs on one pinned Linux x86-64 CPU. The dense workload clones a 1 MiB
list 192 times; the tiny workload clones four-element lists 524,288 times. The sparse fixture
clones 17 initialized elements from a large reservation to check that no spare storage is copied.

For reproduction, use baseline and candidate drivers compiled from the parent and this
commit, respectively, with separate Carrot cache directories. Build each fixture with
`carrot build --offline --backend llvm`; include `--release` for the release control.
Then run the comparison against the golden stdout:

```sh
taskset -c 2 python3 crates/carrot_bench/compare_programs.py \
  /tmp/baseline-dense /tmp/candidate-dense \
  crates/carrot_bench/fixtures/list_clone/dense_copy.stdout /tmp/list-clone-dense.json --rounds 9
```

| Fixture | Baseline dev | Bulk-copy dev | Median paired change |
| --- | ---: | ---: | ---: |
| Dense | 45.82 ms | 6.45 ms | −85.9% |
| Tiny | 14.09 ms | 10.73 ms | −23.4% |
| Sparse | 1.30 ms | 1.25 ms | −2.9% (noisy) |

Dense and tiny improved in every pair. Median process RSS was unchanged. Sparse
timings were too variable for a speed claim. In the retained dev-only variant,
the corresponding release comparisons were within the observed timing spread
(about +1.5% paired for dense and +1.9% for tiny). The tiny release fixture's
pre- and post-optimization LLVM IR matched byte for byte; the separately linked
executables were not necessarily byte-identical across clean caches.

Three focused tests passed for independent clone storage, empty/reserved lists,
and a handwritten Clone implementation on a user-defined Copy type.
