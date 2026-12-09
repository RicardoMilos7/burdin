# archive

ZIP, tar, and RAR archives in pure Burdin (issue #265; `spec/archive.md`). It is an official package: it ships with
the compiler, and `use archive` loads it with no manifest entry. It uses the `compress` package for the compressed
entries and the `crypto` package for encrypted ones.

```burdin
use archive
use archive.{RarReader, TarReader, TarWriter, ZipArchive, ZipWriter}
```

## What it provides

| Format | Read | Write |
| --- | --- | --- |
| ZIP | `ZipArchive`: random access through the central directory, ZIP64, UTF-8 and CP437 names, data descriptors; stored, deflate, Deflate64, bzip2, LZMA, xz, Zstandard, and PPMd entries; traditional and WinZip AES encryption | `ZipWriter`: stored, deflate, bzip2, and Zstandard entries, ZIP64 when needed, Unix modes and times |
| tar | `TarReader`: ustar, GNU (long names and links, old GNU), and pax (long paths, sizes, times) | `TarWriter`: ustar, with pax records for what ustar cannot hold |
| RAR | `RarReader`: RAR 5 and RAR 4 (the RAR 2.9 coder: LZ, PPMd, and its filters), solid archives, CRC-32 and BLAKE2sp checks, encrypted entries and headers; `RarVolumes` for multi-volume sets | `RarWriter`: RAR 5, stored entries, CRC-32 or BLAKE2sp, Unix modes and times |

A tar archive is read and written through any `Read` or `Write`, so a `.tar.gz` is a `TarReader` over compress's
`GzipReader`. Every reader has `unpack(dir)`, which refuses an entry whose path would land outside `dir` (an absolute
path, a drive letter, or `..`). Every failure is an `ArchiveError`.

```burdin
use archive
use archive.{TarReader, ZipArchive, ZipWriter}
use compress
use compress.GzipReader
use std.fs
use std.fs.File

fn main() {
    let mut writer = ZipWriter.new(Cursor.empty())
    writer.add_file("notes/hello.txt", "hello, archive\n".as_bytes()).unwrap()
    writer.add_dir("notes/empty/").unwrap()
    let bytes = writer.finish().unwrap().into_inner()

    let mut zip = ZipArchive.new(Cursor.new(bytes)).unwrap()
    for entry in zip.entries() {
        println("{} ({} bytes)", entry.name, entry.size)
    }
    let index = zip.find("notes/hello.txt").unwrap()
    print("{}", String.from_utf8(zip.read(index).unwrap()).unwrap())

    // A gzip-compressed tarball, if there is one.
    match File.open("release.tar.gz") {
        Result.Ok(file) => TarReader.new(GzipReader.new(file)).unpack("release").unwrap(),
        Result.Err(_) => {}
    }
}
```

## Decisions

- **RAR is written stored.** The unRAR source licence forbids using it to re-create the compressor, and there is no
  open encoder to follow, so `RarWriter` writes RAR 5 archives whose entries are stored; every RAR reader reads them.
  The decoders follow libarchive's (BSD-licensed) readers and RARLAB's published description of the RAR 5 format.
  RAR 5 and RAR 4 archives from RAR 3.x to 7.x are read, encrypted or split into volumes; the RAR 1.5 and 2.0 coders
  and their encryption, and the RAR 3 VM programs other than the standard filters (delta, x86, RGB, and audio, which
  RAR writes), are reported as unsupported.
- **Encryption is read, not written.** `ZipArchive.set_password` and `RarReader.set_password` open ZipCrypto, WinZip
  AES, RAR 5 (AES-256), and RAR 3/4 (AES-128) entries, and RAR's encrypted headers. Without a password the error is
  `ArchiveError.PasswordNeeded`; with a wrong one, `ArchiveError.WrongPassword`. PKWARE's strong encryption is
  unsupported. The writers do not encrypt.
- **Links are not followed.** `unpack` copies a hard link from its target, which must come earlier in the archive,
  and skips a symbolic link, so unpacking never writes through a link.
- **ZIP times.** The extended, NTFS, and Unix time fields give the exact time. A bare DOS timestamp has no time zone;
  it is read as UTC.
