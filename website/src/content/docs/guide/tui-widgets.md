---
title: Terminal widgets
description: Render rich text, lists, and tables with the tui package.
---

The `tui` package renders widgets into a rectangular terminal buffer. Use
`Frame.render_widget` when drawing to a terminal. For an example or a test, create a
`Buffer` directly and inspect its contents with `plain()`.

```carrot
use tui.{Block, Buffer, Paragraph, Rect, Widget}

fn main() {
    let area = Rect.new(0, 0, 20, 3)
    let mut buffer = Buffer.empty(area)
    Paragraph.new("All tasks finished")
        .block(Block.bordered().title("Status"))
        .render(area, &mut buffer)
    println(buffer.plain())
}
```

## Format text and panels

A `Span` owns text and a style. Combine spans with
`Line.from_spans(List.from([...]))`, then build a `Text` with
`Text.from_lines(List.from([...]))`. Pass the result to `Paragraph.from_text`.
Set colors or modifiers on spans, lines, or the whole text. Use
`Line.alignment` to align one row and `Paragraph.alignment` to set the default.
A paragraph clips long lines by default. Call `wrap(Wrap { trim: true })` to
wrap on word boundaries and trim spaces at the edges of each row. Call
`scroll(rows)` to skip rows after wrapping. Pass a second argument, as in
`scroll(2, 4)`, to skip four display columns on each remaining row. If the
left edge cuts through a wide glyph, its visible half stays blank.

Use `paragraph.line_count(width)` to reserve enough rows at a given outer
width. It accounts for wrapping and returns zero for a width of zero.
`paragraph.line_width()` gives the width of the longest unwrapped line.
Both measurements include borders and padding and ignore scrolling.

Use `Block` for titled panels. Pick the border sides with `borders`, the glyphs
with `border_type`, and the space around the content with `padding`. Use
`Clear` to erase a rectangle before drawing an overlay and `Tabs` to lay out
labeled views on one row.

## Retain widget state

Keep a `ListState` or `TableState` between draws. Select an item or data row
with `state.select(Option.Some(index))`, using zero-based indices. Pass the
state to `Frame.render_stateful_widget`, or import `StatefulWidget` and call
`widget.render_stateful(area, &mut buffer, &mut state)` directly. The renderer
updates the offset to keep the selection visible.

Use `ListView.new(lines)` for single lines or `ListView.from_texts(items)` for
multiline items styled with `Text.style`. Enable `wrap(Wrap { trim: true })` to
remeasure at each width and `repeat_highlight_symbol(true)` to mark each selected
line. Blank items occupy one row. `len()`, `is_empty()` and the offset refer to
items, while scroll padding counts terminal rows.

`Table.new(rows, widths)` keeps fixed widths. For a resizable table, pass a
list of layout constraints to `Table.responsive(rows, rules)` and choose how
to distribute spare space with `flex`. For example, a `Constraint.Fill(1)`
column can take the space left by a `Constraint.Length(5)` status column.
`Row.from_texts(cells)` fits the tallest cell, including in pinned headers
and footers. Use `height` to clip or extend the content and `top_margin` or
`bottom_margin` to add blank rows outside the selection highlight.

To show how far a list or table has scrolled, render a `Scrollbar` on an edge.
Set its content length, viewport length, and position from the item count, visible
row count, and current offset.

Use `select_next`, `select_previous`, `select_first` and `select_last` to
navigate. A table can pin a footer and highlight the selected row, column
and cell independently. Use `select_cell(Option.Some((row, column)))` to set
both indices. Set `scroll_padding` to retain visible context around the
selection. A list can grow upward with `ListDirection.BottomToTop`.

For a popup, center a rectangle with `area.centered(width, height)`. Draw
`Shadow.new()`, `Clear.new()` and the dialog in that order. Use
`title_bottom` for a hint on the lower border. A borrowed paragraph or
block can be drawn repeatedly with `frame.render_widget_ref(&panel, area)`.
