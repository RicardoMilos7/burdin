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
| `nfc(text: str): String`, `nfd(text: str): String` | Canonical composition or decomposition |
| `nfkc(text: str): String`, `nfkd(text: str): String` | Compatibility composition or decomposition |
| `lowercase(text: str): String`, `uppercase(text: str): String` | Full default case mappings |
| `titlecase(text: str): String` | Default word titlecase |
| `case_fold(text: str): String` | Full locale-independent case folding |
| `bidi_line(text: str, direction: Direction): BidiLine` | Resolved levels, offsets, visual indices and logical shaping runs |
| `BidiRun.is_rtl(): bool` | Direction for shaping the `start..end` UTF-8 span |
| `mirrored(ch: char): char` | Mirrored counterpart if one exists |
| `Collator.new(): Collator` | Default Unicode order, non-ignorable variables and tertiary strength |
| `Collator.strength(level: CollationStrength): Collator` | Select Primary, Secondary, Tertiary, Quaternary or Identical |
| `Collator.shifted(enabled: bool): Collator` | Optionally compare variable elements only from Quaternary onwards |
| `Collator.compare(left: str, right: str): Ordering` | Compare strings without depending on the host locale |
| `Collator.key(text: str): CollationKey` | Reusable sortable key; compare only keys from the same version and options |
