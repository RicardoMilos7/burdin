# Console helpers (`console`)

The `console` official package (stage 3, issue #562; `packages/console`) provides small terminal helpers for
command-line programs without the full `tui` package. It is written in Carrot using the standard streams, the
operating system's terminal size and termios/console mode calls, and `std.task` for background redraws. The public
surface is documented in `docs/packages/console.md`; the user guide is `packages/console/README.md`.

The rules below are CON1-CON8. Usage errors from prompts are values (`PromptError`), not compiler diagnostics, so they
have no error-code registry entry.

## CON1. Package and entry points

`use console` loads the package; official packages need no `carrot.toml` entry. The modules and their public items are:

| Module | Items |
| --- | --- |
| `style` | `Color`, `ColorChoice`, `Style`, `color_enabled` |
| `terminal` | `TerminalSize`, `terminal_size`, `terminal_width`, `terminal_height`, `stdin_is_terminal`, `stdout_is_terminal`, `stderr_is_terminal`, `enable_virtual_terminal` |
| `width` | `width`, `truncate` |
| `progress` | `ProgressBar`, `Spinner`, `MultiProgress`, `ProgressTask` |
| `prompt` | `PromptError`, `confirm`, `input`, `input_with_default`, `password`, `select`, `multi_select` |
| `table` | `Alignment`, `Table` |

The package root re-exports every item above. Styles and `width` are pure values; `terminal` reads the process
environment, standard streams, and the console; `progress` writes redraws to standard error; prompts read standard
input and write to standard output.

## CON2. Unicode width and truncation

`width(text)` counts terminal columns. ASCII printable characters take one column. Unicode 17.0 East Asian wide and
fullwidth ranges take two columns; combining marks, zero-width characters, control characters, and unattached
zero-width scalars take none. Emoji rules match `tui`'s buffer: an emoji joiner (`U+200D`) joins two pictographic
base characters into one two-column cluster, two regional indicators form one two-column flag, and variation selector
`U+FE0F` or keycap `U+20E3` makes a pictographic base two columns. Skin-tone modifiers attach to a pictographic base
without adding columns. Ranges are sorted and disjoint and are searched by binary search.

`truncate(text, max_width)` scans whole clusters and appends a cluster only when the accumulated width plus the
cluster's width is at most `max_width`. A wide glyph that would cross the limit is omitted whole, never split.

## CON3. Styles, colors, and policy

`Style` is a `Copy` value built by chaining `fg`, `bg`, and modifier methods (`bold`, `dim`, `italic`, `underline`,
`blink`, `reverse`, `hidden`, `strikethrough`). `Style.render(text)` always wraps non-empty styles in ANSI SGR
sequences (`ESC[` + codes separated by `;` + `m` + text + `ESC[0m`) and returns an empty-style value unchanged. Codes
are emitted in the order attributes, foreground, background. Named colors use SGR 30-37/40-47 and bright variants
90-97/100-107, `Reset` uses 39/49, `Indexed(n)` uses `38;5;n` / `48;5;n`, and `Rgb(r, g, b)` uses
`38;2;r;g;b` / `48;2;r;g;b`.

`color_enabled(choice)` decides whether `Auto` output is colored:

1. `Always` is true and `Never` is false.
2. `Auto` is true when `CLICOLOR_FORCE` is set, non-empty, and not `"0"` (this also overrides `NO_COLOR`).
3. Otherwise `Auto` is false when `NO_COLOR` is set and non-empty, `CLICOLOR` is `"0"`, or `TERM` is `"dumb"`.
4. Otherwise `Auto` follows whether the stream is a terminal (`stdout` for `color_enabled`, `Style.paint`, `print`,
   and `println`; `stderr` for `eprintln`).

`Style.print`, `println`, and `eprintln` call `enable_virtual_terminal` before writing. On Windows this enables
`ENABLE_VIRTUAL_TERMINAL_PROCESSING` on the `STD_OUTPUT_HANDLE` console mode when the handle is a console and returns
whether the handle is ready; on Unix it is always true.

## CON4. Terminal facts

`stdin_is_terminal`, `stdout_is_terminal`, and `stderr_is_terminal` report whether the corresponding standard stream
is a terminal (`std.io`'s `is_terminal`). `terminal_size()` reads the viewport: on Unix `TIOCGWINSZ` of standard
output, on Windows `GetConsoleScreenBufferInfo` of the output handle. When the viewport cannot be read (a pipe or
file), it uses positive `COLUMNS` and `LINES` environment values, and otherwise falls back to 80 by 24.
`terminal_width` and `terminal_height` are the corresponding fields.

## CON5. Progress bars, spinners, and task redraws

`ProgressBar.new(total, label)` creates shared state (clones share it) with position zero and a 24-cell default
track. `set_position` and `inc` clamp to `total`; `position` reads the current value; `set_message` replaces the
label; `set_width` sets the track width (zero is treated as one in rendering). `render` returns one deterministic line
without terminal controls:

`label [████░░░░] 100% position/total`

The filled cell count is `floor(position * width / total)` (the full track when `total` is zero), the rest are `░`, and
the percentage is `floor(position * 100 / total)` rounded down and right-aligned in three columns. `finish` sets the
position to the total and writes the 100% line on standard error with a trailing newline.

`Spinner.new(label)` starts on the first of ten braille frames (`⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏`); `tick` advances cyclically and `render`
returns `frame label`. `MultiProgress` holds bars in insertion order; `render` joins their rendered lines with `\n`.

`draw` on any of the three clears and redraws in place on standard error: each line begins with carriage return and
`ESC[2K`; `MultiProgress` moves up over the previous number of lines with `ESC[nF` and shrinks tracks to fit narrow
terminals. `clear` erases the drawn content; `MultiProgress.finish` writes all lines with trailing newlines.

`start(interval)` spawns a `std.task` task that redraws every interval (clamped to at least 1 ms; `Spinner` also ticks)
and returns a `ProgressTask`. `ProgressTask.stop` stores an atomic stop flag and joins the task; calling it twice is
harmless, and dropping the handle also stops and joins the task. Clones are safe to mutate from the main task while
the background task redraws because both share a `Shared<Mutex<...>>`.

## CON6. Interactive prompts

All prompts print their question to standard output, flush standard output, and read one line from standard input using
`read_line` (line terminators are removed). EOF returns `PromptError.EndOfInput`, an I/O failure returns
`PromptError.Io`, and an unparseable or invalid answer returns `InvalidAnswer`, `OutOfRange`, or `EmptyChoices`.

- `confirm(question, default)` prints `question [Y/n]` or `question [y/N]`, reads a line, and accepts empty as
  `default`. It accepts `y`, `yes`, `true`, `1` (case-insensitive) as true and `n`, `no`, `false`, `0` as false.
- `input(question)` prints `question: ` and returns the trimmed line. `input_with_default(question, default)` prints
  `question [default]: ` and returns `default` on an empty line, else the trimmed line.
- `password(question)` prints `question: `. When standard input is a terminal, echo is disabled while reading: on
  Unix `termios` `ECHO` is cleared on file descriptor 0 (Linux and Darwin layouts), and on Windows
  `ENABLE_ECHO_INPUT` is cleared on `STD_INPUT_HANDLE`. The saved mode is restored before returning, including after
  an input error. A newline is printed after the hidden input. A non-terminal standard input is read normally.
- `select(question, options)` prints the numbered options (one-based), prompts `> `, and returns the zero-based index of
  the chosen number in `1..=options.len()`. `multi_select` reads comma-separated numbers, ignores empty fields, rejects
  out-of-range choices, returns zero-based indices in input order, and drops duplicates. An empty option list is
  `PromptError.EmptyChoices`; an empty multi-select line selects nothing.

## CON7. Tables

`Table.new()` starts empty. `header(columns)` sets the header row, `row(cells)` appends a body row (short rows are
padded with empty cells), and `align(column, alignment)` sets `Left`, `Right`, or `Center` for a zero-based column
(default `Left`). `render` returns empty for a table with no columns. Otherwise it computes every column width as the
maximum `width` of its header and cell text, draws box borders (`┌┬┐`, `├┼┤`, `└┴┘`, `│─`), pads each cell with one
space on each side, and joins the lines with `\n` with no trailing newline. The header is separated from the body by a
middle border when both exist. Center alignment puts the smaller half of the padding on the left.

## Verification

- Source unit tests are in `packages/console/src/tests.ct`; doc examples are on every public item. Run
  `carrot test packages/console` and `carrot test --doc packages/console` in debug and release.
- The fixture program is `tests/driver/src/programs/console.txt`. Fixtures under `tests/console/` pin the scripted
  prompt interaction (`prompts.stdin`, `prompts.expected`) and the deterministic selfcheck summary
  (`selfcheck.expected`).
- `target/carrot_test_driver check_console` runs the package tests in debug and release, builds the fixture app,
  checks its `carrot.lock` pins `console` as official, and compares both fixture outputs. CI runs it on Linux, macOS,
  and Windows, alongside `check_source_tests` and `check_package_docs`.
