# `msgpack`

Official MessagePack package for Burdin (issue #537), built on `std.serialize`.

## Usage

```burdin
use msgpack

struct Item: Serialize, Deserialize {
    name: String,
    count: u16,
    active: bool,
}

fn main() {
    let item = Item { name: String.from("bolt"), count: 256, active: true }
    let bytes = msgpack.to_bytes(&item).unwrap()
    let back = msgpack.from_bytes<Item>(bytes.as_slice()).unwrap()
    println("{} {} {}", back.name, back.count, back.active)
}
```

## Features

- **All MessagePack types**: `nil`, `bool`, all signed and unsigned integer widths, `float32`/`float64`, `str`, `bin`, `array`, `map`, `ext` (`Ext`), and the `Timestamp` extension (ext type `-1`: 32-bit, 64-bit, and 96-bit).
- **Encoding modes**: `EncodeMode.Compact` (default, smallest representation) and `EncodeMode.PreserveWidth` (preserves typed integer widths on round-trip).
- **Zero-copy views**: `Reader.read_str_view()`, `Reader.read_bin_view()`, `Reader.remaining()`, `Value.as_str()`, and `Value.as_bytes()`.
- **Streaming**: `to_writer` / `to_writer_with_mode` / `StreamWriter<W>` and `from_reader` / `from_reader_with_limits` / `StreamReader<R>` / `decode_value_from_reader`.
- **Safety limits**: `Limits { max_depth, max_size }` enforced against hostile inputs (defaults: depth 128, size 16 MiB).
- **Path-aware errors**: `DeError` messages include both the exact byte offset and the field path (`byte offset N: ... at field`).


## Parallel batch encoding and decoding

For large batches of independent values, opt-in parallel helpers split work across `std.task.scope` workers while preserving deterministic output order and reporting the first `DeError` in index order:

- `to_bytes_par`, `to_bytes_par_with_mode`
- `from_bytes_par`, `from_bytes_par_with_limits`

### Benchmarks

Measured with `burdin run --release` on 20,000 `Record` structs (`u64`, `String` name/email, `bool`, `f64`):

| Mode | Encode (ms) | Encode speedup | Decode (ms) | Decode speedup |
| --- | ---: | ---: | ---: | ---: |
| Single-threaded (`to_bytes` / `from_bytes`) | 7.92 ms | 1.00x | 12.25 ms | 1.00x |
| Multithreaded (`to_bytes_par` / `from_bytes_par`) | **2.65 ms** | **2.99x** | **4.70 ms** | **2.60x** |
