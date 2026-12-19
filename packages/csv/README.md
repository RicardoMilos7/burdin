# csv

CSV reading and writing on the serialization framework (issue #257; the framework is `spec/serialization.md`).
Use it with `use csv`; no `carrot.toml` entry is needed.

```carrot
use csv

struct Person: Serialize, Deserialize {
    name: String
    age: u8
    email: Option<String>
}

let text = csv.to_string(people)?                     // name,age,email + one line per record
let people: List<Person> = csv.from_str(text.as_str())?
```

## Surface

```
fn to_string<T: Serialize>(records: List<T>): Result<String, DeError>
fn to_string_with<T: Serialize>(records: List<T>, delimiter: char, has_headers: bool): Result<String, DeError>
fn from_str<T: Deserialize>(text: str): Result<List<T>, DeError>
fn from_str_with<T: Deserialize>(text: str, delimiter: char, has_headers: bool): Result<List<T>, DeError>
```

`from_str` reads every record; the first one is the header row. An empty list is empty text (there is no record to
take the field names from). `to_string_with` and `from_str_with` choose the delimiter (an ASCII character other
than a quote or a line break, which is an error) and whether there is a header row.

The streaming types are public, and they are what the functions above are built from:

```
Writer.new(): Writer                                                 // commas, a header row, "\n"
Writer.with_options(delimiter: char, has_headers: bool): Result<Writer, DeError>
writer.use_crlf()                                                    // end each record with "\r\n"
writer.write<T: Serialize>(record: T): Result<(), DeError>           // one record
writer.write_row(fields: List<String>): Result<(), DeError>          // one record of text, no header row
writer.take(): String                                                // what was written since the last call
writer.finish(): String                                              // everything not yet taken

Reader.new(text: str): Reader
Reader.with_options(text: str, delimiter: char, has_headers: bool): Result<Reader, DeError>
reader.set_headers(names: List<String>)                              // name the columns of a file with no header row
reader.headers(): Result<List<String>, DeError>
reader.read<T: Deserialize>(): Result<Option<T>, DeError>            // the next record; None at the end
reader.read_row(): Result<Option<List<String>>, DeError>             // the next record as text
```

"Streaming" means one record at a time: `read` parses one record and keeps no record after it, and `write` buffers one
record and appends it to the output, which `take` hands over after every record so a caller never holds the whole
table. `Reader` keeps a copy of the input text (the framework's v1 zero-copy story, SER11), so it is not an
incremental reader of a file; `StreamReader` is (see "Streaming input").

## Streaming input

`StreamReader<R: Read>` reads CSV from any `std.io` `Read`: a file, a pipe, a socket, or a decompressor. The decision
(issue #1785) is a `Read`-backed reader that shares `Reader`'s parser, not a push-chunk decoder: a caller that already
has the bytes in a `Read` needs no loop of its own, and the chunk boundaries are the reader's business, not the
caller's.

```
StreamReader.new(source: R): StreamReader<R>                              // commas, a header row
StreamReader.with_options(source: R, delimiter: char, has_headers: bool): Result<StreamReader<R>, DeError>
reader.set_limits(max_field_bytes: usize, max_record_bytes: usize, max_columns: usize)
reader.set_chunk_size(bytes: usize)                                       // how much one read asks for (8 KiB; at least 1)
reader.set_headers(names: List<String>)
reader.headers(): Result<List<String>, StreamError>
reader.read<T: Deserialize>(): Result<Option<T>, StreamError>            // the next record; None at the end
reader.read_row(): Result<Option<List<String>>, StreamError>             // the next record as text

error enum StreamError {
    Io(IoError)                                              // the source failed
    Data(DeError)                                            // not valid CSV, not UTF-8, or does not fit the type
    Limit { what: String, limit: usize, line: i32, column: i32 }   // a limit was exceeded
}
```

- **CS1. One parser.** A record is found by a small scanner (where a field starts, whether a quote is open, and the
  line ending), and its text is then parsed and deserialized by `Reader`. Quoting, the three line endings, blank
  lines, the byte order mark, headers and `set_headers`, `T` and raw rows, the strict number rules, and the text of
  every error are `Reader`'s, not a copy of them. The same input gives the same records and the same error message at
  every chunk size, down to one byte per read, and the same as `Reader` and `from_str` give.
- **CS2. Positions count from the start of the source.** The line and column of an error are those `Reader` would give
  for the whole text: a column counts Unicode scalar values, and a line ends at `\n`, `\r\n`, or a lone `\r`.
- **CS3. Bounded state.** The reader holds one chunk of the source, the bytes of the record being collected, and that
  record's fields, and nothing of an earlier record but the header row. A read that would take a record past a limit
  fails first: the size of a field and of a record are counted in bytes of the text as written (quotes, doubled quotes,
  and delimiters count, and so do line endings inside quotes), and the number of fields in a record. The defaults are
  1 MiB, 4 MiB, and 10,000; the reported line and column are those of the byte that would have crossed the limit.
  A quote that is never closed therefore ends in a `Limit` error on a source with no end, not a read of the whole
  source (on a source that ends, it is `unterminated quoted field`, as for `Reader`).
- **CS4. Three kinds of failure, and the end.** The end of the source is `Ok(Option.None)`, every time it is asked. A
  failure of the source is `StreamError.Io`, whatever its kind (an `UnexpectedEof` from the source is a failure, not a
  clean end), and a read the system interrupted is retried. Text that is not valid CSV, a record that is not valid
  UTF-8 (reported at the first bad byte), a ragged record, and a value that does not parse are `StreamError.Data`
  with the `DeError` `Reader` gives. A limit is `StreamError.Limit`.
- **CS5. After an error.** A syntax error, invalid UTF-8, or a limit ends the input: the next read is `Ok(Option.None)`
  (as for `Reader`). A ragged record or a value error leaves the reader at the next record. An `Io` error leaves the
  reader as it was, so the same read can be tried again.
- **CS6. The byte order mark.** A leading `EF BB BF` is skipped however the source splits it.

## Records

A CSV record is flat: the framework value a record holds is a struct, a map with string keys, or a sequence of
scalars, and every field in it is one scalar.

| Framework shape | CSV |
| --- | --- |
| struct, map | a record; the field names (the map keys) are the header row |
| sequence (a tuple of scalars) | a record with no names, so no header row |
| unit | an empty field |
| `bool` | `true` / `false` |
| every integer width, `f32`, `f64` | the number's text |
| `char`, `str`, `String` | text |
| `Option.None` | an empty field |
| `Option.Some(value)` | the value itself |
| variant with no payload | its name |
| struct, map, sequence, or bytes inside a field; a variant with a payload | an error (`a CSV field cannot hold a struct, a map, or a sequence at address`) |

A struct is read by header name, in any column order: `role,name` and `name,role` both read a `{ name, role }`
struct, and the output is always in the struct's order. A header the struct has no field for is `unknown field`, a
field with no column is `missing field`, and a repeated header is `duplicate field`. Reading a struct from a file
with no header row needs `set_headers` first.

Writing: every record must have the same field names as the first (a different type is an error) and the same number
of fields. A failed `write` leaves the output as it was: nothing of the record is written.

## Quoting

A field is written in quotes when it holds the delimiter, a double quote, a `\n`, or a `\r`, and a quote inside is
doubled (`"Say ""hi"""`). A reader accepts quotes only around a whole field; a quote in the middle of an unquoted
field, or text after a closing quote, is a syntax error. Embedded line breaks are kept exactly as they were read,
`\r\n` included. Spaces are part of the field: nothing is trimmed.

An empty string is written as `""` so that it can be told from `Option.None`: an empty field with no quotes is `Option.None` (or
the unit value), and an empty quoted field is the empty string. In a record of one field an empty quoted field
reads as `Option.None` too, because that is how a lone `Option.None` is written (an empty line would be skipped as a blank line).

## Reading

- A record ends at `\n`, `\r\n`, or a lone `\r`; the last record may have no line ending.
- Blank lines between records are skipped. A UTF-8 byte order mark at the start of the text is skipped.
- Every record has as many fields as the header row (or the first record, without one): a record with another
  number is `expected 6 fields but found 4`.
- Numbers are read strictly: no spaces, and an integer has no `+` sign and no `-` for an unsigned type. An integer that does not
  fit its width is `a number that does not fit in u8`, and a float that overflows is an error, not an infinity
  (`inf` and `NaN` as text are read, and the writer writes them). Booleans are `true` or `false`.

## Errors

Every error is a `DeError` with a message. A syntax error and a value error have the line and the 1-based column,
counted in Unicode scalar values, of the field they are about (`line 3, column 5: expected a non-negative integer`),
and a line ends at `\n`, `\r\n`, or a lone `\r`. `read` and `from_str` add the index of the record (the header row is
not counted) and the field as the path: `line 3, column 5: expected a non-negative integer at [1].age`. The
framework's own `unknown field`, `missing field`, and `unknown variant` errors have no position of their own, so
the line and column are those of the start of the record. A writer error carries the field name as its path, and
`to_string` adds the record index (`at [0].address`).

Reading never panics on malformed text: an unterminated quote, a quote in the middle of a field, a ragged record,
and a value that does not parse are all reports, and after a syntax error the reader returns no more records.

## Tests

`carrot_test_driver check_csv` drives this package through fixture files: `tests/csv/roundtrip` (read each record, write it
back as it is read, and compare with writing the whole list), `semicolon`, `noheader`, `crlf` (converted to
`\r\n` by the script), `raw` and `crlf_raw` and `cr_raw` (the text fields of every record), and `bad` and `bad_raw`
(malformed input, one document per file), each with an `.expected` golden. It also checks the implicit `use csv` load and
the official pin in `carrot.lock`. The `test` items in
`src/csv.ct` run the writer errors, the hand-written sequence record, and the stream reader (CS1-CS6: equal records and
errors at nine chunk sizes, a CRLF, a doubled quote, and a byte order mark split across reads, the limits, a source that
never ends, and the three kinds of failure) (`carrot_test_driver check_source_tests`). The same fixtures run a second
time through `StreamReader` over a source that gives 1, 5, and 8192 bytes per read, and each must print its `.expected`
file (`check_csv`).


## Parallel encoding and decoding

For large CSV tables, opt-in parallel helpers split rows across `std.task.scope` workers (preserving headers, quoted fields with embedded newlines, deterministic row order, and exact `DeError` reporting):

- `to_string_par`, `to_string_par_with`
- `from_str_par`, `from_str_par_with`

### Benchmarks

Measured with `carrot run --release` on 20,000 `Record` rows (`u64`, `String` name/email, `bool`, `f64`):

| Mode | Encode (ms) | Encode speedup | Decode (ms) | Decode speedup |
| --- | ---: | ---: | ---: | ---: |
| Single-threaded (`to_string` / `from_str`) | 43.20 ms | 1.00x | 15.92 ms | 1.00x |
| Multithreaded (`to_string_par` / `from_str_par`) | **6.27 ms** | **6.89x** | **5.11 ms** | **3.11x** |
