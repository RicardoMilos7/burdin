# Checksums and non-cryptographic hashes (`checksum`)

The official `checksum` package provides fast checksums and non-cryptographic hash functions for hash tables,
content addressing, and file formats (issue #560).

## Algorithms

- **CRC-32 (IEEE 802.3):** `crc32(data: [u8]): u32`, streaming `Crc32` (slice-by-8).
- **CRC-32C (Castagnoli):** `crc32c(data: [u8]): u32`, streaming `Crc32c` (slice-by-8).
- **CRC-64:** `crc64(data: [u8]): u64` / `Crc64` (ECMA-182 reflected, init 0, xorout 0) and
  `crc64_xz(data: [u8]): u64` / `Crc64Xz` (CRC-64/XZ, init `~0`, xorout `~0`), slice-by-8.
- **Adler-32 (RFC 1950):** `adler32(data: [u8]): u32`, streaming `Adler32`.
- **xxHash (v0.8.2):**
  - `xxh32(seed: u32, data: [u8]): u32`, streaming `Xxh32`.
  - `xxh64(seed: u64, data: [u8]): u64`, streaming `Xxh64`.
  - `xxh3_64(data: [u8]): u64`, `xxh3_64_seeded(seed: u64, data: [u8]): u64`, streaming `Xxh3_64`.
  - `xxh3_128(data: [u8]): Xxh128Hash`, `xxh3_128_seeded(seed: u64, data: [u8]): Xxh128Hash`, streaming `Xxh3_128`.
- **FNV-1a:** `fnv1a_32(data: [u8]): u32` / `Fnv1a32`, `fnv1a_64(data: [u8]): u64` / `Fnv1a64`.
- **SipHash:** `siphash13(k0: u64, k1: u64, data: [u8]): u64` / `SipHash13`,
  `siphash24(k0: u64, k1: u64, data: [u8]): u64` / `SipHash24`.
- **wyhash (final4):** `wyhash(seed: u64, data: [u8]): u64`, streaming `WyHash`.

## Streaming API and `Hash` adapter

Every streaming hasher provides `update(&mut self, data: [u8])`, `finish(&self)`, and `reset(&mut self)`, and
implements `ChecksumHasher` (`hash_update`, `hash_finish_u64`, `hash_reset`).

`HashAdapter<H: ChecksumHasher>` and `hash_value_with<T: Hash, H: ChecksumHasher>` bridge any `ChecksumHasher` to
`std.hash.Hash` (`spec/derives.md`), allowing custom hashers to hash arbitrary `Hash` values.

## Verification

- Unit tests and `bench` items live in `packages/checksum/src/tests.ct`.
- Published known-answer vectors live in `tests/checksum/vectors.tsv` and are checked by
  `target/carrot_test_driver check_checksum` on Linux, macOS, and Windows.
