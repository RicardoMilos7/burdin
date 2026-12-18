# `window`

Cross-platform windowing, input events, clipboard, drag-and-drop, and raw GPU surface handles for Carrot (issue #623).

## Usage

Import `window` directly as an official package (no `[dependencies]` entry needed):

```carrot
use window.{EventLoop, WindowConfig, WindowEvent}

fn main(): Result<()> {
    let mut el = EventLoop.headless()
    let id = el.create_window(WindowConfig.new("Hello", 800.0, 600.0))?
    match el.window_mut(id) {
        Option.Some(w) => {
            w.request_redraw()
            w.close()
        }
        Option.None => {}
    }
    let events = el.poll_events()
    println("events: {events.len()}")
    Result.Ok(())
}
```

## Features

- **Window management:** creation, resize with min/max clamping, DPI scaling (`PhysicalSize`/`LogicalSize`), fullscreen
  (`None`, `Borderless`, `Exclusive`), cursor icons, cursor visibility, and cursor grab modes.
- **Input events:** keyboard (`KeyCode`, `Modifiers`, `KeyEvent`), text input, IME (`Preedit`, `Commit`), mouse buttons
  and scroll wheel, multi-touch, gamepad buttons and axes, and file drag-and-drop.
- **Platform backends:** Win32 (`user32` clipboard/DPI/client-rect FFI + `VK_*` keycodes), Cocoa (`kVK_*` keycodes and
  `NSCursor` selectors), Wayland (`evdev` scancodes and `wp_cursor_shape_device_v1` names), X11 (`XK_*` keysyms and
  Xcursor names), and `Headless` for CI and UI test harnesses.
- **Desktop services:** text and image clipboard, file choosers, message boxes, a tray icon with a menu, the drag position
  before a drop, light and dark theme changes, and hit regions for a custom frame (`NativeEventLoop`).
- **Raw handles:** `RawWindowHandle` and `RawDisplayHandle` for Vulkan, Metal, DX12, OpenGL, and WebGPU surfaces.

## Real native windows (#1639, opt-in migration)

`NativeEventLoop.open(BackendKind)` is the native OS transport. Existing
`EventLoop` models/headless tests are unchanged; synthetic handles must never be
passed to a GPU driver. Use a compiler built from the feature branch, because it
embeds the trusted native bridge. Then run one transport appropriate to your OS:

```sh
carrot run packages/window/examples/native.ct -- x11
carrot run packages/window/examples/native.ct -- wayland
carrot run packages/window/examples/native.ct -- win32
carrot run packages/window/examples/native.ct -- cocoa
```

The main-thread-only owner returns actual handles and physical framebuffer
metrics. For GPU presentation, borrow a Win32, Xlib or Wayland handle
via `NativeEventLoop.raw_window_handle`. On macOS explicitly acquire the
window's CAMetalLayer, pass it to the GPU package, then drop the GPU surface
before releasing the layer. The [GPU surface example](https://github.com/RicardoMilos7/carrot/blob/main/packages/gpu/examples/surface_policy.ct)
shows that lifetime ordering. The old `Window.native_window_handle` accessor
is checked: it returns a live handle only on Win32 and reports
`UnsupportedPlatform` for synthetic windows. The old raw accessors are
descriptors, not proof that a window exists. It cannot be sent/shared across threads. Capability bits distinguish
missing services. Unsupported features return errors rather than synthetic state.
The window example paints in software for up to 30 seconds; it does not install
anything or prove GPU/native accessibility behavior. See the [native guide](https://github.com/RicardoMilos7/carrot/blob/main/website/src/content/docs/guide/native-windows.md)
and [window contract](https://github.com/RicardoMilos7/carrot/blob/main/spec/window.md#staged-native-transport-1639).

Portable transport checks (Unix; no graphical session or clipboard access):

```sh
python3 tests/check_native_window.py
```

Run that command from the repository root. Actual backend smoke programs are
separate and opt-in. Passing these checks does not make #1639 complete:
real desktop behavior on each platform still needs its own run.

## Interpret two touch contacts

Create one `TouchGestureTracker` per window and feed it the window's
`WindowEvent.Touch` events. It reports the center and pan in physical
pixels, relative separation (pinch scale), and clockwise rotation in radians.
Two distinct contacts start the gesture. Extra contacts are ignored; lifting
one ends the pair, and loss of focus or a close should reset the tracker.
The tracker has bounded storage and no OS calls.

```sh
carrot run packages/window/examples/native_touch_gestures.ct -- wayland
```

This example needs a desktop that delivers raw touch contacts to the window.
A touchpad or OS gesture that never delivers two contacts will not produce an
event. No Radish routing or gesture policy is changed by the helper.
