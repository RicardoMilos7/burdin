# `console`

Small terminal helpers for command-line programs that do not need the full TUI library (issue #562). It ships with
the compiler: import it with `use console`; no `carrot.toml` entry is needed. The behavior and rule IDs are in
`spec/console.md`.

- **ANSI styles:** `Style` and `Color` render SGR sequences (`render`, `print`, `println`, `eprintln`). The `Auto` color
  choice honors `CLICOLOR_FORCE`, `NO_COLOR`, `CLICOLOR=0`, `TERM=dumb`, and whether the stream is a terminal, and
  Windows output enables virtual-terminal processing on the console handle.
- **Terminal facts:** `terminal_size`, `terminal_width`, `terminal_height`, and the three `*_is_terminal` checks.
- **Unicode width:** `width` measures terminal columns (wide CJK characters take two, combining marks and controls
  take none, and common emoji clusters take two); `truncate` cuts on glyph boundaries.
- **Progress:** `ProgressBar`, `Spinner`, and `MultiProgress` render deterministic lines, redraw in place on standard
  error, or redraw from a background task (`start` returns a `ProgressTask` joined on drop or by `stop`).
- **Prompts:** `confirm`, `input`, `input_with_default`, `password` (terminal echo off and restored), `select`, and
  `multi_select`.
- **Tables:** `Table` draws box-drawing tables with Unicode-width columns and left, right, or centered alignment.

## Usage

```carrot
use console.{Alignment, Color, ProgressBar, Style, Table, confirm}

fn main() {
    let mut table = Table.new()
    table.header(List<String>.from(["File".to_string(), "Lines".to_string()]))
    table.row(List<String>.from(["wide界.ct".to_string(), "120".to_string()]))
    table.align(1, Alignment.Right)
    Style.new().bold().fg(Color.Cyan).println(table.render())

    let bar = ProgressBar.new(4, "Compiling")
    bar.set_width(12)
    bar.inc(1)
    println("{}", bar.render())

    if confirm("Continue?", true).unwrap() {
        println("done")
    }
}
```

Progress lines redraw on standard error, so stdout stays clean for data. `ProgressBar.render`, `Spinner.render`,
`MultiProgress.render`, and `Table.render` return strings without touching a terminal, which is how the fixture tests
pin their exact output.

## Verification

- Source unit tests live in `src/tests.ct` and the doc comments run with `carrot test packages/console` and
  `carrot test --doc packages/console`.
- The built fixture program is `tests/driver/src/programs/console.txt`; its scripted prompt input and expected output
  are under `tests/console/` (`prompts.stdin`, `prompts.expected`, `selfcheck.expected`).
- `target/carrot_test_driver check_console` builds the fixture package, verifies its official lock entry, runs the
  selfcheck and scripted prompts, and runs the package's unit tests in debug and release on Linux, macOS, and Windows.

## Unicode data notice

The range tables in `src/width.ct` use the Unicode 17.0 General Category, East Asian Width, Default Ignorable Code
Point, and Extended Pictographic properties.

UNICODE LICENSE V3

COPYRIGHT AND PERMISSION NOTICE

Copyright © 1991-2026 Unicode, Inc.

NOTICE TO USER: Carefully read the following legal agreement. BY DOWNLOADING, INSTALLING, COPYING OR OTHERWISE USING
DATA FILES, AND/OR SOFTWARE, YOU UNEQUIVOCALLY ACCEPT, AND AGREE TO BE BOUND BY, ALL OF THE TERMS AND CONDITIONS OF
THIS AGREEMENT. IF YOU DO NOT AGREE, DO NOT DOWNLOAD, INSTALL, COPY, DISTRIBUTE OR USE THE DATA FILES OR SOFTWARE.

Permission is hereby granted, free of charge, to any person obtaining a copy of data files and any associated
documentation (the "Data Files") or software and any associated documentation (the "Software") to deal in the Data
Files or Software without restriction, including without limitation the rights to use, copy, modify, merge, publish,
distribute, and/or sell copies of the Data Files or Software, and to permit persons to whom the Data Files or Software
are furnished to do so, provided that either (a) this copyright and permission notice appear with all copies of the
Data Files or Software, or (b) this copyright and permission notice appear in associated Documentation.

THE DATA FILES AND SOFTWARE ARE PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT
LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT OF THIRD PARTY
RIGHTS.

IN NO EVENT SHALL THE COPYRIGHT HOLDER OR HOLDERS INCLUDED IN THIS NOTICE BE LIABLE FOR ANY CLAIM, OR ANY SPECIAL
INDIRECT OR CONSEQUENTIAL DAMAGES, OR ANY DAMAGES WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN
AN ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF OR IN CONNECTION WITH THE USE OR PERFORMANCE
OF THE DATA FILES OR SOFTWARE.

Except as contained in this notice, the name of a copyright holder shall not be used in advertising or otherwise to
promote the sale, use or other dealings in these Data Files or Software without prior written authorization of the
copyright holder.
