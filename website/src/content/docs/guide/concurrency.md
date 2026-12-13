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

## Threads for blocking work

A task must not block its worker thread for long, because the other tasks on that worker wait. For work that blocks,
such as heavy file I/O or a long system call, use `std.thread`:

- `thread.spawn` starts one operating-system thread and returns a `Thread<T>` handle.
- `thread.scope` runs scoped operating-system threads that may borrow locals from the surrounding function, joining all
  of them before returning.
- `thread.pool(workers)` creates a persistent `ThreadPool` of OS worker threads that can be reused across phases with
  `submit`, `scope`, `map`, and `for_each`. `map` and `for_each` dynamically claim items across workers so uneven
  workloads load-balance, and `map` returns results in input order.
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

`fold` takes three arguments: the starting value, the step for one item, and the way to combine two partial results. The
sources are `par_iter()` (items by reference), `par_iter_mut()`, `par_into_iter()` (items by value), and
`par_range(start, end)`. The adapters are `map`, `filter`, `filter_map`, `enumerate`, `take`, and `skip`. The consumers are
`for_each`, `count`, `fold`, `any`, and `all`, and `reduce`, `find`, `min_by`, `max_by`, and `collect` on a pipeline of
owned items.

Only a pipeline you write runs in parallel. A `for` loop and a sequential iterator chain are not changed. The closures of
a pipeline must be `Sync`, so they may capture only values that are safe to share. `flat_map`, `rev`, `par_sort`, and
collecting into a `Set` or `Map` are not part of this first version.

## What the compiler checks

A value can cross from one task to another only when its type is safe to send. A reference to a local variable, for
example, cannot be moved into a task, and the compiler reports that before the program runs. `Shared<T>` and `Mutex<T>` are
the safe ways to share a value between tasks, and a `Channel<T>` carries any value that can be sent.
