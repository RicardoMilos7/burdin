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
cannot be sent to a task or another thread. Client sizes and RGBA extents are
physical framebuffer pixels. For position, use `desktop_position(id)` or
`NativeRunner.window_desktop_position()`. The result identifies the Win32 frame,
the AppKit frame in whole points, or the X11 client origin in root pixels.
Win32 frame coordinates can be DPI-virtualized and can include invisible
borders. A live Wayland window returns `None`, not a position of (0, 0).
The legacy metrics position remains available for compatibility. Press P in
the native window example to see the backend's report.

## Current limitations and evidence

The foundational X11 slice implements real connection/window handles, multiple
window lifetimes, close/resize/focus/expose events, ordinary keyboard input,
optional XIM committed text, pointer events and opaque software presentation.
X11 uses the desktop's screen-wide preferred scale, with a 1.0 fallback.
Native UTF-8 CLIPBOARD snapshots/ownership and bounded ICCCM incremental
transfers are implemented, together with XDND v3-v5 local-file drop reception.
XInput2 touch/smooth scrolling and focused Linux gamepads are implemented in
separate opt-in provider paths. Independent per-monitor UI scale is not invented
from monitor dimensions. Other OS transports are being added in separate increments.
Use `capabilities()` to distinguish implemented services from missing ones.

Full Radish integration, accessibility and native GPU presentation remain separate
work. Deterministic C tests cover stale/foreign IDs, typed event routing and pixel
formats; they are not real Windows/macOS/X11/Wayland/GPU verification. The issue
remains open while the migration and platform checks continue.

Software frames require exact RGBA8 dimensions, at most 32768 pixels per side and
256 MiB of bytes. Alpha composites onto black. A resize race is a recoverable
error. Xlib transport loss retains Xlib's fatal I/O behavior; this staged backend
does not yet guarantee survival after a display server disconnect.

## Optional native services

`clipboard_text(id)` reads one bounded text snapshot only when called;
`set_clipboard_text(id, text)` explicitly replaces it. Empty text and an absent
text format remain distinct. Both reject payloads over 1 MiB and embedded NUL.
No portable test reads or changes your actual clipboard.

`set_editing(id, active, x, y, width, height)` enables native composition and
positions its candidate rectangle in physical client pixels. Disable it for
hidden, covered or unfocused editors. Unsupported hosts return an error.

`choose_file(id, request, kind, filters, location)` starts an asynchronous native
open/save/folder request. Pump `poll_events()` and collect `take_dialogs()`.
Selection, cancellation and failure remain distinct; late answers for closed
windows are discarded. Filters and initial locations are hints, not permission
to read a selected file. At most 128 requests/completions may be held at once.

Completed native file drops preserve spaces, Unicode and literal newlines.
Long paths are assembled from bounded UTF-8 fragments. An incomplete, invalid,
over-256-path or over-1-MiB gesture is discarded as a whole, not partially sent.

On AppKit, acquiring a Metal layer is explicit and unsafe. Ordinary raw-handle
queries never switch away from software. Drop every GPU surface before releasing
the layer, closing the window or dropping its owner. These API contracts do not
claim every backend implements every service; check its current capability bits.

Native cursor and window controls are explicit: `set_cursor`, `set_position`,
`set_fullscreen`, `set_maximized`, `set_always_on_top`, `focus_window`, and
`set_modal_parent`. Unsupported modes (including exclusive video switching) fail
rather than changing only synthetic state. Modal parent and child must share an
owner; cycles and closing a parent first are rejected. OS activation/placement
policies can still constrain requests. AppKit sheet detach can hide the child;
show it explicitly if it should become independent.

X11 selections and XDND transfers have bounded time/event/size budgets. No real
clipboard, drag source, display server, or file chooser was used by the portable
protocol tests. Actual interoperability must still be checked on your desktop.

The X11 control slice uses per-window cursor resources and advertised EWMH
protocols for placement, activation, maximize/topmost and borderless fullscreen.
A focused visible window can request confinement, released on blur/hide/close;
relative locked pointers remain unsupported. Theme-only cursor shapes can be
unavailable when the optional system Xcursor library/theme is absent. Modal
parents cannot receive input while a visible modal child is active. These are
implemented code paths with deterministic protocol tests, not verified claims
about every window manager or desktop session.

X11 file/save/folder dialogs use the shared asynchronous XDG desktop portal
client with a real X11 parent identifier. The optional system GIO libraries and
a session portal must be available; neither GTK nor a shell chooser is launched.
Pending results are retired on window destruction. Private fake-bus tests cover
request/result ownership and filters without opening any real chooser.

X11 XIM now supports preedit replacement/caret callbacks, locale-aware narrow or
wide strings, UTF-8 committed text, focus cancellation and input-method restart
invalidation. Composition buffers and long committed strings are bounded;
fragments do not overtake the next keyboard event. A real compatible XIM service
and correctly initialized application locale are required. Opening a native
window does not silently mutate global LC_CTYPE. Candidate positioning is an
input-method hint, not a desktop-verified promise. Pure callback tests are not
Japanese/Chinese/Korean IM server interoperability tests.

### Explicit X11 text-locale startup

C starts in the `C` locale even when a UTF-8 environment locale is configured.
For a real XIM service, an application that owns startup initialization may call
`unsafe { NativeEventLoop.configure_x11_text_locale()? }` **before** creating
windows, other threads or locale-sensitive libraries. This explicitly selects
LC_CTYPE and XIM modifiers from the environment; it does not change numeric or
other locale categories. Normal native open never does this implicitly.

The transport demo accepts an explicit startup flag:

```sh
carrot run packages/window/examples/native.ct -- x11 --text-locale
```

This setup cannot make an unavailable XIM service or rejected caret hint work.
Live input-method/candidate UI behavior remains a native verification step.

X11 and Wayland share the Linux standard-gamepad evdev transport. Events route
only to a live, visible, unblocked keyboard-focused window. Stick Y uses the same
positive-up convention as Windows/AppKit; triggers use 0..1. Deterministic tests
inject gamepad records and discard ordinary keyboard events; no physical
controller was tested in the cloud. The transport does not grab input devices.

X11 direct touch is implemented through optional system XInput2. Native contacts
retain per-gesture IDs and cancel on blur, hide, modal coverage or device changes.
Touch pointer emulation is not delivered as a second click. XInput2 smooth-scroll
axes use their advertised increments and suppress duplicate wheel emulation.
Older/missing providers keep the existing core pointer path without pretending
to produce touch. No physical touchscreen, touchpad or multi-seat desktop was
available for verification; the tests inject protocol records and cookie data.

### X11 preferred scale

Initial logical sizes and constraints use the active screen's desktop scale.
The preference order is XSETTINGS `Gdk/WindowScalingFactor`, then XSETTINGS
`Xft/DPI` divided by 1024 and 96, then the root `RESOURCE_MANAGER` property's
exact `Xft.dpi` resource divided by 96. A missing usable preference means 1.0.
These are screen-wide settings, not an assertion that every monitor has the same
physical DPI. The transport does not infer a UI scale from EDID/millimeters,
change desktop settings or invoke `xrdb`/other helpers.

The current settings-selection owner is queried and revalidated after event
subscription; root manager notifications cover replacement. Complete bounded
snapshots are parsed before applying an update. Runtime changes request a new
physical extent preserving the current logical size and scaled constraints.
`ScaleFactorChanged` contains actual native dimensions after a sufficiently
new `ConfigureNotify`, not the requested dimensions before the window manager
acts. A rounded no-size-change update uses the already known physical extent.
Positioning remains in native desktop pixels.

A desktop's scale policy, window manager resize/constraint behavior and mixed
monitor interactions still need real-session tests. Pure tests cover both byte
orders, malformed/truncated settings, owner-change revalidation and stale resize
acknowledgments; they do not prove compositor or per-monitor interoperability.
See the [XSETTINGS protocol](https://specifications.freedesktop.org/xsettings/latest/)
for the underlying screen-wide configuration format.

### Responsive X11 file drops

XDND file data now arrives over ordinary event-pump turns, including ICCCM INCR
chunks. The drop path never enters the clipboard snapshot wait loop. Keyboard,
text and window events continue while the source replies, and no partial file
batch reaches the app. Each gesture owns a fresh hidden requestor; late replies,
cancellation, timeout or target destruction cannot complete a different drop.

Receivers enforce a fixed 1.5-second total deadline, byte/event limits and a
4-MiB aggregate allocation budget. This is bounded protocol behavior, not a
measured desktop latency claim. Tests use synthetic chunks and 1000 gesture start/cancel
cycles; real file-manager drags still require your desktop verification.

X11 movement events use global client-origin coordinates even under reparenting
window managers: real configure positions are translated to root space, while
[ICCCM synthetic configure events](https://www.x.org/releases/X11R7.6/doc/xorg-docs/specs/ICCCM/icccm.html#configuring_the_window)
already carry root coordinates. Window-manager unmapping cancels active input
ownership and unfinished drops before later focus events. Hidden-window key
messages do not become fallback text. Native desktop validation is still separate.
