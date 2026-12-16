# Concurrency utilities (#605)

The utilities build on the [task scheduler](tasks.md), [channels](channels.md), and the [monotonic clock](stdlib.md#time-issue-195). Values crossing tasks or threads follow the existing `Send` and `Sync` rules.

## CU1. Deadlines and timers

`task.with_timeout(duration, operation)` and `task.with_deadline(instant, operation)` take an owned
`FnOnce(): T + Send` and return `Option<T>`, with `T: Send`. A deadline already passed skips the operation.
The operation runs on an OS thread, so it may make calls that block the thread. A caller in a task parks while
waiting for its result. On expiry the thread is detached, and the operation may still finish and perform side effects.
To stop a timed-out operation early, let it cooperate through a cancellation token.

`Channel.recv_timeout(duration)` and `Channel.recv_until(instant)` return `TryRecv.Value(value)`, `Closed` when
the channel is closed and drained, or `Empty` on expiry. An available value or a closed channel takes precedence
when checked. A wait releases its timer and channel registration on exit. These waits, and the operation wrappers,
use system monotonic time.

`time.sleep_until(instant)` waits until a monotonic instant. `time.Delay.new(duration)` stores a one-shot deadline
at construction and `wait()` waits for it. `time.Interval.new(period)` sets the first tick one positive period
from construction. `tick()` waits and returns the most recent scheduled tick at or before the wake-up, skipping
missed ticks. Future ticks remain aligned to the original schedule. These clocks follow virtual time in tests.
An unrepresentable timer deadline panics.

## CU2. Scoped cancellation and task groups

`task.CancellationToken.new()` creates a signal. All clones observe `cancel()`, which is idempotent and wakes
every waiter. `is_cancelled()`, `wait()`, and `wait_timeout(duration)` allow polling, waiting, and a timed wait.

`task.scope_with_token(&token, body)` has the same borrow rules and join guarantee as `task.scope` (TK7).
`Scope.cancellation_token()` clones its token, if present. `task.current_cancellation_token()` clones the
active token of a scheduler task. Scoped tasks and ordinary scopes they start inherit the token. On an OS
thread, the scope body uses its `Scope` handle for the token and can pass that token explicitly to another
`scope_with_token`. Detached tasks receive a token by explicit capture. Cancellation does not unwind tasks or
invalidate their borrows. Tasks exit cooperatively and the scope waits for all of them.

`concurrency.TaskGroup<T>` starts owned tasks with `spawn(|token| ...)`. The closures and results must be `Send`.
`join()` waits and returns results in submission order. `cancel()` signals the group. Dropping an unjoined
group signals cancellation and joins its tasks.

## CU3. Bounded worker pools and synchronization

`concurrency.WorkerPool.new(workers, capacity)` starts a positive number of persistent scheduler tasks and has
a positive bound on pending jobs. `submit(operation)` parks a submitting task while the queue is full and
returns an independent `Job<T>` for each accepted operation. An owned `Send` job returns a `Send` result
through `Job.join()`. `close()` wakes submitters and refuses new jobs. Workers drain accepted jobs before exiting
and dropping the pool joins its workers. Use task-friendly waits in jobs. A job that recursively submits to and
waits on the same bounded pool can prevent workers from draining the queue.

`concurrency.Semaphore.new(permits)` creates a positive fixed count. `acquire()` waits for a permit and
`try_acquire()` checks availability. A permit returns to its semaphore on drop. Wake-up order is unspecified.

`concurrency.Barrier.new(parties)` opens each round when the positive number of participants has arrived.
`wait()` returns `true` for exactly the last arrival. Each new round has an independent release signal.

`concurrency.OnceCell<T>` stores one immutable `T: Send + Sync`. `get()` returns an optional `Shared<T>`.
`set(value)` returns the supplied value on a conflict. `get_or_init(f)` calls at most one initializer
under the cell lock and returns the shared value. Initializers must avoid re-entering the same cell.

## CU4. Broadcast and watch channels

`concurrency.Broadcast<T>` keeps a bounded history for `T: Send + Clone`. Each `subscribe()` starts at the
next publication. A receiver reports `BroadcastEvent.Value(value)`, `Lagged(count)` for overwritten values
since its last position, or `Closed` after draining. After lag it resumes at the oldest retained message.

`concurrency.Watch<T>` keeps the latest value for `T: Send + Clone`. `subscribe()` marks the current version
seen for that receiver. Its `current()` clones the latest value without marking it as seen and `changed()` waits for
and marks a newer version. Intermediate versions may coalesce. Every publication is a new version, including an
equal value. After closure and acknowledgement of the final version, `changed()` returns `None`.

Both publishers' `send(value)` returns the value if closed, and neither waits for a receiver to consume it.
Closing explicitly or dropping the publisher wakes receivers. Values retained at closure are still readable.

## CU5. Rate limiting and retry

`concurrency.TokenBucket.new(capacity, tokens_per_second)` starts full. Capacity and rate must be positive.
Refill uses elapsed monotonic time and retains fractional credit up to capacity. `try_acquire()` consumes a
token when one is available. `acquire()` waits until it obtains one, rechecking after each wait.

`concurrency.RetryPolicy.new(attempts, initial, maximum)` takes a positive number of attempts including the
first, and ordered delay ceilings. `run(&mut random, operation)` invokes an `FnMut(): Result<T, E>`
until it succeeds or returns the final error. Before another attempt it draws a delay uniformly from zero
through the current ceiling, in nanoseconds. The ceiling doubles up to the maximum. A seeded generator
and virtual time make the delays reproducible.

## CU6. Parallel list processing

`List.par_iter()` and `List.par_into_iter()` use the existing work-stealing scheduler for `map`, `filter`,
and `reduce`. Ordering, bounds, and chunking are specified in [parallel iteration](parallel.md).

## Verification

| Rule | Conformance cases in `tests/s3_concurrency/` |
| --- | --- |
| CU1 | `deadlines.ct` gates an OS-thread operation until after expiry, checks closed and drained channel states, and checks an already expired deadline. `utilities.ct` checks timer schedules with virtual time. |
| CU2 | `utilities.ct` runs nested scopes and cancelling task groups on a single scheduler worker. `scope_conflict.ct` checks that cancellable scopes enforce exclusive borrows. |
| CU3 | `utilities.ct` checks a full queue, draining on close, permit return, reusable barrier rounds, and one-time initialization on a single worker. |
| CU4 | `utilities.ct` checks subscriber positions, lag, coalescing, and wake-up on update. |
| CU5 | `utilities.ct` uses a table of refill intervals and seeded retry bounds under virtual time. |
| CU6 | `utilities.ct` reduces a list pipeline spanning multiple scheduler chunks. |

Run `target/carrot_test_driver -v s3_concurrency` and `target/carrot_test_driver -v --release s3_concurrency`.
The conformance jobs run both profiles on Linux, macOS, and Windows.
