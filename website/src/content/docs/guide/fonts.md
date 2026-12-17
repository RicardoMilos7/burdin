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

## Use a system font

For application text use `Font.system`. When HarfBuzz, FreeType and a system face are available, this uses
OpenType positioning and substitutions, including contextual ligatures in Arabic and Devanagari when covered
by the face. The name of the selected sans-serif font depends on the system. Keep the font rather than
reopening it on each frame.

```carrot
use fonts.Font

fn main() {
    let font = Font.system(18.0)
    let width = font.measure("office")
    println("line width: {width}")
    if !font.is_native() {
        println("using the embedded fallback")
    }
}
```

To select an exact face, use `Font.open(path, size)` or `Font.from_bytes(data, size)`. These return a
`Result<Font, FontError>` rather than silently selecting a different face. A font loaded from bytes owns
its own copy. A nominal character lookup with `font.has_glyph(ch)` can help select a face covering a script.
Do not assume that each Unicode character produces exactly one glyph: a ligature may represent several.
