---
title: Build forms with typed controls
description: Keep text drafts separate from committed numbers and civil dates, with validation, keyboard navigation and accessible errors.
---

A form typically has two versions of a value: what the person is typing and
what the rest of the app can use. An empty draft or the first digit in a date
isn't necessarily an error. Radish's numeric and date controls keep that draft
local and report a typed change only when it is accepted.

| Task | Start with | Remember |
| --- | --- | --- |
| Explain a validation error | `.validation_error(detail)` and a live status | Keep the draft; never change focus or caret. |
| Accept a whole number | `SpinBox` | Enter, explicit step buttons, or accessibility actions commit; blur preserves the uncommitted draft (even invalid or out of range); Escape cancels and restores the committed value. |
| Accept a fractional measurement | `DecimalField` | Enter or Apply commits a valid finite `f64`; blur keeps the draft; Escape or Cancel restores the committed value. |
| Adjust a measurement with a slider | `SliderRange` | Events and accessibility use app units; keep the chosen value in the model. |
| Choose a civil date | `DatePicker` or `calendar` | Values are `datetime.Date`, not an instant. |
| Choose a time of day | `TimePicker` | Values are minute-precision `datetime.Time`, with typed and button-based draft edits. |
| Choose a color | `ColorPicker` | Type hex or preview a named swatch; save only on Apply. |
| Show work with no known total | `indeterminate_progress("Loading")` | Use `progress(value, label)` once a fraction is available. |
| Reveal optional settings | `disclosure` | A closed section is not built or focusable. |
| Switch between documents | `keyed_tabs` | IDs stay stable when titles or order change. |

## Adjust a measurement with a slider

Use `SliderRange` if a value has real units instead of a normalized fraction.
Pointer movement, arrows and assistive adjustments report the same discrete
values. Both bounds are exact stops, even when the last interval is shorter than
the usual step. Home and End reach the bounds. Mirroring reverses horizontal
pointer movement and Left/Right; accessibility Increment always increases the
number. An unchanged stop does not emit a new message.

```carrot
use radish.{AccessAction, SliderRange, Tree, access_action, accessibility}

fn main() {
    let range = SliderRange.new(2.0, 18.0, 3.0).unwrap()
    let mut tree = Tree<f64>.new(160.0, 32.0)
    tree.rebuild(range.view<f64>("Temperature in Celsius", 8.0).on_change(|v| v))
    let node = accessibility(&tree).nodes[0].clone()
    assert_eq(node.number, Option.Some(8.0))
    assert_eq(node.step, Option.Some(3.0))
    assert_eq(access_action(&mut tree, node.id, AccessAction.Increment), Option.Some(11.0))
    assert_eq(access_action(&mut tree, node.id, AccessAction.SetNumber(17.8)), Option.Some(18.0))
}
```

Validate configuration when you load it. Bounds and step must be finite and
ordered, with a positive step resolvable at that magnitude. At most a million
intervals are accepted; they are calculated, not allocated. Finite model values
are clamped and snapped. A nonfinite model value displays the minimum, but
nonfinite assistive requests are ignored.

Use `view_with_readout` when the visible text should match the snapped
value. The returned slider uses the same text for its tooltip and its
accessible description. Its numeric platform value, range, step and
adjustment actions still use model units. This is supplemental text, not a
replacement platform numeric value. The formatter runs during view
construction and the plain-text result is capped at 128 UTF-8 bytes.

```carrot
use radish.{SliderRange, Tree, accessibility, column, text}

fn main() {
    let range = SliderRange.new(2.0, 18.0, 3.0).unwrap()
    let (control, shown) = range.view_with_readout<f64>(
        "Temperature in Celsius", 8.7, |degrees: f64| format("{} °C", degrees as i64),
    )
    let mut tree = Tree<f64>.new(160.0, 80.0)
    tree.rebuild(column([control.on_change(|v| v), text<f64>(shown.as_str())]))
    let snapshot = accessibility(&tree)
    assert_eq(snapshot.nodes[1].number, Option.Some(8.0))
    assert_eq(snapshot.nodes[1].description.as_str(), "8 °C")
    assert_eq(shown.as_str(), "8 °C")
}
```

A later `.tooltip(...)` replaces the description, but does not change the
returned readout. Use `.slider_ticks()` on the slider to show up to 12
marks, or `.slider_ticks(8)` for a smaller count. They sample real stops,
include both endpoints when there is room, and follow the track in RTL.
At most 32 marks are drawn even for very large ranges. Counts below two
remove the marks. Marks are visual only; they do not change stops, layout
or accessibility values. Existing `slider(label, fraction)` and split
behavior are unchanged.

## Translate a whole-number control

Pass `UiLocale` to `SpinBox.view_localized` to translate the assistive names
of the minus and plus buttons, the invalid live status, and the invalid
range tooltip and its accessible description. Use `SpinDecrease`,
`SpinIncrease`, and `SpinInvalid` with one `{title}`; use `SpinRangeHint`
with one `{min}` and one `{max}`, in either order. For example,
`locale.set(UiText.SpinIncrease, r"{title}, aumentar")` puts the field name
first. An invalid override leaves the previous translation intact. The app
supplies the field name. Locale switches preserve the same draft and
focus; decimal integer entry, button order, and commit rules are unchanged.

## Explain a validation error on the field

Use `.validate` to reject drafts the editor must never accept, or keep an
editable draft and check it on submit. For the second case, put the same
app-authored error text in `.validation_error(detail)` and a separate keyed,
visible status. Neither setting changes the editor's focus, caret, selection
or draft. An enabled input or text area with an error gets a danger-colored
edge and a short rule at the bottom. When focused, its focus ring stays
separate; in high contrast the shape of the rule still distinguishes the
error. The rule does not replace the visible message. An empty error clears
both the visual marker and metadata and leaves the ordinary tooltip intact.

Inputs and selects use a distinct two-pixel focus edge and a one-pixel inset
separator in their existing padding. Disabled controls, including those in a
disabled parent, do not show interactive edges. These paint states do not
change layout, hit targets, or editor geometry.

```carrot
use radish.{App, Driver, Element, button, column, text, text_input}

enum Msg : Clone { Edit(String), Save }

struct Profile {
    draft: String,
    saved: String,
    invalid: bool,
}

Profile : App<Msg> {
    fn view(&self): Element<Msg> {
        let detail = if self.invalid { "Enter a display name." } else { "" }
        column([
            text_input<Msg>(self.draft.as_str(), "e.g. Alex")
                .key("name")
                .named("Display name")
                .tooltip("Shown on packing labels.")
                .validation_error(detail)
                .on_input(Msg.Edit),
            text<Msg>(detail).key("name-error").live_region(self.invalid),
            button("Save").on_press(Msg.Save).key("save"),
        ]).padding(12.0).spacing(8.0)
    }

    fn update(&mut self, message: Msg) {
        match message {
            Msg.Edit(value) => {
                self.draft = value
                self.invalid = false
            }
            Msg.Save => {
                self.invalid = self.draft.as_str().trim().is_empty()
                if !self.invalid {
                    self.saved = self.draft.as_str().trim().to_string()
                }
            }
        }
    }
}

fn main() {
    let profile = Profile { draft: String.new(), saved: String.new(), invalid: false }
    let mut d = Driver<Profile, Msg>.new(profile, 320.0, 150.0)
    let field = d.find_key("name").unwrap()
    assert(d.click("save"))
    assert(d.program.model.saved.is_empty())
    assert(d.find_text("Enter a display name.").is_some())
    let invalid = d.semantics()
    assert_eq(invalid.get(field).unwrap().description.as_str(), "Enter a display name.\nShown on packing labels.")

    assert(d.focus_id(field))
    assert(d.type_text("Alex"))
    assert(d.click("save"))
    assert_eq(d.program.model.saved.as_str(), "Alex")
    assert_eq(d.find_key("name"), Option.Some(field))
    assert_eq(d.semantics().get(field).unwrap().description.as_str(), "Shown on packing labels.")
}
```

The field keeps its accessible name and value. Its description includes the
error first and the regular hint second, so the explanation stays with the
field when users return to it. Only the separate status is marked live in
this example. Radish's headless snapshot does not repeat an unchanged live
message.

> **Keep errors short and safe.** Never include a password or other private
> field contents in a message. The field description takes no more than 512
> UTF-8 bytes of error text and stops before an embedded NUL.

The native bridge passes the field description and live text to the available
accessibility adapter. If the adapter supports the invalid property, Radish
also marks the field invalid until the app clears `.validation_error`. The
property does not change validation rules or editing behavior. For a headless
check, `accessibility_with_invalid_fields(&driver.program.tree)` returns the
ordinary snapshot and its invalid field IDs in projection order. Check what
actual assistive technology presents on each platform.

## Use the editing menu

Secondary-click a focused or unfocused text input or text area, or press the
Menu key or Shift+F10 in the field. The menu keeps the existing selection.
Enter or Space chooses the focused command; Escape dismisses without editing.
The same editor handles numeric SpinBox drafts, undo history, and validation.
The built-in menu stays closed during active IME composition. Password fields never offer Copy or Cut.

The desktop clipboard menu currently offers Cut and Copy only where the host
supports export. Desktop Paste remains available through the existing keyboard
shortcut, which reads fresh clipboard text. In headless tests, Paste uses the
driver's in-memory clipboard. Existing application handlers can still handle
the context gesture first.

<img src="../../editor-context-menu.png" width="900" height="532" loading="lazy" alt="Radish editing menu over selected text, with Cut focused" />

The capture uses the headless clipboard, which is why the menu shows Paste.

```sh
carrot run packages/radish/examples/editor_context_menu.ct -- --capture editor-context-menu.png
```

## Accept only a valid quantity

Give a spin box an accessible label, inclusive bounds and an optional
step. Enter accepts a valid draft. An explicit step button or accessibility
action also commits its accepted value. Escape cancels the edit and restores
the previous committed value when the containing surface doesn't consume it
first.

Blur never commits or cancels an edit: it preserves the exact uncommitted
text, whether valid, blank, out of range or not an integer. The committed
quantity stays unchanged, and an invalid draft keeps its validation message
when focus returns. Correct the draft or press Escape before stepping; an
invalid draft cannot replace the committed quantity.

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

- The step describes how much to add or subtract, not a restriction that
  accepted values be multiples of that step.
- Keyboard and accessibility adjustments use the same range validation as a
  typed edit.
- `SpinBox` accepts typed integers. Continue to use minor units or an exact
  decimal type for money rather than converting it to binary floating point.

## Accept a fractional measurement

`DecimalField` accepts a signed decimal such as `-.25`, or scientific notation
such as `7.5e-2`, with a `.` decimal point and no grouping separators. Supply
finite inclusive bounds and a non-empty label. It doesn't parse localized
numbers or provide exact decimal arithmetic: accepted text is rounded to a
finite `f64`. Multi-line paste is rejected rather than joining separate numbers.
Use this for measurements, coordinates, or percentages rather
than an exact currency ledger.

```carrot
use radish.{DecimalError, DecimalEvent, DecimalField}

fn main() {
    let mut length = DecimalField.new("Length (mm)", 12.5, 0.0, 150.0).unwrap()
    assert(length.update(DecimalEvent.Edit("175.5".to_string())).is_none())
    assert_eq(length.draft_value().err(), Option.Some(DecimalError.OutOfRange))
    assert(length.update(DecimalEvent.Commit).is_none())
    assert_eq(length.value(), 12.5)

    assert(length.update(DecimalEvent.Cancel).is_none())
    assert_eq(length.draft(), "12.5")
    assert(length.update(DecimalEvent.Edit("75.25".to_string())).is_none())
    assert_eq(length.update(DecimalEvent.Commit).unwrap(), 75.25)
    let _ = length.view(300.0, |event| event)
}
```

Store the field in your application model. In `view`, map its `DecimalEvent`
into your app's message; in `update`, persist only a value returned by the
field's `update`. Enter or Apply commits, Escape or Cancel restores the last
value, and shifting focus never commits. `draft_value()` lets a larger form
validate its pending input before submitting. `set_value()` explicitly replaces
the last value and clears the edit, but an invalid replacement changes neither.

The ready-made view includes a named text editor, keyboard-reachable Apply and
Cancel buttons, and the same error text both visually and in the editor's
accessible description. It doesn't report an invalid draft as a numeric range
value. Only a changed accepted number produces a new app value.

## Choose a delivery date

A date picker operates on `datetime.Date`, not an instant or a time zone.
Pass today's local date from your app. Give the picker the selectable bounds
and its optional committed value. Navigating through months only moves the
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
can then use available window space rather than the field's narrow rectangle:

```carrot fragment
fn view(&self): Element<DateEvent> {
    let mut layers = List<Element<DateEvent>>.new()
    layers.push(column([
        self.picker.field("Delivery date", |event| event),
    ]))
    if let Option.Some(popup) = self.picker.popup("Choose a delivery date", |event| event) {
        layers.push(popup)
    }
    stack_of(layers).align_children(Align.Center)
}
```

- **Typed input:** the field accepts `YYYY-MM-DD`; Arrow keys move by a day
  or week, Page Up and Page Down move between months, and Enter accepts the
  focused day.
- **Inline calendar:** use `calendar(map, Option.None)` for an inline
  calendar, or pass an explicit array of seven labels in `Option.Some` to
  override its weekdays.
- **Localization:** to translate the whole control, customize
  `CalendarLabels.english()` and call `picker.set_labels(labels)`; the draft,
  cursor, and selection stay intact.
- **Layout direction:** calendar label arrays always use Monday-first order.
  Set `first_weekday` for the locale's first day and `right_to_left`
  independently for mirrored layout and keyboard navigation.

From the repository root, run the sample as a native app:

```shell
carrot run packages/radish/examples/delivery_date.ct
```

Pass a PNG path after `--` to capture the actual calendar without opening a
window. The [calendar in the Radish gallery](../../#dui-screens-title) was
captured this way.

## Choose a time of day

`TimePicker` edits a wall-clock `datetime.Time` without picking a date or time
zone. The field accepts 24-hour `HH:MM` text, such as `08:45`. Its inclusive
bounds are whole minutes on one day; a range can't straddle midnight. If you
need an instant, combine the chosen time with a date and time zone in your
app and decide how to handle repeated or missing local times.

```carrot
use datetime.Time
use radish.{TimeEvent, TimePicker}

fn main() {
    let start = Time.hms(9, 0, 0).unwrap()
    let end = Time.hms(17, 0, 0).unwrap()
    let mut reminder = TimePicker.new("Reminder time", start, start, end).unwrap()
    assert(reminder.update(TimeEvent.AdjustMinutes(90)).is_none())
    assert_eq(reminder.draft(), "10:30")
    assert_eq(reminder.value(), start)

    let saved = Time.hms(10, 30, 0).unwrap()
    assert_eq(reminder.update(TimeEvent.Commit), Option.Some(saved))
    assert(reminder.update(TimeEvent.Edit("18:00".to_string())).is_none())
    assert(reminder.update(TimeEvent.Commit).is_none())
    assert(reminder.update(TimeEvent.Cancel).is_none())
    assert_eq(reminder.draft(), "10:30")
    let _ = reminder.view(320.0, |event| event)
}
```

Store the picker in the model and map `TimeEvent` into your app's messages.
Up/Down and the minute buttons edit the draft by one minute. Page Up/Down
and the hour buttons edit it by one hour. Bounds clamp the adjustment rather
than rolling to a new day. Enter or Apply accepts the draft; Escape or Cancel
restores the saved time. Blur does neither. Invalid text remains editable and
its error is described on the field. The named step buttons also have explicit
pointer and assistive actions; the keyboard can use the field's Arrow/Page
keys without tabbing through each of them.

## Choose a color with alpha

`ColorPicker` edits a straight, 8-bit sRGB `graphics.Rgba`. `#RRGGBB` means
opaque and `#RRGGBBAA` puts alpha last, not first. The checkerboard shows how
a translucent draft blends without changing its stored color channels.

```carrot
use graphics.Rgba
use radish.{ColorEvent, ColorPicker}

fn main() {
    let radish = Rgba.rgb(202, 44, 75)
    let badge = Rgba.new(32, 112, 192, 128)
    let mut accent = ColorPicker.new("Accent color", radish).unwrap()
    assert(accent.update(ColorEvent.Edit("#2070C080".to_string())).is_none())
    assert_eq(accent.draft_value().unwrap(), badge)
    assert_eq(accent.value(), radish)

    assert_eq(accent.update(ColorEvent.Commit), Option.Some(badge))
    assert(accent.update(ColorEvent.Pick(Rgba.transparent())).is_none())
    assert(accent.update(ColorEvent.Cancel).is_none())
    assert_eq(accent.draft(), "#2070C080")
    let _ = accent.view(360.0, |event| event)
}
```

A swatch or a valid typed draft only changes the preview. The editor keeps
invalid text and describes its error on the field. Arrow keys move among the
named swatches and Enter or Space previews one. In the text field, Enter
commits the current draft. Apply is also reachable by Tab or assistive
activation. Escape or Cancel restores the saved color; focus changes never
save it. `set_presets()` can replace the built-in palette with up to 16 named,
unique `ColorPreset` values, or hide swatches with an empty list. This is a
local widget, not a system dialog or an eyedropper.

## Show progress without a known total

Use `indeterminate_progress("Loading shipments")` when work is in flight
but there is no useful fraction. The segmented track does not imply a
percentage. The label names the control to assistive technology; use a
separate visible status if people need to read it. The control's default
accessibility snapshot has a progress role but no number, range, or
actions.

Give both versions the same key. When a usable total arrives, draw
`progress(fraction, label)` in the same slot. When the task completes or is
cancelled, remove the track. If you want an announcement, put the status in
a separate live region and change its text only when the task state changes.

```carrot
use radish.{App, Driver, Element, Role, column, indeterminate_progress, progress, text}

struct Loading {
    fraction: Option<f64>,
}

Loading : App<f64> {
    fn view(&self): Element<f64> {
        let bar = match self.fraction {
            Option.Some(amount) => progress<f64>(amount, "Loading shipments"),
            Option.None => indeterminate_progress<f64>("Loading shipments"),
        }
        column([text<f64>("Loading shipments"), bar.key("shipments")]).spacing(6.0)
    }

    fn update(&mut self, amount: f64) { self.fraction = Option.Some(amount) }
}

fn main() {
    let mut d = Driver<Loading, f64>.new(Loading { fraction: Option.None }, 200.0, 80.0)
    let bar = d.find_role(Role.Progress, "Loading shipments").unwrap()
    assert(d.semantics().get(bar).unwrap().number.is_none())
    d.program.send(0.5)
    let _ = d.program.frame()
    assert_eq(d.find_key("shipments"), Option.Some(bar))
    assert_eq(d.semantics().get(bar).unwrap().number, Option.Some(0.5))
}
```

The indeterminate track is static in all palettes, including with reduced
motion. It adds no periodic timer, redraw, or changing announcement.
An automatically animated progress bar is not part of this control yet.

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

Handle each toggle in your update function. Enter, Space and clicking the
header send the same message. Assistive technologies can read the expanded
state and request a change.

To make an accordion, store one active section instead of a separate boolean
per section. Keep keys stable across updates.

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

## Build a dynamic form

Use `column_of`, `row_of`, `stack_of` and `wrap_of` when children arrive in a
`List<Element<Msg>>`. They use the same layout, spacing and alignment defaults
as the fixed-array helpers. `grid_of` accepts a list of tracks and a list of
children. Existing array constructors still work unchanged.

```carrot
use radish.{Element, column_of, text}

fn main() {
    let mut fields = List<Element<i32>>.new()
    for name in ["Name", "Address", "Delivery notes"] {
        fields.push(text<i32>(name).key(name))
    }
    let form = column_of(fields).spacing(8.0).padding(12.0)
    assert_eq(form.children.len(), 3)
}
```

Import `stack_of` for the date-picker overlay above; add or remove layers in
the list without naming a low-level container kind. Keep keys stable when
inserting, removing or reordering dynamic controls so editor state survives.

## Reveal a target without changing focus

Mark the target with `.reveal(request)`, where the model increments a positive
`u64` request token when it wants a jump. The tree resolves actual keyed layout
and scrolls ancestors from the inside out. It doesn't focus or activate the
target, and ordinary `run`/`Runner` apps use the same path as `Driver`.

```carrot
use radish.{App, Driver, Element, button, column, scroll, text}

enum Jump : Clone, Eq { Latest, Top }
struct History { latest: bool, request: u64 }
History : App<Jump> {
    fn view(&self): Element<Jump> {
        let first: u64 = if self.latest { 0 } else { self.request }
        let last: u64 = if self.latest { self.request } else { 0 }
        column([
            button("Jump to latest").on_press(Jump.Latest).key("jump"),
            scroll(column([
                text<Jump>("Earlier messages").height(80.0).reveal(first),
                text<Jump>("Latest message").key("latest").height(20.0).reveal(last),
            ])).height(40.0).key("history"),
        ])
    }
    fn update(&mut self, message: Jump) {
        self.latest = message == Jump.Latest
        self.request += 1
    }
}
fn main() {
    let mut driver = Driver<History, Jump>.new(History { latest: false, request: 0 }, 200.0, 100.0)
    assert(driver.click("jump"))
    let target = driver.program.tree.find_key("latest").unwrap()
    assert_eq(driver.program.tree.nodes[target].clip.height, 20.0)
    assert_eq(driver.program.tree.focus_id, driver.find_key("jump").unwrap())
    driver.program.send(Jump.Top)
    let _ = driver.program.frame()
    let history = driver.program.tree.find_key("history").unwrap()
    assert_eq(driver.program.tree.nodes[history].scroll_y, 0.0)
}
```

Zero disables the request. An unchanged token is passive, so a later wheel
scroll or unrelated rebuild doesn't jump back. A missing, unmounted or covered
modal target is ignored; it isn't replayed when a dialog later closes. Targets
larger than a viewport align to its start. To reach an edge, put a small keyed
spacer there and reveal it. Chain `.reveal(...)` after `.lazy_children(...)`
when using both on one target. Bump an enclosing memo revision if it hides a new
request behind a reused subtree.

The default is one shot, including on resize. Use `.reveal(request, true)` for
a current candidate that should be revealed again after viewport or DPI changes,
such as a highlighted dropdown row. That opt-in still doesn't intercept wheel
browsing. Keep at most one active target per viewport when practical.

## Show line numbers in a multiline field

```carrot
use radish.text_area

fn main() {
    let _ = text_area<i32>("First line\nSecond line").line_numbers()
}
```

The gutter labels actual newline-separated lines. Soft-wrapped continuations
are blank, including when the editor is scrolled into the middle of one.
Only visible rows are drawn. The gutter reserves a fixed width at the start
edge so line-count changes do not resize the text body. On narrow controls
it hides rather than squeeze the text, and numbers too wide for the gutter
are skipped instead of truncated. Password and single-line fields never get
line numbers.

Wrapping, pointer selection, scrolling and the IME all use the same inner
text area. This is a visual guide, not a separate keyboard or accessibility
control; selecting and copying text does not include the numbers.

For custom decorations, `Editor.hard_line_number_at_start(row.start)` returns
a one-based number from the existing hard-line index, or `None` for a wrapped
continuation, password buffer or single-line editor.

<img src="../../line-number-editor.png" width="900" height="532" loading="lazy" alt="Radish editor with a numbered gutter beside a short document, including a numbered blank line" />

```sh
carrot run packages/radish/examples/line_number_editor.ct -- --capture line-number-editor.png
```

## Find and replace in a document buffer

Apps with a model-owned `Editor` can add their own search bar or command
palette. `find_literal(query)` selects the next case-sensitive match;
pass `true` as the second argument to search backwards, or `false` as
the third argument to stop at the edge instead of wrapping. Matches start
and end at grapheme boundaries, so a search cannot select only an accent
from a combined letter.

```carrot
use radish.Editor

fn main() {
    let mut document = Editor.new("Red green Red", true)
    document.select(0, 0)
    assert(document.find_literal("Red"))
    assert(document.replace_literal_selection("Red", "Orange"))
    assert_eq(document.text.as_str(), "Orange green Red")
    assert(document.undo())
    assert_eq(document.text.as_str(), "Red green Red")
}
```

Replacing checks that the current selection still equals the query. It
runs the normal editor validator and adds one undo step. Search leaves
password fields and active IME composition alone. A read-only buffer can
search but cannot replace. These APIs do not add a search bar to
`text_input` or `text_area` automatically.

## Test the behavior that matters

With a [headless driver](../testing/#drive-a-real-radish-model), submit an invalid
draft, then assert the old value and an accessible validation message.
For a calendar, navigate, dismiss, and verify that no update ran. Reopen,
accept a date with the keyboard, and assert exactly one committed value.
Size the view like a real form rather than assuming every label fits a
wide desktop window.

| Scenario | What to assert |
| --- | --- |
| Invalid submit | Saved value unchanged; field description and live status explain why. |
| Calendar dismiss | No committed change; reopening restores the selection. |
| Disclosure toggle | Body missing from tree and focus order while closed. |
| Document switch | Only the selected body builds; focus stays on its header. |
