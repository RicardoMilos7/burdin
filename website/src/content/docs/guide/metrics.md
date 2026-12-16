---
title: Metrics and OpenTelemetry
description: Lock-free counters, gauges, and histograms, Prometheus exposition, OTLP export, and process metrics with the metrics package.
---

The official `metrics` package provides label-aware instruments, Prometheus text exposition, OTLP export,
and a process-metrics collector. Load it with `use metrics`; no `carrot.toml` entry is needed.

## Counters, gauges, and histograms

Metric values are updated with atomics, so clones of a handle can be shared by tasks and threads. Add labels
to a metric before or right after registering it:

```carrot
use metrics

fn main() {
    let registry = metrics.Registry.new()

    let requests = registry.counter("http_requests_total", "Total HTTP requests")
        .label("method", "GET")
        .label("status", "200")
    requests.add(3)

    let depth = registry.gauge("queue_depth", "Queued jobs").label("queue", "default")
    depth.set(7.0)
    depth.add(-1.0)

    let latency = registry.histogram("request_seconds", "Request latency").label("route", "/")
    latency.observe(0.12)
    latency.observe(1.75)
    assert_eq(requests.value(), 3)
    assert_eq(depth.value(), 6.0)
    assert_eq(latency.count(), 2)
}
```

`Histogram.new` uses Prometheus latency buckets from `0.005` to `10` seconds. Use
`Histogram.with_buckets(name, help, bounds)` or `registry.histogram_with_buckets(...)` for your own
inclusive upper bounds.

## Prometheus text exposition

`registry.render_prometheus()` returns the Prometheus text format, and `registry.prometheus_handler()`
returns an `http.Handler` that serves it with `Content-Type: text/plain; version=0.0.4; charset=utf-8`:

```carrot
use metrics

fn main() {
    let registry = metrics.Registry.new()
    let hits = registry.counter("http_requests_total", "Total HTTP requests").label("method", "GET")
    hits.add(2)
    print(registry.render_prometheus())
}
```

```carrot
use http
use http.{Server}
use metrics

fn main() {
    let registry = metrics.Registry.new()
    registry.counter("up_total", "Up checks").inc()

    let server = Server.bind("127.0.0.1:0").unwrap()
    let addr = server.local_addr()
    let shutdown = server.shutdown_handle()
    let handler = registry.prometheus_handler()
    let worker = task.spawn(|| { let _ = server.serve(handler) })

    println("scrape http://{}/metrics", addr)
    shutdown.shutdown()
    worker.join()
}
```

Label values escape backslashes, double quotes, and newlines. Histogram series include cumulative
`_bucket` counts for every finite bound and `+Inf`, plus `_sum` and `_count`.

## OTLP export

`OtlpExporter` encodes metrics and tracing spans as OTLP protobuf messages:

- `OtlpExporter.http(base_url, service_name)` posts metrics to `/v1/metrics` and traces to `/v1/traces`.
- `OtlpExporter.grpc(address, service_name)` calls the standard OTLP `MetricsService/Export` and
  `TraceService/Export` RPCs.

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

The exporter also has `export_metrics(&registry)`, `export_span(&span)`, `export_record_spans(&record)`,
and `export_spans(&spans)`. Metrics use resource attribute `service.name` and scope `carrot.metrics`;
spans from the `log` package use scope `carrot.log` and carry each span frame's fields as attributes.
Call `exporter.close_idle()` to close pooled HTTP connections.

## Process metrics

`process_metrics()` reads the current process's CPU time, resident memory, and open file descriptors
(handles on Windows). `ProcessCollector.new(&registry)` registers them as gauges and refreshes them:

```carrot
use metrics

fn main() {
    let registry = metrics.Registry.new()
    let collector = metrics.ProcessCollector.new(&registry)
    collector.refresh()
    let snapshot = metrics.process_metrics()
    assert(snapshot.resident_memory_bytes > 0)
    assert(registry.render_prometheus().contains("process_resident_memory_bytes"))
}
```

The registered gauges are `process_cpu_seconds`, `process_resident_memory_bytes`, and
`process_open_file_descriptors`.
