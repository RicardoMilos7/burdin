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
