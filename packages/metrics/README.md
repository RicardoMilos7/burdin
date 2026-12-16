# `metrics`

Counters, gauges, and histograms with labels, Prometheus exposition, OTLP export, and
process metrics for Carrot (issue #564).

`metrics` is an official package: import it with `use metrics` without adding it to
`carrot.toml`. Metric updates use atomics, so a handle can be cloned and updated from
several tasks or threads.

## Quick Start

```carrot
use metrics

fn main() {
    let registry = metrics.Registry.new()
    let requests = registry.counter("http_requests_total", "Total HTTP requests")
        .label("method", "GET")
        .label("status", "200")
    requests.add(3)

    let depth = registry.gauge_labeled(
        "queue_depth",
        "Queued jobs",
        &List.from([metrics.label("queue", "default")]),
    )
    depth.set(7.0)

    let latency = registry.histogram_labeled(
        "request_seconds",
        "Request latency",
        &List.from([metrics.label("route", "/")]),
    )
    latency.observe(0.12)
    latency.observe(1.75)

    print(registry.render_prometheus())
}
```

## Prometheus over HTTP

`Registry.prometheus_handler()` returns an `http.Handler` serving the text exposition
format (`text/plain; version=0.0.4; charset=utf-8`) for `GET` and `HEAD`:

```carrot
use http
use http.{Server}
use metrics

fn main() {
    let registry = metrics.Registry.new()
    registry.counter("up_total", "Up checks").inc()
    let server = Server.bind("127.0.0.1:0").unwrap()
    let addr = server.local_addr()
    let handler = registry.prometheus_handler()
    let shutdown = server.shutdown_handle()
    let worker = task.spawn(|| { let _ = server.serve(handler) })
    println("scrape http://{}/metrics", addr)
    shutdown.shutdown()
    worker.join()
}
```

## OTLP Export

`OtlpExporter` encodes metrics and tracing spans as OTLP protobuf messages. HTTP export
posts to `/v1/metrics` and `/v1/traces`; gRPC export calls
`/opentelemetry.proto.collector.metrics.v1.MetricsService/Export` and
`/opentelemetry.proto.collector.trace.v1.TraceService/Export`.

```carrot
use log
use metrics

fn main() {
    let registry = metrics.Registry.new()
    let hits = registry.counter("requests_total", "Requests")
    hits.inc()

    let logger = log.Logger.pretty()
    let span = logger.span("request").str("route", "/health")
    let exporter = metrics.OtlpExporter.http("http://127.0.0.1:4318", "checkout")
    let metrics_body = exporter.encode_metrics(&registry)
    let trace_body = exporter.encode_span(&span)
    println("{} metric bytes, {} trace bytes", metrics_body.len(), trace_body.len())
}
```

## Process Metrics

`ProcessCollector.new(&registry)` registers and updates `process_cpu_seconds`,
`process_resident_memory_bytes`, and `process_open_file_descriptors`. Call `refresh()`
before scraping or on a timer.

```carrot
use metrics

fn main() {
    let registry = metrics.Registry.new()
    let collector = metrics.ProcessCollector.new(&registry)
    collector.refresh()
    let snapshot = metrics.process_metrics()
    println("resident bytes: {}", snapshot.resident_memory_bytes)
}
```

## Tests

- `packages/metrics/src/tests.ct` — unit tests, concurrency, Prometheus exposition and HTTP server,
  OTLP HTTP/gRPC in-process servers, and process metrics.
- `tests/metrics/vectors.tsv` — known-answer vectors for metric values, buckets, labels, and floats.
- `tests/metrics/prometheus.golden` — golden Prometheus text exposition.
- `tests/driver/src/programs/metrics.txt` — conformance fixture run by
  `target/carrot_test_driver check_metrics`.
