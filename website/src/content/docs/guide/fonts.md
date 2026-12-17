---
title: Shaping and drawing text
description: Measure a line, place glyphs on a baseline and use grayscale coverage masks.
---

Import `fonts` directly. Keep a `Font` for each face and pixel size, shape one line at a time, then draw the
resulting glyphs. In a headless snapshot test, use `Font.fallback` for predictable metrics and images.

```carrot
use fonts.Font

fn main() {
    let font = Font.fallback(16.0)
    let line = font.shape("Café")
    let baseline = line.ascent
    for glyph in line.glyphs {
        let mask = font.rasterize(glyph.id)
        let x = glyph.x + mask.left as f64
        let y = baseline + glyph.y - mask.top as f64
        println("cluster {glyph.cluster}: {mask.width}x{mask.height} at {x},{y}")
    }
}
```

`glyph.x` already includes the advances of earlier glyphs. The mask is one byte of alpha per pixel in row-major
order. Tint it with your foreground color and composite it at the calculated position. Spaces normally have empty
masks, but still move the pen. To measure a line without obtaining glyphs use `font.measure(text)`.

A cluster is identified by its **original byte offset**, so a selection maps back to the UTF-8 string.
The embedded mono fallback covers printable ASCII and Latin-1. It keeps joined emoji and combining sequences
together for cursor motion, but substitutes unsupported glyphs rather than providing a full system font.
