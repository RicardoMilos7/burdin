#!/usr/bin/env python3
"""Writes the fixtures of the `compress` official package (issue #265; spec/compress.md, CMP18).

    python3 tests/compress/regenerate.py           write every fixture next to this script (needs the reference encoders)
    python3 tests/compress/regenerate.py --check   fail (status 1) when the committed fixtures are not the ones described here

No expected value comes from the package under test. The inputs are made by a fixed linear congruential generator, so
they are the same on every machine. Each compressed vector is made by a reference encoder: Python's `gzip`, `zlib`,
`bz2`, and `lzma` modules, the `zstandard`, `lz4`, `python-snappy`, `brotli`, and `ncompress` packages (the bindings of
the reference C libraries), the `gzip` command, and 7-Zip for Deflate64 (the raw stream of a zip entry it writes). The checksum answers are computed by the plain implementations in
this file (CRC-32 and Adler-32 also by `zlib`).

Writing needs the reference packages:

    python3 -m venv venv && venv/bin/pip install zstandard lz4 python-snappy brotli ncompress
    venv/bin/python tests/compress/regenerate.py

`--check` needs only the standard library. It rebuilds the inputs and `checksums.kat` and compares them byte for byte,
checks that `vectors.txt` and `SHA256SUMS` describe exactly the files in `vectors/`, that every vector has the hash
`SHA256SUMS` records (a compressor's output differs between library versions, so a vector is never re-made by the
check), and decodes every gzip, zlib, raw deflate, bzip2, xz, and lzma vector with the standard library, so a vector
that does not hold its input is caught without the package under test.

`vectors.txt` has one line per vector, `name|codec|input|file`: the runner decodes `vectors/<file>` as `codec` and
compares it with `inputs/<input>`. An input of `!error` means the vector is damaged and decoding it must fail.
`checksums.kat` has `name|algorithm|input|hex`.
"""

import bz2
import gzip
import hashlib
import io
import lzma
import subprocess
import sys
import tempfile
import zipfile
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
INPUTS = HERE / "inputs"
VECTORS = HERE / "vectors"


class Lcg:
    """The 64-bit generator of Knuth's MMIX; the high bits of each step."""

    def __init__(self, seed):
        self.state = seed

    def next(self):
        self.state = (self.state * 6364136223846793005 + 1442695040888963407) % 2**64
        return self.state >> 33

    def byte(self):
        return self.next() & 0xFF


WORDS = (
    "the of and to in is was that for it with as his on be at by had are but from or have an they which one you were "
    "her all she there would their we him been has when who will more no if out so said what up its about into than "
    "them can only other new some could time these two may then do first any my now such like our over man me even "
    "most made after also did many before must through back years where much your way well down should because each "
    "just those people how too little state good very make world still own see men work long get here between both "
    "life being under never day same another know while last might us great old year off come since against go came "
    "right used take three compression stream block window literal match offset huffman entropy frame header"
).split()


def make_text(size, seed):
    rng = Lcg(seed)
    out = bytearray()
    line = 0
    while len(out) < size:
        word = WORDS[rng.next() % len(WORDS)]
        if line == 0:
            word = word.capitalize()
        out += word.encode()
        line += len(word) + 1
        roll = rng.next() % 100
        if roll < 6:
            out += b".\n" if line > 60 else b". "
            line = 0 if line > 60 else line
        elif roll < 10:
            out += b", "
        else:
            out += b" "
    return bytes(out[:size])


def make_x86(size, seed):
    """Bytes shaped like x86-64 code: short runs of opcodes and CALL/JMP instructions with nearby relative targets."""
    rng = Lcg(seed)
    out = bytearray()
    while len(out) < size:
        roll = rng.next() % 10
        if roll < 3:
            target = (rng.next() % 4096) - 2048
            out += bytes([0xE8 if roll < 2 else 0xE9]) + (target % 2**32).to_bytes(4, "little")
        else:
            out += bytes([0x48, 0x89, 0xC0 + rng.next() % 64, 0x83, 0xC4, rng.next() % 16 * 8, 0x90][: 2 + rng.next() % 5])
    return bytes(out[:size])


def make_inputs():
    rng = Lcg(7)
    random_bytes = bytes(rng.byte() for _ in range(4096))
    text = make_text(40000, 1)
    rng = Lcg(11)
    mixed = text[:8192] + bytes(rng.byte() for _ in range(4096)) + bytes(8192) + text[8192:16384]
    # Random bytes twice: the second copy is a match 34000 bytes back, past deflate's 32 KiB window and within
    # Deflate64's 64 KiB one.
    rng = Lcg(13)
    block = bytes(rng.byte() for _ in range(34000))
    return {
        "empty.bin": b"",
        "one.bin": b"a",
        "text.bin": text,
        "zeros.bin": bytes(65536),
        "random.bin": random_bytes,
        "mixed.bin": mixed,
        "x86.bin": make_x86(16384, 3),
        "far.bin": block + block,
    }


# ---- checksums ------------------------------------------------------------------------------------------------------


def crc_reflected(data, poly, bits):
    mask = 2**bits - 1
    crc = mask
    for byte in data:
        crc ^= byte
        for _ in range(8):
            crc = (crc >> 1) ^ (poly if crc & 1 else 0)
    return crc ^ mask


def crc32c(data):
    return crc_reflected(data, 0x82F63B78, 32)


def crc64(data):
    """CRC-64/XZ (ECMA-182, reflected), the check of an xz stream."""
    return crc_reflected(data, 0xC96C5795D7870F42, 64)


P32 = (0x9E3779B1, 0x85EBCA77, 0xC2B2AE3D, 0x27D4EB2F, 0x165667B1)
P64 = (0x9E3779B185EBCA87, 0xC2B2AE3D27D4EB4F, 0x165667B19E3779F9, 0x85EBCA77C2B2AE63, 0x27D4EB2F165667C5)
M32 = 2**32 - 1
M64 = 2**64 - 1


def rotl(x, n, bits):
    mask = 2**bits - 1
    return ((x << n) | (x >> (bits - n))) & mask


def xxh32(data, seed):
    n = len(data)
    i = 0
    if n >= 16:
        v = [(seed + P32[0] + P32[1]) & M32, (seed + P32[1]) & M32, seed & M32, (seed - P32[0]) & M32]
        while i + 16 <= n:
            for k in range(4):
                lane = int.from_bytes(data[i + 4 * k : i + 4 * k + 4], "little")
                v[k] = (rotl((v[k] + lane * P32[1]) & M32, 13, 32) * P32[0]) & M32
            i += 16
        h = (rotl(v[0], 1, 32) + rotl(v[1], 7, 32) + rotl(v[2], 12, 32) + rotl(v[3], 18, 32)) & M32
    else:
        h = (seed + P32[4]) & M32
    h = (h + n) & M32
    while i + 4 <= n:
        h = (h + int.from_bytes(data[i : i + 4], "little") * P32[2]) & M32
        h = (rotl(h, 17, 32) * P32[3]) & M32
        i += 4
    while i < n:
        h = (h + data[i] * P32[4]) & M32
        h = (rotl(h, 11, 32) * P32[0]) & M32
        i += 1
    h ^= h >> 15
    h = (h * P32[1]) & M32
    h ^= h >> 13
    h = (h * P32[2]) & M32
    h ^= h >> 16
    return h


def xxh64_round(acc, lane):
    return (rotl((acc + lane * P64[1]) & M64, 31, 64) * P64[0]) & M64


def xxh64(data, seed):
    n = len(data)
    i = 0
    if n >= 32:
        v = [(seed + P64[0] + P64[1]) & M64, (seed + P64[1]) & M64, seed & M64, (seed - P64[0]) & M64]
        while i + 32 <= n:
            for k in range(4):
                v[k] = xxh64_round(v[k], int.from_bytes(data[i + 8 * k : i + 8 * k + 8], "little"))
            i += 32
        h = (rotl(v[0], 1, 64) + rotl(v[1], 7, 64) + rotl(v[2], 12, 64) + rotl(v[3], 18, 64)) & M64
        for k in range(4):
            h ^= xxh64_round(0, v[k])
            h = (h * P64[0] + P64[3]) & M64
    else:
        h = (seed + P64[4]) & M64
    h = (h + n) & M64
    while i + 8 <= n:
        h ^= xxh64_round(0, int.from_bytes(data[i : i + 8], "little"))
        h = (rotl(h, 27, 64) * P64[0] + P64[3]) & M64
        i += 8
    if i + 4 <= n:
        h ^= (int.from_bytes(data[i : i + 4], "little") * P64[0]) & M64
        h = (rotl(h, 23, 64) * P64[1] + P64[2]) & M64
        i += 4
    while i < n:
        h ^= (data[i] * P64[4]) & M64
        h = (rotl(h, 11, 64) * P64[0]) & M64
        i += 1
    h ^= h >> 33
    h = (h * P64[1]) & M64
    h ^= h >> 29
    h = (h * P64[2]) & M64
    h ^= h >> 32
    return h


def checksum_lines(inputs):
    lines = []
    for name, data in sorted(inputs.items()):
        stem = name.removesuffix(".bin")
        assert zlib.crc32(data) == crc_reflected(data, 0xEDB88320, 32)
        lines.append(f"crc32_{stem}|crc32|{name}|{zlib.crc32(data):08x}")
        lines.append(f"crc32c_{stem}|crc32c|{name}|{crc32c(data):08x}")
        lines.append(f"adler32_{stem}|adler32|{name}|{zlib.adler32(data):08x}")
        lines.append(f"crc64_{stem}|crc64|{name}|{crc64(data):016x}")
        for seed in (0, 2654435761):
            lines.append(f"xxh32_{stem}_{seed}|xxh32:{seed}|{name}|{xxh32(data, seed):08x}")
            lines.append(f"xxh64_{stem}_{seed}|xxh64:{seed}|{name}|{xxh64(data, seed):016x}")
    # Published answers, so the implementations above are anchored too.
    published = {
        "crc32": (b"123456789", 0xCBF43926),
        "crc32c": (b"123456789", 0xE3069283),
        "crc64": (b"123456789", 0x995DC9BBDF1939FA),
        "xxh32": (b"", 0x02CC5D05),
        "xxh64": (b"", 0xEF46DB3751D8E999),
    }
    assert crc_reflected(b"123456789", 0xEDB88320, 32) == published["crc32"][1]
    assert crc32c(b"123456789") == published["crc32c"][1]
    assert crc64(b"123456789") == published["crc64"][1]
    assert xxh32(b"", 0) == published["xxh32"][1]
    assert xxh64(b"", 0) == published["xxh64"][1]
    return lines


# ---- vectors --------------------------------------------------------------------------------------------------------

# The inputs every codec is tried on, and the larger set the main variants of each codec are tried on.
SMALL = ["empty.bin", "one.bin"]
ALL = ["empty.bin", "one.bin", "text.bin", "zeros.bin", "random.bin", "mixed.bin", "x86.bin"]


def gzip_command(data, level, name):
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / name
        path.write_bytes(data)
        return subprocess.run(["gzip", f"-{level}", "-c", "--no-name", str(path)], check=True, capture_output=True).stdout


def deflate64_7z(data):
    """The raw Deflate64 stream 7-Zip writes for `data`, taken out of a zip entry."""
    with tempfile.TemporaryDirectory() as tmp:
        (Path(tmp) / "f").write_bytes(data)
        subprocess.run(["7z", "a", "-bd", "-tzip", "-mm=Deflate64", "-mx=9", "out.zip", "f"], cwd=tmp, check=True,
                       capture_output=True)
        archive = Path(tmp) / "out.zip"
        with zipfile.ZipFile(archive) as z:
            info = z.infolist()[0]
        assert info.compress_type == 9, "7-Zip did not use Deflate64"
        raw = archive.read_bytes()
        name_len, extra_len = int.from_bytes(raw[info.header_offset + 26:info.header_offset + 28], "little"), \
            int.from_bytes(raw[info.header_offset + 28:info.header_offset + 30], "little")
        start = info.header_offset + 30 + name_len + extra_len
        return raw[start:start + info.compress_size]


def make_vectors(inputs):
    import brotli
    import lz4.block
    import lz4.frame
    import ncompress
    import snappy
    import zstandard

    def zstd(data, level, checksum=True, content_size=True):
        params = zstandard.ZstdCompressionParameters.from_level(level, write_checksum=checksum, write_content_size=content_size)
        return zstandard.ZstdCompressor(compression_params=params).compress(data)

    def xz(data, preset=6, check=lzma.CHECK_CRC64, filters=None):
        return lzma.compress(data, format=lzma.FORMAT_XZ, check=check, preset=None if filters else preset, filters=filters)

    def raw_deflate(data, level):
        c = zlib.compressobj(level, zlib.DEFLATED, -15)
        return c.compress(data) + c.flush()

    # (vector suffix, codec, encoder, inputs)
    variants = [
        ("gz1", "gzip", lambda d: gzip.compress(d, 1, mtime=0), ALL),
        ("gz9", "gzip", lambda d: gzip.compress(d, 9, mtime=0), ALL),
        ("gzcmd", "gzip", lambda d: gzip_command(d, 6, "named.txt"), ["text.bin"]),
        ("gzmulti", "gzip", lambda d: gzip.compress(d[: len(d) // 2], 6, mtime=0) + gzip.compress(d[len(d) // 2 :], 6, mtime=0), ["text.bin", "one.bin"]),
        ("zlib0", "zlib", lambda d: zlib.compress(d, 0), ["text.bin", "empty.bin"]),
        ("zlib1", "zlib", lambda d: zlib.compress(d, 1), ALL),
        ("zlib9", "zlib", lambda d: zlib.compress(d, 9), ALL),
        ("deflate6", "deflate", lambda d: raw_deflate(d, 6), ALL),
        ("d64", "deflate64", deflate64_7z, ["text.bin", "zeros.bin", "mixed.bin", "x86.bin", "far.bin"]),
        ("zst1", "zstd", lambda d: zstd(d, 1), ALL),
        ("zst3", "zstd", lambda d: zstd(d, 3, checksum=False), ALL),
        ("zst19", "zstd", lambda d: zstd(d, 19), ALL),
        ("zstnosize", "zstd", lambda d: zstd(d, 5, content_size=False), ["text.bin", "mixed.bin"]),
        ("zstmulti", "zstd", lambda d: zstd(d[:15000], 3) + b"\x50\x2a\x4d\x18\x04\x00\x00\x00skip" + zstd(d[15000:], 7), ["text.bin"]),
        ("lz4", "lz4", lambda d: lz4.frame.compress(d), ALL),
        ("lz4hc", "lz4", lambda d: lz4.frame.compress(d, compression_level=12, content_checksum=True, store_size=True), ALL),
        ("lz4linked", "lz4", lambda d: lz4.frame.compress(d, block_linked=True, block_checksum=True, block_size=lz4.frame.BLOCKSIZE_MAX64KB), ["text.bin", "mixed.bin"]),
        ("lz4block", "lz4block", lambda d: lz4.block.compress(d, store_size=False), ALL),
        ("snappy", "snappy", lambda d: snappy.compress(d), ALL),
        # python-snappy writes nothing at all for empty data; a framed stream is at least its identifier chunk.
        ("sz", "snappyframed", lambda d: snappy.StreamCompressor().add_chunk(d) if d else b"\xff\x06\x00\x00sNaPpY", ALL),
        ("br0", "brotli", lambda d: brotli.compress(d, quality=0), ALL),
        ("br5", "brotli", lambda d: brotli.compress(d, quality=5, lgwin=16), ALL),
        ("br11", "brotli", lambda d: brotli.compress(d, quality=11, lgwin=22), ALL),
        ("brtext", "brotli", lambda d: brotli.compress(d, mode=brotli.MODE_TEXT, quality=9, lgwin=10), ["text.bin"]),
        ("xz0", "xz", lambda d: xz(d, 0), ALL),
        ("xz6", "xz", lambda d: xz(d, 6), ALL),
        ("xz9e", "xz", lambda d: xz(d, 9 | lzma.PRESET_EXTREME, lzma.CHECK_SHA256), ["text.bin", "x86.bin"]),
        ("xzcrc32", "xz", lambda d: xz(d, 3, lzma.CHECK_CRC32), ["text.bin"]),
        ("xznone", "xz", lambda d: xz(d, 3, lzma.CHECK_NONE), ["text.bin"]),
        ("xzx86", "xz", lambda d: xz(d, filters=[{"id": lzma.FILTER_X86}, {"id": lzma.FILTER_LZMA2, "preset": 6}]), ["x86.bin"]),
        ("xzdelta", "xz", lambda d: xz(d, filters=[{"id": lzma.FILTER_DELTA, "dist": 4}, {"id": lzma.FILTER_LZMA2, "preset": 6}]), ["mixed.bin"]),
        ("xzmulti", "xz", lambda d: xz(d[:15000], 1) + xz(d[15000:], 6), ["text.bin"]),
        ("lzma", "lzma", lambda d: lzma.compress(d, format=lzma.FORMAT_ALONE), ALL),
        ("bz1", "bzip2", lambda d: bz2.compress(d, 1), ALL),
        ("bz9", "bzip2", lambda d: bz2.compress(d, 9), ALL),
        ("bzmulti", "bzip2", lambda d: bz2.compress(d[:15000]) + bz2.compress(d[15000:]), ["text.bin"]),
        ("Z", "lzw", lambda d: ncompress.compress(d), ALL),
    ]
    vectors = {}
    lines = []
    for suffix, codec, encode, names in variants:
        for name in names:
            stem = name.removesuffix(".bin")
            file = f"{stem}.{suffix}"
            vectors[file] = encode(inputs[name])
            lines.append(f"{stem}_{suffix}|{codec}|{name}|{file}")

    # Damaged vectors: each must be rejected, never decoded to something.
    text = inputs["text.bin"][:12000]

    def flip(data, at):
        data = bytearray(data)
        data[at] ^= 0x01
        return bytes(data)

    damaged = [
        ("bad_gzip_crc", "gzip", flip(gzip.compress(text, 6, mtime=0), -8)),
        ("bad_gzip_size", "gzip", flip(gzip.compress(text, 6, mtime=0), -1)),
        ("bad_gzip_truncated", "gzip", gzip.compress(text, 6, mtime=0)[:2000]),
        ("bad_gzip_magic", "gzip", flip(gzip.compress(text, 6, mtime=0), 0)),
        ("bad_zlib_adler", "zlib", flip(zlib.compress(text, 6), -1)),
        ("bad_zlib_header", "zlib", flip(zlib.compress(text, 6), 1)),
        ("bad_deflate_truncated", "deflate", raw_deflate(text, 6)[:-10]),
        ("bad_deflate64_truncated", "deflate64", deflate64_7z(text)[:-10]),
        ("bad_zstd_checksum", "zstd", flip(zstd(text, 3), -1)),
        ("bad_zstd_truncated", "zstd", zstd(text, 3)[:-20]),
        ("bad_lz4_checksum", "lz4", flip(lz4.frame.compress(text, content_checksum=True), -1)),
        ("bad_lz4_truncated", "lz4", lz4.frame.compress(text)[:-30]),
        ("bad_snappy_crc", "snappyframed", flip(snappy.StreamCompressor().add_chunk(text), 12)),
        ("bad_brotli_truncated", "brotli", brotli.compress(text, quality=5)[:-5]),
        ("bad_xz_crc", "xz", flip(xz(text, 3, lzma.CHECK_CRC32), -13)),
        ("bad_xz_truncated", "xz", xz(text, 3)[:-40]),
        ("bad_lzma_truncated", "lzma", lzma.compress(text, format=lzma.FORMAT_ALONE)[:-40]),
        ("bad_bzip2_crc", "bzip2", flip(bz2.compress(text, 9), -3)),
        ("bad_bzip2_truncated", "bzip2", bz2.compress(text, 9)[:-100]),
        ("bad_lzw_magic", "lzw", flip(ncompress.compress(text), 0)),
    ]
    for name, codec, data in damaged:
        file = f"{name}.bad"
        vectors[file] = data
        lines.append(f"{name}|{codec}|!error|{file}")
    return vectors, lines


# ---- the check ------------------------------------------------------------------------------------------------------

STDLIB_DECODERS = {
    "gzip": gzip.decompress,
    "zlib": zlib.decompress,
    "deflate": lambda d: zlib.decompress(d, -15),
    "bzip2": bz2.decompress,
    "xz": lambda d: lzma.decompress(d, format=lzma.FORMAT_XZ),
    "lzma": lambda d: lzma.decompress(d, format=lzma.FORMAT_ALONE),
}


def sums_text(vectors):
    return "".join(f"{hashlib.sha256(data).hexdigest()}  {name}\n" for name, data in sorted(vectors.items()))


def check(inputs):
    problems = []
    for name, data in inputs.items():
        path = INPUTS / name
        if not path.is_file() or path.read_bytes() != data:
            problems.append(f"inputs/{name} is not the input this script makes")
    extra = {p.name for p in INPUTS.iterdir()} - set(inputs)
    if extra:
        problems.append(f"inputs/ has files this script does not make: {sorted(extra)}")
    expected_kat = "\n".join(checksum_lines(inputs)) + "\n"
    if (HERE / "checksums.kat").read_text() != expected_kat:
        problems.append("checksums.kat is not the file this script makes")

    on_disk = {p.name: p.read_bytes() for p in VECTORS.iterdir()}
    if (HERE / "SHA256SUMS").read_text() != sums_text(on_disk):
        problems.append("SHA256SUMS does not match the files in vectors/")
    listed = set()
    for line in (HERE / "vectors.txt").read_text().splitlines():
        if not line or line.startswith("#"):
            continue
        name, codec, input_name, file = line.split("|")
        listed.add(file)
        if file not in on_disk:
            problems.append(f"vectors.txt names a missing file: {file}")
            continue
        decode = STDLIB_DECODERS.get(codec)
        if decode is None:
            continue
        try:
            got = decode(on_disk[file])
        except Exception:
            got = None
        if input_name == "!error":
            if got is not None:
                problems.append(f"{name}: the standard library decoded a vector that should be damaged")
        elif got != inputs[input_name]:
            problems.append(f"{name}: the standard library does not decode it to {input_name}")
    if listed != set(on_disk):
        problems.append(f"vectors.txt and vectors/ disagree: {sorted(listed ^ set(on_disk))[:10]}")
    return problems


def main():
    inputs = make_inputs()
    if sys.argv[1:] == ["--check"]:
        problems = check(inputs)
        for problem in problems:
            print(problem)
        sys.exit(1 if problems else 0)
    INPUTS.mkdir(exist_ok=True)
    VECTORS.mkdir(exist_ok=True)
    for path in list(INPUTS.iterdir()) + list(VECTORS.iterdir()):
        path.unlink()
    for name, data in inputs.items():
        (INPUTS / name).write_bytes(data)
    (HERE / "checksums.kat").write_text("\n".join(checksum_lines(inputs)) + "\n")
    vectors, lines = make_vectors(inputs)
    for name, data in vectors.items():
        (VECTORS / name).write_bytes(data)
    header = "# name|codec|input|file: decode vectors/<file> as <codec>; it must equal inputs/<input> (`!error`: it must fail).\n"
    (HERE / "vectors.txt").write_text(header + "\n".join(lines) + "\n")
    (HERE / "SHA256SUMS").write_text(sums_text(vectors))
    print(f"wrote {len(inputs)} inputs, {len(vectors)} vectors")
    problems = check(inputs)
    for problem in problems:
        print(problem)
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
