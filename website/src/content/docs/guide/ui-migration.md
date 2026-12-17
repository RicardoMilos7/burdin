---
title: Migrate a UI to Radish
description: Translate state, views, events, and effects from Elm, iced, React, SwiftUI, and Qt into Carrot.
---

Port the model and one user flow first. Radish's package name is `radish`.
The [counter](../ui/) gives you a small view to rebuild before you bring over a window.

| Coming from | Start with this mapping | Watch for this difference |
| --- | --- | --- |
| Elm | Model → an app struct; Msg → an enum; view → an owned `Element<Msg>`; update → an `&mut self` method. | Rather than return a new model, update mutates the owned Carrot model. A background operation returns a message via `Program.perform`; this is not Elm's command algebra. |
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

## Port in order

1. Recreate a screen with owned elements and stable sibling keys. Start with
   row, column, or stack before tuning exact dimensions.
2. Test the message path and focus behavior headlessly. Keep a test for
   reordered items before porting a large data view.
3. Render a reference image and compare it with a tolerance. Keep semantic
   assertions too: a correct-looking button can still have the wrong name.
4. Check font fallback, keyboard shortcuts, IME, accessibility, and window
   behavior separately on the platforms you ship.

Radish is a new library, not a component-for-component compatibility layer.
If a native service or widget has no tested equivalent, isolate it behind an
application interface so the rest of the migration can keep moving.
