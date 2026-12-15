# Windowing and input (`window` official package)

Issue: #623.

The `window` official package provides cross-platform window management, input event types, clipboard access,
drag-and-drop events, and raw window/display handles for GPU surfaces.

## Rules

- **WIN1 (Geometry and DPI scaling):** Physical pixel sizes (`PhysicalSize`) and positions (`PhysicalPosition`) convert
  to and from logical coordinates (`LogicalSize`, `LogicalPosition`) using a positive floating-point `scale_factor`.
  Changing a window's `scale_factor` preserves its logical size and emits `WindowEvent.ScaleFactorChanged`.
- **WIN2 (Window configuration and lifecycle):** `WindowConfig` builds window parameters (title, size, min/max size,
  position, resizable, decorations, transparency, visibility, fullscreen, maximized, always-on-top, scale factor).
  Non-positive dimensions fail with `WindowError.CreationFailed`.
- **WIN3 (Fullscreen and cursor control):** Windows support `FullscreenMode` (`None`, `Borderless`, `Exclusive(VideoMode)`),
  `CursorIcon`, cursor visibility, and `CursorGrabMode` (`None`, `Confined`, `Locked`).
- **WIN4 (Input events):** `WindowEvent` delivers keyboard (`KeyCode`, `KeyEvent`, `Modifiers`), text input,
  IME (`ImeEvent`: `Enabled`, `Preedit`, `Commit`, `Disabled`), mouse (`CursorMoved`, `CursorEntered`, `CursorLeft`,
  `MouseInput`, `MouseWheel`), touch (`TouchEvent`), gamepad (`GamepadEvent`), and file drag-and-drop (`DragDropEvent`).
- **WIN5 (Platform backends and headless mode):** `detect_backend()` selects `Win32` on Windows, `Cocoa` on macOS,
  `Wayland` or `X11` on Linux based on `WAYLAND_DISPLAY` / `DISPLAY`, and `Headless` when no display server is present.
  Each backend provides platform keycode translation (`win32_vk_to_keycode`, `cocoa_keycode_to_keycode`,
  `x11_keysym_to_keycode`, `wayland_scancode_to_keycode`), cursor mappings, and raw GPU handle constructors.
- **WIN6 (Raw GPU handles):** `Window.raw_window_handle()` and `Window.raw_display_handle()` return `RawWindowHandle`
  (`Win32`, `AppKit`, `Wayland`, `Xlib`, `Xcb`, `Headless`) and `RawDisplayHandle`.
- **WIN7 (Clipboard):** `Clipboard` provides `get_text()`, `set_text()`, `get_files()`, `set_files()`, and `clear()`,
  dispatching to Win32 (`OpenClipboard`/`CF_UNICODETEXT`) on Windows and an in-memory `MemoryClipboard` in headless mode.

## Tests

- Unit tests: `packages/window/src/tests.ct` (`carrot test packages/window` in debug and release).
- Fixture vectors: `tests/window/keycodes.tsv` verified by `tests/driver/src/programs/window.txt` via
  `target/carrot_test_driver check_window`.
