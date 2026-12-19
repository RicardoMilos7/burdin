# Small archived packages

This fixture targets the whole-module codegen path for archives just small enough to have one member. It is not a substitute for the HTTP/JSON/regex build when assessing larger archives. Nothing needs to be fetched: the generated app and its libraries use only standard-library and local path dependencies.

```sh
root=$(mktemp -d)
python3 crates/carrot_bench/fixtures/generate_small_archives.py "$root/fixture"
python3 crates/carrot_bench/compare_driver.py \
    --baseline /path/to/old/carrot --candidate /path/to/new/carrot \
    --source "$root/fixture/app" --expected "$root/fixture/app.stdout" \
    --profile release --jobs 1 --pairs 7 --output "$root/release.json"
```

The harness checks the exact output of every executable. Use a generated fixture directory for only one benchmark process at a time: `carrot build` can create the app's lockfile. Generate the same source with `--packages 1` for the one-library control. Compare equivalent profiles, and run baseline against itself first to establish run-to-run noise. Report `elapsed_ms`, sum of user+system `cpu_ms`, and `max_rss_kib` separately. The reported `phase library code` values are elapsed since each archive's planning started, not exclusive worker CPU times; do not sum them.

Before treating a result as evidence, check that each timed `perf_archive_*` job really makes one member. An independent, untimed inspection can use the same baseline binary and profile:

```sh
CARROT_HOME="$root/inspect-home" CARROT_TARGET_DIR="$root/inspect-target" \
    /path/to/old/carrot build --offline -v --release "$root/fixture/app" -o "$root/app"
"$root/app" > "$root/actual.stdout"
cmp "$root/actual.stdout" "$root/fixture/app.stdout"
find "$root/inspect-home/cache/std/libraries" -maxdepth 1 -name 'perf_archive_*.a' -print \
    | while IFS= read -r archive; do printf '%s: ' "$archive"; ar t "$archive" | wc -l; done
```

Expect one number `1` for each of the 24 archives. Use `llvm-ar` instead if that is the host's available archive reader. Initial cold runs also rebuild the much larger `std` archive. To isolate one-unit costs further, build `std-only.ct` with the **same driver and profile**, in each sample's own initially empty home and target, outside the measured interval. Both samples should then build the generated app against a warm `std` archive and cold workload-package archives. A seeded measurement is valid only if logs show new `perf_archive_*` archives and no rebuilt `std` archive. A warm repeated build is a no-op control, not a measure of this optimization.

The paired runner can seed and verify the archives automatically on Linux:

```sh
python3 crates/carrot_bench/compare_driver.py \
    --baseline /path/to/old/carrot --candidate /path/to/new/carrot \
    --source "$root/fixture/app" --expected "$root/fixture/app.stdout" \
    --prewarm-source "$root/fixture/std-only.ct" --expect-small-archives 24 \
    --profile release --jobs 1 --pairs 3 --output "$root/seeded.json"
```

With this option, `cold` means a new build of the app and its local dependencies with `std` prewarmed.
The verification uses the host's `ar` and runs outside the timed interval.
