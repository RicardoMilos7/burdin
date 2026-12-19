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

The additional fallible `resource_limits()` query on Adapter and Device
reports texture, binding, vertex, attachment and compute capacities,
including byte-based uniform and storage alignments. Adapter values are
available maxima or requirements; enabled device values govern validation.
The compact `Limits` snapshot is unchanged. Mip-chain capacity is derived
from the actual texture dimensions, not a separate provider-wide number.

**GPU5.** Color textures support RGBA8 and BGRA8; depth attachments support
Depth24Plus or Depth24PlusStencil8. Dimensions must be positive and within
device limits. A color texture may combine render attachment, texture binding,
copy source and copy destination usage through `TextureUsage` and
`Device.texture_with_usage`. Depth24Plus can be a render attachment or a
sampled depth texture, or both. Depth24PlusStencil8 remains render-only.
Depth copies and color alpha encodings on depth textures are not supported.
`Device.texture` and `render_target` grant all four color usages and declare
premultiplied alpha. `rgba_texture` uploads a tightly packed, top-row-first
straight RGBA8 image with texture binding and copy usages, but no render
attachment usage. The legacy texture constructors do not enable storage.

`TextureUsage.storage_binding()` opts a 2D RGBA8Unorm texture into write-only
compute access. It permits one layer, one mip and one sample, and may combine
only with copy source and destination. The device must expose a storage
texture slot. Dimensions are limited by the device, 16,384 per axis and
16 Mi texels in total. Shader writes do not convert the declared alpha
encoding. Copy into a separate sampleable texture to use the result in a
later rendering pass. Read-only and read-write images, other formats and
sampling/rendering the storage texture directly are outside this API.

`update_rgba` and `update_rgba_region` write RGBA8 copy destinations without
alpha conversion; callers supply bytes in the texture's declared
`TextureAlpha` convention. Regions are nonempty with source bytes starting at
the first pixel. A source stride of zero means tightly packed; otherwise it is
a multiple of four at least as large as the row. The final row needs no
trailing padding. A sampled, render or storage texture can create an
independent whole-texture view. Sampling and write-only compute use require
their respective capabilities and binding methods.
The shorthand sampler clamps to the edge and chooses nearest or linear
min/mag filtering. The explicit color sampler descriptor selects clamp, repeat
or mirror-repeat independently on U/V/W; nearest or linear minification,
magnification and mip filtering; and finite, ordered nonnegative LOD clamps.
Anisotropy is a request from 1 through 16; above 1 requires all filters to be
linear and may be reduced by the adapter. Set `SamplerConfig.compare` to
create a comparison sampler. Explicit group layouts distinguish filtering,
nonfiltering and comparison samplers, and depth textures from color textures.
LOD bias and border colors are not provided.

Use `Device.rgba_mip_chain` to allocate a sampleable, copyable RGBA8
texture with an explicit positive level count, no greater than the full
chain down to 1x1. Upload each level with `Device.update_rgba_mip`. Each
axis halves using integer floor, clamped to 1. No automatic mip generation
or per-level render attachments are provided. Whole-texture sampling
views cover all levels; existing upload, readback, and encoder copy
operations still address level zero.

The separate `R8Mask` and `Rg8Texture` owners are one-level 2D sample
sources. They take tightly packed one-byte R or two-byte R/G texels in
top-first rows, limited to 16 MiB, 16,384 per axis and the enabled device
dimension limit. Their ordinary float sample view exposes linear normalized
channels with missing colors zero and alpha one. Whole updates keep views
and bind groups valid. These owners never use the RGBA color, readback,
copy, render-target or storage-texture paths.

Copies require the respective copy usages and do not change alpha convention.
Buffer/texture copies use `Texture.row_pitch()` (width × 4 rounded up to 256).
Both packed readers require a color copy source and wait for a staging copy,
strip row padding and reorder BGRA to semantic RGBA. `read_rgba` converts
premultiplied textures to straight alpha, with RGB zeroed at alpha zero, and
preserves straight textures. `read_rgba_raw` ignores the declared encoding
and retains exact channels even at alpha zero. `copy_texture_to_buffer`
retains storage order and row pitch. Readback is not part of normal
presentation or render-to-texture composition. GPU library tests verify
shader sampling of reused targets, raw and converted readback, mixed-alpha
sprite composition and validation of incompatible usages.

## Pipelines and commands

**GPU6.** `Device.shader` accepts WGSL. A compute entry defaults to `main`.
Graphics defaults to `vs` and `fs`. The basic constructors infer group layouts;
`bind_group_layout` on a pipeline returns a compatible layout. Explicit
`Binding` entries name slots, types and shader stages. Pipeline layouts order
groups by index. A group builder retains buffers, texture views and samplers
until `finish()`, rejects duplicate slots, checks offsets/sizes, and passes
the complete group to provider validation. Layouts and pipelines are reusable.
For static `BindingType.Uniform` slots in explicit layouts, adding a range
checks Uniform usage, the enabled device's uniform offset alignment and its
maximum uniform binding size. An explicit size must fit the buffer; size
zero selects the remaining bytes, subject to the same bounds. Errors name
the slot. This does not infer uniform slots from dual-use buffers or change
inferred layouts or ordinary storage buffer validation.

Use `BindingType.WriteOnlyRgba8StorageTexture` with `ShaderStage.Compute`
in an explicit layout and declare `texture_storage_2d<rgba8unorm, write>`
in WGSL. The pipeline can have one storage texture slot alongside normal
resources. `BindGroupBuilder.storage_texture` accepts its matching owned
view, not an ordinary sample view. Explicit slot metadata survives retrieval
from the pipeline. Inferred layouts and render passes cannot bind this kind.

Explicit layouts may use `BindingType.DynamicUniform` for uniform records
or `BindingType.DynamicStorage` for writable compute storage. Give offsets
in ascending binding-number order across both roles. Each offset shifts the
base range without changing its size. Size zero when binding selects the
rest of the buffer, so it leaves no room for a nonzero shift. Both base and
dynamic offsets must meet their role's enabled device alignment, available
from `Device.resource_limits()`. A storage range must have a size divisible
by four. The builder checks usage, bounds and binding sizes at `finish()`,
and a pipeline layout cannot exceed the enabled dynamic storage slot limit.
The pass checks offset count, alignment and the shifted ranges before passing
them to the provider. Inferred layouts, read-only dynamic storage and dynamic
storage in render passes are outside this API.

Portable timestamp writes require the device's `timestamp_query` feature.
A timestamp set has 1–4096 slots. Timed compute and color-render passes
take two distinct in-range indices and write on entry and exit. Resolve
only written indices to a QueryResolve buffer (eight bytes per query, at
a 256-byte-aligned destination offset). A regular staging copy, submission
and mapping then produce little-endian u64 ticks. A queue converts tick
deltas using its reported period; precision and actual backend support
vary. Arbitrary timestamp writes inside passes or directly on an encoder
are not exposed by this portable feature.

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
attachment and optionally a matching-sized depth/stencil attachment. A
packed clear color is straight RGBA and is stored in the destination's
declared alpha convention. Custom shaders write their own channel values.
Depth clears are in [0,1] and stencil clears in [0,255]. The pipeline color and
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
edges. Nearest is the default; the batch may opt into bilinear filtering.
Both filters tint either alpha convention without multiplying premultiplied
RGB by sampled alpha again. The shader emits premultiplied color into a
premultiplied RGBA8 attachment. Source-over is the default blend. A batch
can opt into `QuadBlend.Additive`, which sums the premultiplied RGB and
alpha channels and clamps them to the target's range. The mode applies
to the entire batch and survives `clear()`. Damage replacement is unblended.

**GPU10.** `draw_batch` clears, then draws a nonempty batch with one instanced
draw of six procedural vertices. `append_batch` loads existing attachment
contents. Sources are sampleable RGBA8 or BGRA8, distinct from the current
attachment. A one-pixel white image suffices for an all-solid batch. The device
lazily reuses a pipeline per used blend and alpha encoding, a sampler per
used filter, the viewport uniform and a growing instance buffer. Each atlas
lazily owns a bind group per used blend and filter. Updating its pixels does
not invalidate the groups; dropping the texture releases them. Mixed encodings switch pipelines only between adjacent runs
when needed, without reordering draws or adding submissions.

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

**GPU11.** Native presentation can use a live [window](window.md)
`NativeEventLoop` handle on Win32, X11 or Wayland. On macOS acquire the
window's CAMetalLayer explicitly; drop the resulting GPU surface before
releasing the layer or closing its window. The legacy `EventLoop` does
not supply real non-Win32 handles; its checked `Window.native_window_handle`
returns an unsupported-platform error for synthetic windows.
Construction is unsafe because external host lifetimes cannot be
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
