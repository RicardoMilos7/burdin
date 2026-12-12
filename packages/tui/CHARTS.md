# Charts, canvas, and calendars

All visual widgets implement `Widget`. Pass them by value to
`Frame.render_widget(widget, area)`, or import `Widget` and call
`widget.render(area, &mut buffer)` to draw a snapshot. Pass a `Block` to `block` on `Gauge`, `LineGauge`,
`Sparkline`, `BarChart`, or `Chart`. Borders and padding are reserved before
the widget measures its contents.

Run the examples from the repository root.

| Command | Output |
| --- | --- |
| `burdin run packages/tui/examples/adaptive_charts.bd` | One chart at two widths, a custom track and a bar with units |
| `burdin run packages/tui/examples/progress.bd` | Progress gauges, a sparkline, and a vertical bar chart |
| `burdin run packages/tui/examples/plots.bd` | A multi-dataset chart next to a Braille canvas |
| `burdin run packages/tui/examples/month.bd` | A February calendar with a Monday start |

## Choose a widget

- `Gauge.new().percent(65)` draws a filled bar with a centered percentage.
  Use `label` to replace the percentage and `use_unicode(true)` to show
  partial cells.
- `LineGauge.new().ratio(0.65)` draws one row with a label followed by
  completed and remaining line segments.
- `Sparkline.new().data(samples)` draws bottom-aligned samples in eighths of
  a terminal cell. Supply a slice of `u64` values. Set `max` to keep the
  scale consistent across frames and `right_to_left(true)` to start at the
  right edge.
- `BarChart.new().bar(Bar.new("Build", 8))` compares labeled values.
  Configure bar thickness, spacing, scale, and styles. Use
  `direction(Direction.Horizontal)` when the labels need more room.
- `Chart.new()` places `Dataset`s on bounded `Axis`es. Supply a slice of
  `(f64, f64)` pairs per dataset and select `GraphType.Scatter`, `Line`, or
  `Bar`. Lines follow input order. Bars extend from zero or the nearest
  visible edge. Axis labels are evenly spaced and may be skipped in small
  areas. The chart shows named datasets in a legend when space permits.
- `Canvas.new(x_bounds, y_bounds)` draws points, segments, rectangular
  outlines, circles, and labels inside inclusive coordinate bounds. The Y
  axis increases upward. Choose `Marker.Braille` for two by four dots per
  cell, `HalfBlock` for one by two, or `Dot`, `Block`, or `Bar` for one
  mark per cell. When dots share a cell, the last point drawn supplies its
  style. Labels are drawn above the geometry.
- `Calendar.new(2024, 2)` draws a Gregorian month. Set the first weekday with
  `week_start`, enable adjacent-month dates with `show_surrounding`, and
  apply day-specific styles with `highlight`. The full month uses 20
  columns and up to eight rows with both headers enabled.

## Draw without a terminal

```burdin
use tui.{Buffer, Gauge, Rect, Widget}

fn main() {
    let area = Rect.new(0, 0, 24, 2)
    let mut buffer = Buffer.empty(area)
    Gauge.new().percent(70).label("Build").use_unicode(true).render(area, &mut buffer)
    println(buffer.plain())
}
```

The snapshots in `src/charts.bd`, `src/canvas.bd`, and `src/calendar.bd`
run with `burdin test packages/tui`.

## Grouped bars, legend placement, and missing samples

Run `burdin run packages/tui/examples/grouped.bd` to see all three together.

- Build a `BarGroup.new().label("Monday").bar(Bar.new("Out", 7))` and append it
  with `BarChart.data(group)`. All groups share one scale. Use `bar_gap` within
  groups and `group_gap` between them. Vertical group labels sit below the
  bars and their labels. Horizontal group labels use the first row of the gap
  after each group.
- Set `Chart.legend_position(LegendPosition.BottomRight)` to move the legend
  within the plot. The default is `TopRight`. Use `legend(false)` to hide it.
- Pass a slice of `SparklineBar` values to `Sparkline.bars`. Create a sample
  with `SparklineBar.new(value)` and optionally call `.style(style)` to layer
  its style over the widget style. `SparklineBar.missing()` reserves a column
  and draws the one-column `absent_value_symbol` with `absent_value_style`.
  Missing samples skip scaling, while zero is a valid sample. Use
  `direction(RenderDirection.RightToLeft)` to place the first sample at
  the right edge.

## World map and canvas layers

Run `burdin run packages/tui/examples/world.bd` to plot Bilbao on a world map.
Use `Canvas.new((-180.0, 180.0), (-90.0, 90.0))` for the whole world.
`world_map(style)` draws coastlines with longitude on X and latitude on Y,
both in degrees. Narrower bounds clip the lines to a region. The outline
is deliberately coarse and omits small islands.

Within a layer, Braille dots or half blocks in one cell combine and the last
shape supplies the style. Call `layer()` before drawing a marker to replace
the underlying glyph in each touched cell. Other cells remain visible.
Styles follow the buffer's usual patch rules. Labels render over all layers.
Import `WidgetRef` and call `map.render_ref(area, &mut buffer)` to reuse the
drawing across frames or at different sizes.

The bundled coordinates in `src/world_outline.bd` come from Natural Earth's
[public domain](https://www.naturalearthdata.com/about/terms-of-use/)
[1:110m coastline](https://github.com/nvkelso/natural-earth-vector/blob/master/geojson/ne_110m_coastline.geojson).
Each line was simplified separately with Douglas–Peucker at a tolerance of
1.2 degrees, then rounded to whole degrees. Collapsed rings were omitted.
Breaks between lines prevent connections across open water.

## Presentation and resizing

Both gauges accept `label_style`. On a line gauge, `symbols("+", ".")` sets
the completed and remaining glyphs. Each must occupy one column. Invalid
glyphs fall back individually to the default heavy and thin strokes.
Use `line_set` with `LineSet.Normal`, `Thick`, `Double`, or `Ascii` for presets.

`Sparkline` and `BarChart` accept `bar_set` with `BarSet.Eighths` (default),
`Solid`, or `Ascii`. The latter two draw any nonzero eighth as a full block
or a hash. Missing samples keep their own symbol. `Bar.text_value("42ms")`
adds optional text independently of the numeric scale and category label.
`Bar.value_style` styles it. Text is clipped to the bar slot and appears
at the bottom center for vertical bars or the left center for horizontal bars.

`Chart.style` supplies the background and base style. Use `Axis.label_line`
and `Axis.title_line` for styled spans. `labels_alignment` accepts
`Alignment.Left`, `Center`, or `Right`. X labels anchor at their tick
(default center) and stay inside the plot. Y labels align within the gutter
(default right). Titles and labels clip to available columns.

`Chart.legend_constraints(width, height)` gives two percentages of the
remaining plot, capped at 100. Both limits default to 50. A legend fits
when its widest name and number of named series are within the respective
limits, including equality. Rendering the same chart again recomputes both
limits for the new size.
