---
title: Vector Graphics
description: Draw anti-aliased shapes and SVG into images with the official graphics package.
---

The official `graphics` package is the drawing layer for Carrot programs: paths with lines, quadratic and cubic
Bézier curves, and arcs; affine transforms; non-zero and even-odd fills; strokes with caps, joins, and dashes;
linear and radial gradients; image patterns; and an anti-aliased scanline rasterizer with Porter-Duff blending. It
can render SVG path data and a minimal subset of SVG documents, and compare images with a per-channel tolerance.

## Draw into a canvas

A `Canvas` is an RGBA8 surface. Coordinates map to pixels through its current transform, with pixel centers at
`(x + 0.5, y + 0.5)`. Fill a path with a `Paint` and stroke it with a `Stroke`; the default fill rule is non-zero and
the default blend mode is source-over.

```carrot
use graphics.{Canvas, FillRule, LinearGradient, LineCap, LineJoin, Paint, Path, Rgba, Stroke}

fn main() {
    let mut canvas = Canvas.filled(48, 48, Rgba.rgb(18, 24, 32)).unwrap()
    let gradient = LinearGradient.new(4.0, 4.0, 44.0, 4.0)
        .stop(0.0, Rgba.rgb(255, 90, 40))
        .stop(1.0, Rgba.rgb(40, 120, 255))
    canvas.fill(&Path.round_rect(4.0, 4.0, 40.0, 16.0, 4.0), &Paint.linear(gradient))
    let stroke = Stroke.new(2.5).cap(LineCap.Round).join(LineJoin.Round).dash([4.0, 2.0])
    canvas.stroke(&Path.circle(24.0, 34.0, 8.0), &Paint.rgb(255, 220, 80), &stroke)
    canvas.fill(
        &Path.rect(8.0, 8.0, 8.0, 8.0),
        &Paint.solid(Rgba.new(255, 255, 255, 128)),
    )
    let image = canvas.to_image()
    println("{}x{}", image.width(), image.height())
}
```

Use `Canvas.fill_with` and `Canvas.stroke_with` for a specific `FillRule` (`NonZero`, `EvenOdd`) or `BlendMode`
(`SourceOver`, `Copy`, `Xor`, `DestinationOut`, and the other Porter-Duff operations). `Canvas.clip_path`,
`clip_rect`, and `reset_clip` control clipping; `save` and `restore` stack both transforms and clipping. `transform`,
`set_transform`, and `reset_transform` manage affine transforms.

## Paints and patterns

`Paint` holds a solid `Rgba`, a `LinearGradient`, a `RadialGradient`, or an image `Pattern`. Gradients keep their
stops sorted and support `Spread.Pad`, `Spread.Repeat`, and `Spread.Reflect`; radial gradients support `focal(fx, fy)`
to move the bright center. A pattern tiles an `images.Image` through its transform and spread mode and samples
bilinearly by default (`filter(PatternFilter.Nearest)` for pixel-exact tiling).

```carrot
use graphics.{Canvas, Paint, Path, Pattern, RadialGradient, Rgba, Spread}
use images.Image

fn main() {
    let tile = Image.filled(4, 4, Rgba.rgb(30, 60, 90)).unwrap()
    let pattern = Paint.pattern(Pattern.new(tile).spread(Spread.Repeat))
    let radial = RadialGradient.new(16.0, 16.0, 12.0)
        .stop(0.0, Rgba.white())
        .stop(1.0, Rgba.rgb(160, 0, 80))
    let mut canvas = Canvas.new(32, 32).unwrap()
    canvas.fill(&Path.rect(0.0, 0.0, 32.0, 32.0), &pattern)
    canvas.fill(&Path.circle(16.0, 16.0, 12.0), &Paint.radial(radial))
    println("pixel {}", canvas.pixel(16, 16).unwrap().r)
}
```

## SVG

`parse_path_data` parses the SVG `d` attribute syntax, including relative commands, repeated commands, smooth curves,
and arcs. `render_svg` and `render_svg_with_size` parse an SVG document with the `xml` package and render the
supported subset: all basic shapes (including elliptical rounded rectangles), `g`, `use`, `text` with a built-in
5x7 ASCII font, `image` from data URIs or files, transforms, CSS `<style>` rules with tag/class/id/descendant
selectors, linear and radial gradients with focal points and `href` inheritance, patterns, clip paths, masks, group
opacity, and every `preserveAspectRatio` mode. Unknown elements are ignored, so ordinary SVG metadata does not stop
rendering.

```carrot
use graphics.{Rgba, parse_path_data, render_svg}

fn main() {
    let mut path = parse_path_data("M 0 0 L 10 0 L 10 10 Z").unwrap()
    assert_eq(path.command_count(), 4)
    let svg = "<svg width=\"16\" height=\"16\"><rect width=\"16\" height=\"16\" fill=\"#2b6cb0\"/></svg>"
    let image = render_svg(svg).unwrap()
    assert_eq(image.get_pixel(8, 8).unwrap(), Rgba.rgb(43, 108, 176))
    path = parse_path_data("M 0 0 Q 5 10 10 0").unwrap()
    println("bounds {}x{}", path.bounds().unwrap().width, path.bounds().unwrap().height)
}
```

## Compare reference images

`compare_images` compares two `images.Image` values channel by channel with a tolerance from 0 to 255. The
`ImageDiff` reports whether the sizes match, how many pixels differ, and the largest and mean channel differences.

```carrot
use graphics.{Rgba, compare_images}
use images.Image

fn main() {
    let a = Image.filled(4, 4, Rgba.rgb(20, 40, 60)).unwrap()
    let b = Image.filled(4, 4, Rgba.rgb(22, 40, 60)).unwrap()
    let diff = compare_images(&a, &b, 2)
    assert(diff.matches())
    assert_eq(diff.max_channel_difference, 2)
    println("mean {}", diff.mean_channel_difference)
}
```
