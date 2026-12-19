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
The embedded mono fallback covers printable ASCII and Latin-1, many extended Latin, Greek and Cyrillic letters,
Hebrew letters, and common controls such as •, …, ✓ and arrows. Check `font.has_glyph(ch)` when a specific
symbol matters. The fallback keeps joined emoji and combining sequences together for cursor motion, but uses
a replacement glyph for unsupported content. Use a native face for complex-script shaping.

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

### Require native typography

`Font.system` deliberately falls back to the embedded bitmap when its optional libraries or a system face are
unavailable. Check `is_native()` when that distinction matters, or use `system_checked` to get an explicit error:

```carrot
use fonts.Font

fn main() {
    match Font.system_checked(16.0) {
        Result.Ok(font) => assert(font.is_native()),
        Result.Err(reason) => println("Native typography unavailable: {reason}"),
    }
}
```

The checked call reports `InvalidSize`, `BackendUnavailable`, or `InvalidFont`; it never returns the bitmap face.
Obtain matching-architecture libraries from your platform's packages or the official
[HarfBuzz installation guide](https://harfbuzz.github.io/install-harfbuzz.html) and
[FreeType downloads/build guidance](https://freetype.org/download.html), with their dependencies and licenses.
Carrot does not download them at build time or runtime.

Set `CARROT_HARFBUZZ_LIBRARY` and `CARROT_FREETYPE_LIBRARY` to trusted absolute files to choose providers explicitly.
A nonempty override that cannot load fails instead of trying an unrelated system library. Unset or empty variables
keep the normal lookup. On Windows, the wide loader supports non-ASCII override paths; ordinary lookup checks the
executable directory and approved DLL directories, **not** implicit current-directory or `PATH` entries. Dependencies
of an external provider still need their own valid OS loader paths. See the
[Radish desktop guide](../../radish/docs/desktop/#native-text-providers) to stage local providers with the app.

To select an exact face, use `Font.open(path, size)` or `Font.from_bytes(data, size)`. These return a
`Result<Font, FontError>` rather than silently selecting a different face. A font loaded from bytes owns
its own copy. A nominal character lookup with `font.has_glyph(ch)` can help select a face covering a script.
Do not assume that each Unicode character produces exactly one glyph: a ligature may represent several.

## Select a collection face and query its metrics

`Font.open` and `from_bytes` still load face zero. Use `open_index(path, size, face_index)`
or `from_bytes_index(data, size, face_index)` for a zero-based face in a TTC/OTC collection.
Both shaping and rasterization use the same selected face. `add_fallback_index(data, face_index)`
adds a selected supplementary face while preserving prior glyph slots and the root's hinting.
An absent index, or one above 65535, returns `FontError.InvalidFaceIndex`; it never becomes face zero.
Named variable instances/axes and automatic family/weight/style matching are separate capabilities.
An exhaustive `FontError` match should include the new `InvalidFaceIndex` variant.

```carrot
use fonts.Font

fn main() {
    match Font.open_index("Example.ttc", 24.0, 1) {
        Result.Ok(font) => {
            let info = font.info()
            println("{} / {}: face {} of {}", info.family_name, info.style_name, info.face_index, info.face_count)
        }
        Result.Err(reason) => println("Cannot open the selected face: {reason}"),
    }
}
```

Replace `Example.ttc` with your own trusted local collection. The snippet handles a missing file/provider;
the repository's native conformance uses a committed two-face licensed fixture to verify actual selection.
`info()` returns **owned** descriptive family/style strings, so they survive dropping the font. Native labels
can be missing. At most 511 provider bytes are copied per name before UTF-8 replacement (which can expand the
string). These are not localized family-matching keys or unique cache identifiers.

```carrot
use fonts.Font

fn main() {
    let font = Font.fallback(24.0)
    let info = font.info()
    let metrics = font.metrics()
    assert_eq(info.family_name.as_str(), "Carrot Mono")
    assert_eq(metrics.ascent, font.ascent())
    assert_eq(metrics.descent, font.descent())
    assert_eq(metrics.ascent + metrics.descent, font.line_height())
    assert(metrics.underline_position.is_none())
}
```

Metrics refer to the **primary** face in physical pixels, not the ink bounds of a glyph.
A mixed fallback run may be taller, so use its `GlyphRun.ascent/descent` for actual line placement.
The native line gap is additional signed information; `line_height()` stays ascent+descent for compatibility.
Native underline center/thickness are optional, unhinted and scaled at the actual 26.6-rounded font size;
positive center means below the y-down baseline. The embedded face reports gap zero and no authoritative
underline metrics. No cap-height, x-height or strikeout measurements are supplied by this API yet.

## Choose native grayscale hinting

Native faces default to FreeType's light grayscale hinting target. Select an
owned font's mode before handing it to a glyph/layout cache or text atlas:

```carrot
use fonts.{Font, GlyphCache, Hinting}

fn main() {
    let font = Font.system(16.0).with_hinting(Hinting.Default)
    let cache = GlyphCache.new(font, 128)
    assert_eq(cache.font().hinting(), Hinting.Default)
}
```

`Hinting.None` keeps the former unhinted outlines, `Light` requests gentle
vertical grid fitting, and `Default` uses FreeType's normal grayscale hinter.
Results vary by face and native hinter; there is no universal contrast guarantee.
Existing and newly added fallback faces follow the family setting. Embedded
bitmap masks stay unchanged, even though they record the requested mode.

Hinting may change coverage, mask bounds and bearings, not HarfBuzz OT advances,
clusters or caret positions. A cache owns its font and exposes only a shared
reference, so consuming `with_hinting` cannot silently invalidate cached masks.
Color glyphs retain NORMAL COLR blending independently of the hinting target.
Use `RasterOptions` for an explicit grayscale coverage curve as well:

```carrot
use fonts.{Font, RasterOptions}

fn main() {
    let mut options = RasterOptions.new()
    options.gamma = 1.2
    options.contrast = 1.1
    let font = Font.fallback(24.0).with_raster_options(options).unwrap()
    assert_eq(font.raster_options().gamma, 1.2)
}
```

Gamma must be finite in [0.1,10], contrast in [0,4]; invalid values return
`FontError.InvalidRasterOptions`. The curve maps coverage through `a^(1/gamma)`
and contrast around 0.5, preserving exact transparent/opaque endpoints. Default
(1,1) allocates no table; custom coverage uses one immutable 256-entry lookup,
not per-pixel powers. It does not change layout, intrinsic COLR colors/palette
opacity, or perform RGB display color management. RGB LCD antialiasing and
fractional-origin rasterization remain separate work.

## Draw a native color glyph

After shaping, ask `font.rasterize_color(glyph.id)` for the face’s own colors.
When present, draw its straight RGBA8 bytes at the same baseline, using
`left` and `top` from the color result. Preserve RGB instead of multiplying
by your foreground color. If the result is `None`, tint the ordinary
`font.rasterize(glyph.id)` mask instead. Neither choice changes the source
cluster or caret positions.

This path targets **COLR v0 with CPAL** on a supporting FreeType build.
It does not select bitmap-only emoji strikes or interpret SVG or COLR v1
paint graphs. Each result is limited to 1024 pixels per edge and 4 MiB;
pass a smaller byte limit as the second argument for constrained caches.

## Reuse coverage between frames

When text stays visible, rasterizing each glyph again is unnecessary. A `GlyphCache` owns its font so ids
cannot accidentally reuse masks from a previous font size. `GlyphCache.new(font, count)` limits the number
of glyphs. To limit resident coverage bytes too, use `with_limits`:

```carrot
use fonts.{Font, GlyphCache}

fn main() {
    let mut cache = GlyphCache.with_limits(Font.system(18.0), 256, 1048576)
    let line = cache.font().shape("Hello")
    for glyph in line.glyphs {
        let mask = cache.get(glyph.id)
        println("mask: {mask.width} x {mask.height}")
    }
    println("resident bytes: {cache.coverage_bytes()}")
}
```

The example retains up to 256 masks or one MiB of coverage, whichever limit is reached first. A larger
glyph still renders through temporary storage without evicting smaller residents. Consume or upload each
borrowed mask before the next mutable cache access. Call `cache.clear()` to release its masks, or replace
the cache when the font or scale changes.

## Mixed-script labels

`font.shape` resolves direction from the text. If your application knows the surrounding paragraph direction,
use `shape_in`; numbers and punctuation can otherwise appear on the wrong side of an RTL label.

```carrot
use fonts.Font
use unicode.Direction

fn main() {
    let font = Font.system(18.0)
    let text = "Total: سلام 42"
    let direction = Direction.LeftToRight
    let line = font.shape_in(text, direction)
    let map = font.carets_in(text, direction)
    assert_eq(map.width, line.width)
    for glyph in line.glyphs {
        println("source byte {glyph.cluster}, x={glyph.x}")
    }
}
```

Pass the same direction to `measure_in`, `carets_in`, `fit_line_in` and `wrap_in` so measurements,
pointer hits and painting agree. A `LayoutCache` also provides `shape_in` and `measure_in`: it keeps
opposite directions separate even if the UTF-8 bytes are identical.

Source offsets may decrease across an RTL passage. Keep the original text for editing; never reverse the
string yourself. Preserve leading and trailing joiners too: a zero-width joiner can change an Arabic
letter's form without adding a visible character. A system face can discover missing scripts on demand. For repeatable results load your own
primary font and call `font.add_fallback(bytes)` on the mutable font before handing it to a cache. A face that
contains a letter may lack its accent. In that case the shaper tries the whole grapheme on another face
rather than separating the accent from its base. If a fallback face is taller, use the shaped run's ascent
and descent to size that line.

## Place a caret and highlight a selection

Measure the full line once. Measuring every prefix separately can change kerning or break a ligature,
and a selected part of a mixed-direction line may need **two separate highlight rectangles**.

```carrot
use fonts.Font

fn main() {
    let map = Font.fallback(16.0).carets("A אב 12")
    let offset = map.hit_test(69.0)
    println("source byte {offset}")
    for region in map.selection(0, 4) {
        println("highlight x={region.x} width={region.width}")
    }
}
```

All x positions are relative to the **left** of the line. Use `map.x_at(offset)` for the start of the following
grapheme or `map.x_before(offset)` for the end of the preceding one. They may differ at a change of direction.
The map never places a caret inside a grapheme. A ligature spanning several graphemes gets evenly spaced
internal caret positions.

## Reuse label layouts

A glyph cache saves rasterization work; a **layout cache** avoids shaping a repeated label. Set both a line
count and a memory budget. Large lines that do not fit are returned normally but not retained.

```carrot
use fonts.{Font, LayoutCache}

fn main() {
    let mut labels = LayoutCache.new(Font.system(16.0), 256, 262144)
    let width = labels.measure("Save changes")
    let shared = labels.shape("Save changes")
    println("width={width}, glyphs={shared.get().glyphs.len()}")
}
```

The shared run stays valid after eviction. For many labels, keep one cache per face and pixel size.
Use `labels.bytes()` to inspect retained source and glyph storage. Call `labels.clear()` to release it.

## Wrap paragraphs without splitting a character

Use `wrap` for a complete paragraph. The width is in pixels, and every range slices the original UTF-8.
Hard separators are consumed but not drawn; joined emoji and combining sequences stay intact.

```carrot
use fonts.Font

fn main() {
    let font = Font.fallback(16.0)
    let text = "one two\r\nthree"
    for row in font.wrap(text, 50.0) {
        println(text[row.start..row.end])
    }
}
```

For a scrolling editor, call `font.fit_line(remaining, width)` on just the next visible row. Display through
`row.end`, then advance by `row.next` to skip any hard separator. A long word can break between graphemes.
Even when no glyph fits, a nonempty input advances by at least one complete grapheme or hard separator.
