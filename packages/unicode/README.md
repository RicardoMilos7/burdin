# unicode

Use `use unicode` to navigate UTF-8 by grapheme, measure terminal columns or determine paragraph direction.
See the [guide](../../website/src/content/docs/guide/unicode.md) and [rules](../../spec/unicode.md).

The checked-in tables use Unicode 15.1.0. No build step or runtime downloads are needed. To regenerate from
[the UCD distribution](https://www.unicode.org/Public/15.1.0/ucd/), unpack UCD.zip and run from the repository root:

```sh
python3 packages/unicode/generate.py /path/to/ucd
carrot test packages/unicode
carrot run tests/s3_unicode/vectors
```

The generator accepts the corresponding Debian unicode-data tree too. The conformance fixture checks every
GraphemeBreakTest.txt boundary and cursor step. Derived data and vectors are covered by the
[Unicode license](LICENSE-UNICODE.txt).

The same fixture also checks the complete WordBreakTest.txt, SentenceBreakTest.txt and LineBreakTest.txt sets,
including ordered byte offsets for punctuation, numbers, hard breaks and combining sequences.

Normalization cases cover every row and the unchanged single-scalar ranges required by NormalizationTest.txt.
The same command checks full default case folding against CaseFolding.txt. The package's default case mappings
do not depend on a locale. These functions can change byte lengths, unlike a cursor operation.

`carrot run tests/s3_unicode/bidi` checks all BidiCharacterTest.txt rows and all requested directions in BidiTest.txt
against the resolved levels and L2 permutation. The generator stores test data column-wise by input length before
zlib compression; only the test program depends on `compress`. See [the bidi rules](../../spec/unicode.md#uni6-bidirectional-layout).
