# `unicode`

Official package, version 0.1.0. Import with `use unicode`. It has no native dependencies.
See the [guide](../../website/src/content/docs/guide/unicode.md) and [specification](../../spec/unicode.md).

| API | Result |
| --- | --- |
| `VERSION: str` | Embedded UCD version, 15.1.0 |
| `grapheme_boundaries(text: str): List<usize>` | Extended grapheme boundaries, including both ends |
| `next_grapheme(text: str, offset: usize): usize` | Next cursor stop, saturated at the end |
| `previous_grapheme(text: str, offset: usize): usize` | Previous cursor stop, saturated at zero |
| `display_width(text: str): usize` | Terminal columns, not font advances |
| `is_rtl(text: str): bool` | First paragraph's base direction |
| `word_boundaries(text: str): List<usize>` | Word, punctuation and whitespace spans |
| `sentence_boundaries(text: str): List<usize>` | Default UAX #29 sentence spans |
| `line_breaks(text: str): List<usize>` | All UAX #14 opportunities plus a zero sentinel |
| `is_mandatory_break(text: str, offset: usize): bool` | End of text or mandatory line terminator |
