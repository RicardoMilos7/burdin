# `checksum`

Fast checksums and non-cryptographic hashes for hash tables, content addressing, and file formats:

- CRC-32 (IEEE 802.3), CRC-32C (Castagnoli), CRC-64 (ECMA-182 and XZ), and Adler-32
- xxHash (`xxh32`, `xxh64`, `xxh3_64`, `xxh3_128`)
- FNV-1a (`fnv1a_32`, `fnv1a_64`), SipHash-1-3 / SipHash-2-4, and wyhash (final4)
- Streaming and one-shot APIs, plus `ChecksumHasher` / `HashAdapter<H>` to adapt any hasher to `std.hash.Hash`

See [`packages/checksum/README.md`](../../packages/checksum/README.md) and [`spec/checksum.md`](../../spec/checksum.md).
