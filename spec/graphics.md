# Graphics

Issue [#619](https://github.com/RicardoMilos7/carrot/issues/619). The official `graphics` package provides 2D vector
geometry, path filling and stroking, gradients and image patterns, anti-aliased scanline rasterization with
Porter-Duff blending, SVG path data parsing, a minimal SVG renderer, and tolerance-based image comparison. It is
written in pure Carrot on the official `images`, `math`, and `xml` packages and ships with the compiler (`use graphics`).

## Rules

**GR1. Geometry and transforms.** `Point` is a pair of `f64` coordinates. `Rect` has left/top `x`/`y` and
non-negative `width`/`height`; `union` is the bounding rectangle, and `intersection` is `None` when the rectangles do
not overlap. `Transform` is a 2D affine matrix mapping `(x, y)` to `(a*x + c*y + e, b*x + d*y + f)`. `mul(&other)`
returns the transform that applies `other` first and then `self`. Rotation angles are radians; in a y-down canvas a
positive angle turns clockwise. `inverse` returns `None` for a singular transform. `rotate_about` rotates around a
center, and `is_identity` compares all six components within a tolerance.

**GR2. Paths.** A `Path` is an ordered list of move-to, line-to, quadratic and cubic Bézier, elliptical arc, and
close commands. `Path` builder methods mutate the path (`move_to`, `line_to`, `quad_to`, `cubic_to`, `arc_to`,
`close`). `arc_to` follows the SVG endpoint parameterization: radii are made positive, too-small radii are scaled up,
rotation is in degrees, `large_arc` selects the long arc, and `sweep` selects the direction; a zero radius or equal
endpoint adds a straight line. `rect`, `round_rect` (single radius), `rounded_rect` (independent `rx` and `ry`),
`circle`, `ellipse`, `line`, `polyline`, and `polygon` build common shapes. Curves and arcs are flattened adaptively
(tolerance 0.1 user units, depth and segment limits). Filling closes every subpath implicitly. `bounds` returns the
bounding box of the flattened path, or `None` for an empty path.

**GR3. Fill rules and anti-aliasing.** `FillRule.NonZero` fills points whose winding number is nonzero;
`FillRule.EvenOdd` fills points crossed an odd number of times. Fills use a scanline rasterizer with four vertical
sub-scanlines per pixel and exact horizontal interval coverage, so fractional coverage produces partial alpha at
edges. Empty contours and zero-area output draw nothing.

**GR4. Paints.** A `Paint` is a solid `Rgba`, a linear gradient, a radial gradient, or an image `Pattern`. Gradient
stops are kept ordered by offset, with offsets clamped to `[0, 1]`; colors interpolate in premultiplied alpha. A
gradient with no stops is transparent, one stop is constant, and values before the first or after the last stop use
the nearest stop. `Spread.Pad` clamps, `Repeat` tiles, and `Reflect` mirrors the parameter. Linear gradients project
the user-space point onto the start-to-end axis. Radial gradients use the distance from the center divided by the
radius; with `focal(fx, fy)` the zero-radius circle starts at the focal point and grows toward the outer circle at
`(cx, cy)` with `radius` (a focal point outside the circle is clamped inside it), solving the standard two-circle
gradient equation. A `Pattern` maps user-space points through its transform's inverse and samples the image with pad,
repeat, or reflection. Sampling is bilinear by default (`PatternFilter.Bilinear`, pixel centers at integer image
coordinates); `filter(PatternFilter.Nearest)` selects nearest-neighbor sampling. Paints are evaluated in the current
canvas user space, so the canvas transform applies to gradients and patterns.

**GR5. Strokes.** A `Stroke` has a user-space width, cap (`Butt`, `Round`, `Square`), join (`Miter` with a limit
clamped to at least 1.0, `Round`, `Bevel`), and an optional dash array and offset. Width zero or less draws nothing.
The stroke outline is built as a union of segment quads, join pieces (miter clipped to the miter limit, bevel, or a
round disk), and cap pieces (butt, half-circle, or square extension); closed subpaths have no caps. Odd dash arrays
are duplicated to make dash/gap pairs; all-zero arrays draw nothing; the offset is normalized modulo the pattern
total. The outline is filled with the non-zero rule, so overlapping pieces unite. Joins and caps on a zero-length
subpath draw a round dot or square for those cap styles and nothing for butt caps.

**GR6. Porter-Duff blending.** `blend(mode, src, dst)` and canvas rasterization composite straight-alpha RGBA pixels
using premultiplied intermediates and these factors `(Fa, Fb)` for `out = S*Fa + D*Fb`: Clear `(0, 0)`, Copy
`(1, 0)`, Destination `(0, 1)`, SourceOver `(1, 1-Sa)`, DestinationOver `(1-Da, 1)`, SourceIn `(Da, 0)`,
DestinationIn `(0, Sa)`, SourceOut `(1-Da, 0)`, DestinationOut `(0, 1-Sa)`, SourceAtop `(Da, 1-Sa)`,
DestinationAtop `(1-Da, Sa)`, Xor `(1-Da, 1-Sa)`. Raster coverage scales the source alpha before blending. The
canvas fill and stroke methods default to `SourceOver`.

**GR7. Canvas.** `Canvas.new(width, height)` creates a transparent RGBA8 buffer; zero dimensions are an
`InvalidCanvas` error. `Canvas.filled` clears it to a color. `pixel`, `set_pixel` (out of bounds ignored), `clear`,
`to_image`, and `into_image` connect it to `images.Image` with `ColorType.Rgba8`. A `Transform` maps user coordinates
to device pixels, with pixel centers at `(x + 0.5, y + 0.5)`. `transform` post-multiplies the current transform,
`set_transform` replaces it, `reset_transform` restores identity, and `save`/`restore` stack transforms and clips.
`clip_path(path, rule)` intersects the clip region with a path's coverage, `clip_rect(x, y, width, height)` does the
same for a rectangle (an empty rectangle clips everything), and `reset_clip` removes it; later fills and strokes
multiply their coverage by the clip. `fill` and `stroke` use the default rule and source-over; `fill_with` and
`stroke_with` take an explicit rule or blend mode.

**GR8. SVG path data.** `parse_path_data(data)` parses the `d` attribute syntax: `M/m` (implicit extra pairs are
line-to), `L/l`, `H/h`, `V/v`, `C/c`, `S/s`, `Q/q`, `T/t`, `A/a`, and `Z/z`, with relative coordinates, command
repetition, separators (whitespace and commas), signs, decimals, and exponents. An arc's radius, rotation, and two
flags (`0` or `1`, which may be adjacent) precede its endpoint. Smooth curves reflect the previous matching control
point. Path data that does not begin with `M` or `m`, a command without arguments, a missing or malformed number,
an unknown command, or a close with no subpath is an `InvalidPath` error that names the byte offset. An empty string
parses to an empty path.

**GR9. Minimal SVG renderer.** `render_svg(text)` and `render_svg_with_size(text, width, height)` parse an SVG
document with `xml` and render it to an RGBA `images.Image`. The root must be `<svg>`; malformed XML or a wrong root
is `InvalidSvg`. The output size comes from explicit arguments, else the root `width`/`height`, else the `viewBox`,
else 300x150. A `viewBox` maps into the output with `preserveAspectRatio`: default `xMidYMid meet`, every
`xMin`/`xMid`/`xMax` and `yMin`/`yMid`/`yMax` alignment, `meet` or `slice`, and `none` (non-uniform). Supported
elements are `svg`, `g`, `a`, `switch`, `symbol`, `use` (`x`, `y`, `href`/`xlink:href`), `defs`, `path`, `rect`
(including independent `rx`/`ry` rounded corners), `circle`, `ellipse`, `line`, `polyline`, `polygon`, `text`
(built-in 6x10 monospace ASCII font; `font-size`, `text-anchor` start/middle/end), `image` (`data:` base64 URIs and
file paths; `x`/`y`/`width`/`height` and `preserveAspectRatio`), `linearGradient` and `radialGradient` (including
`fx`/`fy` focal points and `href` attribute/stop inheritance), `pattern` (`patternUnits`, `patternContentUnits`,
`patternTransform`), `clipPath` (`clip-path="url(#id)"`, compound shapes and `clip-rule`), and `mask`
(`mask="url(#id)"`, luminance by default or alpha with `mask-type="alpha"`). Unknown elements and `defs` contents
outside references are ignored. Presentation attributes, inline `style`, and `<style>` stylesheets with tag,
class, id, compound, comma-grouped, and descendant selectors support `fill`, `stroke`, `fill-opacity`,
`stroke-opacity`, `opacity`, `stroke-width`, `stroke-linecap`, `stroke-linejoin`, `stroke-miterlimit`,
`stroke-dasharray`, `stroke-dashoffset`, `fill-rule`, `font-size`, `text-anchor`, `transform` (`matrix`, `translate`,
`scale`, `rotate`, `skewX`, `skewY`), `clip-path`, `mask`, and `display`. Opacity on an element or group composites
the whole element or group offscreen, so overlapping children do not double-blend. Gradients support
`gradientUnits` `objectBoundingBox` (default) and `userSpaceOnUse`, and percentages. Colors accept `#rgb`, `#rgba`,
`#rrggbb`, `#rrggbbaa`, `rgb()`, `rgba()`, `none`, `transparent`, and common CSS names. A bad transform, path, or
size is a `GraphicsError` and an undecodable image is a `Decode` error; `width`/`height` zero is rejected.
**GR10. Image comparison.** `compare_images(actual, expected, tolerance)` compares two `images.Image` values pixel by
pixel. Images of different dimensions report `same_size = false`, `max_channel_difference = 255`, and never match.
For equal dimensions, `total_pixels` is width times height, a pixel differs when any of its four channels differs by
more than `tolerance` (0 to 255), `max_channel_difference` is the largest absolute channel delta, and
`mean_channel_difference` is the average absolute delta over all channels. `ImageDiff.matches()` is true when the
sizes are equal and no pixel differs; `images_within_tolerance` returns that boolean.

## Verification

- `packages/graphics/src/tests.ct` — geometry, paths, curves, arcs, rounded corners, fill rules, anti-aliasing,
  strokes, caps, joins, dashes, linear/radial/focal gradients, spreads, bilinear and nearest patterns, all Porter-Duff
  modes, canvas transforms/clipping/state, SVG path parsing, SVG rendering (shapes, CSS, use, patterns, clipPath,
  masks, group opacity, gradients, text, images, aspect ratio), and image comparison; run by
  `carrot test packages/graphics` and `carrot_test_driver check_source_tests graphics`.
- `tests/graphics/paths.tsv` and `tests/graphics/cases/*.svg` with `tests/graphics/refs/*.png` — path parsing and
  reference image fixtures compared with tolerance; run by `target/carrot_test_driver check_graphics`.
- `tests/s3_graphics/fixtures` — the conformance package that runs the same fixture program; CI runs it in every
  job on Linux, macOS, and Windows in debug and release.
