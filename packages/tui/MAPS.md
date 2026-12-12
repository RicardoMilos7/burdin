# Maps and monthly calendars

Run `burdin run packages/tui/examples/maps.bd` and
`burdin run packages/tui/examples/agenda.bd` from the repository root.
Both examples use the standalone `tui` package.

## Drawing

Implement `Shape.draw(&self, canvas: &mut Canvas)` and pass the shape by
reference to `canvas.draw(&shape)`. The canvas records the primitives immediately.
They share its bounds, clipping, marker and layer order on every render.
A block reserves its borders and padding. An explicit background clears the
interior before drawing. Without one, untouched cells retain their contents.
See [CHARTS.md](CHARTS.md) for layering and label placement.

## Coastline data

Both resolutions use the [public-domain](https://www.naturalearthdata.com/about/terms-of-use/)
Natural Earth [1:110m coastline](https://github.com/nvkelso/natural-earth-vector/blob/master/geojson/ne_110m_coastline.geojson).
The default `MapResolution.Low` keeps the original whole-degree outline.
`MapResolution.High` selects `src/world_detail.bd` for every world map on
the canvas. This is a general-purpose outline. Small islands may be missing.

The high-detail input GeoJSON has SHA-256
`851f581ff5ffb844deed8ae1a9ce22e3c4bb3d74fa342cadb5d8e39b41ae7c3c`.
Simplify each line independently with Douglas–Peucker using point-to-segment
distance and a 0.4° tolerance in longitude/latitude. Omit closed lines with
fewer than four remaining vertices. Multiply coordinates by ten and round to
nearest integers. Append (1810, 0) after each line to break the stroke.
The 2,087 pairs occupy 8,348 bytes as signed 16-bit coordinates (35,284 bytes
of source). Rendering needs no network access.

## Calendar

Insert full dates into `CalendarEvents` and pass the store to `Calendar.events`.
Use `events_mut().insert(...)` to update a retained calendar. A later insert
replaces that date's style. Invalid dates are ignored. Visible adjacent dates
receive the surrounding style first, then their event. Current-month highlights
apply after events in call order. The two header styles can be set together
with `header_style` or separately with `month_header_style` and
`weekday_header_style`.

Use `width()` and `height()` after configuring the block and week start.
The grid uses 20 columns, four to six weeks and one row per enabled header.
Surrounding dates fill existing slots. Invalid months measure zero by zero.
