---
title: Native desktop windows
description: Test the staged SDL-free native window transport and understand its current limits.
---

Carrot is implementing native OS window transports for `window` in issue #1639.
This is opt-in work in progress, **not a completed replacement for Radish's SDL3
host**. Normal Radish apps keep their existing host and headless tests.

## Try the implementation

Build the compiler from the feature branch first. The native bridge is embedded
in that compiler; overriding `CARROT_PACKAGES` with an old compiler is not enough.
Choose your own OS transport explicitly:

```sh
carrot run packages/window/examples/native.ct -- x11
carrot run packages/window/examples/native.ct -- wayland
carrot run packages/window/examples/native.ct -- win32
carrot run packages/window/examples/native.ct -- cocoa
```

Run only the command appropriate to your desktop. The example opens a native
window, paints a red gradient in software and retries stale resize frames.
Escape, the close control, or a 30-second timeout ends it. It installs nothing,
requires no SDL, and performs no network or telemetry requests. A missing display
or unimplemented backend is an error, never a fake window.

```carrot
use window.{BackendKind, NativeEventLoop}

fn main() {
    // This checks compiled support, not whether a display session is available.
    assert(!NativeEventLoop.supported(BackendKind.Headless))
}
```

`NativeEventLoop.create_window` uses `WindowConfig` logical sizes and exposes
real `RawWindowHandle` / `RawDisplayHandle` values. Handles borrow the live owner;
drop GPU surfaces before closing the window. The owner is main-thread-only and
cannot be sent to a task or another thread. Native metrics and RGBA extents are
physical framebuffer pixels; global placement uses each OS's desktop coordinates.

## Current limitations and evidence

The foundational X11 slice implements real connection/window handles, multiple
window lifetimes, close/resize/focus/expose events, ordinary keyboard input,
optional XIM committed text, pointer events and opaque software presentation.
X11 scale is currently 1.0; it does not pretend to implement live monitor DPI.
Full preedit/caret, native clipboard, dialogs, XDND, touch and gamepads are still
pending for that slice. Other OS transports are being added in separate increments.
Use `capabilities()` to distinguish implemented services from missing ones.

Full Radish integration, accessibility and native GPU presentation remain separate
work. Deterministic C tests cover stale/foreign IDs, typed event routing and pixel
formats; they are not real Windows/macOS/X11/Wayland/GPU verification. The issue
remains open while the migration and platform checks continue.

Software frames require exact RGBA8 dimensions, at most 32768 pixels per side and
256 MiB of bytes. Alpha composites onto black. A resize race is a recoverable
error. Xlib transport loss retains Xlib's fatal I/O behavior; this staged backend
does not yet guarantee survival after a display server disconnect.
