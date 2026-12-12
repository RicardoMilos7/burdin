# Port a Ratatui screen to Burdin

Start by porting the render function. Run it against a fixed buffer, compare
the snapshot, then connect it to input. From the repository root, run
`burdin run packages/tui/examples/gallery.bd` for a noninteractive example.

| Ratatui | Burdin standalone `tui` |
| --- | --- |
| `Terminal::draw` and `Frame` | `Terminal.new(width, height)` and a callback taking `&mut Frame`. Plain `draw` returns the ANSI diff. |
| Crossterm or Termion backend | Use `draw_on` with a native `Session`. See [terminal setup](TERMINAL.md) for POSIX and Windows input and cleanup. |
| Custom backend or test backend | Pass a mutable `Backend` to `draw_with`. Inspect `TestBackend.snapshot` and `changes`. |
| `Layout`, `Constraint`, `Rect` | Split `frame.area()` with `Layout.vertical` or `Layout.horizontal`. Read the area again after resize. |
| `List` and `ListItem` | Build a `ListView` from a `List<Line>`. Burdin reserves the name `List` for the collection. |
| `StatefulWidget` | Keep `ListState` or `TableState` in the application and pass it by mutable reference on each draw. |
| Rendering by reference | Implement `WidgetRef` or `StatefulWidgetRef` and use the matching `render_widget_ref` or `render_stateful_widget_ref` method. |

By-value render calls consume non-copy widgets. Rebuild them from application
data each frame or borrow a reusable widget. Keep selection and scroll offsets
outside the callback. [The list example](examples/selectable_list.bd) shows
zero-based selection with `Option.Some(2)`.

## Optional artwork

[The gallery](examples/gallery.bd) puts both sizes side by side. The original
terminal drawings in [branding.bd](src/branding.bd) use the B and orange
from the [site placeholder](../../website/public/logo-placeholder.svg) and a
new robot mascot. They embed no external assets. Both widgets are copyable.
The logo uses 10 × 3 cells and the robot 7 × 4. Call `compact()` for 3 × 1
and 5 × 1 respectively. Smaller rectangles clip from the right and bottom.
`style(ink)` replaces the default bold orange. The gallery prints plain text
so its output stays readable in pipes.
