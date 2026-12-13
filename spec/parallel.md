# Parallel iteration

Issue #971 adds `std.parallel` (`std/src/parallel.ct`), a library for processing collections, ranges, and streams
on the task scheduler or on scoped OS threads. Shared closures follow `spec/shared.md` SH4. The tests are `tests/s3_parallel/` and
`tests/s2_shared/closure_*`. Rule IDs are PR1-PR17.

```
let xs: List<i64> = ...
let total = xs.par_iter().fold(0, |sum, x| sum + *x, |a, b| a + b)
let evens = xs.par_iter().filter(|x| **x % 2 == 0).map(|x| *x).collect()
let longest = words.par_iter().map(|w| (*w).clone()).max_by_key(|w| w.len())
let any_bad = checks.par_iter().any(|c| c.is_bad())
xs.par_iter_mut().for_each(|x| { *x = *x * 2 })
let squares = par_range(0, 1000).map(|i| i * i).collect()
```

## PR1. The surface (decision)

A pipeline is a source, then adapters, then one consumer. No new syntax, nothing implicit: a pipeline is parallel only
because the program wrote `par_iter()` (or another source) and never because a `for` or an `Iterator` chain was
rewritten.

| Part | Names |
| --- | --- |
| Sources | `[T].par_iter()` and `List<T>.par_iter()` (items `&T`), `par_iter_mut()` (items `&mut T`, PR6), `List<T>.par_into_iter()` (items `T`, moved out), `par_range(start, end)` (items `i64`), `par_producer(producer)` (PR16) |
| Adapters | `map`, `try_map`, `filter`, `filter_map`, `flat_map`, `enumerate`, `take`, `skip`, `on_threads` |
| Consumers | `for_each`, `try_for_each`, `count`, `fold`, `any`, `all` on every shared or owned pipeline. Owned items (PR3) also support `reduce`, `find`, `min_by`, `max_by`, `min_by_key`, `max_by_key`, `collect`, `collect_sorted_by`, and `collect_into`. Pipelines of owned results support `try_collect` (PR8). |

Differences from the first cut in the issue, each forced by the language as it is:

* **`any` is spelled `any`.** As on `Iterator` (`spec/iterators.md`, IT9), the method is called `any`. It was
  `any_item` until issue #933 let a keyword name a declared method.
* **`fold` takes three arguments**: `fold(init, op, combine)`. A chunk starts from a clone of `init` (`A: Clone`) and
  folds its items with `op(acc, item)`; the chunks' results are then combined in source order with `combine(a, b)`.
  `fold(|| 0, |sum, x| sum + x)` with two closures cannot combine two chunks when the accumulator and the item differ,
  and the checker cannot infer `A` from an unannotated identity closure, so the initial value is an argument.
* **`reduce(identity, op)`** takes an identity closure (`|| 0`) because there the closure's type is known (`T`). It is
  `fold` with `A = T` and `combine = op`.
* **Ranges.** A `Range` value does not expose its endpoints to library code (`spec/stdlib.md`, Slices), so the range
  source is a function, `par_range(start, end)`, over `i64`; `end <= start` is empty. Other integer types `map` it.
* **Arrays.** `[T; N]` is not a receiver of its own; write `xs[..].par_iter()` or keep the data in a `List<T>`.

The interfaces are `ParallelIterator<T>` (every pipeline), `ParallelValues<T>` (PR3), and `IndexedParallelIterator<T>`
(PR5). Their `__`-prefixed methods pass items to a consumer's accumulator, returning accumulators in source order. The
indexed protocol also takes a window and passes each item's position relative to that window. Both are internal.
User sources implement `Producer<T>` (PR16). Names do
not collide with the sequential `Iterable` adapters (`iterators.md`, IT10): `map` and `filter` here are methods of the
pipeline interfaces, which only a pipeline value has.

Tests: `std/src/parallel.ct`.

## PR2. Order (decision)

* `collect` preserves source order, and so does `enumerate`'s numbering.
* `find` returns the lowest-index match, `min_by`/`min_by_key` the first of equal items, `max_by`/`max_by_key` the last,
  as `Iterator` does (`spec/iterators.md`).
* `for_each` promises no order, and `any`/`all` may stop early without visiting every item.
* `fold` and `reduce` promise only that an associative operation gives the sequential answer: the grouping is not
  promised. Chunks are combined left to right, so a merely associative (not commutative) operation is also right.

Tests: `std/src/parallel.ct`, `stress`.

## PR3. Owned items and views (decision)

`par_iter()` yields `&T`, a view. A view cannot be a list element (E0120) or outlive the call, so a consumer that keeps
items (`collect`, `find`, `reduce`, `min_*`, `max_*`) exists only on pipelines whose items are owned values:
`par_into_iter`, `par_range`, `par_producer`, and adapters such as `map` that make owned items. `par_iter().collect()` is
E0002 ("no method"); write `par_iter().map(|x| (*x).clone()).collect()` (so `T: Clone` is explicit) or `par_into_iter()`.
`count`, `for_each`, `fold`, `any`, and `all` never keep an item, so they work on views.

A `par_iter` or `par_iter_mut` pipeline views its list: it is second-class like a slice (`spec/memory-rules.md`, SC2), so
the list cannot change while the pipeline is alive (E0111) and the pipeline cannot be stored in a field or collection.

Tests: `s3_parallel/shared_pipeline_borrow` (E0111, E0002).

## PR4. Splitting (decision)

The task backend recursively bisects `0..len`. At each split a scope spawns the right half and runs the left half on
the current task. An idle worker can steal the spawned half before it runs, and that worker can split it again. The
grain is `max(32, ceil(len / min(4 * workers, 128)))`. A range at or below the grain, or shorter than 64 positions, is
executed directly. With one worker the entire range executes directly. This keeps at least 32 positions in each leaf
of a split and bounds one pipeline to 128 leaves and 127 spawned tasks. Tasks each reserve a 256 KiB stack (TK3), so
grain does not shrink without bound as the input grows. Only the current split waits for its children, and its scope
parks the caller when it is already a task (PR7).

The OS-thread backend (PR14) uses the same grain calculation but hands out consecutive chunks by atomic ticket. It
creates at most one thread per requested worker and per chunk. Both backends merge by the start of each chunk.
`task.set_workers` still takes effect before the first task starts.

Tests: `std/src/parallel.ct`, `s3_parallel/extended`, `s3_parallel/stress`.

## PR5. Indexed adapters (decision)

`enumerate`, `take`, and `skip` number or cut by source position, so they are only on `IndexedParallelIterator<T>`:
indexed sources and their `map`, `try_map`, and `on_threads` adapters. `filter`, `filter_map`, and `flat_map` change
the number of items per source position, so after one the three are
E0002. `enumerate` ends the indexed part (a numbered pipeline is not numbered again). `take` and `skip` both return
`ParWindow`, which has `take` and `skip` of its own that return it again, so `skip(a).take(b)` and `take(b).skip(a)` chain
as written.

Tests: `std/src/parallel.ct`, `s3_parallel/indexed_after_filter` (E0002).

## PR6. `par_iter_mut` (decision)

`par_iter_mut()` borrows its slice or list exclusively until the pipeline is consumed (E0111 if the list is used in
between), and hands each position to exactly one worker, so the `&mut T` items are disjoint. It has two consumers of its
own, `for_each(|x| ..)` and `for_each_indexed(|i, x| ..)`, and is not a `ParallelIterator`: a reference made from the
slice's address cannot be returned from a method (E0122), only passed to the caller's closure. `T` must be `Send`.

The mutable source rejects overlapping calls to its consumers, so two consumers cannot mutate the same positions
concurrently. They accept `on_threads(workers)` (PR14).

The disjoint-halves route of the issue (`split_at_mut`) is not used: the chunks are index ranges of one slice, and the
single `unsafe` is the pointer arithmetic that turns an index into the one item the closure may write.

Tests: `std/src/parallel.ct`, `s3_parallel/iter_mut_overlap`.

## PR7. The pool and nesting (decision)

The task backend uses the scheduler. A pipeline started inside a task, inside another pipeline's closure, or from
several tasks at once parks its caller on its scopes. `task.set_workers` sets the task backend's worker count.
The OS-thread backend uses scoped threads for the duration of the consumer. When called from a scheduler task, the
caller parks until those threads signal completion, so the task workers can keep running.

Tests: `std/src/parallel.ct`, `s3_parallel/stress`, `s3_parallel/thread_backend`.

## PR8. Panics (decision)

A panic in an adapter or consumer aborts the process like any task panic (`spec/tasks.md` TK8). Explicit
`Result<T, E>` values propagate through fallible consumers (#1434). `try_map(f)` is lazy and keeps each `Result` in
the pipeline. `try_collect()` on a result-valued map, or `parallel.try_collect(&pipeline)` on any owned-result
pipeline, returns the successes in source order or the first error. `try_for_each(f)` runs a closure returning
`Result<(), E>` and likewise returns the first error in source order. Results and errors sent back to the caller
must be `Send`.

An indexed worker stops its chunk on error and publishes a cutoff. Tasks whose entire range follows that cutoff
can return before splitting, and threads stop taking chunks that start at or beyond it. Earlier positions still run
so an earlier error can win. For a streaming source, an error stops new batch claims and already claimed earlier
batches can finish. Other workers may already have evaluated later items. The same cutoff mechanics apply to
`find`, `any`, and `all`. A fallible fold or reduction requires separate rules for failures when combining partial
accumulators.

Tests: `std/src/parallel.ct`, `s3_parallel/extended`.

## PR9. Bounds (decision, SH4)

Every adapter and consumer closure is `Fn + Send + Sync`: all workers call one closure at once, so the closure is shared.
The sharing rule is `spec/shared.md` SH4: an `Fn` closure is `Sync` when every value it captures is `Sync`, and `FnMut`
and `FnOnce` closures never are. A closure that writes a capture is therefore E0141 (not an `Fn` closure), and one that
captures a value that is not `Sync` is E0280 at the call. Items of `par_into_iter` must be `Send`; the items of
`par_iter` need `T: Sync`; a result that crosses back to the caller must be `Send`.

Tests: `s3_parallel/not_send` (E0280, E0141); `s2_shared/unit/src/closure_fn_is_sync`, `closure_fnmut_not_sync`,
`closure_capture_not_sync`.

## PR10. Compile-time evaluation (decision)

A pipeline is neither pure nor deterministic, so evaluating one at compile time is E0224 whatever its size; the standard
library touches a raw pointer at the top of every pipeline, which compile-time evaluation reports. `spec/const-eval.md` CE6 lists it.

Test: `s3_parallel/in_const`.

## PR11. Tests and benchmarks (decision)

Under `carrot test` the checking allocator (`spec/tasks.md` TK12) tracks the workers' allocations like any task's, and a
pipeline frees what it allocates, so a test that uses one reports no leak. `par_into_iter` moves the list's items into
a single `List<Option<T>>` buffer (wrapped in one `Mutex` so `ParList<T>` is `Sync` for any `T: Send`) and takes each
disjoint position out directly by address without per-item locking. A single atomic guard rejects overlapping
consumers of the same owned source. Unvisited slots survive a window or early exit and are dropped with the source
unless a subsequent consumer takes them.

`tests/s3_parallel/bench.ct` measures a `map`/`filter`/`reduce` pipeline against its sequential twin. Scaling is advisory:
change `task.set_workers(1|2|4|8)` in the bench's source to see it. The conformance run only checks that the benches
measure.

Tests: `s3_parallel/bench`, `stress`, `leak_free` (`carrot test`).

## PR12. Not in the first cut (decision)

`rev` and other double-ended adapters, a split protocol for user producers, fallible folds and reductions, and
dedicated array and `Range` sources remain deferred. Implicit parallelization of `for` and sequential adapters,
`async`, SIMD, and GPU execution are outside this facility.

## PR13. The defaults are instantiated on demand (decision)

The default methods of `ParallelIterator<T>`, `ParallelValues<T>`, and `IndexedParallelIterator<T>` are instantiated
on demand at each call, as the `Iterator<T>` defaults are (`spec/iterators.md`, IT9), and an impl block does not
register them. A source whose impl is written in `std` (`ParRange`) would otherwise instantiate every consumer's body,
with its `chunks` helper and its `Mutex` per output type, in every program that names `std`, and that count counts
against the instance limit (`spec/inspect.md`, INS12). The behavior is the same: a call finds the default by name on
the receiver's interface, and the arguments are checked the same way.

Tests: `std/src/parallel.ct` (the calls), and `tests/inspect/golden/print_instances.golden`
(the program that uses none of them lists no parallel instance).

## PR14. Scoped OS threads (#1427)

Add `on_threads(workers)` to a pipeline to run the consumer's chunks on scoped OS threads. The worker count must be
positive. Even a one-item pipeline runs its item on an OS thread, so file and other blocking operations run inline
on that thread. The adapter can follow a shared slice, owned list or range, mutable slice, producer, or any of their
adapters. Ordered consumers keep PR2 behavior under either backend. A call to `on_threads` chooses the backend for
the whole pipeline at the next consumer.

Tests: `s3_parallel/thread_backend`, `s3_parallel/extended`.

## PR15. Expansion and collection targets (#1435)

`flat_map(f)` takes an `Fn(T): List<U> + Send + Sync` and visits each returned list in order on the worker that
handled the corresponding input. Empty lists yield no items. The worker's chunk is sized by incoming positions or
producer batches, independent of how many items the closure produces. A large expansion remains with its worker.
Owned sources still move each visited slot out once (PR11).

`collect_into()` infers the target type from the expected result type. `Map<K, V>` consumes pairs and
`Set<T>` consumes values. Each worker builds a table per chunk, and partial tables are merged in chunk order.
For equal map keys the first key and last value in source order are retained, just as with `Map.insert`. For sets
the first equal element is retained. The final table's iteration order is unspecified. The target implements
`ParallelCollection<T>` with an empty constructor, insertion, and a merge that treats its argument as later input.

Test: `s3_parallel/extended`.

## PR16. Streaming producers (#1436)

`Producer<T>.next_batch(&mut self, max: usize): List<T>` yields up to `max` owned items in production order.
A nonempty batch may be shorter than requested. An empty batch ends the stream. `par_producer<T, P>(producer)`
owns a `P: Producer<T> + Send`. A mutex serializes pulls, with a sequence number assigned in the same critical
section as the pull. The producer itself need not be `Sync`. Workers run adapters and consumers outside the lock,
then merge partial results by batch sequence number. The current batch request size is 32. Each worker holds at most
one input batch at a time. Ordered consumers may retain partial results until the merge.

The stream is single-use and has no indexed adapters. An early exit stops pulling new batches and drops unused items
in batches already pulled. Use `on_threads` if producing or processing the batches blocks.

Test: `s3_parallel/extended`.

## PR17. Stable parallel sorting (#1433)

`List<T>.par_sort()`, `par_sort_by(compare)`, and `par_sort_by_key(key)` sort in place with `T: Send`.
Natural ordering and keys require `Ord`. The comparator and key closures are `Fn + Send + Sync`. Sorting follows
PR4's task split and uses the sequential stable sort on the leaves. Disjoint halves use disjoint scratch regions.
Their parent merges after both halves finish, skipping the merge if the runs are already in order. The merge takes
equal items from the left run first, so a total comparator produces the same stable order as `sort_by` at every
worker count. `collect_sorted_by(compare)` collects owned items in source order using the selected backend,
then sorts the resulting list on the task scheduler.

Tests: `std/src/sort.ct`, `s3_parallel/extended`.

## Tests

| Rule | Tests |
| --- | --- |
| PR1 | `std/src/parallel.ct` |
| PR2 | `std/src/parallel.ct`, `stress` |
| PR3 | `s3_parallel/shared_pipeline_borrow` (E0111, E0002), `std/src/parallel.ct` |
| PR4 | `std/src/parallel.ct` |
| PR5 | `std/src/parallel.ct`, `s3_parallel/indexed_after_filter` (E0002) |
| PR6 | `std/src/parallel.ct`, `s3_parallel/iter_mut_overlap` (E0111) |
| PR7 | `std/src/parallel.ct`, `stress` |
| PR8 | `std/src/parallel.ct` |
| PR9 | `s3_parallel/not_send` (E0280, E0141), `s2_shared/unit/src/closure_fn_is_sync`, `closure_fnmut_not_sync`, `closure_capture_not_sync` |
| PR10 | `s3_parallel/in_const` (E0224) |
| PR11 | `s3_parallel/bench`, `stress`, `leak_free` |
| PR12 | none (deferred) |
| PR13 | `std/src/parallel.ct`, `tests/inspect/golden/print_instances.golden` |
| PR14 | `s3_parallel/thread_backend`, `s3_parallel/extended` |
| PR15, PR16 | `s3_parallel/extended` |
| PR17 | `std/src/sort.ct`, `s3_parallel/extended` |

## Known limits

* Chunks run as scoped tasks that borrow the pipeline, so a consumer's closure cannot capture a value that is not `Sync`
  even when only one chunk would run. The error is at the adapter, not at the consumer.
* An instance-naming bug that made two same-spelled closure instances share one function was found by this feature and
  fixed with it (`m12_closures/unit/src/closure_same_spelling_instances`).
* Like the rest of stage 2, the scheduler is exercised mostly on Linux x86-64 (`tasks.md`, Known limits).
