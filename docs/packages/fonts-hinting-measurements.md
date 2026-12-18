# Native grayscale hinting coverage comparison

Measured on Linux x86-64 with FreeType **2.13.3**, HarfBuzz **10.2.0**, and the committed
Carrot Test Latin subset of Noto Sans Regular **2.004**. Seven glyphs (`A V f i T e é`) are
rasterized independently at each physical size. This is not a composed Radish screenshot,
a human sharpness score, or a CPU/GPU speed benchmark. No physical GPU is involved.

| Physical px | Mode | Nonzero mask pixels | Pixels ≥245 | Mean coverage of nonzero pixels |
| --- | --- | ---: | ---: | ---: |
| 13 | None | 261 | 21 | 127.169 |
| 13 | Light | 242 | 26 | 134.388 |
| 13 | Default | 237 | 38 | 138.806 |
| 16 | None | 369 | 75 | 136.260 |
| 16 | Light | 366 | 90 | 143.418 |
| 16 | Default | 380 | 103 | 138.676 |
| 24 | None | 689 | 225 | 164.139 |
| 24 | Light | 641 | 217 | 174.317 |
| 24 | Default | 630 | 258 | 178.575 |
| 32 | None | 1121 | 523 | 179.245 |
| 32 | Light | 1137 | 551 | 182.738 |
| 32 | Default | 1061 | 559 | 196.925 |

Light increases mean coverage at all four sampled sizes and core pixels at 13/16/32px,
but core pixels fall from 225 to 217 at 24px. Normal hinting makes different weight/shape
tradeoffs. These numbers justify exposing a choice, not claiming one mode is always sharper.
Light is the native default; None restores the former unhinted policy. Embedded bitmap
reference masks remain unchanged. Assembled UI contrast still depends on positioning,
compositing, the font, display scale and other text-phase work.

The probe asserts unchanged shaped positions/advances across modes, exact native load flags,
existing/new fallback-face inheritance, and original COLR color/alpha pixels in every mode.
The recorded run also passed ASan/UBSan with leak detection disabled. Windows x64/ARM64
object checks are not Windows rendering tests; other platform/rendering evidence is separate.

## Reproduce from the repository root on Linux

Use trusted locally installed HarfBuzz/FreeType and a compiler rebuilt with the font shim:

```sh
mkdir -p target
cc -std=c11 -O2 -Wall -Wextra -Wpedantic -Werror packages/fonts/benchmarks/hinting.c -ldl -o target/fonts-hinting
target/fonts-hinting
CARROT_FONTS_REQUIRE_NATIVE=1 carrot run tests/s3_fonts/vectors
CARROT_FONTS_REQUIRE_COLOR=1 carrot run tests/s3_fonts/color
```

The native probe prints the actual library versions. The existing Noto fixture license is
in `tests/s3_fonts/vectors/LICENSE-NOTO.txt`; the COLR rectangles are original test artwork.
These measurements use identity coverage gamma/contrast (1,1). The API also supports validated grayscale
coverage curves through RasterOptions, without changing COLR palette opacity; no such curve is applied in this table.
This slice does not implement RGB LCD antialiasing or fractional raster origins; #1727 remains open for its
remaining requested options.
