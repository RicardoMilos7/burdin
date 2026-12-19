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
  `MouseInput`, `MouseWheel`, native locked `CursorDelta`), touch (`TouchEvent`), gamepad (`GamepadEvent`),
  and file drag-and-drop (`DragDropEvent`).
- **WIN5 (Platform backends and headless mode):** `detect_backend()` selects `Win32` on Windows, `Cocoa` on macOS,
  `Wayland` or `X11` on Linux based on `WAYLAND_DISPLAY` / `DISPLAY`, and `Headless` when no display server is present.
  Each backend provides platform keycode translation (`win32_vk_to_keycode`, `cocoa_keycode_to_keycode`,
  `x11_keysym_to_keycode`, `wayland_scancode_to_keycode`), cursor mappings, and raw GPU handle constructors.
- **WIN6 (Raw GPU handles):** `Window.raw_window_handle()` and `Window.raw_display_handle()` return `RawWindowHandle`
  (`Win32`, `AppKit`, `Wayland`, `Xlib`, `Xcb`, `Headless`) and `RawDisplayHandle`.
  These legacy descriptors may be synthetic. `Window.native_window_handle()`
  returns a checked live Win32 handle, an unsupported-platform error for synthetic windows,
  or a closed-window error after closure. Use WIN8 for live native handles on other systems.
- **WIN7 (Clipboard):** `Clipboard` provides `get_text()`, `set_text()`, `get_files()`, `set_files()`, and `clear()`,
  dispatching to Win32 (`OpenClipboard`/`CF_UNICODETEXT`) on Windows and an in-memory `MemoryClipboard` in headless mode.

## Tests

- Unit tests: `packages/window/src/tests.ct` (`carrot test packages/window` in debug and release).
- Fixture vectors: `tests/window/keycodes.tsv` verified by `tests/driver/src/programs/window.txt` via
  `target/carrot_test_driver check_window`.

## Staged native transport (#1639)

**WIN8 (Real native transport is explicit).** `NativeEventLoop.open(BackendKind)`
opens an OS connection and fails if that transport is unavailable. It never
substitutes synthetic IDs. `EventLoop.headless()` and existing model APIs retain
their deterministic behavior; `with_backend` is not proof of a real OS window.
`NativeEventLoop` is neither `Send` nor `Sync`, and must be created, pumped and
dropped on the process main thread. Its monotonically allocated window IDs are
never reused; stale, cross-loop, and wrong-thread requests fail. It owns every
native window until `close_window` or drop. GPU surfaces must drop first.

Initial size/limits use logical layout units; client sizes, resize requests,
pointer coordinates, framebuffer extents, resize and scale events use physical
pixels. Scale comes from the native host, not the synthetic
`WindowConfig.scale_factor`. Unsupported config is rejected rather than
becoming a successful model-only state change.

`NativeEventLoop.desktop_position(id)` checks the live window and returns its
reported position in a tagged coordinate space:

| Tag | Coordinates |
| --- | --- |
| `Win32Frame` | The upper-left of GetWindowRect, which can include invisible resize borders and be DPI-virtualized. |
| `AppKitFramePoints` | The NSWindow frame's upper-left in signed, rounded AppKit points, with y down from the first screen's top edge. |
| `X11ClientRootPixels` | The client origin translated into the X connection's root window, not the window-manager frame. |

A live Wayland window returns `None`, because xdg-shell does not supply a
global position. Stale and foreign handles still fail the ordinary metrics
query; a reported (0, 0) on a supporting backend is `Some`. The legacy
`NativeMetrics.position` field keeps the same values, including its Wayland
placeholder. `NativeRunner.window_desktop_position()` offers the same
live query; existing Radish window fields and persisted placement are unchanged.
These values are neither a common mixed-DPI geometry nor a guarantee that
the window manager applied a requested placement.

`NativeEventLoop.monitor_work_area(id)` is an opt-in, Win32-only read. For
a shown, nonminimized window it reports the usable rectangle (`rcWork`) of
the monitor with the largest intersection with the window bounds. Signed
virtual-screen edges preserve negative coordinates; right and bottom are
exclusive. This uses the platform report in the selected thread DPI context
without guessing monitor DPI or converting to framebuffer units. A hidden,
minimized, or nonintersecting window returns `None`, not a nearest/primary
fallback or its pre-minimize area. Show state is not an occlusion check.
Other backends report unsupported explicitly, and ownership or native query
failures are errors. There are no exposed monitor handles or placement changes.

`NativeEventLoop.appkit_screen_work_area(id)` separately reports the current
`NSScreen.visibleFrame` of the screen AppKit associates with most of the owned
window. The result uses signed fractional AppKit points, y down from the first
screen's top, matching the origin of the AppKit desktop-position report but
without its integer rounding. The screen is chosen by the window, not by the
cursor, the key window, or a nearest/primary fallback. The rectangle reflects
AppKit's current usable area, including its Dock, menu bar and camera-housing
policy. It is not a view's safe-area insets or a backing-pixel rectangle.
Hidden, minimized or offscreen windows return `None`. An unavailable origin
or invalid geometry is an error, as are stale or foreign owners. Other
backends explicitly report unsupported for this AppKit-only method. No
existing Win32 reporting, or window placement behavior changes.

The native bridge is compiler-owned and allowlisted alongside GPU/fonts/Radish.
Neither an app's C files nor `CARROT_PACKAGES` can replace it. Linux loads system
`libX11` or `libwayland-client`; no runtime is fetched or shell command run.
`capabilities()` reports implemented transport services, not desktop test evidence.
The X11 slice provides real Xlib handles, lifetime/event routing, ordinary keys,
XIM committed text when available (Latin-1 fallback otherwise), pointer events,
and software submission. X11 follows screen-wide desktop preferred scale rather
than guessing per-monitor UI DPI. XIM callback preedit/caret and committed text
are implemented when a compatible input method is present.
The X11 clipboard implements explicit UTF-8 CLIPBOARD ownership and bounded
ICCCM normal/INCR transfers; it does not spawn a clipboard manager. XDND v3-v5
accepts local file URI batches as Copy only, never deletes or opens a source
file, stages complete gestures, and rejects stale source/gesture responses.

**WIN9 (Native software frames).** `present_rgba` accepts exact-size straight
RGBA8 and composites alpha onto black for opaque hosts. Extents must be positive,
at most 32768 per side and at most 256 MiB of RGBA bytes. Frame length must match
exactly. A resize between query and submission fails safely and can be retried.
No caller pixel pointer is retained. The X11 path caches an owned native-format
image, validates its masks/stride, and converts 16/24/32-bit byte order explicitly.

Tests: `packages/window/tests/native_transport.c` validates registry generations,
foreign IDs, bounded event decoding and X11 software conversion without opening
a display; `--native-x11` opts into real connection/lifecycle/blit submission.
`packages/window/examples/native.ct` is the user-run desktop smoke entry point.
The package's `native.ct` tests validate the typed event adapter. This is staged
implementation, not a claim that #1639 or native desktop parity is complete.

**WIN10 (Optional native services and ownership).** Native clipboard reads take
one snapshot of at most 1 MiB, distinguishing absent text from an empty string;
writes are explicit. `set_editing` carries a physical client-pixel caret rectangle.
Native chooser requests are asynchronous, bounded to 128 outstanding/queued
answers and paired with the original window/request ID. Pumping events collects
answers; `take_dialogs` transfers their owned paths/errors. Retiring a window drops
its unfinished and queued responses. Filters are validated hints, never file
validation or authorization. Selected/cancelled/failed results remain distinct.

Framed file drops are per-window, at most 256 paths/1 MiB including terminators.
UTF-8 path fragments support paths longer than the private event buffer without
splitting code points. Invalid, oversized or unfinished gestures are discarded
atomically. Raw-handle queries do not lease Metal; `acquire_metal_layer` and
`release_metal_layer` are explicit unsafe operations whose caller must keep all
surface/window lifetimes valid. Missing optional methods report unsupported;
capability bits do not claim a native service or desktop test that did not occur.

X11 cursor controls use per-window X cursors, optional system Xcursor theme
shapes, and core cursor-font fallback. An unavailable shape fails explicitly.
Confined grabs require a visible, focused, unblocked window and release on
blur/hide/destruction; relative locked mode remains unsupported. EWMH placement,
activation, maximize, topmost and borderless fullscreen requests require the
window manager's advertised protocol. Actual metrics/events, not request dispatch,
confirm their outcome. Native modality sets transient/modal WM properties and
blocks parent input while its modal child is visible; a parent relationship is
not merely a cosmetic label.

**Wayland pointer locking (opt-in).** `NativeEventLoop.set_cursor` with `Locked`
requires both `zwp_pointer_constraints_v1` and `zwp_relative_pointer_manager_v1`
and an active, visible, configured, pointer-focused window with no visible
modal child. Success means a one-shot request was submitted. The compositor can
delay or deny activation. Until it confirms the lock, ordinary pointer motion
still applies; once active, motion is `WindowEvent.CursorDelta` with signed,
fractional physical-pixel deltas, not a synthetic cursor position or raw device
input. Buttons and wheel still work. Adjacent deltas may be summed, and a full
input queue prioritizes key/button transitions over motion.

Set `None` before switching between `Confined` and `Locked`. Explicit release,
compositor unlock, lost pointer/window focus, hide, a minimize request, a visible native
modal child, or losing the seat/protocol cancels the one-shot capture; queued
deltas for that window are discarded and it does not relock on re-entry. Cursor
visibility is separate. There is no cursor warping or
locked-mode support claim for other backends. See the
[desktop checklist](../docs/desktop-verification-1639-1759.md#1639-wayland-pointer-lock).

`NativeEventLoop.request_minimize` explicitly requests the platform's normal
minimized state for a shown, non-modal toplevel. Modal relationships must be
removed first. It uses Win32 minimization, AppKit miniaturization, an ICCCM
`WM_CHANGE_STATE` X11 request, or `xdg_toplevel.set_minimized`. The request
neither hides nor destroys the window itself, changes its configured extent,
nor fabricates a minimized event. Wayland applications cannot ask xdg-shell
whether the compositor accepted this request or undo it; the user restores
through desktop controls. `NativeRunner.request_minimize` uses the same
transport.

The X11 dialog callback now uses the shared asynchronous XDG FileChooser client
with `x11:<window ID>` parent identity. Open/save/folder results retain request
and generation ownership, and retire on close or external DestroyNotify. It
loads optional system GIO/GLib/GThread dynamically, requires a session portal,
and never launches GTK, a shell helper or an installer. A missing provider or
service is an error. Portable tests validate codecs and use a separate private
fake D-Bus service for protocol checks; no real desktop chooser is implied.

The X11 XIM path negotiates preedit callbacks, keeps replacement ranges in
Unicode character indexes and exposes UTF-8 byte caret offsets. Locale-multibyte
and wide-character strings are handled separately; malformed ranges/scalars
cancel the composition rather than reading or indexing outside buffers. IM loss
invalidates old contexts; an explicit subsequent editor activation can reopen
one. Blur, hide, modal coverage and destruction clear uncommitted composition.
Caret position is a native hint: a provider rejecting it returns an error while
reporting that text input remains active. Normal window open preserves LC_CTYPE.

Native text/preedit/IME commit packets are at most 1 MiB per string and 4 MiB
outstanding per X11 loop; UTF-8 fragments use code=1 continuation / code=0 final.
Large packets hold one ordered queue slot, so a later key does not overtake an
unfinished commit. Teardown frees pending ownership, and shared Carrot assembly
produces complete typed strings. The source checks exercise callbacks without
an X server; actual IM server behavior, candidate UI and locale configuration
still require native desktop verification.

X11 text-locale initialization is a separate **unsafe, explicit startup**
operation. `NativeEventLoop.configure_x11_text_locale()` selects LC_CTYPE and
XIM modifiers from the environment, requires the main thread before any native
windows, and is never called implicitly by `open`. The application must ensure
there are no other threads or locale-sensitive contexts. Failed setup preserves
the previous LC_CTYPE where possible; no display connection is opened.

X11 now shares Linux's validated standard-gamepad evdev helper with Wayland.
Only the live visible, unblocked keyboard-focused native window receives the
route. Non-gamepad keyboard/button events are discarded; stick Y is positive
up, and triggers are normalized 0..1. Focus handoff retires the previous route;
closing the native loop closes every device descriptor. Portable tests inject
records and do not open physical input devices.

Radish's opt-in single-window `NativeRunner.on_gamepad` maps a live,
matching-window `GamepadEvent` to an app-owned message without changing
ordinary pointer or keyboard dispatch. Its route can suspend after blur,
hide, a committed Radish modal or guarded close. A suspension is an app
reset, not a physical device disconnect. The hook does not replay packets,
enable haptics, or change `WindowSet` behavior.

The opt-in Win32 host supports explicit, bounded haptics for XInput 1.4
controllers which report force feedback. `NativeEventLoop.gamepad_rumble_supported`
queries the currently routed `GamepadId` without touching a motor. No app input
automatically rumbles. `rumble_gamepad` takes two independent 16-bit motor levels
and a duration of 1–2000 ms; `(0, 0, 0)` cancels an owned pulse. Slots are scoped to
the current connection/window route, not stable physical device IDs. Other
backends (including the XInput 9.1.0 input fallback) report unavailable. Timer
allocation failure rejects the request before any nonzero output. An independent
one-shot Windows watchdog issues zero even without a Carrot event-queue turn;
timing and physical playback still depend on Windows/the controller. Blur,
hide, modal disable, device retirement and close stop the pulse without
resuming it on refocus. A retired loop cannot zero a newer loop's pulse.
Deterministic fake timer/driver and registry fixtures never open hardware.

X11 optionally uses XInput2 2.2 direct touch and 2.1 smooth-scroll metadata from
system libXi. Contact IDs are stable through one gesture and never reused on a
loop; source/detail IDs are scoped so different devices/windows cannot steal a
contact. Blur, hide, modal coverage, device changes and teardown cancel owned
contacts. Native generic-event cookies are copied then released before the next
pump. Touch-generated pointer events and scroll emulation are deduplicated.
No global/passive input grabs or raw device streams are used for touch. If the
extension/provider/window selection is unavailable, existing core pointer masks
remain active; no fake touch is generated. Pressure remains unspecified. The
pure tests cover cookie ownership, high-bit raw IDs, multitouch, cancellation,
smooth-scroll records and fallback masks, not physical hardware behavior.

X11 preferred scale is read from the current screen's XSETTINGS selection owner:
`Gdk/WindowScalingFactor` takes precedence over fixed-point `Xft/DPI`, then exact
root `RESOURCE_MANAGER` `Xft.dpi`, then 1.0. No monitor millimeters/EDID-derived UI
scale or shell query is substituted. Root manager notifications are subscribed
before bounded selection-owner lookup/subscription/revalidation; ownership churn
is retried through queued manager notifications without a global server grab.
Both property byte orders are supported with bounded complete-snapshot parsing.
A malformed update from the current owner preserves its previous valid value.

Logical initial sizes/constraints become physical extents using that preference.
Live changes request a resize preserving logical size; actual `ConfigureNotify`
with a request serial no older than the current scale request confirms the new
framebuffer extent before `CW_SCALE`. Older queued acknowledgments cannot apply
a newer preference; a compensating resize is sent if an in-flight preference is
reverted. A rounded unchanged extent can update scale directly when no resize
is in flight. All pointer/touch positions and software frames remain physical.
This screen-wide policy is not independent per-output scale negotiation or a
claim of native display/session verification.

X11 XDND selection reception is asynchronous across ordinary pump turns. A
fresh hidden requestor belongs to exactly one gesture; late replies to retired
requestors cannot publish under a new drop. Normal and INCR properties are copied
into owned bounded buffers before URI decoding or the first `DropBegin`. No
selection wait/poll loop runs on a drop, so unrelated key/text/window events
continue while the source supplies chunks. Explicit clipboard snapshot reads
retain their separate bounded synchronous contract.

Each drop has a fixed 1.5-second monotonic total deadline, an 8192-boundary event
budget and at most 1 MiB raw URI bytes. All drop allocations together are bounded
to 4 MiB per X11 loop. Source ownership changes, malformed/oversized chunks,
leave/new-enter, hidden/modal coverage, timeout and window destruction retire the
request and discard the whole incomplete gesture. Accepted completed batches
remain framed and UTF-8 scalar-aligned. Portable tests inject protocol records,
including 1000 start/cancel cycles; real desktop source interoperability remains
unverified.

X11 real `ConfigureNotify` positions are translated from the window manager's
parent space to root/client-origin coordinates; synthetic ICCCM configure
positions already use root coordinates. Failed translation never emits fabricated
movement. Native map/unmap routing uses the target window, not the notifying
parent. A WM-driven unmap retires active preedit, touch, confinement and unfinished
file transfers immediately, even before a later FocusOut. Hidden-window keys are
not reinterpreted as fallback text. Programmatic resize of a non-resizable window
updates its fixed WM hints first; min/max constraints still apply. These are
source-level protocol tests, not evidence from a running window manager.

**WIN11 (Image clipboard).** `set_clipboard_image` copies one straight-alpha
RGBA8 image together with its PNG encoding. Both are checked before the
clipboard changes: 1 to 32768 pixels per side, at most 256 MiB of pixels, and at
most 64 MiB of PNG. `clipboard_image` returns `None` without an image, and
otherwise `NativeImage.Png` or `NativeImage.Rgba`, whichever the desktop has.
The package does not decode PNG, so the caller must decode it with limits. The
limits apply to reads too. Windows uses the `PNG` format and `CF_DIBV5`, macOS
`public.png` and TIFF, and X11 and Wayland `image/png`. A transfer from another
program fails when its owner goes away or stops sending; no wait is unbounded.

**WIN12 (Message boxes).** `show_message` shows one message with an information,
warning, or error style and one button, and returns after it closes. The window
must be live, the title at most 1 KiB, and the message at most 64 KiB of UTF-8
without NUL. Windows uses `MessageBoxW` and macOS `NSAlert`. Linux runs `zenity`
or `kdialog` and fails when neither is installed; the text is passed as literal
text, never as markup or through a shell. While a Linux box is open, the
application's own windows do not repaint.

**WIN13 (Drag position).** A file drag over a window reports
`DragDropEvent.Entered`, `Moved`, and `Left` with physical client positions. One
window keeps at most one unread `Moved`, with the latest position. A drop reports
`Left` before `Dropped`. No event is delivered for a window that closed.
The paths are only known at the drop.

**WIN14 (Theme changes).** `WindowEvent.ThemeChanged` arrives at each window when
the system's light or dark appearance changes, and not when a notification
repeats the current value. Linux reads the settings portal and reports nothing
without one.

**WIN15 (Tray).** A window owns at most one tray icon: a tooltip of at most 4 KiB,
an icon of at most 1024 pixels per side, and a menu of at most 256 commands. An
entry has an item ID that is unique in its menu and a command ID, both from 1 to
65535, a label of at most 1 KiB, and an enabled state; one created with a check
mark is a checkbox. A rejected change leaves the tray as it was. Choosing an
enabled entry sends `WindowEvent.TrayCommand`, and never changes the check mark
by itself. Hiding the tray or closing the window removes the icon. Linux uses
StatusNotifierItem, and a session without a panel for it gives
`UnsupportedPlatform`.

**WIN16 (Hit regions).** `set_hit_regions` replaces a window's map of at most 16
rectangles in client units, or clears it with an empty slice. Rectangles are
half-open and the first match wins; outside them the client area is ordinary. An
invalid list leaves the old map in place. A press on a move or resize region
starts the desktop's own move or resize, and does not reach the application. A
double click on a move region follows the system's title bar setting. Regions may
lie outside the window after a resize. The resize cursor is not set for the
application on X11 and Wayland.

The `headless_` methods of `NativeEventLoop` stand in for the desktop in tests:
they change the theme, replay a drag, choose a tray command, read the last
message box, and look up a hit region. They fail on a real desktop.

WIN11 to WIN16 are tested by `packages/window/src/desktop_service_tests.ct`, by
`packages/radish/src/desktop_service_tests.ct` with
`CARROT_WINDOW_BACKEND=headless CARROT_UI_TEST_DESKTOP=1`, and by the C fixtures
that `python3 tests/check_native_window.py` builds for the host. The manual
checks are in `docs/desktop-verification-1639-1759.md`.
