# Unsaved documents in Radish

Closing a window normally ends its event loop immediately. Opt into a
`CloseGuard` when the application needs a decision or a confirmed save first.
The window remains live during the prompt and the write. The prompt is a
Radish view, not a blocking native message box.

See the [field-note editor](../packages/radish/examples/unsaved_note.ct).
It writes a new text file only when the user chooses **Save**. It never
overwrites an existing note.

![Field Notes with unsaved edits and a focused Cancel button](../website/public/radish/unsaved-note.png)

```sh
carrot run packages/radish/examples/unsaved_note.ct
carrot test packages/radish/examples/unsaved_note.ct
# Render the real view headlessly, without creating a note:
carrot run packages/radish/examples/unsaved_note.ct -- note.png
```

## Wiring a single window

1. Store `CloseGuard.new()` and `ClosePrompt.new()` alongside the document.
   Use `CloseGuard.new(true)` for an initially dirty draft. Call
   `guard.set_dirty()` on **every** edit, including edits during a save.
   Use `guard.set_dirty(false)` only after committing the current revision.
2. Add `Close(CloseEvent)` to the application message enum. Register
   `runner.on_close(|model| model.guard, Msg.Close)` before `runner.run()`.
   Use `runner.request_close()` for menu commands and other user requests.
3. In the `Msg.Close(event)` branch of `update_effect`, call
   `guard.update(event)`. A returned ticket means **start one save now**.
   Capture the ticket and an owned document snapshot in `Effect.perform`.
   Return `Msg.Close(CloseEvent.Saved(ticket))` only after the write succeeds.
   Send `Failed(ticket)` for a failed write. If the failure carries extra
   data, check the active ticket and `ClosePhase.Saving` before displaying it.
4. On every render, wrap the content with
   `prompt.view<Msg>(&guard, content, "File name", width, Msg.Close)`.
   The stable outer stack lets a cancelled dialog return focus to the
   editor. Change the public strings on `ClosePrompt` for localized labels. Adjust
   `backdrop`, `cancel_style`, `discard_style` and `save_style` for your theme.
   Cancel is initially focused. Escape cancels. During a save, the dialog
   announces progress and hides Save and Discard. Failure keeps the draft
   open with a fresh ticket for retry.

For a fully custom prompt, use `guard.phase()` and `guard.ticket()`. A
headless reducer needs neither a desktop nor a file:

```carrot
use radish.{CloseEvent, CloseGuard, ClosePhase}

fn main() {
    let mut guard = CloseGuard.new(true)
    let _ = guard.update(CloseEvent.request(1, 1))
    let ticket = guard.ticket().unwrap()
    let write = guard.update(CloseEvent.Save(ticket)).unwrap()
    assert(guard.update(CloseEvent.Save(ticket)).is_none())
    let _ = guard.update(CloseEvent.Failed(write))
    assert_eq(guard.phase(), ClosePhase.Failed)
    let retry = guard.ticket().unwrap()
    let _ = guard.update(CloseEvent.Cancel(retry))
    assert(guard.dirty())
}
```

## Several windows and custom event loops

Keep one guard per live document. In a `WindowSet`, install
`windows.on_close(|model, key| model.guard_for(key), Msg.Close)`.
Return the guard value for that key, not a shared global guard. Route the
event to the corresponding document in `WindowApp.update_effect`. As in a
single window, return an `Effect.perform` containing the owned snapshot and
ticket when the guard requests a save. The [window's effect queue](radish-windows.md)
routes the result back to the originating window, even if another document
has focus. Destroying a window drops its pending replies, not the write itself.

Existing synchronous models can use `WindowApp.update` and return external
save replies on the UI thread with `windows.send(ticket.key, message)`.
Keep the ticket in these messages: a bare key can refer to a new window.
The next `frame` or `step` releases accepted windows. When reopening a
reused key, install a fresh guard in `init_effect`. The host's serial counter
spans openings.

`windows.request_close(key)` respects the guard and a blocking modal.
`windows.request_quit()` requests the independent windows together and
resolves a modal chain from child to parent. Cancelling a child cancels its
owner's pending quit. `windows.close(key)` **forces** removal, including any
modal descendants. It is not the menu's Close action.

`Runner` and `WindowSet` use `next_signal()` internally. Custom hosts should use
`WindowInput.translate_signal` or `next_signal` and forward `DesktopSignal` to
`handle_signal`. The compatibility path (`translate`, `next_event`) folds
destruction into `DesktopAction.Close`; that is only suitable when every close
is immediate. A native `Destroyed` signal is never vetoable. The final
`CloseEvent.Destroyed(key)` is a cleanup notification, not another save prompt.

## Guarantees and limits

- Repeated requests coalesce. Only the active ticket can decide a prompt
  or finish a save. Retrying, cancelling and reopening invalidate old replies.
- A newer edit while saving needs another decision, even if the old snapshot
  saved successfully.
- Cancel suppresses the old reply; it does **not** undo a write already in
  progress. Use ordered or versioned writes if your storage permits replacement.
- Process termination, power loss and an OS that already destroyed the
  window cannot be intercepted. Use autosave or recovery storage separately.
