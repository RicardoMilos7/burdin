# uuid

UUIDs (RFC 9562) in versions 1, 3, 4, 5, 6, 7, and 8, the nil and max UUIDs, the four text forms, monotonic generators, sortable ULIDs, and `Serialize`/`Deserialize` as text or bytes, written in pure Carrot on `crypto` and `rand` (issue #573).

Version `0.1.0`. Use it with `use uuid`; it is an official package, so `carrot.toml` needs no entry for it. The package's own guide is [`packages/uuid/README.md`](../../packages/uuid/README.md).

## Requirements

Nothing beyond the compiler. The package uses the `crypto` official package (MD5 and SHA-1 for versions 3 and 5) and the `rand` official package (operating-system randomness for versions 4 and 7), which need nothing either.

## Worked example

Generates identifiers of each kind and prints them, and shows that a version 5 UUID is stable for the same name.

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

Save it as `main.ct` and run it with `carrot run main.ct`, or copy the body into a package that declares `use uuid`. Every example in the package's doc comments is also compiled and run by `carrot test --doc`.

## Surface

Every public item and public method, in source order. Names are shown as `carrot doc` shows them: an item is `module.Name`, and the package root re-exports the types (`use uuid.{Uuid, Ulid, UlidGen}`), so they are also reached from the root. Each row's summary is the first sentence of the item's doc comment; the full text and the examples are on the generated site.

| Item | Signature | Summary |
| --- | --- | --- |
| `gen.UuidGen` | `struct UuidGen` | A generator of version 1, 6, and 7 UUIDs with monotonic timestamps (issue #573). |
| `gen.UuidGen.new` | `fn new(): UuidGen` | A generator with a random node and clock sequence from the operating system. |
| `gen.UuidGen.with_node` | `fn with_node(node: u64, clock_seq: u16): UuidGen` | A generator with a fixed 48-bit node and 14-bit clock sequence. |
| `gen.UuidGen.v1` | `fn v1(&mut self): Uuid` | A version 1 UUID for the current time, with this generator's node and clock sequence. |
| `gen.UuidGen.v6` | `fn v6(&mut self): Uuid` | A version 6 UUID for the current time, with this generator's node and clock sequence. |
| `gen.UuidGen.v7` | `fn v7(&mut self): Uuid` | A version 7 UUID for the current time. |
| `ulid.UlidError` | `error enum UlidError : Clone, Eq, Debug` | An error from parsing or building a ULID. |
| `ulid.Ulid` | `struct Ulid : Copy, Clone, Eq, Ord, Hash, Default` | A 128-bit ULID: a 48-bit millisecond timestamp and 80 random bits. |
| `ulid.Ulid.nil` | `fn nil(): Ulid` | The nil ULID, with every bit zero (`00000000000000000000000000`). |
| `ulid.Ulid.max` | `fn max(): Ulid` | The largest ULID, with every bit one (`7ZZZZZZZZZZZZZZZZZZZZZZZZZ`). |
| `ulid.Ulid.new` | `fn new(): Ulid` | A ULID for the current time with random bits from the operating system. |
| `ulid.Ulid.parse` | `fn parse(text: str): Result<Ulid, UlidError>` | Parses 26 Crockford base32 characters. |
| `ulid.Ulid.from_parts` | `fn from_parts(unix_millis: u64, random_hi: u16, random_lo: u64): Result<Ulid, UlidError>` | Builds a ULID from a millisecond timestamp and the 80 random bits, as `random_hi` (16 bits) and `random_lo` (64 bits). |
| `ulid.Ulid.from_bytes` | `fn from_bytes(bytes: [u8]): Result<Ulid, UlidError>` | Reads the 16 big-endian bytes of a ULID. |
| `ulid.Ulid.to_bytes` | `fn to_bytes(self): List<u8>` | The 16 big-endian bytes of this ULID. |
| `ulid.Ulid.unix_millis` | `fn unix_millis(self): u64` | The millisecond Unix timestamp (48 bits). |
| `ulid.Ulid.random` | `fn random(self): List<u8>` | The 80 random bits, as 10 big-endian bytes. |
| `ulid.Ulid.is_nil` | `fn is_nil(self): bool` | Whether this is the nil ULID. |
| `ulid.Ulid.is_max` | `fn is_max(self): bool` | Whether this is the largest ULID. |
| `ulid.Ulid.increment` | `fn increment(self): Result<Ulid, UlidError>` | The next ULID in the same millisecond: the random part plus one. |
| `ulid.UlidBytes` | `struct UlidBytes : Copy, Clone, Eq, Ord, Hash, Debug` | A ULID that serializes as its 16 bytes (`serialize_bytes`) instead of its 26-character text. |
| `ulid.UlidGen` | `struct UlidGen` | A monotonic ULID generator (issue #573). |
| `ulid.UlidGen.new` | `fn new(): UlidGen` | A generator with random bits from the operating system and no ULID issued yet. |
| `ulid.UlidGen.next` | `fn next(&mut self): Result<Ulid, UlidError>` | The next monotonic ULID for the current time. |
| `ulid.UlidGen.next_at` | `fn next_at(&mut self, unix_millis: u64): Result<Ulid, UlidError>` | The next monotonic ULID for the millisecond timestamp `unix_millis`. |
| `uuid.Variant` | `enum Variant : Copy, Clone, Eq, Debug` | The family an RFC 9562 UUID belongs to, read from its top bits (section 4.1). |
| `uuid.UuidFormat` | `enum UuidFormat : Copy, Clone, Eq, Debug` | The text forms of a UUID. |
| `uuid.UuidError` | `error enum UuidError : Clone, Eq, Debug` | An error from parsing or building a UUID. |
| `uuid.Uuid` | `struct Uuid : Copy, Clone, Eq, Ord, Hash, Default` | A 128-bit UUID (RFC 9562). |
| `uuid.Uuid.nil` | `fn nil(): Uuid` | The nil UUID, `00000000-0000-0000-0000-000000000000`. |
| `uuid.Uuid.max` | `fn max(): Uuid` | The max UUID, `ffffffff-ffff-ffff-ffff-ffffffffffff`. |
| `uuid.Uuid.from_u64_pair` | `fn from_u64_pair(hi: u64, lo: u64): Uuid` | A UUID from its high and low 64 bits. |
| `uuid.Uuid.from_bytes` | `fn from_bytes(bytes: [u8]): Result<Uuid, UuidError>` | A UUID from its 16 big-endian bytes. |
| `uuid.Uuid.to_bytes` | `fn to_bytes(self): List<u8>` | The 16 big-endian bytes of this UUID. |
| `uuid.Uuid.parse` | `fn parse(text: str): Result<Uuid, UuidError>` | Parses a UUID in any of the four forms: 32 hex digits (`simple`), the hyphenated 36-character form, the `urn:uuid:` form, or the braced 38-character form. |
| `uuid.Uuid.version` | `fn version(self): u8` | The UUID's version: the high nibble of byte 6. |
| `uuid.Uuid.variant` | `fn variant(self): Variant` | The UUID's variant, read from the top bits of byte 8. |
| `uuid.Uuid.is_nil` | `fn is_nil(self): bool` | Whether this is the nil UUID. |
| `uuid.Uuid.is_max` | `fn is_max(self): bool` | Whether this is the max UUID. |
| `uuid.Uuid.to_hyphenated` | `fn to_hyphenated(self): String` | The lowercase hyphenated form, `67e55044-10b1-426f-9247-bb680e5fe0c8`. |
| `uuid.Uuid.to_simple` | `fn to_simple(self): String` | The lowercase form with no hyphens: 32 hex digits. |
| `uuid.Uuid.to_urn` | `fn to_urn(self): String` | The lowercase URN form, `urn:uuid:` followed by the hyphenated form. |
| `uuid.Uuid.to_braced` | `fn to_braced(self): String` | The lowercase braced form, `{` and `}` around the hyphenated form. |
| `uuid.Uuid.format_as` | `fn format_as(self, form: UuidFormat, upper: bool): String` | The text in form `form`, with uppercase hex digits when `upper` is true. |
| `uuid.Uuid.unix_millis` | `fn unix_millis(self): Option<u64>` | The millisecond Unix timestamp of a version 1, 6, or 7 UUID. |
| `uuid.Uuid.gregorian_ticks` | `fn gregorian_ticks(self): Option<u64>` | The 60-bit count of 100-nanosecond ticks since 1582-10-15 of a version 1 or 6 UUID, or `None` for other versions. |
| `uuid.Uuid.node_id` | `fn node_id(self): Option<u64>` | The 48-bit node identifier of a version 1 or 6 UUID (a MAC address or random bits), or `None` for other versions. |
| `uuid.Uuid.clock_seq` | `fn clock_seq(self): Option<u16>` | The 14-bit clock sequence of a version 1 or 6 UUID, or `None` for other versions. |
| `uuid.Uuid.v1_from_parts` | `fn v1_from_parts(ticks: u64, clock_seq: u16, node: u64): Uuid` | A version 1 UUID from its fields: the 60-bit timestamp (`ticks`, see `gregorian_ticks`), the 14-bit clock sequence, and the 48-bit node. |
| `uuid.Uuid.v6_from_parts` | `fn v6_from_parts(ticks: u64, clock_seq: u16, node: u64): Uuid` | A version 6 UUID from its fields: the 60-bit timestamp, the 14-bit clock sequence, and the 48-bit node. |
| `uuid.Uuid.v7_from_parts` | `fn v7_from_parts(unix_millis: u64, rand_a: u16, rand_b: u64): Uuid` | A version 7 UUID from a millisecond Unix timestamp (48 bits), 12 random bits `rand_a`, and 62 random bits `rand_b`. |
| `uuid.Uuid.v4_from_parts` | `fn v4_from_parts(random_hi: u64, random_lo: u64): Uuid` | A version 4 UUID from 128 random bits: the version and variant bits are set and the rest is kept. |
| `uuid.Uuid.v4` | `fn v4(): Uuid` | A random version 4 UUID from the operating system's CSPRNG (`rand.os_rng`). |
| `uuid.Uuid.v7` | `fn v7(): Uuid` | A version 7 UUID for the current time with random bits from the operating system. |
| `uuid.Uuid.v3` | `fn v3(namespace: Uuid, name: [u8]): Uuid` | A version 3 UUID: the MD5 hash of `namespace` followed by `name`, with the version and variant bits set. |
| `uuid.Uuid.v5` | `fn v5(namespace: Uuid, name: [u8]): Uuid` | A version 5 UUID: the SHA-1 hash of `namespace` followed by `name`, truncated to 128 bits, with the version and variant bits set. |
| `uuid.Uuid.v8` | `fn v8(custom: [u8]): Result<Uuid, UuidError>` | A version 8 UUID from 16 bytes chosen by the caller. |
| `uuid.Uuid.v8_from_parts` | `fn v8_from_parts(hi: u64, lo: u64): Uuid` | A version 8 UUID from 128 caller-chosen bits. |
| `uuid.Uuid.namespace_dns` | `fn namespace_dns(): Uuid` | The DNS namespace of RFC 9562 Appendix C, `6ba7b810-9dad-11d1-80b4-00c04fd430c8`. |
| `uuid.Uuid.namespace_url` | `fn namespace_url(): Uuid` | The URL namespace of RFC 9562 Appendix C, `6ba7b811-9dad-11d1-80b4-00c04fd430c8`. |
| `uuid.Uuid.namespace_oid` | `fn namespace_oid(): Uuid` | The ISO OID namespace of RFC 9562 Appendix C, `6ba7b812-9dad-11d1-80b4-00c04fd430c8`. |
| `uuid.Uuid.namespace_x500` | `fn namespace_x500(): Uuid` | The X.500 DN namespace of RFC 9562 Appendix C, `6ba7b814-9dad-11d1-80b4-00c04fd430c8`. |
| `uuid.UuidBytes` | `struct UuidBytes : Copy, Clone, Eq, Ord, Hash, Debug` | A UUID that serializes as its 16 bytes (`serialize_bytes`) instead of its 36-character text. |

## Verification

`carrot_test_driver check_uuid` runs the package's unit and doc tests in debug and release, builds a program with `use uuid` and `use json`, and checks every row of `tests/uuid/*.txt` against the compiled package. The fixtures are generated by `carrot_test_driver regen_uuid`. Run it with `target/carrot_test_driver check_uuid`.
