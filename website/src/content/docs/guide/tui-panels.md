---
title: Panels, tabs, and scrollbars
description: Compose terminal panels, tabs, shadows, and scrollbars.
---

Use a `Block` to surround content. `inner(area)`, accounting for borders and padding, gives the rectangle to use for its contents. Choose `BorderType` or supply a `BorderSet`; `merge_borders(true)` joins recognized box-drawing characters where adjacent blocks overlap. Titles can be styled `Line` values, aligned independently, and placed on the top or bottom border. Multiple titles share the available border space and are clipped when they do not fit.

```carrot
use tui.{Block, Buffer, Rect, Widget}

fn main() {
    let area = Rect.new(0, 0, 14, 3)
    let mut buffer = Buffer.empty(area)
    Block.bordered().title("Tasks").title_bottom("q: quit").render(area, &mut buffer)
    println(buffer.plain())
}
```

A `Shadow` draws on the exposed part of an offset rectangle, clipped to the buffer. Set its direction, offset, style, or shade; a block can draw it automatically with `shadow`. For a popup, draw a shadow, then `Clear`, then the popup. `render_with` accepts a callback for a custom shadow effect.

`Tabs` draws labels on a single row. Set the selected index, divider, left and right padding, and highlight style to suit the application. Tabs do not handle keyboard input; update the selected index in your event loop.

A `Scrollbar` can occupy any edge. Set a `ScrollbarState` with content length, viewport length, and position in matching units. Render it after the content and copy the rendered list or table offset into its position. Customize the track, thumb, and optional end caps with `ScrollbarSymbols` or the individual symbol and style methods. The default has no end caps; `ScrollbarSymbols.arrows(orientation)` supplies them. A zero content or viewport length draws nothing.

See the [panel example](https://github.com/RicardoMilos7/carrot/blob/main/packages/tui/examples/panels.ct) for a complete buffer rendering, and [terminal widgets](/guide/tui-widgets/) for selection and scrolling.
