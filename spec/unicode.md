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

`is_rtl` implements P2–P3 of [UAX #9](https://www.unicode.org/reports/tr9/tr9-48.html) on the first paragraph:
the first strong R/AL character outside an isolate means right-to-left. L or no strong character means left-to-right.

## UNI3. Words, sentences and lines

`word_boundaries` and `sentence_boundaries` apply the default UAX #29 rules, not a locale-specific dictionary.
Word spans include punctuation and spaces. Sentence spans include trailing spaces and paragraph terminators.
`line_breaks` uses [UAX #14](https://www.unicode.org/reports/tr14/tr14-51.html), including the numerical-expression
tailoring in the official test vectors. A leading zero is a sentinel for slicing, not permission to break at the
start of a nonempty string. Breaks include the end of the string and both soft and mandatory positions.
`is_mandatory_break` tests the end of input or a position following BK/CR/LF/NL except inside CRLF; out-of-range
and mid-scalar offsets are false. None of these algorithms computes actual line widths or hyphenates text.

## UNI4. Normalization

`nfc`, `nfd`, `nfkc` and `nfkd` implement the four normalization forms in
[UAX #15](https://www.unicode.org/reports/tr15/tr15-54.html). The generator recursively expands decomposition
mappings and excludes Full_Composition_Exclusion from composition pairs. Hangul syllables are handled
algorithmically. Combining marks are stably ordered by canonical combining class, without reordering across
a starter. Runs of more than 32 disordered marks use a counting sort to bound adversarial inputs. Composition
respects blocking by a preceding uncombined character of equal or higher class. The conformance fixture checks
every row of NormalizationTest.txt and all other assigned scalar values required by its Part 1.

## UNI5. Default casing

`uppercase`, `lowercase` and `titlecase` use the full, default UnicodeData and SpecialCasing mappings, including
the contextual Final_Sigma rule. Titlecasing maps the first cased character of each default word to titlecase
and the rest to lowercase. `case_fold` uses the full default C/F mappings from CaseFolding.txt. Folding does not
normalize; there are no Turkic, Lithuanian or other locale-specific tailorings.

## UNI6. Bidirectional layout

`bidi_line(text, direction)` treats each paragraph as one unwrapped line and implements UAX #9 through L2. A
`Direction` is Auto (P2–P3), LeftToRight or RightToLeft. The implementation pairs isolates before resolving
their direction; the explicit stack is limited to level 125 and uses overflow counters. Each isolating run
sequence resolves weak types, bracket pairs (including canonical equivalents, with the BD16 stack limit of
63), neutrals and implicit levels. Original types remain available for L1. L2 reorders indices, never the source.

`BidiLine.levels` is indexed by logical scalar, with 255 for X9 removals. `visual` is the L2 permutation of
remaining scalar indices; `offsets` maps logical indices to UTF-8 bytes, including an end sentinel. `base_level`
is the first paragraph's base. For shaping, use `runs`: each `BidiRun` gives a logical half-open byte range and a
level; odd levels are RTL. The list is already in visual order. A layout engine must not reverse the scalar order
inside a run: combining placement (L3) and glyph mirroring (L4) belong to the shaper. X9 still omits ZWJ
and ZWNJ from visual order, but adjacent join controls remain in a shaping slice, including leading and
trailing controls that change Arabic contextual forms. For renderers that need
a mirrored code point, `mirrored` applies BidiMirroring.txt, returning its input if no mapping is defined.
This API does not choose a wrapping width or carry prior paragraph context across independently supplied lines.

## UNI7. Default collation

`Collator` implements untailored [UTS #10](https://www.unicode.org/reports/tr10/tr10-49.html) with the Unicode
15.1 Default Unicode Collation Element Table (DUCET). `new()` uses tertiary strength and non-ignorable variables.
`strength` and `shifted` return configured copies. There is no locale selection, dictionary tailoring or numeric
ordering of digit strings. `compare` and the ordering of `key` agree. Keys are not a persistent storage format:
regenerate them after changing the Unicode version, options or implementation.

The algorithm uses canonical decomposition and ordered combining classes. It chooses the longest contiguous
table entry, then extends it by unblocked non-starters. Unconsumed intervening characters retain their order.
The generator checks the 15.1 bounds of three scalars per contraction and 31 elements per stored expansion.
It generates separate implicit-weight ranges for assigned siniform and unified ideographs. Other unmapped
scalars use the general implicit weights. Shifted variables move to the fourth level and suppress subsequent
primary-ignorables until the next nonzero primary. Comparison is lexicographic across whole levels, not
across individual characters. The identical level compares the NFD scalar sequences, so even at this strength
canonically equivalent strings compare equal.
