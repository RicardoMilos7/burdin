# Parser combinators (issue #579)

The official `parser` package reads text and binary formats. Import it with `use parser`.
The parser owns its buffered input. Offsets remain valid when more data arrives.

## P1. Input and spans

`Input.text` accepts a string view and `Input.bytes` accepts a byte view. The second
argument marks the last chunk. A successful parse returns `Outcome.Match(value, span)`
and advances the cursor. A span is a half-open range of byte offsets from the start
of the buffer. A UTF-8 character may occupy several bytes. Match text with `literal`
and binary prefixes with `tag`. Use `end` when a complete document is required.

## P2. Failure and retry

`Outcome.Failed` reports a mismatch. `Outcome.Incomplete` means that more bytes could
change the answer. Both carry a `ParseError` with a span and expected tokens. On
either result a combinator restores the cursor to its starting position. Append
the next chunk with `append_text` or `append_bytes`, call `finish` at EOF, and retry
the same parser. Retrying can repeat callback side effects. Buffering retains
earlier chunks for backtracking.

## P3. Composition

- `sequence` runs two parsers in order. `map` transforms a successful value.
  `recognize` returns the span of the consumed input.
- `choice` tries the next alternative on failure. The farthest error wins.
  Ties merge expected tokens without duplicates. An incomplete first alternative
  keeps priority over a shorter match.
- `optional` turns a mismatch into an absent value. `repeat` parses consecutive
  items and `separated` parses items with a delimiter. A partial item needs more
  input even when the items already parsed would form a valid list. Both accept
  zero items and reject a zero-width item. A separator requires a following item.
- `recover` lets the caller handle a mismatch at the original position using the
  reported error. Incomplete input bypasses recovery.

## P4. Expressions

Implement `PrattGrammar` to parse atoms, read infix operators and combine operands.
Call `pratt` with minimum binding power zero. An operator with left power below
the minimum stays unread. The right power becomes the minimum for the right
operand. For example, powers (10, 11) group subtraction to the left, while
(30, 30) group exponentiation to the right. A missing operator ends the
expression. Once an operator matches, its right operand is required.

## Verification

Run `carrot test packages/parser` for the package tests and
`target/carrot_test_driver s3_parser` for the UTF-8 streaming fixture in
`tests/s3_parser/stream.ct`. Repeat both with `--release`.
From the repository root run `carrot run tests/s3_parser/json_example.ct` and
`carrot run tests/s3_parser/arithmetic.ct` to compare fixture results with the
official `json` and `math` packages.
