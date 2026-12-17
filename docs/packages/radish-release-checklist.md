# Radish release checklist

Radish is the desktop UI framework built in Carrot and imported as `radish`.
This checklist separates implementation from evidence needed for a release
announcement. Passing a headless test does not certify a desktop host.

| Area | Evidence to record before announcing |
| --- | --- |
| Model, layout, and events | Counter and data views use the same typed update path as the desktop runner. Headless checks cover keys, focus, clipping, direction and nested layout. |
| Widgets and editing | Examples run with keyboard and synthetic pointer input. Large lists and tables retain only visible rows. Selection and caret offsets operate on grapheme boundaries, including mixed-direction text. |
| Software rendering | Deterministic screenshot generation and tolerance-based fixture comparison use the same rendering code. Verify that idle and localized edits avoid repainting unrelated pixels. |
| GPU | Required Linux software-adapter checks compile shaders, run compute and compare pixels. Native presentation, resize, minimize/resume, and recovery are exercised separately. |
| Desktop hosts | Record end-to-end Windows, macOS and Linux results for scale changes, input and IME, multiple windows, clipboard and system-menu behavior. |
| Accessibility | Verify the semantic tree headlessly, then test a screen-reader session and focus/activation on each desktop target. |
| Docs | The Radish website has checked example links, real framework images, migration notes, and native-provider instructions. The published page distinguishes headless captures from native window tests. |
| Announce | Once the above is verified, add a Carrot news entry linking to the Radish site, documentation, examples, and known platform limitations. |

The branch is not production-ready or released just because a GPU test can run
on a software adapter. A release announcement should say which targets were
verified, including whether the GPU or a software adapter presented each test.

## Run the release checks

Headless (Linux, macOS and Windows): run
`carrot test packages/radish` and `python tests/check_radish_examples.py`
from a checkout with the compiler built at `target/ci/carrot`; set `CARROT`
to use a different compiler. The example check executes the counter, todo
list, form, file browser and chart, runs the multi-window example's
headless interaction test, and builds the native executables without opening
a window. An X11 CI run with Vulkan software drivers additionally goes
through the application runner and requires `gpu-surface`, not readback.

For each desktop target, record the OS and architecture, graphics driver and
adapter, SDL3 version, scale, presentation mode, and which of these checks ran:

1. Run the [stripped first-frame probe](../../spec/ui-platform.md#first-frame-probe)
   with `--enforce-budgets` on a real desktop. Run on a physical GPU before
   making a hardware performance claim. Record the first launch, median and
   p95 across 20 independent process launches; do not call the first launch
   cold unless the caches were controlled.
2. Open two windows on monitors with different scales, resize and minimize
   each, then restore and close them in opposite orders. Check that focus
   and input remain in the active window and the restored frame redraws.
3. Exercise an IME with preedit, commit and cancel, and edit text containing
   Latin, Arabic and emoji. Copy and paste through native clipboard, then
   open a file from the menu and by dragging it into the window.
4. Use a platform screen reader to focus and activate a menu item, navigate a
   table or tree with the keyboard, edit an accessible field, and confirm a
   live status message is announced. Repeat in high contrast and with
   reduced motion enabled.

Record each target's result separately. Use **not run** for a missing platform
or provider, rather than marking it passed based on a cross-build.

### Record desktop evidence so it can be repeated

Start with the commit and the intended release artifact. Use a regular user
account, start the staged application from outside the checkout, and keep
the normal desktop compositor and input services enabled. If you override
the window driver or renderer, record exactly what changed. Keep SDL's
dummy driver and software-adapter runs as separate evidence.

| Host | Distinct desktop evidence |
| --- | --- |
| Linux X11 | Start inside an X11 session; record the SDL driver, compositor and Vulkan adapter. Check direct presentation separately from readback. |
| Linux Wayland | Start in a Wayland session and verify the app is not using Xwayland. Check scale changes, text input, chooser and clipboard independently of X11. |
| macOS | Launch the staged app bundle from Finder. Record Apple silicon or Intel, the Metal adapter, VoiceOver version, and the change between built-in and external display scales when available. |
| Windows | Launch the staged executable from Explorer. Record device and adapter type, DPI configuration, Windows build, and screen reader. Verify keyboard/system menu behavior and restore after minimize. |

Run the same workflow on each available host:

1. In the multi-window example, move focus between windows, trigger both
   independent timers, then close one while its timer is pending. The
   remaining window keeps running and receives only its own reply.
2. In the unsaved note example, type and request close with the OS control.
   Keep editing once, then request close again. Confirm that only an
   intentional discard closes the window.
3. In the navigation example, edit a packet, open its preview, and go Back.
   The draft and focus on the preview button return. In an application
   that combines navigation with menus or an active IME composition,
   verify that the normal input handling takes priority over the shortcut.
4. Run the native first-frame probe and record its presentation mode.
   Then use the persistent GPU window example to check redraw after
   minimize and restore. A first-frame result of `gpu-readback` is not
   proof of direct presentation.

For a failure, record just the commit, host details, exact command or input
sequence, and expected versus actual result. Do not publish screenshots or
logs containing private data. A software-adapter reproduction is useful
but does not replace the failed hardware check.

## First-wave feature evidence

This is evidence for the current development branch, not a claim of parity
with another framework. Keep cross-builds, software GPU runs and physical
desktop tests recorded separately.

| Workflow | Verified on this branch | Still required for release |
| --- | --- | --- |
| Compose and edit a desktop view | Real headless keyboard, pointer and model tests for typed date fields, spin boxes, notices, command search and anchored popovers. | Larger app integration, real desktop IME and screen-reader sessions. |
| Run a full-stack app | Harvest Sync drives the actual Radish model through a typed background effect, HTTP/JSON and SQLite; data survives a server restart. | Remote services still need their own authentication, authorization, deployment and data operations. |
| Distribute a bundle | Offline staging and tamper checks cover six Linux, macOS and Windows target layouts. A staged Linux app resolved real assets with a clean environment and launched with software and Vulkan readback. | Launch each platform's real release bundle on its target. Signing, notarization, installers and automatic updates are separate work. |
| Draw and present | Linux software rendering and Vulkan/GL pixel checks exercise the rendering paths. Vulkan readback with an SDL dummy host is verified separately. | A Linux native window with direct presentation and physical Linux, macOS and Windows GPU coverage. |
| Support assistive technology | Semantic roles, actions, focus restoration and the AccessKit bridge have regression coverage. | Check VoiceOver, a Windows screen reader and AT-SPI on real desktops. |

The folder picker, palette, navigation and preferences examples type-check
for Windows x64 MSVC, macOS arm64 and Linux arm64. The folder picker and
preferences also emit verified LLVM IR and target app objects on all three.
The native bridge and SDL header test compile to separate objects; the
Windows C check uses MinGW headers, not the MSVC SDK. The calendar and
Harvest Sync examples have also been type-checked for those architectures.
None of those cross-checks links or runs the app, opens a native host, or
verifies the target's drivers and file chooser.

Run the examples and offline fixtures with
`python tests/check_radish_examples.py`. It builds actual
desktop binaries; only the headless tests and loopback backend run without a
display. See the [bundle guide](../../website/src/content/docs/radish/docs/desktop.md)
for the difference between a staged unsigned tree and a distributable build.
