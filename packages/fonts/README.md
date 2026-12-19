# fonts

See the [guide](https://github.com/RicardoMilos7/carrot/blob/main/website/src/content/docs/guide/fonts.md), [API](https://github.com/RicardoMilos7/carrot/blob/main/docs/packages/fonts.md) and
[coordinate conventions](https://github.com/RicardoMilos7/carrot/blob/main/spec/fonts.md). The package depends on the official `unicode` package.

`Font.fallback` embeds Carrot Mono, a compact set of grayscale masks derived from DejaVu Sans Mono and DejaVu
Sans 2.37. The checked-in data needs no build dependencies. A maintainer can regenerate it with Pillow 13
and FontTools 4.61. Keep DejaVuSans.ttf beside DejaVuSansMono.ttf when regenerating:

```sh
python3 packages/fonts/generate_fallback.py /path/to/DejaVuSansMono.ttf
carrot test packages/fonts
```

### Embedded Latin strikes

The printable ASCII, Latin-1 and replacement glyphs use native-size
grayscale strikes for common physical sizes (including fractional HiDPI
sizes, 32px and 48px). Between strikes the fallback averages the pixel
area of the nearest larger available mask, keeping its baseline fixed.
Above the largest 64px strike it enlarges that mask rather than the 24px
master. The tiny 1–10px and exact 24px paths and all sparse extended
glyphs are deliberately unchanged. The fixed advance, line height and
mask bearings are the same as before. No runtime font files or native
font libraries are required.

To reproduce just `src/mono_strikes.bin`, use DejaVu Sans Mono 2.37
with SHA-256 `54bf827eb99404e8f430c330ad30f063334f637eba0109b6a18d4f566a8e9dd8`
and Pillow 13.0.0 with FreeType 2.14.3. The command checks those pins before
generating the additional table. It does not touch `mono.bin` or `symbols.bin`.

```sh
python3 packages/fonts/generate_fallback.py --strikes-only /path/to/DejaVuSansMono.ttf
python3 packages/fonts/generate_fallback.py --check-strikes /path/to/DejaVuSansMono.ttf
carrot test packages/fonts
```

The `Latin fallback strikes` test compares raw coverage with the previous
24px resampler for `HAMBURGEFONTS hamburgefonts` at logical sizes
10, 13, 16, 18, 24 and 32 and scales 1×, 1.25×, 1.5× and 2×. It checks
stroke contrast and total ink rather than treating a change in the number
of painted pixels as a quality gain. No GPU timing or color-rendering
assertion comes from this test. Captures at exactly 24 physical pixels
retain the existing glyph bytes. Captures using the changed sizes should
be reviewed before refreshing any reference image.

See [LICENSE-DEJAVU.txt](https://github.com/RicardoMilos7/carrot/blob/main/packages/fonts/LICENSE-DEJAVU.txt) for the font license and required notice.

## Native fonts

The official compiler embeds the bridge in `native/carrot_fonts.c`. Applications using `Font.system`, `Font.open`
or `Font.from_bytes` can use dynamically loaded HarfBuzz and FreeType 2. On Linux the corresponding shared objects
are `libharfbuzz.so.0` and `libfreetype.so.6`. Fontconfig is optional. On macOS the bridge checks the normal loader
and Homebrew paths for `libharfbuzz.0.dylib` and `libfreetype.6.dylib`. On Windows put `harfbuzz.dll` and
`freetype.dll` (or `libharfbuzz-0.dll` and `libfreetype-6.dll`) and their dependencies beside the executable or
in a trusted DLL search directory. Windows uses `LOAD_LIBRARY_SEARCH_DEFAULT_DIRS`: the current directory and
`PATH` are not implicitly searched. Their source and licenses are not part of this package.

`Font.system` keeps the compatible embedded-bitmap fallback on a failed native lookup; `font.is_native()` reports
which path was selected. Use `Font.system_checked(size): Result<Font, FontError>` to require a native system face.
It returns `BackendUnavailable` for missing/unloadable libraries, `InvalidFont` when face discovery/initialization
fails, and `InvalidSize` rather than silently normalizing an invalid size.

Set nonempty `CARROT_HARFBUZZ_LIBRARY` and `CARROT_FREETYPE_LIBRARY` to explicit trusted provider files before
launching. A failed override is an error, never a request to try another system library. Each override is independent;
unset/empty variables retain normal lookup. On Windows the overrides use the UTF-16 process environment and wide
loader, including non-ASCII paths. Provider dependencies must still be discoverable by the OS loader; keep DLLs and
their matching dependencies beside the executable or in approved DLL directories, not only beside an external override.

Obtain matching builds from your platform package manager or the upstream [HarfBuzz installation guide](https://harfbuzz.github.io/install-harfbuzz.html)
and [FreeType downloads/build guidance](https://freetype.org/download.html). Match the app architecture and keep all
required licenses. No Carrot build or runtime downloads these libraries. Radish's offline `stage.py` accepts optional
`harfbuzz` and `freetype` providers, their declared versions and notices, and sets explicit packaged overrides.
Use its allowlisted Windows `loader_name` aliases when dependencies import `libharfbuzz-0.dll`/`libfreetype-6.dll`;
do not arbitrarily rename DLL dependencies. See the [desktop packaging guide](https://github.com/RicardoMilos7/carrot/blob/main/website/src/content/docs/radish/docs/desktop.md).

Run from the repo root with a compiler built from this checkout:

```sh
carrot test packages/fonts
CARROT_FONTS_REQUIRE_NATIVE=1 carrot run tests/s3_fonts/vectors
```

The test fonts are not bundled in applications. Reproduce the TrueType subsets and original CFF fixture with
`python3 tests/s3_fonts/vectors/generate.py /path/to/noto` and FontTools 4.61. See
[the fixture notice](https://github.com/RicardoMilos7/carrot/blob/main/tests/s3_fonts/vectors/LICENSE-NOTO.txt) for the exact font versions and license.

For a warm-cache CPU microbenchmark run `carrot run --release packages/fonts/benchmarks/cache.ct`. It compares
the same positioned line with and without a per-font `GlyphCache`; it does not measure text layout or GPU uploads.

### Collection faces and primary metrics

`Font.open_index(path, size, face_index)` and `Font.from_bytes_index(bytes, size, face_index)` select a
zero-based TTC/OTC face in both HarfBuzz and FreeType. `font.add_fallback_index(bytes, face_index)` selects
an explicit fallback too. Existing open/from_bytes/add_fallback signatures still mean face zero. Indices above
65535 or outside the collection return `InvalidFaceIndex`, never a different face; malformed fonts still fail.
Named variable instances/axes and installed family/weight/style matching are not provided by these APIs.

`font.info()` owns the primary family/style names and collection count/index. Names are descriptive, not
localized matching keys or unique cache identifiers. They may be empty; at most 511 provider bytes are copied
before UTF-8 replacement, which can expand the resulting string.
`font.ascent()`/`descent()` and `metrics()` expose primary baseline values, native line gap and optional
unhinted underline center/thickness in physical pixels. The center is positive below the baseline and follows
the actual 26.6-rounded native size. The embedded face reports Carrot Mono/Regular and no underline metrics.
`line_height()` deliberately remains ascent+descent; a mixed run may be taller than these primary values.

`font.design_metrics()` adds optional OpenType cap-height, x-height, and strikeout top/thickness for the selected
primary face. Height and thickness are positive; the strikeout top is signed relative to the y-down baseline.
Values use the native face's unhinted 1/64-pixel scale. This uses the
[HarfBuzz OpenType metric query](https://harfbuzz.github.io/harfbuzz-hb-ot-metrics.html#hb-ot-metrics-get-position)
when exported, without synthesizing values from glyphs or borrowing a fallback face. Embedded faces, providers
without that optional export, and undeclared measurements return `None`. This query does not change shape,
rasterization, or the existing metrics API.

Reproduce the deterministic two-face TTC from only the existing licensed subsets with
`python3 tests/s3_fonts/vectors/generate_collection.py` (FontTools 4.61.1). Test with a compiler rebuilt from
this checkout using the vectors command above, or run the safe native C probe from the repository root:

```sh
mkdir -p target
cc -std=c11 -O2 -Wall -Wextra -Wpedantic -Werror packages/fonts/tests/collection.c -ldl -o target/fonts-collection
target/fonts-collection
```

These metric APIs do not supply synthetic bold/italic, family/weight matching, outline/shadow text effects or
public atlas packing hooks.

### Native grayscale hinting

Native faces now default to `Hinting.Light`, FreeType's light grayscale target. Use
`font.with_hinting(Hinting.None)` for the previous unhinted policy or `Hinting.Default` for FreeType's normal
hinter. Configure the owned font **before** moving it into a `GlyphCache`, `LayoutCache` or atlas; these expose
only immutable font references, preventing stale mask-cache hits after a mode switch. Existing and newly added
fallback faces inherit the family setting. Embedded bitmap masks do not change.

HarfBuzz OT advances, source clusters and caret positions stay unchanged; FreeType may change the mask's
coverage, dimensions and bearings. Font-specific hinters may interpret the light target differently.
COLR rendering keeps NORMAL color blending while applying the selected hinting target to loaded outlines.
`RasterOptions` adds finite grayscale coverage gamma [0.1,10] and contrast [0,4], selected with
`font.with_raster_options(options)`. The default (1,1) allocates no lookup table. A custom curve builds one
immutable 256-entry table, applying `a^(1/gamma)` then contrast around 0.5, with zero/full coverage preserved.
It does not change shaped metrics or intrinsic COLR colors/palette opacity and is not RGB display color management.
RGB LCD antialiasing and fractional raster origins remain separate work under #1727 and the text-phase issues.

A native coverage probe uses the existing licensed fixtures and reports all supported modes at 13/16/24/32px.
From the repository root on Linux, with local HarfBuzz/FreeType:

```sh
mkdir -p target
cc -std=c11 -O2 packages/fonts/benchmarks/hinting.c -ldl -o target/fonts-hinting
target/fonts-hinting
CARROT_FONTS_REQUIRE_NATIVE=1 carrot run tests/s3_fonts/vectors
CARROT_FONTS_REQUIRE_COLOR=1 carrot run tests/s3_fonts/color
```

The probe checks exact load flags, family inheritance, unchanged shaping and COLR pixel channels. Its counts
are per-glyph masks, not assembled UI contrast or GPU/frame-rate measurements. See
[the recorded comparison](https://github.com/RicardoMilos7/carrot/blob/main/docs/packages/fonts-hinting-measurements.md) for all results and tradeoffs.

### Optional color rasterization

`Font.rasterize_color` uses the existing HarfBuzz/FreeType bridge. Its first verified path is FreeType's
[default COLR v0 rendering](https://freetype.org/freetype2/docs/reference/ft2-glyph_retrieval.html#ft_load_color)
and CPAL. It requests no bitmap-only strikes or external SVG renderer. Rebuild the compiler after changing
the embedded C bridge. From the repository root, require real native color output with:

```sh
CARROT_FONTS_REQUIRE_COLOR=1 carrot run tests/s3_fonts/color
```

The tiny original test faces are generated from rectangles and a ZWJ ligature by
`python3 tests/s3_fonts/color/generate.py` with FontTools 4.61. No other font or download is needed.
The fixture tests channel order, transparency, overlap, primary and fallback face slots, output limits
and unchanged caret/selection geometry. Setting `CARROT_UI_REQUIRE_GPU=1` additionally requires the
Radish renderer to match GPU readback to the software image within 2 levels per 8-bit channel. Use
`CARROT_UI_TEST_BACKEND=vulkan`, `gl`, `metal` or `dx12` to require one specific backend.

Verified on Linux x86-64 (FreeType 2.13.3, HarfBuzz 10.2.0) using the original scalable COLR v0 fixture.
Both Vulkan and GL on Mesa llvmpipe (LLVM 19.1.7) matched the CPU reference exactly for all six
64×40 frames, including quarter-pixel translation at 1.25× scale and text at half opacity. A seventh
frame with Latin masks and a retained color glyph on a resized 72×36 target also matched exactly.
These were software adapters, not physical GPU tests. Other platforms, bitmap-only strikes, SVG and COLR v1
paint graphs are not covered by this result.

### Reproducible captures

For cross-machine screenshot comparisons, fix the output size and scale, choose `Font.fallback(24.0)` and
labels covered by the embedded face (check with `has_glyph`). At this size the 15×29 masks need no resampling; the baseline is 23 pixels
below the top. Settle the background and disable blinking carets before capturing. This path does not require
external font libraries. Use the same embedded native font file and library versions to compare richer scripts,
not the machine-dependent `Font.system`. The latter performs bounded, lazy per-script fallback discovery.

For mixed-script labels use `font.add_fallback(bytes)` to provide a matching Arabic or Devanagari face. Glyph
ids remain local to the root font and select the proper native slot during rasterization. The family is limited
to 16 total faces and 256 MiB. The optional bounded `GlyphCache` uses the official `collections` package.

`carrot run --release packages/fonts/benchmarks/layout.ct` compares repeated shaping with returning a shared
run from a warm, byte-bounded layout cache. It reports five samples each for embedded, native and mixed-script
labels; these isolate text layout, without glyph uploads or presentation.

`carrot run --release packages/fonts/benchmarks/wrap.ct` stresses wrapping a long run of regional indicators.
It measures fitting 2,000 flags from 4,096 pairs at an intentionally extreme width, not normal UI frame time.

`carrot run --release packages/fonts/benchmarks/editor.ct` measures 1,000 ASCII editor operations per sample:
caret map plus hit testing and selection, fitting the first wrapped row, and shaping glyphs without painting.
It also measures caret geometry on mixed-direction text and records whether the host supplied a native face.
Use the same font and library versions for comparisons.
