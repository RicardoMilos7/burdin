# bincode

Compact, fast, non-self-describing binary serialization on the serialization framework (issue #540; the framework is
`spec/serialization.md`). Inspired by Rust's `bincode`, designed for caches, IPC, and on-disk state written and read by
the same program.

Use it with `use bincode`; no `carrot.toml` entry is needed.

```carrot
use bincode

struct Point: Copy, Clone, Eq, Debug, Serialize, Deserialize {
    x: i32,
    y: i32,
}

fn main() {
    let p = Point { x: 1, y: -2 }
    let bytes = bincode.to_bytes(&p).unwrap()
    let back = bincode.from_bytes<Point>(bytes.as_slice()).unwrap()
    assert_eq(back, p)
}
```

## Surface

```carrot
fn to_bytes<T: Serialize>(value: &T): Result<List<u8>, DeError>
fn to_bytes_with<T: Serialize>(value: &T, config: Config): Result<List<u8>, DeError>
fn from_bytes<T: Deserialize>(bytes: [u8]): Result<T, DeError>
fn from_bytes_with<T: Deserialize>(bytes: [u8], config: Config): Result<T, DeError>
fn from_bytes_prefix_with<T: Deserialize>(bytes: [u8], config: Config): Result<(T, usize), DeError>
```

`from_bytes` and `from_bytes_with` consume the whole slice: any trailing bytes are reported as a `DeError`.
`from_bytes_prefix_with` decodes one value from the front of the slice and returns `(value, bytes_consumed)`.

The `Writer` and `Reader` types are public for hand-written `Serialize`/`Deserialize` implementations.

### Configuration

`Config.standard()` selects little-endian byte order and compact variable-length integers (like `bincode` v2).
`Config.legacy()` selects little-endian byte order and fixed-width integers (like `bincode` v1).

Builder methods on `Config`:

- `with_little_endian()` / `with_big_endian()`
- `with_variable_int_encoding()` / `with_fixed_int_encoding()`
- `with_limit(bytes)` / `with_no_limit()` — caps total bytes read or written
- `with_max_collection_len(len)` / `with_no_max_collection_len()` — caps any sequence, map, string, or byte buffer length
- `with_max_depth(depth)` — caps container nesting depth (default `128`)

## Wire format (v1)

The wire layout is versioned (`WIRE_VERSION = 1`) and independent of compiler layout so files survive compiler upgrades:

| Framework shape | Wire encoding |
| --- | --- |
| `()` (unit) | 0 bytes |
| `bool` | 1 byte: `0x00` (`false`) or `0x01` (`true`); any other value is an error |
| `u8`, `i8` | 1 byte |
| `u16`, `u32`, `u64`, `usize` | **Varint**: `0..=250` as 1 byte; `251` + `u16`; `252` + `u32`; `253` + `u64` (configured endianness). **Fixint**: 2 / 4 / 8 / 8 bytes (`usize` encoded as `u64`) |
| `i16`, `i32`, `i64`, `isize` | **Varint**: ZigZag-encoded to `u64`, then varint. **Fixint**: 2 / 4 / 8 / 8 bytes two's complement (`isize` encoded as `i64`) |
| `f32`, `f64` | IEEE-754 4-byte / 8-byte bit pattern in configured endianness |
| `char` | 1–4 UTF-8 bytes (validated as a Unicode scalar value on decode) |
| `str`, `String` | byte length (`usize`) followed by raw UTF-8 bytes (validated on decode) |
| bytes (`[u8]`, `List<u8>`) | byte length (`usize`) followed by raw bytes |
| sequence (`List<T>`, tuples) | element count (`usize`) followed by elements in order |
| map (`Map<String, V>`) | entry count (`usize`) followed by `(key, value)` pairs in order |
| struct | fields in declaration order with no header, count, or field names; trailing `Option<T>` fields default to `Option.None` at EOF |
| enum variant | 0-based declaration index (`u32`) followed by payload values in declaration order |

## Benchmarks

Measured with `carrot run --release packages/bincode/benches/bench.ct` on a `Snapshot` struct containing 100 `User`
records (each with `u64`, `String` name/email, `bool`, `f64`, an `enum Role`, and a `List<String>` of 3 tags), averaged
over 500 iterations:

| Format | Encoded size | Size vs JSON | Encode (µs/op) | Encode speedup | Decode (µs/op) | Decode speedup |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `bincode` (`Config.standard()`, varint) | **6,187 B** | **2.23x smaller** | **25 µs** | **9.4x faster** | **56 µs** | **2.7x faster** |
| `bincode` (`Config.legacy()`, fixint) | 11,200 B | 1.23x smaller | 34 µs | 6.9x faster | 68 µs | 2.2x faster |
| `json` (`json.to_string` / `json.from_str`) | 13,770 B | 1.00x | 234 µs | 1.0x | 149 µs | 1.0x |

### Parallel batch benchmarks

Measured with `carrot run --release` on 20,000 `Record` structs (`u64`, `String` name/email, `bool`, `f64`):

| Mode | Encode (ms) | Encode speedup | Decode (ms) | Decode speedup |
| --- | ---: | ---: | ---: | ---: |
| Single-threaded (`to_bytes` / `from_bytes`) | 4.95 ms | 1.00x | 7.35 ms | 1.00x |
| Multithreaded (`to_bytes_par` / `from_bytes_par`) | **1.97 ms** | **2.51x** | **2.48 ms** | **2.96x** |

Length-framed stream helpers `to_framed_bytes_par` / `from_framed_bytes_par` (and `_with` variants) are also available for parallel encoding and decoding of `[u64 LE length][payload]` streams.

## Tests

`carrot_test_driver check_bincode` drives this package through fixture vectors in `tests/bincode/` (round-trip, exact wire bytes,
limits, trailing optional fields, and malformed inputs), checks the implicit `use bincode` load, and verifies the
official package pin. The `test` items in `src/bincode.ct` run via `carrot test packages/bincode` and
`carrot_test_driver check_source_tests`.
