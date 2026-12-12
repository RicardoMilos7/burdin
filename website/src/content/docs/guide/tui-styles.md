---
title: Style terminal widgets and rich text
description: Reuse palettes, compose style patches and choose terminal symbols.
---

A single function can theme different widgets and rich text values. The
example below gives the panel a dark background and lets the label override
the surrounding text’s weight while inheriting the row’s green foreground.

```carrot
use tui.{Block, Buffer, Color, Gauge, Line, Palette, Paragraph, Rect, Span, Style, Styled, Text, Widget}

fn themed<T: Styled>(item: T, palette: Palette): T {
    item.with_style(palette.base())
}

fn main() {
    let palette = Palette.dark()
    let accent = Color.parse("#42dbba") orelse palette.accent
    let ink = Style.new().bold().underlined().underline_color(accent)
    let label = Span.raw("Ready").with_style(ink)
    let line = Line.from_span(label).with_style(Style.new().green())
    let body = Text.from_line(line).with_style(Style.new().not_bold())
    let mut buffer = Buffer.empty(Rect.new(0, 0, 9, 4))
    let panel = themed(Block.bordered(), palette)
    themed(Paragraph.from_text(body), palette).block(panel).render(Rect.new(0, 0, 9, 3), &mut buffer)
    themed(Gauge.new(), palette).render(Rect.new(0, 3, 9, 1), &mut buffer)
    println(buffer.plain())
}
```

Import `Styled` to call `with_style` on any supported type. This replaces
the base style, just like the concrete widget’s `style` method.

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
