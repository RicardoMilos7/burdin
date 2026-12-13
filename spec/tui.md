# The tui official package (#270)

`use tui` loads the bundled package under the usual official-package resolution
and lockfile rules. The library is written in Carrot and uses the standard
library plus the host's terminal APIs.

## TUI1. Sessions and input (#318)

`Session.open()` requires terminal stdin and stdout. It saves console modes,
enables raw input, enters the alternate screen, hides the cursor and requests
mouse, focus and bracketed-paste reports. `open_inline()` saves the cursor on
the main screen instead. Dropping a session restores the saved modes and leaves
the alternate screen or restores the saved cursor. Ordinary error returns run
this cleanup. A session reserves the process-wide cleanup slot. A second open
fails while it is active. Failed setup rolls back the terminal changes.
The runtime invokes cleanup before reporting a Carrot panic (#1373).
Forced process termination can bypass it.

Unix uses termios, poll, read, write and TIOCGWINSZ. Windows uses console modes,
wide input records and output, and the visible console rectangle. Coordinates
are zero-based. The incremental decoder retains partial UTF-8 and escape
sequences across chunks. Bracketed paste contents are delivered literally.
Windows hosts can report unframed clipboard input as individual keys.

## TUI2. Buffers and frames (#319)

`Rect` is half-open. Cells store a glyph and a style. A two-column glyph owns a
continuation cell. Clearing or replacing either column clears the whole glyph.
Control characters cannot be emitted as raw commands through a text cell.
The width and style rules are in [BUFFER.md](../packages/tui/BUFFER.md).

Each draw resets the back buffer and cursor request. On completion the terminal
emits maximal adjacent changed runs per row, swaps buffers and increments the
frame count. An unchanged frame and cursor emit no bytes. The first draw, a
viewport change, explicit invalidation and recovery from output failure force a
full repaint. `try_draw` discards a failed render without swapping. `draw_on`
queries the current size before painting. `draw_with` supplies the completed
buffer, ANSI changes and cursor to a custom backend. Fixed viewports are
clipped to the screen. Inline viewports occupy the bottom rows, and
`insert_before` scrolls the region above them.

For manual rendering (#1377), `get_frame` resets the pending frame.
`flush` returns the pending update without committing it. `swap_buffers`
commits once. `flush_with` commits on successful presentation and invalidates
on failure, retaining the pending surface for retry. `apply_buffer` clips a
prebuilt surface in absolute coordinates and commits it. A cell marked
`DiffOption.Skip` is omitted even on repaint. Returning to normal forces
a write, as does `Force`. Both columns of a wide glyph share one policy.

`TestBackend` (#1378) stores styled cells, an optional visible cursor and
a bounded history of rows removed by upward scrolling at the screen origin.
The oldest row is evicted first. History is disabled by default.
Plain assertions include trailing spaces. Styled assertions compare rendered
colors and modifiers as well as glyphs.

## TUI3. Layout and widgets (#320)

A split returns one region per constraint, in order, even when some regions
are empty. Margins and spacing consume space first. Requests are allocated
in priority order (Min, Length, Percentage, Ratio, Max). Conflicting peers
share remaining space proportionally using cumulative floor rounding.
Adjacent requests in the same proportional class carry fractional cells
while the denominator stays constant. A zero denominator requests zero.
Positive fills share the rest by weight, rounding down each share against
the remaining space and weight. In their absence minima expand equally. Flex
places unused space at the end, start, both edges or between regions. Legacy
assigns it to the last region. This is a deterministic integer allocator.

The [layout rules](../packages/tui/LAYOUT.md) specify overlap, rectangular
iteration and FIFO caching (#1374–1375). A cache hit must return the same
regions as a fresh split. Capacity zero disables storage. Empty regions
break overlap. Rectangle positions are absolute and visit rows in order.

`Widget` receives a rectangle and a mutable buffer. `StatefulWidget<S>` also
receives application-owned state. Their reference variants borrow the widget.
The [widget guide](../packages/tui/WIDGETS.md) and [chart guide](../packages/tui/CHARTS.md)
describe the built-ins. Widgets paint in call order. Clear an overlay's area to
remove previous glyphs and styles before drawing its contents.

Panels, tabs, shadows and scrollbars use explicit glyph and style settings.
Lists and tables measure multiline content before applying selection and
scrolling (#1379–1382). See [navigation](../packages/tui/NAVIGATION.md).
Charts fit legends to the remaining plot. Canvas shapes share the built-in
coordinate transform. Calendar providers style visible dates (#1383–1386).
See [maps and calendars](../packages/tui/MAPS.md), [style composition](../packages/tui/STYLE.md)
and [Carrot branding and migration](../packages/tui/MIGRATION.md) (#1387–1388).

## TUI4. Event stream (#321)

`Events<M>` owns a session and a task. Input, size changes, optional timer ticks,
application messages and input errors share a bounded 128-entry channel.
Producers wait for capacity. A zero interval disables ticks. The input task
checks the viewport and input every 10 ms and resolves an ambiguous Escape
after 30 ms of inactivity. Shutdown closes the channel, wakes blocked senders,
joins the input task and releases the session. A failed send returns its message.

## TUI5. Backend operations (#1376)

[Backend capabilities](../packages/tui/OPERATIONS.md) distinguish unsupported
operations from transport errors. Scroll intervals are half-open, and counts
are clipped to the available rows. Unsupported queries return no value.
The event reader handles cursor reports without discarding unrelated input.

## Verification

Run `target/carrot_test_driver s3_tui` and repeat with `--release` for the
[public API cases](../tests/s3_tui/). Run
`target/carrot_test_driver check_tui` for the package and integration suite. The package source tests exercise TUI1–TUI4 in
debug and release. The public examples exercise implicit loading, lockfile
pinning, the [dashboard fixture](../tests/tui/dashboard.txt), exact ANSI changes
and redirected-stream errors. Unix pseudo-terminals additionally check raw
mode, resize, input, task messages, timer ticks, inline output and restoration.

The integration suite invokes [panic cleanup](../carrot_test_driver check_tui_panic) and
[native operations](../carrot_test_driver check_tui_operations) on supported hosts.
