# fonts

See the [guide](../../website/src/content/docs/guide/fonts.md), [API](../../docs/packages/fonts.md) and
[coordinate conventions](../../spec/fonts.md). The package depends on the official `unicode` package.

`Font.fallback` embeds Carrot Mono, a compact set of grayscale masks derived from DejaVu Sans Mono. The checked-in
data needs no build-time dependencies. A maintainer can regenerate it with Pillow 13:

```sh
python3 packages/fonts/generate_fallback.py /path/to/DejaVuSansMono.ttf
carrot test packages/fonts
```

See [LICENSE-DEJAVU.txt](LICENSE-DEJAVU.txt) for the font license and required notice.

## Native fonts

The official compiler embeds the bridge in `native/carrot_fonts.c`. Applications using `Font.system`, `Font.open`
or `Font.from_bytes` can use dynamically loaded HarfBuzz and FreeType 2. On Linux the corresponding shared objects
are `libharfbuzz.so.0` and `libfreetype.so.6`. Fontconfig is optional. On macOS the bridge checks the normal loader
and Homebrew paths for `libharfbuzz.0.dylib` and `libfreetype.6.dylib`. On Windows put `harfbuzz.dll` and
`freetype.dll` (or `libharfbuzz-0.dll` and `libfreetype-6.dll`) and their dependencies beside the executable or
in a trusted DLL search directory. Their source and licenses are not part of this package.

Run from the repo root with a compiler built from this checkout:

```sh
carrot test packages/fonts
CARROT_FONTS_REQUIRE_NATIVE=1 carrot run tests/s3_fonts/vectors
```

The test fonts are not bundled in applications. Reproduce the TrueType subsets and original CFF fixture with
`python3 tests/s3_fonts/vectors/generate.py /path/to/noto` and FontTools 4.61. See
[the fixture notice](../../tests/s3_fonts/vectors/LICENSE-NOTO.txt) for the exact font versions and license.

For a warm-cache CPU microbenchmark run `carrot run --release packages/fonts/benchmarks/cache.ct`. It compares
the same positioned line with and without a per-font `GlyphCache`; it does not measure text layout or GPU uploads.
