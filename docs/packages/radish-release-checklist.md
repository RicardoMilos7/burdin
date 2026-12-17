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
