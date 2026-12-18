# Native desktop host

`carrot_ui.c` is an SDL-free bridge over `packages/window`'s native OS
backends: Wayland, X11, Win32, Cocoa, and a Headless backend for CI and
tests. All windowing, input, clipboard, IME, GPU handles, software
presentation, and file dialogs route through `carrot_window_*`; there is
no SDL3 dependency. Select the backend with
`CARROT_WINDOW_BACKEND=wayland|x11|win32|cocoa|headless`. OS-native
accessibility (AccessKit), system preferences, notifications, and native
menu bars live alongside this bridge. See
[the platform design](../../../spec/ui-platform.md) for deployment.

`accesskit.h` is the unmodified C header from [AccessKit C
0.24.0](https://github.com/AccessKit/accesskit-c/tree/0.24.0),
commit `ce2ce6f463609c61b96f4b35bb7d85b609c15f1c`, under the MIT
licence in `LICENSE.accesskit`. Build that release with
`cargo build --release --locked` in its own checkout. Install the
resulting shared library on the loader's search path as
`libaccesskit-0.24.0.so`, `libaccesskit-0.24.0.dylib` or
`accesskit-0.24.0.dll`, or set `CARROT_ACCESSKIT_LIBRARY` to the absolute
path to that exact library. AccessKit's ABI is release-specific; do not
substitute other releases. Nothing is downloaded by the compiler.

The screen reader can request activation while the UI thread is idle.
The callback posts a token-only wake-up, then the main thread supplies the
full tree on the next presentation. On Linux, AT-SPI can invoke callbacks
on another thread. Requests are queued, checked against the window's
generation and routed by stable node ID. Disabling the adapter is not
equivalent to disabling the headless accessibility checker.

## NativeRunner adapter

The NativeRunner bridge uses the same pinned provider and semantic projection as
the native host, but owns a separate adapter and mailbox. It does not change the
default backend. The provider and window must share an owner thread:
attach to the hidden Win32 HWND before first show, or to the live AppKit content
view; Unix uses AT-SPI on X11 and Wayland. A missing or incompatible library
leaves accessibility `Unavailable` without disabling the window or renderer.

The callback lease is a monotonic token, never a pointer to a window or Carrot
object. Request payloads are copied up to 1 MiB, with a 128-action/1 MiB mailbox
and an explicit overflow signal. A retired or deactivated generation drops
late/delayed actions instead of rerouting them to a new window. Every new
activation requests a full frame, even when painting is idle; a generation is
acknowledged only after the provider actually takes its projection. Detach the
adapter before releasing its native handles.

AppKit semantic bounds are content-view points; Windows uses physical client
pixels. X11 supplies its known client rectangle to AT-SPI without guessing
window-manager decorations. Wayland intentionally supplies no global window
origin. Native screen-reader bounds, focus, event delivery and announcements
need platform testing; desktop provider availability is not parity evidence.

On Linux, `python3 tests/check_radish_native_access.py` builds a C mock exporting
the pinned provider symbols and exercises worker-thread activation/actions,
multiple windows, stale callbacks, owned text, geometry, bounded queues, full
projection ownership and missing-provider fallback without a desktop.
This verifies the bridge, not actual AT-SPI, UI Automation or VoiceOver behavior.
