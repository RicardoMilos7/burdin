# `console`

Small terminal helpers for command-line programs that do not need the full TUI library: ANSI styles and
color policy, terminal size and tty detection, Unicode width, progress bars, spinners, multi-bar displays,
interactive prompts, and box-drawing tables (issue #562; `spec/console.md`).

Version `0.1.0`. Use it with `use console`; it is an official package, so `carrot.toml` needs no entry for it.
The package guide is [`packages/console/README.md`](../../packages/console/README.md).

## Requirements

Nothing beyond the compiler. ANSI styles are plain escape sequences; on Windows `Style` output enables virtual
terminal processing on the console output handle. Progress output and prompt input use the standard streams.

## Worked example

```carrot
use console.{Alignment, ProgressBar, Style, Table, Color}

fn main() {
    let mut table = Table.new()
    table.header(List<String>.from(["Name".to_string(), "Size".to_string()]))
    table.row(List<String>.from(["wide界".to_string(), "12".to_string()]))
    table.align(1, Alignment.Right)
    Style.new().bold().fg(Color.Cyan).println(table.render())
    let bar = ProgressBar.new(4, "jobs")
    bar.set_width(12)
    bar.inc(2)
    println("{}", bar.render())
}
```

## Surface

Every public item and public method, in source order. Names are shown as `carrot doc` shows them: an item is
`module.Name`, and the package root re-exports the types and functions (`use console.{Table, Style}`). Each
row's summary is the first sentence of the item's doc comment; the full text and the examples are on the
generated site.

| Item | Signature | Summary |
| --- | --- | --- |
| `progress.ProgressBar` | `struct ProgressBar` | A single-line progress bar. |
| `progress.ProgressBar.new` | `fn new(total: u64, label: str): ProgressBar` | A bar for `total` units labelled `label`, with a 24-cell track. |
| `progress.ProgressBar.clone` | `fn clone(&self): ProgressBar` | Another handle to the same bar. |
| `progress.ProgressBar.set_position` | `fn set_position(&self, position: u64)` | Sets the filled position, clamped to the total. |
| `progress.ProgressBar.inc` | `fn inc(&self, amount: u64)` | Advances the position by `amount`, clamped to the total. |
| `progress.ProgressBar.position` | `fn position(&self): u64` | The current position. |
| `progress.ProgressBar.set_message` | `fn set_message(&self, label: str)` | Replaces the label shown before the track. |
| `progress.ProgressBar.set_width` | `fn set_width(&self, cells: usize)` | Sets the width of the bar's track in cells. |
| `progress.ProgressBar.render` | `fn render(&self): String` | Renders the bar on one line, with no newline or terminal control codes: |
| `progress.ProgressBar.draw` | `fn draw(&self)` | Clears and redraws the bar in place on standard error, leaving the cursor at the end of the line. |
| `progress.ProgressBar.clear` | `fn clear(&self)` | Erases the bar from standard error. |
| `progress.ProgressBar.finish` | `fn finish(&self)` | Sets the bar to its total, draws it, and ends the line so later output starts below it. |
| `progress.ProgressBar.start` | `fn start(&self, interval: Duration): ProgressTask` | Starts a task that redraws the bar every `interval` (at least 1 ms). |
| `progress.ProgressTask` | `struct ProgressTask` | The handle of a background redraw task started by `ProgressBar.start`, `Spinner.start`, or `MultiProgress.start`. |
| `progress.ProgressTask.stop` | `fn stop(&mut self)` | Stops the redraw loop and waits for the task to finish. |
| `progress.Spinner` | `struct Spinner` | A one-line spinner that cycles through braille frames. |
| `progress.Spinner.new` | `fn new(label: str): Spinner` | A spinner labelled `label` with ten braille frames. |
| `progress.Spinner.clone` | `fn clone(&self): Spinner` | Another handle to the same spinner. |
| `progress.Spinner.tick` | `fn tick(&self)` | Advances to the next frame. |
| `progress.Spinner.set_message` | `fn set_message(&self, label: str)` | Replaces the label shown after the frame. |
| `progress.Spinner.render` | `fn render(&self): String` | Renders the current frame and label. |
| `progress.Spinner.draw` | `fn draw(&self)` | Clears and redraws the spinner in place on standard error. |
| `progress.Spinner.clear` | `fn clear(&self)` | Erases the spinner from standard error. |
| `progress.Spinner.finish` | `fn finish(&self)` | Draws the spinner and ends the line. |
| `progress.Spinner.start` | `fn start(&self, interval: Duration): ProgressTask` | Starts a task that ticks and redraws the spinner every `interval` (at least 1 ms). |
| `progress.MultiProgress` | `struct MultiProgress` | A group of progress bars drawn as consecutive lines above the prompt, redrawn together. |
| `progress.MultiProgress.new` | `fn new(): MultiProgress` | An empty group of bars. |
| `progress.MultiProgress.clone` | `fn clone(&self): MultiProgress` | Another handle to the same group. |
| `progress.MultiProgress.add` | `fn add(&self, bar: ProgressBar)` | Adds a bar at the bottom of the group. |
| `progress.MultiProgress.render` | `fn render(&self): String` | Renders every bar on its own line, joined by `\n`, with no cursor control codes. |
| `progress.MultiProgress.draw` | `fn draw(&self)` | Redraws all bars in place on standard error, moving up over the lines drawn the previous time. |
| `progress.MultiProgress.clear` | `fn clear(&self)` | Erases all lines the group has drawn from standard error. |
| `progress.MultiProgress.finish` | `fn finish(&self)` | Ends every line with a newline so later output appears below the group. |
| `progress.MultiProgress.start` | `fn start(&self, interval: Duration): ProgressTask` | Starts a task that redraws the whole group every `interval` (at least 1 ms). |
| `prompt.PromptError` | `error enum PromptError : Clone, Eq, Debug` | A prompt could not read an answer or the answer was not valid. |
| `prompt.confirm` | `fn confirm(question: str, default: bool): Result<bool, PromptError>` | Asks a yes/no question and reads one line. |
| `prompt.input` | `fn input(question: str): Result<String, PromptError>` | Prints `question`, reads a line, and returns it with surrounding white space trimmed. |
| `prompt.input_with_default` | `fn input_with_default(question: str, default: str): Result<String, PromptError>` | Like `input`, but an empty answer returns `default`. |
| `prompt.password` | `fn password(question: str): Result<String, PromptError>` | Prints `question`, reads a line with terminal echo turned off when standard input is a terminal, and restores |
| `prompt.select` | `fn select(question: str, options: &List<String>): Result<usize, PromptError>` | Shows the numbered `options` after `question` and reads a one-based choice, returning its zero-based index. |
| `prompt.multi_select` | `fn multi_select(question: str, options: &List<String>): Result<List<usize>, PromptError>` | Shows the numbered `options` after `question` and reads comma-separated one-based choices, returning their |
| `style.Color` | `enum Color : Copy, Clone, Eq, Debug` | A terminal color: the sixteen named ANSI colors, an index in the 256-color palette, or 24-bit RGB. |
| `style.ColorChoice` | `enum ColorChoice : Copy, Clone, Eq, Debug` | When ANSI colors are used: `Auto` follows `NO_COLOR`, `CLICOLOR_FORCE`, `CLICOLOR`, and whether output is a |
| `style.Style` | `struct Style : Copy, Clone, Eq, Debug` | A set of text attributes and foreground/background colors. |
| `style.Style.new` | `fn new(): Style` | No attributes and the terminal's default colors. |
| `style.Style.fg` | `fn fg(self, color: Color): Style` | Sets the foreground color. |
| `style.Style.bg` | `fn bg(self, color: Color): Style` | Sets the background color. |
| `style.Style.bold` | `fn bold(self): Style` | Turns on bold text. |
| `style.Style.dim` | `fn dim(self): Style` | Turns on dim (faint) text. |
| `style.Style.italic` | `fn italic(self): Style` | Turns on italic text. |
| `style.Style.underline` | `fn underline(self): Style` | Turns on underlined text. |
| `style.Style.blink` | `fn blink(self): Style` | Turns on blinking text. |
| `style.Style.reverse` | `fn reverse(self): Style` | Swaps foreground and background colors. |
| `style.Style.hidden` | `fn hidden(self): Style` | Turns on hidden text. |
| `style.Style.strikethrough` | `fn strikethrough(self): Style` | Turns on strikethrough text. |
| `style.Style.render` | `fn render(self, text: str): String` | Wraps `text` in this style's ANSI escape codes unconditionally, ending with a reset. |
| `style.Style.paint` | `fn paint(self, text: str): String` | Like `render`, but respects the color policy (`NO_COLOR`, `CLICOLOR_FORCE`, and whether standard output is |
| `style.Style.print` | `fn print(self, text: str)` | Prints `text` styled on standard output without a newline, respecting the color policy. |
| `style.Style.println` | `fn println(self, text: str)` | Prints `text` styled on standard output followed by a newline, respecting the color policy. |
| `style.Style.eprintln` | `fn eprintln(self, text: str)` | Prints `text` styled on standard error followed by a newline, respecting the color policy. |
| `style.color_enabled` | `fn color_enabled(choice: ColorChoice): bool` | Whether ANSI colors should be used for standard output under `choice`. |
| `table.Alignment` | `enum Alignment : Copy, Clone, Eq, Debug` | How a table cell sits inside its column. |
| `table.Table` | `struct Table` | A table with optional header row, box borders, and per-column alignment. |
| `table.Table.new` | `fn new(): Table` | An empty table with no header and no rows. |
| `table.Table.header` | `fn header(&mut self, columns: List<String>)` | Sets the header row. |
| `table.Table.row` | `fn row(&mut self, cells: List<String>)` | Appends a body row. |
| `table.Table.align` | `fn align(&mut self, column: usize, alignment: Alignment)` | Sets how column `column` (zero-based) is aligned. |
| `table.Table.render` | `fn render(&self): String` | Renders the table as box-drawing lines joined by `\n`, with no trailing newline. |
| `terminal.TerminalSize` | `struct TerminalSize : Copy, Clone, Eq, Debug` | The usable size of the terminal, in character cells. |
| `terminal.stdin_is_terminal` | `fn stdin_is_terminal(): bool` | Whether standard input is connected to a terminal. |
| `terminal.stdout_is_terminal` | `fn stdout_is_terminal(): bool` | Whether standard output is connected to a terminal. |
| `terminal.stderr_is_terminal` | `fn stderr_is_terminal(): bool` | Whether standard error is connected to a terminal. |
| `terminal.terminal_size` | `fn terminal_size(): TerminalSize` | The current terminal size. |
| `terminal.terminal_width` | `fn terminal_width(): usize` | The terminal width in character cells (see `terminal_size`). |
| `terminal.terminal_height` | `fn terminal_height(): usize` | The terminal height in character cells (see `terminal_size`). |
| `terminal.enable_virtual_terminal` | `fn enable_virtual_terminal(): bool` | Enables ANSI escape processing on the Windows console output handle. |
| `width.width` | `fn width(text: str): usize` | The number of terminal columns `text` occupies. |
| `width.truncate` | `fn truncate(text: str, max_width: usize): String` | Cuts `text` to at most `max_width` terminal columns. |
