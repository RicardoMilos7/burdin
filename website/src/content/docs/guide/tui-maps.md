---
title: Terminal maps and calendar events
description: Draw reusable shapes over a coastline and size a calendar with styled events.
---

## Mark a port

Use longitude and latitude in degrees as the canvas bounds. The default
`MapResolution.Low` gives a coarse world outline. Select `High` for a closer
view. Both use simplified public-domain Natural Earth coastlines.

Implement `Shape` to reuse a drawing. Calling `map.draw(&port)` records its
primitives on the canvas. They use the same clipping and coordinate transforms
as the coastline. A new layer lets the port replace the underlying dots in
its cell. Labels appear above every layer.

```burdin
use tui.{Block, Buffer, Canvas, Color, MapResolution, Rect, Shape, Style, Widget}

struct Port {
    longitude: f64,
    latitude: f64,
}

Port : Shape {
    fn draw(&self, canvas: &mut Canvas) {
        canvas.point(self.longitude, self.latitude, Style.new().fg(Color.Yellow))
        canvas.label(self.longitude + 0.4, self.latitude, "Dublin", Style.new().bold())
    }
}

fn main() {
    let area = Rect.new(0, 0, 40, 14)
    let mut buffer = Buffer.empty(area)
    let mut map = Canvas
        .new((-12.0, -3.0), (51.0, 56.0))
        .map_resolution(MapResolution.High)
        .background(Color.Blue)
        .block(Block.bordered())
    map.world_map(Style.new().fg(Color.Cyan))
    map.layer()
    let port = Port { longitude: -6.26, latitude: 53.35 }
    map.draw(&port)
    map.render(area, &mut buffer)
    println(buffer.plain())
}
```

The block reserves space for its border and padding. Setting a background
clears the interior before plotting. Omit it to preserve untouched cells.

## Fit a month to its dates

Configure the week start, headers and block before measuring. The grid needs
20 columns and four to six week rows. Each visible header adds one row.
Adjacent dates fill gaps in the first and last weeks without adding rows.

```burdin
use std.time.Weekday

use tui.{Block, Buffer, Calendar, CalendarEvents, Color, Rect, Style, Widget}

fn main() {
    let mut events = CalendarEvents.new()
    events.insert(2024, 3, 1, Style.new().fg(Color.Green))
    let mut month = Calendar
        .new(2024, 2)
        .week_start(Weekday.Monday)
        .show_surrounding(true)
        .month_header_style(Style.new().bold())
        .weekday_header_style(Style.new().fg(Color.Cyan))
        .events(events)
        .block(Block.bordered())
    month.events_mut().insert(2024, 2, 29, Style.new().bg(Color.Blue))
    let area = Rect.new(0, 0, month.width(), month.height())
    let mut buffer = Buffer.empty(area)
    month.render(area, &mut buffer)
    println(buffer.plain())
}
```

Events use the full date, so March 1 can appear in February's last week.
Inserting the same date again replaces its style. Update a retained calendar
through `events_mut()` between calls to `render_ref` with `WidgetRef` in scope.
Event styles apply over the base and surrounding styles. A `highlight` for
a day in the displayed month applies last. Use `header_style` to set both
headers together.
