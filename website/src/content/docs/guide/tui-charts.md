---
title: Terminal charts and calendars
description: Draw progress, plot data, and display a monthly calendar with the tui package.
---

Visual widgets draw into a `Rect`. Use `Frame.render_widget` in a terminal
application or draw into a `Buffer` when you need a snapshot for a test.

## Show progress and compare values

`Gauge` shows progress as a filled bar with a centered label. Enable
`use_unicode(true)` to show partial cells. `LineGauge` places the label and
a completed and remaining track on one row. Both have a default percentage
label and accept a custom label.

```burdin
use tui.{Buffer, Gauge, Rect, Widget}

fn main() {
    let area = Rect.new(0, 0, 24, 2)
    let mut buffer = Buffer.empty(area)
    Gauge.new().percent(70).label("Build").use_unicode(true).render(area, &mut buffer)
    println(buffer.plain())
}
```

Use a `Sparkline` for a compact history and a `BarChart` to compare labeled
values. Set `max` to keep a fixed scale across redraws. A bar chart draws
vertically by default and can use `Direction.Horizontal`.

Give any gauge, sparkline, bar chart, or coordinate chart a border with
`block(Block.bordered())`. Padding and borders reduce the space available
for data and labels. Both gauges accept `label_style`. For a line gauge,
choose a preset with `line_set(LineSet.Ascii)` or supply two one-column
glyphs with `symbols("=", ".")`.

Sparklines and bar charts offer `bar_set(BarSet.Ascii)` for hashes and
`bar_set(BarSet.Solid)` for whole blocks. The default `BarSet.Eighths`
shows fractions. Use `Bar.new("API", 42).text_value("42ms").value_style(style)`
to show units while keeping the numeric value for scaling.

## Plot coordinates

A `Chart` combines two `Axis`es with one or more `Dataset`s. Choose
`GraphType.Scatter` for points, `GraphType.Line` to connect points in
input order, or `GraphType.Bar` for vertical bars that start at zero or the
nearest visible edge. Use `Axis.title` and `Axis.label` to describe the scale.
Names supplied with `Dataset.name` appear in the legend when there is room.

Use `Chart.style` for a base style and `Axis.title_line` or `Axis.label_line`
for rich text. Choose `Alignment.Left`, `Center`, or `Right` with
`Axis.labels_alignment`. X labels center on ticks by default. Y labels
align right in the space beside the axis.

### Adapt a legend to the available width

`legend_constraints(40, 50)` allows names to use up to 40% of the plot
width and the legend to use up to half its height. Both limits default to
50%. The chart measures the plot after reserving the block and axes.
Here the same chart hides the name at 16 columns and shows it at 32.

```burdin
use tui.{Block, Buffer, Chart, Dataset, Rect, WidgetRef}

fn main() {
    let points = [(0.5, 0.5)]
    let series = Dataset.new(points[0..1]).name("Latency")
    let chart = Chart.new().block(Block.bordered()).dataset(series).legend_constraints(40, 50)
    let widths: [usize; 2] = [16, 32]
    for w in widths[0..2].iter() {
        let area = Rect.new(0, 0, w, 6)
        let mut buf = Buffer.empty(area)
        chart.render_ref(area, &mut buf)
        println(buf.plain())
    }
}
```

## Draw on a canvas

A `Canvas` draws points, lines, outlined rectangles, circles, and text.
Declare increasing X and Y bounds, then add shapes in data coordinates.
The Y axis increases upward. The default `Marker.Braille` fits two by four
dots in a terminal cell. `Marker.HalfBlock` fits one by two, and
`Marker.Dot`, `Marker.Block`, and `Marker.Bar` draw one mark per cell.

## Display a month

`Calendar.new(year, month)` draws a Gregorian month with a title and weekday
header. Select a different first weekday with `week_start`, show days from
adjacent months with `show_surrounding(true)`, or style a date with
`highlight(day, style)`. Allow 20 columns and up to eight rows for a full
calendar with both headers.

Use `BarGroup` to compare several bars under one label and `group_gap` to
separate groups. Position the chart legend with `legend_position`. To
distinguish a missing sample from zero, pass a slice of `SparklineBar`
values to `bars` and use `SparklineBar.missing()` for the gaps. Select
`RenderDirection.RightToLeft` to start at the right edge.

## Draw a map in layers

The canvas includes a simplified world coastline. Use longitude and latitude
in degrees. Call `layer()` before drawing the marker so it replaces the
coastline dots in its cell. Labels appear above the plotted layers.

```burdin
use tui.{Buffer, Canvas, Color, Rect, Style, WidgetRef}

fn main() {
    let area = Rect.new(0, 0, 80, 20)
    let mut buffer = Buffer.empty(area)
    let mut map = Canvas.new((-180.0, 180.0), (-90.0, 90.0))
    map.world_map(Style.new().fg(Color.Cyan))
    map.layer()
    map.point(-2.93, 43.26, Style.new().fg(Color.Red))
    map.label(3.0, 43.26, "Bilbao", Style.new().bold())
    map.render_ref(area, &mut buffer)
    println(buffer.plain())
}
```
