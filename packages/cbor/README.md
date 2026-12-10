# `cbor`

CBOR (RFC 8949) reader and writer on the Burdin serialization framework (`std.serialize`).

## Features

- All CBOR major types 0–7 (`Unsigned`, `Negative`, `Bytes`, `Text`, `Array`, `Map`, `Tag`, `Bool`, `Null`, `Undefined`, `Simple`, `Float16`, `Float32`, `Float64`).
- Indefinite-length byte strings, text strings, arrays, and maps on decode and streaming encode.
- Semantic tag helpers for RFC 8949 standard tags: date/time string (0), epoch date/time (1), unsigned/negative bignums (2/3), decimal fractions (4), URI (32), and self-describe CBOR (55799).
- Core Deterministic Encoding (RFC 8949 section 4.2) via `EncodeMode.Deterministic` / `to_bytes_deterministic` / `encode_value_deterministic`: shortest integers/lengths/tags, shortest lossless IEEE 754 float (binary16 -> binary32 -> binary64, canonical NaN `0xf97e00`), no indefinite-length items, and bytewise lexicographically sorted map/struct keys.
- Pure-Burdin IEEE 754 binary16 (half-precision float) decode and encode.
- Configurable `Limits` (`max_depth`, `max_length`, `max_alloc`) and errors with byte offsets and field paths.

## Usage

```burdin
use cbor

struct Config : Serialize, Deserialize, Eq, Debug {
    host: String,
    port: u16,
    tls: bool,
}

fn main() {
    let cfg = Config { host: String.from("localhost"), port: 8443, tls: true }
    let bytes = cbor.to_bytes_deterministic(&cfg).unwrap()
    let back = cbor.from_bytes<Config>(bytes.as_slice()).unwrap()
    assert_eq(back, cfg)
}
```


## Parallel batch encoding and decoding

For large batches of independent values, opt-in parallel helpers split work across `std.task.scope` workers while preserving deterministic output order and reporting the first `DeError` in index order:

- `to_bytes_par`, `to_bytes_deterministic_par`, `to_bytes_par_with_mode`
- `from_bytes_par`, `from_bytes_par_with_limits`

### Benchmarks

Measured with `burdin run --release` on 20,000 `Record` structs (`u64`, `String` name/email, `bool`, `f64`):

| Mode | Encode (ms) | Encode speedup | Decode (ms) | Decode speedup |
| --- | ---: | ---: | ---: | ---: |
| Single-threaded (`to_bytes` / `from_bytes`) | 9.00 ms | 1.00x | 17.69 ms | 1.00x |
| Multithreaded (`to_bytes_par` / `from_bytes_par`) | **2.30 ms** | **3.91x** | **3.69 ms** | **4.80x** |
