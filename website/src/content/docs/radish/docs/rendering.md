---
title: Drawing and custom widgets
description: Draw in local coordinates, extend Radish with typed widgets, and measure what changes between frames.
---

Start with ordinary elements for buttons, labels and input. For a graph, meter
or map, choose the smallest extension point that fits:

| API | Use it when |
| --- | --- |
| `canvas` | Drawing depends on the model or the available space. |
| `picture` | The same drawing appears repeatedly, like a logo or icon. |
| `custom` | The control needs its own sizing, input handling and accessibility information. |

## Draw in the space you receive

This meter requests 180 × 24 logical pixels. Its draw function uses the
actual allocation, so it still works if the parent makes it narrower.
The accessible name gives the value without relying on color.

```carrot
use radish.{Renderer, Tree, canvas}

fn main() {
    let meter = canvas<i32>(180.0, 24.0, |frame, area| {
        let radius = area.height / 2.0
        frame.rect(0.0, 0.0, area.width, area.height, radius, 0xdce9e5ff)
        frame.rect(0.0, 0.0, area.width * 0.75, area.height, radius, 0x126b56ff)
    }).named("Storage: 75% used")

    let mut scene = Tree<i32>.new(180.0, 24.0)
    scene.rebuild(meter)
    let mut renderer = Renderer.new()
    renderer.paint(&scene, 360, 48, 2.0)
    let image = renderer.image().unwrap()
    assert_eq(image.width(), 360)
    assert_eq(image.get_pixel(10, 24).unwrap().g, 107)
}
```

The example paints into an image without opening a window. A desktop app
returns the same element from `view`. Do not multiply coordinates inside a
canvas by the display scale: Radish already applies it. Colors are straight
alpha in `0xRRGGBBAA` order, so `0xff000080` is half-transparent red.

- `save` and `restore` bracket `translate`, uniform `scale` and rectangular
  `clip`. An inner clip can only reduce the visible area.
- `path` and `stroke` accept `graphics.Path` and `graphics.Paint`. A path is
  rasterized into a clipped texture. For a static path, record it once in a
  `DisplayList` and use `picture<Msg>(Shared.new(drawing))`.
- `TextAtlas.text` draws a shaped line at a **baseline**, not the top left.
  Use the bundled font for reproducible tests; call `use_system_fonts(true)`
  for desktop typography. Keep the atlas between drawings when practical.
- `image` draws an immutable image. Use `texture` and `sprite` to select
  regions of a shared sprite sheet. For a normal image element, register
  the asset once with `Renderer.register_image` and choose a `Fit`.
- Draw `shadow` **before** its foreground rectangle, leaving room inside the
  canvas for the halo. `ShadowCache` reuses masks at different sizes.
  `blurred` returns a new image; pad its input to keep a halo beyond the edges.

The harvest example combines bars, a stroked target line and labels. From
the repository root, run it interactively or export the same view to PNG:

```shell
carrot run packages/radish/examples/chart.ct
carrot run packages/radish/examples/chart.ct -- harvest.png
```

## Keep the colors in a native glyph

Call `renderer.set_color_budget(1048576)` to let a window retain up to
1 MiB of native RGBA glyphs. This is opt-in: zero uses only the ordinary
tinted coverage masks. Color glyphs keep their own RGB and honor the text
opacity. A face without supported color output still uses its mask at the
same advance, so changing the budget doesn't move carets.

For a custom drawing, pin a face at the **physical** size you need:

```carrot
use fonts.Font
use radish.{DisplayList, TextAtlas}

fn main() {
    let mut atlas = TextAtlas.with_font(Font.system(32.0))
    let _ = atlas.set_color_budget(1048576)
    let mut frame = DisplayList.new(80, 48, 0xffffffff)
    frame.scale(1.25)
    let _ = atlas.text(&mut frame, "👩‍💻", 8.0, 22.4, 25.6, 0x232327ff)
    assert(atlas.color_bytes() <= 1048576)
}
```

Here 25.6 logical pixels at 1.25× select the 32-pixel face. Use
`Font.from_bytes` instead of `Font.system` for reproducible artwork.
The [native font path](../../../guide/fonts/#draw-a-native-color-glyph)
targets FreeType's COLR v0/CPAL renderer, not bitmap-only emoji strikes,
SVG or COLR v1 paint graphs. The cache counts up to 512 color tiles,
including padding for fractional placement. It excludes coverage pages,
provider scratch and images still held by older frames.

## Handle input without changing the model during paint

A widget measures a preferred size and receives a local allocation. Its
`layout` method picks a drawing region **inside** that allocation. Paint
reacts to transient state. Input produces a message that the app handles
in `update`; returning `Option.None` lets the event bubble.

```carrot
use radish.{DisplayList, Input, Limits, Rect, Widget, WidgetInfo, WidgetState, custom}

struct Swatch { color: u32 }

Swatch : Widget<i32> {
    fn measure(&self, limits: Limits): (f64, f64) {
        (limits.max_width.min(40.0), limits.max_height.min(40.0))
    }

    fn layout(&self, available: Rect): Rect { available }

    fn paint(&self, frame: &mut DisplayList, r: Rect, state: WidgetState) {
        let border: u32 = if state.focused { 0x222222ff } else { 0xdde1e8ff }
        frame.rect(r.x, r.y, r.width, r.height, 8.0, border)
        frame.rect(r.x + 3.0, r.y + 3.0, r.width - 6.0, r.height - 6.0, 5.0, self.color)
    }

    fn event(&self, input: Input): Option<i32> {
        if let Input.Activate = input { return Option.Some(1) }
        Option.None
    }

    fn accessibility(&self): WidgetInfo {
        let mut info = WidgetInfo.new("Select teal")
        info.focusable = true
        info
    }
}

fn main() {
    let limits = Limits.new(24.0, 24.0, 48.0, 48.0)
    let teal = custom<Swatch, i32>(Swatch { color: 0x126b56ff }, limits)
    assert_eq(teal.preferred_width, 40.0)
}
```

Use `Input.Activate` for ordinary activation rather than handling a pointer
release and a keypress separately. Raw pointer input uses logical **window**
coordinates; the paint callback uses **local** coordinates.

## Check which work you saved

Keep one renderer per window and retain the same target. On a repeated
frame, inspect `renderer.stats.drawn` and `renderer.stats.batches`; both
should be zero when every command and image is unchanged. GPU draws that
switch textures still share one render submission (`renderer.stats.submissions`).
Check `renderer.stats.uploaded_bytes` for unexpected image transfers and
`renderer.stats.damaged_area(scale)` for the logical area repainted.
A small moving object can still cause a large redraw if it travels far:
the damage rectangle covers both its old and new positions.

Use `.memo(revision)` for a stable, expensive subtree. In particular,
`canvas<Msg>(width, height, paint).memo(revision)` lets Radish skip calling
`paint` entirely on an unchanged frame. Increment the revision whenever
data captured by the callback changes; do not rely on paint for side effects.
The renderer can also invalidate the layer for interaction state, scale,
clipping and color changes. Check
`renderer.cache_hits` before assuming memoization helped. Cached pixels
cost four bytes per physical pixel; set `renderer.layer_budget_bytes` to
limit them, or set it to zero to compare direct drawing.

If two cursor blinks are far apart, `renderer.stats.damaged_area(scale)` can
span nearly the whole window. Check `renderer.stats.repainted_area(scale)`
for the actual redraw and `renderer.stats.damage_regions` for the number of
rectangles. Radish keeps up to eight disjoint regions before falling back to
one bounding box. They still share one GPU submission.

## Repeat the performance probes

From the repository root, use the same release compiler and GPU adapter for
both paths. The atlas and alpha-damage probes wait for GPU completion and
compare pixels; a CPU timer around submission alone doesn't measure GPU work.

```shell
LP_NUM_THREADS=2 carrot run packages/radish/benchmarks/atlas_switches.ct --release
LP_NUM_THREADS=2 carrot run packages/radish/benchmarks/alpha_damage.ct --release
LP_NUM_THREADS=2 carrot run packages/radish/benchmarks/sparse_damage.ct --release
LP_NUM_THREADS=2 carrot run packages/radish/benchmarks/texture_reorder.ct --release
LP_NUM_THREADS=2 carrot run packages/radish/benchmarks/texture_scroll.ct --release
carrot run packages/fonts/benchmarks/editor.ct --release
```

On one Linux cloud runner using Mesa's software Vulkan adapter, the atlas
switch probe took **37.9 ms to 6.2 ms** per four frames after batching.
The separate translucent damage probe took **8.13 ms to 2.29 ms** per
eight frames when it reused the render target and repainted just the moving
cursor's old and new area. For two tiny changes on opposite sides, the
sparse probe repaints **288 pixels instead of 307,200**, reducing the Linux
software Vulkan sample from **18.23 ms to 2.43 ms** per eight frames.

The thumbnail probe moves one of 48 resident images from last to first
and back. Over eight frames, source texture uploads fell from **24 MiB to
zero**, with the same 384 draws and eight submissions. Across five paired
release runs on Mesa llvmpipe, the median fell from **11.806 to 9.322 ms**
with Vulkan and **14.089 to 4.108 ms** with GL. Both backends matched the
software pixel reference outside the timed section. The probe defaults to
Vulkan; set `CARROT_UI_TEST_BACKEND=gl` for a separate software GL run.

The scroll probe shows 24 of 25 retained 128 × 128 thumbnails with fixed
prefix and suffix images and shifts the visible window one tile in both
directions. Per changed frame, source uploads fell from **1.5 MiB to 64 KiB**
(12 MiB to 512 KiB per eight frames) with the same 192 draws and eight
submissions. Across five paired release runs on Mesa llvmpipe, the median fell
from **3.786 to 3.200 ms** with Vulkan (15.5% lower) and **8.538 to 3.003 ms**
with GL (64.8% lower). The defaults use a software Vulkan adapter; set
`CARROT_UI_TEST_BACKEND=gl` for the separate software GL run. These are
software-adapter measurements, not a hardware or swapchain claim.

The clipped-picture check displays one 16 × 16 thumbnail from a strip of
32 distinct 256 × 256 RGBA images. On a cold frame, replay lowers texture
registrations from **32 to 1** and uploads from **8 MiB to 256 KiB**.
Including the shared white placeholder, the renderer holds **2 GPU texture
slots instead of 33**. Both Mesa llvmpipe backends match the software
image within 2 levels per 8-bit channel, before and after scrolling to the
next thumbnail. A newly visible thumbnail uploads when first drawn.
Explicit `texture()` registrations and the source artwork remain unchanged.

```sh
CARROT_UI_REQUIRE_GPU=1 CARROT_UI_TEST_BACKEND=vulkan \
  carrot test -j 1 --lib -v packages/radish 'GPU render target matches software'
```

These measure specific workloads, not a physical
GPU or an entire application's frame time. The text probe measures shaping,
caret hit-testing and selection separately from paint.

See [headless tests](../testing/) for image and semantics assertions and
[desktop setup](../desktop/) for GPU selection and native presentation.
