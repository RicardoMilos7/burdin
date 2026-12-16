# Scalar and SIMD comparisons

`carrot bench benches/simd` measures the same 4096-element dot product and
unsuccessful byte search with scalar and SIMD implementations. Inputs and outputs
pass through `black_box`; benchmark setup and barriers are included in both versions.
Run on the actual deployment target before drawing performance conclusions.

`carrot test benches/simd` checks agreement on empty inputs, partial chunks,
every byte needle, and every prefix of the search input. The float fixture uses
exactly representable sums: lane accumulation groups values differently from a
scalar left fold, so arbitrary floating-point inputs need an appropriate numerical
error tolerance rather than an equality assumption.

For a quick smoke measurement, use:

```
carrot bench benches/simd --warmup 10 --sample-count 10 --sample-time 10
```

Use the default sampling settings for a longer measurement, or `--format json`
to retain the full samples and confidence interval. There is no fixed speedup
budget: LLVM's target, vector legalization, cache behavior, and host load matter.
