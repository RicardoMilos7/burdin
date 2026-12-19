# Compiler profiling notes

A native Linux x86-64 profiling pass on the #1524 integrated driver used the offline HTTP/JSON/regex
fixture, six compiler workers, release mode, and `-v --timings=json`. Cold cases used separate
fresh Carrot caches; the standalone warm case reused archives. The package cases copied the same
source into a package, then either did not edit it or changed the decoded literal from 42 to 43.
Every resulting executable was checked against that exact output.

| Case | Driver timing report | Frontend | Reported program codegen phase | Native link | Peak RSS (KiB) |
| --- | ---: | ---: | ---: | ---: | ---: |
| Cold, legacy archives | 9,076 ms | 2,390 ms | 235 ms | 178 ms | 769,924 |
| Cold, direct archives | 6,904 ms | 2,068 ms | 3,949 ms | 152 ms | 626,192 |
| Warm archives, standalone rebuild | 268 ms | 40 ms | 103 ms | 98 ms | 133,284 |
| Unchanged package | 8.7 ms | skipped | skipped | skipped | 55,572 |
| Edited package | 303 ms | 46 ms | 111 ms | 99 ms | 135,704 |

These are single diagnostic profiles, not paired benchmark estimates. The standalone sampler
polled driver RSS every 20 ms; the table uses the process high-water mark, not a simultaneous
sum across child processes. The internal timing report excludes some startup overhead.
Archive timers can overlap. In particular, the larger reported program-codegen interval in
direct mode does not imply slower instructions: the representative program codegen unit
remained around 85 ms in paired builds, while the enclosing interval spans time queued
behind archive jobs. Do not sum archive timings or infer CPU cost from elapsed work spans.

After an edit the next sizeable opportunity is the back end and linker, not the executable
no-op path: the executable-cache hit bypasses all three stages. The cold frontend's long "resolve"
interval also spans more than import resolution, including checked-library handling. A separate
incremental import-replay experiment passed 14 incremental tests and one generated fresh-versus-edited
equivalence test, but stock five-pair benchmarks showed no reliable gain (query/small −1.6% paired,
query/large +1.6%); the large fixture did not replay any imports. That implementation was not retained.
An import-heavy fixture would be necessary to evaluate that hypothesis separately.

For a new diagnostic trace, use the same binary and source and preserve the executable stdout for
correctness. Both one worker and several workers are useful: the former reduces overlap, the latter
shows queueing and the wall-time critical path.

```sh
CARROT_HOME="$scratch/home" CARROT_TARGET_DIR="$scratch/target" CARROT_PACKAGES="$PWD/packages" \
  carrot build --release --offline -j 6 -v --timings=json \
  --timings-out "$scratch/build.timings.json" crates/carrot_bench/fixtures/library_build.ct \
  -o "$scratch/program"
```

## Where the program codegen phase waited

The new worker spans record when an item was queued, when a worker started it, and
when the operation returned. In another set of four fresh-cache builds, the same
fixture produced the expected output with both one worker and six workers. Each
row is a single diagnostic profile, not a benchmark estimate.

| Archive mode | Jobs | Total build | Program operation queue | Program operation on worker |
| --- | ---: | ---: | ---: | ---: |
| Legacy | 1 | 37.21 s | 1,093 ms | 119 ms |
| Direct (opt-in) | 1 | 26.08 s | 23,789 ms | 110 ms |
| Legacy | 6 | 8.59 s | 84 ms | 113 ms |
| Direct (opt-in) | 6 | 6.35 s | 3,689 ms | 100 ms |

The direct scheduler put the program behind more archive work, but still finished
the overall build sooner in these traces. Moving the program's position in the
queue solely to make its phase number smaller would not necessarily shorten the
build. At six jobs the direct run recorded 56 operations, versus 108 in the legacy
run, with six actual worker lanes in each. These intervals are elapsed wall time,
not CPU time, and don't capture archive finalization or native linking.
