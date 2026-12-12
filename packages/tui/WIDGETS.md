# TUI widgets

Widgets write to a `Buffer` in terminal coordinates. Give each widget a `Rect` and call
`render(area, &mut buffer)`, or pass the widget and rectangle to `Frame.render_widget`.
A buffer can be inspected with `plain()` or `cell(x, y)`, which makes a view testable without a terminal.

Import `Widget` for direct rendering and `StatefulWidget` for direct stateful rendering.

## Rich text

- `Span.raw(str)` owns a string. `Span.styled(str, style)` adds style to that run.
- `Line.raw(str)` creates a single span. `Line.from_spans(List.from([...]))` combines runs.
  Call `style` to style a line and `alignment` to override the surrounding text alignment.
- `Text.raw(str)` splits newlines, preserving blank lines. `Text.from_lines(List.from([...]))`
  keeps the styles and alignment of existing lines.
- Line and text widths count terminal columns. A glyph that would extend past the right edge is clipped whole.

## Widgets

| Widget | Use |
| --- | --- |
| `Block` | `Block.bordered().title("Status")` draws a box. `title_line` accepts a styled line, `borders` picks sides, `border_type` changes the glyphs, and `padding` adds space around the content. Use `inner(area)` to retrieve its rectangle. |
| `Paragraph` | Use `new(str)` for plain text and `from_text(Text)` for rich text. Add a `block`, set the default `alignment`, enable word wrapping with `wrap(Wrap { trim: true })`, or skip rendered rows and display columns with `scroll(rows, columns)`. Columns default to zero. Use `line_count(width)` and `line_width()` for the full height and unwrapped width including the block and padding. |
| `Clear` | `Clear.new()` fills its rectangle with spaces and restores the default style. Use it before rendering an overlay. |
| `Tabs` | Supply a list of labels, choose a zero-based tab with `select(index)`, and customize the divider and highlight. |
| `ListView` | Supply one `Line` per item. Set the highlight style or marker with `highlight_style` and `highlight_symbol`. |
| `Table` | Supply rows and their column widths in terminal columns. Each `Row` holds a list of single-line cells. `header(row)` pins a header above the scrollable data rows. |
| `Scrollbar` | Pick a `ScrollbarOrientation` edge. The thumb represents the visible fraction of the content. |

## Panels and overlays

`Block` accepts multiple top and bottom titles, custom `BorderSet` glyphs and
`merge_borders(true)` for joining recognized box-drawing edges. Attach a `Shadow`
to a block, or draw it separately before `Clear` and the overlay. Set its direction,
offset, style, or shade; `render_with` supplies a custom paint callback.

`Tabs` supports styled labels, selection, a divider, and left and right padding.
Scrollbar symbols and styles can be customized individually or with
`ScrollbarSymbols`; the default has no end caps.

## Selection and scrolling

Keep `ListState` or `TableState` in application state between draws. Call
`state.select(Option.Some(index))` to select an item or data row, or pass `Option.None`
to clear the selection. Rebuild the widget each frame and call
`render_stateful(area, &mut buffer, &mut state)` or `Frame.render_stateful_widget`.
Rendering adjusts `state.offset` to keep a valid selection visible. Data row zero
is the first row below a table header.

A `ScrollbarState` holds `content_length`, `viewport_length`, and `position` in
the same units. To mirror a list or table, use its item count, visible row count,
and current offset. Render the scrollbar after its associated widget.

## Examples

Run these commands from the repository root. Each example prints a buffer and can run in CI.

```sh
carrot run packages/tui/examples/rich_text.ct
carrot run packages/tui/examples/selectable_list.ct
carrot run packages/tui/examples/table_scrollbar.ct
carrot run packages/tui/examples/panels.ct
```
