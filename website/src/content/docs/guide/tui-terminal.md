---
title: Terminal input and events
description: Open a raw terminal session and handle keyboard, mouse, resize, and application events.
---

Open a `tui.Session` from an interactive terminal to switch to raw mode and
draw on the alternate screen. Use `write` for UTF-8 output, `move_to` for
zero-based cursor coordinates, and `size` to read the viewport's width and
height in cells. The session restores the console modes and leaves the
alternate screen when dropped. Keep one session open at a time. If setup
fails, the package rolls back the mode changes before returning the error.

## Returning to the prompt

An early return with `?` drops the session. On a Carrot panic, the runtime
restores the console before printing the diagnostic. This example deliberately
panics so you can check that the message appears on the main screen.

```carrot
use tui.Session

fn main(): Result<()> {
    let session = Session.open()?
    session.write("Temporary screen")?
    panic("back on the main screen")
}
```

Cleanup disables mouse, focus and paste reports, resets styling and shows
the cursor. With `Session.open_inline()` it restores the saved cursor position.
Forced termination, direct process exits and stack exhaustion can bypass
cleanup. A disconnected terminal may prevent restoration.

## Handling events

Pass the session to `Events<Message>.start(session, tick)` to read input on a
background task. Draw with `events.session()` and consume events with
`events.next()`. Set the tick interval to a positive `Duration` to redraw
periodically. Clone the handle from `events.sender()` to send application
messages from another task. The queue is bounded, so keep consuming events
while a producer is sending. When the application exits, call `shutdown()`
or let the event stream go out of scope. Both close the queue, join the input
task, and restore the terminal.

Raw mode delivers Ctrl-C as a key event. To exit on Ctrl-C or Escape, handle
both in the same branch of the event loop.

```carrot fragment
Event.Input(Input.Key(key)) => {
    if key.code == KeyCode.Escape || (key.modifiers.control && key.code == KeyCode.Char('c')) {
        break
    }
},
```

The event stream also reports mouse input, focus changes, viewport resizes,
and bracketed paste. Windows console hosts can supply clipboard text as
individual key records. A paste event requires the input protocol to supply
paste boundaries.

Run the [events example](https://github.com/RicardoMilos7/carrot/blob/main/packages/tui/examples/events.ct)
from the repository in a terminal.

```sh
carrot run packages/tui/examples/events.ct
```
