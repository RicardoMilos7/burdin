---
title: Get started with Radish
description: Declarative Carrot views, typed messages, retained layout, and headless rendering.
---

Radish, imported as `radish`, builds desktop interfaces from ordinary Carrot values. The
application owns its model, a view describes the model, and a typed message is a
request to update it. Native window handles, render resources, and focus belong
to the runtime, not to the model. The desktop framework is still under
development.

## Start with a view

```carrot
use radish.{Element, Tree, button, column, row, text}

enum Msg : Clone { Decrement, Increment }

fn view(count: i64): Element<Msg> {
    column([
        text<Msg>("Count: {count}").key("count"),
        row([
            button("−").on_press(Msg.Decrement).key("down"),
            button("+").on_press(Msg.Increment).key("up"),
        ]).spacing(8.0),
    ]).padding(16.0)
}

fn main() {
    let mut scene = Tree<Msg>.new(320.0, 180.0)
    scene.rebuild(view(0))
    scene.layout()
    assert(scene.find_key("up").is_some())
}
```

The counter's description owns its strings and messages. Give siblings stable,
unique keys when items can move or disappear. An array index is usually the
wrong key for a reorderable list; use the ID of the model item. Keys preserve
identity and state, but they do not prevent an updated label or geometry from
reaching the screen.

## Open a window

The native counter uses the same view and handles the same messages. Run it
from the repository root with `carrot run website/native-examples/radish-counter.ct`.
It needs SDL3 for desktop windows. Automatic mode tries the GPU provider and
uses software if it cannot initialize; headless tests need neither provider.

## Drawing and testing

Use logical pixels for layout and input; the desktop host reports its scale for
rendering. The software renderer works without a display and is the reference
for image tests. For example, a test can assert a widget's geometry and label
from the retained tree, draw its frame, and compare the output against an image
with a per-channel tolerance. The runner's [snapshots](./testing/) can record
text representations of the layout or accessibility tree.

Run the package tests without opening a desktop window:

```shell
carrot test packages/radish
```

The development inspector can inspect a visible widget, outline its bounds,
and record a bounded window of frame timings. Theme reload is opt-in: select a
small TOML file and check it on a development timer, not every frame. Invalid
edits keep the last valid theme.

The automatic desktop renderer is intended to try the native GPU provider and
fall back to software if it is unavailable. Use the headless renderer for
deterministic tests. A pass there does not establish that GPU presentation,
accessibility, or IME works on a particular desktop.

To load, save, and refresh durable data without blocking the window, try
[Harvest Sync](./full-stack/), a desktop client and Carrot HTTP service.
