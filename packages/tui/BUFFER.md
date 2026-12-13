# Screen buffers and styles

`Buffer.empty(area)` creates a rectangular grid filled with default-style spaces.
`Rect` coordinates are absolute and zero-based, so a buffer at `Rect.new(4, 2, 8, 3)`
starts at screen column 4 and row 2. Use `cell(x, y)` to inspect a cell within the
rectangle. `Cell.symbol()` returns a space for a blank and an empty string for a
wide symbol's continuation cell.

- `set_string(x, y, text, style)` writes into one row and clips to the buffer.
  `set_stringn` also limits the write to a number of terminal columns from `x`.
- `set_style(area, style)` patches the styles within the intersection and keeps
  any wide symbol it touches in one style.
- `clear(area)` restores default-style blanks in the intersection and clears any
  wide symbol it touches. `reset()` clears the entire buffer.
- `overlay(&other)` copies the intersection, including blanks. `merge(&other)`
  grows the destination to the union first. `resize(area)` preserves the
  overlapping screen cells and clears partial wide glyphs at a cropped edge.
- `plain()` joins the rows with newlines and preserves their spaces. It adds
  no line terminator after the last row.

`width(text)` uses the same column rules as the buffer. East Asian wide and
fullwidth characters occupy two columns, and East Asian ambiguous characters
occupy one. Combining marks stay with their base. Common emoji sequences such
as joined pictographs, flags, emoji skin tones, and keycaps occupy two columns.
A wide symbol must fit in full before it is drawn. Overwriting either of its
columns clears the old symbol. Raw control characters and unattached combining
marks are ignored. Draw separate multiline text rows with separate calls.
The width policy uses Unicode 17.0 character data. Exact visual alignment can
vary by terminal, especially for complex-script shaping and emoji presentation.

## Compose styles

`Style.new()` leaves the existing colors and modifiers intact. Chain `fg`, `bg`,
and helpers such as `bold` or `underlined` to set specific attributes.
`add_modifier` and `remove_modifier` apply an individual `Modifier`.
`Style.patch(other)` composes patches in order, so attributes specified by
`other` take precedence. `Color.Reset` selects a default color and
`Style.reset()` restores both colors and removes all modifiers.

`Color` supports the 16 ANSI colors, `Indexed(index)` for the terminal's
256-color palette, and `Rgb(red, green, blue)` for true color. Display depends
on the terminal's capabilities.

## Render a frame

Use `before.ansi()` for an initial frame and `before.diff(&after)` for the
next frame. A diff skips unchanged cells, uses one cursor move for each
contiguous changed run on a row, and changes style only as needed. A diff
expects the previous frame to be on screen and the terminal style to be at its
default, as left by either rendering method.

When the buffer rectangle changes, the diff redraws the new rectangle in full.
Clear the old viewport first when its bounds extend outside the new rectangle.

From the repository root, run the two-frame example in an ANSI terminal.

```sh
carrot run packages/tui/examples/diff.ct
```

## Verification

The source tests in `src/buffer.ct` and `src/style.ct` compare frame output
byte for byte and cover Unicode width, clipping, style composition, and wide
cell overwrites. Run them with `target/carrot_test_driver check_source_tests tui` from
the repository root. Add `--release` to run the optimized profile.

## Unicode data notice

The range tables in `src/buffer.ct` use the Unicode 17.0 General Category,
East Asian Width, Default Ignorable Code Point, and Extended Pictographic
properties.

UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2026 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY
DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING DATA FILES, AND/OR
SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE
TERMS AND CONDITIONS OF THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT
DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a
copy of data files and any associated documentation (the "Data Files") or
software and any associated documentation (the "Software") to deal in the
Data Files or Software without restriction, including without limitation
the rights to use, copy, modify, merge, publish, distribute, and/or sell
copies of the Data Files or Software, and to permit persons to whom the
Data Files or Software are furnished to do so, provided that either (a)
this copyright and permission notice appear with all copies of the Data
Files or Software, or (b) this copyright and permission notice appear in
associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY
KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF
MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF
THIRD PARTY RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE
BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL INDIRECT OR CONSEQUENTIAL DAMAGES,
OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS,
WHETHER IN AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION,
ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THE DATA
FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall
not be used in advertising or otherwise to promote the sale, use or other
dealings in these Data Files or Software without prior written
authorization of the copyright holder.

## Manual presentation and headless tests

Use [manual.ct](examples/manual.ct) when drawing and output happen in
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
