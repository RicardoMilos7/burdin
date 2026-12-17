---
title: Editing Unicode text
description: Move cursors by complete characters and measure display columns with the unicode package.
---

A byte is not necessarily a letter. Even a single Unicode scalar can be only part of what the reader sees.
An editor should normally move by **extended grapheme cluster**. Import the official `unicode` package directly;
all offsets use the same UTF-8 bytes as Carrot slices.

```carrot
use unicode

fn main() {
    let text = "a👩‍💻e\u{301}"
    let cursor = unicode.next_grapheme(text, 1)
    let start = unicode.previous_grapheme(text, cursor)
    println(text[start..cursor])
    let stops = unicode.grapheme_boundaries(text)
    println("cursor stops: {stops.len()}")
}
```

This prints the complete woman technologist emoji, then four cursor stops. The accent following the last letter
is not a separate step. `next_grapheme` and `previous_grapheme` also work from offsets inside a multi-byte scalar,
so an editor can snap a partially aligned selection outwards without slicing invalid UTF-8. At either edge the
cursor stays in bounds.

For fixed-width text, `unicode.display_width("a界")` is three columns. Do not use this to measure proportional
text. `unicode.is_rtl` detects the first paragraph's base direction, not the order of every glyph. All these
operations use Unicode 15.1.0 independently of the OS locale.

## Words and wrapping

`word_boundaries` and `sentence_boundaries` use the default Unicode rules. Word spans include punctuation
and spaces rather than dropping part of the text. A contraction such as `don't` remains a single word.
For a line of text, `line_breaks` gives all possible wrap offsets. Zero is a sentinel; subsequent offsets
include both optional and mandatory breaks.

```carrot
use unicode

fn main() {
    let text = "one two\r\nthree"
    for stop in unicode.line_breaks(text) {
        if stop > 0 {
            let required = unicode.is_mandatory_break(text, stop)
            println("{stop}: required={required}")
        }
    }
}
```

A layout engine can measure candidate spans and select the last one that fits, stopping at a mandatory break.
Do not split the two characters in CRLF. For dictionary-based word selection or language-specific hyphenation,
apply language-specific processing on top of these default boundaries.
