---
title: Run on the desktop
description: Set up native windowing, choose a renderer, and verify Radish on the platforms you ship.
---

The Radish package separates the model and layout from the native window.
`radish.run` opens a window and drives a `Program`; the same view can run
headlessly without SDL3 or a GPU provider. Desktop use needs a compatible SDL3
runtime. A test that passes headlessly doesn't establish that system clipboard,
IME, native menus, or a screen reader works on your desktop.

## Choose a backend

| Mode | When to use it | What happens when GPU is unavailable |
| --- | --- | --- |
| `RenderMode.Auto` | Development and normal desktop use | The runner uses software and can retry the GPU on a future frame. |
| `RenderMode.Gpu` | Tests and deployments that require GPU | A missing provider or failure is reported rather than silently falling back. |
| `RenderMode.Software` | Deterministic output or diagnosing a rendering difference | No GPU provider is loaded for drawing. The desktop window still needs SDL3. |

The default is automatic. This one-window example uses explicit software; use
the same signature with `RenderMode.Gpu` for a strict test.

```carrot
use radish.{App, Element, RenderMode, button, run}

struct Board { taps: i32 }

Board : App<i32> {
    fn view(&self): Element<i32> {
        button("Clicked {self.taps}").on_press(1)
    }

    fn update(&mut self, step: i32) {
        self.taps += step
    }
}

fn main(): Result<()> {
    run<Board, i32>(Board { taps: 0 }, "Radish", 400, 260, mode: RenderMode.Software)
}
```

## Install or bundle the window runtime

Desktop apps use SDL 3.2 or newer in the 3.x series. Use a package from your
platform or [SDL's official releases](https://github.com/libsdl-org/SDL/releases)
that matches the architecture of the application.

| Platform | Runtime file Radish looks for |
| --- | --- |
| Linux | `libSDL3.so.0` on the system library path, or a controlled development library path |
| macOS | `libSDL3.dylib` on the app's library search path; bundled apps should set their own runtime path |
| Windows | `SDL3.dll` next to the executable or in an approved DLL search directory; the current directory is not implicitly searched |

A headless test does not need SDL. A desktop app with software rendering still
uses SDL for the window. Bundle the runtime for the architecture you ship and
verify the app without developer tools on its library path.

## Bring a GPU provider

From the repository root, `packages/gpu/tools/provider.py` downloads only the
pinned wgpu-native runtime to a directory you choose and verifies its SHA-256
digest. This is an explicit setup command, not part of building or launching
your application. Native and GPU runtime loading are separate: installing
wgpu-native does not supply SDL3.

On a POSIX shell:

```shell
export CARROT_WGPU_LIBRARY="$(python3 packages/gpu/tools/provider.py target/wgpu)"
carrot run website/native-examples/radish-counter.ct
```

On Windows PowerShell:

```powershell
$env:CARROT_WGPU_LIBRARY = python packages/gpu/tools/provider.py target/wgpu
carrot run website/native-examples/radish-counter.ct
```

See the [GPU API guide](../../../guide/gpu/) for buffer, pipeline and adapter details. Set `CARROT_WGPU_LIBRARY` to an absolute provider path. Radish's graphics layer
can select Vulkan, Metal, Direct3D 12, or an available GL provider. Which one
can present depends on the OS, driver, native surface, and adapter.

## Report platform behavior accurately

- Record the OS, architecture, SDL version, adapter name, renderer mode, and
  whether the run actually presented in a window.
- A software Vulkan adapter can verify GPU API and shader correctness in CI.
  It is not a measurement of physical GPU performance.
- Open a native window and test scaling, text entry, and accessibility
  separately from [headless tests](../testing/).
