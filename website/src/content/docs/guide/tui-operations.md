---
title: Terminal operations
description: Query the cursor and scroll a region while keeping event input intact.
---

A log viewer can scroll the lines between a header and footer. With six rows,
`Operation.ScrollUp(1, 5, 1)` moves rows 2 through 4 up one line, blanks row 4,
and leaves rows 0 and 5 untouched. The end row is exclusive.

This example runs in a terminal. The cursor query has a time limit so an
emulator that ignores the request cannot stall the application.

```carrot
use std.time.Duration
use tui.{Events, Operation, Session, native_operation, pixel_size}

fn main(): Result<()> {
    let mut events = Events<String>.start(Session.open()?, Option.None)
    let cursor = events.cursor_position(Duration.from_millis(150))?
    let pixels = pixel_size(events.session())
    let scrolled = native_operation(events.session(), Operation.ScrollUp(1, 5, 1))?
    events.shutdown()
    println("cursor {cursor:?}, pixels {pixels:?}, scrolled {scrolled}")
    Result.Ok(())
}
```

The event reader recognizes private DEC cursor replies and keeps keystrokes
and pasted text in the event stream. Cursor positions start at zero. A timeout
or unsupported query returns `None`. Pixel dimensions also return `None` when
the driver reports zero. Windows currently provides neither query. Use cell
dimensions from `session.size()` for portable layout.

Use `ScrollDown` to move content in the other direction, `InsertLines(row, count)`
to push lines down to the screen bottom, or `Clear(ClearType.CurrentLine)` to
erase the cursor line. Other inclusive clear modes are `BeforeCursor`,
`AfterCursor`, `LineStart` and `UntilNewLine`. Counts are clipped to fit.
Empty ranges do nothing.

Check `native_capabilities(session)` for driver support. Native writes assume
VT support and full-screen margins. Custom targets can implement
`AdvancedBackend` and pass requests to `apply_operation`. If it returns
`false`, redraw from application state. Call `terminal.invalidate()` before
the next frame whenever a direct operation may have changed the screen.
