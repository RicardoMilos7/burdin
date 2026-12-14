# `uuid`

UUIDs (RFC 9562) and ULIDs: generation in versions 1, 3, 4, 5, 6, 7, and 8, the nil and max UUIDs, the hyphenated, simple,
URN, and braced text forms, monotonic generators, sortable 128-bit ULIDs, and `Serialize`/`Deserialize` as text or bytes
(issue #573).

Use it with `use uuid` — no `[dependencies]` entry needed. It uses the `crypto` (MD5 and SHA-1) and `rand` (OS randomness)
official packages, which `use uuid` loads for you.

## Quick start

```carrot
use uuid.{Uuid, UuidFormat, UuidGen, UlidGen}

fn main() {
    // A random version 4 UUID, and version 7 UUIDs that sort in creation order.
    let key = Uuid.v4()
    let mut gen = UuidGen.new()
    let first = gen.v7()
    let second = gen.v7()
    println("v4 {} is version {}", key, key.version())
    println("v7 ordering: {}", first < second)

    // Name-based: the same namespace and name always give the same UUID.
    let a = Uuid.v5(Uuid.namespace_dns(), "example.com".as_bytes())
    println("simple, uppercase: {}", a.format_as(UuidFormat.Simple, true))

    // Monotonic ULIDs: text that sorts by time, and in order within one millisecond.
    let mut ulids = UlidGen.new()
    let x = ulids.next().unwrap()
    let y = ulids.next().unwrap()
    println("ulid {} sorts before {}: {}", x, y, x < y)
}
```

## What is in the package

- **UUIDs** (`Uuid`): a 128-bit value held as two `u64` halves. Equality, hashing, and ordering follow the RFC's big-endian
  bytes, so a list of version 7 UUIDs sorts by creation time. `Uuid` is `Copy` and its default is the nil UUID.
- **Versions**: `Uuid.v4()` and `Uuid.v7()` use the operating system's CSPRNG; `Uuid.v3` (MD5) and `Uuid.v5` (SHA-1) hash a
  namespace and a name; `Uuid.v8` takes the caller's bytes. `*_from_parts` constructors build versions 1, 4, 6, 7, and 8 from
  explicit fields, which is how the known-answer tests check them.
- **Time-based generators**: `UuidGen` keeps the clock and node state. `v1` and `v6` never repeat or go backwards within one
  generator (a stalled clock advances by one 100-nanosecond tick); `v7` counts up within one millisecond and so keeps a
  generator's UUIDs in order. `UuidGen.with_node` fixes the node identifier when a stable one is wanted.
- **Inspection**: `version()`, `variant()`, `unix_millis()` (versions 1, 6, and 7), `gregorian_ticks()`, `node_id()`, and
  `clock_seq()` read the fields the RFC defines.
- **Text**: `Display` writes the lowercase hyphenated form. `to_simple`, `to_urn`, `to_braced`, and `format_as(form, upper)`
  give the others. `Uuid.parse` accepts all four forms, in either case, and reports the position of the first fault.
- **ULIDs** (`Ulid`): 48 bits of millisecond timestamp and 80 random bits, written as 26 Crockford base32 characters. `parse`
  is case-insensitive and reads `I` and `L` as `1` and `O` as `0`. `UlidGen.next` is monotonic within a millisecond: it
  increments the random part instead of drawing new bits, and a clock that steps back keeps the last timestamp.
- **Serialization**: `Uuid` and `Ulid` serialize as their text. `UuidBytes` and `UlidBytes` wrap a value so it serializes
  as its 16 bytes instead.

## Serialization

```carrot
use json
use uuid.{Uuid, UuidBytes}

struct Record: Serialize, Deserialize {
    id: Uuid,
}

fn main() {
    let record = Record { id: Uuid.nil() }
    let text = json.to_string(&record).unwrap()
    println("{}", text)
    let back = json.from_str<Record>(text.as_str()).unwrap()
    println("{}", back.id)
    let raw = json.to_string(&UuidBytes { value: Uuid.nil() }).unwrap()
    println("{}", raw.len())
}
```

## Notes

- Version 3 uses MD5 and version 5 uses SHA-1. Both are fixed name-to-identifier mappings, not signatures: use version 5 for
  new data, and do not use either to protect input an attacker controls.
- The generators are not shared between threads. Give each thread its own `UuidGen` or `UlidGen`.
- This package is an experiment in the language, like the rest of the official packages. It makes no security claim beyond
  the operating system's CSPRNG that the random versions draw on.

## Verification

`carrot_test_driver check_uuid` runs `carrot test` and `carrot test --doc` in debug and release, builds a program with `use uuid` and
`use json`, and checks every row of `tests/uuid/*.txt`: RFC 9562 layouts and the name-based hashes for each version, the
text parser's error cases, ULID encoding and decoding with its overflow rule, and the JSON form of each serialized type. The
fixtures come from `carrot_test_driver regen_uuid`, which computes every expected value without the package's code.
