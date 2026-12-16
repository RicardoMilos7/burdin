---
title: Concurrency
description: Tasks, scoped tasks, channels, and shared state with Mutex, using Carrot's own worker pool.
---

Carrot runs work concurrently with *tasks*. A task is a closure that runs on a pool of worker threads that the runtime
manages. Tasks communicate through `Channel<T>` values, or share state through a `Mutex<T>`. The compiler checks that
data is only shared in ways that are safe, so a data race is not something a program can express by accident.

## Spawning tasks

`task.spawn` starts a closure in the background and returns a `JoinHandle`. `join()` waits for the task and returns what
the closure returned:

```carrot
fn square_all(values: List<i32>): i32 {
    let handle = task.spawn(|| {
        let mut total = 0
        for v in values {
            total = total + v * v
        }
        total
    })
    handle.join()
}

fn main() {
    let mut values = List<i32>.new()
    for v in [1, 2, 3, 4] {
        values.push(v)
    }
    println("{square_all(values)}")
}
```

The closure takes its variables by move, because a task can outlive the code that started it. That is why `values` is an
owned parameter, `List<i32>` and not `&List<i32>`: a borrowed value cannot be moved into a task. To let a task use a
value that the caller keeps, share it with `Shared<T>` instead.

Tasks are scheduled cooperatively. A task can give up its worker when it waits, calls `task.yield()`, or reaches a
loop safepoint. The compiler polls every 4,096 loop back-edges in application and dependency code so a long loop can
give other queued tasks a turn. A task can resume on a different worker after a yield.

Call `task.yield_if_needed()` at a point where work can pause, such as between recursive steps. It returns immediately
when no other task is ready or when called outside a task. In deterministic tests, both loop safepoints and
`task.yield_if_needed()` leave the schedule unchanged. Waits and explicit `task.yield()` still work.

### Task stack size

`task.spawn` and `Scope.spawn` default to a 256 KiB stack reservation. For work such as recursive tree traversal,
pass a byte count to `task.spawn_with_stack` or `Scope.spawn_with_stack`. The runtime rounds it up to a multiple of
64 KiB with a minimum of 64 KiB. Pages are committed as needed. If a task runs out of stack, its guard causes
`panic: stack overflow` and the program aborts. Windows uses the system's fiber guard and reserves part of the stack
for fiber bookkeeping and overflow handling.

```carrot
fn depth(remaining: i32): i32 {
    if remaining == 0 {
        return 0
    }
    1 + depth(remaining - 1)
}

fn main() {
    let task_handle = task.spawn_with_stack(1024 * 1024, || depth(512))
    println("{task_handle.join()}")
}
```

## Scoped tasks

When tasks only need data for a short time, `task.scope` lets them borrow locals. The scope waits for every task it started
before it returns, so the borrows cannot outlive the data:

```carrot
fn main() {
    let mut left = 0
    let mut right = 0
    task.scope(|s| {
        s.spawn_with_stack(512 * 1024, || {
            left = 10
        })
        s.spawn(|| {
            right = 32
        })
    })
    println("{left + right}")
}
```

### Cancellation and task groups

Pass a `task.CancellationToken` to `task.scope_with_token` to share a stop signal with its tasks.
Inside a scoped task, `task.current_cancellation_token()` also gives nested scopes access to the signal.
Tasks can check `is_cancelled()`, wait for the signal, or call `wait_timeout(duration)`. Cancelling wakes
those waiters. The scope still joins every task before releasing its borrows.

```carrot
fn main() {
    let stop = task.CancellationToken.new()
    task.scope_with_token(&stop, |s| {
        s.spawn(|| {
            task.current_cancellation_token().unwrap().wait()
            println("stopped")
        })
        stop.cancel()
    })
}
```

Use `concurrency.TaskGroup<T>` for several owned jobs. Each job gets the group's token.
`join()` returns their results in submission order, and dropping the group cancels and joins its jobs.

### Timeouts and timers

`task.with_timeout(duration, operation)` and `task.with_deadline(instant, operation)` can wrap an
owned operation that blocks an OS thread. Both return `Option.None` on expiry. An operation that
has already started may keep running and perform side effects after expiry. Give it a cancellation
token if it can stop cooperatively. To wait for a single channel, use `recv_timeout` or `recv_until`.
They report a value, a closed and drained channel, or expiry through `TryRecv`.

```carrot
fn main() {
    let result = task.with_timeout(time.Duration.from_secs(5), || 6 * 7)
    assert_eq(result, Option.Some(42))
}
```

Use `time.sleep_until(instant)` for a monotonic deadline and `time.Delay.new(duration)` to start a
one-shot timer before waiting on it. `time.Interval.new(period)` starts a repeating timer.
`tick()` returns the scheduled instant. It skips missed ticks and keeps future ticks aligned to the original schedule.

## Channels

A `Channel<T>` carries values from one task to another. `send` queues a value, and `recv` takes the next one, waiting if
there is none yet. A channel can be cloned, and every clone sends to the same queue. Each task gets its own clone:

```carrot
fn sum_range(start: i32, end: i32): i32 {
    let mut total = 0
    for n in start..end {
        total = total + n
    }
    total
}

fn main() {
    let results = Channel<i32>.unbounded()

    let mut handles = List<JoinHandle<()>>.new()
    for part in 0..4 {
        let out = results.clone()
        handles.push(task.spawn(|| {
            let partial = sum_range(part * 250, (part + 1) * 250)
            let _queued = out.send(partial)
        }))
    }

    let mut total = 0
    for _ in 0..4 {
        total = total + results.recv().unwrap()
    }
    for handle in handles.into_iter() {
        handle.join()
    }
    println("sum of 0..1000 = {total}")
}
```

`Channel<T>.unbounded()` never blocks a sender. `Channel<T>.bounded(n)` holds at most `n` values, and `try_send` reports when it
is full, so the sender can decide what to do. A channel that is closed returns `Option.None` from `recv` once it is empty.

`send` returns a `Result<(), T>`. `Result.Ok(())` means the value is queued. On a closed channel `send` returns `Result.Err(value)` and
gives the value back, so nothing is lost. The example above ignores the result with `let _queued`; check it when a value
must not be dropped:

```carrot
fn main() {
    let ch = Channel<i32>.unbounded()
    let tx = ch.clone()
    ch.close()
    match tx.send(7) {
        Result.Ok(()) => println("queued"),
        Result.Err(v) => println("closed, got back {v}"),
    }
}
```

### Broadcast and watch channels

Use `concurrency.Broadcast<T>` when each subscriber should receive every new message. It holds a bounded
history. If a reader falls behind, its next event reports the number of overwritten messages, and the
following call resumes from the oldest retained message.

Use `concurrency.Watch<T>` for current state such as a configuration or status. A subscriber's
`current()` reads the latest value and `changed()` waits for an update. Multiple publishes may coalesce
into one update. Closing either publisher wakes its receivers.

```carrot
use std.concurrency.Watch

fn main() {
    let status = Watch.new(0)
    let mut reader = status.subscribe()
    status.send(1).unwrap()
    status.send(2).unwrap()
    status.close()
    assert_eq(reader.changed(), Option.Some(2))
    assert_eq(reader.changed(), Option.None)
}
```

## Shared state with Mutex

When several tasks must change one value, put it in a `Mutex<T>`. `lock` takes a closure that receives the value by
mutable reference. The lock is held only while the closure runs, and it cannot be forgotten, because there is no guard to
keep. To share the mutex between tasks, wrap it in a `Shared`:

```carrot
fn main() {
    let counter = Shared.new(Mutex.new(0))
    let mut handles = List<JoinHandle<()>>.new()
    for i in 0..3 {
        let shared = counter.clone()
        handles.push(task.spawn(|| {
            shared.get().lock(|v: &mut i32|: () { *v = *v + i + 1 })
        }))
    }
    for h in handles.into_iter() {
        h.join()
    }
    let total = counter.get().lock(|v: &mut i32|: i32 { *v })
    println("total {total}")
}
```

Each task adds its own amount under the lock, so the final total is the same on every run.

### Bounded work and coordination

`concurrency.WorkerPool.new(workers, capacity)` runs jobs on persistent scheduler tasks. Submitting to
a full queue waits for room. Each job has a join handle. Close the pool to stop accepting work. The
workers finish accepted jobs and dropping the pool joins them.

```carrot
fn main() {
    let pool = concurrency.WorkerPool.new(2, 4)
    let first = pool.submit(|| 6 * 7).unwrap()
    let second = pool.submit(|| String.from("ready")).unwrap()
    assert_eq(first.join(), 42)
    assert_eq(second.join(), String.from("ready"))
}
```

Use a `Semaphore` to bound concurrent access. A permit goes back to the semaphore when it is dropped.
Use a reusable `Barrier` to wait for a fixed number of participants, and `OnceCell<T>` to initialize
an immutable shared value once.

A `TokenBucket` bounds request bursts and refills at a configured rate. `try_acquire()` checks for
a token immediately and `acquire()` waits for one. `RetryPolicy` repeats a fallible operation up to
a configured attempt count, with capped exponential backoff and jitter drawn from a supplied random generator.

## Threads for blocking work

A task must not block its worker thread for long, because the other tasks on that worker wait. For work that blocks,
such as heavy file I/O or a long system call, use `std.thread`:

- `thread.spawn` starts one operating-system thread and returns a `Thread<T>` handle.
- `thread.scope` runs scoped operating-system threads that may borrow locals from the surrounding function, joining all
  of them before returning.
- `thread.pool(workers)` creates a persistent `ThreadPool` of OS worker threads that can be reused across phases with
  `submit`, `scope`, `map`, and `for_each`. `map` and `for_each` dynamically claim contiguous batches of items across
  workers via an atomic ticket (amortizing contention on cheap items while still load-balancing skewed workloads), and
  `map` returns results in input order.
- `thread.ThreadLocal<T>` provides per-OS-thread storage (`get_or_init`, `with`, `with_or_init`, `try_with`, `take`) for
  reusable buffers and caches without locks. Values drop when their thread exits (or when the `ThreadLocal` itself is
  dropped) and persist across jobs on `ThreadPool` workers and tasks on `task` scheduler workers.
- `thread.available_parallelism()` returns the number of logical processors available to the process, and
  `task.workers()` returns the task scheduler's effective worker count.

```carrot
fn main() {
    let pool = thread.pool(thread.available_parallelism())
    let mut nums = List<i32>.new()
    for i in 1..5 {
        nums.push(i)
    }
    let squares = pool.map(&nums, |n| *n * *n)
    println("squares: {squares[0]}, {squares[3]}")

    let mut left = 0
    let mut right = 0
    thread.scope(|s| {
        s.spawn(|| { left = 10 })
        s.spawn(|| { right = 32 })
    })
    println("scoped thread sum: {left + right}")
}
```

Both `JoinHandle<T>` and `Thread<T>` also support non-blocking and timed joins: `try_join()` returns `Option.Some(v)`
if the task or thread has already finished or `Option.None` while leaving the handle usable, and
`join_timeout(duration)` waits up to a monotonic deadline before returning `Option.None`. Inside a task,
`JoinHandle.join_timeout` parks the task on the reactor's timer; `Thread.join_timeout` blocks the calling OS thread
until completion or timeout.

```carrot
fn main() {
    let mut handle = task.spawn(|| 6 * 7)
    match handle.join_timeout(time.Duration.from_secs(1)) {
        Option.Some(v) => println("answer {v}"),
        Option.None => println("still running"),
    }
}
```

## Parallel iteration

A list can be summed, filtered, or counted on several workers with `par_iter()`. It starts a pipeline on the task pool,
and the pipeline ends in a consumer. The results are the same as the sequential ones, and `collect` and `find` follow the
source order:

```carrot
fn main() {
    let mut xs = List<i64>.new()
    for i in 0..1000 {
        xs.push(i as i64)
    }
    let evens = xs.par_iter().filter(|x| **x % 2 == 0).count()
    let total = xs.par_iter().fold(0 as i64, |sum, x| sum + *x, |a, b| a + b)
    println("evens {evens}, total {total}")
}
```

`fold` takes the starting value, the step for one item, and the way to combine two partial results. The closures in a
pipeline must be `Fn + Send + Sync`, so captures must be safe to share. The task backend splits ranges recursively and
lets idle workers steal waiting halves. A pipeline over shared references can use `map` to produce owned items for
`collect`, `find`, `reduce`, and the minimum and maximum consumers.

### Blocking and fallible work

Use `on_threads(workers)` for blocking work such as reading files. It runs the whole pipeline on up to that many scoped
OS threads, with blocking calls running inline on those threads. The caller waits for the workers to finish.
Use `try_map(f).try_collect()` to collect successes or return the first error in source order. `try_for_each(f)` has
the same error rule for a closure returning `Result<(), E>`. Later items may already have run by the time an error is
returned. Use `parallel.try_collect(&pipeline)` when the results come from another adapter or directly from a source.
A panic aborts the process.

```carrot
fn checked_double(x: i64): Result<i64, i64> {
    if x < 0 {
        return Result.Err(x)
    }
    Result.Ok(x * 2)
}

fn main() {
    let values = par_range(0, 100).on_threads(4).try_map(checked_double).try_collect().unwrap()
    println("{values[99]}")
}
```

### Expanding, collecting, and sorting

`flat_map(f)` expands an item to a `List`. Ordered consumers preserve both the source order and the order inside each
list. Use a typed binding with `collect_into()` to collect pairs into a `Map` or values into a `Set`. A map retains the
last value for each equal key. A set retains the first equal item.

```carrot
fn main() {
    let by_remainder: Map<i64, i64> = par_range(0, 100).map(|x| (x % 10, x)).collect_into()
    let mut values = par_range(0, 100).map(|x| -x).collect()
    values.par_sort()
    let zero = 0 as i64
    println("{by_remainder.get(&zero).unwrap()}, {values[0]}")
}
```

`par_sort_by(compare)` and `par_sort_by_key(key)` also sort lists in place. All parallel sorts preserve the input order
of equal elements. `collect_sorted_by(compare)` collects owned pipeline items and then sorts them on the task scheduler.

### Streaming sources

Implement `Producer<T>` and pass the producer to `par_producer<T, P>(producer)` to start a pipeline without building an
input list. Implement `next_batch(&mut self, max: usize): List<T>` to return up to `max` items in production order.
Return an empty list at the end. Workers take turns pulling batches, then process them in parallel outside the lock.
Ordered consumers merge in production order. A streaming pipeline gets one pass through its source and supports
adapters such as `map`, `filter`, and `flat_map`. Indexed adapters such as `enumerate` require an indexed source.

## What the compiler checks

A value can cross from one task to another only when its type is safe to send. A reference to a local variable, for
example, cannot be moved into a task, and the compiler reports that before the program runs. `Shared<T>` and `Mutex<T>` are
the safe ways to share a value between tasks, and a `Channel<T>` carries any value that can be sent.
