# Radish rendering and visual assertions

The same retained tree feeds a software framebuffer or a GPU target. A display
list is a value: the renderer never changes the model or input state to draw it.
See [custom drawing examples](../website/src/content/docs/radish/docs/rendering.md)
and [desktop integration](ui-platform.md).

## Recording

**RD1. Coordinates and order.** The top-left origin is (0, 0), positive y is
downward. Tree rectangles and user callbacks are in logical units. The recorder
flattens translation, uniform positive scale and nested rectangular clips into
ordered physical quads. Each scissor is half-open. Hard edges test pixel centers.
Rounded rectangles use analytic signed distance and a one-pixel coverage ramp.
Draws compose in painter's order with source-over, without sorting translucent
objects by texture. Empty clips skip work, not just output.

**RD2. Pixels.** Inputs are straight-alpha `0xRRGGBBAA` and top-down tightly packed
RGBA8. Textures use nearest sampling. GPU attachments store premultiplied color;
the GPU readback API returns straight color. Byte rounding on GPU is not exact,
especially when unpremultiplying low-alpha pixels. Compare over a fixed opaque
background for stable references. `Renderer.paint` retains the software image,
`bytes` borrows it and `draw` returns an independent copy. An empty target,
an edge over 16,384 pixels or area over 67,108,864 pixels is not a valid frame.
Native limits can be stricter.

**RD3. Prepared images.** `graphics` supplies raster images, antialiased path
fills and strokes, and transparent source-over. A path is rasterized at recording
scale inside its visible bounds, not tessellated by the GPU. `blurred` performs
two sliding-window box-filter passes, weighting RGB by alpha, treating samples
outside the source as transparent and capping the source radius at 256 pixels.
A soft shadow is a rounded mask with a tinted nine-slice stretch; the flat
interior can grow without increasing the texture size. The mask caps blur at
128 physical pixels and corner radius at 240. `ShadowCache` clears on exceeding
32 masks or 4 MiB of mask pixels. Shadows do not read back the destination.
The high-contrast palette disables automatic elevation.

**RD4. Text.** The `fonts` package shapes complete lines into positioned runs.
The recorder retains fractional shaping advances and layout coordinates; it does
not infer a character count from a glyph index. `TextPositioning.Snap` is the horizontal
paint default: after translation and scale, each physical glyph origin selects `floor(x + 0.5)`
(ties toward positive infinity, including negative origins). The original grayscale/color
mask is sampled without horizontal interpolation or an extra atlas column. This moves a
painted origin by at most half a physical pixel; shaped advances, carets and layout do not change.
`TextAtlas.set_text_positioning` and `Renderer.set_text_positioning` can explicitly select
`QuarterCoverage` for the previous softer behavior: four quarter-pixel coverage masks,
only populated when used, carrying the final column into an extra texel. This compatibility
policy is coverage filtering, not true fractional-origin outline rasterization or RGB LCD AA.
Switching policies drops working slots/pages/color tiles; existing frames keep their immutable images.
For nearest sampling only, a glyph baseline within 1e-9 of an exact physical half-pixel still
uses the earlier row. This prevents scale roundoff from shifting masks between software
and GPU; vertical placement/geometry work is separate (#1728). Both backends sample the same masks.
A face is selected by font source and physical size (1–512 pixels). Its layout LRU holds up to 256 lines and 256 KiB of label
and glyph storage. A glyph atlas packs bitmaps onto shelves, freezes modified
pages at the end of recording and shares unchanged images with previous frames.
The atlas drops its working cache after a completed batch exceeds 24 pages,
16 faces or 8,192 glyph slots. Already recorded frames retain their own images.
The bundled face is the deterministic headless default; system faces can vary
with platform, font installation and shaping library. See the [horizontal mask
comparison](../docs/packages/radish-text-positioning.md) for reproducible measurements
and the intentional screenshot migration.

## Redraw and presentation

**RD5. Damage.** A size or background change invalidates the target. Otherwise
the compositor compares the previous and current commands, including image
identity. An insertion or deletion keeps the matching suffix of commands
outside the damage calculation. Old and new extents accumulate into at most
eight disjoint rectangles without allocating. The compositor merges overlaps
and nearby rectangles (at most 64 extra pixels plus one eighth of their combined
area). Merging restarts the overlap check: a new bounding box can touch an
earlier region. Exceeding eight regions collapses the frame to one bounding
scissor, keeping the worst-case work bounded.

Within each region the compositor clears to the background and replays *all*
intersecting commands in original order. This restores content behind moved
or deleted widgets without blending the same pixel twice. An unchanged frame
submits no work. A partial GPU repaint uses opaque quads when possible. For
translucent backgrounds, unblended scissored draws replace the damaged pixels
in the same pass, even when deleting the final command leaves no sprites.
The renderer clips each intersecting quad to each affected region, preserving
its original texture coordinates, order and single render submission.

**RD6. Layers.** Nodes marked `.memo(revision)` are eligible for a clipped
software-composited layer, reused as an immutable texture on either backend.
The node's identity indexes the previous layer. A memoized canvas or custom
leaf with a mounted paint callback can skip recording entirely. This requires
a matching retained callback token, bounds, clip, scale, decorations and input
state. It releases intermediate path masks after compositing; changing the
revision invalidates the callback token. For other layers the newly recorded
contents must still match, including style, interaction state, resources and
scale.
Visible layers count against a default 32 MiB RGBA budget per renderer. The
budget excludes commands, atlas pages and driver allocations. Over-budget
nodes draw directly; missing nodes release their previous cache entries.
Outer dialog elevation is drawn separately from its clipped layer.

**RD7. GPU.** `GpuPainter` retains one target's last command list and texture
bindings. Adding glyphs marks the bounding portion of each immutable atlas
replacement. Existing sprites outside that source rectangle need not repaint.
`DisplayList.update_texture` requires equal RGBA8 dimensions and identical
pixels outside the declared scissor. A partial upload is valid only between
the exact pair of image handles; dropped intermediate frames and manual
replacement fall back to a full upload. The stored display list releases these
predecessor handles after paint.

A single submission uploads ordered instances, changes texture bindings
between compatible draw runs and encodes them into the same render pass.
Solid fills may join an adjacent run. Inserting or removing earlier images
retains identical trailing GPU handles even when their slot numbers change. An
equal-count one-item scroll trims the unchanged prefix and suffix, proves every
shifted survivor by shared immutable image identity in one direction, moves the
existing texture handles and uploads only the entering edge image. Exact
rotations, atlas patches, other permutations, size changes and invalidated
devices use the rotation or ordinary upload fallback. Device
identity changes discard texture handles. A different target forces a full
repaint. An invalid target or backend error must not leave a partially drawn
frame marked as reusable. A caller that writes externally to the target must
first invalidate the painter or call `Renderer.release_gpu`.

The desktop presenter prefers a native surface. If a window cannot supply one,
it can present a GPU readback through the host's pixel interface. This is a
real GPU command path, not zero-copy presentation. Automatic mode handles GPU
failure by releasing device resources and repainting in software. It retries
on subsequent requested frames after 1, 2, 4, … seconds up to 60 seconds;
`retry_gpu` requests an immediate attempt. It does not create an idle wakeup.
GPU-only mode reports errors. Software-only mode never opens an adapter.

A transient swapchain status is not a GPU error. A timeout defers the latest
frame by 16, 32, 64, 128 and then 250 ms, even if the Elm program becomes idle.
Suspended or occluded surfaces wait for exposure, restored focus or a geometry
change. The runner does not count deferred frames as presented. A custom loop
must bound its wait with `Presenter.next_delay_ms`, use
`should_present(dirty)` even for a clean tree, and call `surface_changed` plus
request a redraw on exposure or changed geometry. `present` returns the path
attempted; `presented()` distinguishes success from a deferral. Native
acquisition details are available from `surface_status()`; software and
readback have no swapchain status.

**RD8. Measurements.** `RendererStats` exposes elapsed time, recorded and drawn
commands, damage in physical pixels, nonempty GPU draws (`batches`),
render submissions (`submissions`) and bytes of application texture uploads.
`damage` and `damaged_area(scale)` describe the bounding box in physical pixels
and square logical units respectively. `damage_regions`, `repainted_pixels`
and `repainted_area(scale)` describe the actual, non-overlapping redraw work.
`drawn` counts each source command once even when it spans several regions.
Renderer timing is host time for recording and rendering or submission, not a
GPU timestamp. The runner's inspector samples the wider frame including model
work and presentation. Software counters do not imply a GPU driver is present.

## Extension and test contracts

**RD9. Widgets.** `canvas` records immediate local drawing. `picture` replays an
immutable display list at its natural size. `custom` adapts a typed `Widget<M>`:
measure under limits, lay out the allocated box, clip and paint inside the
intersection, emit an optional message from input, and supply accessible
metadata. An isolated local display list prevents unbalanced callback state
from altering other nodes. The application owns durable state. Ordinary input
and physical activation follow the same routes as before. Custom assistive
activation, adjustment and Set Value are explicit `WidgetInfo` capabilities;
focusability alone never implies activation. The projection preserves the role,
checked/selected state, live values and finite numeric range/step. Numeric
requests are clamped in model units and sent as targeted `Input.SetNumber`;
unsupported actions do not bubble. `custom_access_tests.ct` covers the
headless contract including mapped/local callbacks and modal/disabled state.

**RD10. References.** `Driver.screenshot` captures the committed tree at
`ceil(logical size × scale)` without advancing the clock. Invalid sizes produce
`Option.None`. `compare` reports a `graphics.ImageDiff` with a per-channel byte
tolerance; `matches` defaults to exact equality and rejects size mismatches.
`layout_snapshot` and `semantics_snapshot` are deterministic text projections
for the test runner. Review reference changes before blessing them.

From the repository root:

```sh
carrot test packages/radish --lib render_
carrot bench packages/radish render_text_48
carrot bench packages/radish render_memo_canvas --sample-count 15 --sample-time 24 --warmup 120
carrot bench packages/radish software_300_tiles
LP_NUM_THREADS=2 carrot run packages/radish/benchmarks/atlas_switches.ct --release
LP_NUM_THREADS=2 carrot run packages/radish/benchmarks/texture_reorder.ct --release
LP_NUM_THREADS=2 carrot run packages/radish/benchmarks/texture_scroll.ct --release
LP_NUM_THREADS=2 carrot run packages/radish/benchmarks/alpha_damage.ct --release
LP_NUM_THREADS=2 carrot run packages/radish/benchmarks/sparse_damage.ct --release
CARROT_UI_REQUIRE_GPU=1 carrot test packages/radish --lib 'GPU render target'
CARROT_UI_TEST_DESKTOP=1 CARROT_UI_TEST_GPU_DESKTOP=1 carrot test packages/radish --lib render_run
```

The GPU benchmark and parity commands require a configured GPU provider. The
native desktop checks also require SDL3. Offscreen tests compare controls, paths, glyphs, alpha and shadows against
software with tolerance 2 over an opaque target. A software GPU adapter checks
command and readback behavior, not hardware performance. Native swapchain,
physical DPI changes, operating-system themes and input integration require
separate platform runs.


### Measuring texture switches

`atlas_switches.ct` warms two alternating frames and checks a readback against
the software renderer. It then measures nine four-frame samples of 64
alternating texture runs per 320 × 192 frame. Each sample waits for the GPU
queue to complete once. Timing includes display-list cloning and submission,
but neither per-frame readback nor window presentation.

On a shared Linux host with Vulkan via Mesa llvmpipe (LLVM 19.1.7), two
software raster threads, five alternating before/after runs produced medians
of 37.912 ms and 6.245 ms **per four-frame sample**. The first submitted each
draw run separately; the second submitted them in one render pass per frame.
This is a diagnostic of submission overhead on a software adapter, **not** a
hardware GPU or whole-application speedup. Run it on the target device when
choosing how to organize assets.

### Measuring a one-item texture reorder

`texture_reorder.ct` moves the last photo to the front of a 48-thumbnail grid
and moves it back. All thumbnails are immutable 128 × 128 RGBA images. The
two pinned images do not move. On a live GPU device, Radish verifies the
image identities over the changed slots, then moves their existing texture
handles and bindings. An atlas patch, mixed replacement or different
permutation uses the ordinary upload path. A lost or invalidated device
does not reuse its former handles.

After warm-up, a slot-based renderer without this reuse path uploads
3 MiB of source pixels per rotation; the fast path uploads none. These
are the logical bytes recorded by the renderer, not measured memory-bus
traffic. The test compares both directions to software, tests a fresh
target with the same device, and checks fallback when an atlas patch
occurs alongside a move.

The benchmark verifies both images outside timing, then measures 21
eight-frame samples, warming the renderer first and waiting on the
queue once per sample. It reports median, p95, uploaded bytes and draw
and submission counts. Build the same source with each version of the
packages, alternate before/after process launches on the same host, and
record adapter, backend and CPU thread count. It requires a software
Vulkan adapter by default; set `CARROT_UI_TEST_BACKEND=gl` for a separate
software GL run if the installed provider supports it. Do not substitute
another backend silently. Neither path measures a physical GPU or a
window swapchain.

Reference release run on a shared Debian 13 x86-64 host (AMD EPYC 9V74,
wgpu-native 29.0.1.1, llvmpipe LLVM 19.1.7, two raster threads). Each row
combines five alternating before/after pairs with the same benchmark
source and compiler:

| Software adapter | Before | Texture reuse | Median time change |
| --- | ---: | ---: | ---: |
| Vulkan | 11.806 ms | 9.322 ms | 21.0% lower |
| GL (surfaceless EGL) | 14.089 ms | 4.108 ms | 70.8% lower |

All pairs measured 25,165,824 → 0 source bytes per eight-frame sample,
with 384 draws and eight submissions on both builds. Both image states
matched the software reference at tolerance 2 outside the timed samples.
Each table value is the median of five process medians in milliseconds.
Vulkan before: 11.817, 11.188, 11.806, 11.319, 12.858; after: 8.699,
9.151, 16.311, 9.322, 9.383. GL before: 15.242, 14.089, 20.486, 8.421,
12.044; after: 4.108, 4.024, 3.564, 6.577, 4.266. No process was
discarded. Compare revisions within each backend, not Vulkan against GL.

### Measuring a one-item texture scroll

`texture_scroll.ct` shows 24 of 25 retained 128 × 128 RGBA thumbnails in an
equal-count strip with fixed unrelated prefix and suffix images. It shifts the
visible window one tile left and then right on alternating frames. For each
changed frame Radish verifies that every surviving image kept shared immutable
identity, moves its existing GPU texture handles, and uploads only the entering
edge image. A late identity mismatch, atlas patch, reordered span, size change
or invalidated device uses the ordinary upload path; the test checks both
directions against software, a fresh target with the same device, a different
sized entering image, a late mismatch and an atlas patch.

After warm-up, the slot-based path uploads 24 × 128 × 128 × 4 = 1,572,864
source bytes per changed frame; the scroll path uploads 65,536, a 1.5 MiB → 64 KiB
reduction. These are logical bytes recorded by the renderer, not measured
memory-bus traffic. The benchmark measures 21 eight-frame samples per process,
warming the renderer first and waiting on the queue once per sample; it reports
median, p95, uploaded bytes, draws and submissions. Readback is outside timing.
Build the same source with each version of the packages, alternate before/after
process launches on the same host, and record adapter, backend and CPU thread
count. It requires a software Vulkan adapter by default; set
`CARROT_UI_TEST_BACKEND=gl` for a separate software GL run if the installed
provider supports it. Do not substitute another backend silently. Neither path
measures a physical GPU or a window swapchain.

Reference release run on a shared Debian 13 x86-64 host (AMD EPYC 9V74,
wgpu-native 29.0.1.1, llvmpipe LLVM 22.1.8, two raster threads). Each row
combines five alternating before/after pairs with the same benchmark source
and compiler:

| Software adapter | Before | Scroll reuse | Median time change |
| --- | ---: | ---: | ---: |
| Vulkan | 3.786 ms | 3.200 ms | 15.5% lower |
| GL (surfaceless EGL) | 8.538 ms | 3.003 ms | 64.8% lower |

All pairs measured 12,582,912 → 524,288 source bytes per eight-frame sample
(1,572,864 → 65,536 per changed frame), with 192 draws and eight submissions on
both builds. Both image states matched the software reference at tolerance 2
outside the timed samples. Each table value is the median of five process
medians in milliseconds. Vulkan before: 3.786, 3.791, 3.736, 3.733, 3.811;
after: 3.200, 3.190, 3.216, 3.227, 3.160. GL before: 8.538, 8.617, 7.869,
8.621, 5.354; after: 2.965, 2.929, 3.003, 3.125, 3.016. No process was
discarded. Compare revisions within each backend, not Vulkan against GL.

### Measuring translucent damage

`alpha_damage.ct` alternates two preallocated targets to force full repaint,
then retains one target for the same eight-frame cursor trace. The 640 × 480
surface contains 300 stationary tiles and a 12 × 12 translucent cursor moving
six pixels across a half-transparent background. Damage falls from 307,200
to 216 pixels and 301 commands to one. The benchmark checks that both GPU
readbacks are byte-identical and agree with software to tolerance 2.

On the same Linux llvmpipe setup as above, five runs of nine paired samples
with alternating measurement order gave medians of 8.128 ms for full repaint
and 2.287 ms for regional replacement per eight-frame sample (71.9% less).
Both include display-list cloning and one completion wait per sample. No
hardware, readback or presentation speedup is implied.
