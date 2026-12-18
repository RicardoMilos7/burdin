# Desktop verification: Carrot #1639–#1759

This is the handoff for tests that require a real desktop, physical GPU, or
assistive technology. Missing desktop coverage is not a reason to hold an
implementation off this branch. A **planned** entry is still being implemented;
only a **ready** entry names a pushed, runnable checkpoint. Leave a test
unchecked until you have run it on the target environment.

When reporting a result, include `git rev-parse --short HEAD`, the Carrot
compiler build, OS/version, Linux session type if applicable, GPU/driver and
adapter, and the exact command and result. For a failure, add the shortest
repeatable sequence and relevant log output. Test the native backend explicitly
when the checkpoint provides a selector: an SDL3 or software fallback can
otherwise hide an untested native path.

## Choose a desktop check

Start with the native window smoke on each desktop. Then run only the checks
for the features and devices you want to verify. You do not need to install
a package to inspect it.

| What to try | Where to start |
| --- | --- |
| Window opens, resizes, minimizes, restores, and closes | [Native window and Radish smoke apps](#1639-native-radish-windows) |
| The window can actually present on the selected GPU | [Native surface policy](#1719-native-gpu-surface-policy) and [textured cube](#1721-textured-gpu-draw-through-a-live-window) |
| File chooser, keyboard input, or assistive technology | [Desktop-only checks](#other-desktop-only-checks) and [multiple file selection](#1750-multiple-file-selection-with-sdl-and-native-runners) |
| Speakers or a deliberately opened microphone | [Playback](#1751-audio-playback-on-a-real-desktop) or [separate opt-in recording](#1751-opt-in-default-microphone-recording) |
| An installable package's layout and metadata | [macOS package inspection](#1742-verify-a-macos-package-on-a-clean-test-mac) or [Debian package inspection](#1742-verify-a-linux-installer-on-a-clean-test-desktop) |

## #1639: native Radish windows

**Status: complete.** `packages/radish` now uses `packages/window`'s native OS
backends by default (Wayland, X11, Win32, Cocoa, plus Headless for CI/tests)
with zero SDL3 dependency. Select a backend with
`CARROT_WINDOW_BACKEND=wayland|x11|win32|cocoa|headless`. Wayland and X11 desktop
checks on Linux (niri/Wayland and XWayland) were verified with `native.ct`,
`native_counter.ct`, `native_multiple_windows.ct`, `native_services.ct`,
`native_initial_state.ct`, `multiple_windows.ct`, `line_number_editor.ct`,
`editor_context_menu.ct`, `markdown_preview.ct`, `chart.ct`, and
`filtered_table.ct`. An offscreen render, cross-compile, or synthetic input test
does not verify a real desktop.

From this branch, build the compiler with the repository's pinned toolchain:

```sh
cargo build --locked --profile ci -p carrot_driver --bin carrot
target/ci/carrot run packages/window/examples/native.ct -- --help
```

Set `CARROT_PACKAGES` and `CARROT_STD` to this checkout if your shell already
overrides either directory. Run **only** the command matching your desktop:

```sh
target/ci/carrot run packages/window/examples/native.ct -- x11
target/ci/carrot run packages/window/examples/native.ct -- wayland
target/ci/carrot run packages/window/examples/native.ct -- cocoa
```

```powershell
.\target\ci\carrot.exe run packages/window/examples/native.ct -- win32
```

Expected: the requested backend and a real surface handle appear in the
terminal; a colored software-rendered window appears without SDL3. Resize it,
then press Escape or use the window close button. The example also exits after
30 seconds. On Wayland, wait for the compositor's initial configure before
expecting a frame; on both Linux backends, report the actual session type.

### Two independent native Radish windows

The opt-in `native_multiple_windows.ct` example uses one native event
pump for two independent Radish programs. Software rendering only;
this does not move SDL's shared-model `WindowSet` to a native transport.
`--help` does not open any desktop windows. Run only the selector for
your desktop:

```sh
target/ci/carrot run packages/radish/examples/native_multiple_windows.ct -- --help
target/ci/carrot run packages/radish/examples/native_multiple_windows.ct -- x11
target/ci/carrot run packages/radish/examples/native_multiple_windows.ct -- wayland
target/ci/carrot run packages/radish/examples/native_multiple_windows.ct -- cocoa
```

```powershell
.\target\ci\carrot.exe run packages/radish/examples/native_multiple_windows.ct -- win32
```

- [ ] A light and a dark counter should open. If they overlap, move one using
  the window manager. Click Increment in each, or Tab to its button and
  press Enter. Only the receiving counter should change.
- [ ] Resize one window and check that the other stays the same size. If
  you have two DPI settings, move one window between them and confirm the
  button's pointer hit still follows its visible position in that window.
- [ ] Close either window during resize, then click the surviving counter.
  Its input and presentation should continue until you close it or the
  60-second demo limit expires. OS-forced destruction is distinct from an
  ordinary close request; synthetic tests cover retirement when a native
  batch includes both earlier geometry and later destruction for the ID.
- [ ] On Wayland allow initial configure before expecting either frame;
  record the native session and compositor. These checks do not verify
  multiple GPU swapchains, AccessKit, clipboard, chooser or native modal parity.

#### Reopen an independent sibling

First run the no-desktop ownership fixture:

```sh
target/ci/carrot run packages/radish/examples/native_multiple_windows.ct -- --check-reopen
```

Then append `--reopen` to the matching desktop selector above (for example,
`target/ci/carrot run packages/radish/examples/native_multiple_windows.ct -- wayland --reopen`).

- [ ] In the primary counter, click **Open sibling window** repeatedly
  while the sibling is open. No duplicate window should appear.
- [ ] Increment both counters. Close the sibling using its window controls.
  Nothing should reopen until you press **Open sibling window** again.
- [ ] Open the sibling. Its count and widget focus should start fresh; the
  original primary counter's count should not reset. Resize the new sibling,
  close it again, and repeat. Close the primary and confirm the surviving
  sibling still works independently until closed or the demo times out.

The fixture synthesizes terminal events including resize/redraw before
destruction and packets for an old native ID after its app key is reused.
It does not verify compositor behavior or real native window creation.

### Initial native maximized/topmost state

Initial `WindowConfig.with_maximized(true)` is now forwarded to each native
backend before first show. It requires a resizable window. The hidden Win32
window keeps a pending request until first show instead of flashing a window.
`with_always_on_top(true)` uses Win32/AppKit state or the X11 window manager's
advertised EWMH protocol; Wayland xdg-shell has no such request and returns an
explicit error. Neither state request guarantees that the window manager
honors it. Initial transparency, forced scale and exclusive mode switching remain unsupported.

```sh
target/ci/carrot run packages/window/examples/native_initial_state.ct -- x11 --topmost
target/ci/carrot run packages/window/examples/native_initial_state.ct -- wayland
target/ci/carrot run packages/window/examples/native_initial_state.ct -- cocoa --topmost
```

```powershell
.\target\ci\carrot.exe run packages/window/examples/native_initial_state.ct -- win32 --topmost
```

- [ ] Select only the matching command. The sample should stay hidden for half
  a second, then show maximized. Press R to restore its original size and M to
  maximize again. Escape/Close exits; the sample also exits after 30 seconds.
- [ ] With `--topmost`, switch to a different ordinary window and check stacking.
  On X11 a window manager without the advertised state protocol should fail
  explicitly, not show an ordinary unmaximized window as a successful result.
- [ ] On Wayland, adding `--topmost` should fail explicitly before creating a
  window. The maximized request should otherwise arrive in the first configure.
- [ ] Run the native Win32/AppKit C smoke tests too; they include initially
  hidden/maximized windows, restoration, and topmost state assertions. Cloud
  cross-linking/syntax checks did not execute those desktop assertions.

Cloud checks cover configuration encoding/rejection, native registry flags,
X11 EWMH properties and missing protocol support, and a mocked Wayland creation
sequence that sends maximize before commit while leaving metrics authoritative
to the compositor. They do not prove actual window-manager behavior.

### Initial native fullscreen

The initial borderless request is supported on all four opt-in transports;
do not combine it with initial maximization. X11 needs a window manager
advertising the fullscreen state; Wayland decides the output and sends
the dimensions in its configure event. Win32 prepares the hidden popup
before showing it. macOS uses the asynchronous AppKit Spaces transition
after the first show and requires a titled, resizable window.

```sh
target/ci/carrot run packages/window/examples/native_initial_state.ct -- x11 --fullscreen
target/ci/carrot run packages/window/examples/native_initial_state.ct -- wayland --fullscreen
target/ci/carrot run packages/window/examples/native_initial_state.ct -- cocoa --fullscreen
```

```powershell
.\target\ci\carrot.exe run packages/window/examples/native_initial_state.ct -- win32 --fullscreen
```

- [ ] Run only the matching command. Nothing should appear for the first
  half-second. Check native fullscreen coverage; on macOS, a window may
  appear while the Spaces animation runs.
- [ ] Press R to restore the requested windowed size, then M to enter
  fullscreen again. Press H to hide briefly and show again. On X11,
  post-map state restoration is still window-manager policy.
- [ ] Repeat with `--fullscreen-cancel`; it should first appear windowed,
  with no fullscreen transition. M should then enter fullscreen normally.
- [ ] On a multi-monitor setup, report the actual output and scaling; then
  close during or just after a fullscreen transition. No crashes or stale
  native handles should remain.

## #1719: native GPU surface policy

Build the compiler from the branch and point `CARROT_WGPU_LIBRARY` at
the matching pinned wgpu-native library. Run only the example for the
actual desktop:

```sh
target/ci/carrot run packages/gpu/examples/surface_policy.ct -- x11
target/ci/carrot run packages/gpu/examples/surface_policy.ct -- wayland
target/ci/carrot run packages/gpu/examples/surface_policy.ct -- cocoa
```

```powershell
.\\target\\ci\\carrot.exe run packages/gpu/examples/surface_policy.ct -- win32
```

- [ ] Record the adapter, supported formats/modes, and selected policy.
  The example draws a violet frame after the first native configure.
- [ ] Repeat with an advertised explicit mode, alpha, and format. The
  arguments after the platform are present mode, alpha mode, and format,
  for example `fifo opaque bgra-srgb`. Try `mailbox` and `immediate`
  only if advertised, then verify an unadvertised explicit choice
  reports a failure rather than falling back.
- [ ] Resize, minimize/restore, and cover/uncover. Check that the selected
  choices survive a successful resize or recovery and report any provider
  errors. A provider may expose choices which the installed compositor
  still handles differently.
- [ ] If the platform and window support transparency, compare composition
  with both advertised alpha modes. This example does not request a
  transparent native window. HDR is not implemented.

The cloud checks use a fake surface for capability and recovery logic,
and software OpenGL for offscreen BGRA/sRGB and straight-alpha pixels.
Neither check verifies real presentation timing, tear behavior, or
desktop composition.

## What still needs work

The native runner is the default for `packages/radish`, running directly on the
`packages/window` OS backends without SDL3. Cursor confinement and window
control operations depend on the backend, compositor, or window manager. The opt-in Wayland
transport can request a one-shot relative pointer lock; other native
backends' relative lock and exclusive display-mode switching remain open.
Wayland does not expose global placement through xdg-shell; the live
`desktop_position` query returns `None` without affecting resize or framebuffer
metrics. AccessKit and GPU providers are optional; their absence
must not be reported as a successful native integration.

### Cloud evidence

A Linux x64 source build automatically linked the native shims. That snapshot
passed 53 window-package tests, 7 native-runner doc tests, and a native AccessKit
action decode test. The C fixtures exercised ownership, no-provider fallback
and mock accessibility; they did not use an actual screen reader. Win32
transport/smoke source cross-compiled for x64 and ARM64. None of these checks
establishes real desktop behavior or hardware GPU presentation.

| Environment | Native path to select | Presentation to verify |
| --- | --- | --- |
| Windows desktop | Win32 | CPU blit, D3D12 and Vulkan where supported |
| macOS desktop | AppKit | CPU blit and Metal |
| Linux X11 session | X11 (not Wayland) | CPU blit, Vulkan and OpenGL |
| Linux Wayland session | Wayland (not XWayland) | CPU blit, Vulkan and OpenGL |

On each environment, once the corresponding feature is available:

- [ ] Open two windows, resize each to its limits, change focus, close one, and reopen it. Verify the other window stays responsive. Try fullscreen, then restore and check size and position.
- [ ] Move a window between different-scale monitors. Check text sharpness and click alignment. Verify logical and framebuffer dimensions change as expected.
- [ ] Verify keyboard shortcuts, wheel and pointer input, cursor state, and focus loss. Enter composed text with an IME and check preedit, commit, and candidate position.
- [ ] Present both a known-color software frame and the corresponding native GPU frame. Resize, minimize/restore, and repeat without SDL3 available.
- [ ] Copy and paste Unicode between Radish and another app. Drop multiple files with spaces and non-ASCII names. Verify order and cancel a second drag.
- [ ] Open, save, and choose a folder; exercise filters, cancel the picker, and close its owner with a picker open. On Linux, confirm that portal results and cancellation are handled.
- [ ] Use the platform screen reader to navigate and activate controls. Verify focus announcements and that inaccessible/hidden controls do not receive focus.

### #1639: reported desktop position

Use the branch compiler and run the same window smoke for your actual backend:
`target/ci/carrot run packages/window/examples/native.ct -- <backend>`
(use `.\target\ci\carrot.exe` on Windows). Press P once the window is mapped
and again after moving it. This queries the report without changing placement.

- [ ] Win32: compare the frame's top-left in screen coordinates, not the
  visible outline. Try a monitor left of the primary display and record the
  native DPI mode before comparing values.
- [ ] AppKit: compare whole-point positions on or above/left of the first
  screen. Moving between Retina and non-Retina displays must not turn points
  into framebuffer pixels.
- [ ] X11: compare the client's top-left in root coordinates under a
  reparenting window manager, not the decorator frame.
- [ ] Wayland: press P before and after an ordinary compositor move. Expect
  an unavailable position, with normal size/resize still working.

These checks require a real desktop. The portable fixtures check tagged
values, integer rounding and stale/foreign owner rejection, not monitor or
window-manager behavior.

### #1639: Win32 monitor work area

Use the branch's Win32 compiler on a real Windows desktop:

```powershell
.\target\ci\carrot.exe run packages/window/examples/native.ct -- win32
```

- [ ] Press W with the shown window on each of two monitors. Compare the
  reported work rectangle with the usable area, not the full bounds. Try
  a monitor to the left or above the primary and check the signed edges.
- [ ] Drag the window across a monitor seam and press W again. It should
  follow the monitor that contains the larger part of the frame, not the
  closest monitor to the cursor. Do not infer physical DPI from this rect.
- [ ] On another backend, W should report that the query is unsupported.
  In an app managing its own Win32 window, query after hide/minimize or
  when the frame intersects no monitor; expect no area, not a fallback.

Portable verification does not open a window or change monitor settings.
`python3 tests/check_native_window.py` includes this standalone C fixture:

```sh
tmp="$(mktemp -d)"
cc -std=c11 -Wall -Wextra -Werror -pedantic \
  packages/window/native/tests/win32_work_area.c -o "$tmp/work-area"
"$tmp/work-area"
```

The fixture injects Win32 calls, including query failure, and checks exact
edges, show/minimize and off-monitor behavior, and DPI-context restoration.
A real monitor, taskbar and mixed-DPI session still need the checks above.

### #1639: AppKit screen work area

On a Mac with a graphical session, use the branch's compiler:

```sh
target/ci/carrot run packages/window/examples/native.ct -- cocoa
```

- [ ] Press W on a shown window and compare the reported area with AppKit's
  current visible frame, excluding the Dock and menu bar where present. It
  reports points, not Retina backing pixels or the window's content bounds.
- [ ] Move the window between displays with different backing scales, including
  a display above or to the left of the origin screen. Press W on both sides
  of a seam and check the signed, top-down coordinates. The current window's
  reported screen should be used, not the display where the app is active.
- [ ] If testing a camera-housing display or an auto-hidden Dock, compare to
  AppKit's visible frame rather than assuming the full display is usable.
  For an app managing its own window, query after hiding/minimizing and
  expect no area; a fully offscreen window with no AppKit screen also has none.

Compile-only checks on Linux cover the unsupported bridge source and both
mocked NSRect messenger signatures without opening a window:

```sh
cc -std=c11 -Wall -Wextra -Werror -fsyntax-only packages/window/tests/native_transport.c
for stret in 0 1; do
  cc -std=c11 -Wall -Wextra -Werror -DCW_COCOA_USE_STRET="$stret" \
    -fsyntax-only tests/window/native/cocoa_transport.c
done
```

The source fixture also covers flipped fractional/negative geometry, nil
screens, current visible-frame reads, and rejection of nonfinite or collapsed
edges. It does not verify WindowServer, real monitor arrangements or the Dock.

### #1639: opt-in placement planning

If the app already knows the desired outer frame and the target work area,
pass a `Win32FrameRect` to `Win32MonitorWorkArea.fit_frame`, or pass an
`AppKitFrameRect` to `AppKitScreenWorkArea.fit_frame`. Use the reported
coordinate space. The helper moves each offscreen edge into view by shifting
the proposed frame and shrinks only an axis that exceeds the area. It returns
`None` for invalid geometry. It neither finds a display nor moves a window.

Use signed, half-open frame edges. On Win32 both inputs must be in the same
virtual-screen coordinate space and DPI context. On AppKit they are points
with Y increasing down from the first screen's top. Framebuffer/client sizes
and SDL `WindowState`/`WindowPlacement` are not interchangeable with either.
The app chooses a fallback if a live window has no reported work area.
Existing restore behavior and persisted formats are unchanged.

### #1639: Wayland pointer lock

On a real Wayland compositor using the branch's compiler:

```sh
target/ci/carrot run packages/window/examples/native.ct -- wayland --pointer-lock
```

- [ ] Focus the window and hover inside it, then press L. A request is not
  confirmation. If the compositor supports and grants the lock, move both ways
  on both axes and verify signed relative deltas, including near screen edges.
- [ ] Press U and verify ordinary movement resumes without requiring re-entry.
  Repeat with Alt+Tab, a compositor unlock, minimization, or closing during a
  pending or active lock. Re-entry must not capture again unless L is pressed.
- [ ] Try on a compositor lacking either optional protocol. L should report an
  error and normal motion should continue. Check a fractional-scale output
  and confirm no stale deltas after a second window takes focus.

Escape exits and the demo also expires after 30 seconds. The cursor remains
visible in this demo. The portable mock checks request order and focus/queue
cleanup without a compositor; they do not prove desktop capture behavior.

### Test native Radish services

After the window smoke, run these from the same checkout. Replace
`wayland` with `x11`, `win32` or `cocoa` to match your session; on Windows
use `.\target\ci\carrot.exe` in place of `target/ci/carrot`.

```sh
target/ci/carrot run packages/radish/examples/native_counter.ct -- wayland software
target/ci/carrot run packages/radish/examples/native_counter.ct -- wayland gpu
target/ci/carrot run packages/radish/examples/native_services.ct -- wayland
```

- In Counter, click **Increment**, then focus it with Tab and activate it by
  keyboard. In GPU mode, a successful open alone is not proof of
  presentation: verify the rendered counter actually increments. Run
  `software` separately to verify fallback rendering.
- In Counter, increment once, click **Minimize window**, and restore it from
  the taskbar, Dock or compositor overview. Check the count and frame are
  retained, then increment again. This is a request to the window manager;
  if a Wayland compositor ignores it, record which compositor you tested.
  It must not quietly close or hide the counter in lieu of minimizing it.
- In Services, type and compose text, including a non-Latin input method.
  Copy a selected passage and paste it across two apps. Drop multiple files
  with spaces and non-ASCII names. Try each chooser, including cancel and
  closing the window with the chooser open. Selecting a path never opens,
  creates, or modifies a file in this example.
- With your desktop screen reader enabled, verify the input's label, focus
  order, Increment action and live status updates. Services prints the
  AccessKit status; `Unavailable` does not mean accessibility passed.
- For a real X11 input method, invoke the Services demo with
  `-- x11 --text-locale` in the desired locale. It explicitly configures
  XIM before the demo starts any threads. Normal library window opening does
  not modify process locale.
- AppKit direct touch needs an app bundle that opts in with
  `NSIsTouchNative=true` and an actual direct touch device. An indirect
  trackpad is not reported as window-coordinate touch.
- X11 and Wayland choosers need a desktop session portal and the system GIO
  runtime. Native GPU presentation needs an available GPU provider. Don't
  report a cloud link check, unavailable provider or fallback as native parity.

## Other desktop-only checks

### #1732: focused field submit and IME

```sh
target/ci/carrot run packages/radish/examples/editor_submit.ct
```

- [ ] In Name, type a draft and press Enter or keypad Enter. The counter
  should increment once per key down and the draft should remain.
- [ ] In Note, press Enter to insert a newline, then Ctrl+Enter to submit
  without adding a newline. The example deliberately keeps both drafts.
- [ ] With an IME candidate open, Enter should commit the candidate without
  submitting. A distinct Enter after composition should submit the field.

These actions have headless coverage; real desktop/IME behavior remains
unchecked. On Windows, use `.\target\ci\carrot.exe` for the same example.

### #1705: wide tables and accessible column grips

```sh
target/ci/carrot run packages/radish/examples/wide_table.ct
```

- [ ] Tab to a grip. Check the focus outline, arrow changes and Home/End.
- [ ] Pan horizontally with the bottom thumb; the header and body should line
  up. Click a newly revealed cell, then use the wheel over the body to check
  vertical scrolling without moving the header.
- [ ] With a screen reader, check the splitter name, width and adjustment.
  The headless tests verify semantics and rendered pixels, not OS announcements.

### #1731: logical startup size at fractional DPI

The conversion is tested with synthetic SDL geometry. Check the real content
area, excluding the title bar and borders, at 100%, 125% and 150% scaling.

```powershell
.\target\ci\carrot.exe run packages/radish/examples/notification_lifetime.ct
```

That sample's SDL window requests 580 × 150 logical pixels, so at 125% the
drawable should be close to 725 × 188 pixels, subject to window-manager
constraints. Check that the layout remains 580 × 150 logical pixels, not
464 × 120. Separately try a `RunOptions.physical_size` request and a saved
`WindowState` restore: the former should target the requested drawable pixel
size, while the latter should keep the saved native size without rescaling.

### #1687: SDL resize during presentation

The resize race is covered by a fake SDL surface in the C fixture. The
managed software and GPU-readback paths should retry without closing the
window. Real window-manager behavior still needs a desktop run.

```sh
target/ci/carrot run packages/radish/examples/notification_lifetime.ct
```

Use the notification sample on Windows (where it can create its test tray
icon), or any SDL Radish app with software rendering on other platforms.
Resize rapidly, maximize and restore, and move between displays with different
scales. Check that the app keeps running and the content catches up when the
window stops changing. Repeat in a second window if the app supports them.

### #1688: Windows notification cleanup

The Win32 adapter cross-compiles on x64 and ARM64, and the callback fixture
covers replacement, dismiss/click/timer cleanup and separate tray ownership.
Actual Windows notification display and tray behavior still need a desktop.

```powershell
.\target\ci\carrot.exe run packages/radish/examples/notification_lifetime.ct
```

- [ ] With Windows notifications enabled, press **Send test notification**.
  Dismiss it, then repeat and let it time out. Check hidden tray icons too:
  the notification icon should be removed, and the red test tray stays.
- [ ] Send two notifications in quick succession, then close the app with
  a notification still present. Neither icon should remain after closing.
- [ ] Record the app's submission messages and Windows quiet-hours state.
  The shell accepting a request does not guarantee that it displays a balloon.

### #1734: real AccessKit provider and assistive client

Offline hashes/header checks and the staged controlled-mock smoke passed;
they do not verify a real provider, native adapter or screen reader.
Use the pinned AccessKit C 0.24.0 provider built/audited for your target,
with its dependencies available. Set `CARROT_ACCESSKIT_LIBRARY` to its
absolute local path before these commands (PowerShell: `$env:CARROT_ACCESSKIT_LIBRARY`).
Only the command matching your platform's executable spelling is needed:

```sh
target/ci/carrot run packages/radish/examples/doctor.ct -- --accesskit
target/ci/carrot run packages/radish/examples/doctor.ct -- --window software
```

```powershell
.\target\ci\carrot.exe run packages/radish/examples/doctor.ct -- --accesskit
.\target\ci\carrot.exe run packages/radish/examples/doctor.ct -- --window software
```

- [ ] Record the explicit provider probe's state and diagnostic. A loaded
  symbol set is not runtime-origin/version certification or adapter activation.
- [ ] In the window probe, distinguish `Idle` (attached without an active
  assistive client) from `Unavailable` (no adapter). Record loader/adapter
  diagnostics for a failure; restart to replace an already loaded provider.
- [ ] With the platform's screen reader enabled, run the native Services or
  Counter example listed above for that backend. Verify names, focus order,
  actions and announcements. Record OS/session, provider artifact identity
  and client/version. An offscreen/mock pass never checks these boxes.

### #1676, #1677, #1684: website keyboard and screen reader

Static checks cover the landmarks, skip-link structure, and copy controls.
Real browser and screen-reader behavior have **not** been verified. In a built
Radish site on this branch:

- [ ] From a fresh page, press Tab and confirm the skip link is visible above the navigation. Press Enter; focus moves to main, and the next Tab advances through main content.
- [ ] In a screen reader's landmark list, confirm one banner, one main, and one content information landmark; the header/footer are outside main.
- [ ] Copy a code sample and confirm the right panel announces success once. Deny clipboard permission and verify the manual-copy and retry paths. Close the panel during a copy request and confirm no stale feedback appears when reopened.

### #1758: Scene capture PNG

`carrot run packages/radish/examples/scene_capture.ct -- --desktop crop.png`
captures the runner's committed app content into a cropped PNG. Check it
on each desktop at normal and fractional/high DPI: the crop is in physical
pixels, excludes desktop/window chrome, and must not contain a preceding
frame. For a test with a runner you control, repeat after resize: call
`step` to commit the new metrics before capturing, and check a zero-size
frame returns `CaptureError.Empty`. Capture intentionally repaints in
software; it is not evidence of native presentation or GPU readback.

### #1759: Fixed-cell virtual gallery

`carrot run packages/radish/examples/virtual_gallery.ct` opens a 100,000-item
gallery. Use End then Up to jump to the last row and move back without
rebuilding preceding rows. Exercise PageUp/PageDown, Tab, wheel/trackpad
scrolling, and activation via a native screen reader. Fully clipped
overscan cells should be inactive; the app, not the gallery, owns selection
and stable keys. Native screen reader and desktop scrolling remain unverified.

### #1693: Windows notification activation

Run `carrot run packages/radish/examples/notification_lifetime.ct` on
Windows 10/11 with shell notifications enabled. Send a test notification
and click its body: the app's counter should increment once. Close or
ignore a second balloon, then replace a third with a fourth; only a click
on the currently live balloon should increment the counter. Throughout,
the separate red tray icon should remain until the app closes. Try two
instances and check each only counts clicks from its own notifications.

`notify_action` emits the supplied command through `DesktopAction.Command`
on the owning SDL-backed Radish window. This does not claim Linux/macOS
notification actions, native-runner support, or direct tray-icon clicks.
The shell may suppress notifications; no click is synthesized.

### #1693: Update tray appearance without resetting the menu

On Linux, run the provider-free fixture from the repository root:

```sh
cc -std=c11 -O2 packages/radish/tests/native_host.c -ldl -lm -o /tmp/radish-tray-test
/tmp/radish-tray-test --tray-appearance-only
```

The fixture checks optional setters, stale or missing owners, failed surface
setup, and command delivery to the same window after an update. It does not
open SDL or a desktop tray.

- [ ] In an app which already calls `show_tray`, add a checked item and a
  regular command. Call `set_tray_icon` and then `set_tray_tooltip` on the
  desktop thread without another `show_tray`. Confirm that the displayed
  icon updates and both entries retain their IDs, check state, and actions.
- [ ] Verify on actual Windows and macOS shells; also check the icon on a
  Linux shell with a working SDL tray. AppIndicator may ignore tooltips.
  Hide the tray, then verify setters reject the missing tray rather than
  creating a new one. Updates do not enable direct icon click callbacks.

### #1639: Radish configured native startup

Run the following on each desktop session, substituting `wayland`,
`win32` or `cocoa` for `x11`:

```sh
carrot run packages/radish/examples/native_counter.ct -- x11 software --configured
```

The counter creates its host hidden, attaches native accessibility, and
steps once before showing. The console should say `visible=false` and
`presentation=None` before first show. Once shown it requests maximization;
the window manager may decline. Verify that the minimum size applies after
restoring, accessibility can find the increment button, and the counter
responds normally. Repeat with `auto` or `gpu` only if separately testing
native GPU presentation. These remain manual checks, not cloud results.

### #1639: Native Radish runtime window modes

`carrot run packages/radish/examples/native_counter.ct -- --check-controls`
runs the same counter's mode buttons headlessly. It checks the four typed
requests and ensures the regular counter doesn't show the mode controls.

For the real window, run the counter with your backend and explicit opt-in.
For example, use `carrot run packages/radish/examples/native_counter.ct -- x11 software --window-controls`
and substitute `wayland`, `win32` or `cocoa` as appropriate.

- [ ] Click **Maximize window**, then **Leave maximized mode**. Check the
  window's actual restored size and that its counter still works.
- [ ] From windowed mode, click **Enter borderless fullscreen**, then
  **Leave fullscreen**. Wait for the compositor or AppKit Spaces transition
  before the second click. Verify presentation, layout and input after restore.
- [ ] Try the test on each real backend; on X11 record whether the WM
  advertises the relevant EWMH operations. A dispatch acknowledgment does
  not establish that the native state changed. Exclusive mode is not tested
  or implemented and the default SDL runner is unchanged.

### #1754: Opaque borderless startup and custom frame

`carrot run packages/radish/examples/frameless_window.ct` requests an
opaque borderless SDL window at creation. Verify that there is no OS title
bar flash; move it using the dedicated top strip and resize from each edge
and corner. Tab to **Maximize or restore** and **Close window** and activate
them by keyboard. Click those controls to confirm they do not become drag
targets. Repeat at fractional/high DPI and after moving between monitors.

SDL/compositor support for custom hit regions varies; the example reports
a rejected map and restores standard decorations when possible. This
checkpoint does not implement transparent, blurred, rounded OS windows,
or guarantee compositor snap or double-click behavior.

### #1659: Client menu check and radio state

Run `carrot run packages/radish/examples/menu_marks.ct -- --desktop`.
Tab to **View** and press Enter. Use the arrow keys to visit **Show grid**,
**Fit to window**, and **Actual size**. The disabled **Inspector** should
be skipped. Press Space or Enter to change a selection, reopen the menu,
and check that the marks match the status label. Escape should dismiss the
menu without changing that state. With your platform's screen reader,
verify the first item is announced as checkable and the two zoom choices
as radio options. These checks are for the client-area Radish menu, not
the system-installed menu.

### #1709: Present directly from a native window, without Radish

Configure the pinned GPU provider for your desktop. On each matching
desktop, run one command:

```sh
target/ci/carrot run packages/gpu/examples/surface_policy.ct -- x11
target/ci/carrot run packages/gpu/examples/surface_policy.ct -- wayland
target/ci/carrot run packages/gpu/examples/surface_policy.ct -- win32
target/ci/carrot run packages/gpu/examples/surface_policy.ct -- cocoa
```

- [ ] The color appears in a real window. Note the adapter and selected
  surface configuration printed in the terminal.
- [ ] Minimize or hide the window, restore it, then resize and move it
  between outputs. Confirm that painting resumes at the new physical size.
- [ ] Press Escape or close the window. On macOS the surface should release
  before the Metal layer and window, without a hang or crash.
- [ ] If the platform rejects a requested mode, record the backend and the
  actual error. A cloud compile or offscreen test does not certify this path.

### #1639: Retry a native GPU surface

Run `carrot run packages/radish/examples/native_counter.ct -- x11 auto`
(substitute your native backend) and select **Retry GPU**. The next eligible
frame should reopen a device and continue updating the same counter. Confirm
resize and increment still work after repeated retries. The console reports
the last successful presentation path and available adapter. If Auto has
fallen back after an actual driver failure, refresh the provider and retry
where the running process can recover; record the reason if it cannot.
In `software` mode the button should not open a GPU device.

Do not infer device-loss recovery from the cloud's pacing test. Adapter
availability, surface recreation and native presentation need a desktop.

### #1745: Model-issued focus

Run `carrot run packages/radish/examples/focus_effects.ct`. Press
Ctrl/Cmd+K, then type into Search. Activate Submit and confirm focus moves
to Required field. Activate Clear focus and ensure keyboard focus is cleared
before pressing Tab again. Check the screen reader announces the new field
and that an active IME follows it. Separate headless package checks cover
dialog focus, independent windows, deletion and scrolling. They do not
verify native announcements or IME positioning.

## #1750: multiple file selection with SDL and native runners

```sh
# SDL default
target/ci/carrot run packages/radish/examples/multi_file_picker.ct
# On each corresponding desktop, run one of:
target/ci/carrot run packages/radish/examples/multi_file_picker.ct -- x11
target/ci/carrot run packages/radish/examples/multi_file_picker.ct -- wayland
target/ci/carrot run packages/radish/examples/multi_file_picker.ct -- win32
target/ci/carrot run packages/radish/examples/multi_file_picker.ct -- cocoa
```

- [ ] Use **Choose files…**, select two or more paths, and confirm the
  preview lists exactly the paths selected, in platform order. Repeat
  with spaces and non-ASCII names. If permitted by the filesystem and
  chooser, try a path containing a literal newline.
- [ ] Cancel a second selection. The example should keep the prior
  selection and allow another request. Try closing a window while the
  chooser is outstanding; the response must not reach a different window.
- [ ] On Linux, report whether the SDL chooser used a desktop portal or
  another SDL backend. Repeat on Windows and macOS with real choosers.

The app never reads or modifies a chosen file. Native callback mocks
cover ownership, cancellation/error, token routing, and rejecting
oversized or invalid batches without returning a prefix. They do not
validate a real operating-system chooser. NativeRunner uses the desktop
portal on X11/Wayland, IFileOpenDialog on Windows, and NSOpenPanel on macOS.
If a Linux session does not provide a FileChooser portal, expect a chooser
error instead of a selection; no fallback silently changes the request.

## #1752: opt-in Win32 controller rumble

With a compatible controller, run from a Windows desktop:

```powershell
.\target\ci\carrot.exe run packages/window/examples/native_gamepad.ct
```

- [ ] Focus the window and check the reported controller ID and whether
  XInput 1.4 advertises rumble. Connecting or focusing should not start it.
- [ ] Press keyboard **R** for a brief pulse, then repeat and use Alt+Tab,
  minimize or close during the pulse. Motors should stop and must not
  restart on focus return.
- [ ] Press keyboard **X** to stop a pulse. Unplug during another pulse,
  reconnect and confirm nothing plays until the next R press.
- [ ] Try two controllers. Press a controller's south (A) button to select
  it, then R. Only that controller should run. On hardware with no feedback,
  ordinary input should continue without a rumble claim.

The fake watchdog/provider tests do not use Windows or controller hardware.
Rumble on other native backends, SDL/Radish integration, and touch gestures
are outside this checkpoint.

## #1752: controller messages in native Radish

With a compatible controller, run
`carrot run packages/radish/examples/native_gamepad_actions.ct -- x11`,
replacing `x11` with `wayland`, `win32` or `cocoa` for the desktop you are
testing. `--help` does not open a window or use a controller.

- [ ] Focus the window. Press and release the south button and move the left
  stick. Each new south press increments once, and a stick movement shows its
  device ID and value. Ordinary click, keyboard and single touch still work.
- [ ] Hold south and switch focus or minimize. The held/axis status should clear
  and the count must not change while the window is inactive. Focus it again
  and use a new button press. The demo does not replay an old press.
- [ ] Open the Radish modal using the pointer or keyboard, then press south.
  The count should stay unchanged. Close the modal with its button or Escape
  and confirm a fresh controller press reaches the app.
- [ ] Unplug while holding south and confirm the held status clears. Repeat
  after reconnecting. No motor activity is requested by this sample.

These checks concern the opt-in `NativeRunner` message mapper. Synthetic
tests do not use controller hardware. The SDL runner, `WindowSet`, gesture
routing and Radish haptics are still separate work.

## #1751: audio playback on a real desktop

Build the branch's driver to embed the `carrot_audio` shim. For playback,
provide an already-installed, trusted SDL 3.2 or newer library (major 3)
of the executable's architecture. This example installs nothing and does not
open a microphone. A help run needs no device or SDL runtime.

```sh
cargo build --locked --profile ci -p carrot_driver --bin carrot
target/ci/carrot run packages/audio/examples/tone.ct -- --help
target/ci/carrot run packages/audio/examples/tone.ct -- --list-outputs
# Deliberate sound test only:
target/ci/carrot run packages/audio/examples/tone.ct -- --play
target/ci/carrot run packages/audio/examples/tone.ct -- --choose-output
```

```powershell
cargo build --locked --profile ci -p carrot_driver --bin carrot
.\target\ci\carrot.exe build packages/audio/examples/tone.ct -o target/audio-tone.exe
.\target\audio-tone.exe --help
# When you have a trusted SDL3.dll beside the exe or in an approved DLL directory:
.\target\audio-tone.exe --list-outputs
.\target\audio-tone.exe --play
.\target\audio-tone.exe --choose-output
```

- [ ] With your desktop output at a comfortable level, hear a short quiet
  440 Hz tone and confirm it stops. Run twice to check close/reopen.
- [ ] Open the app without the provider in its library search path and
  request playback. Expect a local actionable error, not success or a crash.
- [ ] Repeat on Windows, macOS and Linux. Record which device/driver was
  actually used, any silence, crackle, device shutdown delay or errors.
- [ ] In an app using both bridges on the main thread, close a playback
  stream without closing the Radish window. The window should stay responsive.

- [ ] `--list-outputs` pairs a separate System default line with the
  discoverable physical playback devices. It must not start a tone or open
  recording. Repeat after plugging in or removing a device.
- [ ] In an interactive terminal, run `--choose-output` and select **Cancel**
  first. No sound should start. Then select a non-default output and check
  that the audio comes from that device, not from System default. Disconnect
  the selected device after the menu appears but before submitting the choice:
  opening should fail, not play on another output.

Offline PCM and fake-queue checks are not sound, driver, timing, or
device-loss tests. No persistent system setting changes are needed.

## #1751: opt-in default microphone recording

Only try this on a desktop where you intentionally want to test the default
microphone. Use an already trusted matching SDL3 runtime. The example
captures locally for about two seconds and prints aggregate frame count and
peak only; it never saves, transmits, or plays back recordings.

```sh
target/ci/carrot run packages/audio/examples/mic_meter.ct -- --help
# Real microphone use, only if you choose to test it:
target/ci/carrot run packages/audio/examples/mic_meter.ct -- --record-default
target/ci/carrot run packages/audio/examples/mic_meter.ct -- --record-default --drop
```

```powershell
.\target\ci\carrot.exe build packages/audio/examples/mic_meter.ct -o target/mic-meter.exe
.\target\mic-meter.exe --help
# With a trusted SDL3.dll next to the executable or in an approved directory:
.\target\mic-meter.exe --record-default
.\target\mic-meter.exe --record-default --drop
```

- [ ] Confirm help does not request permission or turn on a microphone
  indicator. On explicit Start, use your own OS permission choice; if
  denied or unavailable, expect an error and no repeated permission attempts.
- [ ] With permission already granted, make a brief sound and verify a
  positive frame count and changing peak. Compare silence. Both explicit
  Stop and `--drop` should release this recorder's microphone when it has
  no other users. Try reopening after each.
- [ ] Keep a playback stream open in the same app and check that stopping
  recording leaves it usable. A change of the OS default input may reroute
  a recording; record the result and stop if that is not wanted.
- [ ] Repeat on Windows, macOS, and Linux with a real desktop. Note OS
  permission behavior, actual device, any silence, discontinuity, or delay.

The fake-provider tests check lifecycle, callback ordering and PCM bounds.
They have not established microphone indicators, permissions, timing, or
live capture on any desktop.

### #1751: selected recording input in an already-live audio app

In an app that already has a live `OutputCatalog`, show a physical input
picker using `InputCatalog.scan(&outputs)`. Do not start recording just
to list choices. A cold `OutputCatalog` open is a separate operation which
can trigger SDL backend device discovery.

- [ ] Open, refresh, or cancel the input picker. It should not start recording
  or produce samples. A missing provider capability is an error, not an
  implicit request to use the default mic.
- [ ] Choose one physical input, then press Record deliberately using
  `inputs.start_device(&outputs, id, spec)`. Verify with that input only.
  Permission is requested according to the OS. Without pressing Record,
  neither enumeration nor change of the selected row starts capture.
- [ ] Remove the chosen input before pressing Record. Expect an error
  rather than automatic recording on the system default. Open a fresh
  output catalog and verify a selection from the old scope is rejected.
- [ ] During an explicitly started recording, close the input and output
  pickers. Verify the recorder still works, and then use Stop to confirm
  it closes its own input.

The fake provider covers metadata copying, scoped IDs and independent
release. It does not establish real permission prompts or hardware behavior.

## #1742: verify a Windows MSI on each clean test architecture

Follow [Prepare a Windows MSI](../website/src/content/docs/radish/docs/desktop.md#prepare-a-windows-msi)
on a Windows machine with trusted WiX v4 already available. Compare both
SHA-256 values. Before installing, inspect and validate the database with
WiX. Confirm the correct architecture, per-user package scope, product
version/manufacturer, embedded cabinet, full staged file list, and absence
of custom actions. Check that the shortcut targets the staged `run.cmd`,
not the app executable directly, and that the installed-app entry exists
once installed.

On a clean Windows x64 or Arm64 test account, install your own trusted
build only if normal policy permits it. Open the app via Start, ensure
its metadata, asset, and bundled providers work without a developer
environment, and run `stage.py --verify` against the installed app folder
with the saved stage digest. Uninstall through Settings; check that its
launcher, packaged files, and program entry are gone but app preferences
and unrelated files were not removed. If planning upgrades, repeat with
two distinct versions and check the old entry is removed. The substitute
runner checks none of the real WiX or desktop behavior.

## #1742: verify a macOS package on a clean test Mac

Follow [Prepare a macOS package](../website/src/content/docs/radish/docs/desktop.md#prepare-a-macos-package)
to package a trusted thin stage and expand the resulting artifact without
installing. Compare both SHA-256 values, check `PackageInfo` for
`/Applications/IDENTIFIER`, and verify that the expanded payload contains
the same plist, executable launcher, assets, providers, and licenses.
No installer script should be present.

On an appropriate clean Mac or VM, install only the artifact you built
and trust, using the normal Installer policy. If the unsigned artifact
is refused, record that result without disabling checks. If installation
is allowed, confirm the namespaced folder contains both the `.app` and its
`bundle.json`, that Finder launches the app, and that it can see runtime
metadata, providers, and an asset from a different working directory.
Repeat with each Mac architecture you intend to ship. Test upgrades or
public signed distribution separately; the fixture runner in cloud tests
does not execute Apple's packaging tool or verify macOS behavior.

## #1742: verify a Linux installer on a clean test desktop

Follow [Prepare a Debian package](../website/src/content/docs/radish/docs/desktop.md#prepare-a-debian-package)
to produce and inspect the unsigned artifact without installing it first.
The package should contain `/opt/IDENTIFIER` and an application-menu entry,
not maintainer scripts. Repeat the check for each architecture you ship.

On a clean test system that matches the target, install only an artifact
you trust. Confirm the application-menu entry starts the app, its icon and
bundled providers work, and the system package manager removes the files
it installed. Record missing system dependencies instead of assuming
portable success. The cloud tests covered archive structure, hashes and
read-only inspection on fixtures, not a Linux desktop install or launch.
For the separate unsigned Windows MSI and macOS component package, follow
the platform-specific checks above.

## #1721: textured GPU draw through a live window

With the configured GPU provider and a matching desktop, run one:

```sh
carrot run packages/gpu/examples/windowed_cube.ct -- x11
carrot run packages/gpu/examples/windowed_cube.ct -- wayland
carrot run packages/gpu/examples/windowed_cube.ct -- win32
carrot run packages/gpu/examples/windowed_cube.ct -- cocoa
```

- [ ] The rotating cube shows all visible faces in the correct depth order
  and keeps its proportions after a wide or tall resize.
- [ ] Hide or minimize, then restore and move to another output. The cube
  should resume without stretching a prior frame.
- [ ] Press Escape and verify the host and surface close. Note the backend
  and any reported loss/error. This sample does not inject GPU device loss.

The offscreen `--capture cube.png` mode uses the same draw path without a
window or swapchain and is not evidence that the desktop checks passed.

## #1748: type beside the editor's numbered gutter

Run `carrot run packages/radish/examples/line_number_editor.ct` on your
desktop. Type and wrap a line, then select across the wrap and use your
input method for a composition. The gutter should number hard lines only.
Click and drag in the text body and confirm caret, selection, and IME
candidate placement stay inside the text body. Verify the numbers are not
announced as independently focusable controls by your screen reader.

## #1752: two-contact gestures on a touch-capable desktop

Run `carrot run packages/window/examples/native_touch_gestures.ct -- wayland`,
substituting `x11`, `win32` or `cocoa` for the desktop you are testing.
Place two fingers on the window, then pan, pinch and rotate. Check that the
reported center/pan use window pixels, separation starts at scale 1, and
rotation stays continuous across the half-turn angle. One finger does not
start a gesture; a third contact should not replace either active finger.
Lift one finger, switch focus, and verify an Ended or Cancelled event as
appropriate. An OS touchpad that does not send raw contacts may not work.

Headless tests feed synthetic points to the helper. They do not establish
whether each desktop reports physical contacts, or whether SDL and Radish
route them to applications.

## #1663: open the built-in text editing menu

Run `carrot run packages/radish/examples/editor_context_menu.ct` on your
desktop. Select part of the title and open the menu with secondary click,
the Menu key, or Shift+F10. Check that Escape and an outside click return
to the field without changing its selection. Move through the enabled
items with the arrow keys and activate Copy or Undo with Enter. Verify
the menu and its item names with the active screen reader.

Native menu Paste is not offered in this checkpoint. Check that the
normal paste shortcut still reads the current system clipboard. Only
the headless capture can use the in-memory Paste menu item.
