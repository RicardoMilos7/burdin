---
title: Build forms with typed controls
description: Keep text drafts separate from committed numbers and civil dates, with validation, keyboard navigation and accessible errors.
---

A form typically has two versions of a value: what the person is typing and
what the rest of the app can use. An empty draft or the first digit in a date
isn't necessarily an error. Radish's numeric and date controls keep that
draft local and report a typed change when it is accepted.

## Accept only a valid quantity

Give a spin box an accessible label, inclusive bounds and an optional
step. Numeric edits commit on Enter or blur. Escape reverts an uncommitted
draft when the containing surface doesn't consume it first. A blank,
out-of-range or invalid value can't replace the model's committed quantity.
These controls accept typed integers; use integer cents for fractional
currency rather than parsing locale-dependent decimals.

```carrot
use radish.{SpinBox, SpinEvent}

fn main() {
    let mut crates = SpinBox.new("Crates", 2, 1, 50).unwrap()
    assert(crates.update(SpinEvent.Edit("12".to_string())).is_none())
    assert_eq(crates.value(), 2)
    assert_eq(crates.update(SpinEvent.Commit), Option.Some(12))
}
```

Render it with `crates.view(width, map)`. Wrap its `SpinEvent` in an app
message, feed it back to `update`, and persist only the returned value.
Keyboard and accessibility adjustments use the same range validation as a
typed edit. The step describes how much to add or subtract, not a restriction
that accepted values be multiples of that step.

## Choose a delivery date

A date picker operates on `datetime.Date`, not an instant or a time zone. Pass
today's local date from your app. Give the picker the selectable bounds and
its optional committed value. Navigating through months only moves the
calendar cursor. Clear commits `None`; closing by Escape restores the
committed value and does not emit a change.

```carrot
use datetime.Date
use radish.{DateChange, DateEvent, DatePicker}

fn main() {
    let today = Date.new(2026, 12, 17).unwrap()
    let mut delivery = DatePicker.new(today).unwrap()
    assert_eq(delivery.update(DateEvent.Open), DateChange.Unchanged)
    assert_eq(delivery.update(DateEvent.MoveMonth(1)), DateChange.Unchanged)
    assert(delivery.selection().is_none())
    assert_eq(delivery.update(DateEvent.Choose(today)), DateChange.Committed(Option.Some(today)))
}
```

Use `picker.field(label, map)` in the form and add `picker.popup(label, map)`
as the last child of a window-sized stack when it returns `Some`. The overlay
can then use available window space rather than the field's narrow rectangle.
The field accepts `YYYY-MM-DD`; Arrow keys move by a day or week, Page Up
and Page Down move between months, and Enter accepts the focused day.
Use `calendar(map, Option.None)` for an inline calendar, or pass an explicit
array of seven labels in `Option.Some` to override its weekdays. To translate
the whole control, customize `CalendarLabels.english()` and call
`picker.set_labels(labels)`; the draft, cursor, and selection stay intact.
Calendar label arrays always use Monday-first order. Set `first_weekday` for
the locale's first day and `right_to_left` independently for mirrored layout
and keyboard navigation.

From the repository root, run the sample as a native app:

```shell
carrot run packages/radish/examples/delivery_date.ct
```

Pass a PNG path after `--` to capture the actual calendar without opening a
window. The [calendar in the Radish gallery](../../#dui-screens-title) was
captured this way.

## Reveal advanced settings

Use a disclosure when an optional section belongs in the same form. The
model owns whether it is open. A closed disclosure does not build its body
or include it in the focus order and accessibility tree. Keep drafts in your
model if they should survive closing the section.

```carrot
use radish.{Element, Tree, column, disclosure, text}

enum Msg : Copy, Clone {
    ToggleNetwork,
    ToggleStorage,
}

fn preferences(network: bool, storage: bool): Element<Msg> {
    column([
        disclosure("Network", network, Msg.ToggleNetwork, || text<Msg>("Proxy settings")).key("network"),
        disclosure("Storage", storage, Msg.ToggleStorage, || text<Msg>("Cache settings")).key("storage"),
    ]).spacing(8.0)
}

fn main() {
    let mut view = Tree<Msg>.new(300.0, 180.0)
    assert(view.try_rebuild(preferences(false, true)))
}
```

Handle each toggle in your update function. To make an accordion, store one
active section instead of a separate boolean per section. Keep keys stable
across updates. Enter, Space and clicking the header send the same message.
Assistive technologies can read the expanded state and request a change.

## Test the behavior that matters

With a [headless driver](../testing/#drive-a-real-radish-model), submit an invalid
draft, then assert the old value and an accessible validation message.
For a calendar, navigate, dismiss, and verify that no update ran. Reopen,
accept a date with the keyboard, and assert exactly one committed value.
Size the view like a real form rather than assuming every label fits a
wide desktop window.

## Open documents with the same title

Use `keyed_tabs` when pages have stable IDs but their labels or order can
change. Each header describes a title and a typed activation message. The
selected ID belongs to the model; the body builder runs once for that ID.
An empty strip, `None`, or a selection whose ID was removed builds no body.
If you want to choose a replacement after closing a document, do it in
your update function.

```carrot
use radish.{App, Driver, Element, TabHeader, keyed_tabs, text}

enum Document : Copy, Clone {
    Garden,
    Pantry,
}

Document {
    fn id(self): str {
        match self {
            Document.Garden => "garden",
            Document.Pantry => "pantry",
        }
    }
}

struct Notebook {
    selected: Option<Document>,
}

Notebook : App<Document> {
    fn view(&self): Element<Document> {
        let headers = List<TabHeader<Document>>.from([
            TabHeader.new("garden", "Untitled", Document.Garden),
            TabHeader.new("pantry", "Untitled", Document.Pantry),
        ])
        let selected = match self.selected {
            Option.Some(doc) => Option.Some(doc.id()),
            Option.None => Option.None,
        }
        keyed_tabs(selected, headers, || match self.selected {
            Option.Some(Document.Garden) => text<Document>("Garden plans"),
            Option.Some(Document.Pantry) => text<Document>("Pantry inventory"),
            Option.None => text<Document>("Choose a draft"),
        }).unwrap()
    }

    fn update(&mut self, document: Document) {
        self.selected = Option.Some(document)
    }
}

fn main() {
    let mut d = Driver<Notebook, Document>.new(Notebook { selected: Option.None }, 360.0, 180.0)
    assert(d.find_text("Garden plans").is_none())
    assert(d.click("pantry"))
    assert(d.find_text("Pantry inventory").is_some())
    assert(d.find_text("Garden plans").is_none())
}
```

Titles are also the tabs' accessible names. Give documents distinct names
when it makes them easier to tell apart, but keep the IDs independent of
those names. The same header keeps its focus when its title changes or it
moves. Arrow keys move between headers; Space or Enter selects a page.
A different page gets its own mounted editor and undo history even if
both views use the local key `"editor"`. Keep drafts you need to restore
in the model, and explicitly cancel any work that should stop when a
page closes. For fixed, inexpensive bodies, `tab` and `tabs` still work.
