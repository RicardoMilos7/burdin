---
title: Get started with Radish
description: Build desktop interfaces from declarative Carrot views, typed messages, retained layout, and headless rendering.
---

Radish, imported as `radish`, builds desktop interfaces from ordinary Carrot
values. The application owns its model, a view describes the model, and a
typed message is a request to update it. Native window handles, render
resources, and focus belong to the runtime, not to the model.

> **Radish is under development.** The concepts and examples here run today,
> but platform integration is still advancing. Check
> [support status](./status/) before relying on a feature for release.

## How Radish fits together

| Piece | Your job | Radish's job |
| --- | --- | --- |
| Model | Hold durable data in an ordinary Carrot value. | Keep the model alive between frames. |
| View | Return an owned `Element<Msg>` that describes the interface. | Reconcile the description with the retained tree. |
| Message | Define a typed enum for user intent. | Route input to the right element and deliver `Msg`. |
| Update | Mutate the model and return any `Effect<Msg>`. | Run effects, lay out, paint, and handle the window. |

Start with the [counter](#start-with-a-view), then add effects, screen
navigation, and a native window as you need them.

## Documentation map

| Guide | What it covers |
| --- | --- |
| **Get started** | Views, child composition, effects, navigation, and testing. |
| [Migrate a UI](./migration/) | Map Elm, React, SwiftUI, iced, Qt, GPUI, or Slint concepts onto Radish. |
| [Build typed forms](./forms/) | Drafts versus committed values, validation, spin boxes, dates, disclosures, and tabs. |
| [Lists, tables, trees and selectors](./data/) | Virtual rows, Find, marked rows, sorted refreshes, deletion, and reordering. |
| [Style and inspect](./styling/) | Theme tokens, local styles, motion, the inspector, popovers, menus, and notices. |
| [Drawing and custom widgets](./rendering/) | Canvas drawing, color glyphs, custom widgets, caching, and performance probes. |
| [Test and capture](./testing/) | Headless drivers, accessibility assertions, image comparison, and snapshot baselines. |
| [Run on the desktop](./desktop/) | Render modes, window backends, GPU providers, file dialogs, drag and drop, and app staging. |
| [Connect to a service](./full-stack/) | Harvest Sync: a typed client, background HTTP requests, and SQLite. |
| [Play and record audio](./audio/) | Music, sound effects, bounded microphone capture, and device enumeration. |
| [Support status](./status/) | What automated checks cover and what still needs real desktop hardware. |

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
wrong key for a reorderable list; use the ID of the model item instead.

> **Keys preserve identity, not content.** A stable key keeps focus and
> widget state across rebuilds, but Radish still delivers an updated label or
> geometry to the screen.

### Handle messages in an app

An `App` pairs that view with the model field it reads and the update function
that handles each message. The same model runs in a native window or in a
headless `Driver`:

```carrot
use radish.{App, Driver, Element, button, column, row, text}

enum Msg : Clone { Decrement, Increment }
struct Counter { count: i64 }

Counter : App<Msg> {
    fn view(&self): Element<Msg> {
        column([
            text<Msg>("Count: {self.count}").key("count"),
            row([
                button("−").on_press(Msg.Decrement).key("down"),
                button("+").on_press(Msg.Increment).key("up"),
            ]).spacing(8.0),
        ]).padding(16.0).spacing(8.0)
    }

    fn update(&mut self, message: Msg) {
        match message {
            Msg.Decrement => { self.count -= 1 }
            Msg.Increment => { self.count += 1 }
        }
    }
}

fn main() {
    let mut d = Driver<Counter, Msg>.new(Counter { count: 0 }, 320.0, 180.0)
    assert(d.click("up"))
    assert_eq(d.program.model.count, 1)
    assert(d.find_text("Count: 1").is_some())
}
```

The view stays pure: it reads `self.count` and returns descriptions, while
`update` is the only place that changes the model. Start with this shape and
add effects or extra screens when the app needs them.

## Reuse a child view

An address editor shouldn't need to know whether it's editing a billing or
shipping address. Let it emit its own `Field` messages. The parent uses
`Element.map` to wrap them in `Form.Billing` or `Form.Shipping`.

```carrot
use radish.{Element, Tree, button, column, row, text_input}

enum Field : Clone {
    Edited(String),
    Save,
}
enum Form : Clone {
    Billing(Field),
    Shipping(Field),
}

fn address(value: str): Element<Field> {
    column([
        text_input<Field>(value).on_input(Field.Edited).key("street"),
        button("Save").on_press(Field.Save).key("save"),
    ])
}

fn main() {
    let mut tree = Tree<Form>.new(480.0, 200.0)
    tree.rebuild(row([
            address("Oak Road").map<Form>(Form.Billing).key("billing"),
            address("New Street").map<Form>(Form.Shipping).key("shipping"),
        ]))
    assert(tree.find_key("shipping").is_some())
}
```

The parent matches on `Form` and forwards the inner message to the corresponding
child's update. Use a distinct, stable root key for each instance. Both editors
can reuse `"street"` and `"save"` inside their own subtrees; moving the two
roots preserves the focused editor, its selection and its undo history.

Keep these rules in mind when composing views:

- **Pure constructors map directly.** Pass a message constructor to `map`.
  Already-stored button and dismissal messages are converted immediately.
- **Lazy callbacks run on trigger.** Input, slider and custom callbacks run
  only when triggered; returning `None` still bubbles.
- **Child builders stay lazy.** Mapping doesn't force a lazy child builder.
- **Memoized routing needs a revision.** When memoizing a child, change the
  revision if the routing changes, just as you would for a changed label or
  callback.

## Open a window

The native counter uses the same view and handles the same messages. Run it
from the repository root with:

```shell
carrot run website/native-examples/radish-counter.ct
```

It needs a desktop session. Automatic mode tries the GPU provider and
uses software if it cannot initialize; headless tests need neither provider.

## Return work from an update

A synchronous app can implement `update` and stop there. For a search box,
implement `update_effect` **instead**: update the model immediately and return
an `Effect<Msg>`. Use `init_effect` for work needed before the first view.
The ordinary `radish.run` loop takes care of launching the work and delivering
the reply as another message. Workers own the data they need, not the model.

Try the Market search example. It uses a local list, so you don't need a server.
The second command drives the same text field and worker without opening a window.

```shell
carrot run packages/radish/examples/search-effects
carrot test packages/radish/examples/search-effects
```

In `Catalog.edit`, each keystroke first cancels delivery from the previous
search, then replaces a 180 ms debounce timer. Replacing the timer alone would
still let an older reply overwrite the new query while the user types. When
the timer fires, `Effect.latest` launches one search with an owned copy of the
query. Clearing the field cancels both the timer and the reply.

> **Cancellation stops delivery, not side effects.** Task and timer keys are
> independent. Cancelling a task doesn't roll back its side effects or
> forcibly stop a worker already running.

For headless scheduling tests, advance a `Program` by a logical time delta
instead of sleeping. A periodic `Timer` coalesces missed ticks while preserving
its phase. A `Subscription` belongs to the program and is polled without waiting;
use a keyed request to replace an older one-shot reply. The
[API reference](/api/) has runnable examples under `Timer` and `Subscription`.

### Give each child its own work

Map a child's initial and update effects with a stable instance name and a
message constructor, for example `child.init_effect().map<Msg>("left", Msg.Left)`.
Two instances can now both use a timer called `"save"` without replacing one
another. This headless example closes the left side before the timers fire.

```carrot
use radish.{App, Effect, Element, Program, text}

enum Msg : Clone {
    Left(i32),
    Right(i32),
    CloseLeft,
}

struct Parent {
    total: i32,
}

Parent : App<Msg> {
    fn view(&self): Element<Msg> {
        text<Msg>("Changes: {self.total}")
    }

    fn init_effect(&mut self): Effect<Msg> {
        Effect<Msg>.batch([
            Effect<i32>.debounce("save", 10, 1).map<Msg>("left", Msg.Left),
            Effect<i32>.debounce("save", 10, 2).map<Msg>("right", Msg.Right),
        ])
    }

    fn update_effect(&mut self, message: Msg): Effect<Msg> {
        match message {
            Msg.Left(n) => { self.total += n }
            Msg.Right(n) => { self.total += n }
            Msg.CloseLeft => return Effect<Msg>.cancel_scope("left"),
        }
        Effect<Msg>.none()
    }
}

fn main() {
    let mut p = Program<Parent, Msg>.new(Parent { total: 0 }, 240.0, 80.0)
    p.send(Msg.CloseLeft)
    p.advance(10)
    assert_eq(p.model.total, 2)
}
```

When removing an instance, **return `Effect.cancel_scope` in the same update**.
Removing a view alone doesn't cancel work. Cancellation also covers anonymous
commands, one-shot timers and nested scopes, but leaves siblings and new work
submitted later untouched. If the child stays mounted, map its normal
`cancel_task` or `cancel_timer` effect with the same instance name to stop
only the chosen key. Use the model's stable ID, not its position in a list.
The original task runs on its worker; only the UI thread wraps its reply.

### Run two copies of a search pane

The [dual-search software capture](../#capture-dual-search) shows two instances of
one `Pane`. Each builds an editor called `"query"` and debounces a timer called
`"filter"`. The parent uses `Element.map` and `Effect.map` with matching
instance IDs. The filtering itself is local, so no network or worker is needed.

```shell
carrot run packages/radish/examples/dual_search.ct
carrot test packages/radish/examples/dual_search.ct
carrot run packages/radish/examples/dual_search.ct -- dual-search.png
```

Type `ca` in A and `ra` in B, then try **Swap sides**. Each result list and
editor follows its pane. Tab from B's field to **Clear** and press Enter:
only B resets. Closing B cancels any pending filter for B. The last command
reproduces the two searches on a logical clock and saves a 900 × 532 PNG
without opening a window.

## Navigate between screens

Put the route and its durable data in a `ScreenStack<S>`. Build **only**
the active page from `pages.state`, then use `pages.view` to tag its messages.
This example keeps a draft in the parent so both pages can share it. For
separate drafts on two copies of a screen, put the draft inside `S` instead.

```carrot
use radish.{App, Driver, Element, ScreenMessage, ScreenStack, button, column, text_input}

enum Page : Copy, Clone { Edit, Preview }
enum Action : Clone { Write(String), Preview, Back }
struct Editor { pages: ScreenStack<Page>, draft: String }

Editor : App<ScreenMessage<Action>> {
    fn view(&self): Element<ScreenMessage<Action>> {
        let content = match self.pages.state {
            Page.Edit => column([
                text_input<Action>(self.draft.as_str()).key("draft").on_input(Action.Write),
                button("Preview").on_press(Action.Preview).key("show"),
            ]),
            Page.Preview => button("Back to draft").on_press(Action.Back).key("return"),
        }
        self.pages.view(content, Action.Back)
    }

    fn update(&mut self, incoming: ScreenMessage<Action>) {
        let message = self.pages.accept(incoming) orelse return
        match message {
            Action.Write(value) => { self.draft = value }
            Action.Preview => { let _ = self.pages.push(Page.Preview, "show") }
            Action.Back => { let _ = self.pages.back() }
        }
    }
}

fn main() {
    let model = Editor { pages: ScreenStack<Page>.new(Page.Edit, 8), draft: String.new() }
    let mut d = Driver<Editor, ScreenMessage<Action>>.new(model, 400.0, 180.0)
    assert(d.focus("draft"))
    assert(d.type_text("Plant in April"))
    assert(d.click("show"))
    assert(d.find_key("draft").is_none())
    assert(d.click("return"))
    assert_eq(d.program.model.draft.as_str(), "Plant in April")
    assert_eq(d.program.tree.focus_id, d.find_key("show").unwrap())
}
```

What the stack guarantees:

- **History:** `push` saves the current state and its optional return key.
  `replace` changes the current entry without adding a step. `back` returns
  false at the root. `reset` discards all entries. The limit counts previous
  screens only, defaults to 64, and evicts the oldest first. Choose 0 to
  disable history or `usize.MAX` to keep all previous entries.
- **Identity:** `pages.id()` stays with one entry, even on Back. Opening the same
  route twice gives two IDs. Pass every `ScreenMessage` through `accept`:
  input and delayed replies from a previous visit are stale, even if its
  entry is visible again. To start over use `reset`, not a newly constructed
  stack that could reuse an old visit number.
- **Two panes:** use `ScreenStack<Page>.scoped(10, Page.Edit)` and
  `ScreenStack<Page>.scoped(20, Page.Edit)`. Choose distinct, stable nonzero
  keys for navigation regions in the same program. The keys separate mounted
  controls, messages and effect scopes even if both panes name a timer
  `"save"`. Keep these IDs with the models when panes move. `new` reserves
  namespace 0 for a single stack.
- **Focus:** use a screen-wide unique control key such as `"show"`, not a
  retained node ID. Only the current screen participates in layout, paint,
  hit tests or accessibility. Back remounts it and requests focus if the
  target is present, enabled, focusable and inside the active modal scope.
  Avoid another autofocus request before that target. Keep any draft or
  selection you need in the model; old controls are not kept alive.
- **Keyboard:** when history exists, an unhandled **Alt + Left** sends your
  Back action. An explicit shortcut, a composing editor or a modal wins.
  Keep an ordinary Back button too. This is in-app navigation, not browser
  history or OS deep linking.
- **Effects:** use `pages.effect(work)` for a child effect. Before navigating
  away, capture `pages.cancel_effects<Action>()` and return it from
  `update_effect` to stop delivery from that visit. Dropping stale messages
  doesn't stop a repeating timer or an underlying worker by itself.

### Try the native packet notebook

Open a packet, type a planting note and select **Preview note**. **Compare
variety** replaces that preview. Press **Alt + Left** once to return to the
draft and again to focus the packet you opened. The last command captures
the returned draft as a 900 × 532 PNG without a window.

```shell
carrot run packages/radish/examples/navigation.ct
carrot test packages/radish/examples/navigation.ct
carrot run packages/radish/examples/navigation.ct -- navigation.png
```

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
edits keep the last valid theme. See [Style and inspect](./styling/) for the
inspector and theme workflow.

> **Software tests are the baseline, not the whole story.** The automatic
> desktop renderer tries the native GPU provider and falls back to software if
> it is unavailable. Use the headless renderer for deterministic tests, but
> remember that a pass there does not establish that GPU presentation,
> accessibility, or IME works on a particular desktop.

To load, save, and refresh durable data without blocking the window, try
[Harvest Sync](./full-stack/), a desktop client and Carrot HTTP service.

## Share typed inputs across reusable views

Group read-only view dependencies in a `ViewContext<T>`, where `T` is an
app-defined type such as locale, direction, theme tokens, and typed command
messages. Pass that bundle to the component instead of threading each field
through every view. Use `providing` for a lexical subtree override and
`select` to project only the inputs a smaller component needs. A component
that requires context takes a `&ViewContext<T>` argument; if the provider is
optional at runtime, resolve it with `ViewContext.required` before building.

Builders execute immediately and still return owned elements. Capture owned
strings or message values in event handlers, not a reference into the
context. Keep effects and mutations in the Elm update path. A context
projection or override carries its parent's revision; no observer or global
state tracks changes. If you use `.memo` or `.lazy_children`, pass a model
revision that changes whenever **any** input to that cached view changes,
including local overrides. Use the same rule for memoized descendants.

```shell
carrot run packages/radish/examples/context_panes.ct
```

The example shows independent command bundles and per-pane appearance,
stable keyed panes after reorder, and a model revision that refreshes one
pane's localized label without moving keyboard focus.

## Localize notices and command palettes

Store a `UiLocale` in the model (or put it in a `ViewContext`). Supply
translated `UiText` entries with `locale.set`, then use
`NoticeQueue.view_localized`, `CommandPalette.view_localized`, or
`SpinBox.view_localized`. Missing entries fall back individually to English;
`clear` removes one override. A locale change does not replace the
underlying notice, command palette, or keyed text field. App-owned field
names, content, and action labels remain the app's responsibility.

Notices and command palettes honor `locale.direction`. Call
`.mirrored(locale.rtl())` on your own layouts where appropriate. Layout order
is independent of Unicode bidi text rendering; translating spin-box strings
does not itself reorder its buttons. The catalog does not format dates,
numbers, or plurals.

```shell
carrot run packages/radish/examples/localized_ui.ct
```
