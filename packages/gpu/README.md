# gpu

Hardware-accelerated graphics and compute for native Carrot programs. Import
`gpu` directly. The safe front end is Carrot; the private runtime provider
is [wgpu-native v29.0.1.1](https://github.com/gfx-rs/wgpu-native/releases/tag/v29.0.1.1).
Vulkan, Metal, Direct3D 12 and OpenGL/GLES share one API where the host
provides them. Software adapters can run the same code without a physical GPU.

## Run it

Install a matching library on the system, or opt in to a pinned download
from this checkout. Nothing downloads at build time.

```sh
export CARROT_WGPU_LIBRARY="$(python3 packages/gpu/tools/provider.py target/wgpu)"
carrot run packages/gpu/examples/headless.ct -- Auto
```

On Windows PowerShell, use
`$env:CARROT_WGPU_LIBRARY = python packages/gpu/tools/provider.py target/wgpu`.
A C11 compiler is needed for the official package's native bridge. The
provider and a compatible driver are required at run time, not link time.
The example prints the actual adapter, compares a WGSL matrix multiply
with `math.Matrix`, reduces eight values and reads back two tiny images.
For a software Vulkan adapter use `-- Vulkan software` with Mesa lavapipe.

## Draw without a display

```carrot
use gpu.{Backend, Device, QuadBatch}

fn main(): Result<()> {
    let mut device = Device.open(Backend.Auto)?
    let target = device.render_target(320, 200)?
    let white: [u8; 4] = [255, 255, 255, 255]
    let atlas = device.rgba_texture(1, 1, white[0..4])?
    let mut batch = QuadBatch.new()
    batch.rect(24.0, 20.0, 100.0, 40.0, 8.0, 0x36c98fff)
    device.draw_batch(&target, &batch, &atlas, 0x18202bff)?
    let rgba = device.read_rgba(&target)?
    println("{} bytes", rgba.len())
    Result.Ok(())
}
```

Reuse the device, target, atlas and batch between frames. Call `batch.clear()`
to reset the commands without discarding capacity. Use a sampleable image or
previous render target with `batch.image` for tinted images or glyphs. A batch uses
one instanced draw. `append_batch` preserves previous pixels. For a live
window, present the target through a `Surface` instead of reading it back.

For a frame mixing text, photos and icons, keep the atlas textures in a
list. Call `batch.bind(slot)` before images to select their atlas. Submit
once with `device.draw_batches(&target, &batch, textures.as_slice(), background)?`.
The GPU switches bindings in painter's order without another upload or
submission. Adjacent images from one atlas and intervening solid fills
share a draw. Slots are checked before the target is cleared.

To smooth scaled images, call `batch.set_filter(SamplerFilter.Linear)`.
It applies bilinear sampling at mip level zero to every image in that
batch, including damage draws, and survives `clear()`. Nearest remains
the default. Pad the edges of atlas tiles to keep bilinear samples from
bleeding into neighbors. For translucent textures, use a premultiplied
source when you need interpolation across transparent colors; straight
sources are filtered as straight RGBA and then premultiplied as before.

For glowing particles or light overlays, opt in with
`batch.set_blend(QuadBlend.Additive)`. Additive sums premultiplied RGB and
alpha, clamping each channel on the RGBA8 target. It works with either atlas
alpha convention and does not affect filtering, clipping or draw count.
Source-over remains the default. The chosen blend survives `clear()`; put
ordinary overlays in a separate source-over batch. A damage replacement
still clears its region before applying the batch's blend.

For partial redraw, `device.draw_region(&target, &batch, textures.as_slice(), background, x, y, w, h)?`
replaces just that rectangle, even for a transparent background. It also
clips the entire batch to the rectangle, preserving everything outside it.

When two changes are far apart, use `device.draw_regions(&target, &batch,
textures.as_slice(), background, regions)?` with up to eight disjoint
`Region` values. For multiple regions, set `batch.clip` per item so each
clip fits a single region. The GPU clears only those areas and paints
the clipped items once without redrawing the gap.

When saving a Radish or `QuadBatch` target, `read_rgba` converts premultiplied
pixels to straight-alpha RGBA8. `read_rgba_raw` ignores the declared alpha
encoding and preserves exact channels, including RGB under zero alpha. Both
remove row padding and reorder BGRA to RGBA. For storage-order bytes and row
padding, use `copy_texture_to_buffer`. Keep packed readback off the frame path.

## Reuse a render target as an image

Enable just rendering and sampling for an intermediate texture. There is no
readback or CPU re-upload between passes.

```carrot
use gpu.{Device, GpuError, QuadBatch, TextureFormat, TextureUsage}

fn composite(device: &mut Device): Result<(), GpuError> {
    let uses = TextureUsage.render_attachment().combine(TextureUsage.texture_binding())
    let layer = device.texture_with_usage(16, 16, TextureFormat.Rgba8Unorm, uses)?
    let frame = device.render_target(64, 40)?
    let white: [u8; 4] = [255, 255, 255, 255]
    let atlas = device.rgba_texture(1, 1, white[0..4])?
    let mut batch = QuadBatch.new()
    batch.rect(0.0, 0.0, 16.0, 16.0, 0.0, 0x36c98f80)
    device.draw_batch(&layer, &batch, &atlas, 0)?
    batch.clear()
    batch.image(4.0, 4.0, 16.0, 16.0, 0.0, 0.0, 1.0, 1.0, 0xffffffff)
    device.draw_batch(&frame, &batch, &layer, 0)
}
```

`QuadBatch` handles straight and premultiplied RGBA8 or BGRA8 sources,
without multiplying a premultiplied source by its alpha twice. The output
must be a separate premultiplied RGBA8 render attachment. A custom shader
can instead sample a texture view directly. Match writes to its destination's
`TextureAlpha`, and add copy-destination usage to allow RGBA8 uploads.
`rgba_texture` is a sampleable straight-alpha image, not a render attachment;
use `texture_with_usage` to combine those roles.

## Go lower level

1. Create a shader with `device.shader(wgsl)`. Double WGSL braces in Carrot
   string literals, or load a shader file as text.
2. Use `device.compute_pipeline(&shader)` or
   `device.render_pipeline(&shader, &config)`. Reuse the compiled pipeline.
3. Get `pipeline.bind_group_layout(0)`, add resources with `bindings()`,
   and finish the group. Explicit layouts can be shared instead.
4. Start `device.command_encoder()`. Beginning a pass takes the encoder;
   `pass.end()` returns it. Finish the encoder and submit the commands once.
5. For readback, record a copy into `BufferUsage.readback()`, submit it and
   call `map_async(MapMode.Read)`. End all borrowed views before `unmap()`.

For GPU-generated work, combine `BufferUsage.storage()` with
`BufferUsage.indirect()`. A compute pass can write dispatch or draw
arguments for the following pass in the same submission. The
[headless example](https://github.com/RicardoMilos7/carrot/blob/main/packages/gpu/examples/headless.ct) compares a direct triangle with
two GPU-generated draws without a CPU round trip between passes.

See the [guide](https://github.com/RicardoMilos7/carrot/blob/main/website/src/content/docs/guide/gpu.md),
[API rules](https://github.com/RicardoMilos7/carrot/blob/main/spec/gpu.md), [backend matrix](https://github.com/RicardoMilos7/carrot/blob/main/spec/gpu-backends.md),
[provider licenses](https://github.com/RicardoMilos7/carrot/blob/main/packages/gpu/native/README.md) and [full example](https://github.com/RicardoMilos7/carrot/blob/main/packages/gpu/examples/headless.ct).

## Write an image in a compute pass

Create a single-level `Rgba8Unorm` texture with
`TextureUsage.storage_binding()`. Add `TextureUsage.copy_src()` if you
want to copy or read back the result. Add `copy_dst()` if you need to
initialize it from pixels. Do not mix storage with sample or render usage.
The device needs a storage texture slot, and the dimensions must fit its
limits, 16,384 pixels per axis and 16 Mi texels total.

Declare `texture_storage_2d<rgba8unorm, write>` in WGSL and use
`textureStore` with integer texel coordinates. Check coordinates against
`textureDimensions` when rounding the dispatch up to workgroup size.
Use `BindingType.WriteOnlyRgba8StorageTexture` and `ShaderStage.Compute`
for the slot in an explicit group layout, then build the pipeline with
`compute_pipeline_with_layout`. Add the view with
`builder.storage_texture(binding, &texture.view()?)`. There is one writable
image slot per pipeline; this does not add inferred, render, read-only or
read-write storage bindings. The shader must write channels in the
texture's declared alpha convention.

End the compute pass before recording a copy into an ordinary sampleable
RGBA8 copy destination. That copy and dispatch can share one submission,
without reading back to the CPU. Set `CARROT_GPU_STORAGE_TEXTURE_TEST_BACKEND`
to `gl` or `vulkan` when running the GPU tests to require the named
software backend and exact offscreen pixel checks. Supply an existing
provider and software driver; these tests do not install one.

## Upload a BC1 mip chain

On an adapter advertising `texture_compression_bc`, request a device with
that field set in `Features`. The default device does not enable it.
`Device.bc1_mip_chain(width, height, levels)` creates a linear BC1 RGBA
UNORM texture with shader sampling and compressed uploads only. The base
width and height must both be multiples of four, but a lower mip can
contain partial edge blocks. `Bc1Texture.mip_extent` reports its logical
texel size. Its `view()` binds as a floating-point 2D texture; ordinary
RGBA texture operations and `QuadBatch` do not accept this type.

Call `Device.update_bc1_mip` on each level with exactly
`ceil(width/4) * ceil(height/4) * 8` packed bytes for that level, top block
row first, without copy-buffer row padding. No mip generation or color
conversion is performed. Applications importing legacy DDS can use
`images.inspect_dds_bc1_mips` to take those slices from the original byte
buffer. If compression is unavailable or the base size is unaligned, use
`images.decode_dds_bc1_mips` with `Device.rgba_mip_chain` instead.

The standalone `tests/bc1_mips.c` fixture mocks the descriptor and queue
writes. To require the offscreen shader oracle on an already provisioned
adapter, set `CARROT_GPU_BC1_ORACLE` to `vulkan`, `gl`, `metal` or
`dx12` when running the GPU tests. It fails rather than skipping when the
selected adapter cannot enable BC1.

## Measure batching and atlas uploads

With the same provider setup as above, choose an available backend:

```sh
carrot run packages/gpu/benchmarks/quad_batch.ct --release -- Vulkan
```

The program prints the actual adapter, warms up each path and checks that
both produce identical readback bytes. It times nine alternating pairs and
reports the median wall time in microseconds, including a queue completion
wait per sample. Drawing compares four 320 × 192 frames of 64 rounded
rectangles submitted individually with the same four frames submitted in
one batch each. Uploading compares 16 full 512 × 512 RGBA8 writes with 16
strided 16 × 16 writes from the same page. This is a headless comparison of
two ways to use the API, not a window frame rate or a GPU-only timestamp.

To measure upload, submission and mapping latency rather than throughput:

```sh
carrot run packages/gpu/benchmarks/readback.ct --release -- Vulkan
```

This reports the median of nine trials after warmup. Each trial performs
128 serial round trips of 64 bytes: upload a changing sequence number,
copy into a readback buffer, wait for mapping, verify it and unmap. Use
`GL`, `Metal`, `Dx12` or `Auto` for other adapters.

To measure a small damage repaint through large overlapping layers:

```sh
carrot run packages/gpu/benchmarks/damage.ct --release -- Vulkan
```

This submits eight adjacent 24 × 32 clips over four layers in a retained
960 × 540 target, including an image and two translucent rounded panels.
It times through queue completion and verifies every pixel against a full
render inside the clips and transparent black everywhere else.


## Configure ordinary texture sampling

`device.sampler(false)` and `device.sampler(true)` retain the nearest and
linear edge-clamping shortcuts. For an explicit sampler, start with
`SamplerConfig.new()` and choose U/V/W address modes, min/mag/mip filters,
and LOD bounds. For example:

```carrot
use gpu.{Device, GpuError, Sampler, SamplerAddress, SamplerConfig, SamplerFilter}

fn tiled(device: &Device): Result<Sampler, GpuError> {
    let mut config = SamplerConfig.new()
    config.address_u = SamplerAddress.Repeat
    config.address_v = SamplerAddress.MirrorRepeat
    config.min_filter = SamplerFilter.Linear
    config.mag_filter = SamplerFilter.Linear
    device.sampler_with(&config)
}
```

The provider may reduce requested anisotropy. A level above 1 requires
all three filters to be linear. Mip filtering does not allocate mip levels.

For shadow comparisons, add texture-binding usage to a Depth24Plus texture
and set `config.compare = Option.Some(Compare.Less)` (or another comparison).
An explicit group layout uses `BindingType.DepthTexture` with
`BindingType.ComparisonSampler`. Ordinary nearest-only layouts can instead
use `BindingType.NonFilteringSampler`. Depth24PlusStencil8 sampling, border
color and LOD bias are not included.


### Sample one-byte masks

Use `device.r8_mask(width, height, bytes)` for shader-owned glyph, coverage
or other scalar masks. Supply exactly `width * height` bytes in tightly
packed top-first rows. This allocates one R8Unorm level and requires no
optional device feature. The package limits each axis to 16,384 texels
and each mask to 16 MiB, also subject to the device's dimension limit.

Bind `mask.view()?` as an ordinary `BindingType.Texture` /
`texture_2d<f32>`. Read `.r` for coverage in [0, 1]; the sample's alpha
channel is 1, not the mask. No sRGB or alpha conversion is performed.
`device.update_r8_mask(&mask, bytes)` replaces the same storage without
rebuilding existing views or bind groups. The separate `R8Mask` type is
not an RGBA image, quad atlas, attachment, or readback/copy source.

### Sample two-byte channels

Use `device.rg8_texture(width, height, bytes)` when a shader needs two
independent linear channels, for example a two-component lookup or two
coverage masks. Each texel is R then G, in tightly packed top-first rows
of `width * 2` bytes (including odd widths). This is one RG8Unorm level,
limited to 16,384 texels per axis, the device's dimension limit, and 16 MiB
of data. It does not require an optional feature or change color encoding.

Bind `texture.view()?` as `BindingType.Texture` / `texture_2d<f32>`.
The shader gets normalized red and green, blue zero, and alpha one. Normal
nearest or linear sampling works with the corresponding sampler.
`device.update_rg8_texture(&texture, bytes)` replaces the entire contents
without recreating a view or bind group. This typed source is not an RGBA
image/atlas, copy or readback source, storage binding, or render target.

### Upload mip chains

Allocate an RGBA8 chain with `device.rgba_mip_chain(width, height, levels)`
and use `texture.mip_extent(level)` for the expected dimensions. Upload
each level with `device.update_rgba_mip(&texture, level, bytes)` before
sampling. Level zero is the full image; later levels halve each axis
(rounding down, but never below one). Select `SamplerFilter.Linear` for
`mip_filter` to interpolate between levels.

Mip chains support texture bindings and copies, not rendering into a mip
level. The ordinary upload, readback, and copy APIs still refer to the
base image. The library does not generate downsampled pixels for you.


## Reuse static or dynamic uniform records

With an explicit `BindingType.Uniform` slot, make one bind group for each
fixed record offset. `builder.buffer` checks the buffer's Uniform usage,
the device's uniform alignment, and the resolved size. Size zero selects
the rest of the buffer, which must also fit the uniform binding limit.
The error names the slot and is returned before the provider validates the
group. This check also applies to explicit layouts retrieved from a pipeline.

Use an explicit layout with `BindingType.DynamicUniform` for per-object
uniform records. Pad each record's stride to
`device.uniform_offset_alignment()`, and bind the size of one record,
not the entire buffer. In a compute or render pass,
`set_bind_group_offsets(index, &group, offsets)` shifts each uniform's
bound range by the supplied byte offset. Pass offsets in ascending binding
number, regardless of descriptor order. This does not resize the range or
rewrite the buffer. A zero binding size selects the remainder, so it leaves
no room for a nonzero offset.

For writable compute output, declare a `BindingType.DynamicStorage` slot with
`ShaderStage.Compute` and use a storage buffer. Align the base and each shift
to `device.resource_limits()?.min_storage_buffer_offset_alignment`. Use a
nonempty multiple-of-four size for one record. When mixing storage and
uniform offsets, supply one list sorted by binding number, not by buffer
kind. The enabled device limits both the binding size and the number of
dynamic storage slots. Read-only and graphics dynamic storage are not exposed.

## Time a GPU pass

Check that the adapter supports `timestamp_query` and request the feature
when creating the device. Allocate `device.timestamp_queries(2)` and pass
two distinct indices to `begin_compute_timed` or `begin_render_timed`.
These record the pass boundaries, not arbitrary points inside a pass.

Resolve those indices into a `BufferUsage.query_resolve()` buffer at a
256-byte-aligned offset, copy the results into a regular readback buffer,
then submit and map. `Buffer.timestamp_ticks` reads each eight-byte result
from mapped memory. `Queue.timestamp_delta_ns` subtracts the integer ticks
before applying the device's period. Coarse timestamps can yield a zero
duration. Neither readback nor window presentation is part of the measured
pass, and a software adapter's timing is not hardware performance.

```sh
carrot run packages/gpu/examples/gpu_timestamps.ct -- GL
```

## Query resource limits

`adapter.resource_limits()` reports the adapter's available bounds;
`device.resource_limits()` reports the bounds actually enabled on its
device. Use the latter to validate allocations and layout choices. Values
cover texture dimensions and array layers, group/texture/sampler counts,
uniform size and offset alignment, vertex layout limits, color attachments,
and compute workgroup dimensions. The original compact `limits()`
and feature flags remain unchanged. A reported limit is not a guarantee
that the package yet exposes every resource type or format up to that limit.

## Split mesh and instance inputs

Use `Device.render_pipeline_streams(shader, config, streams)` for one
or more separately bound vertex buffers. Each `VertexBufferLayout`
has a stride, its own attribute list, and a per-instance flag.
Pass the layouts in slot order and call
`pass.set_vertex_buffer_slot(slot, buffer)` for each one before drawing.
Keep the legacy vertex fields of `RenderConfig` at their defaults.
`render_pipeline_with_layout_streams` is the explicit bind-group variant.
The original one-stream API is unchanged; `set_vertex_buffer` sets slot zero.

A stride is a positive multiple of four. A field starts at an offset
aligned to the smaller of four and its format width and must fit inside
the record. Location numbers must be unique across all slots. Compact
integer, normalized, half-float, BGRA and packed formats use the WebGPU
vertex format rules. Normalized and half-float inputs arrive at the
shader as `f32` scalars or vectors. Consult the device's resource limits
for the maximum number of slots and attributes.

A direct draw validates the accessed record range in each bound stream
using `first_vertex` or `first_instance`. An indexed draw validates the
index buffer and instance streams; it cannot inspect GPU index values.
Indirect commands check that required buffers are bound and leave the
GPU-provided counts to the provider.

## Blend or mask a color attachment

Use `Device.render_pipeline_color` with `ColorTargetConfig` to replace
the default color write mask or supply separate RGB and alpha equations.
For example, build the RGB equation with `BlendComponent.new(BlendFactor.One,
BlendFactor.One)` for additive color, then pair it with
`BlendComponent.replace()` to write the source alpha. Set `color.writes`
to `ColorWrites.rgb()` if the draw must preserve destination alpha.

Leave `RenderConfig.blend` at `BlendMode.Replace` to use the custom
configuration. Min and Max require One for both factors. For Constant or
OneMinusConstant, call `pass.set_blend_constant(r, g, b, a)` with normalized
components before drawing; it stays set when switching pipelines within
the pass. Dedicated methods combine the same color settings with
explicit resource layouts and independent vertex streams. This custom-blend
API still uses one single-sample color attachment.

### Look up a pipeline bind group layout

For a pipeline built with an explicit `PipelineLayout`,
`bind_group_layout(index)` rejects indices outside the declared list,
including index zero on an explicitly empty pipeline layout. An empty
group deliberately included in that list is still valid. For inferred
layouts, group metadata is currently provided by the backend: an empty
returned layout alone does not prove that the shader uses that group.

## Resolve a four-sample color pass

Use `Device.multisampled_color` for a dedicated non-sampleable, non-copyable
RGBA8 or BGRA8 attachment. Build a matching pipeline with
`Device.render_pipeline_multisampled`. The ordinary resolved target must
have render attachment usage and match the source's device, dimensions,
format and alpha convention.

```carrot
let source = device.multisampled_color(640, 480)?
let target = device.render_target(640, 480)?
let config = RenderConfig.new()
let pipeline = device.render_pipeline_multisampled(&shader, &config)?
let mut pass = device.command_encoder()?.begin_render_resolve(&source, &target, 0x102030ff)?
pass.set_pipeline(&pipeline)?
pass.draw(3)?
device.queue()?.submit(pass.end()?.finish()?)?
```

The pass clears and discards the multisample source, preserving only the
resolved destination. Use the ordinary `Texture` destination for subsequent
sampling, presentation or readback, according to its usages. Existing passes
and `RenderConfig` literals remain unchanged. This path does not add
multisampled depth, multiple color attachments, custom blend equations,
custom sample masks, or persistent multisample contents.

To use the fragment's alpha to select covered samples, replace the pipeline
builder in the example with `device.render_pipeline_alpha_to_coverage(&shader, &config)?`.
For explicitly shared resource layouts, use
`render_pipeline_alpha_to_coverage_with_layout`. The fragment shader must
output RGBA at `@location(0)` and must not output a sample mask. Alpha zero
preserves the multisample attachment's existing samples; the resolve still
writes the target. Alpha one adds no sampling restriction. Intermediate
coverage varies by implementation. This is not
alpha blending or automatic premultiplication. Regular four-sample pipelines
still use all rasterized samples. No desktop or Radish renderer change is
implied.

## Draw without a color attachment

For a depth prepass or shadow-map pass, create a renderable
`Depth24Plus` texture and call `encoder.begin_depth_only(&depth)`.
Build a matching pipeline with `Device.render_depth_pipeline` and
`RenderConfig.depth = Option.Some(TextureFormat.Depth24Plus)`. The
shader needs only its vertex entry point; no fragment stage or
placeholder color texture is required. The pipeline still honors the
configured depth comparison and depth-write switch.

The pass defaults to clearing to 1 and storing the result. Use
`DepthLoad.Load` to preserve a previously written attachment, or
`AttachmentStore.Discard` if no later pass needs it. Don't sample a
discarded attachment before writing it again. To sample a stored depth
texture later, give it both render-attachment and texture-binding usage
and bind it with a comparison sampler.

### Offset triangle depth

Opt in with `Device.render_depth_pipeline_with_bias(&shader, &config, DepthBias.new(2, 1.0))`
for a depth-only pass, or `Device.render_pipeline_with_bias` for a color
pass with depth. Set `config.depth = Option.Some(TextureFormat.Depth24Plus)`
and use triangle-list or triangle-strip topology. The constant is in
adapter-dependent depth units; slope scale multiplies the triangle's depth
slope. Both default to zero, and ordinary pipeline constructors are unchanged.
Tune the sign and size for your depth comparison and projection.

These single-sample constructors use inferred groups and the legacy single
vertex stream. Bias is pipeline state, not a per-draw setting. Depth/stencil
formats other than Depth24Plus and non-finite slopes are rejected. Bias clamp
is not exposed because it is not portable across the current native adapters.

## Select a native presentation policy

`Device.surface_with` and `Device.metal_surface_with` accept a
`SurfaceConfig` with physical extent, format, present mode and
compositor alpha. The old constructors still pick the preferred 8-bit
RGBA/BGRA format, FIFO and opaque when supported. A specific choice
must appear in the surface's advertised capabilities: unsupported
requests fail when configuring rather than silently falling back.

Create a surface with zero extent to query `surface.capabilities()`
before rendering. The capability snapshot owns its lists and exposes
the supported SDR formats and modes in API order. After configuration,
`surface.configuration()` reports the chosen values, or returns
`None` while suspended. Resize and surface recovery retain the
requested choices. `desired_frame_latency` is a wgpu-native hint:
0 leaves the default, 1 favors latency, and 2 or more may allow greater
overlap. It is not a measurement of compositor latency.

RGBA/BGRA linear and sRGB 8-bit formats are supported, not HDR.
The source is still a premultiplied render target. An unpremultiplied
surface receives converted straight-alpha pixels before any sRGB
transfer. The compositor and window host still determine whether the
window can be translucent.

## Draw a textured mesh in a native window

`examples/windowed_cube.ct` keeps camera transforms in a uniform buffer,
samples a 2×2 texture, and draws a depth-tested cube into an ordinary
color target. `Surface.try_present` shows that target in a live window.
Color/depth attachments resize in physical pixels; a hidden or zero-sized
window suspends presentation. The app closes on Escape or after 30 seconds.

```sh
carrot run packages/gpu/examples/windowed_cube.ct -- --capture cube.png
carrot run packages/gpu/examples/windowed_cube.ct -- x11
```

The first command requires an OpenGL adapter, including software OpenGL,
but does not open a window. The second requires a real desktop and an
appropriate GPU provider. Use `wayland`, `win32` or `cocoa` instead
on the matching system. This example reports provider failures rather
than hiding them; device loss requires rebuilding the device's resources.
An offscreen capture does not validate swapchain presentation or recovery.
