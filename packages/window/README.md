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
- **Raw handles:** `RawWindowHandle` and `RawDisplayHandle` for Vulkan, Metal, DX12, OpenGL, and WebGPU surfaces.
