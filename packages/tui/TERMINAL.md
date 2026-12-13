# Terminal sessions and events

Open one `Session` per terminal. `Session.open()` takes over standard input and
output, enters raw mode, switches to the alternate screen, hides the cursor, and
requests mouse, focus, and bracketed paste reports. Redirected streams return
`TerminalError.NotTerminal`. Treat the session as the terminal's sole input
reader and output writer while it is active.

- `write(text)` sends UTF-8 text or ANSI control sequences immediately.
- `move_to(x, y)`, `clear()`, and `show_cursor(visible)` control the viewport.
- `size()` reads the visible width and height in cells. Both fields are `usize`.
  A failed size query returns zeroes.
- Dropping the session disables reporting, resets ANSI styling, leaves the
  alternate screen, shows the cursor, and restores the saved console modes.
  Carrot runs destructors on ordinary scope exits, including a return with `?`.
  If setup fails, the session rolls back the changes before returning the error.
  A second open while a session is active returns `TerminalError.Mode`.

## Panic recovery

The Carrot runtime calls the same cleanup before printing a panic. It consumes
the saved modes once, even if an earlier return already dropped the session.
Inline sessions restore the saved cursor position instead of switching screens.
Try this intentional panic from a terminal with the standalone `tui` package.

```carrot
use tui.Session

fn main(): Result<()> {
    let session = Session.open()?
    session.write("Temporary screen")?
    panic("back on the main screen")
}
```

The diagnostic should remain visible at the prompt. Recovery assumes the
usual initial state of a visible cursor and disabled input reporting. It is
best effort if the console disconnects or refuses output. Forced termination,
direct process exits, fatal signals and stack exhaustion can bypass cleanup.

For a native Windows check, run `target/carrot_test_driver check_tui_panic --console`
in an interactive Windows Terminal with a rebuilt driver. Keep stdin, stdout
and stderr attached. The script compares both `GetConsoleMode` values before
and after normal exit, early return and intentional panics in both profiles.
Check that the panic text remains visible, the cursor reappears, and typing
and mouse selection work at the prompt.

## Event streams

Use `Events<Message>.start(session, tick)` to read input from a background task.
It owns the session and lets drawing code borrow it through `session()`. The
event task checks for input and size changes every 10 milliseconds. Pass
`Option.None` to skip ticks, or `Option.Some(Duration.from_millis(250))` for
a periodic wakeup. Delayed ticks are coalesced.

Call `next()` to wait for an input event, resize, tick, application message,
or input error. A mouse event uses zero-based coordinates, like `move_to`.
The parser recognizes UTF-8 keys, common function and navigation keys, CSI
modifiers, SGR mouse reports, bracketed paste, and focus changes. In raw mode
Ctrl-C reaches the app as a key. On ANSI terminals a lone Escape resolves after
30 milliseconds so the decoder can recognize split escape sequences.

Give another task a handle from `sender()` to let it call `send(message)`.
The 128-entry queue applies backpressure to producers. Drive the consumer
while producers are running. `shutdown()` or scope exit closes the queue,
wakes blocked senders, joins the input task, and restores the terminal.
A sender whose message could not be queued receives the original message back.

Linux and macOS use POSIX terminal modes and ANSI input. Windows uses console
modes, Unicode console output, and native input records. It handles keyboard,
mouse, focus, and viewport changes. The Windows console can deliver clipboard
text as individual key records, since those records carry no paste boundaries.
`Input.Paste` is emitted when the input protocol supplies bracketed paste
markers.

Run the example in a terminal:

```sh
carrot run packages/tui/examples/events.ct
```

[events.ct](examples/events.ct) demonstrates Ctrl-C and Escape handling, drawing,
timer ticks, resize events, and messages from a separate task.
