# Radish: choosing the state model

[Decision #667](https://github.com/RicardoMilos7/carrot/issues/667) ·
[Working prototypes](../../tests/s3_radish/architecture/src/prototypes.ct) ·
[Decision tests](../../tests/s3_radish/architecture/src/decisions.ct) ·
[Benchmark traces](../../tests/s3_radish/architecture/src/costs.ct)

## Decision

Use an Elm application value and typed messages, with a retained tree **behind**
the view. The model owns the count, task IDs and completion flags. Focus,
pointer capture, text editing state and cached measurements belong to the
mounted tree. A component can own a nested model and translate a child message,
but a handler does not hold a mutable borrow of the application.

The example's `Model` implements `App<Msg>` with `view(&self): Element<Msg>` and
`update(&mut self, message: Msg)`. The following uses those same types:

```carrot
let mut app = Program<Model, Msg>.new(Model.new(), 192.0, 104.0)
app.send(Msg.Increment)
app.send(Msg.Toggle(8))
assert(app.frame())
assert_eq(app.model.count, 1)
assert(app.model.todos[0].done)
assert(!app.frame())
```

`Program.dispatch` is the alternative to sending a message directly: it routes
a platform-independent input event and delivers any resulting messages to that
same update function. Neither the counter nor the list needs an annotation,
a runtime borrowing scheme, or a new language feature. Owned values, enums,
generics, interfaces and shared/exclusive borrows suffice for the synchronous
loop. Callback adapters can be closures that return a message. The async
bridge uses existing tasks, channels, `Send` and type-erased sources; the model
itself need not cross a thread boundary.

### Why not the other two?

The comparisons change **who owns state and when work happens**, not the font
or rasterizer. All use the same fixed-size controls and real software renderer.
The counter and two-item todo list share a screen so a click in one component
also tests that the other survives.

- **Retained objects** (`Retained`) are inexpensive to edit in place. The
  checkbox object owns its own completion flag and a counter change must also
  edit a live label. The test applies a result to the count alone: the old
  label remains until the setter synchronizes it. This is viable, but makes
  application code responsible for every dependent widget and invalidation.
- **Immediate mode** (`immediate`) tests the current click inline and paints
  from plain values. Radish's tree is just a one-frame layout and drawing
  buffer here. Task completion survives; keyboard focus does not. A fresh
  frame cannot route Space to the previously focused item. An immediate API
  can provide explicit focus storage, but we would then have to design another
  identity and lifetime protocol for every stateful control.
- **Declarative reconciliation** (`Model : App<Msg>`) keeps one authoritative
  value and preserves focus while ordinary code rebuilds a description. This
  costs more than a direct edit in the tiny fixed-layout example. We accept
  that cost for predictable ownership, replayable messages and a single
  place to manage widget state. The choice is not a speed ranking.

## What the tests establish

- A counter click and then a todo click each change the image. After clearing
  transient hover and focus, all three corresponding 192 × 104 RGBA8 frames
  agree byte for byte. This is a headless software check, not a GPU test.
- Unkeyed siblings match by position and kind. Swap two checkboxes and Space
  now operates on the other task. Use a unique sibling key derived from the
  stable task ID when rows can move. In the keyed example the focused node ID
  follows task 8 after the swap and Space still toggles task 8. Duplicate
  sibling keys fail `try_rebuild` without replacing the live tree.
- A worker sends two messages over a dedicated bounded channel. Joining that
  worker in the **test** proves the UI model has not yet changed. One UI frame
  polls the subscription, applies both messages and rebuilds once; the next
  idle frame returns false. Cancellation closes the channel. A real UI does
  not join the worker in its frame loop; use `subscribe` for a stream and
  `perform` for a one-result task.
- The example's first layout measures five nodes. Repeating the same memo
  revision produces one memo hit and zero measurements. Reusing the revision
  after the count changes deliberately leaves the old label visible; advancing
  it repairs the result. A revision must cover every visible or behavioral
  dependency, including captured messages. `Derived<K, V>` can avoid repeating
  expensive computation for equal keys, separately from layout reuse.

Dirty flags skip idle presentation and coalesce messages. They do **not** make
every change constant-time. Constructing a fresh view and checking sibling keys
still take work; even a memoized span may need moving or rebasing. Virtualize
large collections so only a viewport and its overscan become mounted nodes.

## Reproduce

From the repository root with a matching Carrot build and official packages:

```sh
carrot run tests/s3_radish/architecture
carrot test tests/s3_radish/architecture
carrot test --release tests/s3_radish/architecture
carrot bench tests/s3_radish/architecture architecture_ --sample-count 30 --sample-time 75 --warmup 500
```

The run prints `counter=1 completed=1 identical=true`. The eight tests include
one that checks all three benchmark traces finish with a count of 40 and both
tasks unchecked.

### One measured run, not a performance promise

Each sample repeats a trace of 120 activations: increment, toggle the first
task, toggle the second task, forty times. The numbers below are per whole
trace, including setup and the applicable interaction, state and layout work.
No rasterization, GPU submission, native event wait or display refresh is timed.

| Prototype | Median per trace | Median absolute deviation |
| --- | ---: | ---: |
| Retained objects | 18.88 µs | 1.34 µs |
| Immediate | 548.79 µs | 10.34 µs |
| Elm + retained tree | 653.33 µs | 91.70 µs |

Measured on shared x86-64 Linux, AMD EPYC 9V74, Carrot 0.9.0 dev, LLVM 23.1.8,
default optimized bench profile, using the command above. Host contention
affects timings. Direct edits exploit fixed geometry; the immediate case
accepts complete clicks and remounts a tree for drawing; the Elm case routes
down/up pairs and reconciles each time. This does **not** measure other
frameworks, general UI throughput or frames per second.
