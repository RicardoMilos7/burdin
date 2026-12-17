# `fonts`

Official package, version 0.1.0. Import with `use fonts.Font`. See the [drawing guide](../../website/src/content/docs/guide/fonts.md)
and [coordinate conventions](../../spec/fonts.md).

| API | Result |
| --- | --- |
| `Font.fallback(size: f64): Font` | Embedded deterministic face at a pixel size |
| `font.measure(text: str): f64` | Advance of a single line in pixels |
| `font.line_height(): f64` | Ascent plus descent |
| `font.shape(text: str): GlyphRun` | Width, ascent, descent and positioned glyphs |
| `font.rasterize(id: u32): Bitmap` | Owned 8-bit coverage and signed bearings |
