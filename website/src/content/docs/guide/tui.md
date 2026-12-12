---
title: Build a terminal application
description: Compose a screen with tui, update it from events, and test the rendered output.
---

The official `tui` package lets you draw a terminal screen from application
state. It uses a Ratatui-style draw loop. You describe the complete screen
on each draw, and the renderer sends only changed cells to the terminal.

## Start with a snapshot

This example runs in a terminal, a pipe, or a test. It reserves one row for
the footer and gives the rest to a titled paragraph.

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

Use `Layout.horizontal` to split a row into columns. Apply `margin(1)` to
inset the layout and `spacing(1)` for a gap between neighbors. `Length`
reserves a fixed number of cells. `Percentage` and `Ratio` request a share of
the available space. `Min` and `Max` bound a region. `Fill` divides the
remainder by weight, so fills of 1 and 2 give the second pane about twice
as much space as the first. Use `split_with_spacers` to get both the regions and their gaps. Set `flex(Flex.Center)` to center fixed controls.

## Handle input

Run this example in a terminal. Each press of Enter increments a counter.
Press Escape or q to exit. The session owns raw mode and restores the
console when it goes out of scope.

```carrot
use tui.{Event, Events, Frame, Input, KeyCode, Line, Session, Terminal}

fn main(): Result<()> {
    let events = Events<i32>.start(Session.open()?, Option.None)
    let mut term = Terminal.new(0, 0)
    let mut count = 0
    loop {
        term.draw_on(events.session(), |frame: &mut Frame| {
            let area = frame.area()
            frame.render_widget(Line.raw(format("Count {count}  [Enter] add  [q] quit")), area)
        })?
        let event = events.next() orelse break
        match event {
            Event.Input(Input.Key(key)) => match key.code {
                KeyCode.Enter => { count += 1 }
                KeyCode.Escape => break,
                KeyCode.Char('q') => break,
                _ => {}
            }
            Event.InputError(_) => break,
            _ => {}
        }
    }
    events.shutdown()
    Result.Ok(())
}
```

The event stream also carries changes in viewport size. Each call to
`draw_on` reads the new dimensions before running the drawing closure.
See [terminal input and events](/guide/tui-terminal/) for ticks, worker
messages and mouse input. The [counter example](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/counter.ct)
redraws on keyboard input, timer ticks and messages from a worker. Try the
[interactive explorer](https://github.com/RicardoMilos7/burdin/blob/main/packages/tui/examples/explorer.ct)
to navigate a reusable list with arrow keys or a mouse wheel.

## Choose a viewport

Use `Terminal.new` for the whole screen. To keep the main screen visible,
pair `Session.open_inline()` with `Terminal.with_viewport(0, 0, Viewport.Inline(1))`.
This reserves the last row for status. Write the string returned by
`insert_before` to add log entries above it. Use `Viewport.Fixed(rect)`
to confine drawing to a specific rectangle.

## Verify a screen without a terminal

```carrot
use tui.{Block, Frame, Paragraph, Terminal, TestBackend}

fn ui(frame: &mut Frame) {
    let area = frame.area()
    frame.render_widget(Paragraph.new("Ready").block(Block.bordered().title_bottom("v1")), area)
}

fn main(): Result<()> {
    let mut backend = TestBackend.new(12, 3)
    let mut terminal = Terminal.new(0, 0)
    terminal.draw_with(&mut backend, ui)?
    assert_eq(backend.snapshot.as_str(), "┌──────────┐\n│Ready     │\n└v1────────┘")
    terminal.draw_with(&mut backend, ui)?
    assert_eq(backend.changes.len(), 0)
    println(backend.snapshot)
    Result.Ok(())
}
```

A custom `Backend` supplies dimensions and receives the completed buffer,
ANSI changes and optional cursor. Use `try_draw` for a fallible render
function. An error leaves the last completed frame intact.

Continue with [buffers and styles](/guide/terminal-buffers/),
[text and widgets](/guide/tui-widgets/) or [charts and calendars](/guide/tui-charts/).
The [examples directory](https://github.com/RicardoMilos7/burdin/tree/main/packages/tui/examples)
has runnable programs for each topic.

## Explore the library

- [Port a Ratatui application](/guide/tui-migration/) and compare widget names.
- [Arrange panels](/guide/tui-layout/) with overlap and cached splits.
- [Style borders, tabs and scrollbars](/guide/tui-panels/) for a shared theme.
- [Share colors and styles](/guide/tui-styles/) across text and widgets.
- [Check terminal capabilities](/guide/tui-operations/) before scrolling or querying the cursor.
- [Draw custom shapes and calendars](/guide/tui-maps/) with application data.
