# GPU backends and native provider

Issues #625, #1351. See [GPU API](gpu.md) for user-facing behavior.

**GB1 — one ABI.** The desktop provider is
[wgpu-native v29.0.1.1](https://github.com/gfx-rs/wgpu-native/releases/tag/v29.0.1.1).
The pinned release headers, provenance and licenses are under
[packages/gpu/native](../packages/gpu/native/README.md). No driver or network
is needed to compile an ordinary program. The optional
[installer](../packages/gpu/tools/provider.py) verifies the archive SHA256
before extracting just the dynamic library. An explicit
`CARROT_WGPU_LIBRARY` overrides normal lookup. Set it to the absolute path
of a trusted library. Otherwise use libwgpu_native.so, libwgpu_native.dylib
or wgpu_native.dll. Missing libraries, missing entry points and incompatible
version numbers are errors when opening the instance. The module stays
loaded for the process lifetime, not the lifetime of a particular instance.

**GB2 — binding boundary.** Run
`python3 packages/gpu/tools/bindgen.py --carrot target/ci/carrot --check`
on Linux x86-64. `carrot bindgen` processes both `wgpu.h` and `webgpu.h`.
The golden is a digest of the complete generated module (use
`--raw /tmp/wgpu.ct` to inspect it), plus the exact generated dispatch list.
Carrot does not call foreign function pointers or pass C aggregates by value.
The private C11 bridge uses the headers' typed procedure signatures, packs
native descriptors, and owns foreign callback storage. The scalar declarations
in `src/ffi.ct` are generated from `carrot_gpu.h` and marked private. The public
resource, descriptor, error, and task-parking interfaces are Carrot. Importing
the official package selects a compiler-embedded, allowlisted translation
unit, not arbitrary package C code or a user-supplied build hook.

**GB3 — selection.** `Instance.new(backend)` restricts the native instance to
the selected backend. A forced backend never silently selects another one.
`enumerate_adapters()` returns all adapters exposed by the instance. Auto
tries hardware before software, retaining the first software candidate if
no hardware exists. Within this policy its backend order is:

| Target | Auto order | Native presentation |
| --- | --- | --- |
| Linux | Vulkan, GL | Xlib, XCB, Wayland |
| Windows | Dx12, Vulkan, GL | HWND |
| macOS | Metal, Vulkan, GL | CAMetalLayer |

Only backends compiled into the installed provider can be selected. A Vulkan
translation layer alone does not add Vulkan to a Metal-only build. GL includes
OpenGL ES where exposed by the provider. The WebAssembly/browser WebGPU target
is separate (#1529); these rules describe native desktops.

**GB4 — capabilities.** Prefer high performance by default; `Power.Low` requests
low power. An explicit fallback request requires a software adapter. A CPU
driver such as lavapipe is still a real WebGPU adapter: no CPU renderer is
substituted inside this package. The default feature request is empty.
Applications query capabilities at run time, not from platform names.

| Backend | Baseline in the shared test | Examples of conditional capabilities |
| --- | --- | --- |
| Vulkan | WGSL compute, storage buffers, RGBA8 render, staging | Timestamp queries, f16, BC, depth-clip control |
| Metal | Same, on a Metal-capable host | Timestamp queries, f16, BC, filterable float32 |
| Dx12 | Same, on a compatible adapter or WARP | Timestamp queries, f16, BC, depth-clip control |
| GL | Same on a compute-capable driver | Entry points and extensions depend on the GL/GLES context |

The table is not a guarantee of any optional feature, driver or hardware.
`Adapter.features()` reports availability; `Device.features()` reports the
enabled subset. Limits cover buffer and storage binding size, maximum 2D
dimension, bind groups, workgroups per dimension and invocations per
workgroup. A requested larger buffer limit is checked against the adapter.
Indirect commands keep the provider's indirect-call validation flag enabled
in all profiles. Query `indirect_first_instance` before requesting nonzero
first-instance values. Use the unsafe extension boundary for unsupported
native capabilities.

**GB5 — asynchronous operations.** The pinned provider invokes adapter/device
request and error-scope callbacks inline. Requests and enumeration run off
the calling worker. Map and queue-completion callbacks run as the device is
polled. Callback jobs retain their inputs on the heap until both the caller
and the callback have relinquished them. A nonblocking poll first handles
immediate completions. A pending operation parks only the calling task
(IO1); a `blocking` extern (IO4) does the potentially blocking work on the
reactor helper pool. There is no timer loop or dedicated thread per request.
No view or pointer into a parked task's stack is handed to an asynchronous
callback. The device retains its
instance and adapter; every child retains the device context, including the
callback messages. Build-profile debug assertions enable native debugging
and validation flags by default. Layers still need to be installed by the
host. Message text is copied, bounded and UTF-8 aligned before callback return.

**GB6 — window handles.** Pass a real Win32 HWND/HINSTANCE pair, Xlib display
and XID, XCB connection and XID, or Wayland display and wl_surface through
`Device.surface`. On macOS call `Device.metal_surface` with the view's active
CAMetalLayer, not its NSView address. Keep the display, window and layer
alive and obey the host thread restrictions until the surface drops. Never
pass mock or synthetic handles. Capability selection prefers non-sRGB BGRA8
or RGBA8 and FIFO where available. For an sRGB-only surface the blit shader
undoes the transfer function before hardware encoding. A minimized surface
is unconfigured until a nonzero resize.

**GB7 — extensions.** `unsafe { owner.raw_handle() }` borrows the provider handle;
it does not transfer a reference. Users of native extensions must not release
it, outlive its owner, change mapping or command state behind the wrapper, or
violate WebGPU synchronization. The `timestamp_period` extension demonstrates
this escape hatch on a live queue. Raw API misuse, invalid external handles
or fatal provider/driver failures cannot be recovered by Carrot validation.

**GB8 — matrix.** With a local compiler in `target/ci`:

```sh
export CARROT_WGPU_LIBRARY="$(python3 packages/gpu/tools/provider.py target/wgpu)"
python3 tests/check_gpu.py
python3 tests/check_gpu_backends.py
```

The latter checks generated bindings on the canonical target, missing-runtime
diagnostics, the same backend matrix, and BGRA/sRGB blits using real offscreen
attachments. It also injects timeout and occlusion statuses and the
device-lost callback to check recovery without deliberately resetting
hardware. Test ordinary and forced
software selection separately. On Linux CI require the Vulkan software path
with `--require-backend Vulkan --require-software` and Mesa's lavapipe ICD.
On Windows use a compatible Direct3D/WARP adapter; on macOS use the available
Metal device. `--allow-no-adapter` is reserved for runners with a working
provider but no exposed adapters. Missing backends report a reason. Missing
libraries, validation failures, rejected device requests and incorrect
results never count as a successful adapter test.
