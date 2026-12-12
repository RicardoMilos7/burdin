# Direct terminal operations

Use `native_operation(session, operation)` for a raw session or
`apply_operation(&mut backend, operation)` for an `AdvancedBackend`.
Both return `Result<bool, TerminalError>`. A successful empty operation returns
`true`. A backend that lacks the requested capability returns `false` without
executing the request. Propagate I/O errors. Keep application state authoritative
and call `terminal.invalidate()` before drawing again after a direct write, an
unsupported operation, or an interrupted write.

Rows start at zero. Counts are clipped to the remaining rows. Zero counts,
reversed ranges and regions below the viewport do nothing.

| Request | Effect |
| --- | --- |
| `Clear(kind)` | Erase through the cursor inclusively. Use `BeforeCursor` or `AfterCursor` for the screen, `LineStart` or `UntilNewLine` for part of a line, and `CurrentLine` for the whole line. |
| `InsertLines(row, count)` | Insert blank rows and push existing lines down, discarding overflow. |
| `ScrollUp(top, end, count)` | Move rows in `[top, end)` up and blank the bottom of the region. |
| `ScrollDown(top, end, count)` | Move rows in the same range down and blank its top. |

Native operations assume a VT terminal with full-screen margins. They preserve
the cursor and restore full-screen margins after a regional scroll. A one-row
scroll erases just that row. `native_capabilities(session)` describes what the
driver can request. VT writes have no acknowledgement from the emulator.

On Unix, `pixel_size(session)` reads the driver's whole-window pixel dimensions.
Missing or zero dimensions yield `None`. Use `session.size()` for cell dimensions.
On Windows pixels and cursor queries are unavailable through this API.

Use `events.cursor_position(timeout)` while the event reader owns the session.
It requests a private DEC report so modified F3 remains a key. The reader keeps
keys, mouse events and bracketed paste on the ordinary queue. The result is a
zero-based `Position` or `None` if unsupported or timed out. A terminal that only
implements standard CPR may ignore this request. A full event queue can delay
the reader until the timeout. Resume draining events before retrying. DEC reports
have no request IDs, so a late reply can overlap a retry.

The separate `AdvancedBackend` interface leaves basic `Backend` implementations
unchanged. Provide cell dimensions via `operation_size`, advertise only operations
you support, and return `None` for unavailable pixel or cursor queries. The
dispatcher checks capabilities and clips requests before calling `execute`.
See [the recording example](examples/operations.ct).
