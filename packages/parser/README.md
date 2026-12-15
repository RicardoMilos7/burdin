# `parser`

Build parsers for UTF-8 text and binary formats from small functions. Carrot
ships this package, so `use parser` works without a manifest entry.

## Match one of two tokens

`choice` tries the parsers in order. This example matches `yes` at bytes
`0..3` and leaves the exclamation mark unread.

```carrot
use parser.{Input, Outcome, choice}

fn yes(input: &mut Input): Outcome<()> {
    input.literal("yes")
}

fn no(input: &mut Input): Outcome<()> {
    input.literal("no")
}

fn main() {
    let mut input = Input.text("yes!", true)
    match choice(&mut input, yes, no) {
        Outcome.Match(_, span) => println("matched {}..{}", span.start, span.end),
        Outcome.Failed(err) => println("expected {:?} at byte {}", err.expected, err.span.start),
        Outcome.Incomplete(_) => println("need more input"),
    }
}
```

Use `input.end()` after the match to require a complete document. For binary
data, start with `Input.bytes` and match a byte prefix with `tag`. Spans use
byte offsets for both kinds of input. Retrieve the matched bytes with `input.view(span)`.

## Compose a grammar

- `sequence` returns both results. `map` transforms a result, and `recognize` returns its span.
- `optional` accepts a missing item. `repeat` and `separated` collect zero or more
  items. Each item must consume input, and a separator requires another item.
- `choice` reports the farthest failure and merges expected tokens on ties.
  `recover` calls a recovery function at the original cursor after a failure.
- Implement `PrattGrammar` and call `pratt` with minimum binding power zero
  to parse expressions with precedence and associativity.

## Read a stream

Pass `false` as the second argument to `Input.text` or `Input.bytes` when more
data may arrive. On `Outcome.Incomplete`, the combinator restores the cursor.
Append the next chunk with `append_text` or `append_bytes` and retry the same
parser. Call `finish()` before the final retry. The input retains all chunks,
and retries can repeat side effects in callbacks.

## Examples and tests

See the [JSON grammar](https://github.com/RicardoMilos7/carrot/blob/main/tests/s3_parser/json_example.ct),
[arithmetic evaluator](https://github.com/RicardoMilos7/carrot/blob/main/tests/s3_parser/arithmetic.ct),
[streaming example](https://github.com/RicardoMilos7/carrot/blob/main/tests/s3_parser/stream.ct), and
[package specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/parser.md).

Run the unit and conformance tests from the repository root with a built test driver.

```sh
carrot test packages/parser
target/carrot_test_driver s3_parser
```
