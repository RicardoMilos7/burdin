# `checksum`

Official Carrot package for fast checksums and non-cryptographic hashes (issue #560; `spec/checksum.md`).

Load it with `use checksum` (no `[dependencies]` entry needed):

```carrot
use checksum.{Crc32, HashAdapter, Xxh64, crc32, xxh3_64}

fn main() {
    let sum = crc32("123456789".as_bytes())
    assert_eq(sum, 0xCBF43926)

    let mut c = Crc32.new()
    c.update("1234".as_bytes())
    c.update("56789".as_bytes())
    assert_eq(c.finish(), 0xCBF43926)

    let h = xxh3_64("hello".as_bytes())
    println("xxh3_64={h}")

    let mut adapter = HashAdapter.new(Xxh64.new(0))
    adapter.write_str("carrot")
    println("adapted={adapter.finish()}")
}
```

## Algorithms

- CRC-32 (IEEE 802.3), CRC-32C (Castagnoli), CRC-64 (ECMA-182 and XZ), Adler-32
- xxHash: XXH32, XXH64, XXH3-64, XXH3-128
- FNV-1a (32-bit and 64-bit), SipHash-1-3, SipHash-2-4, wyhash (final4)
- `ChecksumHasher`, `HashAdapter<H>`, and `hash_value_with` for `std.hash.Hash` integration
