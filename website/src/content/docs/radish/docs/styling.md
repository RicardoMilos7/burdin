---
title: Style and inspect an application
description: Use semantic theme tokens, make a reusable control style, and inspect pixels and focus without changing app state.
---

Give a window a palette, then use a local style only where a control needs to
be different. A theme uses semantic tokens such as `surface`, `text`, and
`accent`. Most controls should inherit those tokens instead of choosing a
new set of colors. Sizes and radii are logical pixels; colors are straight
alpha in `0xRRGGBBAA` order.

## Customize one control

Apply `.styled` after adding the button's message. An unset override inherits
the active theme. A background of zero means transparent, not inherited.

```carrot
use radish.{Element, Style, button}

fn save_button(): Element<i32> {
    let mut style = Style.new()
        .background(0x9a2043ff)
        .foreground(0xffffffff)
        .rounded(10.0)
    let hover: u32 = 0x801938ff
    let active: u32 = 0x65132aff
    style.hover = Option.Some(hover)
    style.active = Option.Some(active)
    button("Save changes").on_press(1).key("save").styled(style)
}
```

Check the resting, hovered, pressed, disabled and keyboard-focused states.
In particular, changing the fill or foreground can reduce contrast, even when
the theme's original palette had sufficient contrast. Keep a distinct focus
indicator and don't use color as the only signal for a selected value.

## Prefer platform settings

The desktop runner follows system appearance by default. To preview
high-contrast or reduced-motion behavior in a test, construct the preference
explicitly with `Theme.preferences(dark, high_contrast, reduced_motion)`.
Calling `runner.set_theme(theme)` pins an application theme. If you derive a
custom palette, preserve the user's high-contrast and reduced-motion choices
instead of substituting a fixed set of accessibility flags.

## Animate a change in the model

Attach a motion policy to a stable key. The first mount starts at its
destination; later view updates animate the geometry or explicit style
values. Inherited theme tokens switch discretely rather than animating.
Removing the element stops its transition. The desktop runner snaps
transitions when reduced motion is enabled.

```carrot
use radish.{Easing, Element, Motion, Style, text}

fn status(ready: bool): Element<i32> {
    let fill: u32 = if ready { 0x126052ff } else { 0x9a2043ff }
    text<i32>(if ready { "Ready" } else { "Working…" })
        .key("status")
        .styled(Style.new().background(fill).foreground(0xffffffff))
        .transition(Motion.tween(0.18, Easing.EaseOut))
}
```

For a custom value, `Animation<T>` takes an interpolation function.
`Motion.spring(hz, damping_ratio)` offers spring motion; a damping ratio of
1 avoids overshoot. Motion durations use seconds. To test a whole view with
a [headless driver](../testing/#drive-a-real-radish-model), advance the
driver's clock in milliseconds.

## Reload a development theme

[Run an app](../desktop/) in development, then poll a chosen local file from a
development timer, not from paint. `ThemeFile.new(path, base)` does no I/O.
When `reload()` returns `Ok(true)`, pass its `current` theme to
`runner.set_theme`. Invalid edits leave the last valid theme in place. Theme
TOML accepts at most 64 KiB, and unknown tokens are errors.

```toml
background = 0xfff7f8ff
surface = 0xffffffff
accent = 0x9a2043ff
on_accent = 0xffffffff
focus = 0x60122aff
spacing = 10.0
radius = 10.0
```

## Inspect layout and rendering

Call `inspect_at(&tree, x, y)` with logical window coordinates to see the
frontmost visible widget. The result includes its key, accessible name, style,
allocated bounds and clipped bounds. To outline it, add
`node.highlight(&mut list, color)` to the end of a development display list.
Look at the clipped bounds if something appears partly outside its container.

`runner.stats` summarizes the last 120 completed frames. Use
`mean_millis()`, `max_millis()`, and the last sample's rebuild count and
damage area to find expensive changes. Frames that don't redraw won't
contribute to this sample, and the timing isn't measured at the monitor.
Use the [rendering probes](../rendering/#repeat-the-performance-probes) for
an isolated CPU or GPU comparison.

## Show a notice with Undo

Use `NoticeQueue<A>` for status inside the app rather than a system
notification. Keep it in the model. The action value `A` is separate from
the app's message type; map `NoticeEvent` to a message, then call
`activate(id)` or `dismiss(id)` in your update. `activate` only returns
the action once, so a second press or a delayed message can't repeat Undo.

```carrot
use radish.{Notice, NoticeLevel, NoticeQueue}

fn main() {
    let mut notices = NoticeQueue<i32>.new(4)
    let id = notices.enqueue(0, Notice<i32>.new("Item removed", NoticeLevel.Info)
        .with_action("Undo", 42))
    assert_eq(notices.activate(id), Option.Some(42))
    assert(notices.activate(id).is_none())
}
```

Mount `notices.view(theme, map).key("notices")` above your application content
and below any modal. It won't take focus on arrival. Use the same theme as
the window for consistent contrast. Notices without a lifetime remain
visible until dismissed, replaced, or evicted on overflow. When using
`.expire_after(ms)`, call `protect_view(&tree, "notices")` on pointer/focus
changes to pause a notice the user is reading or using. Schedule the next
`expire(now_ms)` for `next_deadline()`; no polling is necessary when that
returns `None`.

## Anchor a filter panel to a button

Use a popover for controls that belong to a particular widget, such as a
filter or a color chooser. Mount the panel **after** the control in the
same window. It can hold any Radish view, including a form. The model owns
whether it is open.

```carrot
use radish.{Align, Element, Popover, button, column, stack}

enum Msg : Clone { Open, Clear, Cancel }

fn view(open: bool): Element<Msg> {
    let trigger = button("Filter crops").on_press(Msg.Open).key("filter")
    let mut page = stack([trigger])
    if open {
        let actions = column([
            button("Clear filters").on_press(Msg.Clear),
            button("Cancel").on_press(Msg.Cancel),
        ]).spacing(8.0)
        let panel = Popover.new("filter").align(Align.End).gap(10.0)
            .show(actions, Msg.Cancel).named("Filter crops")
        page = page.child(panel)
    }
    page
}
```

In `update`, handle `Open` by setting `open` to true. Set it to false on
`Clear` or `Cancel` and only reset your filters on `Clear`. Escape and an
outside press both send `Cancel` in this example. The outside press does
not activate the control underneath. Dismissal is latched: remove the
panel from the next view before opening it again.

- **Placement.** `popover(key, body, cancel)` is the short form for a
  leading-edge panel six logical pixels below its anchor. Use
  `.side(Side.Above)`, `Side.Start` or `Side.End` for another preference.
  Horizontal start and end follow reading direction. The panel tracks
  the visible part of its anchor, escapes scroll clipping, and flips or
  shrinks near window edges. A tall body scrolls as focus moves.
- **Identity.** Use a unique key within the active modal scope or pass
  a mounted widget ID to `Popover.for_id(id)`. A fully clipped anchor
  hides its panel until it returns. A replacement with the same key
  but a different ID cannot inherit an open panel; remount the panel to
  bind it again.
- **Keyboard and accessibility.** Give the panel a specific name. Tab
  cycles inside its dialog and closing it restores focus to a visible,
  focusable anchor. To limit dismissal, call
  `.dismissal(PopoverDismiss.Escape)`, `Outside` or `Manual` before
  `.show`. Include a keyboard-reachable Cancel action for manual dismissal.

The [harvest planner screenshot](../../#dui-screens-title) shows a draft
selection before Apply. Try closing the panel with Escape, then reopening
it. The example keeps the original list and selection until you apply
a change. From the repository root:

```shell
carrot run packages/radish/examples/filters.ct
carrot test packages/radish/examples/filters.ct
carrot run packages/radish/examples/filters.ct -- filters.png
```

The last command clicks the button and a radio option with the
[headless driver](../testing/) and saves the resulting frame. It uses
system fonts, so text metrics can vary by platform.
