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

## Smaller snapshots with `clone_compact()`

`List<T>.clone_compact()` is an explicit choice to keep the elements without the
spare reservation. It clones in order and leaves the source untouched. Regular
`clone()` still keeps capacity. Use ordinary cloning if the copy will immediately
grow into the spare room, or reserve the additional capacity yourself.

In a fixture holding 16 copies of a list with 17 live values in a 16 MiB reservation,
the allocation profiler measured **285,213,064 → 16,779,784 bytes** of peak live
requested heap (272 → 16 MiB, −94.1%). There were 19 allocation events in each
case and no leaks. The original list is included in both totals. Real process RSS
was unchanged: unused reservations need not occupy physical pages. The small
prebuilt runtime samples varied between repeats and do not establish a speedup.

The append control added 32,768 values after each clone. Compact cloning raised
recorded allocation events (including reallocations) from 131 to 1,155, despite
the same one-MiB peak live heap and unchanged process RSS. Its repeat paired
median wall time was about 2% slower. Compact snapshots are not a replacement for
cloning a deliberately pre-reserved buffer.

To reproduce the allocation data on the same driver (the Release binaries for
the separate wall-time check are built without `--profile-alloc`):

```sh
f=crates/carrot_bench/fixtures/list_clone
for case in sparse sparse-compact append_growth append_growth-compact; do
  carrot run --offline --backend llvm --profile-alloc "$f/$case.ct" > /tmp/"$case".stdout
  cmp "$f/${case%-compact}.stdout" /tmp/"$case".stdout
done
```

The focused checks cover independent owned copies, empty reserved sources,
and preservation of a handwritten Clone implementation.
