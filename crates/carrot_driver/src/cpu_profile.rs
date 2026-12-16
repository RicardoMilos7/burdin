//! Sampling CPU profiler analysis, symbolization, and report generation (`carrot profile`, issue #1348).
//!
//! Reads the binary `"BPRF"` trace written by `carrot_rt_cpu_prof_stop` (or a Linux `perf` capture via
//! `--perf-data`), normalizes stacks (cutting task stacks at `carrot_rt_ctx_entry` and labelling OS threads),
//! and emits an interactive SVG flame graph, folded stacks, Speedscope JSON, or pprof protobuf, plus a concise
//! text summary of the hottest functions.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};

use crate::{CompileOptions, DiagnosticOptions, TempDir, compile, exit_code_of, jobs_or_default};

/// Output format for `carrot profile --format`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum OutputFormat {
    #[default]
    Svg,
    Folded,
    Speedscope,
    Pprof,
}

impl OutputFormat {
    pub(crate) fn parse(s: &str) -> Result<Self, String> {
        match s {
            "svg" => Ok(Self::Svg),
            "folded" => Ok(Self::Folded),
            "speedscope" => Ok(Self::Speedscope),
            "pprof" => Ok(Self::Pprof),
            other => {
                Err(format!("unknown profile format `{other}` (expected `svg`, `folded`, `speedscope`, or `pprof`)"))
            }
        }
    }

    pub(crate) fn default_filename(self) -> &'static str {
        match self {
            Self::Svg => "profile.svg",
            Self::Folded => "profile.folded",
            Self::Speedscope => "profile.speedscope.json",
            Self::Pprof => "profile.pb",
        }
    }
}

/// One symbolized frame.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Frame {
    pub(crate) name: String,
    pub(crate) file: String,
    pub(crate) line: u32,
}

/// One raw frame from a `"BPRF"` trace.
#[derive(Clone, Debug)]
pub(crate) struct RawFrame {
    pub(crate) _pc: u64,
    pub(crate) name: Option<String>,
    pub(crate) file: String,
    pub(crate) line: u32,
    pub(crate) stop: bool,
}

/// One raw sample from a `"BPRF"` trace or `perf` capture.
#[derive(Clone, Debug)]
pub(crate) struct RawSample {
    pub(crate) tid: u64,
    /// Innermost-first frames.
    pub(crate) frames: Vec<RawFrame>,
}

/// Parsed raw profile before aggregation.
#[derive(Clone, Debug)]
pub(crate) struct RawProfile {
    pub(crate) backend: String,
    pub(crate) freq: u32,
    pub(crate) samples: Vec<RawSample>,
}

/// Per-function summary statistics.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FunctionStats {
    pub(crate) name: String,
    pub(crate) file: String,
    pub(crate) line: u32,
    pub(crate) self_samples: u64,
    pub(crate) total_samples: u64,
}

/// Analyzed CPU profile ready for formatting.
#[derive(Clone, Debug)]
pub(crate) struct ProfileReport {
    pub(crate) backend: String,
    pub(crate) freq: u32,
    pub(crate) total_samples: u64,
    /// Root-first stacks with sample counts, sorted deterministically.
    pub(crate) stacks: Vec<(Vec<Frame>, u64)>,
    /// Per-thread root-first sample lists (for Speedscope).
    pub(crate) thread_samples: BTreeMap<u64, Vec<Vec<Frame>>>,
    /// Top functions sorted by self samples descending, then total samples descending.
    pub(crate) top_functions: Vec<FunctionStats>,
}

/// Parses a `"BPRF"` binary trace written by `carrot_rt_cpu_prof_stop`.
pub(crate) fn parse_trace(bytes: &[u8]) -> Result<RawProfile, String> {
    let mut cur = Cursor::new(bytes);
    if cur.read_bytes(4)? != b"BPRF" {
        return Err("corrupt CPU profile trace: bad magic".to_string());
    }
    let version = cur.read_u32()?;
    if version != 1 {
        return Err(format!("unsupported CPU profile trace version {version}"));
    }
    let backend_id = cur.read_u32()?;
    let backend = match backend_id {
        1 => "perf_event_open",
        2 => "sigprof",
        3 => "windows",
        _ => "unknown",
    }
    .to_string();
    let freq = cur.read_u32()?;
    let count = cur.read_u64()? as usize;
    let mut samples = Vec::with_capacity(count.min(32768));
    for _ in 0..count {
        if cur.is_empty() {
            break;
        }
        let tid = cur.read_u64()?;
        let depth = cur.read_u32()? as usize;
        let mut frames = Vec::with_capacity(depth.min(64));
        for _ in 0..depth {
            let pc = cur.read_u64()?;
            let has_sym = cur.read_u8()?;
            if has_sym != 0 {
                let nlen = cur.read_u32()? as usize;
                let name = String::from_utf8_lossy(cur.read_bytes(nlen)?).into_owned();
                let flen = cur.read_u32()? as usize;
                let file = String::from_utf8_lossy(cur.read_bytes(flen)?).replace('\\', "/");
                let line = cur.read_u32()?;
                let stop = cur.read_u8()? != 0;
                let _sym_addr = cur.read_u64()?;
                frames.push(RawFrame { _pc: pc, name: Some(name), file, line, stop });
            } else {
                frames.push(RawFrame { _pc: pc, name: None, file: String::new(), line: 0, stop: false });
            }
        }
        samples.push(RawSample { tid, frames });
    }
    Ok(RawProfile { backend, freq, samples })
}

/// Parses a Linux `perf` capture (`perf.data` via `perf script`, or a `perf script` text dump).
pub(crate) fn parse_perf_data(path: &Path) -> Result<RawProfile, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
    let text = if bytes.starts_with(b"PERFILE2") {
        let out = Command::new("perf")
            .arg("script")
            .arg("-i")
            .arg(path)
            .output()
            .map_err(|e| format!("failed to run `perf script`: {e}"))?;
        if !out.status.success() {
            return Err(format!("`perf script` failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        String::from_utf8_lossy(&out.stdout).into_owned()
    } else {
        String::from_utf8_lossy(&bytes).into_owned()
    };
    Ok(parse_perf_script(&text))
}

/// Parses `perf script` text output into a [`RawProfile`].
pub(crate) fn parse_perf_script(text: &str) -> RawProfile {
    let mut samples = Vec::new();
    let mut current_tid: u64 = 1;
    let mut current_frames: Vec<RawFrame> = Vec::new();
    let mut in_sample = false;

    for line in text.lines() {
        if line.trim().is_empty() {
            if in_sample && !current_frames.is_empty() {
                samples.push(RawSample { tid: current_tid, frames: std::mem::take(&mut current_frames) });
            }
            in_sample = false;
            continue;
        }
        if line.starts_with('\t') || line.starts_with("        ") {
            let trimmed = line.trim();
            let mut parts = trimmed.split_whitespace();
            let pc = parts.next().and_then(|s| u64::from_str_radix(s.trim_start_matches("0x"), 16).ok()).unwrap_or(0);
            let sym_raw = parts.next().unwrap_or("[unknown]");
            let sym = sym_raw.split('+').next().unwrap_or(sym_raw);
            let name = demangle_carrot_symbol(sym);
            current_frames.push(RawFrame { _pc: pc, name: Some(name), file: String::new(), line: 0, stop: false });
        } else {
            if in_sample && !current_frames.is_empty() {
                samples.push(RawSample { tid: current_tid, frames: std::mem::take(&mut current_frames) });
            }
            // Header line: `<comm> <tid> ...:`
            let parts: Vec<&str> = line.split_whitespace().collect();
            current_tid =
                parts.get(1).and_then(|s| s.split('/').next_back()).and_then(|s| s.parse::<u64>().ok()).unwrap_or(1);
            in_sample = true;
        }
    }
    if in_sample && !current_frames.is_empty() {
        samples.push(RawSample { tid: current_tid, frames: current_frames });
    }
    RawProfile { backend: "perf-data".to_string(), freq: 999, samples }
}

/// Converts a raw LLVM/ELF Carrot symbol name (`carrot.<name>`) into readable Carrot syntax.
pub(crate) fn demangle_carrot_symbol(sym: &str) -> String {
    let s = sym.strip_prefix('_').unwrap_or(sym);
    if let Some(rest) = s.strip_prefix("carrot.") { rest.to_string() } else { s.to_string() }
}

/// Normalizes a raw innermost-first sample into a root-first list of [`Frame`]s.
///
/// - Cuts task stacks at `carrot_rt_ctx_entry` (`spec/profile.md`, PF5).
/// - Drops internal profiler runtime frames.
/// - Collapses duplicate C `main` / Carrot `main`.
fn normalize_stack(raw: &[RawFrame]) -> (Vec<Frame>, bool) {
    // Convert innermost-first to root-first, stopping at `stop` (process entry point) if present.
    let mut inner_to_outer: Vec<Frame> = Vec::new();
    for f in raw {
        let name = match &f.name {
            Some(n) => n.clone(),
            None => continue,
        };
        if name.starts_with("carrot_rt_cpu_prof_") {
            continue;
        }
        inner_to_outer.push(Frame { name, file: f.file.clone(), line: f.line });
        if f.stop {
            break;
        }
    }
    inner_to_outer.reverse();

    // Task attribution (PF5): if `carrot_rt_ctx_entry` is in the stack, cut at it so the task's entry is the root.
    if let Some(pos) = inner_to_outer.iter().position(|f| f.name == "carrot_rt_ctx_entry") {
        let task_frames = inner_to_outer.split_off(pos + 1);
        if !task_frames.is_empty() {
            return (task_frames, true);
        }
    }

    // Collapse duplicate C `main` and Carrot `main`.
    if inner_to_outer.len() >= 2 && inner_to_outer[0].name == "main" && inner_to_outer[1].name == "main" {
        inner_to_outer.remove(0);
    }
    (inner_to_outer, false)
}

/// Analyzes a [`RawProfile`] into a [`ProfileReport`].
pub(crate) fn analyze(raw: &RawProfile) -> ProfileReport {
    let mut tid_map: HashMap<u64, u64> = HashMap::new();
    let mut next_tid: u64 = 1;
    let unique_tids: HashSet<u64> = raw.samples.iter().map(|s| s.tid).collect();
    let multi_thread = unique_tids.len() > 1;

    let mut stack_counts: BTreeMap<Vec<Frame>, u64> = BTreeMap::new();
    let mut thread_samples: BTreeMap<u64, Vec<Vec<Frame>>> = BTreeMap::new();
    let mut fn_stats: HashMap<String, FunctionStats> = HashMap::new();
    let mut total_samples: u64 = 0;

    for sample in &raw.samples {
        let (mut stack, is_task) = normalize_stack(&sample.frames);
        if stack.is_empty() {
            continue;
        }
        total_samples += 1;
        let logical_tid = *tid_map.entry(sample.tid).or_insert_with(|| {
            let id = next_tid;
            next_tid += 1;
            id
        });
        thread_samples.entry(logical_tid).or_default().push(stack.clone());

        // For folded/SVG views, label OS threads when multiple threads are present and the sample is not a task.
        if multi_thread && !is_task {
            stack.insert(0, Frame { name: format!("thread {logical_tid}"), file: String::new(), line: 0 });
        }

        // Update self and total counts (deduplicating recursive frames for total count).
        if let Some(leaf) = stack.last() {
            let entry = fn_stats.entry(leaf.name.clone()).or_insert_with(|| FunctionStats {
                name: leaf.name.clone(),
                file: leaf.file.clone(),
                line: leaf.line,
                self_samples: 0,
                total_samples: 0,
            });
            entry.self_samples += 1;
        }
        let mut seen = HashSet::new();
        for frame in &stack {
            if seen.insert(frame.name.as_str()) {
                let entry = fn_stats.entry(frame.name.clone()).or_insert_with(|| FunctionStats {
                    name: frame.name.clone(),
                    file: frame.file.clone(),
                    line: frame.line,
                    self_samples: 0,
                    total_samples: 0,
                });
                entry.total_samples += 1;
            }
        }

        *stack_counts.entry(stack).or_insert(0) += 1;
    }

    let mut top_functions: Vec<FunctionStats> = fn_stats.into_values().collect();
    top_functions.sort_by(|a, b| {
        b.self_samples
            .cmp(&a.self_samples)
            .then_with(|| b.total_samples.cmp(&a.total_samples))
            .then_with(|| a.name.cmp(&b.name))
    });

    let stacks: Vec<(Vec<Frame>, u64)> = stack_counts.into_iter().collect();
    ProfileReport { backend: raw.backend.clone(), freq: raw.freq, total_samples, stacks, thread_samples, top_functions }
}

/// Formats folded stacks (`a;b;c <count>`), compatible with `flamegraph.pl` and `inferno`.
pub(crate) fn format_folded(report: &ProfileReport) -> String {
    let mut out = String::new();
    for (stack, count) in &report.stacks {
        for (i, frame) in stack.iter().enumerate() {
            if i > 0 {
                out.push(';');
            }
            out.push_str(&frame.name.replace(';', "_"));
        }
        let _ = writeln!(out, " {count}");
    }
    out
}

/// Formats a concise human-readable text summary of the top functions.
pub(crate) fn format_summary(report: &ProfileReport, output_path: &Path) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "CPU profile: {} samples ({} Hz, backend: {}) -> {}",
        report.total_samples,
        report.freq,
        report.backend,
        output_path.display()
    );
    if report.total_samples == 0 {
        let _ = writeln!(out, "  (no samples captured; the program may have exited too quickly)");
        return out;
    }
    let _ = writeln!(out, "  {:>7}  {:>7}  {:>7}  function", "self%", "total%", "samples");
    for f in report.top_functions.iter().take(15) {
        let self_pct = (f.self_samples as f64) * 100.0 / (report.total_samples as f64);
        let total_pct = (f.total_samples as f64) * 100.0 / (report.total_samples as f64);
        let loc = if f.file.is_empty() { String::new() } else { format!(" ({}:{})", f.file, f.line) };
        let _ = writeln!(out, "  {:>6.1}%  {:>6.1}%  {:>7}  {}{}", self_pct, total_pct, f.self_samples, f.name, loc);
    }
    out
}

/// Formats a self-contained interactive SVG flame graph with hover details, click-to-zoom, and embedded search.
pub(crate) fn format_svg(report: &ProfileReport) -> String {
    let width: f64 = 1200.0;
    let row_h: f64 = 18.0;
    let margin_x: f64 = 10.0;
    let header_h: f64 = 52.0;
    let footer_h: f64 = 28.0;
    let max_depth = report.stacks.iter().map(|(s, _)| s.len()).max().unwrap_or(1);
    let height = header_h + (max_depth as f64 + 1.0) * row_h + footer_h;
    let usable_w = width - 2.0 * margin_x;

    // Build flame graph rectangles by merging adjacent identical frames at each level.
    struct Rect {
        x: f64,
        w: f64,
        level: usize,
        name: String,
        loc: String,
        samples: u64,
    }
    let mut rects: Vec<Rect> = Vec::new();
    let total = report.total_samples.max(1) as f64;

    // Root "all" bar at level 0
    rects.push(Rect {
        x: margin_x,
        w: usable_w,
        level: 0,
        name: "all".to_string(),
        loc: String::new(),
        samples: report.total_samples,
    });

    // Active spans per depth level: (name, loc, start_x, samples)
    let mut active: Vec<Option<(String, String, f64, u64)>> = vec![None; max_depth];
    let mut cur_x = margin_x;

    for (stack, count) in &report.stacks {
        let w = (*count as f64 / total) * usable_w;
        for (level, slot) in active.iter_mut().enumerate().take(max_depth) {
            let cur_frame = stack.get(level);
            let same = match (&*slot, cur_frame) {
                (Some((an, _, _, _)), Some(f)) => an == &f.name,
                _ => false,
            };
            if !same {
                if let Some((an, aloc, sx, sc)) = slot.take() {
                    let rw = (sc as f64 / total) * usable_w;
                    if rw >= 0.5 {
                        rects.push(Rect { x: sx, w: rw, level: level + 1, name: an, loc: aloc, samples: sc });
                    }
                }
                if let Some(f) = cur_frame {
                    let loc = if f.file.is_empty() { String::new() } else { format!("{}:{}", f.file, f.line) };
                    *slot = Some((f.name.clone(), loc, cur_x, *count));
                }
            } else if let Some((_, _, _, sc)) = slot {
                *sc += *count;
            }
        }
        cur_x += w;
    }
    for (level, slot) in active.into_iter().enumerate() {
        if let Some((an, aloc, sx, sc)) = slot {
            let rw = (sc as f64 / total) * usable_w;
            if rw >= 0.5 {
                rects.push(Rect { x: sx, w: rw, level: level + 1, name: an, loc: aloc, samples: sc });
            }
        }
    }

    let mut out = String::new();
    let _ = writeln!(
        out,
        r##"<?xml version="1.0" standalone="no"?>
<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">
<svg version="1.1" width="{width}" height="{height}" xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}">
<style type="text/css">
  .func_g:hover {{ stroke: black; stroke-width: 0.5; cursor: pointer; }}
  text {{ font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; font-size: 12px; fill: #111; }}
  .title {{ font-size: 16px; font-weight: bold; }}
  .btn {{ cursor: pointer; fill: #333; }}
  .btn:hover {{ fill: #000; text-decoration: underline; }}
</style>
<rect x="0" y="0" width="{width}" height="{height}" fill="#fafafa"/>
<text class="title" x="{}" y="24" text-anchor="middle">Carrot CPU Flame Graph ({} samples, {} Hz)</text>
<text id="reset" class="btn" x="{margin_x}" y="42" onclick="resetZoom()">Reset Zoom</text>
<text id="search" class="btn" x="{}" y="42" text-anchor="end" onclick="searchPrompt()">Search (Ctrl+F)</text>
<text id="details" x="{margin_x}" y="{}" font-size="12">Hover a frame for details; click to zoom.</text>
<text id="matched" x="{}" y="{}" text-anchor="end" font-size="12"></text>
<g id="frames">"##,
        width / 2.0,
        report.total_samples,
        report.freq,
        width - margin_x,
        height - 8.0,
        width - margin_x,
        height - 8.0
    );

    for r in &rects {
        let y = height - footer_h - ((r.level as f64 + 1.0) * row_h);
        let pct = (r.samples as f64) * 100.0 / total;
        let fill = warm_color(&r.name);
        let esc_name = xml_escape(&r.name);
        let title = if r.loc.is_empty() {
            format!("{esc_name} ({} samples, {pct:.1}%)", r.samples)
        } else {
            format!("{esc_name} [{}] ({} samples, {pct:.1}%)", xml_escape(&r.loc), r.samples)
        };
        let label = if r.w >= 36.0 {
            let max_chars = ((r.w - 6.0) / 7.2) as usize;
            if r.name.len() > max_chars && max_chars >= 3 {
                xml_escape(&format!("{}..", &r.name[..max_chars.saturating_sub(2)]))
            } else if max_chars > 0 {
                esc_name.clone()
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        let _ = writeln!(
            out,
            r#"  <g class="func_g" data-x="{:.2}" data-w="{:.2}" data-name="{esc_name}" data-samples="{}" onmouseover="s(this)" onclick="zoom(this)"><title>{title}</title><rect x="{:.2}" y="{:.2}" width="{:.2}" height="{:.2}" fill="{fill}" rx="2" ry="2"/><text x="{:.2}" y="{:.2}">{label}</text></g>"#,
            r.x,
            r.w,
            r.samples,
            r.x,
            y,
            (r.w - 0.5).max(0.5),
            row_h - 1.0,
            r.x + 3.0,
            y + 13.0
        );
    }

    let _ = writeln!(
        out,
        r#"</g>
<script type="text/ecmascript"><![CDATA[
  var details = document.getElementById("details");
  var matched = document.getElementById("matched");
  var totalSamples = {total};
  var usableW = {usable_w};
  var marginX = {margin_x};
  function s(el) {{ details.textContent = "Function: " + el.querySelector("title").textContent; }}
  function zoom(el) {{
    var zx = parseFloat(el.getAttribute("data-x"));
    var zw = parseFloat(el.getAttribute("data-w"));
    if (zw <= 0) return;
    var scale = usableW / zw;
    document.querySelectorAll(".func_g").forEach(function(g) {{
      var x = parseFloat(g.getAttribute("data-x"));
      var w = parseFloat(g.getAttribute("data-w"));
      var nx = marginX + (x - zx) * scale;
      var nw = w * scale;
      var r = g.querySelector("rect");
      var t = g.querySelector("text");
      if (nx + nw < marginX || nx > marginX + usableW) {{ g.style.display = "none"; }}
      else {{
        g.style.display = "";
        var cx = Math.max(marginX, nx);
        var cw = Math.min(marginX + usableW, nx + nw) - cx;
        r.setAttribute("x", cx.toFixed(2));
        r.setAttribute("width", Math.max(0.5, cw - 0.5).toFixed(2));
        t.setAttribute("x", (cx + 3).toFixed(2));
      }}
    }});
  }}
  function resetZoom() {{
    document.querySelectorAll(".func_g").forEach(function(g) {{
      g.style.display = "";
      var x = parseFloat(g.getAttribute("data-x"));
      var w = parseFloat(g.getAttribute("data-w"));
      var r = g.querySelector("rect");
      var t = g.querySelector("text");
      r.setAttribute("x", x.toFixed(2));
      r.setAttribute("width", Math.max(0.5, w - 0.5).toFixed(2));
      t.setAttribute("x", (x + 3).toFixed(2));
    }});
  }}
  function searchPrompt() {{
    var term = prompt("Search function name (regex or substring):");
    var count = 0;
    var re = term ? new RegExp(term, "i") : null;
    document.querySelectorAll(".func_g").forEach(function(g) {{
      var r = g.querySelector("rect");
      if (!r.getAttribute("data-orig")) r.setAttribute("data-orig", r.getAttribute("fill"));
      if (re && re.test(g.getAttribute("data-name"))) {{
        r.setAttribute("fill", "rgb(230,0,230)");
        count += parseInt(g.getAttribute("data-samples"), 10);
      }} else {{
        r.setAttribute("fill", r.getAttribute("data-orig"));
      }}
    }});
    matched.textContent = re ? ("Matched: " + (count * 100 / totalSamples).toFixed(1) + "%") : "";
  }}
  window.addEventListener("keydown", function(e) {{
    if ((e.ctrlKey || e.metaKey) && e.key === "f") {{ e.preventDefault(); searchPrompt(); }}
  }});
]]></script>
</svg>"#
    );
    out
}

/// Deterministic warm flame-graph color for a function name.
fn warm_color(name: &str) -> String {
    let mut h: u64 = 5381;
    for b in name.bytes() {
        h = h.wrapping_mul(33).wrapping_add(u64::from(b));
    }
    let r = 205 + (h % 50);
    let g = 80 + ((h >> 8) % 130);
    let b = 40 + ((h >> 16) % 55);
    format!("rgb({r},{g},{b})")
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Formats Speedscope JSON (`https://www.speedscope.app/file-format-schema.json`).
pub(crate) fn format_speedscope(report: &ProfileReport) -> String {
    let mut frame_ids: HashMap<Frame, usize> = HashMap::new();
    let mut frames: Vec<Frame> = Vec::new();
    let mut intern = |f: &Frame| -> usize {
        if let Some(&id) = frame_ids.get(f) {
            return id;
        }
        let id = frames.len();
        frames.push(f.clone());
        frame_ids.insert(f.clone(), id);
        id
    };

    // Build per-thread sampled profiles.
    let mut profiles_json = Vec::new();
    for (&tid, samples) in &report.thread_samples {
        let mut sample_strs = Vec::with_capacity(samples.len());
        let mut weight_strs = Vec::with_capacity(samples.len());
        for stack in samples {
            let ids: Vec<String> = stack.iter().map(|f| intern(f).to_string()).collect();
            sample_strs.push(format!("[{}]", ids.join(",")));
            weight_strs.push("1".to_string());
        }
        let end_value = samples.len();
        profiles_json.push(format!(
            r#"    {{"type":"sampled","name":"thread {tid}","unit":"none","startValue":0,"endValue":{end_value},"samples":[{}],"weights":[{}]}}"#,
            sample_strs.join(","),
            weight_strs.join(",")
        ));
    }

    let frame_strs: Vec<String> = frames
        .iter()
        .map(|f| {
            if f.file.is_empty() {
                format!(r#"{{"name":{}}}"#, json_escape(&f.name))
            } else {
                format!(r#"{{"name":{},"file":{},"line":{}}}"#, json_escape(&f.name), json_escape(&f.file), f.line)
            }
        })
        .collect();

    format!(
        r#"{{
  "$schema": "https://www.speedscope.app/file-format-schema.json",
  "version": "0.0.1",
  "exporter": "carrot profile",
  "name": "Carrot CPU Profile",
  "shared": {{
    "frames": [{}]
  }},
  "profiles": [
{}
  ]
}}
"#,
        frame_strs.join(","),
        profiles_json.join(",\n")
    )
}

/// Formats a standard `perftools.profiles.Profile` protobuf wire-format binary.
pub(crate) fn format_pprof(report: &ProfileReport) -> Vec<u8> {
    let mut strings: Vec<String> = vec![String::new()];
    let mut str_map: HashMap<String, i64> = HashMap::new();
    str_map.insert(String::new(), 0);
    let mut intern_str = |s: &str| -> i64 {
        if let Some(&id) = str_map.get(s) {
            return id;
        }
        let id = strings.len() as i64;
        strings.push(s.to_string());
        str_map.insert(s.to_string(), id);
        id
    };

    let s_samples = intern_str("samples");
    let s_count = intern_str("count");

    let mut fn_map: HashMap<Frame, u64> = HashMap::new();
    let mut functions: Vec<(u64, i64, i64, i64)> = Vec::new(); // (id, name_idx, file_idx, line)
    let mut intern_fn = |f: &Frame| -> u64 {
        if let Some(&id) = fn_map.get(f) {
            return id;
        }
        let id = (functions.len() + 1) as u64;
        let name_idx = intern_str(&f.name);
        let file_idx = intern_str(&f.file);
        functions.push((id, name_idx, file_idx, i64::from(f.line)));
        fn_map.insert(f.clone(), id);
        id
    };

    // Pre-intern all frames so string_table is complete.
    let mut encoded_samples: Vec<(Vec<u64>, i64)> = Vec::with_capacity(report.stacks.len());
    for (stack, count) in &report.stacks {
        // pprof Sample.location_id is leaf-first!
        let locs: Vec<u64> = stack.iter().rev().map(&mut intern_fn).collect();
        encoded_samples.push((locs, *count as i64));
    }

    let mut out = Vec::new();

    // Field 1: sample_type (ValueType { type=1, unit=2 })
    let mut vt = Vec::new();
    pb_varint_field(&mut vt, 1, s_samples as u64);
    pb_varint_field(&mut vt, 2, s_count as u64);
    pb_bytes_field(&mut out, 1, &vt);

    // Field 2: sample (Sample { location_id=1 (packed), value=2 (packed) })
    for (locs, count) in &encoded_samples {
        let mut s = Vec::new();
        for &loc_id in locs {
            pb_varint_field(&mut s, 1, loc_id);
        }
        pb_varint_field(&mut s, 2, *count as u64);
        pb_bytes_field(&mut out, 2, &s);
    }

    // Field 4: location (Location { id=1, line=4 (Line { function_id=1, line=2 }) })
    for &(id, _, _, line) in &functions {
        let mut loc = Vec::new();
        pb_varint_field(&mut loc, 1, id);
        let mut ln = Vec::new();
        pb_varint_field(&mut ln, 1, id);
        if line > 0 {
            pb_varint_field(&mut ln, 2, line as u64);
        }
        pb_bytes_field(&mut loc, 4, &ln);
        pb_bytes_field(&mut out, 4, &loc);
    }

    // Field 5: function (Function { id=1, name=2, system_name=3, filename=4, start_line=5 })
    for &(id, name_idx, file_idx, line) in &functions {
        let mut f = Vec::new();
        pb_varint_field(&mut f, 1, id);
        pb_varint_field(&mut f, 2, name_idx as u64);
        pb_varint_field(&mut f, 3, name_idx as u64);
        if file_idx > 0 {
            pb_varint_field(&mut f, 4, file_idx as u64);
        }
        if line > 0 {
            pb_varint_field(&mut f, 5, line as u64);
        }
        pb_bytes_field(&mut out, 5, &f);
    }

    // Field 6: string_table (repeated string)
    for s in &strings {
        pb_bytes_field(&mut out, 6, s.as_bytes());
    }

    // Field 11: period_type, Field 12: period
    pb_bytes_field(&mut out, 11, &vt);
    if report.freq > 0 {
        pb_varint_field(&mut out, 12, (1_000_000_000u64 / u64::from(report.freq)).max(1));
    }

    out
}

fn pb_varint(buf: &mut Vec<u8>, mut v: u64) {
    loop {
        let mut byte = (v & 0x7f) as u8;
        v >>= 7;
        if v != 0 {
            byte |= 0x80;
        }
        buf.push(byte);
        if v == 0 {
            break;
        }
    }
}

fn pb_varint_field(buf: &mut Vec<u8>, field: u32, v: u64) {
    pb_varint(buf, u64::from(field << 3));
    pb_varint(buf, v);
}

fn pb_bytes_field(buf: &mut Vec<u8>, field: u32, data: &[u8]) {
    pb_varint(buf, u64::from((field << 3) | 2));
    pb_varint(buf, data.len() as u64);
    buf.extend_from_slice(data);
}

/// Writes the formatted profile to `output_path` and prints the text summary to stderr.
pub(crate) fn write_report(
    report: &ProfileReport,
    format: OutputFormat,
    output: Option<&Path>,
) -> Result<PathBuf, String> {
    let out_path = output.map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format.default_filename()));
    match format {
        OutputFormat::Svg => {
            std::fs::write(&out_path, format_svg(report))
                .map_err(|e| format!("cannot write `{}`: {e}", out_path.display()))?;
        }
        OutputFormat::Folded => {
            std::fs::write(&out_path, format_folded(report))
                .map_err(|e| format!("cannot write `{}`: {e}", out_path.display()))?;
        }
        OutputFormat::Speedscope => {
            std::fs::write(&out_path, format_speedscope(report))
                .map_err(|e| format!("cannot write `{}`: {e}", out_path.display()))?;
        }
        OutputFormat::Pprof => {
            std::fs::write(&out_path, format_pprof(report))
                .map_err(|e| format!("cannot write `{}`: {e}", out_path.display()))?;
        }
    }
    eprint!("{}", format_summary(report, &out_path));
    Ok(out_path)
}

/// Entry point for `carrot profile` (`spec/profile.md`, PF1).
pub(crate) fn run(rest: &[String]) -> ExitCode {
    let mut target: Option<PathBuf> = None;
    let mut freq: u32 = 999;
    let mut format = OutputFormat::Svg;
    let mut output: Option<PathBuf> = None;
    let mut bench: Option<String> = None;
    let mut test: Option<String> = None;
    let mut perf_data: Option<PathBuf> = None;
    let mut profile_name: Option<String> = None;
    let mut release = false;
    let mut opt_level: Option<crate::profile::OptLevel> = None;
    let mut jobs: Option<usize> = None;
    let mut locked = false;
    let mut offline = false;
    let mut features = carrot_query::package::FeatureRequest::default();
    let mut program_args: Vec<String> = Vec::new();
    let diagnostics = DiagnosticOptions::default();

    let mut i = 0;
    while i < rest.len() {
        let a = &rest[i];
        if a == "--" {
            program_args.extend_from_slice(&rest[i + 1..]);
            break;
        }
        if a == "--help" || a == "-h" {
            crate::cli::print_help("profile");
            return ExitCode::SUCCESS;
        }
        let next_val = |flag: &str, idx: &mut usize| -> Result<String, ExitCode> {
            if let Some((_, v)) = a.split_once('=') {
                return Ok(v.to_string());
            }
            *idx += 1;
            rest.get(*idx)
                .cloned()
                .ok_or_else(|| crate::cli::usage_error("profile", &format!("`{flag}` requires a value")))
        };
        let key = a.split_once('=').map(|(k, _)| k).unwrap_or(a.as_str());
        match key {
            "--freq" => {
                let v = match next_val("--freq", &mut i) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                match v.parse::<u32>() {
                    Ok(n) if (1..=100_000).contains(&n) => freq = n,
                    _ => {
                        return crate::cli::usage_error(
                            "profile",
                            &format!("invalid `--freq` value `{v}` (expected an integer between 1 and 100000)"),
                        );
                    }
                }
            }
            "--format" => {
                let v = match next_val("--format", &mut i) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                match OutputFormat::parse(&v) {
                    Ok(f) => format = f,
                    Err(msg) => return crate::cli::usage_error("profile", &msg),
                }
            }
            "-o" | "--output" => {
                let v = match next_val(key, &mut i) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                output = Some(PathBuf::from(v));
            }
            "--bench" => {
                let v = match next_val("--bench", &mut i) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                bench = Some(v);
            }
            "--test" => {
                let v = match next_val("--test", &mut i) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                test = Some(v);
            }
            "--perf-data" => {
                let v = match next_val("--perf-data", &mut i) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                perf_data = Some(PathBuf::from(v));
            }
            "--profile" => {
                let v = match next_val("--profile", &mut i) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                profile_name = Some(v);
            }
            "--release" => release = true,
            "--locked" => locked = true,
            "--offline" => offline = true,
            "--no-default-features" => features.no_default_features = true,
            "--all-features" => features.all_features = true,
            "--features" => {
                let v = match next_val("--features", &mut i) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                for f in v.split([',', ' ']).filter(|s| !s.is_empty()) {
                    features.items.push(f.to_string());
                }
            }
            "-j" | "--jobs" => {
                let v = match next_val(key, &mut i) {
                    Ok(v) => v,
                    Err(c) => return c,
                };
                match v.parse::<usize>() {
                    Ok(n) if n > 0 => jobs = Some(n),
                    _ => return crate::cli::usage_error("profile", &format!("invalid `--jobs` value `{v}`")),
                }
            }
            s if s.starts_with("-O") => {
                let lv = if s.len() > 2 {
                    s[2..].to_string()
                } else {
                    match next_val("-O", &mut i) {
                        Ok(v) => v,
                        Err(c) => return c,
                    }
                };
                match crate::profile::parse_opt_level(&lv) {
                    Ok(l) => {
                        if let Err(msg) = crate::profile::set_opt_level(&mut opt_level, l) {
                            return crate::cli::usage_error("profile", &msg);
                        }
                    }
                    Err(msg) => return crate::cli::usage_error("profile", &msg),
                }
            }
            s if s.starts_with('-') => {
                return crate::cli::usage_error("profile", &format!("unknown option `{s}`"));
            }
            other => {
                if target.is_some() {
                    return crate::cli::usage_error("profile", &format!("unexpected argument `{other}`"));
                }
                target = Some(PathBuf::from(other));
            }
        }
        i += 1;
    }

    if bench.is_some() && test.is_some() {
        return crate::cli::usage_error("profile", "`--bench` and `--test` cannot be used together");
    }

    // External profiler conversion mode: `carrot profile --perf-data <file>` (PF7).
    if let Some(ref pd) = perf_data {
        let raw = match parse_perf_data(pd) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("error: {e}");
                return ExitCode::from(1);
            }
        };
        let report = analyze(&raw);
        if let Err(e) = write_report(&report, format, output.as_deref()) {
            eprintln!("error: {e}");
            return ExitCode::from(1);
        }
        return ExitCode::SUCCESS;
    }

    let target = target.unwrap_or_else(|| PathBuf::from("."));
    let requested = match (&profile_name, release) {
        (Some(name), true) if name != "release" => {
            return crate::cli::usage_error(
                "profile",
                &format!("`--release` is `--profile release`; it conflicts with `--profile {name}`"),
            );
        }
        (Some(name), _) => Some(name.clone()),
        (None, true) => Some("release".to_string()),
        (None, false) => None,
    };
    let profile =
        match crate::profile::resolve_for_command("profile", &target, requested.as_deref(), "profiling", opt_level) {
            Ok(p) => p,
            Err(code) => return code,
        };

    let dir = match TempDir::new() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("error: cannot create a temporary directory: {e}");
            return ExitCode::from(2);
        }
    };
    let mode = if bench.is_some() {
        crate::EntryMode::Bench
    } else if test.is_some() {
        crate::EntryMode::Test
    } else {
        crate::EntryMode::Build
    };
    let options = CompileOptions {
        profile,
        debug: true,
        profile_alloc: false,
        profile_cpu: true,
        strip: false,
        lto: false,
        pgo_generate: false,
        pgo_use: None,
        emit_ir: None,
        emit: None,
        check_only: false,
        incremental: true,
        link_libs: &[],
        mode,
        diagnostics: &diagnostics,
        const_steps: None,
        emit_deps: None,
        report_clean: false,
        run_build_scripts: true,
        locked,
        features,
        offline,
        jobs: jobs_or_default(jobs),
        sanitize: Default::default(),
        fuzz_target: None,
        verbose: false,
    };
    let (exe, run_args): (PathBuf, Vec<String>) = if let Some(ref bname) = bench {
        match resolve_bench_target(&target, &dir.path, &options, bname) {
            Ok((exe, index)) => (exe, vec![index.to_string(), "profile".to_string(), "500".to_string()]),
            Err(code) => return code,
        }
    } else if let Some(ref tname) = test {
        let compiled = match compile(&target, &dir.path, None, &options) {
            Ok(c) => c,
            Err(code) => return code,
        };
        let index = match resolve_test_query(&compiled.tests, tname) {
            Ok(idx) => idx,
            Err(msg) => {
                eprintln!("error: {msg}");
                return ExitCode::from(2);
            }
        };
        (compiled.exe, vec![index.to_string()])
    } else {
        let compiled = match compile(&target, &dir.path, None, &options) {
            Ok(c) => c,
            Err(code) => return code,
        };
        (compiled.exe, Vec::new())
    };

    let trace_path = dir.path.join("cpu_profile.bin");
    let mut cmd = Command::new(&exe);
    cmd.args(&run_args);
    cmd.args(&program_args);
    cmd.env("CARROT_CPU_PROFILE_OUT", &trace_path);
    cmd.env("CARROT_CPU_PROFILE_FREQ", freq.to_string());

    let status = match cmd.status() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("error: cannot run {}: {e}", exe.display());
            return ExitCode::from(2);
        }
    };

    let trace_bytes = match std::fs::read(&trace_path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("error: profiler produced no trace at {}: {e}", trace_path.display());
            return ExitCode::from(2);
        }
    };
    let raw = match parse_trace(&trace_bytes) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("error: {e}");
            return ExitCode::from(2);
        }
    };
    let report = analyze(&raw);
    if let Err(e) = write_report(&report, format, output.as_deref()) {
        eprintln!("error: {e}");
        return ExitCode::from(2);
    }
    ExitCode::from(exit_code_of(status))
}

/// Resolves `--test <query>` against the compiled test list (numeric index, exact match, or substring match on
/// `module.name` / `name`).
fn resolve_test_query(tests: &[carrot_tir::TestEntry], query: &str) -> Result<usize, String> {
    let full = |t: &carrot_tir::TestEntry| {
        if t.module.is_empty() { t.name.clone() } else { format!("{}.{}", t.module, t.name) }
    };
    if let Ok(index) = query.parse::<usize>() {
        return if index < tests.len() {
            Ok(index)
        } else {
            Err(format!("`--test {index}` is past the last test: this target has {} test(s)", tests.len()))
        };
    }
    if let Some(pos) = tests.iter().position(|t| t.name == query || full(t) == query) {
        return Ok(pos);
    }
    tests
        .iter()
        .position(|t| full(t).contains(query))
        .ok_or_else(|| format!("no test path contains `{query}` (run `carrot test --list` to see them)"))
}

/// Compiles the target (plus any `benches/*.ct` targets when `target` is a package directory) and resolves
/// `--bench <query>` to the `(executable, bench_index)` pair that runs it.
fn resolve_bench_target(
    target: &Path,
    out_dir: &Path,
    options: &CompileOptions<'_>,
    query: &str,
) -> Result<(PathBuf, usize), ExitCode> {
    let mut candidates: Vec<(PathBuf, usize, String, String)> = Vec::new();
    let main_exe = out_dir.join("bench_main").with_extension(std::env::consts::EXE_EXTENSION);
    let compiled = compile(target, out_dir, Some(&main_exe), options)?;
    for (idx, b) in compiled.benches.iter().enumerate() {
        let full = if b.module.is_empty() { b.name.clone() } else { format!("{}.{}", b.module, b.name) };
        candidates.push((compiled.exe.clone(), idx, b.name.clone(), full));
    }
    // Also discover `benches/*.ct` targets when profiling a package directory, matching `carrot bench`.
    if target.is_dir() && target.join("carrot.toml").is_file() {
        let stage_root = out_dir.join("targets");
        for bench_t in crate::targets::discover(target, crate::targets::TargetKind::Bench) {
            let staged = match crate::targets::stage_wrapper(target, &bench_t, &stage_root) {
                Ok(dir) => dir,
                Err(msg) => {
                    eprintln!("error: {msg}");
                    return Err(ExitCode::from(2));
                }
            };
            let bench_exe =
                out_dir.join(format!("bench_{}", bench_t.name)).with_extension(std::env::consts::EXE_EXTENSION);
            let built = compile(&staged, out_dir, Some(&bench_exe), options)?;
            for (idx, b) in built.benches.iter().enumerate() {
                let full = if b.module.is_empty() { b.name.clone() } else { format!("{}.{}", b.module, b.name) };
                candidates.push((built.exe.clone(), idx, b.name.clone(), full));
            }
        }
    }
    if let Ok(index) = query.parse::<usize>()
        && index < candidates.len()
    {
        return Ok((candidates[index].0.clone(), candidates[index].1));
    }
    if let Some((exe, idx, _, _)) = candidates.iter().find(|(_, _, name, full)| name == query || full == query) {
        return Ok((exe.clone(), *idx));
    }
    if let Some((exe, idx, _, _)) =
        candidates.iter().find(|(_, _, name, full)| full.contains(query) || name.contains(query))
    {
        return Ok((exe.clone(), *idx));
    }
    eprintln!("error: no bench matches `{query}` (run `carrot bench --list` to see them)");
    Err(ExitCode::from(2))
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn is_empty(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn read_bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.bytes.len() {
            return Err("corrupt CPU profile trace: unexpected EOF".to_string());
        }
        let s = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_bytes(1)?[0])
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        let b = self.read_bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }

    fn read_u64(&mut self) -> Result<u64, String> {
        let b = self.read_bytes(8)?;
        Ok(u64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_raw() -> RawProfile {
        RawProfile {
            backend: "sigprof".to_string(),
            freq: 999,
            samples: vec![
                RawSample {
                    tid: 100,
                    frames: vec![
                        RawFrame { _pc: 1, name: Some("hot".into()), file: "main.ct".into(), line: 10, stop: false },
                        RawFrame { _pc: 2, name: Some("main".into()), file: "main.ct".into(), line: 1, stop: false },
                        RawFrame { _pc: 3, name: Some("main".into()), file: String::new(), line: 0, stop: true },
                    ],
                },
                RawSample {
                    tid: 100,
                    frames: vec![
                        RawFrame { _pc: 4, name: Some("task_a".into()), file: "main.ct".into(), line: 20, stop: false },
                        RawFrame {
                            _pc: 5,
                            name: Some("carrot_rt_ctx_entry".into()),
                            file: String::new(),
                            line: 0,
                            stop: false,
                        },
                        RawFrame {
                            _pc: 6,
                            name: Some("scheduler_loop".into()),
                            file: "task.ct".into(),
                            line: 5,
                            stop: false,
                        },
                    ],
                },
            ],
        }
    }

    #[test]
    fn task_stack_is_cut_at_ctx_entry() {
        let report = analyze(&sample_raw());
        let folded = format_folded(&report);
        assert!(folded.contains("main;hot 1\n"), "got:\n{folded}");
        assert!(folded.contains("task_a 1\n"), "got:\n{folded}");
        assert!(!folded.contains("scheduler_loop"), "scheduler frame leaked:\n{folded}");
        assert!(!folded.contains("carrot_rt_ctx_entry"), "ctx_entry leaked:\n{folded}");
    }

    #[test]
    fn svg_contains_search_and_frames() {
        let report = analyze(&sample_raw());
        let svg = format_svg(&report);
        assert!(svg.starts_with("<?xml"));
        assert!(svg.contains("searchPrompt"));
        assert!(svg.contains("hot"));
        assert!(svg.contains("task_a"));
    }

    #[test]
    fn speedscope_and_pprof_are_nonempty() {
        let report = analyze(&sample_raw());
        let ss = format_speedscope(&report);
        assert!(ss.contains("https://www.speedscope.app/file-format-schema.json"));
        assert!(ss.contains("\"hot\""));
        let pb = format_pprof(&report);
        assert!(!pb.is_empty());
        assert!(pb.windows(3).any(|w| w == b"hot"));
    }

    #[test]
    fn perf_script_parses_carrot_symbols() {
        let script = "\
app 1234 100.000: 1 cpu-clock:
\t401000 carrot.hot+0x10 (/tmp/app)
\t401100 carrot.main+0x20 (/tmp/app)

";
        let raw = parse_perf_script(script);
        assert_eq!(raw.samples.len(), 1);
        let report = analyze(&raw);
        assert_eq!(format_folded(&report), "main;hot 1\n");
    }
}
