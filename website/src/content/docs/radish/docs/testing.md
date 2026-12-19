---
title: Test and capture Radish apps
description: Run headless GUI tests, regenerate real screenshots, and separate software tests from native GPU validation.
---

Radish's headless tests use Carrot code and the real software renderer. They do
not drive a browser or require a display server. A test can build a real app
model, send input to the retained tree, and assert on the next view and pixels.

On the [Examples page](../../examples/), open **Code** and choose **Copy**.
If clipboard access is blocked, the page focuses the source and selects it for
manual copying with Ctrl+C or Command+C. The Counter card has separate day
and night captures; the other cards keep their captured palette in either site theme.

The website checks also verify page-specific titles, descriptions, and canonical
links on every Radish route. Shared links use the existing Carrot social preview
image; they are not screenshots of a running app.

## Run the examples and capture pipeline

From a Carrot source checkout that contains Radish:

```shell
carrot test packages/radish
carrot run tests/s3_ui/counter
carrot run tests/s3_ui/todo
carrot run tests/s3_ui/form
carrot run tests/s3_ui/browser
carrot run tests/s3_ui/chart
carrot run website/native-examples/radish-capture.ct -- website/public/radish
```

| Example | What it proves |
| --- | --- |
| `counter` | Message and update path, stable identity, and idle frames. |
| `todo` | Saves and restores JSON in a temporary directory. |
| `form` | Types a Unicode name and checks invalid and accepted submissions. |
| `browser` | Loads a temporary directory on a task. |
| `chart` | Checks pixels and verifies that a repeated frame does not repaint its quads. |

The desktop matrix builds the native examples and runs these five headless
applications plus a shared-state multi-window test. To run that same check
locally, set `CARROT` to your compiler and run
`python tests/check_radish_examples.py` from the repository root. No display
server or GPU driver is needed for this check.

The last command runs the same renderer used by headless tests and writes
exactly seven files: `counter-day.png`, `counter-night.png`, `controls.png`,
`tasks.png`, `form.png`, `browser.png`, and `chart.png`. It uses the bundled
deterministic font, not a system font or a browser simulation.

The other [gallery captures](../../#dui-screens-title) come from individual
examples, not `radish-capture.ct`. See the commands for
[dual search](../#run-two-copies-of-a-search-pane),
[navigation](../#try-the-native-packet-notebook),
[Find and recent commands](../data/#find-a-record-by-name),
[reordering](../data/#reorder-by-key),
[calendar](../forms/#choose-a-delivery-date),
[notices](../styling/#show-a-notice-with-undo),
[filter panels](../styling/#anchor-a-filter-panel-to-a-button),
[the inspector](../styling/#try-it-on-a-real-view), and
[Harvest Sync](../full-stack/#verify-the-whole-stack-without-a-window).
The unsaved-note example also accepts a PNG path:

```shell
carrot run packages/radish/examples/unsaved_note.ct -- website/public/radish/unsaved-note.png
```

### Review changes to checkboxes, radios and switches

The settings panel screenshot shows all three control shapes. The task list
shows checked and unchecked checkboxes against the light palette.

Capture the existing settings and task scenes to a temporary output directory
with the capture command above before replacing any website PNGs. To review the
choice family together, use the same software `Driver.screenshot()` path with
light, dark, high-contrast light and high-contrast dark palettes. Include checked
and unchecked controls, hover and press, Tab focus, and controls disabled through
a parent. Capture at 1× and 2×, with a short or narrow row and an RTL row as well
as the standard size. Use fixed dimensions and the bundled font.

Check that the focus ring is separated from the mark, the checked radio dot and
switch thumb remain readable, and the label and hit target don't move between
states. These are real Radish frames, not browser demos. The software fixtures
do not replace native screen-reader checks.

## Choose assertions by failure mode

| Failure mode | How to test it | Remember |
| --- | --- | --- |
| **Behavior** | Send pointer and keyboard input to the real application `Program`; assert model state and the resulting tree. | Advance the logical clock rather than using sleeps. |
| **Semantics** | Verify that controls have stable identity and useful accessible names. | A passing headless accessibility-tree test does not replace a screen-reader check on a native desktop. |
| **Visuals** | Render with a fixed viewport, scale, and palette. Use `graphics.compare_images` with an explicit channel tolerance. | Compare representative pixels when a full image isn't useful. |
| **Baselines** | Snapshot text for geometry, accessibility, or other structured information. | Review a changed snapshot before accepting it; the test runner offers `--review` and `--bless`. |

## Verify the native path separately

Headless software tests should pass without GPU drivers. Offscreen tests with a
software Vulkan or GL adapter exercise the GPU command path, but do not prove
that a physical device or native window can present. Check presentation, DPI
changes, IME, and system integration on Linux, macOS, and Windows separately.

## Drive a real Radish model

The driver looks up an explicit key, sends the input through the retained
tree, and lets the app react normally. Give keys to controls you interact
with from tests. Use `find_role` for assertions about accessibility rather
than relying on where a control happens to draw.

```carrot
use radish.{App, Driver, Element, Role, button}

struct Model { presses: i32 }

Model : App<i32> {
    fn view(&self): Element<i32> {
        button("Press").on_press(1).key("press")
    }

    fn update(&mut self, n: i32) {
        self.presses += n
    }
}

test "the button updates the application and renders" {
    let model = Model { presses: 0 }
    let mut driver = Driver<Model, i32>.new(model, 160.0, 80.0)
    assert(driver.find_role(Role.Button, "Press").is_some())?
    assert(driver.click("press"))?
    assert_eq(driver.program.model.presses, 1)?
    assert(driver.screenshot().is_some())?
}
```

### Test fractional DPI and desktop typography

`Driver.new` keeps portable defaults: scale 1, embedded fonts, a light palette,
and logical dimensions. Use `DriverOptions` to reproduce a particular desktop
configuration **before the first frame**, instead of changing tree internals.
`desktop` requests the same system-font path as a native runner, but reads no
platform settings and opens no window. Pass the scale and palette you measured.

```carrot
use radish.{App, Driver, DriverOptions, Element, Theme, button}

struct Model {}
Model : App<i32> {
    fn view(&self): Element<i32> { button("Continue").on_press(1).key("continue") }
}

fn main() {
    let mut options = DriverOptions.desktop(1.25, Theme.dark())
    options.physical_pixels = true
    let mut d = Driver<Model, i32>.with_options(Model {}, 900.0, 600.0, options)
    assert_eq(d.program.tree.width, 720.0)
    assert_eq(d.program.tree.height, 480.0)
    assert(d.click("continue"))
    let image = d.screenshot().unwrap()
    assert_eq(image.width(), 900)
    assert_eq(image.height(), 600)
}
```

Leave `physical_pixels` false when the supplied dimensions are already logical.
Bounds, `point`, clicks and `resize` always use logical units. Screenshots use
`ceil(logical size × scale)` device pixels. Test at 1.25 and 1.5 as well as 1 and
2: a physically sized viewport has less logical room as scale increases, which
can expose clipped controls. The theme also supplies the reduced-motion flag.
Non-positive and non-finite scales use 1.

System fonts depend on installed HarfBuzz/FreeType and platform font data; if
unavailable, the font path falls back to the embedded face. Keep portable pixel
goldens on `DriverOptions.new()` (or set `system_fonts = false`), and use a fixed
font/provider environment for desktop comparisons. This profile does not prove
native window presentation, OS DPI-event delivery or provider availability.

### Compare rendered frames with a tolerance

When a screenshot check matters, compare channel differences instead of exact
bytes so a font or backend rounding difference does not make the test brittle:

```carrot
use graphics.{Rgba, compare_images}
use images.Image

fn main() {
    let actual = Image.filled(4, 4, Rgba.rgb(20, 40, 60)).unwrap()
    let expected = Image.filled(4, 4, Rgba.rgb(22, 40, 60)).unwrap()
    let diff = compare_images(&actual, &expected, 2)
    assert(diff.matches())
    assert_eq(diff.max_channel_difference, 2)
    println("mean {}", diff.mean_channel_difference)
}
```

## Test elapsed-time animation

Use `Effect.every_elapsed` when a stopwatch or animation needs actual elapsed
time rather than one fixed increment per callback. Radish still delivers one
message when a slow frame misses several intervals. The message carries the
logical clock, elapsed time since the last delivery, and the number of
intervals coalesced. No wall clock is needed in the model or the test.

```carrot
use radish.{App, Effect, Element, FrameTime, Program, text}

struct Stopwatch {
    elapsed: u64,
    callbacks: u64,
}

Stopwatch : App<FrameTime> {
    fn view(&self): Element<FrameTime> {
        text<FrameTime>(format("{} ms", self.elapsed).as_str())
    }

    fn update(&mut self, time: FrameTime) {
        self.elapsed += time.elapsed_ms
        self.callbacks += 1
    }
}

fn main() {
    let model = Stopwatch { elapsed: 0, callbacks: 0 }
    let mut stopwatch = Program<Stopwatch, FrameTime>.new(model, 160.0, 40.0)
    stopwatch.submit(Effect<FrameTime>.every_elapsed("stopwatch", 10, |time: FrameTime| time))
    stopwatch.advance(500)
    assert_eq(stopwatch.model.elapsed, 500)
    assert_eq(stopwatch.model.callbacks, 1)
    assert_eq(stopwatch.now_ms(), 500)
}
```

Cancel the keyed timer with `Effect.cancel_timer("stopwatch")`.
Starting the same key again establishes a new timing baseline.

## Check keyboard focus after a resize

Tab to the second 32-pixel button in a 64-pixel-high `scroll` view. Save
`driver.program.tree.focus_id`, then call `driver.resize(128.0, 32.0, 1.0)`.
Check both the ID and the focused control’s visible `clip` in
`accessibility(&driver.program.tree)`. The same ID can still refer to a
control that is entirely off screen.

An ordinary scroll view brings the button back into view if resizing hides
it completely. Try a 48-pixel height first: the button is still partly
visible, so the page should stay put. Also test scrolling away from the
focused button **before** resizing. Radish preserves that browsing position
rather than jumping back to the button. For a virtual list, update the
viewport in your model instead.

Now replace the second button with a noninteractive label. Tab to the
remaining button, then scroll it off screen. Pressing Tab or Shift+Tab
again explicitly asks for focus. The same button should come back into
view, just as it does for `AccessAction.Focus`. During IME composition,
Tab belongs to the input method. Use `AccessAction.Focus` to check that
the selection and preedit survive refocusing the same field.

For a text field wider than its scroll view, check the caret as well as
the field. Tab into an empty 160-pixel field inside a 128-pixel viewport.
`driver.program.tree.ime_rect()` should return a visible rectangle. Repeat
with the cursor at the end of a long value. A positive field clip alone
doesn’t show whether the insertion point is on screen. Scroll horizontally
until the caret disappears while the field stays visible. The view should
stay put until you explicitly refocus the field with Tab, Shift+Tab or
assistive Focus. After refocusing, check that `ime_rect()` has a visible
rectangle again and that the vertical scroll offset and editor state did not
change. While composing, Tab still belongs to the IME; use assistive Focus to
test the reveal without disturbing preedit.

## Find a control inside a repeated child

`find_key("street")` returns the first match in the whole window. When two
instances use the same local key, first locate the instance, then use
`find_key_in` with its stable ID. This searches only its descendants. Use
`focus_id` for a field or `click_id` for a button.

```carrot
use radish.{App, Driver, Element, column, text_input}

enum Changed : Clone {
    Home(String),
    Work(String),
}
struct Addresses {
    home: String,
    work: String,
}

fn field(value: str): Element<String> {
    column([text_input<String>(value).key("street").on_input(|s| s)])
}

Addresses : App<Changed> {
    fn view(&self): Element<Changed> {
        column([
            field(self.home.as_str()).map<Changed>(Changed.Home).key("home"),
            field(self.work.as_str()).map<Changed>(Changed.Work).key("work"),
        ])
    }

    fn update(&mut self, msg: Changed) {
        match msg {
            Changed.Home(s) => { self.home = s }
            Changed.Work(s) => { self.work = s }
        }
    }
}

test "edit only the second street" {
    let model = Addresses { home: String.new(), work: String.new() }
    let mut d = Driver<Addresses, Changed>.new(model, 320.0, 160.0)
    let work = d.find_key("work").unwrap()
    let street = d.find_key_in(work, "street").unwrap()
    assert(d.focus_id(street))?
    assert(d.type_text("Oak Road"))?
    assert_eq(d.program.model.work.as_str(), "Oak Road")?
    assert(d.program.model.home.is_empty())?
}
```

A moved child keeps its ID. A removed child doesn't: the old ID returns
`None` from `find_key_in` and cannot accidentally target a replacement.

> **A quick testing recipe:** give interactive controls explicit keys, assert
> the model and accessible role after each input, advance the clock instead
> of sleeping, and add one image check where visual regressions matter. Test
> native clipboard, IME, and presentation on a real desktop separately.

## Test focus requested by the model

Return `Effect.focus("search")` from `update_effect` instead of toggling
an autofocus flag. Radish resolves the key after committing the updated
view. Use `Effect.focus_in("panel", "field")` when reusable components
share a local key, and `Effect.blur()` to clear focus using normal
focus-loss behavior. Only the last request before a frame is applied, in
the originating window and active dialog or popover. A missing, ambiguous,
disabled, zero-sized or non-focusable target is ignored; focused mounted
controls can be revealed through their scroll ancestors.

Inspect the result with `driver.focused_key()` or the focus state in
`driver.semantics()`. The example exercises a shortcut, validation
and clearing focus. Package tests also cover dialog entry/restoration,
focus after deletion, independent windows, and scrolling to a hidden item.

```shell
carrot test packages/radish/examples/focus_effects.ct
carrot run packages/radish/examples/focus_effects.ct
```
