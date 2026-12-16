# `metrics`

Counters, gauges, and histograms with labels, Prometheus text exposition through the HTTP server,
OTLP export of metrics and `log` tracing spans over HTTP and gRPC, and a process-metrics collector.

Package version `0.1.0`. Import it with `use metrics`. See `spec/metrics.md` for the full specification.

## Surface

| Item | Signature |
| --- | --- |
| `metric.Label` | `struct Label : Clone, Eq, Debug` |
| `metric.Label.new` | `fn new(key: str, value: str): Label` |
| `metric.label` | `fn label(key: str, value: str): Label` |
| `metric.Counter` | `struct Counter : Clone` |
| `metric.Counter.new` | `fn new(name: str, help: str): Counter` |
| `metric.Counter.label` | `fn label(self, key: str, value: str): Counter` |
| `metric.Counter.name` | `fn name(&self): str` |
| `metric.Counter.help` | `fn help(&self): str` |
| `metric.Counter.labels` | `fn labels(&self): List<Label>` |
| `metric.Counter.inc` | `fn inc(&self)` |
| `metric.Counter.add` | `fn add(&self, amount: u64)` |
| `metric.Counter.value` | `fn value(&self): u64` |
| `metric.Gauge` | `struct Gauge : Clone` |
| `metric.Gauge.new` | `fn new(name: str, help: str): Gauge` |
| `metric.Gauge.label` | `fn label(self, key: str, value: str): Gauge` |
| `metric.Gauge.name` | `fn name(&self): str` |
| `metric.Gauge.help` | `fn help(&self): str` |
| `metric.Gauge.labels` | `fn labels(&self): List<Label>` |
| `metric.Gauge.set` | `fn set(&self, value: f64)` |
| `metric.Gauge.add` | `fn add(&self, delta: f64)` |
| `metric.Gauge.sub` | `fn sub(&self, delta: f64)` |
| `metric.Gauge.inc` | `fn inc(&self)` |
| `metric.Gauge.dec` | `fn dec(&self)` |
| `metric.Gauge.value` | `fn value(&self): f64` |
| `metric.Histogram` | `struct Histogram : Clone` |
| `metric.Histogram.new` | `fn new(name: str, help: str): Histogram` |
| `metric.Histogram.with_buckets` | `fn with_buckets(name: str, help: str, bounds: [f64]): Histogram` |
| `metric.Histogram.label` | `fn label(self, key: str, value: str): Histogram` |
| `metric.Histogram.name` | `fn name(&self): str` |
| `metric.Histogram.help` | `fn help(&self): str` |
| `metric.Histogram.labels` | `fn labels(&self): List<Label>` |
| `metric.Histogram.observe` | `fn observe(&self, value: f64)` |
| `metric.Histogram.count` | `fn count(&self): u64` |
| `metric.Histogram.sum` | `fn sum(&self): f64` |
| `metric.Histogram.bounds` | `fn bounds(&self): List<f64>` |
| `metric.Histogram.bucket_counts` | `fn bucket_counts(&self): List<u64>` |
| `otlp.OtlpProtocol` | `enum OtlpProtocol : Copy, Clone, Eq, Debug` |
| `otlp.MetricsError` | `error enum MetricsError : Clone, Eq, Debug` |
| `otlp.OtlpExporter` | `struct OtlpExporter : Clone` |
| `otlp.OtlpExporter.new` | `fn new(endpoint: str, protocol: OtlpProtocol, service_name: str): OtlpExporter` |
| `otlp.OtlpExporter.http` | `fn http(endpoint: str, service_name: str): OtlpExporter` |
| `otlp.OtlpExporter.grpc` | `fn grpc(endpoint: str, service_name: str): OtlpExporter` |
| `otlp.OtlpExporter.service_name` | `fn service_name(self, service_name: str): OtlpExporter` |
| `otlp.OtlpExporter.encode_metrics` | `fn encode_metrics(&self, registry: &Registry): List<u8>` |
| `otlp.OtlpExporter.encode_span` | `fn encode_span(&self, span: &Span): List<u8>` |
| `otlp.OtlpExporter.encode_record_spans` | `fn encode_record_spans(&self, record: &Record): List<u8>` |
| `otlp.OtlpExporter.close_idle` | `fn close_idle(&self)` |
| `otlp.OtlpExporter.export_metrics` | `fn export_metrics(&self, registry: &Registry): Result<(), MetricsError>` |
| `otlp.OtlpExporter.export_span` | `fn export_span(&self, span: &Span): Result<(), MetricsError>` |
| `otlp.OtlpExporter.export_record_spans` | `fn export_record_spans(&self, record: &Record): Result<(), MetricsError>` |
| `otlp.OtlpExporter.export_spans` | `fn export_spans(&self, spans: &List<Span>): Result<(), MetricsError>` |
| `process.ProcessMetrics` | `struct ProcessMetrics : Copy, Clone, Debug` |
| `process.process_metrics` | `fn process_metrics(): ProcessMetrics` |
| `process.ProcessCollector` | `struct ProcessCollector : Clone` |
| `process.ProcessCollector.new` | `fn new(registry: &Registry): ProcessCollector` |
| `process.ProcessCollector.refresh` | `fn refresh(&self)` |
| `registry.PROMETHEUS_CONTENT_TYPE` | `const PROMETHEUS_CONTENT_TYPE: str = "text/plain; version=0.0.4; charset=utf-8"` |
| `registry.Registry` | `struct Registry : Clone` |
| `registry.Registry.new` | `fn new(): Registry` |
| `registry.Registry.register_counter` | `fn register_counter(&self, metric: Counter): Counter` |
| `registry.Registry.counter` | `fn counter(&self, name: str, help: str): Counter` |
| `registry.Registry.counter_labeled` | `fn counter_labeled(&self, name: str, help: str, labels: &List<Label>): Counter` |
| `registry.Registry.register_gauge` | `fn register_gauge(&self, metric: Gauge): Gauge` |
| `registry.Registry.gauge` | `fn gauge(&self, name: str, help: str): Gauge` |
| `registry.Registry.gauge_labeled` | `fn gauge_labeled(&self, name: str, help: str, labels: &List<Label>): Gauge` |
| `registry.Registry.register_histogram` | `fn register_histogram(&self, metric: Histogram): Histogram` |
| `registry.Registry.histogram` | `fn histogram(&self, name: str, help: str): Histogram` |
| `registry.Registry.histogram_labeled` | `fn histogram_labeled(&self, name: str, help: str, labels: &List<Label>): Histogram` |
| `registry.Registry.histogram_with_buckets` | `fn histogram_with_buckets(&self, name: str, help: str, bounds: [f64]): Histogram` |
| `registry.Registry.render_prometheus` | `fn render_prometheus(&self): String` |
| `registry.Registry.prometheus_handler` | `fn prometheus_handler(&self): PrometheusHandler` |
| `registry.PrometheusHandler` | `struct PrometheusHandler : Clone` |
| `registry.PrometheusHandler.new` | `fn new(registry: &Registry): PrometheusHandler` |

## Examples

```carrot
use metrics

fn main() {
    let registry = metrics.Registry.new()
    let hits = registry.counter("hits_total", "Hits").label("kind", "check")
    hits.add(2)
    println(registry.render_prometheus())
}
```

```carrot
use log
use metrics

fn main() {
    let registry = metrics.Registry.new()
    registry.counter("requests_total", "Requests").inc()
    let span = log.Logger.pretty().span("request").str("route", "/")
    let exporter = metrics.OtlpExporter.http("http://127.0.0.1:4318", "checkout")
    println("{} {}", exporter.encode_metrics(&registry).len(), exporter.encode_span(&span).len())
}
```
