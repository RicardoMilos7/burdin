# `protobuf` — Protocol Buffers for Burdin

Official Stage 3 package implementing a Protocol Buffers wire-format runtime,
well-known types, canonical Proto3 JSON mapping, a `.proto` parser (proto2 and
proto3), and a deterministic code generator for `build.bd` build scripts
(issue #539).

## Usage

Import the official package directly (no `[dependencies]` entry needed):

```burdin
use protobuf
```

### Build-script code generation (`build.bd`)

```burdin
use protobuf

fn main() {
    let args = env.args()
    let out = args[2]
    protobuf.compile_proto("proto/addressbook.proto", out.as_str(), "addressbook").unwrap()
}
```

`compile_proto` and `compile_protos` write `<out>/src/<module>.bd` and record
all `.proto` inputs in `<out>/inputs` so `build.bd` caching (`spec/build-scripts.md`,
BS5) automatically reruns when a schema changes.

## Recorded design decisions

1. **Generated messages stay protobuf-only (no `derive Serialize, Deserialize`).**
   Canonical Proto3 JSON has specific rules that differ from Burdin's generic
   `Serialize`/`Deserialize` JSON mapping: `lowerCamelCase` field names, 64-bit
   integers encoded as quoted decimal strings, `bytes` as base64, well-known
   types (`Timestamp`, `Duration`) as RFC 3339 / duration strings, omission of
   default values, and `oneof` fields flattened into the parent object.
   Generated messages therefore expose dedicated `to_json` / `from_json` methods
   (built on the official `json` package) alongside `encode` / `decode` /
   `merge_from`.
2. **`oneof` maps to sibling Burdin enums.**
   Each `oneof <name>` inside message `Msg` generates a sibling enum
   `<Msg><PascalName>` (for example `PersonContact` for `oneof contact` in
   `Person`) with one tuple variant per field, and the message struct holds
   `<name>: Option<<Msg><PascalName>>`.


## Parallel batch encoding and decoding

For large batches of independent messages or varint-length-delimited streams, opt-in parallel helpers split work across `std.task.scope` workers while preserving deterministic order and reporting the first `ProtoError` in index order:

- `encode_par`, `decode_par`
- `encode_delimited_par`, `decode_delimited_par`

### Benchmarks

Measured with `burdin run --release` on 20,000 `Timestamp` messages:

| Mode | Encode (ms) | Encode speedup | Decode (ms) | Decode speedup |
| --- | ---: | ---: | ---: | ---: |
| Single-threaded (`Timestamp.encode` / `Timestamp.decode`) | 1.50 ms | 1.00x | 1.77 ms | 1.00x |
| Multithreaded (`encode_par` / `decode_par`) | **0.99 ms** | **1.52x** | 1.89 ms | 0.94x |

*(Tiny 2-varint messages are memory-bandwidth bound on decode; larger messages with strings and nested fields scale further across workers.)*
