# Desktop host and renderer selection (#668)

**Decision.** The application, event dispatch, retained tree, accessibility
semantics, layout and display list live in Carrot. The host is a transport,
not another widget toolkit. A normal app uses `radish.run`; an embedding that
already has a frame loop can open individual `radish.Desktop` windows:

```carrot
use radish.Desktop

fn main() {
    let host = Desktop.open("Carrot", 640, 480).unwrap()
    let metrics = host.metrics().unwrap()
    assert(metrics.scale > 0.0)
}
```

- **Window.** Use SDL 3.2+ through the private C11 bridge in
  `packages/radish/native/carrot_ui.c`. Consume `window`'s IDs, event vocabulary
  and raw surface handles (#623). The host supplies real HWND, Xlib or
  Wayland handles, or an SDL-owned CAMetalLayer. Synthetic handles are
  never passed to a graphics driver. No extra GUI event loop (GTK, Qt,
  GLFW) or native widget hierarchy. One process main thread owns windows
  and pumps events for *all* of them. Convert SDL window coordinates to
  device pixels using pixel density and then to layout units using the
  display scale. The two factors need not agree.
- **Painting.** Prefer `gpu` (#625) with reusable device, target and surface;
  present directly without readback when the host has a compatible surface.
  If a GPU device works but there is no surface, `GpuReadback` instead
  transfers the rendered texture to SDL. If the device or provider fails,
  Auto mode rasterizes the same display list in software and retries the
  GPU only on future dirty frames, with a bounded backoff.
  Software presentation wraps the RGBA buffer without taking ownership;
  SDL blits to the window's native format. Use `graphics` (#619) for path
  layers and source-over, not a second Skia runtime. Headless rendering
  must not open a window or require SDL, a GPU or a display server.
  Explicit GPU-only requests must report failure, not silently benchmark
  the software path. Drop GPU resources before destroying their window.
- **Text.** Use `fonts` (#621) and `unicode` rather than independently
  linking a shaping stack into the UI package. Keep deterministic headless
  glyphs available where host fonts are missing.
- **Accessibility.** Build a platform-independent semantic tree with
  stable identities. Use AccessKit's C ABI (#249) for UI Automation,
  NSAccessibility and AT-SPI instead of three implementations of widget
  semantics. A missing adapter does not disable keyboard navigation or
  headless validation.
- **Distribution.** Ship the Carrot sources and the narrow C bridge with
  the official package (#536). The bridge uses private function tables:
  callbacks, borrowed pointer lifetimes and C unions stay on the C side.
  Do not require per-app bindgen, download dependencies at build time or
  link optional runtimes into headless applications. Load SDL via the
  OS loader (`libSDL3.so.0` on Linux, `libSDL3.dylib` on macOS, `SDL3.dll`
  in approved DLL directories on Windows). Install it via the OS package
  manager or ship it with the app and configure its loader paths.
  The GPU provider, text libraries and accessibility adapter have
  independent availability. Use the GPU package's pinned provider, not an
  arbitrary WebGPU library with a potentially incompatible C ABI.

## Licences

SDL3 uses the zlib licence. The GPU package pins wgpu-native (MIT or
Apache-2.0) and WebGPU headers (BSD-3-Clause). AccessKit C is MIT or
Apache-2.0. The optional text stack uses HarfBuzz (MIT-style), FreeType
(FTL or GPLv2), and Fontconfig (permissive, see its COPYING) on Linux;
font licences remain with each font. The bundled glyph masks use the
Bitstream Vera/DejaVu licence; Unicode tables use Unicode License v3.
On Linux, optional native preferences use GIO/GLib (LGPL-2.1-or-later)
and notifications use libnotify (LGPL-2.1-or-later). macOS AppKit and
Windows Shell APIs are supplied by their respective operating systems.
No external shared libraries are redistributed by this package. If
redistributing providers, include their applicable notices and licences.

## Budgets and checks

Targets, not measurements: a stripped release hello-window executable
under 10 MiB excluding shared providers, first 640×480 software frame in
under 100 ms and first GPU frame in under 500 ms (median of 20 warm
process launches on a desktop, excluding build time). Report platform,
provider, driver and cold start separately. Do not equate opening an SDL
dummy window with drawing the first application frame.

From `packages/radish` on Linux with SDL 3.2 installed:

```sh
cc -std=c11 -O2 -Wall -Wextra -Werror tests/native_host.c -ldl -o /tmp/ui-host
SDL_VIDEODRIVER=dummy /tmp/ui-host
```

Add `-DCARROT_CHECK_SDL_ABI` and the SDL include path to check the event
layout against upstream headers and inject keyboard, wheel and text
events. The test exercises independent window lifetimes and actual
software presentation. It rejects invalid extents, orphaned modals, stale
windows and truncated or resized frame buffers. The dummy driver is **not**
a test of native menus, assistive technology or GPU presentation.

### First-frame probe

From the repository root, with the Radish-enabled compiler and SDL3 on
the library search path (Linux):

```sh
carrot build --release packages/radish/examples/first_frame.ct -o /tmp/radish-first
strip -o /tmp/radish-first-stripped /tmp/radish-first
python3 packages/radish/tools/first_frame.py /tmp/radish-first-stripped --gpu
```

Omit `--gpu` if no GPU provider is installed. Add `--native` to open
actual desktop windows. Add `--require-surface` to reject GPU readback. On a
release target with a stripped binary and real desktop, use `--enforce-budgets`
to require a direct GPU surface and fail if either median or the executable size
misses its target. The script does not install or download anything.
It times one first launch, then 20 independent process launches per
backend, reporting the median and 95th percentile. A monotonic timer inside the application measures entry to
`main` through return from presentation of a 640×480 text view. The
external process measurement also includes launch and teardown. Neither
measurement includes compositor scanout. The strict GPU probe fails
rather than silently measuring a software fallback.

Reference run on Debian 13 x86-64, AMD EPYC 9V74, release build, SDL
3.2.10 dummy driver, stripped ELF **3,005,456 bytes** excluding providers:

| Backend | First launch to frame | Median to frame | Median process |
| --- | ---: | ---: | ---: |
| Software | 31.21 ms | 26.66 ms | 29.31 ms |
| wgpu-native v29.0.1.1, Vulkan lavapipe, readback | 102.81 ms | 99.26 ms | 113.89 ms |

The first run may already have warm system and shader caches. These are
headless regression baselines, **not** a hardware-GPU or native swapchain
benchmark. The dummy driver has no surface for direct GPU presentation;
the Vulkan path renders a texture, reads it back and presents it via SDL.
Only the `gpu-surface` result measures direct presentation.
