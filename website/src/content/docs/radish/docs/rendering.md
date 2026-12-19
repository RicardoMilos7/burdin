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

> **Draw with logical pixels.** Radish applies the window's display scale for
> you. Colors are straight alpha in `0xRRGGBBAA` order, so `0xff000080` is
> half-transparent red.

## Use the active theme in custom drawing

In a `canvas` callback or `Widget.paint`, `frame.paint_theme()`
returns the window's current palette, including `is_dark`,
`high_contrast`, and `reduced_motion`:

```carrot
use radish.canvas

fn main() {
    let swatch = canvas<i32>(100.0, 40.0, |frame, area| {
        let theme = frame.paint_theme()
        frame.rect(0.0, 0.0, area.width, area.height, theme.radius, theme.accent)
    })
}
```

Memoized canvas and custom drawing refresh when a palette or motion
preference changes. `Runner.theme()`, `NativeRunner.theme()`, and
`Driver.theme()` also expose the current palette to their callers.
Use `set_theme` to apply an app-selected palette without rebuilding
the model. An immutable `picture` still displays its recorded colors;
use `canvas` for a drawing that should adapt at paint time.

## Know which font path is active

`Renderer.new()` and `Driver.new()` use the deterministic embedded bitmap face;
requesting a system font is not their default. Native `Runner` and `WindowSet`
windows request system fonts for both layout/editing and painting. If the
startup native-face probe fails, each native window prints a diagnostic naming
the embedded bitmap fallback and provider setup variables. This warning does not
turn missing native text libraries into a startup error. Headless defaults stay
quiet and do not probe the optional providers.

For strict typography, call `Font.system_checked(size)` before launching; it
returns a native face or an explicit error instead of silently selecting the
bitmap. `Font.system(size).is_native()` also distinguishes native from fallback.
System-font tests need a fixed font/provider environment, unlike embedded-font
pixel goldens. See [native text setup](../desktop/#native-text-providers).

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
canvas by the display scale: Radish already applies it.

### Drawing API at a glance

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

## Keep grayscale UI text crisp

Text keeps fractional shaped advances, but painted horizontal glyph origins
snap to physical pixels by default. `TextPositioning.Snap` uses `floor(x + 0.5)` **after**
translation and scale, including negative positions. It does not spread a
pre-rasterized mask over adjacent columns. Layout widths, caret positions and
hit testing remain unchanged; an individual painted origin moves by at most
half a physical pixel.

For an intentional migration to the old, softer quarter-coverage interpolation:

```carrot
use radish.{Renderer, TextAtlas, TextPositioning}

fn main() {
    let mut renderer = Renderer.new()
    assert_eq(renderer.text_positioning(), TextPositioning.Snap)
    renderer.set_text_positioning(TextPositioning.QuarterCoverage)
    let mut custom_labels = TextAtlas.new()
    let _ = custom_labels.set_text_positioning(TextPositioning.QuarterCoverage)
}
```

A running renderer needs a new frame after changing policy. Old display lists
retain their own immutable images. The default may intentionally change pixels
in screenshots whose glyphs previously landed between physical pixels; prefer
fresh reviewed captures over blindly accepting new references. `QuarterCoverage`
is a compatibility filter, not true fractional-origin rasterization. Native
hinting and grayscale gamma/contrast are separate [font options](../../../guide/fonts/#choose-native-grayscale-hinting).

### Choose vertical baseline coverage

`BaselinePositioning.Nearest` is unchanged: sprites use nearest sampling,
with exact half-pixel baseline ties choosing the earlier row. To reduce
whole-row jumps at fractional DPI, opt into quarter-pixel coverage instead:

```carrot
use radish.{BaselinePositioning, Renderer}

fn main() {
    let mut renderer = Renderer.new()
    renderer.set_baseline_positioning(BaselinePositioning.QuarterCoverage)
}
```

Custom `TextAtlas` instances offer the same setter. Quarter coverage uses the
complete physical transform and rounds ties toward larger y, keeping the
coverage position within one eighth of a physical pixel of the requested
origin. It can soften thin edges. Layout, selection and caret positions do not
move. The default atlas keeps one vertical variant; opt-in filtering caches
at most four per horizontal phase and adds a trailing row only off the pixel
grid. Native color tiles keep their RGB and follow the same byte budget. This
is a coverage filter, not outline rasterization or RGB LCD rendering. Request
a new frame after changing a live renderer's policy.

The repository probe checks exact original-mask placement for embedded/native
faces at 1×, 1.25×, 1.5× and 2×, reports contrast counts, and optionally writes
actual rendered comparison PNGs (rows: physical x offsets 0, 0.25, 0.5, 0.75):

```shell
mkdir -p captures
carrot run --release packages/radish/benchmarks/text_positioning.ct -- captures
# Require the configured local GPU provider for offscreen readback parity:
CARROT_UI_REQUIRE_GPU=1 CARROT_UI_TEST_BACKEND=gl carrot run --release packages/radish/benchmarks/text_positioning.ct
```

Run from the repository root with local HarfBuzz/FreeType. A software GPU pass
checks pixel correctness, not physical-GPU or native-window performance.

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
including padding when legacy quarter-coverage placement is selected. It excludes coverage pages,
provider scratch and images still held by older frames.

## Handle input without changing the model during paint

A widget measures a preferred size and receives a local allocation. Its
`layout` method picks a drawing region **inside** that allocation. Paint
reacts to transient state. Input produces a message that the app handles
in `update`; returning `Option.None` lets the event bubble.

```carrot
use radish.{DisplayList, Input, Limits, Rect, Role, Widget, WidgetInfo, WidgetState, custom}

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
        info.role = Role.Button
        info.focusable = true
        info.can_activate = true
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
release and a keypress separately. Existing `on_event` and `custom`/`Widget.event`
use logical **window** coordinates, so existing controls keep their behavior.
For interactive drawings use `.on_local_event` instead. It receives positions
in the same local logical space as paint, plus the current zero-origin allocation.
Scrolling, parent padding, relocation and fractional DPI are already accounted for;
do not divide the input by the scale again. Captured drags can leave the allocation.

```carrot
use radish.{DisplayList, Input, Rect, canvas}

fn main() {
    let drawing = canvas<(f64, f64)>(120.0, 80.0, |frame: &mut DisplayList, area: Rect| {
        frame.rect(0.0, 0.0, area.width, area.height, 0.0, 0xf3f4f6ff)
    }).named("Drawing").on_local_event(|input, _area| match input {
        Input.Down(x, y) => Option.Some((x, y)),
        Input.Drag(x, y) => Option.Some((x, y)),
        _ => Option.None,
    })
    assert_eq(drawing.preferred_width, 120.0)
}
```

For reusable widgets choose `custom_local(widget, limits)` and implement
`Widget.event_local(input, area)`; its default calls `event` with local input.
Returning `None` bubbles the original event, translated independently for each
ancestor. `Input.local_to(bounds)` is also available for custom hosts that already
have window-space bounds. Paint still uses the full local allocation; a widget's
`layout` can choose a smaller region inside it.

## Give a custom widget real accessibility semantics

`WidgetInfo.new` starts with a passive `Role.Group`. Set a descriptive name,
the role, and the states the model actually owns: `checked` for a checkbox or
switch, `selected` for a selectable item, and `value` for a readable value or
an announcement. A live status can stay non-focusable. A value is not a name.

Focusability does **not** imply activation. If your existing custom button
handles `Input.Activate`, opt in to assistive activation with `can_activate`.
Pointer and keyboard handling stay unchanged. For numeric controls, describe
`numeric_range(current, minimum, maximum, step)` in your application's units.
A focusable widget can independently opt in to `can_adjust` (increment and
decrement by that step) and `can_set_number` (direct Set Value). Handle
`Input.SetNumber(value)` in `event` or `event_local` and return your application's
normal update message. The framework rejects non-finite requests, clamps to
inclusive bounds, and delivers only to the targeted widget, not its ancestors.

This volume control uses decibels, not a normalized 0–1 value. The headless
assertions verify the exposed range and action messages; the app remains the
owner of the volume. Actual screen-reader behavior needs a desktop check.

```carrot
use radish.{AccessAction, DisplayList, Input, Key, Limits, Rect, Role, Tree, Widget, WidgetInfo, WidgetState, access_action, accessibility, custom}

struct Volume { db: f64 }

Volume : Widget<f64> {
    fn measure(&self, _limits: Limits): (f64, f64) { (120.0, 24.0) }
    fn layout(&self, area: Rect): Rect { area }
    fn paint(&self, frame: &mut DisplayList, area: Rect, state: WidgetState) {
        let fill: u32 = if state.focused { 0x143898ff } else { 0x2454caff }
        frame.rect(area.x, area.y, area.width, area.height, 3.0, 0xc3ccddff)
        frame.rect(area.x, area.y, area.width * ((self.db + 60.0) / 60.0), area.height, 3.0, fill)
    }
    fn event(&self, input: Input): Option<f64> {
        match input {
            Input.SetNumber(next) => Option.Some(next),
            Input.KeyDown(Key.Right, _) => Option.Some((self.db + 2.0).min(0.0)),
            Input.KeyDown(Key.Left, _) => Option.Some((self.db - 2.0).max(-60.0)),
            _ => Option.None,
        }
    }
    fn accessibility(&self): WidgetInfo {
        let mut info = WidgetInfo.new("Output volume").numeric_range(self.db, -60.0, 0.0, 2.0)
        info.role = Role.Slider
        info.focusable = true
        info.can_adjust = true
        info.can_set_number = true
        info.value = format("{} decibels", self.db)
        info
    }
}

fn main() {
    let mut scene = Tree<f64>.new(120.0, 24.0)
    scene.rebuild(custom<Volume, f64>(Volume { db: -24.0 }, Limits.new(0.0, 0.0, 120.0, 24.0)))
    let id = scene.nodes[0].id
    let snapshot = accessibility(&scene)
    let slider = snapshot.get(id).unwrap()
    assert_eq(slider.role, Role.Slider)
    assert_eq(slider.minimum, Option.Some(-60.0))
    assert_eq(slider.step, Option.Some(2.0))
    assert(!slider.can_activate && slider.can_adjust && slider.can_set_number)
    assert_eq(access_action(&mut scene, id, AccessAction.Increment), Option.Some(-22.0))
    assert_eq(access_action(&mut scene, id, AccessAction.SetNumber(20.0)), Option.Some(0.0))
    assert(access_action(&mut scene, id, AccessAction.Activate).is_none())
}
```

## Check which work you saved

Keep one renderer per window and retain the same target. On a repeated
frame, inspect `renderer.stats.drawn` and `renderer.stats.batches`; both
should be zero when every command and image is unchanged. GPU draws that
switch textures still share one render submission (`renderer.stats.submissions`).
Check `renderer.stats.uploaded_bytes` for unexpected image transfers and
`renderer.stats.damaged_area(scale)` for the logical area repainted.

A small moving object can still cause a large redraw if it travels far:
the damage rectangle covers both its old and new positions.

### Memoize expensive subtrees

Use `.memo(revision)` for a stable, expensive subtree. In particular,
`canvas<Msg>(width, height, paint).memo(revision)` lets Radish skip calling
`paint` entirely on an unchanged frame. Increment the revision whenever
data captured by the callback changes; do not rely on paint for side effects.

- The renderer can also invalidate the layer for interaction state, scale,
  clipping and color changes.
- Check `renderer.cache_hits` before assuming memoization helped.
- Cached pixels cost four bytes per physical pixel; set
  `renderer.layer_budget_bytes` to limit them, or set it to zero to compare
  direct drawing.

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

### What the probes measured

These are software-adapter measurements on specific workloads, not physical
GPU or whole-application frame-time claims.

| Probe | Change measured | Result |
| --- | --- | --- |
| Atlas switches | Four frames after batching | **37.9 ms → 6.2 ms** per four frames (Linux cloud runner, Mesa software Vulkan) |
| Translucent damage | Reused render target, repainted only old and new cursor area | **8.13 ms → 2.29 ms** per eight frames |
| Sparse damage | Two tiny changes on opposite sides | Repainted **288 pixels instead of 307,200**; **18.23 ms → 2.43 ms** per eight frames |
| Thumbnail reorder | One of 48 resident images moved last↔first over eight frames | Uploads **24 MiB → zero**, same 384 draws and eight submissions; median **11.806 → 9.322 ms** Vulkan, **14.089 → 4.108 ms** GL (five paired runs, Mesa llvmpipe) |
| Texture scroll | 24 of 25 retained 128 × 128 thumbnails shifted one tile each way | Per changed frame uploads **1.5 MiB → 64 KiB** (12 MiB → 512 KiB per eight frames), same 192 draws and eight submissions; median **3.786 → 3.200 ms** Vulkan (15.5% lower), **8.538 → 3.003 ms** GL (64.8% lower) |
| Clipped picture | One 16 × 16 thumbnail from a strip of 32 distinct 256 × 256 RGBA images | Cold frame registrations **32 → 1**, uploads **8 MiB → 256 KiB**, and **2 GPU texture slots instead of 33** including the placeholder; both backends match software within 2 levels per 8-bit channel |

The thumbnail and scroll probes default to Vulkan; set
`CARROT_UI_TEST_BACKEND=gl` for a separate software GL run. A newly visible
thumbnail uploads when first drawn. Explicit `texture()` registrations and
the source artwork remain unchanged.

```sh
CARROT_UI_REQUIRE_GPU=1 CARROT_UI_TEST_BACKEND=vulkan \
  carrot test -j 1 --lib -v packages/radish 'GPU render target matches software'
```

The text probe measures shaping, caret hit-testing and selection separately
from paint.

See [headless tests](../testing/) for image and semantics assertions and
[desktop setup](../desktop/) for GPU selection and native presentation.

## Capture the app scene

Call `Runner.capture_scene(Option.None)` (also available on
`NativeRunner`) after stepping the runner. It repaints the last committed
layout into an owned, straight-alpha RGBA8 image without capturing the
desktop, window chrome, other apps, or the actual GPU framebuffer. This
works independently of which presenter the runner uses. It uses the same
software compositor as `Driver.screenshot()`, not GPU readback.

For a crop, pass `Option.Some(Scissor.new(left, top, right, bottom))`.
Edges are physical pixels. The returned `SceneCapture` carries the clipped
region, full physical dimensions, and scale for converting to logical
coordinates. A zero-size, closed or not-yet-committed resized window returns
a distinct error. An occluded window can still capture if its committed
framebuffer dimensions are usable. The full scene is repainted even when
cropping, up to 16 Mi pixels; no frames are retained automatically.

```shell
carrot run packages/radish/examples/scene_capture.ct -- --headless scene.png
carrot run packages/radish/examples/scene_capture.ct -- --desktop crop.png
```

This operation is synchronous. It does not record frames automatically or
read back a GPU framebuffer.

To get the GPU-rendered pixels instead, call
`runner.capture_gpu_scene(Option.None)` on either runner after a successful
GPU paint of the current layout. It reads the app's existing offscreen
target, not the swapchain, window chrome, other apps, or the desktop. The
result uses the same straight-alpha RGBA8 and physical crop coordinates
as `capture_scene`. Surface color transforms, compositor alpha and other
presentation effects are not included.

The GPU call waits for a one-time readback of up to 16 Mi pixels, even for
a crop; it does not redraw or save anything. A stale layout, changed
geometry, retired target or software-only runner returns an error instead
of silently replaying the frame. Use `capture_scene` when you specifically
want software capture or when a deferred layout has not yet been painted
to the GPU target.

## Keep a timed sequence of app frames

Call `FrameRecorder.start(width, height)` when the user explicitly starts a
recording. Supply elapsed milliseconds from your own clock or headless
driver. Check `wants_frame(elapsed_ms)` before repainting; it skips a frame
that arrives too soon and stops admitting images when the buffer is full.
`push_frame(elapsed_ms, capture.image)` moves the already captured RGBA8
image into the recorder. Use the same physical size for all frames and
start a new recording if a resize changes it.

Call `stop(elapsed_ms)` to take the sequence, or `cancel()` to discard it.
Stop must be later than the final accepted frame. Each result frame carries
its time from the first accepted frame and its exact hold duration in
milliseconds. Skipped frames are not replayed or interpolated. The recorder
does not read a clock, keep pre-roll, or save absolute timestamps.

The headless example records three synthetic app states. It encodes one PNG
at a time in memory, prints the timings, and writes nothing:

```sh
carrot run packages/radish/examples/record_frames.ct
```

By default the minimum frame spacing is 33 ms. The hard limits are 120
frames, 32 MiB of retained pixel buffers, 2 Mi pixels per frame, at most
4,096 pixels on an image axis, and 60 seconds of caller time. Pass smaller
limits if your app needs them. Retained capacity counts backing storage,
including any unused room in a moved pixel buffer; PNG output and temporary
encoder storage are separate. A full buffer keeps the existing frames
rather than replacing old ones. Inspect the finished sequence and
`frame.encode_png()` only for the frames you choose to export.

Only frames the app submits are kept. This is not desktop capture, video
encoding, background recording, or automatic file or network output.
Review the scene pixels before exporting them. The app chooses whether,
when, and where to save any exported bytes.

## Export a small GIF

`recording.encode_small_gif(background)` borrows already recorded frames
and returns GIF89a bytes. It flattens RGBA8 over the supplied opaque RGB
backdrop and maps every pixel to a fixed 216-color palette. It does not
preserve alpha, dither, add a loop extension, or open a file. Use
`frame.encode_png()` if you need the exact colors or transparency.

Record frame times and the stop on a 10 ms grid, with holds of at least
20 ms and total duration at most 60 seconds. The encoder rejects
unsupported holds rather than rounding them; viewers may still vary in
playback. The small GIF export has stricter limits than recording:
1–24 frames, at most 512 pixels on each axis, 131,072 pixels per frame,
524,288 pixels total, 2 MiB of retained pixel buffers, and 512 KiB of
encoded output. The predictable literal stream can exceed that last
limit even when the source fits. Save smaller frames or a shorter sequence.

```carrot
use images.{Image, Rgb, Rgba}
use radish.FrameRecorder

fn main() {
    let mut recorder = FrameRecorder.start(2, 1, interval_ms: 20).unwrap()
    assert(recorder.push_frame(0, Image.filled(2, 1, Rgba.white()).unwrap()).unwrap())
    assert(recorder.push_frame(50, Image.filled(2, 1, Rgba.black()).unwrap()).unwrap())
    let recording = recorder.stop(100).unwrap()
    let gif = recording.encode_small_gif(Rgb.new(255, 255, 255)).unwrap()
    assert_eq(gif[0], 71)
}
```

## Export captured pages as a raster PDF

`images.encode_raster_pdf` accepts explicit, already captured RGBA8 pages.
For example, move `capture.image` from `Runner.capture_scene` into a
`List<images.Image>`, then encode that list. Choose paper dimensions in
PDF points (72 per inch), a margin, and an opaque RGB background. Each
raster is fitted and centered without stretching; the background fills
the paper and flattens image transparency.

The headless example produces a real Radish scene and writes only when
you supply an explicit output filename:

```sh
carrot run packages/radish/examples/raster_pdf.ct -- --help
carrot run packages/radish/examples/raster_pdf.ct -- --output report.pdf
```

The example refuses to replace an existing report. The encoder returns bytes
and never opens a viewer, printer or network. It inserts no dates, source
paths, model fields or title metadata. Review the captured pixels before
sharing the PDF.

This preview shows the [filtered table capture](../data/#filter-the-table-from-the-model)
centered on one Letter page.

<img src="../../raster-pdf-preview.png" width="510" height="660" loading="lazy" alt="A Letter PDF page with the Radish seed inventory table centered on the sheet" />

The fixed bounds are 1–32 pages and 8 Mi pixels total, with an image axis
limit of 16,384 pixels. Borrowed source pixels occupy at most 32 MiB and
the single output buffer stays below 24.067 MiB. Rendering and encoding
are synchronous. Choose a suitable capture resolution within that budget.

This is a raster document, not a vector or selectable-text export.
It does not paginate a long view, provide tagged-PDF accessibility,
embed fonts, certify PDF/A, or submit a native print job. Add one
application-prepared raster for each desired page. The usual image
format detection, `images.open`, and `images.save` still do not handle PDF.

### Paginate an app-authored print view

Use `RasterPrintPlan` when the app can measure its content as whole blocks,
such as rows in a report or figures with captions. Give each block its height
in points, including its spacing. A block can start a new page explicitly.
The planner keeps the blocks in order and never cuts a block. It reserves
the same header and footer bands on every page, but the app draws those bands.

```carrot
use images.{RasterPdfOptions, Rgb}
use radish.{RasterPrintBlock, RasterPrintPlan}

fn main() {
    let paper = RasterPdfOptions.new(120, 100, Rgb.new(255, 255, 255), 4)
    let rows = [RasterPrintBlock.new(30); 4]
    let plan = RasterPrintPlan.new(paper, rows[0..4], 144, header_points: 16, footer_points: 16).unwrap()
    assert_eq(plan.pages().len(), 2)
    assert_eq(plan.pages()[1].first_block, 2)
}
```

Build a fresh page view for each range in `plan.pages()`. Lay out the content
in points using `plan.band_points()`, then use `plan.page_pixels()` for exact
physical dimensions and `plan.scale()` for painting. Use those dimensions
with `Renderer.capture_scene` to avoid extra viewport rounding. Collect one
ready RGBA8 raster per page and call `plan.encode_pdf(rasters.as_slice())`.
The encoder keeps one paper size and scale across all pages.

Supported resolutions are 72–300 DPI. Pixel dimensions round up, then the
raster is fitted proportionally within the paper margins. The 8 Mi pixel
budget applies to all pages together; use a lower DPI for a longer report.
Encoding ready rasters can happen in an app-owned `Effect.perform` worker
that returns a typed result message. Building and capturing the views is
still the app's responsibility. The planner does not automatically print
or paginate a live widget tree.

### Preview a page before exporting it

Call `plan.preview_page(&page, 768)` on the same captured raster you plan
to export. For a raster PDF without a print plan, use
`RasterPdfOptions.preview_page` instead. The returned opaque RGBA8
thumbnail uses the PDF's paper size, proportional placement and backdrop,
including the margin and flattened transparency. No PDF has to exist yet.

The app chooses which page to preview. The longer thumbnail axis is
1–1024 pixels, with at most 4 MiB of new pixel storage. It uses nearest
neighbor at pixel centers, so tiny details may disappear in a small
thumbnail. Place the image in your own preview with a label such as
"Page 1 of 3". It is not a PDF viewer, printer proof or print dialog,
and never saves or prints anything.

## Draw a textured mesh outside Radish

Carrot's GPU package can also drive a native window directly. The cube
example uses a camera matrix, a sampled texture, offscreen color and depth
attachments, and a native surface. It does not go through the Radish
widget compositor.

<img src="../../gpu-cube.png" width="900" height="532" loading="lazy" alt="A rose, cream, and purple textured cube drawn by the Carrot GPU package over a dark background" />

```sh
carrot run packages/gpu/examples/windowed_cube.ct -- --capture cube.png
```

This PNG was rendered offscreen with software OpenGL. For a live desktop
run, replace the capture arguments with `x11`, `wayland`, `win32`, or
`cocoa` and configure the corresponding GPU provider.

## Build an offline pixel editor

The [sprite editor source](https://github.com/RicardoMilos7/carrot/tree/main/packages/radish/examples/sprite-editor)
keeps a single 32×32 RGBA layer in the model. The custom widget paints
integer-sized rectangles and maps pointer positions back to document pixels.
Dragging starts one undoable stroke; switching to the eraser writes
transparent pixels. Import and export are explicit PNG actions.

```sh
carrot run --offline packages/radish/examples/sprite-editor
carrot test --offline packages/radish/examples/sprite-editor
```

These captures come from the same Radish view as the app, rendered without a
desktop window. They are screenshots, not web demos.

![Radish sprite editor with a mushroom sprite, a paint palette, zoom and pan controls, and local PNG actions](/radish/sprite-editor.png)

![A closer crop of the mushroom sprite at 16×, with the eraser selected and the transparent checkerboard visible](/radish/sprite-editor-detail.png)
