//! Shared thread pool for compiling multiple programs and library archives in parallel (issue #1522).
//!
//! A build that compiles several library archives and/or a main program plans each one first, then hands every
//! compilation job to [`emit_batch`]. All jobs share one pool of up to `jobs` worker threads:
//!
//! - Partitioned jobs (`partition.rs`) push all of their codegen units into the queue up front.
//! - Single-module jobs (library archives and unpartitioned programs) lower their LLVM module on a worker thread;
//!   when split (`split.rs`), that worker pushes the split codegen units into the same shared queue so idle threads
//!   pick them up immediately.
//! - As each job finishes its last unit, `on_done` runs immediately so library archives and manifests can be written
//!   while other libraries and the main program are still compiling.

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use carrot_diag::SourceMap;
use carrot_tir::Program;

use crate::partition::{self, UnitInfo};
use crate::split::{self, UnitResult, unit_path};
use crate::{Emitted, LibraryCode, OptLevel, Options, PreparedModule, prepare_module, resolve_jobs, set_asm_syntax};

/// One compilation unit-of-work (a library archive or a program) in a parallel batch.
pub struct CompileJob<'a> {
    pub program: &'a Program,
    pub sources: &'a SourceMap,
    pub module_name: &'a str,
    pub object: PathBuf,
    pub opts: &'a Options,
}

/// Shared read-only view of `&[CompileJob<'_>]` across worker threads.
///
/// Sound for the same reason as `partition::Shared`: `Program` is borrowed shared while the threads run, and
/// `carrot_tir::lazy::shared_readers()` is held for the entire scope so lazy table decoding is serialized under
/// `carrot_tir`'s loading lock.
struct SharedJobs<'a>(&'a [CompileJob<'a>]);
// SAFETY: see struct doc comment.
unsafe impl Sync for SharedJobs<'_> {}

impl<'a> SharedJobs<'a> {
    fn get(&self, index: usize) -> &CompileJob<'a> {
        &self.0[index]
    }
}

struct SplitData {
    bitcode: Vec<u8>,
    plan: split::Plan,
    paths: Vec<PathBuf>,
    level: OptLevel,
    library_code: LibraryCode,
}

struct PartitionData {
    plan: partition::Plan,
    paths: Vec<PathBuf>,
}

enum JobState {
    PendingModule,
    Split { emitted: Emitted, data: Arc<SplitData>, results: Vec<Option<UnitResult>>, remaining: usize },
    Partition { data: Arc<PartitionData>, results: Vec<Option<(UnitResult, UnitInfo)>>, remaining: usize },
    Finished,
}

enum WorkItem {
    PrepareModule { job_idx: usize },
    SplitUnit { job_idx: usize, unit_idx: usize, data: Arc<SplitData> },
    PartitionUnit { job_idx: usize, unit_idx: usize, data: Arc<PartitionData> },
}

struct PoolState {
    queue: VecDeque<WorkItem>,
    active_prepares: usize,
    jobs: Vec<JobState>,
}

/// Compiles every job in `jobs` using one shared pool of up to `resolve_jobs(threads)` worker threads.
///
/// Calls `on_done(index, result)` as soon as job `index` finishes. Returns all results in input order.
pub fn emit_batch<F>(
    jobs: &[CompileJob<'_>],
    threads: usize,
    on_done: F,
) -> Result<Vec<Result<Emitted, String>>, String>
where
    F: Fn(usize, &Program, &Result<Emitted, String>) + Sync,
{
    if jobs.is_empty() {
        return Ok(Vec::new());
    }
    // The dialect is read when the target machine builds its assembly printer, so it is set first.
    if let Some(job) = jobs.first() {
        set_asm_syntax(job.opts.asm_syntax)?;
    }

    let mut queue = VecDeque::new();
    let mut states = Vec::with_capacity(jobs.len());
    let mut has_prepare = false;
    for (job_idx, job) in jobs.iter().enumerate() {
        if let Some(plan) = partition::plan(job.program, job.opts) {
            let paths: Vec<PathBuf> = (0..plan.units).map(|index| unit_path(&job.object, index)).collect();
            let units = plan.units;
            let data = Arc::new(PartitionData { plan, paths });
            for unit_idx in 0..units {
                queue.push_back(WorkItem::PartitionUnit { job_idx, unit_idx, data: Arc::clone(&data) });
            }
            states.push(JobState::Partition { data, results: (0..units).map(|_| None).collect(), remaining: units });
        } else {
            has_prepare = true;
            queue.push_back(WorkItem::PrepareModule { job_idx });
            states.push(JobState::PendingModule);
        }
    }

    let max_workers = resolve_jobs(threads);
    let workers = if has_prepare { max_workers.max(1) } else { max_workers.clamp(1, queue.len().max(1)) };

    let pool = Mutex::new(PoolState { queue, active_prepares: 0, jobs: states });
    let wake = Condvar::new();
    let final_results: Mutex<Vec<Option<Result<Emitted, String>>>> =
        Mutex::new((0..jobs.len()).map(|_| None).collect());

    let shared = SharedJobs(jobs);
    let _readers = carrot_tir::lazy::shared_readers();

    std::thread::scope(|scope| -> Result<(), String> {
        let mut handles = Vec::with_capacity(workers);
        for worker in 0..workers {
            let handle = std::thread::Builder::new()
                .name(format!("carrot-cgu-{worker}"))
                .stack_size(split::UNIT_STACK)
                .spawn_scoped(scope, || {
                    loop {
                        let item = {
                            let mut state = pool.lock().expect("a codegen thread panicked");
                            loop {
                                if let Some(item) = state.queue.pop_front() {
                                    if matches!(item, WorkItem::PrepareModule { .. }) {
                                        state.active_prepares += 1;
                                    }
                                    break Some(item);
                                }
                                if state.active_prepares == 0 {
                                    break None;
                                }
                                state = wake.wait(state).expect("a codegen thread panicked");
                            }
                        };
                        let Some(item) = item else { break };
                        match item {
                            WorkItem::PrepareModule { job_idx } => {
                                let job = shared.get(job_idx);
                                let prepared =
                                    prepare_module(job.program, job.sources, job.module_name, &job.object, job.opts);
                                let done = {
                                    let mut state = pool.lock().expect("a codegen thread panicked");
                                    state.active_prepares -= 1;
                                    match prepared {
                                        Ok(PreparedModule::Done(emitted)) => {
                                            state.jobs[job_idx] = JobState::Finished;
                                            if state.active_prepares == 0 && state.queue.is_empty() {
                                                wake.notify_all();
                                            }
                                            Some(Ok(emitted))
                                        }
                                        Err(e) => {
                                            state.jobs[job_idx] = JobState::Finished;
                                            if state.active_prepares == 0 && state.queue.is_empty() {
                                                wake.notify_all();
                                            }
                                            Some(Err(e))
                                        }
                                        Ok(PreparedModule::Split {
                                            emitted,
                                            bitcode,
                                            plan,
                                            paths,
                                            level,
                                            library_code,
                                        }) => {
                                            let units = plan.units;
                                            let data =
                                                Arc::new(SplitData { bitcode, plan, paths, level, library_code });
                                            for unit_idx in 0..units {
                                                state.queue.push_back(WorkItem::SplitUnit {
                                                    job_idx,
                                                    unit_idx,
                                                    data: Arc::clone(&data),
                                                });
                                            }
                                            state.jobs[job_idx] = JobState::Split {
                                                emitted,
                                                data,
                                                results: vec![None; units],
                                                remaining: units,
                                            };
                                            wake.notify_all();
                                            None
                                        }
                                    }
                                };
                                if let Some(res) = done {
                                    on_done(job_idx, job.program, &res);
                                    final_results.lock().expect("a codegen thread panicked")[job_idx] = Some(res);
                                }
                            }
                            WorkItem::SplitUnit { job_idx, unit_idx, data } => {
                                let job = shared.get(job_idx);
                                let started = Instant::now();
                                let res = split::emit_unit(
                                    &data.bitcode,
                                    &data.plan,
                                    unit_idx,
                                    data.level,
                                    &data.paths[unit_idx],
                                    job.opts.object_cache.as_ref(),
                                    data.library_code,
                                );
                                let took = started.elapsed();
                                let finished = {
                                    let mut state = pool.lock().expect("a codegen thread panicked");
                                    match &mut state.jobs[job_idx] {
                                        JobState::Split { results, remaining, .. } => {
                                            results[unit_idx] = Some((res, took));
                                            *remaining -= 1;
                                            if *remaining == 0 {
                                                match std::mem::replace(&mut state.jobs[job_idx], JobState::Finished) {
                                                    JobState::Split { emitted, data, results, .. } => {
                                                        Some((emitted, data, results))
                                                    }
                                                    _ => unreachable!(),
                                                }
                                            } else {
                                                None
                                            }
                                        }
                                        _ => unreachable!(),
                                    }
                                };
                                if let Some((mut emitted, data, results)) = finished {
                                    let res =
                                        finalize_split(&mut emitted, &data.paths, results, job.opts).map(|()| emitted);
                                    on_done(job_idx, job.program, &res);
                                    final_results.lock().expect("a codegen thread panicked")[job_idx] = Some(res);
                                }
                            }
                            WorkItem::PartitionUnit { job_idx, unit_idx, data } => {
                                let job = shared.get(job_idx);
                                let started = Instant::now();
                                let mut info = UnitInfo::default();
                                let res = partition::emit_unit(
                                    job.program,
                                    job.sources,
                                    job.module_name,
                                    job.opts,
                                    &data.plan,
                                    unit_idx,
                                    &data.paths[unit_idx],
                                    &mut info,
                                );
                                let entry = ((res, started.elapsed()), info);
                                let finished = {
                                    let mut state = pool.lock().expect("a codegen thread panicked");
                                    match &mut state.jobs[job_idx] {
                                        JobState::Partition { results, remaining, .. } => {
                                            results[unit_idx] = Some(entry);
                                            *remaining -= 1;
                                            if *remaining == 0 {
                                                match std::mem::replace(&mut state.jobs[job_idx], JobState::Finished) {
                                                    JobState::Partition { data, results, .. } => Some((data, results)),
                                                    _ => unreachable!(),
                                                }
                                            } else {
                                                None
                                            }
                                        }
                                        _ => unreachable!(),
                                    }
                                };
                                if let Some((data, results)) = finished {
                                    let res = partition::finalize(job.program, job.opts, data.paths.clone(), results);
                                    on_done(job_idx, job.program, &res);
                                    final_results.lock().expect("a codegen thread panicked")[job_idx] = Some(res);
                                }
                            }
                        }
                    }
                })
                .map_err(|e| format!("cannot start a code generation thread: {e}"))?;
            handles.push(handle);
        }
        for handle in handles {
            if handle.join().is_err() {
                return Err("a code generation thread panicked".to_string());
            }
        }
        Ok(())
    })?;

    Ok(final_results
        .into_inner()
        .expect("a codegen thread panicked")
        .into_iter()
        .map(|entry| entry.unwrap_or_else(|| Err("a compilation job was not completed".to_string())))
        .collect())
}

fn finalize_split(
    emitted: &mut Emitted,
    paths: &[PathBuf],
    results: Vec<Option<UnitResult>>,
    opts: &Options,
) -> Result<(), String> {
    let mut times = Vec::with_capacity(results.len());
    let mut keys = HashSet::new();
    for entry in results {
        let (result, took) = entry.unwrap_or((Err("a codegen unit was not compiled".to_string()), Duration::ZERO));
        keys.extend(result?);
        times.push(took);
    }
    if let Some(cache) = &opts.object_cache {
        cache.prune(&keys);
    }
    emitted.objects = paths.to_vec();
    emitted.unit_times = times;
    Ok(())
}
