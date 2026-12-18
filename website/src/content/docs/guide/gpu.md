---
title: GPU Rendering and Compute
description: Draw a frame, run a WGSL compute shader, and move data safely between Carrot and a GPU.
---

Import `gpu` directly. The same program can use Vulkan, Metal, Direct3D 12
or OpenGL/GLES, depending on the installed provider and driver. You don't
need a window to render an image or dispatch a compute shader.

## Pick an adapter

Install [wgpu-native v29.0.1.1](https://github.com/gfx-rs/wgpu-native/releases/tag/v29.0.1.1).
Set `CARROT_WGPU_LIBRARY` to the absolute path of the library, or put it
on the system library path. From a Carrot source checkout you can download
the pinned release and verify its checksum with:

```sh
export CARROT_WGPU_LIBRARY="$(python3 packages/gpu/tools/provider.py target/wgpu)"
carrot run packages/gpu/examples/headless.ct -- Auto
```

Use `Device.open(Backend.Auto)` for normal setup. Auto prefers hardware
and falls back to software. To inspect the available adapters first:

```carrot
use gpu.Instance

fn main() {
    match Instance.new() {
        Result.Ok(instance) => {
            let adapters = instance.enumerate_adapters().unwrap()
            for i in 0..adapters.len() {
                let info = adapters[i].info()
                println("{:?}: {} (software={})", info.backend, info.name, info.software)
            }
        },
        Result.Err(err) => println("GPU unavailable: {}", err),
    }
}
```

Request an adapter from the instance with `request_adapter()`. Pass
`Power.Low` for a lower-power device, or use `request_adapter(Power.High, true)`
to require a software adapter for testing. Inspect `adapter.features()` and
`adapter.limits()` before requesting nondefault capabilities. Unsupported
requirements return an error rather than silently selecting something else.

On Windows, run `python tests/check_gpu_backends.py` from a Visual Studio
Native Tools Command Prompt to include the C presentation shader check.
`cl.exe` on `PATH` alone is not enough: MSVC also needs the SDK/CRT `INCLUDE`
and `LIB` environment. In a plain shell, the backend matrix still runs and
the script explains why the optional C check was skipped.

## Draw a frame

A `QuadBatch` records rectangles, rounded corners and tinted images in
painter's order. Positions are physical pixels, top left first. Colors are
straight-alpha `0xRRGGBBAA`. One batch needs one draw, even when it contains
both solid and textured rectangles.

```carrot
use gpu.{Device, GpuError, QuadBatch}

fn draw(device: &mut Device): Result<(), GpuError> {
    let target = device.render_target(160, 96)?
    let white: [u8; 4] = [255, 255, 255, 255]
    let atlas = device.rgba_texture(1, 1, white[0..4])?
    let mut batch = QuadBatch.new()
    batch.rect(16.0, 16.0, 128.0, 64.0, 12.0, 0x36c98fff)
    batch.clip(24.0, 24.0, 112.0, 48.0)
    batch.rect(8.0, 44.0, 80.0, 8.0, 0.0, 0xffffffc0)
    device.draw_batch(&target, &batch, &atlas, 0x18202bff)?
    let image = device.read_rgba(&target)?
    println("{} RGBA bytes", image.len())
    Result.Ok(())
}

fn main() {
    if let Result.Ok(mut device) = Device.open() {
        draw(&mut device).unwrap()
    }
}
```

Keep the device, target and atlas for the next frame and reuse the batch
with `batch.clear()`. For images, pass normalized atlas edges to `batch.image`.
Update a same-sized atlas with `device.update_rgba` rather than recreating
the texture. To add one glyph, use `device.update_rgba_region` with its
rectangle and the byte stride of the source rows. Use `append_batch` to draw over existing content.

`read_rgba` assumes render targets store premultiplied color, as `QuadBatch`
uses. If a custom shader writes **straight-alpha** color or data, use
`read_rgba_raw` to keep the exact channel values, including RGB at alpha zero.
Both return tightly packed RGBA, swizzling BGRA if needed. For native storage
order and alignment, use `copy_texture_to_buffer` instead.

Readback intentionally waits for the GPU. For a live window use
`surface.present(&mut device, &target)` instead. Construct a surface from
a real `window.RawWindowHandle`, or a CAMetalLayer on macOS, and keep the
host alive until the surface drops. Only this native handoff requires
`unsafe`. Resize both the target and surface to the drawable's physical
dimensions. A zero-sized surface suspends presentation while minimized.

## Run a compute shader

Use the default entry point `main` and let the pipeline infer its group
layout. This shader doubles each of four input values. The doubled braces
are literal WGSL braces in a Carrot string.

```carrot
use gpu.{BufferUsage, Device, GpuError, MapMode}

fn double(device: &Device): Result<(), GpuError> {
    let shader = device.shader("
        @group(0) @binding(0) var<storage, read_write> data: array<u32>;
        @compute @workgroup_size(1)
        fn main(@builtin(global_invocation_id) id: vec3u) {{
            data[id.x] *= 2u;
        }}")?
    let pipeline = device.compute_pipeline(&shader)?
    let queue = device.queue()?
    let numbers: [u32; 4] = [1, 2, 3, 4]
    let data = device.buffer(16, BufferUsage.storage())?
    queue.write_u32(&data, 0, numbers[0..4])?
    let mut builder = pipeline.bind_group_layout(0)?.bindings()?
    builder.buffer(0, &data)?
    let group = builder.finish()?
    let mut pass = device.command_encoder()?.begin_compute()?
    pass.set_pipeline(&pipeline)?
    pass.set_bind_group(0, &group)?
    pass.dispatch(4)?
    let mut commands = pass.end()?
    let mut result = device.buffer(16, BufferUsage.readback())?
    commands.copy_buffer(&data, 0, &result, 0, 16)?
    queue.submit(commands.finish()?)?
    result.map_async(MapMode.Read)?
    println("last value: {}", result.mapped_u32()[3])
    result.unmap()?
    Result.Ok(())
}

fn main() {
    if let Result.Ok(device) = Device.open() {
        double(&device).unwrap()
    }
}
```

A pass temporarily owns its encoder. Calling `end()` gives it back for
copies or more passes. Submission consumes the finished commands but
doesn't wait. Mapping parks only the calling task until the result is
ready. Views from `mapped_range()`, `mapped_u32()` and `mapped_f32()` borrow
the buffer, so Carrot rejects unmapping or dropping it while a view is live.

## Handle failures

If setup fails, `Instance.new` and `Device.open` include the location where
your Carrot code called them. `Device.open` names that operation and preserves
the failing stage (runtime, adapter or device) in the message. For a missing
runtime, check that `CARROT_WGPU_LIBRARY` names the pinned library itself, not
its directory.

Invalid WGSL reports a shader source position alongside the Carrot call
site. To inspect provider validation errors across several calls, pair
`device.push_error_scope()` with `device.pop_error_scope()`. Individual
operations still return their errors.

On device loss, inspect `device.lost_message()`. Try `device.recreate()`
to repeat the original selection and feature requests. If it succeeds,
rebuild the surface, targets, pipelines and bindings. Their old device
identity no longer matches the replacement.
