# Archive

The archive package (stage 3, issue #265; `packages/archive`). It is an ordinary official package (`spec/packages.md`,
PKG15-PKG18) written entirely in Carrot on the `compress` package (`spec/compress.md`), so this page says what each
format accepts, produces, and reports, and which tests witness each rule. The rule IDs are ARC1-ARC15. The package
documentation, `packages/archive/README.md`, repeats the decisions for users. The rule IDs run to ARC16; encryption
uses the `crypto` package (`spec/crypto.md`).

Every rule is witnessed by the archives under `tests/archive/` (run by `carrot_test_driver check_archive`), by the conformance
cases in `tests/s3_archive/`, or by the `test` items and documentation examples in `packages/archive/src` (run by
`carrot_test_driver check_source_tests`).

## ARC1. Scope (decision)

| Format | Read | Write |
| --- | --- | --- |
| ZIP | `ZipArchive` (ARC7, ARC8) | `ZipWriter` (ARC9) |
| tar | `TarReader` (ARC4) | `TarWriter` (ARC5) |
| RAR 4 and 5 | `RarReader`, `RarVolumes` (ARC11-ARC14) | `RarWriter`, RAR 5, stored (ARC16) |

RAR compression is read but not written. The unRAR source licence forbids using it to re-create the compressor, and
there is no open encoder to follow, so `RarWriter` stores its entries. The readers follow libarchive's BSD-licensed
readers, RARLAB's description of the RAR 5 format, and rarfile's ISC-licensed key derivation of RAR 3. Encrypted zip
and RAR entries, and RAR's encrypted headers, are read with a password (ARC8, ARC11); the writers do not encrypt. The
RAR 1.5 and 2.0 coders and their encryption are `Unsupported`: no tool that writes them is available to make fixtures
from, and RAR has not written them since 2002.

## ARC2. Errors

Every fallible function reports `ArchiveError`: `Corrupt { format, detail }`, `Truncated { format }`,
`Checksum { format, name }` (naming the entry), `Unsupported { format, feature }`, `UnsafePath { path }`,
`TooLarge { what }`, `NotFound { name }`, `PasswordNeeded { format, name }` (an encrypted entry, or `the headers`, read
without a password), `WrongPassword { format, name }`, `Compress(CompressError)`, or `Io(IoError)`. Reading an entry through `Read`
reports `to_io()`: `Io` keeps its value, `Truncated` is `IoError.UnexpectedEof`, and the rest are an `IoError.Read` of
kind `InvalidData` whose path is the message.

## ARC3. Paths

`unpack(dir)` places an entry at `safe_join(dir, name)`: the name is split on `/` (and `\`), empty and `.` components
are dropped, and an absolute name, a drive letter (any `:`), or a `..` component is `UnsafePath`, raised before
anything is written for that entry. Witnessed by `traversal.zip`, `traversal.tar`, and `tests/s3_archive/roundtrip`.

## ARC4. Reading tar

`TarReader` reads any `Read` as a stream of 512-byte records: v7, ustar (with its prefix field), GNU (`L` and `K`
long names and links, old GNU), and pax (`x` and `g` records: `path`, `linkpath`, `size`, `uid`, `gid`, `uname`,
`gname`, and `mtime`, whose fraction is dropped). Numeric fields may be octal or GNU base-256. A header whose checksum
does not match is `Corrupt`; input that ends inside a header or an entry's data is `Truncated`; two zero records, or
the end of the input at a record boundary, end the archive. A compressed tarball is a `TarReader` over a decompressing
reader, such as `TarReader.new(GzipReader.new(file))`.

## ARC5. Writing tar

`TarWriter` writes ustar headers. A path, link, or name that does not fit its field, or a size or time out of range,
gets a pax `x` record before the entry. `finish` writes the two zero records and returns the inner writer. GNU tar and
Python's `tarfile` read what it writes.

## ARC6. Links

`unpack` creates directories and files. A hard link is unpacked as a copy of its target, which must have been unpacked
earlier from the same archive; a symbolic link is skipped. So unpacking never writes through a link. Witnessed by
`links.tar`. The same rule holds for RAR (ARC14).

## ARC7. Reading ZIP

`ZipArchive.new(inner)` needs `Read + Seek`. It finds the end-of-central-directory record (searching back over a
comment), follows the ZIP64 locator and record when present, and reads the central directory: names in UTF-8 when the
entry's flag says so and in CP437 otherwise, sizes and offsets from the ZIP64 extra field when needed, the
modification time from the first of these that the entry has: the extended timestamp (`0x5455`, Info-ZIP), the NTFS
field (`0x000a`, 7-Zip and Windows), the Unix fields (`0x000d`, `0x5855`), and the DOS time (read as UTC, since it has
no time zone and the standard library has no time zone data), and the Unix mode when the entry was made on Unix. `entries`, `len`, `find(name)`, `read(index)`, `read_into(index, out)`, and
`unpack(dir)` follow. Data descriptors are handled because sizes come from the central directory.

## ARC8. ZIP methods and checks

Stored, deflate (8), Deflate64 (9), bzip2 (12), LZMA (14), Zstandard (93), xz (95), and PPMd (98) entries are decoded
and checked against their CRC-32; a mismatch is `Checksum`. PPMd is variant I revision 1 (`ppmd8.ct`, a port of the
public domain Ppmd8), with the order, memory size, and restore method (0 restart, 1 cut off) of its two-byte header;
the end mark 7-Zip writes is not required. Any other method is `Unsupported`, reported when the entry is read, so the
rest of the archive stays readable.

`set_password` gives the password encrypted entries are read with: PKWARE's traditional cipher (a 12-byte header
whose last byte must be the CRC's high byte, or the DOS time's when the sizes follow the data) and WinZip AES (method
99 with the `0x9901` field naming the real method: AES-128, -192, or -256 in CTR mode with keys from
PBKDF2-HMAC-SHA1, the two-byte password check, and the HMAC-SHA1 authentication code, which stands in for the CRC of an
AE-2 entry). An encrypted entry read without a password is `PasswordNeeded`, a failed password check is
`WrongPassword`, and a bad authentication code is `Checksum`. PKWARE's strong encryption is `Unsupported`. Witnessed
by the Info-ZIP and 7-Zip archives `*-crypto*.zip`, `7z-zipcrypto.zip`, `7z-aes128.zip`, and `7z-aes256.zip`.

## ARC9. Writing ZIP

`ZipWriter` writes entries with stored, deflate, bzip2, or Zstandard data (`ZipOptions`: method, level, Unix mode, and
time), falls back to stored when compression does not shrink an entry, writes `add_dir` entries, a comment, the
central directory, and ZIP64 records when a size, an offset, or the entry count needs them. Entries carry the version
made by Unix, the Unix mode, and the extended timestamp. Python's `zipfile` reads what it writes (and 7-Zip and Info-ZIP did, when the package was written).

## ARC10. ZIP times

`unix_to_dos` and `dos_to_unix` convert between Unix seconds and DOS date and time, clamped to the DOS range
(1980-2107). The writer stores both the DOS time and the extended timestamp, so a reader that knows the latter gets the
exact second. Every zip fixture lists the exact time (ARC7); only RAR 4, whose headers hold nothing but the DOS time
of the machine that wrote them, lists a local time read as UTC.

## ARC11. Reading RAR

`RarReader` reads any `Read` in order, one entry at a time (`next`, then `Read` for its data, or `unpack`). It reads
RAR 5 archives (vint headers with CRC-32: main, file, service, and end headers, and the extra records for hashes,
times, and links) and RAR 4 archives (seven-byte headers with CRC-16: main, file, service, and end headers, Unicode
names, large files). The RAR 1.5 and 2.0 coders and their encryption are `Unsupported`; an entry that cannot be decoded
is refused when it is read or unpacked, not when it is listed.

`set_password` gives the password for encrypted entries and headers. RAR 5 uses AES-256-CBC with keys from
PBKDF2-HMAC-SHA256 (2^n rounds, n at most 24), checks the password against the header's check value, and, when the
archive says so, compares MACs of the CRC-32 or BLAKE2sp (HMAC-SHA256 with a key 16 rounds further on) instead of the
plain checksums; encrypted headers each follow their own IV. RAR 4 (3.x and later) uses AES-128-CBC with RAR 3's key
derivation (2^18 rounds of SHA-1 over the UTF-16LE password, the salt, and a counter, with the in-place rewrite RAR's
SHA-1 does to long input); encrypted headers each follow their own salt. RAR 4 has no password check, so a failed CRC
or a damaged stream in an encrypted RAR 4 entry, and a header that does not check out once decrypted, is
`WrongPassword`. A derived key is kept for the salt, since every derivation is deliberately slow.

A multi-volume archive is read through `RarVolumes`, which joins the volumes' files (`RarVolumes.open(first)` finds
`name.partN.rar` or `name.rar`, `name.r00`, ... next to the first). At an end header that says another volume
follows, the reader skips the zero padding RAR may write and the next signature; when an entry's data continues in the
next volume, the reader goes on with that part, and the CRC-32 or hash of the last part is the file's. RAR encrypts a
split file's whole packed stream before splitting it, so decryption runs on across the parts. Given only some of the
volumes, the reader lists what they hold and reports `Truncated` for a file that continues past them; an entry that
starts in an earlier volume is `Unsupported`. Witnessed by the `rar5-volumes*`, `rar4-volumes*` sets (both naming
schemes, encrypted entries and headers) and the `*-encrypted*.rar` archives.

## ARC12. RAR 5 decoding

Blocks of Huffman-coded literals, lengths, and distances with the four-entry distance cache, dictionaries from 128 KiB
to 4 GiB (the larger dictionaries of RAR 7's version-1 coder are `Unsupported`), and the delta, E8, E8E9, and ARM
filters. Neither RAR 6 nor RAR 7 can be made to choose the ARM filter (not for ARM objects, executables, or code made
to look linked), so `rar5-arm.rar` holds a block that `carrot_test_driver regen_archive` encodes from RARLAB's description:
a filter command, then the filtered bytes as literals; the `test` item in `rar5.ct` also checks the transform itself.
Damaged input never reads past a block: reads beyond it see zeros, and the decoder reports the overrun. A file's CRC-32 or BLAKE2sp hash is checked when its data ends;
a mismatch is `Checksum`.

## ARC13. RAR 2.9 decoding

The coder of RAR 3.x and 4.x (unpack versions 29 and 36): LZ with delta-coded Huffman tables, PPMd variant H blocks
with RAR's range decoder, and the RAR VM filters that RAR writes, recognised by their CRC and length: delta, E8,
E8E9, RGB, and audio. Another VM program is `Unsupported`. Filters run on a copy of the output, so the LZ history
stays unfiltered, and chained filters run on the previous filter's output.

## ARC14. Solid RAR archives

A solid archive's files share one decoder state. `next` decodes past an entry that was not read, so the following entry
can be decoded. After a RAR 2.9 file's last byte, the rest of its packed data is decoded up to the end-of-file mark,
which says whether the next file starts with new tables; a file with no bytes holds nothing but that mark. Witnessed
by `rar4-m5-solid.rar`, `rar4-ppmd-solid.rar`, and `rar5-m5-solid.rar`.

## ARC15. Fixtures (verification)

`carrot_test_driver regen_archive` packs a fixed tree (text, zeros, x86-like code, 24-bit pixels, 16-bit audio, random
bytes, an empty file, a Unicode name, and a path longer than a tar name field) with Info-ZIP, 7-Zip, Python's
`zipfile` and `tarfile`, GNU tar in its four formats, pyppmd, and RAR 7 (RAR 5 archives) and RAR 6 (RAR 4 archives,
`-ma4`): each compression level, Deflate64, PPMd with both restore methods (with larger files that fill a 1 MB model),
solid archives, BLAKE2sp hashes, RAR 2.9's PPMd and each of its filters forced on, encrypted zip entries (traditional
and AES), encrypted RAR entries and headers, and multi-volume RAR sets. It also writes the ARM-filter archive (ARC12)
and damaged and refused archives: bad CRCs, a bad tar header, a truncated tar, unsafe paths, and encrypted archives
opened without their password and with a wrong one. `expected.txt` lists what each must unpack to (with its password
and its other volumes), or the error it must give. `--check` needs only the standard library; RAR, 7-Zip, and pyppmd
are needed only to write the archives again. `carrot_test_driver check_archive` unpacks and lists every archive with the runner
in `tests/archive/runner`, checks the writers' output with Python and with the RAR readers installed, and checks the
official pins; `tests/s3_archive/roundtrip` is the conformance case.

## ARC16. Writing RAR

`RarWriter` writes RAR 5 archives: the signature and main header, then for each entry a file header and its data
stored (method 0), then the end header in `finish`. A file header carries the size, the Unix mode with its type bits
(host Unix), the modification time as a Windows FILETIME record, and the CRC-32, or a BLAKE2sp hash record instead
(`RarOptions.blake2`, as `rar -htb` writes). Names use `/`; a trailing `/` is dropped, and a directory gets the
directory flag. RAR 7 (`rar t`), unrar, unar, and rarfile read what it writes (`carrot_test_driver check_archive` runs those it
finds), and so does `RarReader`.
