//! Build timing reports (`carrot build --timings`, `spec/build-tool.md`, BT12, issue #472).
//!
//! Collects per-unit compile and link timings (phases, front-end sub-phases, codegen units, cache hits, and generic
//! monomorphization counts) and writes either a structured JSON report or a Chrome Trace Event Format file.

use carrot_codegen::{CodegenWorkKind, CodegenWorkTiming, CompileJob, Emitted};
use carrot_diag::{Json, json_escape};
use carrot_tir::Program;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The output format requested by `--timings[=<format>]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TimingsFormat {
    Json,
    ChromeTrace,
}

impl TimingsFormat {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "json" => Ok(Self::Json),
            "chrome-trace" => Ok(Self::ChromeTrace),
            other => Err(format!("unknown `--timings` format `{other}` (expected `json` or `chrome-trace`)")),
        }
    }

    pub(crate) fn default_filename(self) -> &'static str {
        match self {
            Self::Json => "carrot-timings.json",
            Self::ChromeTrace => "carrot-timings.trace.json",
        }
    }
}

/// A single front-end sub-phase timing under `parse and check`.
#[derive(Clone, Debug)]
pub(crate) struct SubPhaseTiming {
    pub(crate) name: &'static str,
    pub(crate) duration: Duration,
    pub(crate) files: Option<usize>,
    pub(crate) checked: Option<usize>,
    pub(crate) cached: Option<usize>,
}

/// A single compilation phase timing (`dependencies`, `load`, `build scripts`, `parse and check`, `codegen`, `link`).
#[derive(Clone, Debug)]
pub(crate) struct PhaseTiming {
    pub(crate) name: &'static str,
    pub(crate) start: Duration,
    pub(crate) duration: Duration,
    pub(crate) subphases: Vec<SubPhaseTiming>,
    pub(crate) codegen_units: Vec<Duration>,
}

/// Grouped generic monomorphization counts for one compiled unit.
#[derive(Clone, Debug, Default)]
pub(crate) struct GenericGroupSummary {
    pub(crate) generic: String,
    pub(crate) instances: Vec<String>,
}

/// Monomorphization summary for one compiled unit.
#[derive(Clone, Debug, Default)]
pub(crate) struct GenericInstancesSummary {
    pub(crate) total_functions: usize,
    pub(crate) total_types: usize,
    pub(crate) functions: Vec<GenericGroupSummary>,
    pub(crate) types: Vec<GenericGroupSummary>,
}

impl GenericInstancesSummary {
    pub(crate) fn from_report(report: &carrot_inspect::instances::Report) -> Self {
        let mut total_functions = 0;
        let functions = report
            .functions
            .iter()
            .map(|group| {
                total_functions += group.instances.len();
                GenericGroupSummary {
                    generic: group.generic.clone(),
                    instances: group.instances.iter().map(|inst| inst.name.clone()).collect(),
                }
            })
            .collect();
        let mut total_types = 0;
        let types = report
            .types
            .iter()
            .map(|group| {
                total_types += group.instances.len();
                GenericGroupSummary {
                    generic: group.generic.clone(),
                    instances: group.instances.iter().map(|inst| inst.name.clone()).collect(),
                }
            })
            .collect();
        Self { total_functions, total_types, functions, types }
    }
}

/// Per-unit timing record.
#[derive(Clone, Debug)]
pub(crate) struct UnitTiming {
    pub(crate) target: String,
    pub(crate) name: String,
    pub(crate) kind: &'static str,
    pub(crate) cached: bool,
    pub(crate) cache_kind: Option<&'static str>,
    pub(crate) start: Duration,
    pub(crate) duration: Duration,
    pub(crate) phases: Vec<PhaseTiming>,
    pub(crate) generic_instances: GenericInstancesSummary,
}

#[derive(Debug)]
struct WorkerSpan {
    job: String,
    job_kind: &'static str,
    worker: usize,
    operation: &'static str,
    cgu: Option<(usize, usize)>,
    queued: Duration,
    started: Duration,
    queue: Duration,
    elapsed: Duration,
    success: bool,
}

/// One `carrot build --timings` session across all units built in the invocation.
#[derive(Debug)]
pub(crate) struct Session {
    pub(crate) format: TimingsFormat,
    pub(crate) output_path: PathBuf,
    pub(crate) profile: String,
    pub(crate) started: Instant,
    pub(crate) units: Vec<UnitTiming>,
    codegen_batches: Vec<Vec<WorkerSpan>>,
    pending_phases: Vec<PhaseTiming>,
    post_check_cached: bool,
}

impl Session {
    pub(crate) fn new(format: TimingsFormat, output_path: PathBuf, profile: String) -> Self {
        Self {
            format,
            output_path,
            profile,
            started: Instant::now(),
            units: Vec::new(),
            codegen_batches: Vec::new(),
            pending_phases: Vec::new(),
            post_check_cached: false,
        }
    }

    pub(crate) fn render(&self, total: Duration) -> String {
        match self.format {
            TimingsFormat::Json => self.render_json(total),
            TimingsFormat::ChromeTrace => self.render_chrome_trace(),
        }
    }

    fn render_json(&self, total: Duration) -> String {
        let mut out = String::new();
        let _ = write!(
            out,
            "{{\"schema_version\":1,\"format\":\"json\",\"profile\":\"{}\",\"total_ms\":{},\"units\":[",
            json_escape(&self.profile),
            format_ms_num(total),
        );
        for (ui, unit) in self.units.iter().enumerate() {
            if ui > 0 {
                out.push(',');
            }
            let cache_kind = match unit.cache_kind {
                Some(kind) => format!("\"{}\"", json_escape(kind)),
                None => "null".to_string(),
            };
            let _ = write!(
                out,
                "{{\"target\":\"{}\",\"name\":\"{}\",\"kind\":\"{}\",\"cached\":{},\"cache_kind\":{},\"start_ms\":{},\"duration_ms\":{},\"phases\":[",
                json_escape(&unit.target),
                json_escape(&unit.name),
                json_escape(unit.kind),
                unit.cached,
                cache_kind,
                format_ms_num(unit.start),
                format_ms_num(unit.duration),
            );
            for (pi, phase) in unit.phases.iter().enumerate() {
                if pi > 0 {
                    out.push(',');
                }
                let _ = write!(
                    out,
                    "{{\"name\":\"{}\",\"start_ms\":{},\"duration_ms\":{}",
                    json_escape(phase.name),
                    format_ms_num(phase.start),
                    format_ms_num(phase.duration),
                );
                if !phase.subphases.is_empty() {
                    out.push_str(",\"subphases\":[");
                    for (si, sub) in phase.subphases.iter().enumerate() {
                        if si > 0 {
                            out.push(',');
                        }
                        let _ = write!(
                            out,
                            "{{\"name\":\"{}\",\"duration_ms\":{}",
                            json_escape(sub.name),
                            format_ms_num(sub.duration),
                        );
                        if let Some(files) = sub.files {
                            let _ = write!(out, ",\"files\":{files}");
                        }
                        if let Some(checked) = sub.checked {
                            let _ = write!(out, ",\"checked\":{checked}");
                        }
                        if let Some(cached) = sub.cached {
                            let _ = write!(out, ",\"cached\":{cached}");
                        }
                        out.push('}');
                    }
                    out.push(']');
                }
                if !phase.codegen_units.is_empty() {
                    let total_units = phase.codegen_units.len();
                    out.push_str(",\"codegen_units\":[");
                    for (ci, dur) in phase.codegen_units.iter().enumerate() {
                        if ci > 0 {
                            out.push(',');
                        }
                        let _ = write!(
                            out,
                            "{{\"index\":{},\"total\":{total_units},\"duration_ms\":{}}}",
                            ci + 1,
                            format_ms_num(*dur),
                        );
                    }
                    out.push(']');
                }
                out.push('}');
            }
            out.push_str("],\"generic_instances\":");
            let mut gi = Json::object();
            gi.set("total_functions", Json::Num(unit.generic_instances.total_functions as u64));
            gi.set("total_types", Json::Num(unit.generic_instances.total_types as u64));
            gi.set(
                "functions",
                Json::Arr(
                    unit.generic_instances
                        .functions
                        .iter()
                        .map(|g| {
                            Json::obj([
                                ("generic", Json::str(&g.generic)),
                                ("count", Json::Num(g.instances.len() as u64)),
                                ("instances", Json::Arr(g.instances.iter().map(Json::str).collect())),
                            ])
                        })
                        .collect(),
                ),
            );
            gi.set(
                "types",
                Json::Arr(
                    unit.generic_instances
                        .types
                        .iter()
                        .map(|g| {
                            Json::obj([
                                ("generic", Json::str(&g.generic)),
                                ("count", Json::Num(g.instances.len() as u64)),
                                ("instances", Json::Arr(g.instances.iter().map(Json::str).collect())),
                            ])
                        })
                        .collect(),
                ),
            );
            gi.write(&mut out);
            out.push('}');
        }
        out.push(']');
        if !self.codegen_batches.is_empty() {
            out.push_str(",\"codegen_batches\":[");
            for (batch, spans) in self.codegen_batches.iter().enumerate() {
                if batch > 0 {
                    out.push(',');
                }
                let _ = write!(out, "{{\"index\":{},\"worker_spans\":[", batch + 1);
                for (i, span) in spans.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    let _ = write!(
                        out,
                        concat!(
                            "{{\"job\":\"{}\",\"job_kind\":\"{}\",\"worker\":{},",
                            "\"operation\":\"{}\",\"queued_ms\":{},\"start_ms\":{},\"queue_ms\":{},\"worker_ms\":{},\"success\":{}"
                        ),
                        json_escape(&span.job),
                        span.job_kind,
                        span.worker,
                        span.operation,
                        format_ms_num(span.queued),
                        format_ms_num(span.started),
                        format_ms_num(span.queue),
                        format_ms_num(span.elapsed),
                        span.success
                    );
                    if let Some((index, total)) = span.cgu {
                        let _ = write!(out, ",\"cgu_index\":{index},\"cgu_total\":{total}");
                    }
                    out.push('}');
                }
                out.push_str("]}");
            }
            out.push(']');
        }
        out.push_str("}\n");
        out
    }

    fn render_chrome_trace(&self) -> String {
        let mut events = Vec::new();
        for unit in &self.units {
            let unit_ts = micros(unit.start);
            let unit_dur = micros(unit.duration);
            events.push(Json::obj([
                ("name", Json::str(format!("build: {}", unit.name))),
                ("cat", Json::str("unit")),
                ("ph", Json::str("X")),
                ("ts", Json::Num(unit_ts)),
                ("dur", Json::Num(unit_dur)),
                ("pid", Json::Num(1)),
                ("tid", Json::Num(1)),
                (
                    "args",
                    Json::obj([
                        ("target", Json::str(&unit.target)),
                        ("kind", Json::str(unit.kind)),
                        ("cached", Json::Bool(unit.cached)),
                        ("generic_function_instances", Json::Num(unit.generic_instances.total_functions as u64)),
                        ("generic_type_instances", Json::Num(unit.generic_instances.total_types as u64)),
                    ]),
                ),
            ]));
            for phase in &unit.phases {
                let phase_ts = micros(phase.start);
                let phase_dur = micros(phase.duration);
                events.push(Json::obj([
                    ("name", Json::str(phase.name)),
                    ("cat", Json::str("phase")),
                    ("ph", Json::str("X")),
                    ("ts", Json::Num(phase_ts)),
                    ("dur", Json::Num(phase_dur)),
                    ("pid", Json::Num(1)),
                    ("tid", Json::Num(1)),
                ]));
                let mut sub_ts = phase_ts;
                for sub in &phase.subphases {
                    let sub_dur = micros(sub.duration);
                    events.push(Json::obj([
                        ("name", Json::str(sub.name)),
                        ("cat", Json::str("subphase")),
                        ("ph", Json::str("X")),
                        ("ts", Json::Num(sub_ts)),
                        ("dur", Json::Num(sub_dur)),
                        ("pid", Json::Num(1)),
                        ("tid", Json::Num(1)),
                    ]));
                    sub_ts = sub_ts.saturating_add(sub_dur);
                }
                let total_units = phase.codegen_units.len();
                for (index, dur) in phase.codegen_units.iter().enumerate() {
                    events.push(Json::obj([
                        ("name", Json::str(format!("codegen unit {} of {total_units}", index + 1))),
                        ("cat", Json::str("codegen_unit")),
                        ("ph", Json::str("X")),
                        ("ts", Json::Num(phase_ts)),
                        ("dur", Json::Num(micros(*dur))),
                        ("pid", Json::Num(1)),
                        ("tid", Json::Num((index + 2) as u64)),
                    ]));
                }
            }
        }
        for (batch, spans) in self.codegen_batches.iter().enumerate() {
            for span in spans {
                events.push(Json::obj([
                    ("name", Json::str(format!("{}: {}", span.job, span.operation))),
                    ("cat", Json::str("codegen_worker")),
                    ("ph", Json::str("X")),
                    ("ts", Json::Num(micros(span.started))),
                    ("dur", Json::Num(micros(span.elapsed))),
                    // Each pool's worker indices are local to that invocation, not OS thread IDs.
                    ("pid", Json::Num((batch + 2) as u64)),
                    ("tid", Json::Num(span.worker as u64)),
                    (
                        "args",
                        Json::obj([
                            ("job", Json::str(&span.job)),
                            ("job_kind", Json::str(span.job_kind)),
                            ("operation", Json::str(span.operation)),
                            ("queued_us", Json::Num(micros(span.queued))),
                            ("queue_us", Json::Num(micros(span.queue))),
                            ("cgu_index", span.cgu.map_or(Json::Null, |(index, _)| Json::Num(index as u64))),
                            ("cgu_total", span.cgu.map_or(Json::Null, |(_, total)| Json::Num(total as u64))),
                            ("success", Json::Bool(span.success)),
                        ]),
                    ),
                ]));
            }
        }
        let doc = Json::obj([("traceEvents", Json::Arr(events)), ("displayTimeUnit", Json::str("ms"))]);
        let mut out = String::new();
        doc.write(&mut out);
        out.push('\n');
        out
    }
}

fn format_ms_num(duration: Duration) -> String {
    format!("{:.3}", duration.as_secs_f64() * 1000.0)
}

fn micros(duration: Duration) -> u64 {
    duration.as_micros().min(u64::MAX as u128) as u64
}

static ACTIVE: Mutex<Option<Session>> = Mutex::new(None);

/// Starts a build timings session for the current `carrot build` invocation.
pub(crate) fn begin(format: TimingsFormat, output_path: PathBuf, profile: String) {
    *ACTIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Session::new(format, output_path, profile));
}

/// Whether a build timings session is active.
pub(crate) fn is_active() -> bool {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).is_some()
}

/// Elapsed time since the current timings session began, or `Duration::ZERO` if inactive.
pub(crate) fn session_elapsed() -> Duration {
    ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(Duration::ZERO, |s| s.started.elapsed())
}

/// Records one finished unit in the active timings session (no-op when inactive).
pub(crate) fn record_unit(unit: UnitTiming) {
    if let Some(session) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        session.units.push(unit);
    }
}

/// Runs the shared codegen pool, recording only when the explicit `--timings` session is active.
pub(crate) fn codegen_batch<'a, F>(
    jobs: &[CompileJob<'_>],
    threads: usize,
    job_label: impl Fn(usize) -> (&'a str, &'static str),
    on_done: F,
) -> Result<Vec<Result<Emitted, String>>, String>
where
    F: Fn(usize, &Program, &Result<Emitted, String>) + Sync,
{
    if !is_active() {
        return carrot_codegen::emit_batch(jobs, threads, on_done);
    }
    let mut work: Vec<CodegenWorkTiming> = Vec::new();
    let result = carrot_codegen::emit_batch_with_timings(jobs, threads, Some(&mut work), on_done);
    if !work.is_empty()
        && let Some(session) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_mut()
    {
        work.sort_by_key(|event| (event.started_at, event.worker_index));
        let spans = work
            .into_iter()
            .map(|event| {
                let (job, job_kind) = job_label(event.job_index);
                let (operation, cgu) = match event.kind {
                    CodegenWorkKind::PrepareModule => ("prepare_module", None),
                    CodegenWorkKind::SplitUnit { index, total } => ("split_unit", Some((index + 1, total))),
                    CodegenWorkKind::PartitionUnit { index, total } => ("partition_unit", Some((index + 1, total))),
                };
                WorkerSpan {
                    job: job.to_string(),
                    job_kind,
                    worker: event.worker_index + 1,
                    operation,
                    cgu,
                    queued: event.queued_at.saturating_duration_since(session.started),
                    started: event.started_at.saturating_duration_since(session.started),
                    queue: event.started_at.saturating_duration_since(event.queued_at),
                    elapsed: event.finished_at.saturating_duration_since(event.started_at),
                    success: event.success,
                }
            })
            .collect();
        session.codegen_batches.push(spans);
    }
    result
}

/// Appends a backend phase (`codegen` or `link`) to the currently compiling unit.
pub(crate) fn push_phase(phase: PhaseTiming) {
    if let Some(session) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        session.pending_phases.push(phase);
    }
}

/// Marks the currently compiling unit as a post-check cache hit (codegen and link skipped).
pub(crate) fn mark_post_check_cache_hit() {
    if let Some(session) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        session.post_check_cached = true;
    }
}

/// Clears any pending per-unit backend state before starting a new unit.
pub(crate) fn clear_pending() {
    if let Some(session) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        session.pending_phases.clear();
        session.post_check_cached = false;
    }
}

/// Takes the pending backend phases and post-check cache flag for the unit that just finished.
pub(crate) fn take_pending() -> (Vec<PhaseTiming>, bool) {
    if let Some(session) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        let phases = std::mem::take(&mut session.pending_phases);
        let cached = std::mem::take(&mut session.post_check_cached);
        (phases, cached)
    } else {
        (Vec::new(), false)
    }
}

/// Finishes the active timings session and writes the report if at least one unit was recorded.
/// Returns `Ok(Some(path))` when a report was written, `Ok(None)` when no session was active or no units finished.
pub(crate) fn finish() -> Result<Option<PathBuf>, String> {
    let Some(session) = ACTIVE.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return Ok(None);
    };
    if session.units.is_empty() {
        return Ok(None);
    }
    let total = session.started.elapsed();
    let content = session.render(total);
    if let Some(parent) = session.output_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    std::fs::write(&session.output_path, content)
        .map_err(|e| format!("cannot write {}: {e}", session.output_path.display()))?;
    Ok(Some(session.output_path))
}

/// Computes the default output path for a timing report given the build target and format.
pub(crate) fn default_output_path(target: &Path, format: TimingsFormat) -> PathBuf {
    let base = if target.is_dir() && target.join("carrot.toml").is_file() {
        carrot_query::workspace::target_dir(target)
    } else {
        PathBuf::from(".")
    };
    base.join(format.default_filename())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_session(format: TimingsFormat) -> Session {
        let mut session = Session::new(format, PathBuf::from("out.json"), "debug".to_string());
        session.units.push(UnitTiming {
            target: "app".to_string(),
            name: "app".to_string(),
            kind: "bin",
            cached: false,
            cache_kind: None,
            start: Duration::from_millis(0),
            duration: Duration::from_millis(50),
            phases: vec![
                PhaseTiming {
                    name: "parse and check",
                    start: Duration::from_millis(5),
                    duration: Duration::from_millis(20),
                    subphases: vec![SubPhaseTiming {
                        name: "parse",
                        duration: Duration::from_millis(8),
                        files: Some(3),
                        checked: None,
                        cached: None,
                    }],
                    codegen_units: Vec::new(),
                },
                PhaseTiming {
                    name: "codegen",
                    start: Duration::from_millis(25),
                    duration: Duration::from_millis(15),
                    subphases: Vec::new(),
                    codegen_units: vec![Duration::from_millis(12), Duration::from_millis(10)],
                },
                PhaseTiming {
                    name: "link",
                    start: Duration::from_millis(40),
                    duration: Duration::from_millis(10),
                    subphases: Vec::new(),
                    codegen_units: Vec::new(),
                },
            ],
            generic_instances: GenericInstancesSummary {
                total_functions: 2,
                total_types: 1,
                functions: vec![GenericGroupSummary {
                    generic: "id".to_string(),
                    instances: vec!["id<i32>".to_string(), "id<String>".to_string()],
                }],
                types: vec![GenericGroupSummary {
                    generic: "Box".to_string(),
                    instances: vec!["Box<i32>".to_string()],
                }],
            },
        });
        session
    }

    #[test]
    fn json_report_contains_phases_codegen_units_and_generics() {
        let text = sample_session(TimingsFormat::Json).render(Duration::from_millis(50));
        assert!(text.contains("\"schema_version\":1"));
        assert!(text.contains("\"format\":\"json\""));
        assert!(text.contains("\"profile\":\"debug\""));
        assert!(text.contains("\"name\":\"parse and check\""));
        assert!(text.contains("\"codegen_units\":[{\"index\":1,\"total\":2"));
        assert!(text.contains("\"total_functions\":2"));
        assert!(text.contains("\"id<i32>\""));
        assert!(text.contains("\"Box<i32>\""));
    }

    #[test]
    fn chrome_trace_contains_trace_events_and_microseconds() {
        let text = sample_session(TimingsFormat::ChromeTrace).render(Duration::from_millis(50));
        assert!(text.contains("\"traceEvents\":["));
        assert!(text.contains("\"displayTimeUnit\":\"ms\""));
        assert!(text.contains("\"name\":\"build: app\""));
        assert!(text.contains("\"ph\":\"X\""));
        assert!(text.contains("\"ts\":25000"));
        assert!(text.contains("\"name\":\"codegen unit 1 of 2\""));
        assert!(text.contains("\"tid\":2"));
        assert!(text.contains("\"tid\":3"));
    }

    #[test]
    fn batch_reports_keep_actual_worker_start_and_queue_delay_separate() {
        let mut session = sample_session(TimingsFormat::Json);
        assert!(!session.render(Duration::from_millis(50)).contains("\"codegen_batches\""));
        session.codegen_batches.push(vec![WorkerSpan {
            job: "std".into(),
            job_kind: "archive",
            worker: 2,
            operation: "partition_unit",
            cgu: Some((3, 5)),
            queued: Duration::from_millis(27),
            started: Duration::from_millis(30),
            queue: Duration::from_millis(3),
            elapsed: Duration::from_millis(5),
            success: true,
        }]);
        let json = session.render(Duration::from_millis(50));
        assert!(json.contains("\"codegen_batches\":[{\"index\":1,\"worker_spans\":["));
        assert!(json.contains("\"job\":\"std\",\"job_kind\":\"archive\",\"worker\":2"));
        assert!(json.contains("\"queued_ms\":27.000,\"start_ms\":30.000,\"queue_ms\":3.000,\"worker_ms\":5.000"));
        assert!(json.contains("\"cgu_index\":3,\"cgu_total\":5"));
        session.format = TimingsFormat::ChromeTrace;
        let trace = session.render(Duration::from_millis(50));
        assert!(
            trace.contains("\"cat\":\"codegen_worker\",\"ph\":\"X\",\"ts\":30000,\"dur\":5000,\"pid\":2,\"tid\":2")
        );
        assert!(trace.contains("\"queued_us\":27000,\"queue_us\":3000"));
    }

    #[test]
    fn format_parser_rejects_unknown_values() {
        assert_eq!(TimingsFormat::parse("json").unwrap(), TimingsFormat::Json);
        assert_eq!(TimingsFormat::parse("chrome-trace").unwrap(), TimingsFormat::ChromeTrace);
        assert!(TimingsFormat::parse("html").unwrap_err().contains("unknown `--timings` format"));
    }
}
