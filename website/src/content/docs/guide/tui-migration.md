---
title: Port a Ratatui application
description: Move a list, its selection state, and the terminal draw loop to Burdin.
---

Start with one screen and a fixed terminal size. The standalone `tui` package
provides the widgets and native terminal support. You can compare the first
frame with your existing UI before opening a live session.

## Port a selected list

Ratatui’s `List` becomes `ListView`. In Burdin, `List` holds the data and
each `Line` represents an item. Keep `ListState` alive between draws so that
the selection and scroll offset survive rebuilding the widget.

```burdin
use tui.{Buffer, Line, ListState, ListView, Rect, StatefulWidget}

fn main() {
    let area = Rect.new(0, 0, 12, 2)
    let mut buffer = Buffer.empty(area)
    let mut state = ListState.new()
    state.select(Option.Some(1))
    let items = List.from([Line.raw("Build"), Line.raw("Test")])
    ListView.new(items).highlight_symbol("> ").render_stateful(area, &mut buffer, &mut state)
    println(buffer.plain())
}
```

The second row reads `> Test`. In a draw callback, use
`frame.render_stateful_widget(view, area, &mut state)`. Passing a widget by
value moves it unless it implements `Copy`. For reusable content, implement
`WidgetRef` or `StatefulWidgetRef` and call `render_widget_ref` or
`render_stateful_widget_ref` with a borrow.

## Connect the screen

| Ratatui concept | Burdin equivalent |
| --- | --- |
| Frame and layout | Split `frame.area()` with `Layout.vertical` or `Layout.horizontal` each draw. |
| Terminal draw loop | `Terminal.draw` returns ANSI changes. Use `draw_on` to send them to a live session. |
| Crossterm or Termion | `Session.open()` manages POSIX terminal modes on Linux and macOS and native console modes on Windows. Dropping the session restores them on ordinary exits. |
| Backend and TestBackend | `draw_with` accepts a mutable backend. Check `TestBackend.snapshot` for text and `changes` for redraws. |

See [terminal sessions](../tui-terminal/) for input and resize handling and
[building a screen](../tui/) for the frame callback.

## Try the branding gallery

Run `burdin run packages/tui/examples/gallery.bd` from the repository root.
It prints the original Burdin wordmark and robot as plain text. Use
`BurdinLogo.new()` for a 10 × 3 area or `BurdinMascot.new()` for 7 × 4.
Choose `compact()` explicitly for a one-row header, using three or five
columns respectively. Both clip to their rectangle. Use `style(Style.new().bold())`
to replace the default orange with the terminal’s own bold text color.
