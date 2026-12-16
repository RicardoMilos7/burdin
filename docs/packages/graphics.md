# graphics

Two-dimensional vector graphics and anti-aliased rasterization in pure Carrot (issue #619): paths, curves, arcs, affine transforms, fills, strokes, gradients, image patterns, Porter-Duff blending, SVG path data parsing, a minimal SVG renderer, and tolerance-based image comparison.

Version `0.1.0`. Use it with `use graphics`; it is an official package, so `carrot.toml` needs no entry for it. The package's own guide is [`packages/graphics/README.md`](../../packages/graphics/README.md).

## Requirements

Nothing beyond the compiler. The package uses the official `images` package for raster images and PNG fixtures, `math` for numeric tolerances, and `xml` for SVG documents.

## Worked example

Draws a gradient rounded rectangle, a stroked circle, an SVG path, and a clipped radial gradient into an RGBA canvas, then turns it into an `images.Image`.

```carrot
use graphics.{Canvas, LinearGradient, LineCap, LineJoin, Paint, Path, Rgba, RadialGradient, Stroke, render_svg}

fn main() {
    let mut canvas = Canvas.filled(64, 64, Rgba.rgb(18, 24, 32)).unwrap()
    let gradient = LinearGradient.new(4.0, 4.0, 60.0, 4.0)
        .stop(0.0, Rgba.rgb(255, 90, 40))
        .stop(1.0, Rgba.rgb(40, 120, 255))
    canvas.fill(&Path.rounded_rect(4.0, 4.0, 56.0, 28.0, 8.0, 4.0), &Paint.linear(gradient))
    canvas.stroke(
        &Path.circle(32.0, 46.0, 12.0),
        &Paint.rgb(255, 255, 255),
        &Stroke.new(2.0).cap(LineCap.Round).join(LineJoin.Round),
    )
    canvas.save()
    canvas.clip_rect(20.0, 34.0, 24.0, 24.0)
    let radial = RadialGradient.new(32.0, 46.0, 14.0)
        .focal(28.0, 42.0)
        .stop(0.0, Rgba.white())
        .stop(1.0, Rgba.rgb(160, 0, 80))
    canvas.fill(&Path.circle(32.0, 46.0, 12.0), &Paint.radial(radial))
    canvas.restore()
    let star = graphics.parse_path_data("M 32 10 L 36 20 L 46 20 L 38 27 L 41 37 L 32 31 L 23 37 L 26 27 L 18 20 L 28 20 Z").unwrap()
    canvas.fill(&star, &Paint.rgb(250, 220, 70))
    let image = canvas.to_image()
    assert_eq(image.width(), 64)

    let svg = "<svg width=\"16\" height=\"16\"><rect width=\"16\" height=\"16\" fill=\"#2b6cb0\"/></svg>"
    let rendered = render_svg(svg).unwrap()
    assert_eq(rendered.get_pixel(8, 8).unwrap(), Rgba.rgb(43, 108, 176))
    println("rendered {}x{}", image.width(), image.height())
}
```

Save it as `main.ct` and run it with `carrot run main.ct`, or copy the body into a package that uses `graphics`. Every example in the package's doc comments is also compiled and run by `carrot test --doc`.

## Surface

Every public item and public method, in source order. Names are shown as `carrot doc` shows them: an item is `module.Name`, and the package root re-exports them (`use graphics.{Canvas, Path, Paint, ...}`). Each row's summary is the first sentence of the item's doc comment; the full text and the examples are on the generated site.

| Item | Signature | Summary |
| --- | --- | --- |
| `compare.ImageDiff` | `struct ImageDiff : Clone, Debug` | The result of comparing two images channel by channel. |
| `compare.ImageDiff.matches` | `fn matches(&self): bool` | Whether the images have the same size and every channel is within the tolerance. |
| `compare.compare_images` | `fn compare_images(actual: &Image, expected: &Image, tolerance: u8): ImageDiff` | Compares `actual` against `expected` with a per-channel tolerance of `tolerance` (0 to 255). |
| `compare.images_within_tolerance` | `fn images_within_tolerance(actual: &Image, expected: &Image, tolerance: u8): bool` | Whether `actual` matches `expected` within the per-channel `tolerance`. |
| `errors.GraphicsError` | `error enum GraphicsError : Clone, Eq, Debug` | Errors returned by path parsing, SVG parsing, and canvas operations. |
| `geometry.Point` | `struct Point : Copy, Clone, Debug` | A point in two-dimensional space. |
| `geometry.Point.new` | `fn new(x: f64, y: f64): Point` | A point at `(x, y)`. |
| `geometry.Point.zero` | `fn zero(): Point` | The origin, `(0, 0)`. |
| `geometry.Point.add` | `fn add(&self, other: &Point): Point` | This point plus `other`. |
| `geometry.Point.sub` | `fn sub(&self, other: &Point): Point` | This point minus `other`. |
| `geometry.Point.scale` | `fn scale(&self, factor: f64): Point` | The point scaled by `factor`. |
| `geometry.Point.distance` | `fn distance(&self, other: &Point): f64` | The Euclidean distance to `other`. |
| `geometry.Point.lerp` | `fn lerp(&self, other: &Point, t: f64): Point` | Linear interpolation: `t = 0` gives `self` and `t = 1` gives `other`. |
| `geometry.Point.transform` | `fn transform(&self, transform: &Transform): Point` | This point mapped through `transform`. |
| `geometry.Point.approx_eq` | `fn approx_eq(&self, other: &Point, tolerance: f64): bool` | Whether every coordinate differs from `other` by at most `tolerance`. |
| `geometry.Rect` | `struct Rect : Copy, Clone, Debug` | An axis-aligned rectangle, with `width` and `height` non-negative. |
| `geometry.Rect.new` | `fn new(x: f64, y: f64, width: f64, height: f64): Rect` | A rectangle at `(x, y)` with the given size. |
| `geometry.Rect.right` | `fn right(&self): f64` | The right edge (`x + width`). |
| `geometry.Rect.bottom` | `fn bottom(&self): f64` | The bottom edge (`y + height`). |
| `geometry.Rect.is_empty` | `fn is_empty(&self): bool` | Whether the rectangle has zero or negative width or height. |
| `geometry.Rect.contains` | `fn contains(&self, point: &Point): bool` | Whether `point` lies inside or on the boundary. |
| `geometry.Rect.union` | `fn union(&self, other: &Rect): Rect` | The smallest rectangle containing both `self` and `other`. |
| `geometry.Rect.intersection` | `fn intersection(&self, other: &Rect): Option<Rect>` | The overlap of `self` and `other`, or `Option.None` when they do not overlap. |
| `geometry.Rect.expanded` | `fn expanded(&self, margin: f64): Rect` | This rectangle grown by `margin` on every side. |
| `geometry.Transform` | `struct Transform : Copy, Clone, Debug` | A two-dimensional affine transform: `x' = a*x + c*y + e`, `y' = b*x + d*y + f`. |
| `geometry.Transform.identity` | `fn identity(): Transform` | The identity transform. |
| `geometry.Transform.translate` | `fn translate(tx: f64, ty: f64): Transform` | A translation by `(tx, ty)`. |
| `geometry.Transform.scale` | `fn scale(sx: f64, sy: f64): Transform` | A scale by `(sx, sy)`. |
| `geometry.Transform.scale_uniform` | `fn scale_uniform(factor: f64): Transform` | A uniform scale by `factor`. |
| `geometry.Transform.rotate` | `fn rotate(radians: f64): Transform` | A rotation by `radians` around the origin. |
| `geometry.Transform.rotate_deg` | `fn rotate_deg(degrees: f64): Transform` | A rotation by `degrees` around the origin. |
| `geometry.Transform.rotate_about` | `fn rotate_about(radians: f64, cx: f64, cy: f64): Transform` | A rotation by `radians` around `(cx, cy)`. |
| `geometry.Transform.skew` | `fn skew(kx: f64, ky: f64): Transform` | A skew by `kx` and `ky` radians. |
| `geometry.Transform.mul` | `fn mul(&self, other: &Transform): Transform` | The transform that applies `other` first and then `self`. |
| `geometry.Transform.apply` | `fn apply(&self, point: &Point): Point` | Maps `point` through this transform. |
| `geometry.Transform.inverse` | `fn inverse(&self): Option<Transform>` | The inverse transform, or `Option.None` when it is singular. |
| `geometry.Transform.is_identity` | `fn is_identity(&self, tolerance: f64): bool` | Whether this is the identity transform within `tolerance`. |
| `geometry.Path` | `struct Path : Clone, Debug` | A resolution-dependent vector path: move, line, quadratic and cubic Bezier, and elliptical arc commands. |
| `geometry.Path.new` | `fn new(): Path` | An empty path with no current point. |
| `geometry.Path.move_to` | `fn move_to(&mut self, x: f64, y: f64)` | Starts a new subpath at `(x, y)`. |
| `geometry.Path.line_to` | `fn line_to(&mut self, x: f64, y: f64)` | Adds a line segment from the current point to `(x, y)`. |
| `geometry.Path.quad_to` | `fn quad_to(&mut self, cx: f64, cy: f64, x: f64, y: f64)` | Adds a quadratic Bezier curve from the current point with control `(cx, cy)` to `(x, y)`. |
| `geometry.Path.cubic_to` | `fn cubic_to(&mut self, c1x: f64, c1y: f64, c2x: f64, c2y: f64, x: f64, y: f64)` | Adds a cubic Bezier curve with controls `(c1x, c1y)` and `(c2x, c2y)` to `(x, y)`. |
| `geometry.Path.arc_to` | `fn arc_to(&mut self, rx: f64, ry: f64, rotation_deg: f64, large_arc: bool, sweep: bool, x: f64, y: f64)` | Adds an SVG-style elliptical arc from the current point to `(x, y)`. |
| `geometry.Path.close` | `fn close(&mut self)` | Closes the current subpath back to its start. |
| `geometry.Path.rect` | `fn rect(x: f64, y: f64, width: f64, height: f64): Path` | An axis-aligned rectangle. |
| `geometry.Path.round_rect` | `fn round_rect(x: f64, y: f64, width: f64, height: f64, r: f64): Path` | A rectangle with rounded corners of radius `r`. |
| `geometry.Path.rounded_rect` | `fn rounded_rect(x: f64, y: f64, width: f64, height: f64, rx_in: f64, ry_in: f64): Path` | A rectangle with independently rounded horizontal radius `rx` and vertical radius `ry`. |
| `geometry.Path.circle` | `fn circle(cx: f64, cy: f64, r: f64): Path` | A circle centred at `(cx, cy)` with radius `r`. |
| `geometry.Path.ellipse` | `fn ellipse(cx: f64, cy: f64, rx: f64, ry: f64): Path` | An ellipse centred at `(cx, cy)` with radii `rx` and `ry`. |
| `geometry.Path.line` | `fn line(x1: f64, y1: f64, x2: f64, y2: f64): Path` | A line from `(x1, y1)` to `(x2, y2)`. |
| `geometry.Path.polygon` | `fn polygon<const N: usize>(points: [Point; N]): Path` | A closed polygon through `points`. |
| `geometry.Path.polyline` | `fn polyline<const N: usize>(points: [Point; N]): Path` | An open polyline through `points`. |
| `geometry.Path.is_empty` | `fn is_empty(&self): bool` | Whether the path has no commands. |
| `geometry.Path.command_count` | `fn command_count(&self): usize` | The number of path commands. |
| `geometry.Path.bounds` | `fn bounds(&self): Option<Rect>` | The tight bounding box of the path after flattening its curves, or `Option.None` when empty. |
| `paint.Spread` | `enum Spread : Copy, Clone, Eq, Debug` | What happens outside the ends or radius of a gradient or pattern. |
| `paint.GradientStop` | `struct GradientStop : Copy, Clone, Debug` | One color stop of a gradient. |
| `paint.GradientStop.new` | `fn new(offset: f64, color: Rgba): GradientStop` | A stop at `offset` with `color`. |
| `paint.LinearGradient` | `struct LinearGradient : Clone, Debug` | A linear gradient from `(x0, y0)` to `(x1, y1)`. |
| `paint.LinearGradient.new` | `fn new(x0: f64, y0: f64, x1: f64, y1: f64): LinearGradient` | A gradient from `(x0, y0)` to `(x1, y1)` with no stops yet. |
| `paint.LinearGradient.stop` | `fn stop(self, offset: f64, color: Rgba): LinearGradient` | Adds a color stop, keeping the stops ordered by offset. |
| `paint.LinearGradient.spread` | `fn spread(self, spread: Spread): LinearGradient` | How colors continue outside the gradient. |
| `paint.LinearGradient.stop_count` | `fn stop_count(&self): usize` | The number of color stops. |
| `paint.RadialGradient` | `struct RadialGradient : Clone, Debug` | A radial gradient centered at `(cx, cy)` with outer `radius`. |
| `paint.RadialGradient.new` | `fn new(cx: f64, cy: f64, radius: f64): RadialGradient` | A gradient centered at `(cx, cy)` reaching `radius`. |
| `paint.RadialGradient.focal` | `fn focal(self, fx: f64, fy: f64): RadialGradient` | Sets the focal point where the zero-radius end of the gradient starts; the outer edge is still the circle at `(cx, cy)` with `radius`. |
| `paint.RadialGradient.stop` | `fn stop(self, offset: f64, color: Rgba): RadialGradient` | Adds a color stop, keeping the stops ordered by offset. |
| `paint.RadialGradient.spread` | `fn spread(self, spread: Spread): RadialGradient` | How colors continue outside the outer radius. |
| `paint.RadialGradient.stop_count` | `fn stop_count(&self): usize` | The number of color stops. |
| `paint.PatternFilter` | `enum PatternFilter : Copy, Clone, Eq, Debug` | How a pattern samples the image between pixel centers. |
| `paint.Pattern` | `struct Pattern : Clone, Debug` | An image used as a repeating, reflecting, or clamped pattern. |
| `paint.Pattern.new` | `fn new(image: Image): Pattern` | A pattern that tiles `image` with its top-left corner at user-space `(0, 0)`. |
| `paint.Pattern.transform` | `fn transform(self, transform: Transform): Pattern` | Maps user-space coordinates into the image with `transform`. |
| `paint.Pattern.spread` | `fn spread(self, spread: Spread): Pattern` | How samples outside the image are chosen. |
| `paint.Pattern.filter` | `fn filter(self, filter: PatternFilter): Pattern` | Chooses nearest-neighbor or bilinear sampling between pixels. |
| `paint.Pattern.width` | `fn width(&self): u32` | The image width in pixels. |
| `paint.Pattern.height` | `fn height(&self): u32` | The image height in pixels. |
| `paint.Paint` | `enum Paint : Clone, Debug` | What fills or strokes a shape: a solid color, a gradient, or an image pattern. |
| `paint.Paint.solid` | `fn solid(color: Rgba): Paint` | A solid-colored paint. |
| `paint.Paint.rgb` | `fn rgb(r: u8, g: u8, b: u8): Paint` | An opaque solid color from 8-bit red, green, and blue components. |
| `paint.Paint.linear` | `fn linear(gradient: LinearGradient): Paint` | A linear-gradient paint. |
| `paint.Paint.radial` | `fn radial(gradient: RadialGradient): Paint` | A radial-gradient paint. |
| `paint.Paint.pattern` | `fn pattern(pattern: Pattern): Paint` | An image-pattern paint. |
| `paint.Paint.is_solid` | `fn is_solid(&self): bool` | Whether this paint is a solid color. |
| `paint.Paint.is_gradient` | `fn is_gradient(&self): bool` | Whether this paint is a linear or radial gradient. |
| `paint.Paint.is_pattern` | `fn is_pattern(&self): bool` | Whether this paint is an image pattern. |
| `raster.FillRule` | `enum FillRule : Copy, Clone, Eq, Debug` | Which points count as inside a filled path. |
| `raster.BlendMode` | `enum BlendMode : Copy, Clone, Eq, Debug` | A Porter-Duff compositing operation. |
| `raster.blend` | `fn blend(mode: BlendMode, src: Rgba, dst: Rgba): Rgba` | Composites `src` over `dst` with `mode` (both straight-alpha RGBA pixels). |
| `raster.Canvas` | `struct Canvas` | A two-dimensional RGBA8 drawing surface: paths filled and stroked with anti-aliasing, gradients, patterns, and Porter-Duff blending. |
| `raster.Canvas.new` | `fn new(width: u32, height: u32): Result<Canvas, GraphicsError>` | A transparent `width` by `height` RGBA8 canvas. |
| `raster.Canvas.filled` | `fn filled(width: u32, height: u32, color: Rgba): Result<Canvas, GraphicsError>` | A `width` by `height` canvas filled with `color`. |
| `raster.Canvas.width` | `fn width(&self): u32` | The canvas width in pixels. |
| `raster.Canvas.height` | `fn height(&self): u32` | The canvas height in pixels. |
| `raster.Canvas.to_image` | `fn to_image(&self): Image` | The canvas as an `images.Image` with `ColorType.Rgba8`. |
| `raster.Canvas.into_image` | `fn into_image(self): Image` | Consumes the canvas and returns its pixels as an `images.Image`. |
| `raster.Canvas.pixel` | `fn pixel(&self, x: u32, y: u32): Option<Rgba>` | Reads a pixel, or `Option.None` when `(x, y)` is out of bounds. |
| `raster.Canvas.set_pixel` | `fn set_pixel(&mut self, x: u32, y: u32, color: Rgba)` | Replaces a pixel; out-of-bounds coordinates are ignored. |
| `raster.Canvas.clear` | `fn clear(&mut self, color: Rgba)` | Fills every pixel with `color`, ignoring the current transform. |
| `raster.Canvas.current_transform` | `fn current_transform(&self): Transform` | The transform applied to subsequent paths, paints, and strokes. |
| `raster.Canvas.transform` | `fn transform(&mut self, other: &Transform)` | Post-multiplies the current transform: `other` applies to coordinates first, then the existing transform. |
| `raster.Canvas.set_transform` | `fn set_transform(&mut self, transform: &Transform)` | Replaces the current transform. |
| `raster.Canvas.reset_transform` | `fn reset_transform(&mut self)` | Restores the identity transform. |
| `raster.Canvas.save` | `fn save(&mut self)` | Saves the current transform on a stack. |
| `raster.Canvas.restore` | `fn restore(&mut self)` | Restores the transform saved most recently; leaves it unchanged when nothing was saved. |
| `raster.Canvas.clip_path` | `fn clip_path(&mut self, path: &Path, rule: FillRule)` | Intersects the current clip region with `path` filled by `rule`. |
| `raster.Canvas.clip_rect` | `fn clip_rect(&mut self, x: f64, y: f64, width: f64, height: f64)` | Intersects the current clip region with an axis-aligned rectangle expressed in user coordinates. |
| `raster.Canvas.reset_clip` | `fn reset_clip(&mut self)` | Removes the current clip region. |
| `raster.Canvas.fill` | `fn fill(&mut self, path: &Path, paint: &Paint)` | Fills `path` with `paint` using the non-zero rule and source-over blending. |
| `raster.Canvas.fill_with` | `fn fill_with(&mut self, path: &Path, paint: &Paint, rule: FillRule, mode: BlendMode)` | Fills `path` with `paint`, a fill rule, and a Porter-Duff blend mode. |
| `raster.Canvas.stroke` | `fn stroke(&mut self, path: &Path, paint: &Paint, style: &Stroke)` | Strokes `path` with `paint` and `style`, using source-over blending. |
| `raster.Canvas.stroke_with` | `fn stroke_with(&mut self, path: &Path, paint: &Paint, style: &Stroke, mode: BlendMode)` | Strokes `path` with `paint`, `style`, and a Porter-Duff blend mode. |
| `stroke.LineCap` | `enum LineCap : Copy, Clone, Eq, Debug` | How the open end of a stroke is drawn. |
| `stroke.LineJoin` | `enum LineJoin : Copy, Clone, Eq, Debug` | How two stroke segments meet at a vertex. |
| `stroke.Stroke` | `struct Stroke : Clone, Debug` | The outline of a stroked path. |
| `stroke.Stroke.new` | `fn new(width: f64): Stroke` | A solid stroke of `width` with butt caps and miter joins. |
| `stroke.Stroke.cap` | `fn cap(self, cap: LineCap): Stroke` | Sets the cap style. |
| `stroke.Stroke.join` | `fn join(self, join: LineJoin): Stroke` | Sets the join style. |
| `stroke.Stroke.miter_limit` | `fn miter_limit(self, limit: f64): Stroke` | Sets the miter limit (must be at least `1.0`). |
| `stroke.Stroke.dash` | `fn dash<const N: usize>(self, lengths: [f64; N]): Stroke` | Sets the dash and gap pattern. |
| `stroke.Stroke.dash_offset` | `fn dash_offset(self, offset: f64): Stroke` | Sets the distance into the dash pattern where drawing starts. |
| `stroke.Stroke.is_dashed` | `fn is_dashed(&self): bool` | Whether the stroke has a non-empty dash pattern. |
| `svg.parse_path_data` | `fn parse_path_data(data: str): Result<Path, GraphicsError>` | Parses SVG path data (`d` attribute syntax): `M/m`, `L/l`, `H/h`, `V/v`, `C/c`, `S/s`, `Q/q`, `T/t`, `A/a`, `Z/z`. |
| `svg.render_svg` | `fn render_svg(text: str): Result<Image, GraphicsError>` | Parses and renders an SVG document to an RGBA image, using its `width`/`height` or `viewBox` size. |
| `svg.render_svg_with_size` | `fn render_svg_with_size(text: str, width: u32, height: u32): Result<Image, GraphicsError>` | Parses and renders an SVG document into an image of exactly `width` by `height` pixels. |

## Verification

`carrot_test_driver check_graphics` runs the package's unit and doc tests in debug and release, builds a program with `use graphics`, checks its official pin in `carrot.lock`, and runs the fixture program over `tests/graphics/paths.tsv` and the SVG/PNG reference images in `tests/graphics/cases` and `tests/graphics/refs` with tolerance-based `compare_images`. The conformance case `tests/s3_graphics/fixtures` runs the same fixture program in every CI job. Run it with `target/carrot_test_driver check_graphics`.
