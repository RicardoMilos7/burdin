# Declarative desktop UI (issue #271)

## UI1. Values and messages

A view returns an owned `Element<M>` value. A container consumes children, never
borrowed model data. A button or checkbox starts as an `Action`; supplying its
activation message with `.on_press(msg)` determines `M`. A leading `text("Count")`
can infer its message type from the next child. In a row of only passive labels,
spell out the first one as `text<Msg>("Count")` instead.
`Element<M>.group(..., items)` accepts a dynamic list. The component tree is
homogeneous in the application's message type, not in the widget kinds.

```carrot
use radish.{button, column, row, text}

enum Msg : Clone { Increment, Decrement }

fn main() {
    let count = 0
    let view = column([
        text("Count: {count}"),
        row([button("-").on_press(Msg.Decrement), button("+").on_press(Msg.Increment)]).spacing(8.0),
    ]).padding(16.0)
    assert_eq(view.children.len(), 2)
}
```

See `docs/packages/radish-design.md` for ownership, rejected models, and backend policy.

## UI2. Geometry

Layout uses logical pixels. A half-open rectangle includes its top and left edges.
Hit testing excludes right and bottom edges to give adjacent siblings an unambiguous
boundary. Empty intersections have zero extent. Device-pixel snapping rounds edges
independently, so an edge shared in logical space remains shared on fractional scales.

The package's `core_tests.ct` and runnable declaration examples exercise UI1 and
UI2 via `carrot test packages/radish`.

## UI3. Identity and lifecycle

A mounted view is a flat `Tree<M>`. Its root has index zero and is its own parent.
`Node.end` is exclusive; to visit direct children of `i`, start at `i + 1`,
then advance by `nodes[child].end` until reaching `nodes[i].end`. `Node.id` is a
stable token, not an array index. Zero represents no focused/captured/hovered node.

A keyed child matches an old sibling of the same kind and key. Without a key, the
sibling ordinal and kind must match. Changing a parent identity also replaces its
children. `try_rebuild` rejects duplicate non-empty sibling keys before touching
the live arena. `rebuild` treats them as a programmer error. `changes` is the
lifecycle journal for this commit: mounts, moves and updates are in preorder,
then removals child-first. Removed elements release their messages and owned state.

`memo(version)` promises that equal versions imply equal inputs **including**
activation messages. A matching version reuses the whole old span, even if the new
view provided no children. Changing any input requires a new version. Clean spans
keep measurement and layout caches; changed intrinsic inputs dirty ancestors.
Use `carrot bench packages/radish mount_and_reverse_10000_keyed_rows --release` for
a full mount and reversed-key rebuild, including view construction and layout.

## UI4. Layout

The viewport supplies the root's size. Descendants first measure bottom-up and
then receive logical rectangles top-down. A row or column accounts for insets and
gaps before distributing free space by grow weight, or shortages by shrink weight
times base length. Saturated min/max constraints free their remainder for peers.
Wrap flows into lines. A grid resolves fixed and auto columns before sharing the
balance among fractional tracks. Fractional tracks honor the greatest explicit
child minimum width in their column: tracks below that floor are frozen before the
remaining weighted balance is shared. Minimum overflow stays ordered and is
clipped by the parent. Auto tracks retain intrinsic sizing. A fixed track keeps
its declared extent; an oversized cell retains its minimum bounds but clips
paint and hit testing to that track. `layout_grid_min_tests.ct` covers these
rules, weighted/gapped and zero-weight tracks, RTL, and a many-column case.
A stack overlays children in paint order.
`.at(x, y)` removes a child from normal flow and positions it relative to the
parent's content box. `.mirrored()` reflects child x coordinates locally.

A width-sensitive positioned child resolves its automatic height for its final
requested and constrained width, just like a child in flow. Explicit heights
and min/max limits still apply. The containing box clips overflow, and an
absolute child's size does not contribute to its parent's normal-flow measure.
`layout_position_tests.ct` covers wraps, grids, columns, nested overlays,
constraints, pixels/hit testing, and unchanged bounded modal placement.

`scroll(child)` measures beyond the viewport, clips its content and retains
bounded offsets by ID. `resize` and `set_scale` do not require a new view.
`Tree.measured`, `Tree.arranged` and `Tree.memo_hits` expose actual work for
regression tests. Geometry tests use the deterministic embedded font.

## UI5. Elm program and input

Implement `App<M>` on a model. `Program<A,M>.new(model,w,h)` commits the initial
view immediately. `send` applies a message synchronously; `dispatch` first
routes synthetic enter and leave messages, then the physical event. `frame()`
drains up to 64 stream messages, renders at most one new view and returns whether
a backend should present. A host should call `advance(delta_ms)` with elapsed
monotonic milliseconds, use `next_delay_ms(idle_budget)` to bound its wait,
and only present at its next display opportunity. `after` and `every` return
cancellable tokens. Missed repeated timer intervals coalesce to one message.
`Effect.every_elapsed` keeps the same phase and shared timer budget, but reports
`FrameTime { now_ms, elapsed_ms, ticks }`. Elapsed time is measured from timer
installation or the previous delivery, while ticks counts the due periodic
intervals represented by this delivery. Replacing the scoped key resets both
the elapsed baseline and phase; named or scope cancellation retires the timer.
Use elapsed milliseconds for time-based animation rather than multiplying a
fixed increment by the number of handler calls.

`perform` starts a command and non-blockingly joins its task before delivering
the result. `subscribe` consumes a dedicated channel; close it to signal end of
stream. `cancel(token)` stops receiving and closes that channel, waking blocked
producers. It never interrupts arbitrary running user code. The channel bridge
requires `M: Send`; the model, view and callbacks remain on the UI thread.
`Derived<K,V>` compares an Eq key before recalculating a derived value.

A normal close request still runs the reducer and its effects. After
destruction, `Runner` and `WindowSet` deliver `CloseEvent.Destroyed`
for final model cleanup without submitting its returned effect. The stopped
window releases its pending timers and subscriptions. Already-started work
may finish, but its replies no longer update that window. See
`runner_teardown_tests.ct`.

Input coordinates use logical pixels. A positive wheel delta scrolls the viewport
right/down. Pointer capture belongs to the initial target until release, blur or
unmount. A click requires release over the same target without exceeding the
drag threshold. Double-click and drag events use the same clock in native and
headless loops. The frontmost clipped widget wins; a disabled control does not
let a click fall through to a sibling behind it. `pointer_children_only()`
excludes just that element from pointer targeting, including wheel and context
input. Descendants still take hits and can bubble to their parent. The search
never leaves the active modal, and painting, keyboard traversal and accessible
actions are independent of this flag. The default is false. `NoticeQueue.view`
opts in for its host, not for the cards. See `core_tests.ct` and `notices_tests.ct`.

Wheel events over disabled controls can still move a built-in scroll viewport
at an enabled ancestor. They neither invoke the disabled control's handler
nor scroll a viewport inside its disabled subtree. The nearest eligible
ancestor must remain within the active modal and propagation stops; disabled
menu and list rows still allow their in-scope menu or list to scroll. See
`disabled_wheel_tests.ct`.

When a wheel event moves a built-in viewport, an existing hover follows
the control now under the wheel coordinates. Leave precedes Enter, and the
new tooltip delay starts at that transition. A wheel at the scroll limit,
a model-consumed wheel, keyboard reveal and assistive scrolling do not
synthesize pointer transitions. See `wheel_hover_tests.ct`.

`on_event` can consume a signal with `Option.Some(message)`; `Option.None` allows
normal bubbling and defaults. `on_local_event` instead receives pointer positions
relative to the current node bounds plus a zero-origin allocation rectangle;
scroll deltas and non-pointer input are unchanged. Each ancestor receives its own
conversion of the original event, and captured drags may be outside the rectangle.
Legacy `on_event`/`Widget.event` stay in window coordinates; `custom_local` opts a
widget into `Widget.event_local`. See `render_canvas_tests.ct`.
`stop_bubbling` limits the ancestor walk. Tab cycles through enabled focusable
nodes, Shift+Tab reverses, and a focus scope bounds the cycle. Buttons support
Enter, Space and explicit shortcut chords. Sliders map pointer and key changes
through `on_change`. Accessible actions use the same `Tree.focus(id)` and
`Tree.activate(id)` paths as ordinary controls.

On a viewport resize, ordinary `scroll` ancestors reveal the same focused
control if a previously nonempty clip becomes empty. A partial clip does
not trigger a correction. Neither does a zero-sized viewport, moved focus
or a target that was already hidden before resizing. The walk stops at
the active modal and at model-owned lists, trees and tables. Modal menus
retain their command-specific reveal behavior. See `resize_focus_tests.ct`.

An explicit focus request, including Tab, Shift+Tab or assistive Focus that
cycles to the current ID, also reveals a fully hidden control through the
same ordinary scroll ancestors. If a wider editable field remains visible
but its shaped caret is entirely clipped horizontally, explicit refocus can
pan it horizontally without changing vertical browsing. Passive scrolling,
resizing a partially visible control and already-visible carets do not trigger
that adjustment. Refocus neither blurs the control nor resets selection or IME
composition. During preedit, Tab still belongs to the input method, not focus
traversal. See `refocus_tests.ct` and `caret_refocus_tests.ct`.

## UI6. Text fields

`text_input<Msg>(value.as_str(), "Name").on_input(|s| Msg.Edit(s))` binds a
single-line field to model text. `text_area` preserves line endings and wraps
to the available width. Give repeated fields sibling keys; their selection,
composition and history follow that identity, not a row number. Replacing the
model text from outside the widget resets the editor to the replacement.
`.validate(|s| ...)` runs before committing an edit. A rejected edit changes
neither value nor undo history. `.password()` masks paint and the mounted label
and refuses copy and cut. The model still owns sensitive text; do not log it.
`text<Msg>("Read me").allow_selection()` opts a label into selection and copy.

`text<Msg>(label).ellipsize()` opts a nonselectable plain label into a
single-line preview. Layout and paint shape at most the first 4096 bytes
of source, stopping before a split grapheme or hard line break. When the
preview is shortened, the shaped logical suffix U+2026 appears at the
visual trailing edge. Width is checked at the active font and device scale.
If the mark cannot fit, no partial glyph is drawn. The original label,
accessible name and live text stay intact. The default is off. Rich text,
editors, selectable and secret content are unaffected. Regressions and the
CPU/GPU reference are in `text_overflow_tests.ct`.

The editor stores byte offsets at extended grapheme boundaries. A binary-searched
line index supports jumps in long documents. Text edits record only replacement
deltas and prior selections, keeping at most 256 records and a soft 4 MiB limit
(the most recent operation remains undoable). Ctrl/Command+A/C/X/V/Z/Y and
Shift+Command+Z use the same path in headless and desktop operation. Hosts import
clipboard contents into `tree.clipboard` before paste, and export only when
`tree.clipboard_changed` has been set by a successful cut or copy.

`Runner` and attached `WindowSet` panes read fresh clipboard text on explicit
Ctrl/Command+V in a live, enabled, in-scope, writable editor, even if scrolling
has hidden its caret. Paste does not move the scroll position. During preedit,
the input method owns the key and the host does not read clipboard text. A
read error skips only that paste instead of inserting an older value or
ending the event loop. Headless tests can still supply `tree.clipboard`
directly. See `desktop_paste_tests.ct`.

`Input.Preedit` changes the inline composition and candidate anchor without
sending a model message. `Input.Text` commits. `Tree.ime_rect()` returns the
clipped logical caret for the focused editable widget. When an ordinary
scroll view reveals a wider writable field, it retains normal horizontal
alignment if the shaped caret fits. Otherwise it pans to keep the insertion
point in view. This does not pin focus during wheel browsing. See
`caret_reveal_tests.ct`.

`editor.viewport(area, font_size)` returns only visible rows, selection boxes,
composition underlines and the caret. Wrapping prefers Unicode line opportunities, falling back to
graphemes where a word exceeds the available width. A logical line with a
right-to-left base direction reverses hit testing and visual arrow movement.

Run `carrot test packages/radish editor_tests` for field, IME, validation, password,
selection and document-size regressions. `carrot bench packages/radish
edit_and_undo_middle_of_1_mib --release` includes creating and indexing 1 MiB
and ten complete insertion/undo pairs at the document midpoint.

## UI7. Deterministic interaction

`Driver<A,M>.new(model, width, height)` constructs a headless Radish session.
Its source-compatible defaults are scale 1, logical dimensions, the embedded
font and the light theme. `Driver.with_options(model, width, height, options)`
applies `DriverOptions` before consuming the first frame (#1733). Options set
`scale`, `system_fonts`, `theme`, and `physical_pixels`; the latter divides input
width/height by scale. Bounds, hit testing and `Driver.resize` stay in logical
units, while screenshot dimensions are `ceil(logical size * scale)`. Invalid
scales use 1. `DriverOptions.desktop(scale, theme)` requests system fonts and an
explicit desktop palette, without querying a display or changing the default
profile. Layout/editors and renderer share the same font-selection flag, and
the tree takes the palette's reduced-motion preference. Native fonts may fall
back when the optional provider is unavailable, so portable pixel goldens should
use the embedded profile. Native window and font-provider verification remains
separate from these synthetic configuration tests.
There is no native window or OS message queue. `find_text`, `find_role` and
`find_key` return stable IDs; `bounds(id)` and `semantics().get(id)` observe the
current frame rather than retaining stale geometry. Use `click(key)` or
`click_id(id)`, `hover(key)`, `drag(x,y,end_x,end_y)`, `focus(key)`,
`press(key, modifiers)`, `type_text(text)` and `scroll(key,dx,dy)` to run actual
input routing, including capture and focus. `advance(milliseconds)` drives the
same clock as the desktop host. The public `program` and `renderer` permit
model assertions and image registration before a screenshot.

For a concrete fixture run `carrot test packages/radish "headless driver"`. Its
counter verifies role lookup, keyed clicks, disabled controls, keyboard input,
focus, a timed message and a zero-size viewport.

## UI8. Compound widgets

Radish widgets are view values. `radio_group` consumes label/message choices.
`tabs(index, [tab(title, msg, body), ...])` takes already constructed bodies
and mounts only one. For dynamic header metadata, `keyed_tabs` accepts
owned `TabHeader` values with stable IDs independent of titles. It rejects
empty or duplicate IDs before calling the single body builder. Only a
present selected ID builds a body; `None` or an absent ID leaves all headers
unselected until the model chooses another page. Header IDs retain focus
across rename and reorder. A selected body's retained state is scoped by
its tab ID: a new selection cannot inherit the previous body's local
editor state. Both APIs use the tab list and selected-tab roles. State
and work that must survive switching tabs belong in the model.

`split(name, ratio, a, b)` lays out resizable panes with a draggable handle
and honors compatible min/max
constraints. Set `.vertical()` to stack the panes. Attach `.on_change` to feed
the normalized ratio back into the model. Arrow keys, Home and End work when
the handle is focused.

`rich_text<Msg, 2>([Span.new("Hello "), Span.new("world").underlined()])`
keeps one accessible and selectable plain-text label. Each span supports
color, highlight, underline and strike. `.padding()`, `.border()` and
`.background()` can decorate any container. `Fit.Contain`, `Fit.Cover`,
`Fit.Native` and `Fit.Fill` select the destination rectangle of registered
images. A cover image is clipped at the widget boundary.

To show a dialog, mount `dialog(title, body, dismiss_message)` last in a
center-aligned stack. For a context menu, map `Input.ContextMenu(x,y)` to
model state and mount `context_menu(x,y,items,dismiss_message)` there instead.
Only the top modal subtree accepts input. Wheel gestures can pass from an
inner scroller at its edge to an enclosing one, up to and including the
active modal. They never scroll an ancestor behind a dialog or menu, even
when all its content fits (`modal_wheel_tests.ct`, `menu_overflow_tests.ct`).
After any IME preedit is handled, Escape goes to the focused control within
the active modal. An unconsumed Escape falls back to the modal's dismissal
policy, without routing the same key twice. Outside presses also respect that
policy. Unmount restores the preceding focus if the widget still exists.
See `modal_escape_tests.ct` and `popover_tests.ct`.

A `ComboBox.view` keeps a thirty-logical-pixel trigger in flow and mounts
its open option menu as an anchored, window-clamped popover. Its search
header stays outside the option scroller. Only selection commits a candidate;
Escape or outside press closes and restores the trigger. Tab and Shift+Tab
close and continue form traversal, explicit valid focus changes keep their
destination, and window blur clears focus. An outside press is consumed.
`Popover.local` scopes an anchor key to the panel's immediate parent, and
`PopoverDismiss.Transient` additionally retires on focus departure or a hidden
anchor. Other dismissal policies keep their existing behavior. Synthesized
dismissals drain through bounded ordinary Program/WindowSet frame turns.
See `combo_overlay_tests.ct` and `data_combo_tests.ct`.

`.autofocus()` requests focus on mount or a false-to-true edge. A `.tooltip(text)`
appears at the end of `tree.tooltip_delay` milliseconds of uninterrupted
hover, without keeping the window awake while idle.

Visual rows use the same complete shaped-run caret maps as the font package.
Mixed-direction selections can produce several disjoint highlights. Hit testing
maps visual x back to a source grapheme, not to the width of a separately shaped
prefix. Soft-wrapped fields use visual rows for Up/Down, Home/End and wheel
scrolling. Scrolling does not modify the selection; editing and explicit keyboard
movement reveal the caret. A pointer press resolves against the pre-focus
viewport, so a first click on a long field does not jump to the old caret.

## UI9. Deferred views and lifecycle observation

`Element<M>.new(Kind.Column).lazy_children(version, || rows)` invokes the
owned builder only on mount or revision change. Use `Derived.revisions` for
a revision that advances only when an Eq input changes. Supplying the same
revision promises the same view **and messages**. The builder replaces eager
children; keep it side-effect free. An equal root revision avoids allocating,
reconciling, measuring or arranging an arena, but does not erase outstanding
input or animation damage.

`tree.observe(|change| ...)` receives committed mount, update, move and unmount
records. A rejected duplicate-key view publishes no callbacks, including when
the duplicate came from a deferred builder. The old arena and its editor state
remain alive during unmount callbacks; resources are released on return.
