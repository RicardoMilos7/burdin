# tui

Build terminal applications in Carrot with a Ratatui-style immediate-mode API.
The package includes the native console driver, a task-based event stream,
layout, styled text, widgets, charts and a headless renderer. It ships with the
compiler. Import the types you use from `tui`.

## Draw a screen

```carrot
use tui.{Block, Constraint, Frame, Layout, Line, Paragraph, Terminal}

fn main() {
    let mut term = Terminal.new(24, 4)
    let _ = term.draw(|frame: &mut Frame| {
        let rows = Layout.vertical([Constraint.Fill(1), Constraint.Length(1)]).split(frame.area())
        frame.render_widget(Paragraph.new("Ready").block(Block.bordered().title("Build")), rows[0])
        frame.render_widget(Line.raw("q to quit"), rows[1])
    })
    println(term.current_buffer().plain())
}
```

```text
┌Build─────────────────┐
│Ready                 │
└──────────────────────┘
q to quit
```

Start with [the counter](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/counter.ct) for a live application.
Run `carrot run packages/tui/examples/counter.ct` from the repository root in an
interactive terminal. Press `+` or `-` to change the value and `q` to quit.
The application creates one session and one terminal, then redraws on each event.
The frame starts blank every time. Keep application state outside the drawing
closure and render the whole view. Only changed runs are sent to the terminal.

## Choose a drawing target

| Call | Use it for |
| --- | --- |
| `term.draw_on(events.session(), ui)?` | Read the terminal size, draw, and write the changes |
| `term.draw(ui)` | Get ANSI output for your own transport |
| `term.try_draw(ui)` | Return an error from a drawing closure and discard a partial frame |
| `term.draw_with(&mut backend, ui)?` | Implement `Backend` or use `TestBackend` to capture snapshots and deltas |
| `term.current_buffer().plain()` | Inspect the completed screen including trailing spaces |

Use `Terminal.with_viewport(width, height, Viewport.Fixed(rect))` to reserve a
rectangle, or `Viewport.Inline(rows)` to anchor a status area to the bottom.
For a main-screen status line, open `Session.open_inline()` and write the ANSI
returned by `term.insert_before(height, render)` to add log rows above the view.
An external writer can invalidate the display. Call `term.invalidate()` to
force a full repaint. To show a hardware cursor, call
`frame.set_cursor_position(Position.new(x, y))` each frame.

## Arrange and style widgets

`Layout.horizontal([...])` creates columns. `Layout.vertical([...])` creates rows.
Use `Length` for fixed controls, `Min` for a lower bound, `Percentage` or
`Ratio` for a fraction of the available axis, `Max` to cap a track, and
`Fill(weight)` to divide the remaining space. Apply `margin`, `margins`,
`spacing` and `flex` before `split`. Nest splits to build a grid. Use `split_with_spacers` to paint the gaps too. For a runtime
list of constraints use `Layout.new(direction, rules.as_slice())`.
Coordinates count terminal columns and rows, starting at zero. Rectangles
exclude their right and bottom edges.

- [Terminal sessions and events](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/TERMINAL.md) covers raw mode, task messages, ticks, resize, key, mouse, focus and paste events.
- [Buffers and styles](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/BUFFER.md) explains Unicode width, color, modifiers and ANSI deltas.
- [Text and widgets](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/WIDGETS.md) covers panels, wrapping, lists, tables and scrollbars.
- [Navigation](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/NAVIGATION.md) covers selection, scrolling and highlighting.
- [Charts, canvas and calendars](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/CHARTS.md) covers progress, datasets, drawing primitives and dates.

## Examples

Run any example with `carrot run packages/tui/examples/<name>.ct`. The first
four need a terminal. The others also work with redirected output.

| Example | What to look for |
| --- | --- |
| [counter](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/counter.ct) | Application messages, timer, keyboard and automatic resize |
| [events](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/events.ct) | Inspect decoded input and viewport changes |
| [inline](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/inline.ct) | Main-screen status and log insertion |
| [explorer](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/explorer.ct) | Reuse a list across frames and navigate with the keyboard or mouse wheel |
| [dashboard](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/dashboard.ct) | Nested layout, selected list and status panel |
| [custom](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/custom.ct) | Implement the `Widget` interface |
| [popup](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/popup.ct) | Reuse a borrowed label, dim a shadow, clear the background and paint an overlay |
| [rich_text](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/rich_text.ct) | Span styles, wide characters and alignment |
| [selectable_list](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/selectable_list.ct) | Keep the current selection on screen |
| [table_scrollbar](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/table_scrollbar.ct) | A table with a scroll indicator |
| [navigation](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/navigation.ct) | Navigate a table and highlight a cell |
| [progress](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/progress.ct) | Gauges, bars and a sparkline |
| [grouped](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/grouped.ct) | Bar groups and missing samples |
| [plots](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/plots.ct) | Compare datasets and draw a Braille canvas |
| [world](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/world.ct) | Draw a coastline and layer a labeled point over it |
| [month](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/month.ct) | Highlight a date in a calendar |
| [diff](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/diff.ct) | Write two ANSI frames directly |
| [testing](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/testing.ct) | Assert the screen and suppress unchanged output |
| [manual](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/manual.ct) | Preserve external cells and assert cursor and scrollback |
| [layout](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/layout.ct) | Overlap panels and reuse a [cached layout](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/LAYOUT.md) |
| [operations](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/operations.ct) | Query [backend capabilities](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/OPERATIONS.md) |
| [styles](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/styles.ct) | Apply a [palette](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/STYLE.md) across widgets |
| [panels](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/panels.ct) | Customize titles, tabs and scrollbars |
| [responsive](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/responsive.ct) | Fit multiline content to the available width |
| [adaptive_charts](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/adaptive_charts.ct) | Show a legend when it fits |
| [maps](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/maps.ct) | Compare [map detail levels](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/MAPS.md) |
| [agenda](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/agenda.ct) | Style calendar events |
| [gallery](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/gallery.ct) | Preview Carrot branding |

## Coming from Ratatui

See the [migration guide](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/MIGRATION.md) for API mappings and design differences.

`ListView` leaves the name `List` available for Carrot collections. A row holds
styled `Line` values. A `Cell` is one screen cell. Use `render_stateful_widget`
with `&mut state` for widgets with a persistent selection. Use
`render_widget_ref` for borrowed components that implement `WidgetRef`.
The native backend uses POSIX terminal operations or the Windows console.
The integer layout algorithm and the supported widget options are described
in [the specification](https://github.com/RicardoMilos7/burdin/blob/main/spec/tui.md). Rust backend adapters and Ratatui
branding assets are outside this package.

Run `target/carrot_test_driver check_tui` for both test profiles, public examples, the
screen fixture, ANSI checks, official package resolution and Unix PTY checks.
