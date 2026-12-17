# Unicode text (`unicode`)

The official `unicode` package (#581) is implemented in Carrot with embedded Unicode 15.1.0 data. The version is
part of the API (`unicode.VERSION`). Tables and their matching conformance inputs must be updated together. The
maintainer script and license are in `packages/unicode`. No OS service or locale participates in these results.

## UNI1. Editing boundaries

Indices are UTF-8 byte positions in the unmodified input. An array of boundaries always starts with 0 and ends at
the byte length. It is strictly increasing, so the empty string gives just `[0]`. Each adjacent pair bounds a valid
slice. Graphemes are default extended grapheme clusters under [UAX #29](https://www.unicode.org/reports/tr29/tr29-43.html),
including Indic conjuncts, pairs of regional indicators and extended pictographic joiner sequences.

`grapheme_boundaries(text)` scans once, tracking regional-indicator parity. `previous_grapheme` and `next_grapheme`
take an arbitrary byte offset, clamp it to the input length, then return the nearest boundary strictly before or
after it respectively. At the start or end the result saturates. They never allocate a boundary array.

## UNI2. Columns and direction

`display_width` sums cluster widths. Controls and marks with no independent advance, separators Zl/Zp and
default-ignorables have zero width. The cluster takes the maximum of the other scalar widths: two for W/F or emoji
presentation, one otherwise. Pictographic emoji variation and keycap sequences have width two. This is a fixed
terminal convention, not a cursor position in a shaped proportional font.

`is_rtl` implements P2–P3 of [UAX #9](https://www.unicode.org/reports/tr9/tr9-49.html) on the first paragraph:
the first strong R/AL character outside an isolate means right-to-left. L or no strong character means left-to-right.

## UNI3. Words, sentences and lines

`word_boundaries` and `sentence_boundaries` apply the default UAX #29 rules, not a locale-specific dictionary.
Word spans include punctuation and spaces. Sentence spans include trailing spaces and paragraph terminators.
`line_breaks` uses [UAX #14](https://www.unicode.org/reports/tr14/tr14-51.html), including the numerical-expression
tailoring in the official test vectors. A leading zero is a sentinel for slicing, not permission to break at the
start of a nonempty string. Breaks include the end of the string and both soft and mandatory positions.
`is_mandatory_break` tests the end of input or a position following BK/CR/LF/NL except inside CRLF; out-of-range
and mid-scalar offsets are false. None of these algorithms computes actual line widths or hyphenates text.
