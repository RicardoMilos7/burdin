---
title: Migrate a UI to Radish
description: Translate state, views, events, and effects from Elm, web-based desktop apps, and native UI toolkits into Carrot.
---

Port the model and one user flow first. Radish's package name is `radish`.
The [counter](../) gives you a small view to rebuild before you bring over a window.

A good migration keeps the same shape as Radish's loop:

1. Move durable state into an app model struct.
2. Describe the screen as an owned `Element<Msg>`.
3. Replace callbacks with typed messages and update cases.
4. Move slow work into effects and deliver the result as another message.
5. Add a headless test before porting the next screen.

> **Port behavior, not widget internals.** Rebuild the screen description from
> the model and let Radish reconcile it. Don't keep mutable native widgets as
> application state.

## Map concepts from your toolkit

| Coming from | Start with this mapping | Watch for this difference |
| --- | --- | --- |
| Elm | Model → an app struct; Msg → an enum; view → an owned `Element<Msg>`; update → an `&mut self` method. | Rather than return a new model, update mutates the owned Carrot model. For commands, implement `update_effect` and return an `Effect<Msg>`. Wrap child views and their work separately. |
| iced | Application state, typed messages, and a view tree carry over directly. | Use Carrot's ownership and task rules rather than translating Rust lifetimes or iced renderer traits. Keep messages independent of a native window. |
| React | Props → plain values; function components → view helpers; keyed children → stable Radish keys. | No hooks or effect dependency arrays. Keep durable data on the model and make the update path explicit. |
| SwiftUI | A value view and stack layout have close analogues. | A text input sends a message instead of holding a binding to a model property. A stable key describes identity across rebuilds. |
| Qt Widgets | A signal carrying data maps to a message; a slot that edits state maps to an update case. | Do not keep a mutable child widget as application state. Recreate the view description from your model and let the runtime reconcile it. |

## Keep updates out of your view

A button does not capture a mutable model reference. It describes a message.
That one distinction removes a common source of coupling when porting callbacks.

```carrot
use radish.{App, Element, button, column, text}

enum Msg : Clone { Clear }
struct Search { query: String }

Search : App<Msg> {
    fn view(&self): Element<Msg> {
        column([
            text<Msg>(self.query.as_str()).key("query"),
            button("Clear").on_press(Msg.Clear).key("clear"),
        ])
    }

    fn update(&mut self, message: Msg) {
        match message {
            Msg.Clear => { self.query = String.new() },
        }
    }
}

fn main() {
    let model = Search { query: String.from("carrots") }
    assert_eq(model.view().children.len(), 2)
}
```

For file access, networking, or other slow work, run a command on a task and
turn the outcome into a message, including errors. Avoid putting blocking I/O
in view or in the desktop event loop. Migrate one async operation at a time so
you can test loading, success, and failure as observable states.

## Replace a hand-written Radish pump

If your window loop checks a pending flag and calls `Program.perform` after
each update, move that handoff into the model. Keep `Program` for custom hosts
and tests. A synchronous app that implements only `update` needs no changes.

1. Move the initial load into `init_effect`. It runs once, before the first
   view is built. Its returned work is submitted after the view is mounted.
2. Move the message handling from `update` to `update_effect`. The default
   implementation calls `update`; overriding it replaces that call. Don't run
   the same handler twice. Return `Effect.none` from synchronous branches.
3. Give a worker owned request data, not a reference to the model. Use
   `Effect.perform` for independent work or `Effect.latest` to replace an
   earlier request under a stable key. Return a success or failure message.
4. Remove the pending flag and manual polling code. A desktop app can use
   `radish.run`; the [Market search example](../#return-work-from-an-update)
   uses the same update path in a headless test.

A batch installs its operations in order, **not** its replies. If a new edit
makes a running search obsolete, return `cancel_task` before `debounce` so
the old result can't land during the delay. Cancelling delivery cannot undo
a write to a server. Use idempotency or version checks for writes.

> **Time is controllable in tests.** Timer delivery runs on the logical clock;
> even a zero-delay timer waits for another turn. The frame pump polls ready
> sources with a bounded budget, then rebuilds the view if needed. Advance the
> test clock to control timers. Real workers remain asynchronous, so wait for
> the reply with a bounded deadline or inject a controllable `Source` through
> `Effect.request`.

## Port a web-based desktop app

In [Electron's process model](https://www.electronjs.org/docs/latest/tutorial/process-model),
a renderer typically reaches privileged app operations through a preload and
IPC. [Tauri commands](https://v2.tauri.app/develop/calling-rust/) give a web
frontend a typed backend operation to invoke. Neither mechanism is required
for an ordinary Radish view. A native button emits a message; the app can
return a typed effect, then handle its result on the UI thread.

Start with a narrow vertical slice, such as loading and saving one settings
record. Keep the existing storage or remote service and its authorization
rules. Port the display and input to Radish elements, replace the in-process
handoff with a message and an owned task, and test both the success and
failure paths. The [Harvest Sync guide](../full-stack/) demonstrates that
boundary with a separate HTTP service and SQLite.

Radish does not embed a browser or run DOM or CSS components. A screen that
depends on web editing, HTML previews, CSS layout, or extension APIs is not
a drop-in port. Keep that screen in its existing host until there's a tested
replacement. The [desktop guide](../desktop/) covers offline bundle staging
and [release manifest verification](../desktop/#verify-a-signed-release-manifest-offline).
Platform code signing, installers and automatic updates are separate work.

## Port iced tasks and subscriptions

An [iced update can return a task](https://docs.iced.rs/iced/#concurrent-tasks).
In Radish, put that message handling in `App.update_effect`. Replace a
one-shot fetch with `Effect.perform` and return a typed success or failure
message from the worker. Use `Effect.none` in the branch that receives
the result and updates the model. For reloads where the latest answer
should win, use a stable key with `Effect.latest`. A dropped reply does
not mean the underlying worker stopped.

An [iced subscription](https://docs.iced.rs/iced/struct.Subscription.html)
is active while the application keeps requesting it. Radish effects express
the start and stop operations instead.

| iced pattern | Radish equivalent |
| --- | --- |
| One-shot task | `Effect.perform` returning a typed reply message. |
| Latest-wins reload | `Effect.latest` with a stable key. |
| Periodic subscription | `Effect.every("refresh", 5000, Msg.Tick)` while enabled; `Effect.cancel_timer("refresh")` when disabled. Don't return the same timer after each tick: replacing the key starts its timing over. |
| Continuing stream | `Effect.subscribe("events", channel)` or `Effect.stream("events", source)` until the producer closes. Replace the key or return `Effect.cancel_task("events")` to stop it; mapped child streams follow `Effect.cancel_scope`. `Effect.request` still accepts just one reply. |

Try the multi-window example if you need the same timer key in two
independent panes, or the [Market search example](../#return-work-from-an-update)
if you need to ignore outdated fetch responses.

```shell
carrot test packages/radish/examples/multiple_windows.ct
```

## Port a native component

- **GPUI:** If a view is a [rendered entity](https://docs.rs/gpui/latest/gpui/),
  start by moving the durable fields into an app model. Translate a listener
  that mutates an entity into a typed message and update case. A child can
  keep its own message type; map its element tree into the parent rather than
  sharing references to both view models.
- **Slint:** Translate the input fields a component exposes into model values
  or arguments to a view function. Turn [callbacks](https://docs.slint.dev/latest/docs/slint/reference/language/callbacks/)
  into messages. Compute display-only values in the view, and model two-way
  edits as a value plus a message such as `DateChanged` or `QuantityChanged`.
  Existing `.slint` definitions need rewriting, not a file extension change.

Start with an editable form or list so you test focus, scroll and stable
identity early. In the [typed forms guide](../forms/), an invalid draft does
not replace a committed value. Use the same distinction if the original
component validated on Enter or blur.

## Port in order

1. Recreate a screen with owned elements and stable sibling keys. Start with
   row, column, or stack before tuning exact dimensions.
2. Test the message path and focus behavior headlessly. Keep a test for
   reordered items before porting a large data view.
3. Render a reference image and compare it with a tolerance. Keep semantic
   assertions too: a correct-looking button can still have the wrong name.
4. Check font fallback, keyboard shortcuts, IME, accessibility, and window
   behavior separately on the platforms you ship.

> **No compatibility layer.** Radish is a new library, not a
> component-for-component wrapper. If a native service or widget has no tested
> equivalent, isolate it behind an application interface so the rest of the
> migration can keep moving.
