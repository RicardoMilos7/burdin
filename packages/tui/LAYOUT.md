# Layout and rectangle traversal

Run `burdin run packages/tui/examples/layout.bd` from the repository root.
The example paints two nested panels over a third. The last writer owns
the shared cells. All coordinates include the parent origin.

## Resolving competing requests

Margins come out first. Positive spacing is capped at the largest uniform
gap that fits. Every track keeps its index, even on a zero-width terminal.

Like [Ratatui's constraints](https://docs.rs/ratatui/0.30.2/ratatui/layout/enum.Constraint.html),
a minimum takes precedence over a length, and a percentage takes precedence
over a ratio. A maximum is a ceiling. It reserves no minimum, so a length
of 8 beside a maximum of 6 in 10 cells gets 8 and 2. Burdin uses these
integer rules for ties and spare space.

1. Reserve minima, lengths, percentages, then ratios. Grow maxima toward
   their limits next. Each request is capped at the usable span. Percentages
   and ratios use that whole span. A zero denominator requests zero.
2. Within each proportional class carry the fractional remainder forward
   until the denominator changes. Two halves of 13 get 6 and 7. When a
   class exceeds the remaining budget, scale its requests together, rounding
   cumulative boundaries down. Equal lengths of 6 in 7 cells get 3 and 4.
3. Divide leftover cells among positive fills. Each gets the floor of its
   fraction of the remaining budget, then its weight leaves the pool.
   Without positive fills, minima share the surplus with equal weights.
4. Start leaves slack after the panes, End before them, Center puts half
   before them rounded down. SpaceBetween divides slack between panes
   (a single pane stays at the start), SpaceEvenly includes both edges,
   and SpaceAround gives the edges half shares. Offsets round down.
   Legacy stretches the last pane to the edge, even past a maximum.

## Shared cells

The last call to `spacing(n)` or `overlap(n)` wins. Overlap adds room
for each shared boundary, capped by both neighbours' possible sizes.
Minima and positive fills can stretch to the full span. Fractional limits
round down for this estimate. Placement subtracts at most the smaller
actual size and clips at the far edge. Empty panes break overlap. Flex
can move panes apart. `split_with_spacers` returns the leading space,
one per boundary and the trailing space. An overlap yields an empty
spacer at the previous pane's end.

`Rect.rows()` and `columns()` yield one-cell-thick rectangles from top
to bottom and left to right. `positions()` yields absolute positions
left to right within each row. All three are lazy and empty if either
dimension is zero.

## Measuring the cache

Keep a `LayoutCache.new(capacity)` across draws. `cache.split(&layout, area)`
returns an independent list. FIFO replacement bounds the entry count,
reported by `len()`, to `capacity()`. Keys include origin, dimensions,
axis, ordered constraints, both margins, spacing, overlap and flex.
Zero disables storage. Direct `layout.split(area)` always bypasses the cache.

Run `burdin run packages/tui/benchmarks/layout.bd --release`. In one local
run of 100,000 nested splits, the original splitter took 11,486 µs at
constant width and 11,229 µs cycling through 64 widths. The revised
splitter with caching disabled took 15,900 and 15,753 µs. With capacity
eight it took 3,721 µs (two entries) and 21,586 µs (eight entries).
The checksums matched across modes. Reuse helps stable screens. A resize
stream with no hits pays for key comparisons and copying on every miss.
