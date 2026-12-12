---
title: Split and overlap terminal panels
description: Resolve competing constraints, walk rectangle cells and reuse nested terminal layouts.
---

A split keeps one rectangle per constraint, even when the terminal shrinks
to a single cell. Use a minimum for essential controls and a fill for the
pane that can disappear first.

## Share a border

Two four-column panes fit in seven columns when they share one column.
The second pane starts at absolute column 7. Draw it last to replace cells
in the shared column.

```carrot
use tui.{Constraint, Layout, LayoutCache, Rect}

fn main() {
    let area = Rect.new(4, 2, 7, 3)
    let pair = Layout.horizontal([Constraint.Length(4), Constraint.Length(4)]).overlap(1)
    let mut cache = LayoutCache.new(8)
    let panes = cache.split(&pair, area)
    assert(panes[1].x == 7)
    for point in panes[1].positions() {
        assert(area.contains(point))
    }
}
```

The last call to `spacing` or `overlap` wins. Overlap stops at the smaller
pane, and an empty pane breaks the overlap. `split_with_spacers` includes
both edges and reports a zero-size gap at the preceding pane's end for
shared cells. Split a pane vertically to nest rows inside a column.

Use `rows()` for horizontal strips from top to bottom and `columns()` for
vertical strips from left to right. `positions()` visits absolute coordinates
left to right, then down a row. Empty rectangles yield nothing.

## Fit a narrow screen

Margins and gaps come out first. Minima take precedence over lengths, then
percentages, then ratios. Percentages and ratios use the whole usable span.
Maxima grow toward their limits from spare space. Positive fills divide
what remains by weight. Without them, minima share the surplus.

Competing requests of the same kind shrink proportionally. Cumulative
boundaries round down, so two lengths of six in seven cells get three and
four. Fractions with the same denominator carry their remainder within
each class. Two 50% panes in 13 cells get six and seven.

Use `Flex.Start`, `End` or `Center` to position the group. `SpaceBetween`
puts surplus between panes, `SpaceEvenly` includes equal edge shares and
`SpaceAround` gives edges half shares. `Legacy` extends the last pane.

## Reuse a layout

Keep the cache across frames. Each rectangle and layout option participates
in the key, so resizing needs no invalidation. The oldest inserted entry
leaves when the cache fills. Inspect `len()` and `capacity()` to check the
bound. Use capacity zero or call `pair.split(area)` directly when dimensions
change on every draw.
