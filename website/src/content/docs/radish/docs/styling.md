---
title: Style and inspect an application
description: Use semantic theme tokens, make a reusable control style, and inspect pixels and focus without changing app state.
---

Give a window a palette, then use a local style only where a control needs to
be different. A theme uses semantic tokens such as `surface`, `text`, and
`accent`. Most controls should inherit those tokens instead of choosing a
new set of colors.

| Need | Start with | Section |
| --- | --- | --- |
| Change one control's colors or shape | `.styled(Style.new()...)` | [Customize one control](#customize-one-control) |
| Add asymmetric space around a widget | `.padding_each(...)` or `.margin_each(...)` | [Space and align a layout box](#space-and-align-a-layout-box) |
| Add a hint or short description | `.tooltip(...)` | [Add a hint](#add-a-hint) |
| Animate a property change | `.transition(Motion...)` | [Animate a change in the model](#animate-a-change-in-the-model) |
| Tune a theme while running | `ThemeFile` | [Reload a development theme](#reload-a-development-theme) |
| Find which widget painted or redrew | Inspector | [Inspect layout and rendering](#inspect-layout-and-rendering) |
| Put controls over a canvas or map | `.pointer_children_only()` | [Put controls over a clickable surface](#put-controls-over-a-clickable-surface) |
| Show status with Undo | `NoticeQueue` | [Show a notice with Undo](#show-a-notice-with-undo) |
| Menus and searchable commands | `context_menu`, `CommandPalette` | [Open a menu at the pointer](#open-a-menu-at-the-pointer) |
| A panel anchored to a widget | `Popover` | [Anchor a filter panel to a button](#anchor-a-filter-panel-to-a-button) |

Sizes and radii are logical pixels; colors are straight alpha in `0xRRGGBBAA`
order.

## Customize one control

Apply `.styled` after adding the button's message. An unset override inherits
the active theme. A background of zero means transparent, not inherited.

```carrot
use radish.{Element, Style, button}

fn save_button(): Element<i32> {
    let style = Style.new()
        .background(0x9a2043ff)
        .foreground(0xffffffff)
        .hovered(0x801938ff)
        .pressed(0x65132aff)
        .focus_ring(0x0073ccff)
        .font_size(18.0)
        .rounded(10.0)
    button("Save changes").on_press(1).key("save").styled(style)
}

fn main() {
    // Existing field assignment and the fluent style can be mixed.
    let mut before = Style.new()
    let hover: u32 = 0x801938ff
    before.hover = Option.Some(hover)
    before.font_size = 18.0
    let after = Style.new().hovered(0x801938ff).font_size(18.0)
    assert_eq(after.hover, before.hover)
    assert_eq(after.font_size, before.font_size)
    let _ = save_button()
}
```

`disabled_fill` sets a disabled color without disabling the control. Use
`.fade_overrides(0.5)` to halve the alpha of colors you set explicitly.
This leaves inherited theme colors, hit testing, and child elements unchanged.
It is not whole-widget opacity or a way to hide a control.

Check the resting, hovered, pressed, disabled and keyboard-focused states.
In particular, changing the fill or foreground can reduce contrast, even when
the theme's original palette had sufficient contrast.

> **Keep state readable without color.** Keep a distinct focus indicator and
> don't use color as the only signal for a selected value.

## Space and align a layout box

For uneven gutters, use `.padding_each(top, right, bottom, left)`. These
are physical edges in logical pixels. Use `.padding_x(amount)` for just the
left and right, `.padding_y(amount)` for the top and bottom, or `padding_xy`
to specify both axes in one box. An `Insets` value (`Insets.all`, `Insets.xy`,
or `Insets.new`) can be reused with `.padded(...)` and `.with_margin(...)`.

```carrot
use radish.{Style, Tree, column, stack, text}

fn main() {
    // No fixed text or card height: the panel follows the measured content.
    let card = column([text<i32>("Project summary").key("summary")])
        .padding_each(8.0, 12.0, 16.0, 24.0)
        .styled(Style.new().background(0xffffffff).rounded(8.0))
    let mut scene = Tree<i32>.new(250.0, 90.0)
    scene.rebuild(stack([card]))
    let label = scene.find_key("summary").unwrap()
    assert_eq(scene.nodes[label].bounds.x, 24.0)
    assert_eq(scene.nodes[label].bounds.y, 8.0)
}
```

Style the **returned** padding box to paint its gutters. For a margin, style
the **child** first and then apply `.margin_each(...)`, `.margin_xy(...)`,
`.margin_x(...)`, `.margin_y(...)`, or uniform `.margin(...)`. Margins don't
collapse, and the padding/margin boxes don't extend the inner control's hit
area. A child too large for its inner slot is clipped there. Keep using
`.padding(amount)` for uniform padding *inside* a built-in button or editor.
These are compositional layout boxes: keep the wrapper mounted when spacing
changes, and place it inside a dialog or popover rather than wrapping that
surface itself. The wrappers add ordinary layout nodes, so include them in
your live-node budget when composing virtualized rows.

To position one child within space its parent already gives it, use
`.align_in(horizontal, vertical)`. For example, a stretched stack can give
an alignment box the viewport, and its child will stay at the bottom right
after resizing. This is not a child-side override of the parent's flex rule.

```carrot
use radish.{Align, Tree, button, stack}

fn main() {
    let action = button("Filters").on_press(1).key("filter")
        .margin_each(0.0, 8.0, 6.0, 0.0)
        .align_in(Align.End, Align.End)
    let mut scene = Tree<i32>.new(120.0, 72.0)
    scene.rebuild(stack([action]).align_children(Align.Stretch))
    let item = scene.find_key("filter").unwrap()
    let bounds = scene.nodes[item].bounds
    assert_eq(bounds.x + bounds.width, 112.0)
    assert_eq(bounds.y + bounds.height, 66.0)
}
```

## Keep grid columns separate

`Track.Fixed` keeps a declared width, `Track.Auto` uses the column's intrinsic
width, and `Track.Fraction` shares the width left after fixed/auto tracks and
gaps. Fractional shares honor the largest explicit child minimum width in each
column across all rows. A minimum-sized track is reserved first, then its peers
share the remainder; a 150-pixel minimum in this 200-pixel grid leaves 50 for
the second column, not an overlapping 100-pixel allocation.

```carrot
use radish.{Limits, Track, Tree, grid, text}

fn main() {
    let mut scene = Tree<i32>.new(200.0, 40.0)
    scene.rebuild(grid([Track.Fraction(1.0), Track.Fraction(1.0)], [
        text<i32>("Name").constrain(Limits.new(150.0, 0.0, 1000.0, 1000.0)),
        text<i32>("Status"),
    ]))
    assert_eq(scene.nodes[1].bounds.width, 150.0)
    assert_eq(scene.nodes[2].bounds.x, 150.0)
    assert_eq(scene.nodes[2].bounds.width, 50.0)
}
```

If the minimums exceed the available width, columns stay ordered and the
parent clips overflow. A child wider than a **fixed** track is clipped to its
own track for painting and hit testing; it cannot cover the next column.
Choose appropriate limits and a scrollable containing view for wide data.

## Position responsive overlays

`.at(x, y)` takes a child out of normal flow; it does not force wrapped
content back to a single-line height. After resolving the child's width,
Radish computes the required height of a `wrap`, responsive column, or grid.
Explicit heights and min/max limits still apply, and the parent still clips
overflow. Positioned children do not make an otherwise empty parent taller:
give the containing overlay a suitable allocation.

```carrot
use radish.{Tree, stack, text, wrap}

fn main() {
    let tags = wrap([
        text<i32>("A").width(50.0).height(12.0),
        text<i32>("B").width(50.0).height(12.0),
        text<i32>("C").width(50.0).height(12.0),
    ]).width(58.0).at(8.0, 4.0)
    let mut scene = Tree<i32>.new(120.0, 100.0)
    scene.rebuild(stack([tags]))
    assert_eq(scene.nodes[1].bounds.height, 36.0)
    assert_eq(scene.nodes[4].clip.height, 12.0)
}
```

## Show focus on actionable labels

A label with `on_press`, an event handler, or an explicit `tab_stop()` gets
keyboard-focus feedback without becoming a button-shaped filled surface.
This includes unselected `TreeView` rows and `DataTable` cells. Passive labels
keep the same pixels. The outline uses `Style.focus` or the theme's focus
color, at two logical pixels (three in high-contrast mode), with a thin surface-colored
contrast edge for filled or selected rows. Hover and pressed
outlines use `Style.hover`/`Style.active` or their theme colors.

Fills, text colors, layout and Tab order do not change. Give text some padding
so an inset outline has room around the glyphs. Feedback stays within the
control and its inherited clip at every device scale; a box too small to
leave an interior is not filled over with an outline. Choose readable contrast
when overriding the theme's state colors.

```carrot
use radish.{Renderer, Style, Theme, Tree, text}

fn main() {
    let mut style = Style.new()
    style.focus = Option.Some(0x7b168bff)
    let mut tree = Tree<i32>.new(160.0, 32.0)
    tree.rebuild(text<i32>("Open details").padding(4.0).styled(style).on_press(1))
    let id = tree.nodes[0].id
    assert(tree.focus(id))
    let mut renderer = Renderer.new()
    renderer.theme = Theme.preferences(false, true, false)
    renderer.paint(&tree, 160, 32, 1.0)
    assert_eq(renderer.image().unwrap().width(), 160)
}
```

### Keep a label on one line

Ordinary labels clip at their edges. Opt in to `.ellipsize()` for a file
name or title that needs to signal more text. Give it a width or let its
parent constrain it:

```carrot
use radish.{Element, text}

fn file_name(name: str): Element<i32> {
    text<i32>(name).width(160.0).ellipsize().tooltip(name)
}
```

Radish fits whole characters, including joined emoji and combining marks,
using the selected font at the window's scale. The ellipsis goes at the
end of the text, on the left for a right-to-left line. A box narrower
than the ellipsis shows no glyph.

This is a bounded preview: it stops at the first hard line break or 4 KiB
of source text, whichever comes first. Screen readers and live announcements
still receive the complete label. Use `.ellipsize(false)` to switch back.
Rich text, selectable labels, editors and password fields keep their own
display rules.

### Add a hint

Use a tooltip for extra context, not the only explanation of a required
action. Keep the button's name meaningful even when the hint is hidden.

```carrot
use radish.{Element, button}

fn export_button(): Element<i32> {
    button("Export CSV")
        .on_press(2)
        .tooltip("Save the filtered rows.\nHidden columns are excluded.")
}
```

Hover for half a second to see the hint. Radish wraps the text to the
available width and honors line breaks. It shows up to six lines, using an
ellipsis when there isn't room for the rest. Assistive technology receives
the full description. A child can inherit its parent's hint, but never a
hint from behind an open dialog. For interactive help, use an
[anchored panel](#anchor-a-filter-panel-to-a-button) instead.

## Prefer platform settings

The desktop runner follows system appearance by default. To preview
high-contrast or reduced-motion behavior in a test, construct the preference
explicitly with `Theme.preferences(dark, high_contrast, reduced_motion)`.
Calling `runner.set_theme(theme)` pins an application theme.

If you derive a custom palette, preserve the user's high-contrast and
reduced-motion choices instead of substituting a fixed set of accessibility
flags.

## Animate a change in the model

Attach a motion policy to a stable key. With `.transition()` alone the first
mount starts at its destination; later view updates animate geometry or explicit style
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

### Give a keyed subtree an entrance

Add `.enter_from(x, y, motion)` for an opt-in translation at mount. Offsets are
logical pixels relative to the final position. The surrounding layout reserves
the final space; the subtree's paint, hit targets, and accessibility bounds
move together. A rebuild at the same key doesn't restart the entrance.

```carrot
use radish.{Easing, Element, Motion, text}

fn banner(): Element<i32> {
    text<i32>("Saved")
        .key("saved-banner")
        .enter_from(0.0, 12.0, Motion.tween(0.18, Easing.EaseOut))
}
```

Chain it after `.lazy_children()`. Use your motion tokens or pass
`Motion.None` for no entrance. Reduced motion shows the final position
immediately. Unkeyed elements and anchored popover trees do not use this
entrance. Removal is immediate; this API does not provide exit, fade, or
shared-element transitions.

## Reload a development theme

[Run an app](../desktop/) in development, then poll a chosen local file from a
development timer, not from paint. `ThemeFile.new(path, base)` does no I/O.
When `reload()` returns `Ok(true)`, pass its `current` theme to
`runner.set_theme`. Invalid edits leave the last valid theme in place.
Theme TOML accepts at most 64 KiB, and unknown tokens are errors.

```carrot fragment
let mut theme = ThemeFile.new(path, runner.renderer.theme)
// Poll from a development timer, never from paint.
match theme.reload() {
    Result.Ok(true) => runner.set_theme(theme.current),
    Result.Ok(false) => {}
    Result.Err(error) => println("Keeping previous theme: {}", error),
}
```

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

The inspector is local to a single window. A normal runner has no inspector
shortcut, background timer or output file. To add one for development,
enable it after opening the window:

```carrot
use radish.{App, Program, Runner}

fn debug_window<A: App<M>, M: Clone>(app: Program<A, M>): Result<()> {
    let mut runner = Runner<A, M>.open(app, "My app")?
    runner.enable_inspector()
    runner.run()
}
```

Move the pointer over a widget. The outline is its **visible** rectangle.
Compare it with **Bounds**, the size and position the layout assigned
before ancestor clipping. A short parent path identifies the widget in the
tree. The card also shows its key, stable ID, style overrides, semantic role
and name, and focus and enabled state. Disabled controls are inspectable.
Editors' values and passwords are omitted. Very small windows show only
the outline.

| Gesture | Action |
| --- | --- |
| Click | Pin a widget by ID. Click it again to follow the pointer. |
| Tab / Shift+Tab, Down / Up | Inspect the next or previous visible widget in the active modal scope. |
| Left / Right | Inspect the parent or first visible descendant. |
| Home / End | Jump to the first or last visible node. |
| Space or Enter | Pin or unpin the selection. |
| T | Switch between widget details and the hierarchy, keeping the same selection. |
| D | Outline the previous frame’s redraw regions. |
| Escape | Hide the overlay and give input back to the application. |
| Ctrl+Shift+I or Cmd+Shift+I | Toggle an installed inspector. |

While the overlay is open, clicking a button or pressing a key inspects
the view instead of updating the model. Hidden or removed selections
are unavailable; a replacement with the same key cannot inherit a pin.
Use `runner.enable_inspector(false)` to uninstall it completely.

### Follow a widget through the tree

Pin **Apply settings** in the example below and press **T**. The highlighted
row shows the same button as the outline. Press **Left** to inspect its
parent, then **T** again to check that container's bounds. If a dialog opens,
navigation stays inside it.

<img src="../../inspector-tree.png" width="900" height="532" loading="lazy" alt="Garden reminders with the Apply settings button outlined and its row highlighted in the Radish widget tree" />

Each row shows a stable ID, the widget kind, and the accessibility role if
it differs from the kind. Indentation shows the nesting. This is a small
window around the selection, not a full tree dump: at most eight visible
rows are drawn. The tree pane never uses application labels, keys or editor
contents for its rows.

### Try it on a real view

From the repository root, run one of these commands:

```shell
carrot run packages/radish/examples/inspector.ct
carrot run packages/radish/examples/inspector.ct -- --theme dev-theme.toml
carrot run packages/radish/examples/inspector.ct -- --capture inspector.png
carrot run packages/radish/examples/inspector.ct -- --capture-tree inspector-tree.png
```

The first opens Garden reminders. Pick **Apply settings**, hit Escape,
then try the same button in the app. The second watches the file you name
at most twice a second. Edit a token from the [theme example](#reload-a-development-theme);
valid edits change the running view without resetting its model, while
invalid edits keep the previous theme. Only the last two commands write
PNGs. They use the [headless driver](../testing/) and system fonts to
reproduce the [details card](../../#capture-inspector) and widget tree
without a window.

For a test, assign `driver.renderer.inspector = Option.Some(Inspector.new())`
before sending input. The driver uses the same picker and display list as
the desktop runner. To query an individual node without an overlay, use
`inspect_at(&tree, x, y)` with logical window coordinates or call
`node.highlight(&mut list, color)` on the returned node.

### Read the frame numbers

The card describes the **previous** frame, including the inspector's own
drawing. On the desktop, frame time is UI-thread work, not time measured at
the monitor. Rebuilds count view updates, not pointer moves used to inspect
the view. A headless capture reports draw commands in place of desktop
timing.

Green outlines show the individual regions actually repainted by the
software or GPU renderer. The pixel count excludes gaps between regions.
For a test, read `renderer.inspector_regions()` after drawing to get the
same rectangles in logical pixels. No regions are collected when the
inspector is hidden or uninstalled. There is no refresh
timer just to keep numbers changing.

`runner.stats` summarizes the last 120 completed frames. Use
`mean_millis()`, `max_millis()`, and the last sample's rebuild count and
damage area to find expensive changes. Hide the overlay and use the
[rendering probes](../rendering/#repeat-the-performance-probes) for
an isolated CPU or GPU comparison.

## Put controls over a clickable surface

Use `.pointer_children_only()` on a full-size overlay so the spaces between
its controls don't block the map, canvas or button underneath.

```carrot
use radish.{Align, Input, Tree, button, column, stack}

fn main() {
    let work = button("Work").on_press(1)
    let tools = column([button("Help").on_press(2)]).pointer_children_only()
    let mut tree = Tree<i32>.new(240.0, 120.0)
    tree.rebuild(stack([work, tools]).align_children(Align.Stretch))
    let _ = tree.dispatch(Input.Down(180.0, 80.0))
    assert_eq(tree.dispatch(Input.Up(180.0, 80.0)), Option.Some(1))
    let _ = tree.dispatch(Input.Down(8.0, 8.0))
    assert_eq(tree.dispatch(Input.Up(8.0, 8.0)), Option.Some(2))
}
```

This skips only the overlay's own hit box. Children still block the area
they occupy, even when disabled. Events from children can still bubble up.
The flag doesn't bypass a modal or change keyboard or screen reader access.
Use `.pointer_children_only(false)` to restore the default behavior.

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
and below any modal. You can leave it mounted when empty. Only the cards
intercept pointer input, and new notices don't take focus. Use the same theme as
the window for consistent contrast. Let the stack choose its height: Undo
and Dismiss move to a new line when they won't fit beside the message.
Keep the message short. If the text is clipped, screen readers still get
the full message.

In a short window, put the queue inside a single scroll view. Tab reveals
each action, and the wheel lets users browse the stack without changing
focus. Keep the key on the inner queue so `protect_view` can find its cards.
If the stack overlays other controls, `.pointer_children_only()` on the
outer scroll view lets clicks through the gaps.

```carrot
use radish.{Element, NoticeEvent, NoticeQueue, Theme, scroll}

fn notice_panel(queue: &NoticeQueue<i32>, theme: Theme): Element<NoticeEvent> {
    let cards = queue.view<NoticeEvent>(theme, |event| event).key("notices")
    scroll(cards).pointer_children_only()
}
```

Notices without a lifetime remain visible until dismissed, replaced or
evicted on overflow. When using `.expire_after(ms)`, call
`protect_view(&tree, "notices")` after focus or pointer changes, including
wheel scrolling. This pauses the notice under the pointer even if the user
scrolls without moving the mouse. Schedule the next `expire(now_ms)` for
`next_deadline()`; no polling is necessary when that returns `None`.

Run `carrot run packages/radish/examples/undo_notice.ct` for a native demo.
It gives Undo no deadline, so a user can reach it at their own pace. To
regenerate the [gallery screenshot](../../examples/#undo-notices), add
`-- website/public/radish/undo-notice.png` to the command from the repository
root. It captures the same model after the headless driver removes a row.

## Open a menu at the pointer

Use `context_menu(x, y, commands, Msg.Dismiss)` for a list of actions at a
context click. Put it last in a `stack`. Pass buttons as direct children so
each command keeps its menu-item role. In `update`, remove the menu after
handling a command or receiving `Dismiss` from Escape or an outside press.

In a short window, commands keep their height. Scroll over the menu or use
the arrow keys to reveal another command, then press Enter to activate it.
For a quick keyboard check, open the menu and press Up: focus wraps from
the first enabled command to the last, even if it started offscreen.
Assistive scroll actions use the same viewport. This also applies to
`MenuBar.view` in the client area. The system handles native menu bars.

You can open a menu or dialog over a scrollable document. When an inner
list reaches its end, the same wheel event passes its remaining movement to
an enclosing pane inside the dialog. For example, if the inner list has 4 px
left and receives 30 px, it moves 4 px and the enclosing pane receives 26 px.
Each axis is independent: a horizontal strip can consume a fractional
horizontal delta while the vertical delta scrolls its enclosing pane.

The remainder stops at a dialog, menu, portal or `.stop_bubbling()` boundary;
it won't move the covered document. Disabled controls are skipped in favor
of eligible enclosing panes. A handler that returns a message owns the event,
and an editor that scrolls its rows keeps its existing wheel behavior.
After nested panes move, hover and tooltips follow the content now under the
stationary pointer without changing keyboard focus.

## Install a native menu and route commands

`MenuBar` is made of `MenuSection` values and `MenuCommand` IDs. IDs must be
unique positive 16-bit integers; `valid()` checks labels, IDs and shortcuts
before native state changes. A disabled item remains visible. `.primary('o')`
uses Cmd on macOS and Ctrl elsewhere.

For an app with searchable commands, prefer one `CommandPalette` registry:
`menu_bar()` derives the bar from those records, while `install` attaches it
to the desktop. Forward `DesktopAction.Command(id)` as
`CommandEvent.Menu(MenuSignal.Command(id))`. The registry checks whether that
ID is still enabled, including a native event queued before a model change.

The following executable example checks enabled/disabled actions and dismisses
both menu and palette. Its `route_services` and `install` helpers are compiled
but not called by the headless main: call them after opening your real runner.
If your app wraps `CommandEvent` in another message variant, wrap the service
callback's result in the same variant.

```carrot
use radish.{
    App,
    AppCommand,
    CommandEvent,
    CommandPalette,
    Desktop,
    DesktopAction,
    MenuBar,
    MenuCommand,
    MenuPlacement,
    MenuSection,
    MenuSignal,
    Runner,
}
use window.WindowError

enum Action : Copy, Clone, Eq, Debug {
    Open,
    Save,
}

fn file_menu(): MenuBar {
    MenuBar
        .new()
        .section(
            MenuSection
                .new("File")
                .item(MenuCommand.new("Open", 1).primary('o'))
                .item(MenuCommand.new("Save", 2).primary('s').disabled()),
        )
}

fn service(input: DesktopAction): Option<CommandEvent> {
    if let DesktopAction.Command(id) = input {
        return Option.Some(CommandEvent.Menu(MenuSignal.Command(id)))
    }
    Option.None
}

// Call once after opening the runner, before entering its event loop.
fn route_services<A: App<CommandEvent>>(runner: &mut Runner<A, CommandEvent>) {
    runner.on_service(service)
}

// Call with runner.desktop() after opening the native window.
fn install(host: &Desktop, commands: &CommandPalette<Action>): Result<MenuPlacement, WindowError> {
    commands.install(host)
}

fn main() {
    let mut menu = file_menu()
    assert(menu.valid())
    assert_eq(menu.update(MenuSignal.Command(1)), Option.Some(1))
    assert(menu.update(MenuSignal.Command(2)).is_none())
    let _ = menu.update(MenuSignal.Toggle(0))
    let _ = menu.update(MenuSignal.Dismiss)
    assert(menu.opened.is_none())

    let mut commands = CommandPalette<Action>.new(84.0)
    commands.register(AppCommand.new(1, "Open", Action.Open).group("File").primary('o')).unwrap()
    commands.register(AppCommand.new(2, "Save", Action.Save).group("File").primary('s').disabled()).unwrap()
    assert(commands.menu_bar().valid())
    let clicked = service(DesktopAction.Command(1)).unwrap()
    assert_eq(commands.update(clicked), Option.Some(Action.Open))
    assert(commands.update(CommandEvent.Menu(MenuSignal.Command(2))).is_none())
    let _ = commands.update(CommandEvent.Open)
    let _ = commands.update(CommandEvent.Dismiss)
    assert(!commands.is_open())
}
```

Use the returned `MenuPlacement`: native bars take no view space; for
`MenuPlacement.Client`, include `commands.client_menu<Msg>(Msg.Commands)`
inside the content passed to `commands.view`. A direct `MenuBar` instead uses
`menu.view<Msg>(Msg.Menu)`. Reinstall after an availability change, not from
`view` on every frame. Native menus and OS accelerators still need platform
testing; the headless assertions above do not open one.

The [complete commands app](https://github.com/RicardoMilos7/carrot/blob/main/packages/radish/examples/commands.ct)
shows runner setup, service routing, client fallback, resizing and reinstalling
when Reset becomes available:

```shell
carrot test packages/radish/examples/commands.ct
carrot run packages/radish/examples/commands.ct
```

### Let users search the same commands

Keep a `CommandPalette` in your model so menus, shortcuts, and search share
command IDs and availability. Try `carrot run packages/radish/examples/commands.ct`.
Use Ctrl+K (Cmd+K on macOS), type “plus”, and press Enter. It runs the same
action as **Counter → Add one**.

Pass the maximum result height to `CommandPalette.new`, not the height of
the whole dialog. For a resizable window, send a message when the logical
dimensions change. In `update`, call `commands.fit_window(height)` with the
available height, then pass the width to `commands.view`. The example reads
both values from `runner.program.tree`.

Page Up and Page Down now use the space left below the search field. The
heading disappears in a short window, but the field keeps focus. You can
scroll over a disabled command without activating it. When only the search
field fits, Enter won't run an invisible result. Enlarge the window to
restore the original result limit.

### Show check or radio state next to a command

Keep the state in your model. For a registered command,
`commands.set_mark(id, MenuMark.Check(enabled))` shows a toggle;
`MenuMark.Radio(selected)` shows which of several choices is active.
Activating a command still sends its original message and does not
automatically change the mark. Update related radio choices together in
your reducer. `MenuMark.None` removes the mark.

The command palette uses these marks independently of its highlighted
search result. A standalone client-area `MenuBar` takes the same state
through `bar.view_marked(&marks, wrap)`, where `marks` is a `MenuMarks`
keyed by command ID. The ordinary `view` and native operating-system
menu installation remain unchanged.

<img src="../../menu-marks.png" width="900" height="532" loading="lazy" alt="Radish View menu with a checked Show grid item, a selected Fit to window radio item, and a disabled Inspector" />

```sh
carrot run packages/radish/examples/menu_marks.ct -- menu-marks.png
```

### Show recently used commands

The app owns the history. Keep stable command IDs, newest first, and call
`set_recent_ids` after registering commands. Only the first 16 input entries
are inspected. Known, enabled commands go first when the query is empty
or only whitespace. The same result row is labeled **Recent** and keeps its
keyboard behavior. Typed searches, native menus and shortcuts keep their
original order. Pass an empty slice to clear the list.

> **Record success, not activity.** Record IDs on **success**, not when
> somebody presses Enter or starts a request. For async actions, update the
> list from the completion message. The framework does not write a history
> file.

In the [Market directory screenshot](../../#capture-find-commands), Open map
and Show hours appear above the other results for an empty query. The palette has focus,
so the visible tree cannot receive keyboard input until the palette closes.

```carrot
use radish.{AppCommand, CommandEvent, CommandPalette}

// Call from update when a typed worker reply confirms the action finished.
fn action_finished(commands: &mut CommandPalette<i32>, recent: &mut List<u32>, id: u32, success: bool) {
    if !success || commands.get(id).is_none() {
        return
    }
    recent.retain(|previous| *previous != id)
    recent.insert(0, id)
    recent.truncate(16)
    let _ = commands.set_recent_ids(recent.as_slice())
}

fn main() {
    let mut commands = CommandPalette<i32>.new()
    commands.register(AppCommand.new(1, "Open report", 101)).unwrap()
    commands.register(AppCommand.new(2, "Export summary", 102)).unwrap()
    let mut recent = List<u32>.new()
    action_finished(&mut commands, &mut recent, 2, false)
    assert(recent.is_empty())
    action_finished(&mut commands, &mut recent, 2, true)
    let _ = commands.update(CommandEvent.Open)
    assert_eq(commands.selected_id(), Option.Some(2 as u32))
}
```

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
  shrinks near window edges. Put adjacent actions in `wrap([...])` to
  let the panel grow taller when it gets narrower. If the rows still
  don't fit, or you set a fixed height, the body scrolls as focus moves.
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

The [harvest planner screenshot](../../examples/#layout-and-styling) shows a draft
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

## Wrap a paragraph

Use `paragraph(message)` for a plain label that wraps to its available
logical width and requests the corresponding height. It works in
columns, scroll panels, grids, and shrinking flex rows. Plain
`text(message)` is unchanged.

Set `ParagraphOptions.align` to Start, Center, or End. Set
`max_lines` and `overflow = ParagraphOverflow.Ellipsis` for a compact
preview. Ellipsis affects only the display, not the accessible label.
Use `.styled(Style.new().font_size(...))` to change the default 16-pixel
type size. This element is plain text; mixed fonts, in-line links, and
selectable rich paragraphs are not part of this API.

![Radish screenshot comparing a narrow wrapped paragraph with a two-line ellipsized preview](/radish/wrapped-paragraphs.png)

```shell
carrot run packages/radish/examples/paragraph_layout.ct
carrot run packages/radish/examples/paragraph_layout.ct -- --capture paragraphs.png
```

## Derive reusable design tokens

`DesignTokens.from_theme(theme)` gives custom components shared semantic
colors, surface levels, type sizes, spacing, radii, control dimensions,
and elevation. Choose a built-in preset with
`DesignTokens.preset(DesignPreset.CompactLight)` or derive compact
metrics from your own theme. Use `tokens.intent(Intent.Warning)` to get
a solid and soft color pair with the corresponding text colors.

These are explicit values for your model and components, not overrides
for every Radish widget. Retain the normal `Theme` and rederive your
tokens when it changes. Typography tokens are sizes; custom font
selection still uses the renderer's existing font API. Motion reuses
`MotionTokens` and follows the reduced-motion preference in the theme.

![Radish screenshot of intent swatches, surface levels, and size tokens in the light preset](/radish/design-tokens.png)

![The same Radish token showcase in the high-contrast dark preset](/radish/design-tokens-high-contrast.png)

```shell
carrot run packages/radish/examples/design_tokens.ct -- --capture tokens.png
carrot run packages/radish/examples/design_tokens.ct -- --capture tokens-contrast.png --contrast
```

## Use shared motion recipes

Store `MotionTokens.standard()` in the app model to share timing across
views. Resolve `MotionRole.Fast`, `Standard` or `Slow` for feedback and
movement, `Enter` / `Exit` for asymmetric easing, or `Snappy`, `Gentle`
and `Bouncy` for spring motion. Replace any recipe with a custom
`Motion.tween`, `Motion.spring`, or `Motion.None`, and pass the result
to `.transition(...)` or to a model-owned `Animation`. A widget can
supply `resolve_override` without modifying the shared recipe.

Set `tokens.enabled = false` to snap every consumer of that token set.
For model-owned animation, pass the current reduced-motion preference to
`resolve` / `resolve_override` or use `for_theme(&theme, role)`. The
retained renderer still honors its own reduced-motion flag. Retargeting
starts from the currently displayed pose; a recipe change without a new
target does not restart an in-flight transition. Switching to no motion
snaps to the existing target rather than resuming it later.

When a container moves, its ordinary descendants move with it. Their
clips, pointer hit targets, and accessibility rectangles follow the
sampled position. A child can also animate in its own local coordinates.
This does not reflow a subtree at each intermediate size during a
resize transition. Anchored popovers still compute their placement from
the current anchor and viewport.

Tokens are opt-in. They do not automatically add animation to existing
widgets or override raw animation values elsewhere in the app.

```shell
carrot run packages/radish/examples/motion_tokens.ct
```

## Use built-in vector icons

`builtin_icon(BuiltinIcon.Search, 16.0)` draws an original Radish glyph
at 16 logical pixels. Icons are decorative by default, so pair them with
a text label for actions. Use `.named("Warning")` for a standalone icon
whose meaning is not already conveyed by nearby text. Use
`.styled(Style.new().foreground(...))` to tint an icon; otherwise it uses
theme ink. Disabled icons use the theme's muted color.

Call `.mirrored(rtl)` for a directional arrow or chevron to mirror it in a
right-to-left layout. Other glyphs are unchanged. Existing custom asset
icons and text-based icon buttons work as before.

![Radish screenshot showing twelve labeled vector icons in a pink gallery](/radish/builtin-icons.png)

Capture this gallery from the repository root:

```shell
carrot run packages/radish/examples/icon_gallery.ct -- --capture icons.png
```

## Preview Markdown without a web view

Use `MarkdownDocument.new(source)` to parse a help page or release note
once. Keep the document in your model and call `document.layout(width,
theme)` when the width, text sizes, or source changes. The layout builds
a scrollable view with headings, wrapped prose, lists and task markers,
quotations, code, and plain-text table rows. If your runner uses system
fonts, pass `system_fonts: true` so measurements use the same font mode.

`layout.view(on_link)` renders link actions as keyboard-accessible
buttons beneath the associated text. Your handler gets a typed
`MarkdownLink` with its label and canonical HTTP(S) URL. Radish doesn't
open the link, interpret raw HTML, load external images, or read files.
Image descriptions appear as text. Fenced code can be selected; inline
styling, responsive table columns and custom image renderers are not yet
part of this preview. Input is limited to 64 KiB with additional
complexity bounds.

![Radish screenshot showing a heading, task list, quote, and link action in a Markdown preview](/radish/markdown-preview.png)

```shell
carrot run packages/radish/examples/markdown_preview.ct
carrot run packages/radish/examples/markdown_preview.ct -- --capture markdown.png
```

## Reuse a button recipe

Use `ButtonRecipe.new(theme, variant, size)` for a consistent button
look while keeping Radish's ordinary typed action and keyboard behavior.
Start with Primary, Secondary, Outline, Ghost, Destructive, or Link.
Link is a visual variant, not automatic navigation. Small, Medium, and
Large have different minimum heights and text sizes.

Call `.with_overrides(Style.new().focus_ring(...))` to replace only the
focus ring, or `.with_border(width, color)` for a separate border. Finish
with `recipe.view("Save", Message.Save)`, then add normal modifiers like
`.key("save")` or `.disabled()`. Recreate recipes when the theme changes.
Existing `button(...)` and `.styled(...)` calls keep working. These recipes
currently apply to buttons; other component parts and icon slots are
not part of this API yet.

![Radish screenshot of six button variants, a focus ring, three sizes and a disabled state](/radish/button-recipes.png)

```shell
carrot run packages/radish/examples/button_recipes.ct -- --capture buttons.png
carrot run packages/radish/examples/button_recipes.ct -- --capture buttons-dark.png --dark
```
