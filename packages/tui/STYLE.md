# Styling terminal content

Run `carrot run packages/tui/examples/styles.ct` from the repository root.
The [example](examples/styles.ct) uses one generic function with a `T: Styled`
bound to theme a block, a paragraph and a gauge. Import `Styled` for
`item.with_style(style)`. It replaces the base style just like `item.style(style)`.

## Choose colors

Start with `Palette.dark()` or `Palette.light()`. The palette exposes
`surface`, `text` and `accent`. Its `base()` pairs text and surface.
Use `Style.new().light_green().on_black()` for a named foreground and
background. Every named color has both shortcuts. For arbitrary colors,
pass `Color.Indexed(17)` or `Color.Rgb(32, 96, 128)` to `fg` or `bg`.

`Color.parse` accepts the case-insensitive variant names Black, Red, Green,
Yellow, Blue, Magenta, Cyan, Gray, DarkGray, LightRed, LightGreen, LightYellow,
LightBlue, LightMagenta, LightCyan, White and Reset, or exactly `#RRGGBB`.
Whitespace, unknown names and malformed hex return `Option.None`.
Use `orelse palette.accent` for a fallback.

## Compose patches and text

`a.patch(b)` keeps unspecified fields from `a`. Later choices win for each
color and modifier. Each modifier has a negative helper, such as `not_bold()`
or `not_underlined()`. `Style.reset()` clears all attributes and restores
all three terminal colors. `Color.Reset` resets a single channel.

Combine `underlined()` with `underline_color(color)` for a colored underline.
The attribute and color are independent. Terminals that ignore SGR 58
still receive the ordinary underline. SGR 59 restores the default underline ink.

Start strings with `Span.raw`, `Line.raw` or `Text.raw`. Lift one styled run
with `Line.from_span` or `Text.from_span`, or a row with `Text.from_line`.
Use `Line.from_spans` and `Text.from_lines` for lists. Rendering applies the
widget, text, line and span patches in that order.

## Shared symbols

`BorderType.Rounded.symbols()` returns a reusable `BorderSet` for
`Block.border_set`. Use `BorderSet.new` for custom edges and corners.
Canvas and dataset plots share `Marker.Dot`, `Marker.Block`, `Marker.Bar`,
`Marker.Braille` and `Marker.HalfBlock`.
