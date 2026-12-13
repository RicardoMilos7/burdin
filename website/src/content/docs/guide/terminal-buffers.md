---
title: Terminal buffers
description: Draw styled text and update changed terminal cells with the tui package.
---

Use the `tui` package's `Buffer` when you need to draw into terminal cells,
test a widget's output, or control how a frame reaches the terminal.
Create a buffer with `Buffer.empty(Rect.new(x, y, width, height))`.
Coordinates are zero-based, and each drawing call uses the screen coordinates
of the cell where it starts.

`set_string` clips a line to the buffer. Use `set_stringn` to impose a second
limit in terminal columns. For example, `界` occupies two columns, while
`e` with a combining acute accent occupies one. Use `tui.width` to measure
the same columns that the buffer uses. To assert what a widget drew, compare
`buffer.plain()` against the expected rows including spaces.

Start with `Style.new()` and chain `fg`, `bg`, or `bold` to set the
attributes you need. `Style.patch` lets more specific styles override
the attributes they set. Apply a style to an existing region with
`buffer.set_style(area, style)`.

```carrot
use tui.{Buffer, Color, Rect, Style}

fn main() {
    let area = Rect.new(0, 0, 6, 1)
    let mut before = Buffer.empty(area)
    let mut after = Buffer.empty(area)
    before.set_string(0, 0, "Busy", Style.new().fg(Color.Yellow))
    after.set_string(0, 0, "Done", Style.new().fg(Color.Green))
    print(before.ansi())
    print(before.diff(&after))
}
```

Print `before.ansi()` to draw the first frame and `before.diff(&after)` to
apply the next frame. The diff groups consecutive changes on each row.
Both operations leave the terminal style at its default. If the frame's
rectangle changes, the diff redraws the new rectangle. Clear the old
viewport first when it extends beyond the new rectangle.

Run the example in a terminal from a Carrot checkout.

```sh
carrot run packages/tui/examples/diff.ct
```

See the [diff example](https://github.com/RicardoMilos7/carrot/blob/main/packages/tui/examples/diff.ct)
and the [buffer and style reference](https://github.com/RicardoMilos7/carrot/blob/main/packages/tui/BUFFER.md).

## Combine surfaces

Call `buffer.overlay(&other)` to copy overlapping cells at their absolute
positions, including blanks. Use `merge(&other)` to grow the destination to
cover both rectangles. `resize(area)` keeps the common region and discards
partial wide glyphs at the new edges.

## Manual presentation and headless tests

Use this pattern when drawing and output happen in
different functions. Call `get_frame()` once per frame. It clears the pending
buffer and cursor request. `flush()` returns the pending ANSI string and can
be repeated until the write succeeds. Call `swap_buffers()` once after that
write. If the transport failed partway through, call `invalidate()` before
retrying. `flush_with(&mut backend)` handles both commit and recovery.
For an already rendered surface, `apply_buffer(&surface, cursor)` clips to
the viewport, commits the frame and returns ANSI. The cursor is optional.

After writing a glyph, call `set_diff_option(x, y, DiffOption.Skip)` to
leave that space to an external renderer. The next normal frame repaints
it. `Force` emits even an unchanged glyph. Either column of a wide glyph
sets the policy on both columns. Writing a replacement resets the policy.

`TestBackend.with_lines(["A", "B"], 8)` starts with two rows and retains
the last eight rows scrolled off the top. The default history limit is zero.
`insert_before(viewport, &entry)` scrolls the rows above an inline viewport.
Regional scrolling below the top edge never enters history. Inspect styled
cells with `buffer()` and `scrollback_row(index)` (oldest first).
`assert_buffer` compares glyphs and visible styles. `assert_buffer_lines`
and `assert_scrollback_lines` compare plain rows including trailing spaces.
Use `assert_cursor_position(Option.None)` to check a hidden cursor.

```carrot
use tui.{DiffOption, Position, Rect, Style, Terminal, TestBackend}

fn main(): Result<()> {
    let mut screen = TestBackend.with_lines(["A...", "idle"], 1)
    let mut terminal = Terminal.new(4, 2)
    let frame = terminal.get_frame()
    frame.buffer.set_string(0, 0, "X123", Style.new())
    frame.buffer.set_diff_option(0, 0, DiffOption.Skip)
    frame.buffer.set_string(0, 1, "busy", Style.new().bold())
    frame.set_cursor_position(Position.new(3, 1))
    terminal.flush_with(&mut screen)?
    screen.assert_buffer_lines(["A123", "busy"])?
    screen.assert_cursor_position(Option.Some(Position.new(3, 1)))?
    let entry = TestBackend.with_lines(["done"])
    screen.insert_before(Rect.new(0, 1, 4, 1), entry.buffer())
    screen.assert_scrollback_lines(["A123"])?
    println(screen.snapshot)
    Result.Ok(())
}
```
