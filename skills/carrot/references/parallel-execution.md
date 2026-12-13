# Parallel Execution and Blocking I/O

## CPU Work on the Task Scheduler

Use `std.parallel` for CPU-bound transformations and reductions, or
`task.scope` when you need to choose the number or size of work units. Tasks
share a scheduler with one worker per processor by default, clamped to 2–64.
Call `task.set_workers(n)` before the first task to set the worker count. A
pipeline uses scoped tasks on that same scheduler. When a pipeline inside a
task waits for its scope, it parks the caller and frees the worker to run
other tasks.

Pipeline splitting (PR4) runs inline for up to 32 source positions or with one
configured worker. Otherwise it targets `min(workers * 4, 64)` chunks with a
nominal minimum chunk size of 32. The last chunk may be shorter. The earlier
fixed 1,024-position floor could give 2,000 files just two chunks. For a small
number of expensive CPU jobs, split the input yourself and spawn one scoped
task per subdivision. Borrowed inputs and disjoint output locals must outlive
the scope body. [Chunking change (#1421)](https://github.com/RicardoMilos7/carrot/issues/1421)

```carrot
fn sum_range(start: i32, end: i32): i32 {
    let mut sum = 0
    for n in start..end {
        sum = sum + n
    }
    sum
}

test "scoped tasks combine partial results" {
    let mut left = 0
    let mut right = 0
    task.scope(|s| {
        s.spawn(|| { left = sum_range(0, 5) })
        s.spawn(|| { right = sum_range(5, 10) })
    })
    assert_eq(left + right, 45)?
}
```

Use `par_iter().map(...)` when you can borrow the input (`T: Sync`). Use
`par_into_iter()` to move `T: Send` items. Its current implementation moves
items to a single `List<Option<T>>` buffer and takes disjoint slots without
per-item locks. Older releases used one `Mutex<Option<T>>` per item. The
borrowed path avoids the staging buffer in either implementation.
[Owned iteration change (#1422)](https://github.com/RicardoMilos7/carrot/issues/1422)

## Blocking Work on OS Threads

Use `thread.spawn` for batches of blocking work such as reading many files,
hashing from disk, or waiting on external processes. File operations inside a
task use `offload` to park the task and run the operation on the reactor's
helper pool, which has at most four threads on Windows. The reactor source
reports about 100 µs per round trip. `fs.read` opens the file, looks up
metadata by path, and reads until EOF. Those operations can each incur a
round trip. Socket readiness APIs can park through the reactor directly.

Batch related calls when an API can do the work in one operation. For example,
`fs.copy_file` opens the files separately, then sends the entire byte-copy
loop (`copy_fds`) through one `offload` call.

An OS thread started with `thread.spawn` has its own stack and runs outside
the task scheduler. Scheduler workers set thread-local state that
`reactor.offload` checks through `in_task()`. On a plain OS thread, the
offloaded closure runs inline without a helper-pool trip or task park/wake.
That thread can block in the kernel while its siblings continue. A pipeline
or `task.scope` started from an OS thread still uses the task scheduler for
the work it spawns. This lets a program use OS threads for a read phase and
tasks for a later CPU phase.

- `thread.spawn` requires a `Send` `FnOnce(): T` closure and a `Send` result.
  The closure must own its captures. A borrowed `&Filter` capture fails with
  E0171. Move an owned batch of paths into the closure, clone small config,
  or pass an owned `Shared<T>` handle for read-only rules.
  [Sharing immutable config and rule sets](./memory-and-errors.md#sharing-immutable-config-and-rule-sets)
- Spawn a bounded number of threads to process batches. Thread creation has
  an OS cost. `Thread<T>.join()` blocks the caller, so join on the main
  thread or another OS thread. Joining on a task worker holds that worker
  until the thread finishes.
- Choose a configurable or fixed thread count, or get it from the surrounding
  environment. `std` has no public processor-count or scheduler worker-count
  getter. [Processor-count API (#1424)](https://github.com/RicardoMilos7/carrot/issues/1424)

In the `lines` code counter's counting phase, changing a `par_into_iter()`
pipeline to 16 OS threads processing contiguous chunks took a 2,000-file tree
from about 701 ms to 158 ms with identical output. Each thread returned its
own results, which the main thread joined in source order.
[Workload measurements (#1420)](https://github.com/RicardoMilos7/carrot/issues/1420)

## Dynamic Batches for Uneven File Sizes

Contiguous chunks are straightforward to join in order, but one chunk with
several large files can keep a worker busy after the others finish. For uneven
work, put the input list and an `AtomicUsize` ticket initialized to zero in
`Shared` handles. Give each OS thread a clone of both handles. Each thread
loops on `ticket.get().fetch_add(batch_size)` to claim the next range, stops
when its start is past the input, and clamps the end to the list length.
Start with a small batch such as 16 paths and measure on the actual workload.

Accumulate results locally, then merge once per batch into a shared
`Mutex<List<...>>` sink. Batches can complete in any order. Keep the source
index with each result and sort by index after joining if the caller needs
source order. This uses a bounded set of workers for one phase.
[Persistent or scoped OS threads (#1425)](https://github.com/RicardoMilos7/carrot/issues/1425)
