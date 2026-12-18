# AppKit transport checkpoint

`host_cocoa.h` is the C11 implementation of the private `window_host.h`
transport. It uses the system Objective-C runtime and AppKit framework; no SDL,
project build script, Objective-C compiler, or third-party window runtime is
loaded. The common frontend owns dispatch and the public Carrot API.

## Implemented in this checkpoint

- One main-thread `NSApplication` pump, multiple owned `NSWindow`/`NSView` pairs,
  close requests that the application may refuse, and callback detachment before
  destruction. The backend does not terminate the process on close.
- Real, borrowed AppKit handles. Asking for handles does not attach a Metal layer
  or silently disable software presentation.
- Window title, visibility, content-size constraints, move/resize/focus/redraw
  events, and current backing-scale changes. Initial sizes and constraints are
  logical points; reported content sizes, pointer-local coordinates and explicit
  resize requests are backing pixels. Global window positions remain AppKit
  desktop points, because mixed-DPI displays have no universal global pixel grid.
- Owned, straight-alpha RGBA8 software frames, explicitly flattened onto black
  for the shared opaque-host contract, full-frame copy compositing and
  flipped-view-aware drawing.
- Native physical keys and modifiers, layout-aware committed text, pointer
  buttons/motion/entry/exit, and wheel events with line/pixel units. Keypad input
  is not incorrectly reported as Num Lock.
- Framed, ordered file drops from native file URLs or legacy Finder pasteboard
  lists. Long paths use scalar-safe continuation fragments. Each whole batch is validated before publication, capped to 256 paths
  and 1 MiB, and detached on window destruction. Spaces, Unicode and literal
  newlines are owned bytes, never filename delimiters.
- Bounded owned event transport, immutable per-window tokens, scalar-safe UTF-8
  commit chunks and UTF-16-to-UTF-8 preedit selection conversion.

## Deliberate remaining work

This is **not** a production-readiness or SDL-replacement claim. The capability
mask now includes the implemented transport services, but this is not a claim
that every IME, chooser, drag-and-drop or VoiceOver workflow has been verified.
The text client accepts composition callbacks and converts the app's physical caret
rectangle to AppKit screen coordinates. Surrounding-document reconversion and
replacement outside the retained composition are not provided by this
transport. Such requests fail explicitly rather than inserting at the wrong
location; replacements inside the marked range preserve its prefix/suffix.
Preedit is limited to 1023 UTF-8 bytes and
committed text to 1 MiB per callback; overflow is reported, not silently truncated.

Metal acquisition/release is explicit through the transport, with the GPU
surface destroyed before releasing its layer or switching to software.
Acquisition is idempotent and reports a cached live `CAMetalLayer`; merely
querying handles leaves software mode unchanged.

Clipboard reads return an owned bounded UTF-8 snapshot, including a distinct
empty-string success; missing text format differs from read failure. Invalid
UTF-8/NUL/oversized writes are rejected before clearing the pasteboard. No native
clipboard is accessed by the pure C tests. Exclusive display-mode fullscreen,
confined/locked pointer grabs, unavailable public cursor icons and indirect
trackpad-to-window touch mapping remain unsupported. AccessKit integration is owned by the frontend; these NSViews have not been tested with VoiceOver.

## Cursor and window controls

Cursor icons use public `NSCursor` methods, checked for availability before use.
Move uses the platform's closed-hand drag cursor. Wait/progress and diagonal
resize cursors are not faked with unrelated arrows; they fail explicitly in this
checkpoint, as do zoom icons on older macOS releases without those methods.
Visibility uses balanced hide/unhide calls only while the pointer belongs to an
active key window and is restored on exit/focus loss/destruction. Confined and
locked pointer modes are rejected; no unsafe global cursor warp/disassociation
is applied.

Move uses native AppKit global desktop points. Maximize, floating/topmost level
and foreground requests use AppKit's corresponding operations. Borderless
fullscreen uses native Spaces fullscreen on titled windows, tracking the latest
request during asynchronous entry/exit. Untitled-window fullscreen and exclusive
display-mode switches fail explicitly; transition failures reach the event loop.

Modal parents are real AppKit sheets, not merely child-window ownership.
Detaching ends the sheet and hides the child. After dismissal the caller must
show it explicitly if it should become a normal window; changing between two
parents requires detaching first. The shared frontend validates relationships,
rejects cycles and keeps parent windows alive until children close.

## Asynchronous native panels

Open, save and folder selection use `NSOpenPanel`/`NSSavePanel` completion handlers,
never `runModal`. Visible owners receive sheets; hidden/minimized owners receive
modeless panels. One panel may be pending per owner. The common API's filter
extensions are combined as native type hints; labels do not create an accessory
filter selector. Starting directories and save filenames are passed to AppKit.
Selections, cancellation and failure have distinct tagged results; long paths
are copied in UTF-8 scalar-safe continuation fragments.

The C11 bridge uses Apple's block layout with copy/dispose helpers and reference-
counted C state. Closing a window/loop detaches and cancels its panels before
freeing the host. A late completion retains only a tombstone with no loop/window
pointer and cannot deliver a result to a new window. Native callback scheduling
and panel UI remain unverified until the Mac-only tests run.

## Direct display touch (bundle opt-in)

A native macOS app bundle can opt in by setting `NSIsTouchNative` to a Boolean
`true` in its `Info.plist`. The backend checks the bundle and the required
AppKit selectors before adding a direct-touch `NSGestureRecognizer` and exposing
`CW_CAP_TOUCH`. This does not claim that a touch-capable display is connected.
Without explicit opt-in, the normal AppKit pointer behavior stays unchanged.

Only actual direct-display/Sidecar contacts can map to client pixels. AppKit's
recognizer supplies view-local positions, converted to backing pixels. The
bridge owns contact identities through start/move/end/cancel; it drops contacts
lost before recognition and cancels published contacts on reset, focus loss or
hide. A destroyed window releases contacts and ignores later callbacks.

The opted-in host gives direct-input sources a nonblocking default-mode
run-loop pass even without an AppKit mouse event. No trackpad normals are
treated as screen positions, and no touch is manufactured from mouse events. Mouse process routing is left alone. Apple documents direct
touch through gesture recognizers for Sidecar on macOS 27 and also requires
explicit touch-mask configuration on earlier releases. See
[Sidecar gesture handling](https://developer.apple.com/documentation/technotes/tn3212-adopting-gesture-recognizers-for-sidecar-touch-support)
and [native touch opt-in](https://developer.apple.com/documentation/technotes/tn3216-supporting-touch-input-for-games-on-macos).
The pure tests verify contact state/ownership, not hardware delivery. A supported
Mac/Sidecar pair must still verify tap/drag cancellation, concurrent contacts,
scale conversion and absence of duplicate emulated mouse activation.

## Game controllers

The optional system GameController framework is loaded only by this opt-in
native backend. `CW_CAP_GAMEPAD` is reported when its runtime exposes connected
controllers and the extended profile. Older system builds or unsupported
profiles do not gain synthetic input. Optional Home/Options/Menu and thumbstick
buttons are checked by selector availability. Already system-paired controllers
are sampled on the owner thread; the bridge does not start discovery or register
cross-thread handlers.

Up to 16 live extended profiles map A/B/X/Y to South/East/West/North, preserve
analog triggers and stick axes, and emit changed values only. Events are scoped
to the active Carrot key window: focus transfer disconnects from the old routing
target and re-announces the same physical controller ID to the new target. Actual
reconnection gets a fresh ID. Polling can miss a press/release entirely between
samples. No real controller, Bluetooth pairing, HID latency or macOS hardware was
tested here. See [Apple's GCController documentation](https://developer.apple.com/documentation/gamecontroller/gccontroller).

## Checks

From the repository root:

```sh
python3 tests/check_cocoa_native_transport.py
```

On a Mac with a graphical login session, separately run:

```sh
cc -std=c11 -Wall -Wextra -Werror tests/window/native/cocoa_appkit_smoke.c -o /tmp/cocoa-smoke
/tmp/cocoa-smoke
```

The Mac smoke creates real windows, checks Retina size conversion, owns a software
frame, exercises Metal-layer leasing (not GPU rendering), activates/deactivates
IME positioning, and refuses a native close request before destruction. It does
not read or overwrite the user's clipboard. Chooser interaction, actual pixels,
Finder drops, CJK/emoji/RTL composition, mixed-monitor moves, GPU presentation,
and VoiceOver still need real interactive verification.

This runs pure C transport tests and checks both struct-return source branches.
It is not a macOS SDK cross-build. There is no macOS SDK, clang, AppKit or graphical
Mac session in the Linux development environment, so actual window creation,
software pixels, IME, monitor changes, Metal and native accessibility remain
unverified. Do not remove SDL on the strength of these tests alone.

The runtime calls follow Apple's documented interfaces:
[Objective-C messaging](https://developer.apple.com/documentation/objectivec/objc_msgsend_stret),
[view backing conversion](https://developer.apple.com/documentation/appkit/nsview/converttobacking(_:)-3zors),
[bitmap format](https://developer.apple.com/documentation/appkit/nsbitmapimagerep/format),
[flipped image drawing](https://developer.apple.com/documentation/appkit/nsimagerep/draw(in:from:operation:fraction:respectflipped:hints:)),
[asynchronous panels](https://developer.apple.com/documentation/appkit/nssavepanel/beginsheetmodal(for:completionhandler:)),
[Apple block ABI](https://clang.llvm.org/docs/Block-ABI-Apple.html),
and [text input clients](https://developer.apple.com/documentation/appkit/nstextinputclient).
