//! Allocation profiler analysis and reporting (`burdin run --profile-alloc`, issue #633).
//!
//! The compiled program's tracking allocator writes a binary stream of allocation events (with symbolized Burdin
//! stacks from the `-g` frame table) to a temporary trace file. After the program exits, this module parses the
//! trace, computes totals, call-site breakdowns, peak live memory and when it occurred, short-lived allocations in
//! loops, and leaks, and formats both the human-readable text report and the folded-stack format that flame-graph
//! viewers (`flamegraph.pl`, `inferno`, `speedscope`) read.

use std::collections::{BTreeMap, HashMap};
use std::fmt::Write as _;
use std::path::Path;

/// One symbolized frame captured by the runtime's `-g` frame table.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) struct Frame {
    pub(crate) name: String,
    pub(crate) file: String,
    pub(crate) line: u32,
}

/// One event recorded by the runtime tracking allocator.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Event {
    Alloc { ptr: u64, size: u64, site: String, frames: Vec<Frame> },
    Realloc { old_ptr: u64, new_ptr: u64, new_size: u64, site: String, frames: Vec<Frame> },
    Free { ptr: u64 },
}

/// Summary of one allocation call site (grouped by source site and symbolized stack).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SiteSummary {
    pub(crate) site: String,
    pub(crate) stack: Vec<String>,
    pub(crate) allocs: u64,
    pub(crate) total_bytes: u64,
}

/// Summary of a call site with short-lived allocations in a loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ShortLivedSummary {
    pub(crate) site: String,
    pub(crate) stack: Vec<String>,
    pub(crate) short_lived_allocs: u64,
    pub(crate) total_bytes: u64,
    pub(crate) avg_lifetime_allocs: u64,
}

/// Summary of leaked blocks from one call site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LeakSummary {
    pub(crate) site: String,
    pub(crate) stack: Vec<String>,
    pub(crate) count: u64,
    pub(crate) bytes: u64,
}

/// The analyzed allocation profile of one program run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct AllocReport {
    pub(crate) total_allocs: u64,
    pub(crate) total_bytes: u64,
    pub(crate) total_frees: u64,
    pub(crate) peak_live_bytes: u64,
    pub(crate) peak_live_count: u64,
    pub(crate) peak_alloc_seq: u64,
    pub(crate) peak_site: String,
    pub(crate) peak_stack: Vec<String>,
    pub(crate) top_sites: Vec<SiteSummary>,
    pub(crate) short_lived: Vec<ShortLivedSummary>,
    pub(crate) leaks: Vec<LeakSummary>,
    pub(crate) total_leaked_allocs: u64,
    pub(crate) total_leaked_bytes: u64,
    pub(crate) folded: Vec<(String, u64)>,
}

/// A freed allocation whose lifetime (in allocation events) is at most this many events is counted as short-lived.
const SHORT_LIVED_MAX_LIFETIME: u64 = 4;

/// Minimum number of short-lived freed allocations at one site before it is reported as a loop-allocation hotspot.
const SHORT_LIVED_MIN_COUNT: u64 = 4;

/// Maximum number of top call sites shown in the text report.
const TOP_SITES_LIMIT: usize = 20;

/// Parses a binary trace file written by `burdin_rt_prof_*`.
pub(crate) fn parse_trace(bytes: &[u8]) -> Result<Vec<Event>, String> {
    let mut cursor = Cursor::new(bytes);
    let mut events = Vec::new();
    while !cursor.is_empty() {
        let tag = cursor.read_u8()?;
        match tag {
            1 => {
                let ptr = cursor.read_u64()?;
                let size = cursor.read_u64()?;
                let (site, frames) = cursor.read_site_and_frames()?;
                events.push(Event::Alloc { ptr, size, site, frames });
            }
            2 => {
                let old_ptr = cursor.read_u64()?;
                let new_ptr = cursor.read_u64()?;
                let new_size = cursor.read_u64()?;
                let (site, frames) = cursor.read_site_and_frames()?;
                events.push(Event::Realloc { old_ptr, new_ptr, new_size, site, frames });
            }
            3 => {
                let ptr = cursor.read_u64()?;
                events.push(Event::Free { ptr });
            }
            other => return Err(format!("corrupt allocation profile trace: unknown event tag {other}")),
        }
    }
    Ok(events)
}

/// Converts raw innermost-first frames from the runtime into a root-first list of Burdin function names.
fn root_first_stack(frames: &[Frame]) -> Vec<String> {
    let mut names: Vec<String> = frames.iter().rev().map(|f| f.name.clone()).collect();
    // The C process entry point `main` sits directly above the Burdin `main` function; collapse the duplicate.
    if names.len() >= 2 && names[0] == "main" && names[1] == "main" {
        names.remove(0);
    }
    names
}

/// Normalizes path separators in a source site so reports are identical across platforms.
fn normalize_site(site: &str) -> String {
    site.replace('\\', "/")
}

#[derive(Default)]
struct SiteAcc {
    allocs: u64,
    total_bytes: u64,
    frees: u64,
    short_lived_frees: u64,
    short_lived_bytes: u64,
    short_lived_lifetime_sum: u64,
}

struct LiveBlock {
    size: u64,
    alloc_seq: u64,
    site: String,
    stack: Vec<String>,
}

/// Analyzes a sequence of allocation events into an [`AllocReport`].
pub(crate) fn analyze(events: &[Event]) -> AllocReport {
    let mut live: HashMap<u64, LiveBlock> = HashMap::new();
    let mut sites: BTreeMap<(String, Vec<String>), SiteAcc> = BTreeMap::new();

    let mut total_allocs: u64 = 0;
    let mut total_bytes: u64 = 0;
    let mut total_frees: u64 = 0;
    let mut live_bytes: u64 = 0;
    let mut peak_live_bytes: u64 = 0;
    let mut peak_live_count: u64 = 0;
    let mut peak_alloc_seq: u64 = 0;
    let mut peak_site = String::new();
    let mut peak_stack: Vec<String> = Vec::new();

    for event in events {
        match event {
            Event::Alloc { ptr, size, site, frames } => {
                total_allocs += 1;
                total_bytes += *size;
                let site = normalize_site(site);
                let stack = root_first_stack(frames);
                let acc = sites.entry((site.clone(), stack.clone())).or_default();
                acc.allocs += 1;
                acc.total_bytes += *size;

                live_bytes += *size;
                live.insert(
                    *ptr,
                    LiveBlock { size: *size, alloc_seq: total_allocs, site: site.clone(), stack: stack.clone() },
                );
                if live_bytes > peak_live_bytes {
                    peak_live_bytes = live_bytes;
                    peak_live_count = live.len() as u64;
                    peak_alloc_seq = total_allocs;
                    peak_site = site;
                    peak_stack = stack;
                }
            }
            Event::Realloc { old_ptr, new_ptr, new_size, site, frames } => {
                if *old_ptr != 0
                    && let Some(old) = live.remove(old_ptr)
                {
                    live_bytes = live_bytes.saturating_sub(old.size);
                    total_frees += 1;
                    record_free(&mut sites, &old, total_allocs);
                }
                total_allocs += 1;
                total_bytes += *new_size;
                let site = normalize_site(site);
                let stack = root_first_stack(frames);
                let acc = sites.entry((site.clone(), stack.clone())).or_default();
                acc.allocs += 1;
                acc.total_bytes += *new_size;

                live_bytes += *new_size;
                live.insert(
                    *new_ptr,
                    LiveBlock { size: *new_size, alloc_seq: total_allocs, site: site.clone(), stack: stack.clone() },
                );
                if live_bytes > peak_live_bytes {
                    peak_live_bytes = live_bytes;
                    peak_live_count = live.len() as u64;
                    peak_alloc_seq = total_allocs;
                    peak_site = site;
                    peak_stack = stack;
                }
            }
            Event::Free { ptr } => {
                if let Some(old) = live.remove(ptr) {
                    live_bytes = live_bytes.saturating_sub(old.size);
                    total_frees += 1;
                    record_free(&mut sites, &old, total_allocs);
                }
            }
        }
    }

    let mut top_sites: Vec<SiteSummary> = sites
        .iter()
        .map(|((site, stack), acc)| SiteSummary {
            site: site.clone(),
            stack: stack.clone(),
            allocs: acc.allocs,
            total_bytes: acc.total_bytes,
        })
        .collect();
    top_sites.sort_by(|a, b| {
        b.total_bytes
            .cmp(&a.total_bytes)
            .then_with(|| b.allocs.cmp(&a.allocs))
            .then_with(|| a.site.cmp(&b.site))
            .then_with(|| a.stack.cmp(&b.stack))
    });

    let mut short_lived: Vec<ShortLivedSummary> = sites
        .iter()
        .filter_map(|((site, stack), acc)| {
            if acc.short_lived_frees >= SHORT_LIVED_MIN_COUNT && acc.short_lived_frees * 2 >= acc.frees {
                Some(ShortLivedSummary {
                    site: site.clone(),
                    stack: stack.clone(),
                    short_lived_allocs: acc.short_lived_frees,
                    total_bytes: acc.short_lived_bytes,
                    avg_lifetime_allocs: acc.short_lived_lifetime_sum / acc.short_lived_frees,
                })
            } else {
                None
            }
        })
        .collect();
    short_lived.sort_by(|a, b| {
        b.short_lived_allocs
            .cmp(&a.short_lived_allocs)
            .then_with(|| b.total_bytes.cmp(&a.total_bytes))
            .then_with(|| a.site.cmp(&b.site))
    });

    let mut leak_map: BTreeMap<(String, Vec<String>), (u64, u64)> = BTreeMap::new();
    let mut total_leaked_allocs = 0;
    let mut total_leaked_bytes = 0;
    for block in live.values() {
        total_leaked_allocs += 1;
        total_leaked_bytes += block.size;
        let entry = leak_map.entry((block.site.clone(), block.stack.clone())).or_default();
        entry.0 += 1;
        entry.1 += block.size;
    }
    let mut leaks: Vec<LeakSummary> =
        leak_map.into_iter().map(|((site, stack), (count, bytes))| LeakSummary { site, stack, count, bytes }).collect();
    leaks.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| b.count.cmp(&a.count)).then_with(|| a.site.cmp(&b.site)));

    let mut folded_map: BTreeMap<String, u64> = BTreeMap::new();
    for ((site, stack), acc) in &sites {
        let key = if stack.is_empty() { site.clone() } else { format!("{} ({site})", stack.join(";")) };
        *folded_map.entry(key).or_default() += acc.total_bytes;
    }
    let folded: Vec<(String, u64)> = folded_map.into_iter().collect();

    AllocReport {
        total_allocs,
        total_bytes,
        total_frees,
        peak_live_bytes,
        peak_live_count,
        peak_alloc_seq,
        peak_site,
        peak_stack,
        top_sites,
        short_lived,
        leaks,
        total_leaked_allocs,
        total_leaked_bytes,
        folded,
    }
}

fn record_free(sites: &mut BTreeMap<(String, Vec<String>), SiteAcc>, block: &LiveBlock, current_alloc_seq: u64) {
    let acc = sites.entry((block.site.clone(), block.stack.clone())).or_default();
    acc.frees += 1;
    let lifetime = current_alloc_seq.saturating_sub(block.alloc_seq);
    if lifetime <= SHORT_LIVED_MAX_LIFETIME {
        acc.short_lived_frees += 1;
        acc.short_lived_bytes += block.size;
        acc.short_lived_lifetime_sum += lifetime;
    }
}

/// Formats the human-readable text report printed to stderr on `burdin run --profile-alloc`.
pub(crate) fn format_text_report(report: &AllocReport, flamegraph_path: Option<&Path>) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "=== allocation profile ===");
    let _ = writeln!(out, "total allocations: {} ({} bytes)", report.total_allocs, report.total_bytes);
    let _ = writeln!(out, "total frees: {}", report.total_frees);
    if report.peak_live_bytes > 0 {
        let _ = writeln!(
            out,
            "peak live memory: {} bytes ({} live allocations) at allocation #{}",
            report.peak_live_bytes, report.peak_live_count, report.peak_alloc_seq
        );
        let _ = writeln!(out, "  at {}", report.peak_site);
        if !report.peak_stack.is_empty() {
            let _ = writeln!(out, "  stack: {}", report.peak_stack.join(" -> "));
        }
    } else {
        let _ = writeln!(out, "peak live memory: 0 bytes");
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "top call sites (by bytes):");
    if report.top_sites.is_empty() {
        let _ = writeln!(out, "  none");
    } else {
        for (i, site) in report.top_sites.iter().take(TOP_SITES_LIMIT).enumerate() {
            let _ = writeln!(out, "  {}. {} bytes ({} allocs) at {}", i + 1, site.total_bytes, site.allocs, site.site);
            if !site.stack.is_empty() {
                let _ = writeln!(out, "     stack: {}", site.stack.join(" -> "));
            }
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "short-lived allocations in loops:");
    if report.short_lived.is_empty() {
        let _ = writeln!(out, "  none");
    } else {
        for item in &report.short_lived {
            let _ = writeln!(
                out,
                "  {} short-lived allocs ({} bytes, avg lifetime {} allocs) at {}",
                item.short_lived_allocs, item.total_bytes, item.avg_lifetime_allocs, item.site
            );
            if !item.stack.is_empty() {
                let _ = writeln!(out, "     stack: {}", item.stack.join(" -> "));
            }
        }
    }

    let _ = writeln!(out);
    let _ = writeln!(out, "leaks:");
    if report.leaks.is_empty() {
        let _ = writeln!(out, "  none");
    } else {
        let _ =
            writeln!(out, "  {} leaked allocation(s), {} bytes", report.total_leaked_allocs, report.total_leaked_bytes);
        for leak in &report.leaks {
            let _ = writeln!(out, "  {} alloc(s), {} bytes at {}", leak.count, leak.bytes, leak.site);
            if !leak.stack.is_empty() {
                let _ = writeln!(out, "     stack: {}", leak.stack.join(" -> "));
            }
        }
    }

    if let Some(path) = flamegraph_path {
        let _ = writeln!(out);
        let _ = writeln!(out, "flamegraph (folded stacks): {}", path.display());
    }
    out
}

/// Formats the folded stacks file (`frame1;frame2;... <bytes>\n`) for flame-graph viewers.
pub(crate) fn format_folded_stacks(report: &AllocReport) -> String {
    let mut out = String::new();
    for (stack, bytes) in &report.folded {
        let _ = writeln!(out, "{stack} {bytes}");
    }
    out
}

/// Reads the trace file, analyzes it, writes the optional folded flamegraph, and prints the text report to stderr.
pub(crate) fn finish(trace_path: &Path, flamegraph_path: Option<&Path>) -> Result<(), String> {
    let bytes = if trace_path.exists() {
        std::fs::read(trace_path).map_err(|e| format!("cannot read allocation profile trace: {e}"))?
    } else {
        Vec::new()
    };
    let events = parse_trace(&bytes)?;
    let report = analyze(&events);
    if let Some(path) = flamegraph_path {
        let folded = format_folded_stacks(&report);
        std::fs::write(path, folded).map_err(|e| format!("cannot write flamegraph to {}: {e}", path.display()))?;
    }
    eprint!("{}", format_text_report(&report, flamegraph_path));
    Ok(())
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

    fn read_exact(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos + n > self.bytes.len() {
            return Err("truncated allocation profile trace".to_string());
        }
        let slice = &self.bytes[self.pos..self.pos + n];
        self.pos += n;
        Ok(slice)
    }

    fn read_u8(&mut self) -> Result<u8, String> {
        Ok(self.read_exact(1)?[0])
    }

    fn read_u32(&mut self) -> Result<u32, String> {
        let b: [u8; 4] = self.read_exact(4)?.try_into().expect("4 bytes");
        Ok(u32::from_ne_bytes(b))
    }

    fn read_u64(&mut self) -> Result<u64, String> {
        let b: [u8; 8] = self.read_exact(8)?.try_into().expect("8 bytes");
        Ok(u64::from_ne_bytes(b))
    }

    fn read_string(&mut self) -> Result<String, String> {
        let len = self.read_u32()? as usize;
        let bytes = self.read_exact(len)?;
        Ok(String::from_utf8_lossy(bytes).into_owned())
    }

    fn read_site_and_frames(&mut self) -> Result<(String, Vec<Frame>), String> {
        let site = self.read_string()?;
        let count = self.read_u32()? as usize;
        let mut frames = Vec::with_capacity(count);
        for _ in 0..count {
            let name = self.read_string()?;
            let file = self.read_string()?;
            let line = self.read_u32()?;
            frames.push(Frame { name, file, line });
        }
        Ok((site, frames))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(name: &str) -> Frame {
        Frame { name: name.to_string(), file: "main.bd".to_string(), line: 1 }
    }

    #[test]
    fn analyzes_peak_short_lived_and_leaks() {
        let mut events = Vec::new();
        // 5 short-lived allocations in a loop at loop.bd:10:5
        for i in 0..5u64 {
            let ptr = 0x1000 + i * 0x100;
            events.push(Event::Alloc {
                ptr,
                size: 64,
                site: "loop.bd:10:5".to_string(),
                frames: vec![frame("work_loop"), frame("main")],
            });
            events.push(Event::Free { ptr });
        }
        // One large leaked allocation at leak.bd:20:5
        events.push(Event::Alloc {
            ptr: 0x9000,
            size: 1024,
            site: "leak.bd:20:5".to_string(),
            frames: vec![frame("make_leak"), frame("main")],
        });

        let report = analyze(&events);
        assert_eq!(report.total_allocs, 6);
        assert_eq!(report.total_bytes, 5 * 64 + 1024);
        assert_eq!(report.total_frees, 5);
        assert_eq!(report.peak_live_bytes, 1024);
        assert_eq!(report.peak_alloc_seq, 6);
        assert_eq!(report.peak_site, "leak.bd:20:5");
        assert_eq!(report.peak_stack, vec!["main", "make_leak"]);
        assert_eq!(report.short_lived.len(), 1);
        assert_eq!(report.short_lived[0].short_lived_allocs, 5);
        assert_eq!(report.leaks.len(), 1);
        assert_eq!(report.total_leaked_allocs, 1);
        assert_eq!(report.total_leaked_bytes, 1024);

        let folded = format_folded_stacks(&report);
        assert!(folded.contains("main;make_leak (leak.bd:20:5) 1024\n"));
        assert!(folded.contains("main;work_loop (loop.bd:10:5) 320\n"));
    }
}
