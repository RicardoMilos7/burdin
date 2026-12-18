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
ASCII, Latin-1 and a replacement glyph, plus 1,441 extended Latin, Greek, Cyrillic, Hebrew and symbol masks from
DejaVu Sans Mono and DejaVu Sans 2.37, under the included license. Additional masks are sparse, indexed by scalar
and decoded by zero runs only on demand. One extended grapheme gets one glyph, using the initial scalar after
canonical composition where available or a replacement for unsupported characters. It is not a
complex-script shaper. A single terminal column advances by 5/8 of the pixel size. The line height is 29/24 of the
size, with ascent 23/24. The base Latin masks use embedded outline-derived strikes at common physical sizes above
10 and through 64 pixels, with the existing 24px master kept byte-for-byte. Between available strikes the decoder
uses the nearest larger mask and averages overlapping coverage, treating the areas above and below the baseline
separately. Larger requests resample the 64px strike. The tiny sizes (1–10px) and sparse extended masks retain
the legacy 24px path. Advances, bearings, glyph ids, and invalid-size handling are unchanged: sizes outside
[1,512], including NaN and infinity, select a 16-pixel default. Fixed masks and metrics let headless rendering
tests run independently of installed fonts.

## FONT3. Native faces and ownership

The native backend uses HarfBuzz OpenType shaping and FreeType 2 outline rasterization through an official C
bridge. This avoids separate, incompatible layout rules per desktop OS. Both libraries load dynamically; failing
to load either is a normal condition. `Font.system` selects a sans-serif face through Fontconfig on Linux (with
standard font paths as a fallback), the system Fonts directory on Windows, or the system fonts collection on macOS.
When discovery or initialization fails it returns the embedded face; `is_native()` distinguishes the two.

`Font.system_checked(size)` instead returns `Result<Font, FontError>` and never selects a fallback (#1725).
Sizes outside [1,512], including non-finite sizes, return `InvalidSize`; an unavailable provider returns
`BackendUnavailable`; failed system-face discovery/initialization returns `InvalidFont`.

Nonempty `CARROT_HARFBUZZ_LIBRARY` and `CARROT_FREETYPE_LIBRARY` independently replace normal provider lookup
for newly opened fonts. Failure to load an explicitly named file never falls through to another provider.
Empty/unset variables retain ordinary lookup. Windows reads these overrides through the UTF-16 process environment
and `LoadLibraryExW`; default DLL names use `LOAD_LIBRARY_SEARCH_DEFAULT_DIRS`, which excludes implicit current-directory
and `PATH` searches. An external absolute provider path does not add its directory to the dependency search path.
Applications must supply trusted matching libraries, dependencies and notices themselves; the bridge does not fetch.

`Font.open` and `Font.from_bytes` instead report a `FontError`. Input sizes must be in [1,512] pixels and font data
at most 256 MiB. Their unchanged signatures select face zero. `Font.open_index(path,size,index)` and
`Font.from_bytes_index(bytes,size,index)` select a zero-based TTC/OTC face consistently in both engines.
`Font.add_fallback_index(bytes,index)` appends a selected face without changing prior slot ids or family limits;
`add_fallback` remains face zero. An unavailable index (or one exceeding 65535) returns `InvalidFaceIndex`,
not another face; unsupported/malformed data is still `InvalidFont`. High bits are reserved for named instances,
which these constructors do not support. See [FreeType face indices](https://freetype.org/freetype2/docs/reference/ft2-face_creation.html#ft_open_face)
and [HarfBuzz collection indices](https://harfbuzz.github.io/harfbuzz-hb-face.html#hb-face-create).
Each native handle owns the font bytes, library
handles, shape buffer and reusable mask storage; Carrot copies glyph positions and coverage before reusing them.
Font data is processed by the installed libraries. Keep them up to date; do not treat the bridge as a sandbox.

`Font.info(): FontInfo` copies the primary face's family/style labels and reports its collection index/count.
Names are descriptive (not localized family matching), at most 511 native bytes, UTF-8 decoded with replacement;
missing names are empty. Embedded identity is Carrot Mono/Regular, index 0 of 1, native=false. No native pointer escapes.
`Font.ascent`, `descent`, and `metrics(): FontMetrics` expose the primary unhinted physical metrics, plus the
signed native line gap and optional underline center/thickness. Underlines use FreeType design units at the actual
26.6-rounded native size, center positive below the y-down baseline; missing/nonpositive thickness is unavailable.
The embedded face has gap 0 and no authoritative underline metrics. `line_height` stays ascent+descent for compatibility;
applications may choose to add line_gap. A mixed run can exceed primary ascent/descent, so use GlyphRun for that run.
Family/weight/style matching, synthetic styles, custom renderer injection, text effects, cap/x/strikeout metrics
and public atlas hooks remain outside this supported slice of #1730.

For native shaping, the shaper reads the face's cmap, advances, kerning and OpenType substitutions/positioning.
Positions are scaled to 1/64 pixel before converting to Carrot `f64`. A missing character may map to the face's
.notdef glyph. FreeType uses grayscale coverage without embedded strikes. Native faces default to `Hinting.Light`;
`Font.with_hinting(Hinting.None|Light|Default)` consumes an owned font to choose unhinted, light-target, or normal
hinting. Existing and future fallback faces inherit that policy. Configure before moving into caches/atlases,
whose shared font accessor cannot change the mode. Shaping/caret advances remain HarfBuzz OT values, independent
of raster coverage and bearings. Font-specific native hinters may interpret a requested light target differently.
Color loads retain the chosen hint target but explicitly render in NORMAL mode for COLR blending.
`RasterOptions` additionally supplies finite grayscale gamma [0.1,10] and contrast [0,4]. An owned
`Font.with_raster_options` rejects invalid values with `InvalidRasterOptions`, precomputes a 256-entry immutable
lookup table for non-default coverage, and otherwise retains no table. It maps a^(1/gamma), then contrast around
0.5 and clamps to [0,1]; 0 and 255 remain exact. This applies only to grayscale masks, not shaped metrics or
intrinsic COLR colors/palette opacity. RGB LCD and fractional-origin rasterization are not supplied by this slice of #1727.
Unsupported pixel modes, invalid ids and empty glyphs produce empty masks. The bridge limits a coverage mask to 4096 per side.

`pixel_size()` returns the physical size requested when opening the font, after fallback size validation.
`rasterize_color(id, max_bytes)` opts in to the existing face's default FreeType color rendering for
scalable COLR v0/CPAL glyphs. It uses the same slot, hinting choice and shaping scale as `rasterize`. On success the
owned `ColorBitmap` has signed left/top bearings and tightly packed straight-alpha sRGB RGBA8 rows.
The bridge converts positive-pitch premultiplied BGRA8, zeroing transparent channels, before copying
the result. A color output must fit both 1024 pixels per axis and the requested byte limit (default
4 MiB). This output bound excludes the provider's own internal allocations and shared face scratch.
Missing backends, grayscale glyphs, invalid slots, unsupported pixel modes and oversized results
return `None`. The caller can still use `rasterize` on the original id; neither path reshapes the text.
This contract excludes bitmap strike selection, SVG rendering and COLR v1 paint graphs.

## FONT4. Verification

`tests/s3_fonts/vectors` embeds small, renamed Noto subsets and an original CFF fixture. It checks Latin kerning,
ligatures and accent normalization, Arabic lam-alef and RTL cluster order, Indic conjuncts and reordering, and
TrueType and CFF coverage. It also checks a deterministic embedded face on every platform. Set
`CARROT_FONTS_REQUIRE_NATIVE=1` to fail when the two optional runtime libraries are missing.

## FONT5. Coverage cache

`GlyphCache.new(font, capacity)` owns exactly one immutable face and caches rasterized glyphs by id in a bounded
`collections.LruCache`. At least one entry is retained. A hit returns a reference, avoiding both rasterization and
a coverage copy. Misses evict least-recently-used entries as required. Empty masks count as entries but contribute
zero coverage bytes. `clear()` releases all masks, retaining the face and its reusable native buffers.

`GlyphCache.with_limits(font, max_masks, max_bytes)` also bounds resident coverage bytes. A zero limit
disables retention. A single mask exceeding the budget is still returned, but does not displace resident
entries. The cache keeps temporary storage for that borrowed result until the next `get`, `clear` or drop.
`coverage_bytes()` measures the LRU contents only, not the temporary result, native buffers or metadata.

## FONT6. Mixed-direction and mixed-script lines

`shape` uses automatic paragraph direction; `shape_in` accepts an explicit `unicode.Direction`. Nontrivial input
is resolved by `unicode.bidi_line`. Runs are visited in visual order. Within each native run, grapheme starts
select an initial face by nominal coverage and a script using HarfBuzz's Unicode script property. For a
multi-scalar grapheme, a missing nominal mark triggers a whole-grapheme shaping probe. This allows HarfBuzz
to compose accents before looking for a fallback. If the probe still contains a missing glyph, the first loaded
face that shapes the complete cluster is used; system families can also try discovering the missing scalar.
Joiners, variation selectors and directional controls do not independently require glyph coverage.
A leading join control uses the first script's face, including when that script needs a fallback. This keeps
the controls required for the initial, medial and final forms of Arabic letters in the same shaping item.
Common and inherited script characters join an adjacent script when possible. A change of face or strong script
starts a shaping item. RTL items are visited in reverse order, but each item is always supplied to HarfBuzz as a
logical UTF-8 slice. Cluster offsets are rebased to the original input. The deterministic face reverses clusters,
not bytes or individual scalars, and applies the mirrored counterpart for RTL text. ASCII labels covered by the
primary face with default or LTR direction skip paragraph analysis and script itemization when every byte
is printable. ASCII controls still go through bidi analysis.

`Font.add_fallback` appends an explicit native face from bytes at the same pixel size. System faces additionally
look up missing initial scalars through platform discovery. Slots never change during the family's lifetime.
A glyph id encodes its slot privately, so cached masks stay valid. At most 15 additional faces, 256 MiB of
font data across the family and 32 lazy OS searches are allowed per root face. The system search is best effort;
if no face covers a whole cluster the initial face remains selected and missing glyphs may be visible.
Bitmap-only color emoji fonts, language tailoring and selecting a particular variation sequence are not
supported. A supplied face should cover the full cluster.

The run's ascent and descent are the maximum metrics of the primary and selected fallback faces. The font's
`line_height` remains the primary face's line height, so discovering a fallback does not change unrelated lines.

## FONT7. Carets and selection geometry

`font.carets(text)` shapes the line in context, never sums independently shaped prefixes. `carets_in` and
`measure_in` take the same explicit base direction as `shape_in`. The caret pass shares one bidi resolution
with the shaper. Printable ASCII labels on the embedded mono face need only the column count and advance,
not a per-byte map. For other text the implementation maps glyph advances
to extended grapheme cells and stores those cells in logical and visual order. A ligature advance spanning multiple
graphemes is divided evenly; multiple glyphs belonging to one grapheme share a cell. Mid-scalar and mid-grapheme
offsets snap to the start, out-of-range offsets saturate. At a bidirectional boundary `x_at` prefers the following
grapheme's leading edge and `x_before` the preceding grapheme's trailing edge. The two can be far apart.

`hit_test` binary searches the visually ordered cells, then picks the nearest logical edge, breaking ties towards
the trailing edge. `selection` takes either ordering of the source offsets, expands partially covered graphemes and
returns left-to-right intervals, coalescing visually adjacent ones. A nonempty logical range may require multiple
intervals. Empty and purely zero-width selections produce none. Positions are relative to the left of the line.

## FONT8. Bounded repeated-label layout

`LayoutCache.new(font, max_lines, max_bytes)` owns one immutable font family. Both limits are enforced by a
weighted LRU. Each resident line costs its UTF-8 byte length plus the capacity of its glyph array in bytes;
this is not a bound on allocator metadata, shared results held by callers or native font resources. An oversized
line bypasses the cache without disturbing other entries. A zero limit disables retention. The lookup hashes
borrowed UTF-8 and the chosen direction, then verifies both the full source string and direction on a
candidate hit. `shape_in` and `measure_in` with opposing directions never share a cached run. Collisions can
evict but cannot alias different text or directions. A hit returns a shared immutable run; eviction and clearing never invalidate caller-held runs.

## FONT9. Wrapping

`fit_line(text, max_width)` probes progressively longer prefixes, then fits whole graphemes and prefers the last
legal UAX #14 opportunity. It never deliberately breaks inside an extended grapheme. Unbreakable text may wrap
at a grapheme boundary. The first grapheme is always consumed even if wider than the constraint; negative or
NaN widths are treated as zero. At most two interpolated probes estimate the fitting grapheme before a
binary-search fallback. The interpolation does not determine the final advance: each returned range is
measured in its own shaping context, including metrics from selected fallback faces. A required break consumes
the complete separator, including CRLF, without including it in the displayed byte span.

`wrap` repeats this operation and returns global byte coordinates. For each line display `text[start..end]` and
resume at `next`. Soft wraps preserve whitespace. Empty input and a final hard break each yield an empty last
line. For a scrolling editor, prefer repeated `fit_line` calls only for visible rows rather than wrapping the
whole document. `wrap_in` and `fit_line_in` keep an explicit paragraph direction for every probe, which
prevents an initial neutral or numeric prefix from choosing a different base level. They do not carry
embedding or isolate state from one row to another. These APIs implement greedy layout, not balanced
paragraphs or dictionary hyphenation.

Hinting verification: `tests/s3_fonts/vectors/src/hinting.ct` checks all three modes at 13/16/24/32px, immutable
shaping/carets and fallback inheritance; the existing COLR conformance runs its exact pixels in every mode.
`tests/s3_fonts/hinting_cached_immutable.ct` requires E0101 when attempting to consume a cache's shared font.
`packages/fonts/benchmarks/hinting.c` is a reproducible native coverage probe, not a UI or GPU timing benchmark.

Collection/metadata verification: `tests/s3_fonts/vectors/src/collection.ct` compares two indexed TTC faces
to the original single-face shapes/masks, file replacement, owned labels, primary/decoration metrics and
indexed fallback inheritance. `packages/fonts/src/metadata_tests.ct` covers deterministic embedded metadata,
metric compatibility and index validation before provider access. The native `packages/fonts/tests/collection.c`
probe independently checks both engines, bounded name copies and direct provider metrics; Windows object
checks do not imply Windows execution. The TTC generator uses only committed, hash-checked licensed subsets.
