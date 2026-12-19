# Radish sprite editor
A local, single-layer pixel editor example. The document is always 32×32 RGBA pixels.
Its state, undo history, and PNG handling live in `src/sprite.ct`; the app and
custom canvas live in `src/main.ct`. It doesn't add a dependency to Radish.

From the repo root, with the checkout's official packages available:

```sh
carrot run --offline packages/radish/examples/sprite-editor
carrot test --offline packages/radish/examples/sprite-editor
```

- Pick a color, or switch to **Eraser**. Click and drag on the canvas. A whole
  stroke is one undo operation, even when it crosses many pixels.
- Zoom in integer steps and pan with the direction buttons. Center resets the
  view, not the document. The canvas draws square pixels without smoothing.
- Enter a local `.png` path and choose **Import PNG** or **Export PNG**.
  Import accepts a 32×32 PNG up to 1 MiB. Export uses a new file rather than
  overwriting an existing one. Neither operation runs until you ask for it.

## Regenerate the screenshots

The capture commands paint the same Radish view without opening a desktop
window. They do not capture another application or launch a browser.

```sh
carrot run --offline packages/radish/examples/sprite-editor -- --capture /tmp/sprite-editor.png
carrot run --offline packages/radish/examples/sprite-editor -- --capture-detail /tmp/sprite-editor-detail.png
```

Tests cover interpolation, erase, one undo per stroke, bounded history, exact
RGBA PNG round trips, and headless pointer routing. Real desktop input and
presentation should still be exercised on each supported platform.
