# TUI navigation

Keep the widget state between draws. Handle an input event by updating that state, then call
`render_stateful(area, &mut buffer, &mut state)` with freshly constructed widget data. Read
`state.offset` after rendering to get the first visible item or data row. Set it directly or
initialize it with `with_offset`. With a selection, the widget adjusts the offset to keep
that selection in view.

## Lists

Use `ListView.new(lines)` for one line per item or `ListView.from_texts(items)` for
a `List<Text>`. Apply `Text.style` to individual items. Each occupies at least one
terminal row, even when empty. With `wrap(Wrap { trim: true })`, wrapping uses the
space left after the block and marker. `len()` and `is_empty()` count items before
wrapping. Use `repeat_highlight_symbol(true)` to mark every selected line.

The first line of an oversized item stays visible when selected. Bottom-to-top
lists reverse item placement while keeping lines within each item in reading order.
Offsets count items and padding counts terminal rows.

- `select_first`, `select_last`, `select_next`, and `select_previous` move the selection in
  item order. With no selection, next starts at the first item and previous at the last.
  `scroll_down_by` and `scroll_up_by` move the selection by a given number of items.
- Selection indices are zero-based. Rendering clamps an out-of-range selection to the last
  item and clears the selection when the list is empty. `select(Option.None)` clears the
  selection and keeps the offset for browsing.
- `ListDirection.TopToBottom` starts at the top. `ListDirection.BottomToTop` starts at
  the bottom, including when the list is shorter than its area. Index order stays the same.
- `scroll_padding(rows)` keeps context on both sides of the selected item when space and
  nearby items allow. In a short viewport the padding is capped at half the space left after
  the selected item.
- `highlight_spacing(HighlightSpacing.Always)` reserves the width of `highlight_symbol` on
  every row and is the list default. `WhenSelected` reserves it while an item is selected.
  `Never` hides the marker and still applies the selection style.

## Tables

Construct the state with `TableState.new()`. If you initialize it with a struct literal,
include `selected_column: Option.None` for row-only navigation.

Use `Table.new(rows, widths)` for fixed widths or `Table.responsive(rows, rules)`
with a `List<Constraint>` and optional `flex(Flex.Center)`. The layout uses the space
left after reserving the marker and applies column spacing once across all rows.
`Row.from_texts(cells)` measures the tallest cell. `height(n)` sets the content
height (at least one row), clipping extra lines. `top_margin(n)` and
`bottom_margin(n)` add blank rows outside the highlight.

- Tables share the row navigation and padding methods. Header and footer reserve
  their measured heights including margins, with the header taking priority.
- Select a column with `select_column`, the first/last/next/previous column helpers, or
  `scroll_left_by` and `scroll_right_by`. Column selection uses the configured column widths
  and rendering clamps it to those columns. Columns are clipped to the available width.
- `select_cell(Option.Some((row, column)))` selects both axes. `selected_cell()` returns their
  intersection, and `select_cell(Option.None)` clears both selections.
- The row highlight patches the row style, then the line and span styles apply as usual.
  The column highlight patches each visible data cell in the selected column, including
  blank cells. The cell highlight patches the intersection last. `highlight_style` is an
  alias for `row_highlight_style`.
- `highlight_symbol` marks the selected data row. The header and footer align with the data
  columns. The table defaults to `HighlightSpacing.WhenSelected`.

## Scrollbars

`next` and `prev` move one unit. `scroll(ScrollDirection.Forward)` and
`scroll(ScrollDirection.Backward)` do the same, and `first` and `last` jump to either end.
For a nonempty viewport the last position is `content_length.saturating_sub(viewport_length)`.
Use matching units for content length, viewport length, and position. For a scrollbar that
tracks a list or table, copy the widget's rendered offset into `position`.

The [navigation example](examples/navigation.bd) renders a bottom-up list, a table with
independent row and column selections, and a scrollbar into a buffer.

The [resize example](examples/responsive.bd) renders the same views at two widths.
