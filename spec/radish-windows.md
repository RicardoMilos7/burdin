# One model, multiple Radish windows

Two windows can display the same data without sharing focus, view state,
timers or background replies. Run the [two-window counter](../packages/radish/examples/multiple_windows.ct),
click **Add 1**, then **Add 10**. Both windows show 11. Each confirmation
disappears 1.2 seconds after the last click **in that window**.

```sh
carrot run packages/radish/examples/multiple_windows.ct
carrot test packages/radish/examples/multiple_windows.ct
```

## From one window to two

1. Implement `WindowApp<Msg>`. Use the nonzero `key` in `view(&self, key)`
   to select a document or a different view of the same data. A widget key
   belongs to its own tree. Window keys are application IDs, not native IDs.
2. For synchronous updates implement `update(&mut self, key, message)`.
   To return work, implement `update_effect` **instead**. The default
   `update_effect` calls `update`; overriding it replaces that behavior.
3. Optionally initialize state and return work in `init_effect(&mut self, key)`.
   It runs once before the first view of each successful opening, including
   when reopening a key. A duplicate or rejected mount does not call it.
4. Create one `WindowSet<YourModel, Msg>.new(model)`. Open the windows
   with `open(key, title, width, height)`, then call `run()` once on the
   main thread. A fifth argument to `open` gives a modal's parent key.
   Other windows stay interactive.

A counter's update can return the same timer description in both windows:

```carrot
fn update_effect(&mut self, key: usize, message: Msg): Effect<Msg> {
    match message {
        Msg.Add => {
            self.count += if key == 1 { 1 } else { 10 }
            self.notices[key - 1] = true
            Effect<Msg>.debounce("notice", 1200, Msg.ClearNotice)
        }
        Msg.ClearNotice => {
            self.notices[key - 1] = false
            Effect<Msg>.none()
        }
    }
}
```

## Who receives a reply?

An effect belongs to the live window instance that returned it. Each
`after`, `every`, `debounce`, `perform`, `request` or `latest` reply arrives
in `update_effect` with that window's key. Moving focus does not redirect a
reply. Updating the shared model invalidates all views; a frame rebuilds
each view once, after processing its batch of messages.

- Use `effect.map("search", Msg.Search)` to lift a child effect. The same
  child scope can be reused in other windows. Returning
  `Effect<Msg>.cancel_scope("search")` cancels the nested work for that
  instance only.
- `windows.submit(key, effect)` starts host-initiated work. It returns
  false without starting a worker if the window no longer exists.
- `windows.send(key, message)` delivers a message synchronously to the
  **current** window with that key. For external async replies, include a
  generation or request ticket in the message and validate it in the model.
- Closing, native destruction or removal with a modal parent discards
  pending delivery, even when the window key is reused. This does not
  forcibly stop workers or reverse writes. See [unsaved documents](radish-close.md)
  for guarded close and cleanup notifications.

## Deterministic tests and custom hosts

Use `mount(key, width, height)` instead of `open` for tests. Drive
`advance(milliseconds)` to move the logical clocks and `frame()` to poll
task replies and rebuild. No sleeps or desktop are required for timers.
Zero-delay timers run on a later advance, never recursively. Each advance
processes up to 64 due messages across the group and each frame up to 64
task replies. Saturating a budget gives the next window first turn next time.

For a custom native loop, `step(max_wait_ms)` drives input, elapsed time,
effects and presentation; it returns false once no native windows remain.
Do not also advance the clock manually in that loop. For a host that drives
the clock itself, `next_delay_ms(max_wait_ms)` caps a wait by the earliest
timer, dirty view, tooltip, animation or renderer retry. Pending tasks
limit a wait to 16 ms; an idle set uses the requested limit up to one second.
A tooltip only wakes the hovered window when its deadline arrives. A popover
follows a moving anchor on animation ticks, without rebuilding the model.
