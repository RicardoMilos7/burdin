# GPU rendering and compute (`gpu`)

Issues #625, #1350. Provider selection, native ABI and driver assumptions are in
[GPU backends](gpu-backends.md). See the [package guide](../packages/gpu/README.md)
and [executable example](../packages/gpu/examples/headless.ct).

## Owners and setup

**GPU1.** `use gpu` loads one official package (PKG15–PKG18). The public API does
not expose WebGPU descriptor types, function pointers, or callback data.
`Device.open(Backend.Auto)` abbreviates `Instance.new`, `request_adapter` and
`request_device`. A program may instead enumerate adapters, select the backend,
request low power, require software, and inspect `Adapter.info()`, `features()`
and `limits()` before requesting a device. Unavailable requirements are errors,
not silent downgrades. The device reports the features and limits actually
enabled. Zero for the requested maximum buffer size selects provider defaults.

**GPU2.** An owning value is not Copy. The last owner of a native resource
releases it exactly once. A queue, encoder, pass, mapped buffer, image, view,
sampler, shader, group, layout, pipeline or surface keeps its device alive.
Objects belonging to distinct devices cannot be used together. `Device.id()`
and `Texture.id()` are process-local cache keys, not raw handles. Recreating a
device replays its original selection, feature and limit requests. It replaces
the old device only on success. Rebuild device-local caches and surfaces after
a change of identity. Old resources are still independently droppable.
Handles are not `Send` or `Sync`. A task can open and drive its own device;
move ordinary upload data or readback bytes between tasks, not handles.

**GPU3.** Failures return `Result<_, GpuError>` with the operation and diagnostic.
Setup and validation failures include the Carrot call site on tracked
operations. `Instance.new` reports its own setup failure; `Device.open` names
that convenience operation and preserves the failed inner setup stage in the
diagnostic. `tests/gpu/setup_callers.ct` checks missing-provider and valid-open
paths via `tests/check_gpu_backends.py`. Shader
diagnostics include provider WGSL source positions when available. Nested
`push_error_scope()` / `pop_error_scope()` pairs collect the first *provider*
validation error in each scope without suppressing the immediate failure.
An empty scope yields `None`; popping a nonexistent scope is an error. Local
preflight checks do not enter a driver error scope. The first device-lost
callback is sticky; use `lost_message()`, `poll()` and `recreate()` to recover.

## Data movement

**GPU4.** `BufferUsage` combines storage, uniform, vertex, index and indirect
roles. These roles include copy source and destination. Staging uses either
`upload()` (map write + copy source) or `readback()` (map read + copy
destination), never both, and never shader or drawing roles. A nonzero size,
offsets for queue writes and buffer copies, and their byte counts must be
multiples of four. Ranges are checked without overflowing offset + size.
`map_async(&mut self, mode)` waits for exclusive host access. Calling
`mapped_range()`, `mapped_f32()` or `mapped_u32()` before mapping or after
unmapping panics. The returned read-only slice borrows the buffer: unmapping,
writing or dropping the buffer with an outstanding view is E0111 (RF2).
`write_mapped` checks the mode and byte bounds. A mapped buffer cannot be
recorded in a copy. A staging buffer referenced by an unsubmitted copy cannot
be mapped until the commands are submitted or discarded. Drop also unmaps.

**GPU5.** `Device.texture` supports RGBA8 and BGRA8 render targets and
Depth24Plus or Depth24PlusStencil8 attachments. Width and height must be
positive and at most the device's maximum 2D dimension. `rgba_texture` and
`update_rgba` take tightly packed, top-row-first straight RGBA8, four bytes per
pixel. `update_rgba_region` writes a nonempty rectangle from a source slice
starting at its first pixel. A source stride of zero means tightly packed;
otherwise it must be a multiple of four at least as large as the row. The
last row needs no trailing padding. `Texture.view()` creates an independent whole-texture view. Samplers
clamp to the edge and use nearest or linear filtering. Buffer/texture copies
use rows of `Texture.row_pitch()` bytes (width × 4 rounded up to 256). Raw
texture copies do not change alpha convention. `read_rgba` explicitly waits
for a staging copy, strips row padding and assumes premultiplied targets when
converting to straight RGBA8. Transparent target pixels read back black;
uploaded straight-alpha images are already in that convention. Choose
`read_rgba_raw` for custom straight-alpha shader output or exact channel values:
it uses the same validated staging read, strips padding and normalizes BGRA to
RGBA order without changing alpha or RGB (even at alpha zero). Both reject
depth textures and wait for completion. `copy_texture_to_buffer` retains native
format order and row pitch. Readback is not part of normal presentation.
`readback_tests.ct` covers exact byte values with synthetic padding and an
offscreen custom shader using both RGBA8 and BGRA8 attachments.

## Pipelines and commands

**GPU6.** `Device.shader` accepts WGSL. A compute entry defaults to `main`.
Graphics defaults to `vs` and `fs`. The basic constructors infer group layouts;
`bind_group_layout` on a pipeline returns a compatible layout. Explicit
`Binding` entries name slots, types and shader stages. Pipeline layouts order
groups by index. A group builder retains buffers, texture views and samplers
until `finish()`, rejects duplicate slots, checks offsets/sizes, and passes
the complete group to provider validation. Layouts and pipelines are reusable.

**GPU7.** A command encoder is a one-shot owner. Beginning a pass consumes the
encoder; ending the pass returns it. This prevents recording a second pass or
a copy while a pass is open. Finishing the encoder consumes it and returns a
command buffer; `Queue.submit` consumes the command buffer. Submitting does
not wait for completion. Explicitly call `Queue.on_submitted_work_done()`
when host synchronization is required. Queue uploads, buffer copies, whole
color-texture copies and passes are ordered on the device queue.
`CommandEncoder.clear_buffer` zeroes a nonempty, four-byte aligned range
of an unmapped copy destination in that same order. Size zero means the
remainder. Staging destinations follow the same pending rules as copies.

**GPU8.** A compute pass selects its pipeline and groups before dispatch.
Dispatch dimensions count workgroups, not shader invocations, and must not
exceed the selected device limits. A render pass clears or loads a color
attachment and optionally a matching-sized depth/stencil attachment. Depth
clears are in [0,1] and stencil clears in [0,255]. The pipeline color and
depth formats must match the pass. The supported vertex input model is one
interleaved per-vertex or per-instance stream, or procedural vertices. Vertex
attributes have unique locations and must fit their stride. Direct vertex
ranges and all instance ranges must fit the bound byte slice through the
last attribute. Index data is 16- or 32-bit. Indexed strip draws require
the matching strip index format in the pipeline. Draws support instancing,
first vertex/index, first instance and signed base vertex. Scissor
and viewport must fit the target. Stencil write/test modes use the pass's
8-bit stencil reference. Synchronization and shader-specific layout checks
that depend on the driver remain the caller's responsibility.

**GPU8a.** Indirect arguments are native-endian, consecutive 32-bit words in
a `BufferUsage.indirect()` buffer. The byte offset is a multiple of four
and the entire record must fit. `dispatch_indirect` takes three workgroup
counts; `draw_indirect` takes vertex count, instance count, first vertex
and first instance. `draw_indexed_indirect` takes index count, instance
count, first index, signed base vertex and first instance. Only base vertex
is signed. First instance must be zero unless `indirect_first_instance`
was requested and enabled. Pipeline and vertex/index bindings follow GPU8.
The provider validates GPU-produced arguments, including in release mode;
the host never reads back a record to issue the command.

## Quad fast path and presentation

**GPU9.** `QuadBatch` records in painter's order. Each nonempty, nontransparent
quad contributes one initialized 64-byte instance. `clear()` retains storage
and resets the clip. Clips replace the current rectangle for subsequent items,
using half-open bounds and pixel centers with a top-left origin. Clipping
may remove out-of-clip geometry before rasterization but must not rescale
UVs or change rounded corners. Colors are straight 0xRRGGBBAA in the
image's numeric color space. Positive radii are
clamped to half the smaller dimension. Rounded edges use coverage
`clamp(0.5 - signed_distance, 0, 1)`. Image UV coordinates are normalized
edges. Nearest atlas samples are multiplied by the tint. The shader emits
premultiplied color with source-over blending. The render target is RGBA8.

**GPU10.** `draw_batch` clears, then draws a nonempty batch with one instanced
draw of six procedural vertices. `append_batch` loads existing attachment
contents. Both require a straight-alpha image, even for an all-solid batch
(a one-pixel white image suffices). The device reuses its pipeline, sampler,
viewport uniform and growing instance buffer. Each sampled atlas lazily owns
one cached binding. Updating its pixels does not invalidate the binding;
dropping the texture releases it.

**GPU10a.** For multiple atlases, `QuadBatch.bind(index)` selects a slot for
subsequent images; `clear()` restores slot zero. Repeated selections and
solid fills do not force a new draw. Leading fills join the first sampled
image; an all-solid frame uses slot zero. `draw_count()` counts nonempty
runs. `Device.draw_batches` validates every referenced slot before any
submission, then uploads one contiguous instance buffer and issues one
draw per run, in order, within one render pass and one submission. If
`clear` is false, load the target first. The single-texture methods reject
images assigned to a nonzero slot.

**GPU10b.** `Device.draw_region` replaces a nonempty in-bounds rectangle
with a straight 0xRRGGBBAA background and composites the ordered batch
within it. Pixels outside the rectangle are unchanged. The unblended
replacement draw can erase pixels to fully transparent black and does
not accumulate translucent backgrounds. Replacement and composition
share a pass, scissor and submission. Only the replacement runs if the
batch is empty.

**GPU10c.** `Device.draw_regions` replaces one to eight nonempty, disjoint
`Region` rectangles in the same pass, then draws each atlas run once. For
a single region a scissor clips every quad as in GPU10b. With multiple
regions the caller clips each quad to one rectangle; to span several,
repeat the quad with the appropriate clip per rectangle. An out-of-bounds
or overlapping rectangle, or a clip outside the supplied regions, fails
before any submission. Adjacent half-open edges are disjoint.

**GPU11.** Native presentation takes handles from the [window](window.md)
package. Construction is unsafe because external host lifetimes cannot be
derived from numeric handles. See GB6. Rendering remains offscreen until
`Surface.present` draws a matching-size target onto the acquired frame. This
does not transfer pixels to the CPU. Resize uses physical pixels, not logical
units. A zero width or height suspends presentation. An outdated or lost
swapchain is reconfigured once before returning an error. `try_present`
distinguishes presented, suspended, occluded and timed-out frames without
tearing down the device. Wait for exposure after occlusion. `present` treats
suspension and occlusion as a skipped frame and retries a timeout once.
A lost *device* requires recreation and new resources.

## Verification

Run `python3 tests/check_gpu.py` with the provider configured (GB8). It
compiles [both borrow conflicts](../tests/gpu/), executes the package and
documentation tests, then reruns library tests with the provider environment.
The example checks WGSL matrix multiplication against `math.Matrix` (absolute
tolerance 1e-5), shared-memory reduction, staging, an 8×8 triangle and a
textured quad with a clipped overlay. Golden files store one row of eight
RGBA words per line, one byte of tolerance per channel. All sample centers
miss the triangle's sloped edge. See [the fixture notes](../tests/gpu/README.md).
