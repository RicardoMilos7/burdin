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
to reset the commands without discarding capacity. Supply a straight-alpha
RGBA8 atlas and use `batch.image` for tinted images or glyphs. A batch uses
one instanced draw. `append_batch` preserves previous pixels. For a live
window, present the target through a `Surface` instead of reading it back.

For a frame mixing text, photos and icons, keep the atlas textures in a
list. Call `batch.bind(slot)` before images to select their atlas. Submit
once with `device.draw_batches(&target, &batch, textures.as_slice(), background)?`.
The GPU switches bindings in painter's order without another upload or
submission. Adjacent images from one atlas and intervening solid fills
share a draw. Slots are checked before the target is cleared.

For partial redraw, `device.draw_region(&target, &batch, textures.as_slice(), background, x, y, w, h)?`
replaces just that rectangle, even for a transparent background. It also
clips the entire batch to the rectangle, preserving everything outside it.

When two changes are far apart, use `device.draw_regions(&target, &batch,
textures.as_slice(), background, regions)?` with up to eight disjoint
`Region` values. For multiple regions, set `batch.clip` per item so each
clip fits a single region. The GPU clears only those areas and paints
the clipped items once without redrawing the gap.

When saving a Radish or `QuadBatch` target, `read_rgba` converts its
premultiplied pixels to straight-alpha RGBA8. If your own WGSL pass wrote
straight-alpha colors, use `read_rgba_raw(&target)` instead. It retains every
channel value, including RGB under zero alpha, removes row padding, and
reorders BGRA textures to RGBA. For storage-order bytes and row padding, use
`copy_texture_to_buffer`. Both packed readers wait for completion, so keep
readback off your onscreen frame path.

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
