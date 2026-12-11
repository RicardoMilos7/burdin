# Sampling CPU profiler (`burdin profile`)

`burdin profile` is a sampling CPU profiler for Burdin programs (issue #1348). It builds the target in the
`profiling` profile (optimized with debug info and frame pointers), runs it with a runtime sampler linked in,
symbolizes the captured stacks, and writes a report (interactive SVG flame graph, folded stacks, speedscope JSON,
or pprof protobuf) along with a text summary of the hottest functions.

The tests are `tests/check_profile.py` and the unit tests in `crates/burdin_driver/src/cpu_profile.rs`.

## PF1. Command line

```
burdin profile [build options] [--freq <hz>] [--format svg|folded|speedscope|pprof] [-o <file>] [-- <args>]
```

- `--freq <hz>`: sampling frequency in Hz (default `999`, range `1..=100000`).
- `--format <fmt>`: output format: `svg` (default), `folded`, `speedscope`, or `pprof`.
- `-o <file>` / `--output <file>`: output file path. When omitted, defaults to `profile.svg`, `profile.folded`,
  `profile.speedscope.json`, or `profile.pb.gz` (or `profile.pb`) according to `--format`.
- `--bench <name>`: profile one benchmark, reusing `--profile-time` (`spec/bench.md`, BN10).
- `--test <name>`: profile one test (builds with `--tests` and runs the matching test).
- `--perf-data <file>`: convert a `perf record` capture (or `perf script` / binary `perf.data` file) of a Burdin
  binary into the selected `--format` with Burdin symbolization, without running the program.
- `-- <args>`: arguments passed to the profiled program.
- Standard build options (`--profile <name>`, `-O<n>`, `--features`, `--no-default-features`, `--all-features`,
  `--locked`, `--offline`, `--example <name>`) are accepted.

## PF2. The `profiling` build profile

`burdin profile` defaults to the built-in `profiling` profile (`spec/profiles.md`, BP1), which inherits `release`
(`opt-level = 2`, `debug-assertions = false`, `overflow-checks = false`, `panic = "abort"`) and sets `debug = true`.
Code generation for `burdin profile` always forces `"frame-pointer" = "all"` on every defined function so the
sampler can walk stacks cheaply and safely without DWARF unwinding.

## PF3. Runtime sampler

The sampler is generated runtime code (`crates/burdin_codegen/src/profrt.rs`), linked into the binary only when
building for `burdin profile`:

- **Linux**: uses `perf_event_open` CPU-clock sampling when permitted (`perf_event_paranoid`), falling back
  automatically to `setitimer(ITIMER_PROF)` + `SIGPROF` when `perf_event_open` is disallowed (or when
  `BURDIN_PROFILE_BACKEND=sigprof` is set).
- **macOS**: uses `setitimer(ITIMER_PROF)` + `SIGPROF`.
- **Windows**: runs a background sampling thread that periodically suspends target threads, reads their register
  context (`GetThreadContext`), walks frame pointers, and resumes them.

Stacks are walked using frame pointers (`rbp` on x86-64, `x29` on aarch64) with alignment and monotonic-stack
bounds checks. Samples are written to a pre-allocated buffer during execution and flushed on process exit to the
trace file named by `BURDIN_CPU_PROFILE_OUT`.

## PF4. Symbolization

Frames are symbolized the same way panic frames are (`spec/debug.md`, DBG2):

- Every reachable Burdin function, generic instance (written in Burdin syntax, e.g. `id<i64>`), and closure is
  resolved via the `-g` frame table (`burdin_rt_frame_info`), giving its Burdin name, source file, and line.
- When DWARF debug info and `llvm-symbolizer` are available, inlined frames and exact call-site line numbers are
  expanded from the binary's debug info.

## PF5. Tasks and threads

- A sample taken on a scheduler worker while running a task is attributed to that task: when `burdin_rt_ctx_entry`
  appears in the stack, the stack is cut at `burdin_rt_ctx_entry` so the flame graph roots at the task's entry
  function instead of the scheduler's frames.
- OS threads are labelled (e.g. `thread <id>`) in formats that support per-thread views (`speedscope`) and in the
  folded/SVG stacks when multiple threads are present.

## PF6. Output formats and text summary

- **`svg`**: self-contained interactive SVG flame graph (no external tool). Includes warm deterministic coloring,
  hover tooltips (function, file:line, self/total samples and percentage), click-to-zoom, Reset Zoom, and embedded
  search (`Ctrl+F` / Search button) that highlights matching frames and reports the matched percentage.
- **`folded`**: one `frame1;frame2;... <count>` line per unique root-first stack, compatible with `flamegraph.pl`
  and `inferno`.
- **`speedscope`**: Speedscope JSON (`https://www.speedscope.app/file-format-schema.json`, `evented`/`sampled`
  profile with shared frame table).
- **`pprof`**: standard `perftools.profiles.Profile` protobuf wire format.
- **Text summary**: printed to stderr after writing the output file, showing total samples and the top functions
  by self and total time.

## PF7. External profilers (`--perf-data`)

`burdin profile --perf-data <file>` reads a Linux `perf` capture (`perf.data` via `perf script` or a `perf script`
text dump), symbolizes Burdin symbols, and emits the requested `--format` and text summary.

## Tests

`tests/check_profile.py` runs fixture programs and checks:

| Check | Covers |
| --- | --- |
| hot/cold fixture gives `hot` the majority of samples on Linux, macOS, and Windows | PF1, PF2, PF3 |
| fallback `SIGPROF` path works on Linux (`BURDIN_PROFILE_BACKEND=sigprof`) | PF3 |
| task fixture shows two tasks rooted at their task entries, not at the scheduler | PF5 |
| generic instances and inlined frames are named in Burdin syntax | PF4 |
| `svg`, `folded`, `speedscope`, and `pprof` output formats validate structurally | PF6 |
| `--bench <name>` and `--test <name>` profile a single bench or test | PF1 |
| `--perf-data <file>` converts a perf capture into the same formats | PF7 |
