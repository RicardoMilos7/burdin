# Tasks, the scheduler, scoped tasks, and threads

Milestone 2.1 (issue #198) adds tasks: closures that run concurrently with the code that started them, on a pool of
worker threads that Carrot schedules itself. This page is the exact behavior and the decisions behind it; the tests
are `tests/s2_tasks/`. Rule IDs are TK1-TK15. The surface is `std.task` (`task.spawn`, `task.spawn_with_stack`,
`task.yield`, `task.yield_if_needed`, `task.scope`, `task.set_workers`, `task.workers`, `task.JoinHandle`,
`task.Scope`) and `std.thread` (`thread.spawn`, `thread.scope`,
`thread.pool`, `thread.available_parallelism`, `thread.yield_now`, `thread.Thread`, `thread.Scope`,
`thread.ThreadPool`, `thread.PoolScope`, `thread.ThreadLocal`).

```
let h = task.spawn(|| compute(data))        // data is moved into the task
let answer = h.join()                       // waits; returns what the closure returned

let mut left = 0
let mut right = 0
task.scope(|s| {                            // the tasks may borrow; scope waits for them all
    s.spawn(|| { left = work(a) })
    s.spawn(|| { right = work(b) })
})

task.yield()                                // let another task run
let t = thread.spawn(|| blocking_call())    // an operating-system thread
```

## TK1. What a task is (decision, issue #199)

A task is a closure that runs on its own stack, a *stackful coroutine*. `spawn<T, F: FnOnce(): T>(own f: F):
JoinHandle<T>` takes the closure by value. Because the bound is `FnOnce`, the closure captures its variables by move
(CL2-CL4), so a task never borrows from the code that started it, and it can run after that code has returned.

Tasks are scheduled *cooperatively*: a task runs on a worker thread until it finishes, waits (`join`, the end of a
`scope`), or yields explicitly or at a loop safepoint (TK6).

Rejected alternatives:

* *Stackless state machines* (the compiler transforms a function into a state machine at each suspension point).
  They need a function coloring or a whole-program transform, and a `yield` inside a nested ordinary call would be
  impossible. Carrot's goal is that a blocking-looking call inside a task just works, so every call may suspend.
* *One OS thread per task.* It is `thread.spawn` (TK9), kept for work that blocks the thread. It does not scale to
  tens of thousands of tasks.

## TK2. The runtime primitives and the scheduler

The scheduler is Carrot code in `std/src/task.ct`. It is built on about two dozen small primitives the compiler
provides, named with the same `__` prefix as `__alloc`: `__thread_start`, `__thread_yield`, `__mutex_*`, `__cond_*`,
`__ctx_main`, `__ctx_new`, `__ctx_switch`, `__ctx_free`, `__tls_get`/`__tls_set` (one thread-local slot),
`__global_get`/`__global_set` (one process-wide slot), `__spin_lock`/`__spin_unlock`, `__config_get`/`__config_set`,
and `__cpu_count`. Each needs `unsafe`. They are LLVM IR text linked into the program only when one is used
(`crates/carrot_codegen/src/taskrt/`), so a program that never starts a task carries none of it.

* On Unix a context switch is a few instructions of assembly (x86-64 and arm64) that save the callee-saved
  registers, swap the stack pointer, and return into the other context. A new context's first frame is built by
  `ctx_new` and enters `ctx_entry`.
* On Windows a context is a fiber (`CreateFiberEx`, `SwitchToFiber`).
* The scheduler's records are `repr(C)` structs of integers and raw pointers behind `CPtr`; they have no destructors.

**Contract between the scheduler and `ctx_entry`.** The first word of the worker record that `__tls_get` returns is
the worker's own context (its `main_ctx`). When a task's body returns, `ctx_entry` switches there and never returns:
the worker then reads the action the task left (`ACTION_DONE`) and finishes the task. A task never "returns" into its
stack, so the stack can be freed from the worker's own stack.

## TK3. Stacks (decision, issues #199, #202, #1438)

The default stack reservation for `task.spawn` and `Scope.spawn` is **256 KiB**. Use
`task.spawn_with_stack(bytes, f)` or `Scope.spawn_with_stack(bytes, f)` to request a different size. Both take
a `usize` byte count, clamp it to at least **64 KiB**, and round up to a multiple of **64 KiB**, a multiple of
the page sizes on the supported targets. An unrepresentable reservation panics with
`task: stack size is too large`. Both variants follow the same capture, result, and borrowing rules as `spawn`.

On Unix the requested usable space sits above a **64 KiB** guard region. The stack is one `mmap` of
address space marked `MAP_NORESERVE`; the system commits pages as the task touches them, so an idle task costs a few
kilobytes of memory. The guard region is `PROT_NONE`. The stack does not grow and is not copied.

Running off the end of a task stack touches the guard region. The signal handler that already turns a main-thread
stack overflow into `panic: stack overflow` also recognizes a fault inside the running task stack's guard (the
thread-local `carrot_rt_cur_lo` is set to the low end of the stack at every context switch), prints the same message,
and aborts. Worker threads install an alternate signal stack so the handler can run. On Windows the fiber's stack is
reserved and committed by the system using its own guard and stack-overflow exception, which the existing filter
reports as `panic: stack overflow`. Fiber bookkeeping and the overflow handler's space use part of the Windows
reservation.

## TK4. Values and ownership

* Captured variables move into the task (TK1). What the closure returns is stored in the task's result slot, in the
  same allocation as the task record, and `join(own self): T` takes it out and frees the record.
* A value that is moved into a task is dropped once, where the task drops it: the closure's captures are dropped when
  the body is done, exactly as for any `FnOnce`.
* `JoinHandle<T>` is a type with a destructor. Dropping a handle that was not joined *detaches* the task: it keeps
  running, and when it finishes its result is dropped (not stored). The record is freed by whichever of the handle and
  the scheduler lets go last, tracked by a count.
* `is_finished(&self): bool` reports whether the task has finished, without waiting.
* `try_join(&mut self): Option<T>` returns `Option.Some(v)` if the task has already finished, or `Option.None` if it is
  still running. When `Option.None` is returned the handle stays usable for subsequent `try_join`, `join_timeout`, or
  `join` calls. Calling `try_join`, `join_timeout`, or `join` on a handle that was already joined panics with
  `task: already joined` (issue #1428).
* `join_timeout(&mut self, timeout: Duration): Option<T>` waits up to `timeout` on the **monotonic clock** (`Instant` /
  `__clock(1)`), returning `Option.Some(v)` if the task finishes in time or `Option.None` on timeout (leaving the handle
  usable). Inside a task it parks the task on the reactor's timer so its worker can run other tasks; on an OS thread it
  blocks the thread on the scheduler's condition variable (issue #1428).
* `join` called from a task parks that task and lets its worker run others; called from any other thread (the main
  thread, a `thread.spawn` thread) it blocks the thread on a condition variable.

## TK5. The scheduler (issues #201, #301-#304)

* **Workers.** The pool starts on the first call of `task.spawn` or `task.scope`: one worker thread per logical
  processor (`__cpu_count()`), clamped to `[2, 64]`. `task.set_workers(n)` sets the number before that; it panics with
  `set_workers: the scheduler is already running` afterward and with `set_workers: at least one worker is needed` for
  zero. `task.workers(): usize` returns the effective worker count (the configured value if `set_workers` was called,
  otherwise the clamped default) without starting the scheduler, so `set_workers` may still be called afterward (issue
  #1424). The workers are never stopped (TK10).
* **Queues.** Each worker has a first-in first-out queue of ready tasks with its own lock, and there is one shared
  queue. A task started by a worker goes to that worker's queue; a task started by any other thread goes to the shared
  queue; a task that yields goes to the shared queue, behind every task already waiting there, so yielding hands the
  worker to somebody else.
* **Picking.** A worker looks at its own queue, then the shared queue, then steals: it visits the other workers in
  order starting after itself and takes **one task from the head** of the first non-empty queue. Every 61st pick starts
  with the shared queue, so tasks started from outside the pool cannot starve behind a worker that always has local
  work.
* **Parking.** A worker with nothing to do registers as a sleeper under the pool's `park_lock` and then looks at every
  queue once more before it waits on the condition variable; every operation that makes a task ready queues it first
  and then signals if a sleeper is registered. A wake-up cannot be lost, and an idle pool uses no processor time.
* **Waiting.** A task that waits (join, the end of a scope) records itself where the waker will find it and parks:
  it switches back to its worker with `ACTION_PARK`, and the *worker* releases the lock the task held after the switch,
  so the waker cannot run the task on another worker while it is still on the first one's stack.
* **Finishing.** When a task ends its worker frees the stack, wakes the task waiting for it and the scope waiting for
  its last task, and drops the scheduler's share of the record.

Fairness depends on reaching a wait or yield point (TK6).

## TK6. `yield`

`task.yield()` puts the calling task at the back of the shared queue and runs another ready task; it returns when the
task is picked again, possibly on another worker. Called outside a task it yields the operating-system thread
(`sched_yield`/`SwitchToThread`). With one worker, tasks that all yield take turns in queue order
(`std/src/task.ct`). The call never returns an error and nothing is promised about when the task
runs again.

`task.yield_if_needed()` checks whether any task is queued and offers the worker to one of them when called from a
running task. When no other task is ready, it returns without switching. Outside a task it returns immediately.
When the scheduler finds another task, the caller goes to the back of the shared queue and the worker runs the
selected task. As with `task.yield()`, the caller may resume on a different worker.

Native code polls on every 4,096th back-edge of each source loop in application and dependency code, including
`continue` and iterator loops. The embedded standard library can use `task.yield_if_needed()` at explicit points.
This polling is enabled for binaries that can start tasks. It gives other tasks a chance to run during long loops,
with no wall-clock bound on a loop body, foreign call, or recursive function. In deterministic mode
(`task.enable_deterministic`), both the compiler-inserted polls and explicit `task.yield_if_needed()` calls
leave the schedule unchanged. Explicit `task.yield()` and existing waits retain their behavior. (Issue #1437)

## TK7. Scoped tasks (issue #204)

```
fn scope<R, F: FnMut(Scope): R>(f: F): R
Scope {
    fn spawn<F: FnMut(): () + Send>(&self, f: F)
    fn spawn_with_stack<F: FnMut(): () + Send>(&self, bytes: usize, f: F)
}
```

`scope` creates a state with a count of unfinished tasks, calls `f` with a `Scope`, then waits until the count is zero
(parking if it is a task, blocking if it is not) and returns what `f` returned. Both scoped spawn methods start a task
that runs `f` and counts it. Because `scope` waits for its tasks to finish, the closure passed to either method may
borrow. The following borrowing rules apply to both methods.

The exclusivity checker learns three rules, all checked on one function body (the scope body is a closure, and the
checker looks at it alone):

1. **The loans last to the end of the body.** What a closure given to `Scope.spawn` borrows stays borrowed until the
   scope body ends, not just until the call returns. Writing a place a task borrows mutably, reading a place a task
   borrows mutably, or borrowing it mutably a second time is E0111, like any two overlapping borrows. Places that are
   only read may be borrowed by any number of tasks.
2. **A task may borrow only what outlives the body.** The places a task borrows must be captures of the scope body
   (variables of the code around the scope), not locals of the body: the body's locals are gone before the scope
   waits. Borrowing a local of the body is E0171.
3. **Loops.** A `Scope.spawn` inside a loop is many tasks. A mutable borrow taken there would be taken once per
   iteration, so it is E0111; reading is fine.

A closure given to `Scope.spawn` must be written at the call when it borrows: a closure kept in a variable and passed
by name, if it borrows, is E0171, because the checker follows what the closure borrows from the place the call is.
(A closure with only move captures may be passed by name.)

Disjointness is by captured variable: a closure captures a whole variable, so two tasks writing `v[0]` and `v[1]` of the
same array conflict; give each task its own variable (or its own slice of the data). Struct fields are separate
captures only when they are separate variables.

`Scope.spawn` is implemented with the unsafe primitive `__closure_own(f)`, which relabels a borrowing closure as an
owned `FnOnce` (the representation is the same). It is not part of the user surface. The checks above, not the type,
are what make it sound.

[`task.scope_with_token`](concurrency.md#cu2-scoped-cancellation-and-task-groups) attaches a cooperative
cancellation signal to a scope and its tasks. The same borrow checking and join guarantee apply.

## TK8. A panic in a task (decision, issue #205)

A panic in a task aborts the process, exactly like a panic on the main thread: the message and backtrace go to standard
error, buffered standard output is flushed first, and the process ends abnormally. It is not caught, not delivered to
whoever joins the task, and there is no unwinding. The same holds for a panic in a thread (TK9).

Reasons. Carrot has no unwinding, so a panic cannot run the destructors of the frames it leaves, and a task that
stopped in the middle would leave its captured values and any state it was changing in an unknown condition. Delivering
the panic to the joiner would make `join` return a `Result` and every caller handle a case that means "the program has a
bug". A single rule (a panic aborts the process) is the rule everywhere else in the language.

## TK9. Threads (issues #405, #1424, #1428)

`thread.spawn<T: Send, F: FnOnce(): T + Send>(own f: F): Thread<T>` runs the closure on a new operating-system thread
with the system's default stack. `Thread<T>` has `join(own self): T` (blocks the calling thread),
`try_join(&mut self): Option<T>`, `join_timeout(&mut self, timeout: Duration): Option<T>` (measured on the monotonic
clock; leaves the handle usable on `Option.None`; panics with `thread: already joined` if already joined),
`is_finished(&self): bool`, and drops like `JoinHandle`: dropping an unjoined handle detaches the thread.
`thread.yield_now()` gives up the time slice.

`thread.available_parallelism(): usize` returns the raw **logical** processor count reported by the OS (`sysconf` on
Unix, `GetActiveProcessorCount` on Windows), at least 1 and uncapped. Use it to size OS thread pools; use
`task.workers()` for the task scheduler's clamped worker count.

A thread is for work that blocks its thread (a long system call); a task is for everything else. A task that calls
`join` or `join_timeout` on a `Thread<T>` blocks its worker thread until the OS thread finishes or the timeout expires
(a timeout bounds how long the worker is pinned).

Thread-local storage is not a language feature in this milestone; the runtime uses one thread-local slot for the
scheduler and none is exposed. A thread that calls `task.spawn` starts the pool like any other caller and its tasks go
to the shared queue. A plain OS thread may also send and receive on a `Channel<T>`: waiting blocks the OS thread on
the scheduler's condition variable (which starts the task scheduler if not already running).

## TK10. Shutdown

The program ends when `main` returns (or `process.exit` runs), whatever the tasks and threads are doing: the pool's
workers are not waited for, and tasks that have not finished are abandoned without running their destructors. Standard
output is flushed at exit as it always is. A program that wants a task's work to finish joins it, or uses a `scope`.

## TK11. `Send` (decision, issue #199)

Milestone 2.1 did not check that a value is safe to move to another thread; the derived `Send` marker came with
milestone 2.3 (sharing), as this rule decided. It is now `spec/shared.md` SH4-SH6: `task.spawn`, `thread.spawn`, and
`Scope.spawn` require the closure to be `Send` (each value it moves is `Send`, each value it borrows is `Sync`), and a
task's result type must be `Send`; anything else is E0280 at the call. `Shared<T>`'s count is atomic (SH1). The tasks'
own data was always safe, because a captured value is moved and a scoped borrow is exclusive or read-only (TK7).

The decision order was deliberate: `Send` is derived from field types, and the types that make it interesting
(`Shared<T>` with an atomic count, `Mutex<T>`, atomics) arrived together in 2.3.

## TK12. Runtime state shared by threads, and the checking allocator

* The output buffer is protected by a spin lock, so lines from different tasks do not interleave inside a line; the
  order of lines from different tasks is whatever the schedule produced. Panic and signal paths do not take the lock,
  because the thread that is aborting may hold it.
* In a `carrot test` build the live-allocation list of the checking allocator is protected by a spin lock. The
  scheduler's own records (the pool, the queues, the worker records) come from the C allocator and the environments of
  the worker threads are taken off the list (`carrot_rt_untrack`), because they live until the process ends and are not
  part of any test. Task records, result slots, task closures, and everything the program allocates are tracked: a test
  that leaves a joined task's data behind fails with a leak report.
* File operations, sockets, name resolution, and `blocking` extern calls park the task and run on the reactor or the
  helper pool (`spec/io.md`, IO1-IO7). Standard-input reads and `thread.spawn` joins still block the worker that made
  them.

## TK13. Scoped OS threads (decision & implementation, issue #1426)

```
fn thread.scope<R, F: FnMut(Scope): R>(own f: F): R
thread.Scope { fn spawn<F: FnMut(): () + Send>(&self, own f: F) }
```

`thread.scope` is the OS-thread counterpart to `task.scope` (TK7). It creates a scope state with a pending-thread
counter, calls `f` with a `thread.Scope`, and blocks until every OS thread started through `s.spawn` has finished
before returning what `f` returned.

The exclusivity checker applies the exact same TK7 rules to `std.thread.Scope.spawn`:

1. Loans taken by `s.spawn` stay live until the end of the scope body (conflicting accesses are E0111).
2. A spawned thread may borrow only places that outlive the scope body; borrowing a local of the body is E0171.
3. Mutably borrowing inside a loop is E0111; shared reads are allowed.
4. A borrowing closure must be written inline at the `s.spawn` call (a named borrowing closure is E0171).

Results and panics follow thread semantics (TK8, TK9): a panic in a scoped thread aborts the process.

## TK14. Persistent OS thread pool (issue #1425)

```
fn thread.pool(workers: usize): ThreadPool
ThreadPool {
    fn new(workers: usize): ThreadPool
    fn workers(&self): usize
    fn submit<T: Send, F: FnOnce(): T + Send>(&self, own f: F): Thread<T>
    fn scope<R, F: FnMut(PoolScope): R>(&self, own f: F): R
    fn map<T: Sync, U: Send, F: Fn(&T): U + Send + Sync>(&self, items: &List<T>, f: F): List<U>
    fn for_each<T: Sync, F: Fn(&T) + Send + Sync>(&self, items: &List<T>, f: F)
    fn shutdown(own self)
}
PoolScope { fn spawn<F: FnMut(): () + Send>(&self, own f: F) }
```

`ThreadPool` spawns `workers` persistent OS threads once (panicking with `ThreadPool: at least one worker is needed`
for zero) and reuses them across phases of blocking or syscall-heavy work without starting the task scheduler. Jobs
are queued behind the pool's own mutex and condition variable (`__cond_signal` wakes one idle worker).

* `submit` enqueues an owned `FnOnce` job and returns a `Thread<T>` handle (`join`, `try_join`, `join_timeout`,
  `is_finished`, detach-on-drop).
* `scope` runs a borrowing phase on the pool's persistent workers; `std.thread.PoolScope.spawn` is checked by the same
  TK7/TK13 borrow rules, and `scope` waits for all submitted jobs before returning.
* `map` and `for_each` dynamically claim contiguous batches of item indices (targeting ~8 chunks per worker, clamped to
  `[1, 64]`) through an `AtomicUsize` ticket across up to `min(workers, len)` worker jobs, amortizing atomic contention
  while load-balancing uneven per-item costs; `map` returns results in input order.
* `shutdown` (and `Drop`) closes the queue, waits for all queued jobs to finish and every worker thread to exit, and
  frees all pool resources.

## TK15. Thread-local storage (issue #1430)

```
ThreadLocal<T> {
    fn new(): ThreadLocal<T>
    fn is_initialized(&self): bool
    fn get_or_init<F: FnOnce(): T>(&self, init: F)
    fn with<R, F: FnOnce(&mut T): R>(&self, f: F): R
    fn with_or_init<I: FnOnce(): T, R, F: FnOnce(&mut T): R>(&self, init: I, f: F): R
    fn try_with<R, F: FnOnce(&mut T): R>(&self, f: F): Option<R>
    fn take(&self): Option<T>
}
```

`ThreadLocal<T>` gives each OS thread its own independent `T` slot, initialized lazily on first use. It is `Send` and
`Sync` whenever `T: Send` (matching `thread.spawn` captures). Values never migrate between threads.

* **Runtime representation:** The task runtime provides a second thread-local slot (`__tls_user_get` / `__tls_user_set`,
  backed by `@carrot_rt_tls_user` in `unix.ll` and `windows.ll`). Each OS thread that uses a `ThreadLocal` allocates a
  per-thread doubly-linked list of entries, cross-linked with each `ThreadLocal<T>` instance's own entry list (keyed by
  the `ThreadLocal`'s heap state address). Lookup, insertion, and unlinking are guarded by `__spin_lock()`, which is
  always released before running `init`, `f`, or `Drop`.
* **Accessors and reentrancy:** `get_or_init` runs `init` at most once per thread (until `take` is called). `with`
  passes an exclusive `&mut T` to `f` and panics if the slot is uninitialized (`ThreadLocal: value is not initialized on
  this thread`) or already borrowed on the calling thread (`ThreadLocal: already borrowed on this thread`).
  `with_or_init` combines both; `try_with` returns `None` when uninitialized; `take` removes and returns the calling
  thread's value.
* **Lifetime and drop:**
  * On `thread.spawn` and `thread.scope` threads, all TLS values created on that thread are dropped on that thread when
    it exits, before `join` or `scope` returns.
  * On `ThreadPool` worker threads, values persist across jobs run on the same worker and are dropped on that worker
    when the pool shuts down.
  * On `task` scheduler worker threads (which are long-lived OS threads), values persist across tasks executed on the
    same worker — enabling lock-free per-worker buffer and cache reuse in task-based parallel pipelines — and are
    dropped when the `ThreadLocal<T>` itself is dropped.
  * On the `main` thread, values are dropped when the `ThreadLocal<T>` is dropped.

## Tests

| Rule | Tests |
| --- | --- |
| TK1, TK4 | `std/src/task.ct`, `s2_tasks/detach_runs`, `s2_tasks/detach_and_drop` |
| TK2, TK3 | `s2_tasks/stack_overflow_aborts`, `s2_tasks/custom_stack_too_large`, `s2_tasks/unit/src/task_options.ct`, `std/src/task.ct` |
| TK5 | `std/src/task.ct`, `s2_tasks/stress_many_tasks`, `s2_tasks/stress_mixed` |
| TK6 | `s2_tasks/unit/src/task_options.ct`, `std/src/task.ct` |
| TK7 | `std/src/task.ct`, `s2_tasks/scope_conflict_write`, `s2_tasks/scope_conflict_body`, `s2_tasks/scope_conflict_loop`, `s2_tasks/scope_borrow_local`, `s2_tasks/scope_named_closure`, `s2_tasks/custom_stack_scope_conflict` |
| TK8 | `std/src/task.ct` |
| TK9 | `s2_tasks/unit/src/thread_spawn`, `std/src/thread.ct`, `s2_tasks/detach_and_drop` |
| TK10 | `s2_tasks/exit_with_running_tasks` |
| TK12 | `s2_tasks/detach_and_drop` (leak check) |
| TK13 | `std/src/thread.ct`, `s2_tasks/thread_scope_borrow_local`, `s2_tasks/thread_scope_conflict_write`, `s2_tasks/thread_scope_conflict_loop` |
| TK14 | `std/src/thread.ct`, `s2_tasks/pool_scope_borrow_local`, `s2_tasks/pool_scope_conflict_write` |
| TK15 | `std/src/thread.ct`, `s2_tasks/thread_local_basic` |

## Known limits

* Written for Linux, macOS, and Windows on x86-64 and arm64, but exercised so far only on Linux x86-64: the macOS,
  arm64, and Windows paths (`taskrt/windows.ll`, the arm64 context-switch assembly, the Darwin constants) have not been
  run, and `tests/s2_tasks` runs on every CI platform to find out.
* Generic inference of `T = !` (a task closure whose final expression never returns) is a pre-existing compiler
  limitation, not specific to tasks; write the closure's last expression as a unit-returning call.
* `Shared<T>` captured directly by two tasks is a data race (TK11).

## FC1–FC6. Callbacks from C (issue #1767)

FC1. An `extern "C" fn` may execute on any OS thread. Allocation, printing,
atomics, mutexes, channels, thread-local storage, and task spawn/join have the
same behavior as on the main thread. A foreign thread has no current Carrot
task; waits block that OS thread. An exported function's panic aborts; no
unwinding crosses C.

FC2. `ThreadLocal<T>` initializes lazily on a foreign thread. Its values persist
across callbacks on that thread and are dropped when the owner is dropped.
Before a foreign OS thread exits, its integration may call
`unsafe thread.foreign_thread_exit()` to drop that thread's slots on that
thread. It must do so after its final callback, with no active TLS borrows.
The runtime cannot intercept arbitrary C thread termination.

FC3. A callback can wake a Carrot task by sending through a channel or changing
state guarded by a mutex and notifying a condition variable. These operations
use the shared scheduler state and are safe from a foreign thread.

FC4. A callback's userdata is raw storage: the caller guarantees its lifetime,
exclusive access for mutation, and `Send` when moving it to another thread or
`Sync` when sharing it. A cast to `CPtr` erases these properties; the checker
cannot verify them. C must stop and join every callback before freeing state.

FC5. Callbacks may reenter before a previous invocation returns. Such calls
must preserve reference exclusivity. Do not retain an exclusive borrow across
a C call that can reenter. A second `ThreadLocal.with` on an already borrowed
slot panics, and that panic aborts at the C boundary. Locks are not recursive.

FC6. Real-time callbacks must avoid allocation, printing, locking, waiting, TLS
initialization, and scheduler operations. Preallocate state and use appropriate
atomics or a preallocated nonblocking queue. This is a timing responsibility,
not a compile-time guarantee.
