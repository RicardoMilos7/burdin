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

## Comparing and transforming strings

An accented letter can be stored as one scalar or as a letter followed by a combining mark. Use `nfc` to
compare canonically equivalent spellings, and `case_fold` for locale-independent caseless matching.

```carrot
use unicode

fn search_key(text: str): String {
    let decomposed = unicode.nfd(text)
    let folded = unicode.case_fold(decomposed.as_str())
    unicode.nfc(folded.as_str())
}

fn main() {
    println(search_key("Straße").as_str())
    println(search_key("Cafe\u{301}").as_str())
}
```

`nfd` decomposes instead of composing. The compatibility forms `nfkc` and `nfkd` also remove differences
such as fullwidth lettering and ligatures. Use them only when those distinctions are unimportant.

`uppercase`, `lowercase` and `titlecase` apply full default mappings, including expansions such as ß to SS
and the contextual Greek final sigma. They are not locale-specific. Keep the original text for presentation
and selections: byte offsets from transformed text may no longer correspond to the same part of the original.

## Mixed directions

A line of left-to-right text can contain right-to-left passages and numbers. To position these correctly,
resolve the paragraph first. Each run below is a **logical byte slice**, but the runs are visited from the left
of the display to the right.

```carrot
use unicode.{Direction, bidi_line}

fn main() {
    let text = "Total: מחיר 42"
    let line = bidi_line(text, Direction.Auto)
    for run in line.runs {
        let span = text[run.start..run.end]
        println("rtl={run.is_rtl()} text={span}")
    }
}
```

Pass a run's original slice and direction to the shaper. Reversing bytes would corrupt UTF-8; reversing
individual characters could detach combining marks. For low-level layout, `line.levels` and `line.visual`
use scalar indices. Map those back to byte positions with `line.offsets`. A level of 255 marks a formatting
character omitted from visual order.

`Direction.Auto` looks for the first strong character outside an isolate. To set a base direction explicitly,
pass `Direction.LeftToRight` or `Direction.RightToLeft`. The function resolves one unwrapped line per paragraph;
it does not decide where lines should wrap.

## Sorting labels

Byte order puts many accented letters after `z`. A `Collator` uses the Unicode default alphabet instead.
Its default strength distinguishes case. Pick primary strength to group common case and accent variants,
or secondary strength to keep accents significant while grouping the common case variants.

```carrot
use unicode.{Collator, CollationStrength}

fn main() {
    let order = Collator.new()
    assert(order.key("école") < order.key("fruit"))

    let group = order.strength(CollationStrength.Primary)
    assert(group.key("Café") == group.key("cafe"))
    assert(order.shifted(true).compare("New York", "NewYork") == Ordering.Equal)
}
```

For a long list, compute one key per label before sorting. Compare only keys from the same collator and
keep the original labels for display. This is the locale-independent Unicode order, not a particular
language's dictionary order. Use `CollationStrength.Identical` for the strongest distinction: even then,
canonically equivalent strings such as `é` and a separate `e` plus combining acute compare equal.
