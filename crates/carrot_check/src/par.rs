//! Running the per-body checks on several threads (issue #1485).
//!
//! Every check reads one body and the signatures and type definitions of the rest of the program, and writes nothing
//! shared, so the bodies of a phase are checked in parallel and their results are put back in body order. Each body
//! reports into its own list, and the lists are appended in body order, so the diagnostics are exactly those of a
//! run on one thread, whatever the number of workers.

use std::sync::atomic::{AtomicUsize, Ordering};

/// The number of workers the embedder asked for (`-j`); 0 leaves it to `CARROT_JOBS`, then the machine.
static JOBS: AtomicUsize = AtomicUsize::new(0);

/// Below this many bodies a phase runs on the calling thread: starting threads costs more than it saves.
const MIN_BODIES: usize = 64;
/// Each worker gets at least this many bodies.
const BODIES_PER_WORKER: usize = 32;
/// The most workers a phase starts when nothing asks for a number: past this the bodies are too small a job each.
const DEFAULT_MAX_WORKERS: usize = 8;
/// Bodies a worker takes at a time from the shared counter.
const CHUNK: usize = 8;
/// The checks recurse over the typed tree; a worker gets a stack as deep as the compiler's own thread.
const STACK: usize = 64 << 20;

/// Sets how many threads the memory checks may use: the front end's `-j`. 0 restores the default (`CARROT_JOBS`,
/// then the machine's parallelism, at most eight); 1 checks every body on the calling thread.
pub fn set_jobs(jobs: usize) {
    JOBS.store(jobs, Ordering::Relaxed);
}

/// How many workers a phase of `bodies` bodies uses.
pub(crate) fn workers(bodies: usize) -> usize {
    if bodies < MIN_BODIES {
        return 1;
    }
    let requested = match JOBS.load(Ordering::Relaxed) {
        0 => env_jobs()
            .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()).min(DEFAULT_MAX_WORKERS)),
        jobs => jobs,
    };
    requested.min(bodies / BODIES_PER_WORKER).max(1)
}

fn env_jobs() -> Option<usize> {
    std::env::var("CARROT_JOBS").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|&n| n > 0)
}

/// `work(0)`, ..., `work(n - 1)` on up to `workers` threads, in index order. With one worker, on this thread.
pub(crate) fn map<T: Send>(n: usize, workers: usize, work: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let workers = workers.min(n.div_ceil(CHUNK)).max(1);
    if workers == 1 {
        return (0..n).map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let mut slots: Vec<Option<T>> = std::iter::repeat_with(|| None).take(n).collect();
    std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|_| {
                std::thread::Builder::new()
                    .name("carrot-check".to_string())
                    .stack_size(STACK)
                    .spawn_scoped(scope, || {
                        let mut done = Vec::new();
                        loop {
                            let start = next.fetch_add(CHUNK, Ordering::Relaxed);
                            if start >= n {
                                break done;
                            }
                            for i in start..(start + CHUNK).min(n) {
                                done.push((i, work(i)));
                            }
                        }
                    })
                    .expect("cannot start a memory-check thread")
            })
            .collect();
        for handle in handles {
            let done = handle.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
            for (i, value) in done {
                slots[i] = Some(value);
            }
        }
    });
    slots.into_iter().map(|slot| slot.expect("every body was checked")).collect()
}

/// Read-only access to the program for the workers of a phase.
///
/// The typed program is not `Sync` as a type: its tables are [`carrot_tir::LazyVec`]s whose entries a library's
/// decoder makes on first read, and the decoders hold `Rc` state. Sharing it is sound because nothing else is shared:
///
/// * the types inside it use `Arc`, so the workers may copy them;
/// * an entry that is already made is only read; one that is not is made under `carrot_tir`'s loading lock, one
///   thread at a time, and the decoders' `Rc` state is touched only while it is held;
/// * the program is borrowed shared for the whole phase, so nothing changes it while the workers run, and the
///   results are written back on the calling thread afterwards.
pub(crate) struct Shared<T>(T);

impl<T: Copy> Shared<T> {
    pub(crate) fn new(value: T) -> Self {
        Shared(value)
    }

    /// The shared value. A method, so a worker's closure captures the whole wrapper and not the field.
    pub(crate) fn get(&self) -> T {
        self.0
    }
}

// SAFETY: see the type's documentation; `T` is a set of shared references into the program being checked.
unsafe impl<T> Sync for Shared<T> {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_come_back_in_index_order_whatever_the_worker_count() {
        let expected: Vec<usize> = (0..1000).map(|i| i * i).collect();
        for workers in [1, 2, 3, 8, 64] {
            assert_eq!(map(1000, workers, |i| i * i), expected, "{workers} workers");
        }
        assert_eq!(map(0, 4, |i| i), Vec::<usize>::new());
    }

    #[test]
    fn small_phases_stay_on_one_thread() {
        assert_eq!(workers(0), 1);
        assert_eq!(workers(MIN_BODIES - 1), 1);
        set_jobs(4);
        assert_eq!(workers(10_000), 4);
        assert_eq!(workers(MIN_BODIES), MIN_BODIES / BODIES_PER_WORKER, "each worker gets enough bodies");
        set_jobs(1);
        assert_eq!(workers(10_000), 1, "-j 1 is sequential");
        set_jobs(0);
    }
}
