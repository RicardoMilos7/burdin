# json

JSON reading and writing on the serialization framework (issue #255; the framework is `spec/serialization.md`).
Use it with `use json`; no `carrot.toml` entry is needed.

```carrot
use json

let text = json.to_string(config)?
let config = json.from_str(text.as_str())?
```

## Surface

```
fn to_string<T: Serialize>(value: T): Result<String, DeError>        // compact
fn to_string_pretty<T: Serialize>(value: T): Result<String, DeError> // two-space indentation, final newline
fn from_str<T: Deserialize>(text: str): Result<T, DeError>
```

`from_str` consumes the whole text: anything but whitespace after the value is `trailing characters`. A value the
framework cannot write as JSON is an error, never a panic: a float that is not finite has no JSON number, and an
object member without a name or two names in a row cannot be written at all.

The types `Writer` and `Parser` are public so that a hand-written impl can drive them directly; `to_string`,
`to_string_pretty`, and `from_str` are the usual entry points.

## Mapping

| Framework shape | JSON |
| --- | --- |
| unit | `null` |
| `bool` | `true` / `false` |
| every integer width, `f32`, `f64` | a number |
| `char` | a one-character string |
| `str`, `String` | a string |
| bytes (`[u8]`) | an array of numbers |
| sequence | an array |
| map with `String` keys | an object |
| struct | an object; the struct's name is not written |
| `Option.None` | `null` |
| `Option.Some(value)` | the value itself |
| variant with no payload | its name as a string: `"Dot"` |
| variant with one value | `{"Circle": 1.5}` |
| variant with several values | `{"Rect": [1.5, 2.5]}` |

`Option` is the one enum with a special form, which is what makes `null` mean `Option.None`. Reading `Option` accepts
`null` for `Option.None` and any other value for `Option.Some`. A JSON number that is not finite cannot be represented, so a
`1e999` is an error rather than an infinity.

## Errors

Every reader error is a `DeError` with a message, and a syntax error also has a line and a 1-based column counted in
Unicode scalar values (`line 1, column 12: trailing comma`). The path of the offending value inside the data is
added as the error unwinds (`missing field 'y' at servers[1]`, `a number that does not fit in u16 at
servers[0].port`). Duplicate names are rejected: a struct field and a map key may appear only once in one object.

Reading never panics on malformed text: truncated input, bad escapes, a lone surrogate, and a control character
inside a string are all reports. Writing reports a value JSON has no form for instead of producing invalid text.

## Document values and JSON Pointer

For unknown-shape JSON, `json.Document` parses a bounded owned tree of `json.Value`s; the typed helpers above are
unchanged. `json.parse_document(text)` (or `Document.parse(text)`) reads one complete JSON document, and
`Document.pointer(pointer)` resolves a read-only RFC 6901 pointer.

```carrot
use json

let doc = json.Document.parse(r#"{"servers": [{"port": 8080}]}"#)?
let port = doc.pointer("/servers/0/port")?.unwrap().as_number()?.as_i64()
let missing = doc.pointer("/servers/1")?
let present_null = doc.pointer("/note")?
```

- **Values.** `Value` is `Null`, `Bool`, `Number`, `String`, `Array(List<Value>)`, or `Object(List<(String, Value)>)`.
  `kind`, `is_null`, `as_bool`, `as_str`, `as_number`, `as_array`, `as_object`, `get`, and `pointer` inspect it.
- **Limits.** `Document.parse` defaults to `Limits.default()`: 4 MiB of input bytes, nesting depth 100 (the root
  container is depth 1), and 100000 value nodes (scalars and containers, root included). `Limits.new` or
  `parse_with_limits` sets custom bounds. Exceeding a bound is a `DeError`, and the depth bound also bounds recursion.
- **Duplicate keys.** Object names must be unique; a duplicate is `duplicate key '<name>'` at the second name's line
  and column (like the typed reader). Members keep source order.
- **Numbers.** `Value.Number` keeps the exact JSON lexeme in `Number.text`, so parsing never coerces every number to
  `f64`: `1`, `1.0`, `1e0`, `-0`, `1e999`, and integers wider than 64 bits are preserved. `as_i64`/`as_u64` accept
  only a plain integer token that fits (an unsigned value rejects a leading `-`); `as_f64` returns a finite double or
  `None`.
- **Pointers.** `""` is the root. A non-empty pointer must start with `/`; `/` names the empty key and `//` names two
  empty keys. `~1` decodes to `/`, `~0` to `~` in one pass (`~01` is `~1`); any other `~` escape is
  `PointerError.InvalidEscape`. Array tokens are `0` or a non-zero digit followed by digits: leading zeros (`01`),
  signs, and non-digits are `PointerError.InvalidIndex`; `-` and out-of-range indices are missing. Missing paths are
  `Ok(None)` while a path to JSON `null` is `Ok(Some(Value.Null))`.

Document mutation and RFC 6902 JSON Patch are not part of this API.

## Tests

`carrot_test_driver check_json` drives this package through fixture files: `tests/json/roundtrip` (parse and re-emit),
`tests/json/pretty`, and `tests/json/bad` (one malformed document per file, with its exact message in an
`.expected` file). The `test` items in
`src/json.ct` run the same mapping inside the package, and `src/document.ct` tests document values, limits, number
preservation, and JSON Pointer (`carrot_test_driver check_source_tests`).


## Parallel batch and NDJSON encoding and decoding

For large batches of independent values or newline-delimited JSON (NDJSON) streams, opt-in parallel helpers split work across `std.task.scope` workers while preserving deterministic output order and reporting the first `DeError` in index order:

- `to_string_par`, `to_string_pretty_par`, `from_str_par`
- `to_ndjson_par`, `from_ndjson_par`

### Benchmarks

Measured with `carrot run --release` on 20,000 `Record` structs (`u64`, `String` name/email, `bool`, `f64`):

| Mode | Encode (ms) | Encode speedup | Decode (ms) | Decode speedup |
| --- | ---: | ---: | ---: | ---: |
| Single-threaded (`to_string` / `from_str`) | 52.90 ms | 1.00x | 22.48 ms | 1.00x |
| Multithreaded (`to_string_par` / `from_str_par`) | **7.74 ms** | **6.84x** | **4.33 ms** | **5.20x** |
