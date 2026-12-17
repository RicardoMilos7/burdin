# Fonts and shaped text (`fonts`)

The official `fonts` package (#621) produces positioned glyphs and grayscale coverage, not a texture or a window.
It is independent of a particular display-list, image or GPU backend. See the [API](../docs/packages/fonts.md).

## FONT1. Coordinates

A `Font` represents one face at one pixel size. A `GlyphRun` describes a single line of UTF-8. Its width is the
horizontal advance, not the ink bounds; ascent and descent are nonnegative distances above and below the baseline.
Each `Glyph` identifies the original cluster by its UTF-8 byte offset (not a scalar or UTF-16 index). Its x/y are
positioned origins relative to the start of the baseline with positive y down. Its advance is already accounted for
in the following origin. Glyph ids are opaque and local to the originating face.

`rasterize` returns row-major alpha, one byte per pixel, with no stride padding. Zero is transparent. To draw a
glyph at (x,y) relative to a baseline (bx,by), place its mask at (bx+x+left, by+y-top). Empty masks draw no ink but
do not change the advance. The caller owns the returned data; subsequent calls cannot invalidate it.

## FONT2. Embedded fallback

`Font.fallback(size)` requires no platform fonts. The embedded Carrot Mono data contains grayscale masks for printable
ASCII, Latin-1 and a replacement glyph, sourced from DejaVu Sans Mono 2.37 under the included license. One extended
grapheme cluster gets one glyph, using its initial scalar or a replacement for unsupported characters. It is not a
complex-script shaper. A single terminal column advances by 5/8 of the pixel size. The line height is 29/24 of the
size, with ascent 23/24. Masks are resampled bilinearly. Invalid sizes outside [1,512], including NaN and infinity,
select a 16-pixel default. Fixed masks and metrics let headless rendering tests run independently of installed fonts.
