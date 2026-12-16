# `graphics`

Two-dimensional vector graphics and anti-aliased rasterization in pure Carrot (issue #619).

```carrot
use graphics
use graphics.{Canvas, LinearGradient, LineCap, LineJoin, Paint, Path, Rgba, Stroke, render_svg}

fn main() {
    let mut canvas = Canvas.filled(64, 64, Rgba.rgb(18, 24, 32)).unwrap()
    let gradient = LinearGradient.new(4.0, 4.0, 60.0, 4.0)
        .stop(0.0, Rgba.rgb(255, 90, 40))
        .stop(1.0, Rgba.rgb(40, 120, 255))
    canvas.fill(&Path.round_rect(4.0, 4.0, 56.0, 28.0, 6.0), &Paint.linear(gradient))
    canvas.stroke(
        &Path.circle(32.0, 46.0, 12.0),
        &Paint.rgb(255, 255, 255),
        &Stroke.new(2.0).cap(LineCap.Round).join(LineJoin.Round),
    )

    let svg = "<svg width=\"16\" height=\"16\"><rect width=\"16\" height=\"16\" fill=\"#2b6cb0\"/></svg>"
    let rendered = render_svg(svg).unwrap()
    println("{}x{} svg {}", canvas.width(), canvas.height(), rendered.width())
}
```

## Features

- **Geometry.** `Point`, `Rect`, and affine `Transform` with translation, scale, rotation, skew, composition, and
  inversion.
- **Paths.** Move, line, quadratic and cubic Bézier curves, and SVG-style elliptical arcs, plus rectangle, rounded
  rectangle, circle, ellipse, line, polyline, and polygon constructors. Curves flatten adaptively for drawing and
  bounds.
- **Fills and strokes.** Non-zero and even-odd fill rules; butt, round, and square caps; miter (with limit), round,
  and bevel joins; and dashed strokes with an offset.
- **Paints.** Solid colors, linear and radial gradients (with focal points, sorted stops, pad/repeat/reflect spreads,
  and href inheritance in SVG), transformed image patterns with bilinear (default) or nearest filtering, and
- **Rasterizer and blending.** An anti-aliased scanline rasterizer into RGBA8 `Canvas` buffers with clipping
  (`clip_path`, `clip_rect`, `reset_clip`), all twelve Porter-Duff blending modes, source-over by default, and
  offscreen group opacity.
- **SVG.** Full SVG path data parsing (`M/L/H/V/C/S/Q/T/A/Z`, absolute and relative, repeated and scientific numbers)
  with positioned errors, and a minimal SVG renderer for shapes, groups, `<use>`, `<text>` with a built-in 5x7 ASCII
  font, `<image>` data URIs and files, CSS `<style>`/class/id/descendant rules, patterns, clip paths, masks, group
  opacity, transforms, gradient inheritance/focal points, and every `preserveAspectRatio` mode.
- **Fixtures.** Tolerance-based image comparison (`compare_images`, `ImageDiff.matches`, `images_within_tolerance`)
  for reference PNG fixtures.

## Verification

`target/carrot_test_driver check_graphics` runs the package's unit and doc tests in debug and release, builds a
program with `use graphics` to check the official pin, and runs the fixture program over
`tests/graphics/paths.tsv` and the reference images in `tests/graphics/refs/`. The conformance package
`tests/s3_graphics/fixtures` runs the same fixture program in CI.
