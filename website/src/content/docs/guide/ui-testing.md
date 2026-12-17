---
title: Test and capture Radish apps
description: Run headless GUI tests, regenerate real screenshots, and separate software tests from native GPU validation.
---

Radish's headless tests use Carrot code and the real software renderer. They do
not drive a browser or require a display server. A test can build a real app
model, send input to the retained tree, and assert on the next view and pixels.

## Run the examples and capture pipeline

From a Carrot source checkout that contains Radish:

```shell
carrot test packages/radish
carrot run tests/s3_ui/counter
carrot run tests/s3_ui/todo
carrot run tests/s3_ui/browser
carrot run tests/s3_ui/chart
carrot run website/native-examples/radish-capture.ct -- website/public/radish
```

The counter checks the message and update path, stable identity, and idle
frames. The task list saves and restores JSON in a temporary directory.
The file browser loads a temporary directory on a task. The chart checks pixels
and verifies that a repeated frame does not repaint its quads.

The last command runs the same renderer used by headless tests to create the
PNG files displayed on the [Radish page](../../radish/). It uses the bundled
deterministic font, not a system font or a browser simulation.

## Choose assertions by failure mode

- **Behavior:** send pointer and keyboard input to the real application
  `Program`; assert model state and the resulting tree. Advance the logical
  clock rather than using sleeps.
- **Semantics:** verify that controls have stable identity and useful accessible
  names. A passing headless accessibility-tree test does not replace a
  screen-reader check on a native desktop.
- **Visuals:** render with a fixed viewport, scale, and palette. Use
  `graphics.compare_images` with an explicit channel tolerance. Compare
  representative pixels when a full image isn't useful.
- **Baselines:** snapshot text for geometry, accessibility, or other structured
  information. Review a changed snapshot before accepting it; the test runner
  offers `--review` and `--bless`.

## Verify the native path separately

Headless software tests should pass without GPU drivers. Offscreen tests with a
software Vulkan or GL adapter exercise the GPU command path, but do not prove
that a physical device or native window can present. Check presentation, DPI
changes, IME, and system integration on Linux, macOS, and Windows separately.
