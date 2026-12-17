# Market search

This Radish desktop example searches a small in-memory list. It uses no files,
services, or network connections. Run it from the Carrot checkout:

```sh
carrot run packages/radish/examples/search-effects
carrot test packages/radish/examples/search-effects
```

The test drives the same text field and real worker without opening a window.
It advances the UI clock to just before the 180 ms deadline, then fires the
timer, checks the result, and clears another edit before it can launch.

## Why cancel before debouncing?

When the user types, the preceding task might already be running. Replacing
just the timer would leave a window for the old reply to overwrite the new
query. `Catalog.edit` returns a batch that cancels delivery immediately and
replaces the timer. A timer and a task can share the name `"search"`: their
keys belong to independent sets. Cancelling a task discards its reply; it does
not stop code already running or roll back its side effects.

`init_effect` runs once before the first view. `update_effect` replaces
`update` for models that return work. Synchronous models can keep their
existing `update` method. The ordinary `radish.run` function drives both.
