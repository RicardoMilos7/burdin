# `fonts`

Official package, version 0.1.0. Import with `use fonts.Font`. See the [drawing guide](../../website/src/content/docs/guide/fonts.md)
and [coordinate conventions](../../spec/fonts.md).

| API | Result |
| --- | --- |
| `Font.fallback(size: f64): Font` | Embedded deterministic face at a pixel size |
| `font.measure(text: str): f64` | Advance of a single line in pixels |
| `font.pixel_size(): f64` | Physical size used to create this face |
| `font.line_height(): f64` | Ascent plus descent |
| `font.shape(text: str): GlyphRun` | Width, ascent, descent and positioned glyphs |
| `font.rasterize(id: u32): Bitmap` | Owned 8-bit coverage and signed bearings |
| `font.rasterize_color(id: u32, max_bytes: usize = 4194304): Option<ColorBitmap>` | Straight RGBA8 and signed bearings from an available native color glyph, or `None` |
| `Font.system(size: f64): Font` | System sans-serif face, or the embedded mono face |
| `Font.system_checked(size: f64): Result<Font, FontError>` | Native system face or an explicit size/backend/discovery error; never bitmap fallback |
| `Font.open(path: str, size: f64): Result<Font, FontError>` | First face from a file |
| `Font.from_bytes(data: [u8], size: f64): Result<Font, FontError>` | First face from owned or embedded data |
| `Font.open_index(path: str, size: f64, face_index: u32): Result<Font, FontError>` | Explicit zero-based TTC/OTC face, no silent replacement |
| `Font.from_bytes_index(data: [u8], size: f64, face_index: u32): Result<Font, FontError>` | Indexed native face, owning its bytes |
| `font.add_fallback_index(data: [u8], face_index: u32): Result<(), FontError>` | Append an indexed fallback, preserving root hinting and stable slots |
| `font.info(): FontInfo` | Owned descriptive family/style labels and collection index/count |
| `font.ascent(): f64`, `font.descent(): f64` | Primary face baseline metrics in physical pixels |
| `font.metrics(): FontMetrics` | Primary ascent/descent, signed extra line gap and optional unhinted underline metrics |
| `font.is_native(): bool` | Whether the font uses the HarfBuzz and FreeType bridge |
| `font.with_hinting(mode: Hinting): Font` | Configure an owned font/family before cache ownership; `None`, `Light` (default), or `Default` normal grayscale hinting |
| `font.hinting(): Hinting` | Requested immutable raster policy; shaping/caret metrics remain independent |
| `RasterOptions.new(): RasterOptions` | Light hinting, identity grayscale gamma/contrast |
| `font.with_raster_options(options: RasterOptions): Result<Font, FontError>` | Validate and configure owned hinting/grayscale coverage before cache ownership |
| `font.raster_options(): RasterOptions` | Current immutable hinting, grayscale gamma and contrast |
| `font.has_glyph(ch: char): bool` | Nominal coverage for one Unicode scalar |

For runtime library locations and the test command see the [package README](../../packages/fonts/README.md).

`GlyphCache.new(font, capacity)` owns a face and a bounded LRU coverage cache. Shape with `cache.font().shape(text)`,
then retrieve a borrowed bitmap with `cache.get(id)`. Inspect `len()` and `coverage_bytes()` or release cached
bitmaps with `clear()`. Use `GlyphCache.with_limits(font, max_masks, max_bytes)` for both count and resident
coverage-byte limits. An oversized result borrows temporary storage until the next request or clear.

`font.shape_in(text, unicode.Direction.RightToLeft)` sets an explicit paragraph direction. `font.add_fallback(bytes)`
registers a supplementary native face at the same size, returning `Result<(), FontError>`. A mixed run may have
larger ascent or descent than the primary line metrics. Each id still rasterizes with the original root font.

`font.carets(text): CaretMap` builds a reusable per-line map. Its `width`, `ascent`, and `descent` match the shaped
line. `x_at(offset)` and `x_before(offset)` convert a byte offset to downstream and upstream caret positions.
`hit_test(x)` returns a byte offset. `selection(start, end)` returns visual `SelectionSpan` values (`x`, `width`).

`LayoutCache.new(font, max_lines, max_bytes)` retains bounded shaped lines rather than coverage masks. Use
`shape(text): Shared<GlyphRun>`, `measure(text): f64`, `font(): &Font`, `bytes()`, `len()` and `clear()`.
A zero limit disables retention. The cached source and retained glyph capacity count toward the byte budget.

`font.fit_line(text, max_width): WrappedLine` and `font.wrap(text, max_width): List<WrappedLine>` use Unicode
opportunities and preserve complete graphemes. Slice `text[row.start..row.end]`, then resume at `row.next`.
`row.width`, `row.ascent`, `row.descent` and `row.hard_break` supply the measured line box and break kind.

For an explicit `unicode.Direction`, use `font.shape_in(text, direction)`, `measure_in(text, direction)`,
`carets_in(text, direction)`, `fit_line_in(text, max_width, direction)` and `wrap_in(text, max_width, direction)`.
The default is `Direction.Auto`. The `LayoutCache.shape_in` and `LayoutCache.measure_in` methods keep the
direction in the cache key.
