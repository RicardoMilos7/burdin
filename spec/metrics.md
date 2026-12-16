# Metrics and OpenTelemetry export (`metrics`)

The `metrics` official package provides label-aware metrics, Prometheus text exposition,
OTLP export for metrics and `log` tracing spans, and a process-metrics collector
(issue #564). The package is loaded with `use metrics`.

## MET1. Lock-free metric types

- `Counter` is a monotonically increasing `u64` value backed by `AtomicU64`; `inc`, `add`, and
  `value` are atomic.
- `Gauge` is an `f64` value stored as an atomic bit pattern; `set` is a store, `add`/`sub`/`inc`/`dec`
  use an atomic compare-and-exchange loop, and `value` is an atomic load.
- `Histogram` holds an `AtomicU64` count, an atomic `f64` sum, and one `AtomicU64` per finite bucket.
  `observe(value)` increments the count, adds to the sum, and increments the first bucket whose inclusive
  upper bound is `>= value`. `Histogram.new` uses the default Prometheus latency bounds
  `0.005, 0.01, 0.025, 0.05, 0.1, 0.25, 0.5, 1, 2.5, 5, 10`; `Histogram.with_buckets` copies and sorts custom
  bounds.
- Every instrument carries `name`, `help`, and a list of `Label` key-value pairs. `label(key, value)` adds
  a label to the metric handle. Labels are shared by clones of the handle, so
  `registry.counter(name, help).label(k, v)` is visible in the registry. Metric updates do not take a lock.
- Counter, gauge, histogram, and span handles can be cloned and shared across tasks and threads.

Tests: `packages/metrics/src/tests.ct` ("counter gauge and histogram update atomically", "metrics shared across tasks
lose no updates"), `tests/metrics/vectors.tsv`.

## MET2. Registry and Prometheus exposition

- `Registry` stores counters, gauges, and histograms behind a mutex-protected registration list; reading a
  snapshot for exposition takes the lock, while updates to registered instruments remain lock-free.
- `render_prometheus()` emits the Prometheus text exposition format:
  - `# HELP <name> <help>` and `# TYPE <name> counter|gauge|histogram` once per name, before its samples;
  - counters and gauges as `<name>{<labels>} <value>`;
  - histograms as `<name>_bucket{...,le="<bound>"}` with cumulative counts for every finite bound and
    `le="+Inf"` for the total, followed by `<name>_sum{<labels>}` and `<name>_count{<labels>}`.
- Label values escape `\` as `\\`, `"` as `\"`, and newline as `\n`. Floats render `NaN`, `+Inf`, `-Inf`, and
  otherwise the standard Carrot float text.
- `PrometheusHandler` implements `http.Handler`: `GET` and `HEAD` return `200` with
  `Content-Type: text/plain; version=0.0.4; charset=utf-8` and the rendered text; other methods return `405`.

Tests: `packages/metrics/src/tests.ct` ("prometheus exposition includes help type labels and buckets",
"prometheus handler serves over the http server"), `tests/metrics/prometheus.golden`, `tests/metrics/vectors.tsv`.

## MET3. OTLP export

`OtlpExporter` encodes OTLP protobuf messages and sends them over one of two transports:

- `OtlpProtocol.HttpProtobuf`: `POST <base>/v1/metrics` and `POST <base>/v1/traces` with
  `Content-Type: application/x-protobuf` through `http.Client`; a non-2xx status is an error.
- `OtlpProtocol.Grpc`: unary calls to
  `/opentelemetry.proto.collector.metrics.v1.MetricsService/Export` and
  `/opentelemetry.proto.collector.trace.v1.TraceService/Export` through `GrpcChannel`.
- The request `Resource` carries `service.name` from the exporter and `telemetry.sdk.name = "carrot"`;
  the instrumentation scope is `carrot.metrics` for metrics and `carrot.log` for traces.
- `export_metrics` encodes each registered counter as an OTLP `Sum` (`is_monotonic = true`, cumulative
  temporality), each gauge as an OTLP `Gauge`, and each histogram as an OTLP `Histogram` with cumulative
  temporality, non-cumulative bucket counts including the overflow bucket, packed bucket counts and
  explicit bounds, sum, count, and labels as attributes.
- `export_span` exports every frame in the span's stack; outer-to-inner frames share a 16-byte trace ID
  derived from the root span ID, use 8-byte big-endian span IDs and parent span IDs, kind `Internal`,
  start/end Unix nanoseconds, and log fields as span attributes. `export_record_spans` exports the frames
  attached to a `log.Record`; `export_spans` combines several spans in one trace request.
- Encoding methods (`encode_metrics`, `encode_span`, `encode_record_spans`) are public for tests and
  inspection. `close_idle()` closes pooled HTTP connections.

Tests: `packages/metrics/src/tests.ct` ("otlp encodes metrics and spans and exports over http",
"otlp exports metrics and spans over grpc"), `tests/driver/src/programs/metrics.txt` suite mode.

## MET4. Process metrics

- `process_metrics()` returns CPU seconds, resident memory bytes, and open file descriptors/handles using
  `getrusage` and `/proc/self/statm`/`/proc/self/fd` on Linux, `getrusage` and `/dev/fd` on macOS, and
  `GetProcessTimes`, `K32GetProcessMemoryInfo`, and `GetProcessHandleCount` on Windows.
- `ProcessCollector.new(&registry)` registers gauges `process_cpu_seconds`,
  `process_resident_memory_bytes`, and `process_open_file_descriptors`, takes an initial snapshot, and
  updates them on `refresh()`.

Tests: `packages/metrics/src/tests.ct` ("process collector exposes cpu memory and file descriptors"),
`tests/driver/src/programs/metrics.txt` suite mode.

## Verification

- `packages/metrics/src/tests.ct` — package unit tests and doc tests (debug and release).
- `tests/metrics/vectors.tsv` — known-answer vectors.
- `tests/metrics/prometheus.golden` — golden Prometheus exposition.
- `target/carrot_test_driver check_metrics` — runs the package tests, builds the fixture app with
  `use metrics`, verifies the official lockfile pin, and runs the fixture's vectors, golden, and live
  HTTP/gRPC suite modes.
