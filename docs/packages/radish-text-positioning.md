# Sharp horizontal UI text (#1726)

`TextPositioning.Snap` now selects the nearest physical glyph origin with
`floor(x + 0.5)` after translation and scale (ties toward positive infinity,
including negative coordinates). It uses the original grayscale/color mask,
not a horizontally filtered copy. Shaped advances, hit testing and layout stay
fractional; a painted origin can move by at most half a physical pixel.

`TextAtlas.set_text_positioning` and `Renderer.set_text_positioning` accept
`QuarterCoverage` to restore the previous softer interpolation deliberately.
Changing policy clears working glyph/color caches and renderer memoized layers;
old display lists keep immutable images. Vertical placement is independent:
`BaselinePositioning.Nearest` preserves the earlier-row half-pixel tie;
`BaselinePositioning.QuarterCoverage` opts into filtering coverage between rows
for a closer paint position without moving layout or carets. This is not
true fractional-origin outline rasterization or RGB LCD antialiasing.

## Reproducible coverage comparison

Linux x86-64, exact 24px embedded master, or the committed Carrot Test Latin
Noto Sans 2.004 subset with FreeType 2.13.3/HarfBuzz 10.2.0 and Light hinting.
The embedded sample is `HAMBURGEFONTS`; the native subset sample is
`A V f i T e é` (these are the supported test characters, separated to avoid
ink overlap). These are not measurements of the same typeface. Coverage gamma
and contrast are the identity (1,1).

| Face | Physical x offset | Policy | Nonzero pixels | Pixels ≥250 | Mean nonzero coverage |
| --- | ---: | --- | ---: | ---: | ---: |
| Embedded | 0.00 | Snap | 1691 | 775 | 184.316 |
| Embedded | 0.25 | Snap | 1691 | 775 | 184.316 |
| Embedded | 0.50 | Snap | 1691 | 775 | 184.316 |
| Embedded | 0.75 | Snap | 1691 | 775 | 184.316 |
| Embedded | 0.00 | QuarterCoverage | 1691 | 775 | 184.316 |
| Embedded | 0.25 | QuarterCoverage | 2053 | 432 | 151.871 |
| Embedded | 0.50 | QuarterCoverage | 2056 | 427 | 151.804 |
| Embedded | 0.75 | QuarterCoverage | 2053 | 444 | 151.870 |
| Native | 0.00 | Snap | 641 | 201 | 174.317 |
| Native | 0.25 | Snap | 641 | 201 | 174.317 |
| Native | 0.50 | Snap | 641 | 201 | 174.317 |
| Native | 0.75 | Snap | 641 | 201 | 174.317 |
| Native | 0.00 | QuarterCoverage | 757 | 100 | 147.711 |
| Native | 0.25 | QuarterCoverage | 749 | 100 | 149.296 |
| Native | 0.50 | QuarterCoverage | 736 | 128 | 151.893 |
| Native | 0.75 | QuarterCoverage | 749 | 118 | 149.302 |

For the embedded +0.25px sample, core pixels rise from 432 to 775 and mean
coverage from 151.871 to 184.316, without enlarging the original mask. Native
proportional advances can hit fractional origins even when the line starts at
an integer x. This fixes mask smearing, not every possible cause of blurry text;
font choice, hinting, vertical positioning and display characteristics still matter.
These are deterministic coverage counts, not a human sharpness score or a CPU/GPU speedup.

## Actual rendered comparisons

Each row uses physical x offsets 0, 0.25, 0.5 and 0.75, top to bottom. Images
are unscaled 256×128 software-rendered captures, not browser demos or mockups.

Embedded, sharp default:

![Exact 24px embedded glyphs retain the same stroke coverage at all four offsets.](images/text-positioning/fallback-Snap.png)

Embedded, legacy quarter-coverage:

![Legacy embedded glyphs have softer edges at the three fractional offsets.](images/text-positioning/fallback-QuarterCoverage.png)

Native subset, sharp default:

![Native seven-letter fixture retains its original raster coverage at all four offsets.](images/text-positioning/native-Snap.png)

Native subset, legacy quarter-coverage:

![Native glyphs are softened by phase filtering, including internally fractional glyph origins.](images/text-positioning/native-QuarterCoverage.png)

## Verification and reproduction

The probe compares **56** embedded/native single-glyph placements against a
literal original mask without the atlas's phase/transform code, at 1×, 1.25×,
1.5× and 2× and positive/negative translations. The unit tests additionally check
negative clipped origins, all quarters, unchanged advances, cache slot reuse and
retained frames across policy changes. Original quarter-filter expectations
are preserved under the explicit compatibility policy.

A required GL readback pass compared **112** full-line frames, both faces and
policies, across those scales/offsets to CPU output within two channel values.
The reported adapter was **llvmpipe (LLVM 19.1.7), GL, software=true**. No
physical GPU or native window was used. Vulkan was not exercised; no Vulkan,
Metal, DX12 or real desktop verification is claimed.

Full Radish library tests: 376 passed, 0 failed, 13 skipped with required GL.
All 13 skips were desktop-only `only_if` cases, not hidden text failures.
The default no-provider run passed 373 with 16 skips (the additional three are
optional GPU tests). Existing vertical baseline tests are unchanged. The 14
relevant atlas/renderer API doctests and the exact new guide example also pass.

From the repository root, use a rebuilt compiler with the current font shim and
trusted local HarfBuzz/FreeType:

```sh
mkdir -p captures
carrot run --release packages/radish/benchmarks/text_positioning.ct -- captures
CARROT_UI_REQUIRE_GPU=1 CARROT_UI_TEST_BACKEND=gl carrot run --release packages/radish/benchmarks/text_positioning.ct
CARROT_UI_REQUIRE_GPU=1 CARROT_UI_TEST_BACKEND=gl carrot test --release --lib packages/radish
```

Configure the pinned wgpu provider as documented in the renderer guide before
requiring GPU. The fixture license remains `tests/s3_fonts/vectors/LICENSE-NOTO.txt`.
