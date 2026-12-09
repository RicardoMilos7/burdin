#!/usr/bin/env python3
"""Writes the fixtures of the `archive` official package (issue #265; spec/archive.md, ARC15).

    python3 tests/archive/regenerate.py --rar <rar 7> --rar6 <rar 6>   write every archive (needs the reference tools)
    python3 tests/archive/regenerate.py --check                         fail (status 1) when the committed fixtures are
                                                                        not the ones described here

No archive is made by the package under test. A fixed tree of files (`make_tree`, from a fixed linear congruential
generator, so it is the same on every machine) is packed by the reference tools: Info-ZIP `zip`, 7-Zip, Python's
`zipfile` and `tarfile`, GNU `tar`, `pyppmd` (7-Zip's PPMd as a Python module, for the restore method 7-Zip never
chooses), and RAR (version 7 for RAR 5 archives, version 6 for RAR 4 archives, the last version that writes them with
`-ma4`). RAR is not free software and is not needed by the check: it is needed only to write the RAR fixtures again.
One archive is written here: `rar5-arm.rar` holds a RAR 5 block that uses the ARM filter, encoded by `rar5_arm_block`
from RARLAB's description of the format, since no RAR version offers a way to make RAR choose that filter.

`expected.txt` has one line per file an archive must unpack to, `archive|path|size|sha256`, unpacked with the password
of the archive's `archive|!password|<password>` line when it has one. `archive|!part|<file>` names another volume of a
multi-volume archive (the runner finds it from the first). `archive|!error|<text>` is an unpacking without a password
and `archive|!error|<text>|<password>` one with that password, which must fail with an error whose message contains
`<text>`. `SHA256SUMS` records every archive, since the tools write timestamps and versions that change from run to
run.

`--check` needs only the standard library: it checks that `expected.txt` describes exactly the files `make_tree` makes
(so it never drifts from the tree), that `SHA256SUMS` matches `archives/`, and it opens every zip and tar archive with
`zipfile` and `tarfile` and compares what they hold with `expected.txt`.
"""

import argparse
import hashlib
import io
import math
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import zipfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
ARCHIVES = HERE / "archives"
MTIME = 1700000000


class Lcg:
    def __init__(self, seed):
        self.state = seed

    def next(self):
        self.state = (self.state * 6364136223846793005 + 1442695040888963407) % 2**64
        return self.state >> 33


WORDS = (
    "archive entry header member directory file name size time mode link central record stream block window "
    "the of and to in is was that for it with as on be at by had are but from or have an they which one you were"
).split()


def make_text(size, seed):
    rng = Lcg(seed)
    out = bytearray()
    while len(out) < size:
        out += WORDS[rng.next() % len(WORDS)].encode()
        out += b".\n" if rng.next() % 12 == 0 else b" "
    return bytes(out[:size])


def make_x86(size, seed):
    rng = Lcg(seed)
    out = bytearray()
    while len(out) < size:
        if rng.next() % 4 == 0:
            out += bytes([0xE8]) + ((rng.next() % 8192 - 4096) % 2**32).to_bytes(4, "little")
        else:
            out += bytes([0x48, 0x89, 0xC0 + rng.next() % 64, 0x90][: 1 + rng.next() % 4])
    return bytes(out[:size])


def make_image(width, height):
    """24-bit pixels in rows: smooth gradients, which is what RAR's RGB filter is for."""
    out = bytearray()
    for y in range(height):
        for x in range(width):
            out += bytes([(x * 4) & 0xFF, (y * 5) & 0xFF, ((x + y) * 3) & 0xFF])
    return bytes(out)


def make_audio(samples):
    """16-bit little-endian stereo samples of two sine waves, which is what RAR's audio filter is for."""
    out = bytearray()
    for i in range(samples):
        left = int(12000 * math.sin(i / 9.0))
        right = int(9000 * math.sin(i / 13.0))
        out += (left % 65536).to_bytes(2, "little") + (right % 65536).to_bytes(2, "little")
    return bytes(out)


# With its directories, longer than the 100 bytes of a tar header's name field: GNU tar writes a long-name entry, ustar
# splits it into the prefix field, and pax writes a `path` record.
LONG_NAME = "a-file-name-long-enough-that-a-tar-header-cannot-hold-it-with-its-directories-in-the-name-field.txt"


def make_big():
    """Files large enough to split over several volumes and to fill a 1 MB PPMd model: path -> bytes."""
    rng = Lcg(11)
    return {
        "big/noise.bin": bytes(rng.next() & 0xFF for _ in range(50000)),
        "big/text.txt": make_text(200000, 9),
    }


def make_arm(words):
    """ARM code as a linker leaves it: ordinary instructions, and BL instructions (top byte 0xEB) whose 24-bit word
    offsets are relative to the instruction, calling a fixed set of functions."""
    rng = Lcg(13)
    targets = sorted({rng.next() % words for _ in range(300)})
    ops = [0xE1A00000, 0xE2800001, 0xE5900000, 0xE5810004, 0xE3500000, 0xE12FFF1E, 0xE92D4010, 0xE8BD8010]
    out = bytearray()
    for i in range(words):
        if rng.next() % 6 == 0:
            target = targets[rng.next() % len(targets)]
            out += (0xEB000000 | ((target - (i + 2)) & 0xFFFFFF)).to_bytes(4, "little")
        else:
            out += (ops[rng.next() % len(ops)] | ((rng.next() % 16) << 12)).to_bytes(4, "little")
    return bytes(out)


def make_tree():
    """The files every archive holds: path -> bytes. Paths use `/`; directories are implied by the paths."""
    rng = Lcg(5)
    return {
        "tree/readme.txt": make_text(12000, 1),
        "tree/empty.txt": b"",
        "tree/zeros.bin": bytes(8000),
        "tree/data/x86.bin": make_x86(8000, 2),
        "tree/data/image.rgb": make_image(40, 40),
        "tree/data/audio.raw": make_audio(3000),
        "tree/data/random.bin": bytes(rng.next() & 0xFF for _ in range(2000)),
        "tree/ünïcode/日本語.txt": "名前はユニコードです。\n".encode() * 8,
        "tree/deep/a/b/c/" + LONG_NAME: make_text(500, 3),
    }


def all_files():
    """Every file an archive may hold, for the check: the tree, the big files, and the ARM code."""
    return {**make_tree(), **make_big(), "arm.bin": make_arm(4000)}


def sha(data):
    return hashlib.sha256(data).hexdigest()


def write_tree(root, tree):
    for path, data in tree.items():
        target = root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_bytes(data)
    for path in sorted(root.rglob("*"), reverse=True):
        os.utime(path, (MTIME, MTIME))


def run(args, cwd, stdout=None):
    subprocess.run(args, cwd=cwd, check=True, stdout=stdout or subprocess.DEVNULL)


# ---- the archives ---------------------------------------------------------------------------------------------------


class Bits:
    """Bits written most significant first, as RAR 5 reads them."""

    def __init__(self):
        self.out = bytearray()
        self.acc = 0
        self.n = 0

    def put(self, value, count):
        for k in range(count - 1, -1, -1):
            self.acc = (self.acc << 1) | ((value >> k) & 1)
            self.n += 1
            if self.n == 8:
                self.out.append(self.acc)
                self.acc = self.n = 0

    def finish(self):
        """The bytes, and how many bits of the last byte are used."""
        used = self.n or 8
        if self.n:
            self.out.append(self.acc << (8 - self.n))
        return bytes(self.out), used


def rar5_vint(value):
    out = bytearray()
    while True:
        low = value & 0x7F
        value >>= 7
        if value == 0:
            out.append(low)
            return bytes(out)
        out.append(low | 0x80)


def rar5_header(body):
    sized = rar5_vint(len(body)) + body
    return zlib_crc32(sized).to_bytes(4, "little") + sized


def zlib_crc32(data):
    import zlib

    return zlib.crc32(data) & 0xFFFFFFFF


def rar5_arm_block(data):
    """One RAR 5 compressed block that decodes to `data` through the ARM filter (filter type 3), from RARLAB's RAR 5
    technote: the 20 bit-length code lengths (codes 9 and 19 get one bit each), the 430 table lengths with them (the
    literals and symbol 256 nine bits each, the rest zero by runs of code 19), symbol 256 with the filter (start 0,
    the length, type 3), then each filtered byte as a 9-bit literal. The filter turns each BL's relative offset into
    the absolute one RAR stores; the decoder turns it back."""
    filtered = bytearray(data)
    for i in range(0, len(data) - 3, 4):
        if data[i + 3] == 0xEB:
            offset = (int.from_bytes(data[i:i + 3], "little") + i // 4) & 0xFFFFFF
            filtered[i:i + 3] = offset.to_bytes(3, "little")
    bits = Bits()
    for symbol in range(20):
        bits.put(1 if symbol in (9, 19) else 0, 4)
    for _ in range(257):
        bits.put(0, 1)  # code 9 (a length of 9)
    zeros = 306 - 257 + 64 + 16 + 44
    while zeros:
        run = min(zeros, 138)
        if zeros - run and zeros - run < 11:
            run = zeros - 11
        bits.put(1, 1)  # code 19: 11 + 7 bits of zeros
        bits.put(run - 11, 7)
        zeros -= run
    bits.put(256, 9)
    length = len(data)
    size = (length.bit_length() + 7) // 8
    bits.put(0, 2)
    bits.put(0, 8)
    bits.put(size - 1, 2)
    for k in range(size):
        bits.put((length >> (8 * k)) & 0xFF, 8)
    bits.put(3, 3)
    for b in filtered:
        bits.put(b, 9)
    body, used = bits.finish()
    size_bytes = len(body).to_bytes(3, "little")
    flags = 0x80 | 0x40 | (2 << 3) | (used - 1)
    check = 0x5A ^ flags ^ size_bytes[0] ^ size_bytes[1] ^ size_bytes[2]
    return bytes([flags, check]) + size_bytes + body


def rar5_arm_archive(name, data):
    """A RAR 5 archive with file `name` compressed (method 1, a 128 KB dictionary) as `rar5_arm_block`."""
    block = rar5_arm_block(data)
    main = rar5_header(rar5_vint(1) + rar5_vint(0) + rar5_vint(0))
    encoded = name.encode()
    body = (rar5_vint(2) + rar5_vint(2) + rar5_vint(len(block)) + rar5_vint(4) + rar5_vint(len(data))
            + rar5_vint(0o100644) + zlib_crc32(data).to_bytes(4, "little") + rar5_vint(1 << 7) + rar5_vint(1)
            + rar5_vint(len(encoded)) + encoded)
    end = rar5_header(rar5_vint(5) + rar5_vint(0) + rar5_vint(0))
    return b"Rar!\x1a\x07\x01\x00" + main + rar5_header(body) + block + end


def ppmd_zip(path, files, order, memory_mb, restore):
    """A zip archive whose entries are PPMd (method 98) streams written by `pyppmd`, with the end mark 7-Zip expects."""
    import struct

    import pyppmd

    props = (order - 1) | ((memory_mb - 1) << 4) | (restore << 12)
    body, central = b"", b""
    for name, data in files.items():
        encoder = pyppmd.Ppmd8Encoder(order, memory_mb << 20, restore)
        packed = struct.pack("<H", props) + encoder.encode(data) + encoder.flush(endmark=True)
        crc = zlib_crc32(data)
        n = name.encode()
        dos_time, dos_date = 0xB1AA, 0x576E  # 2023-11-14 22:13:20, MTIME as a UTC DOS time
        body_at = len(body)
        body += struct.pack("<IHHHHHIIIHH", 0x04034B50, 63, 0x800, 98, dos_time, dos_date, crc, len(packed), len(data),
                            len(n), 0) + n + packed
        central += struct.pack("<IHHHHHHIIIHHHHHII", 0x02014B50, 63, 63, 0x800, 98, dos_time, dos_date, crc,
                               len(packed), len(data), len(n), 0, 0, 0, 0, 0, body_at) + n
    end = struct.pack("<IHHHHIIH", 0x06054B50, 0, 0, len(files), len(files), len(central), len(body), 0)
    Path(path).write_bytes(body + central + end)


def py_zip(path, tree, method, force_zip64=False, names=None):
    with zipfile.ZipFile(path, "w", compression=method) as z:
        for name, data in (names or tree).items():
            info = zipfile.ZipInfo(name, date_time=(2023, 11, 14, 22, 13, 20))
            info.compress_type = method
            with z.open(info, "w", force_zip64=force_zip64) as f:
                f.write(data)


def py_tar(path, tree, fmt, extra=None):
    with tarfile.open(path, "w", format=fmt) as t:
        for name, data in tree.items():
            info = tarfile.TarInfo(name)
            info.size = len(data)
            info.mtime = MTIME
            info.mode = 0o644
            t.addfile(info, io.BytesIO(data))
        for info, data in extra or []:
            t.addfile(info, io.BytesIO(data) if data is not None else None)


def make_archives(rar7, rar6):
    tree = make_tree()
    big = make_big()
    expected = []
    every_file = {path: data for path, data in tree.items()}

    def holds(archive, files, password=None):
        if password:
            expected.append(f"{archive}|!password|{password}")
        for path, data in sorted(files.items()):
            expected.append(f"{archive}|{path}|{len(data)}|{sha(data)}")

    def fails(archive, text, password=None):
        expected.append(f"{archive}|!error|{text}" + (f"|{password}" if password else ""))

    def volumes(first):
        """The other volumes RAR wrote after `first`, for `!part` lines."""
        stem = first.split(".part")[0] if ".part" in first else first[: -len(".rar")]
        for path in sorted(ARCHIVES.iterdir()):
            if path.name != first and path.name.startswith(stem + ".") and path.name not in expected_names():
                expected.append(f"{first}|!part|{path.name}")

    def expected_names():
        return {line.split("|")[0] for line in expected}

    ARCHIVES.mkdir(exist_ok=True)
    for old in ARCHIVES.iterdir():
        old.unlink()
    with tempfile.TemporaryDirectory() as tmp:
        work = Path(tmp)
        write_tree(work, {**tree, **big})
        out = lambda name: str(ARCHIVES / name)
        gnu = ["--sort=name", f"--mtime=@{MTIME}", "--owner=0", "--group=0", "--numeric-owner"]

        # zip: Info-ZIP, 7-Zip, and Python, with every method the reader supports.
        run(["zip", "-q", "-r", out("infozip-deflate.zip"), "tree"], work)
        run(["zip", "-q", "-r", "-0", out("infozip-stored.zip"), "tree"], work)
        run(["zip", "-q", "-r", "-Z", "bzip2", out("infozip-bzip2.zip"), "tree"], work)
        with open(ARCHIVES / "infozip-stream.zip", "wb") as streamed:
            # Written to a pipe, so every entry has a data descriptor after its data.
            run(["sh", "-c", "zip -q -r - tree | cat"], work, stdout=streamed)
        run(["7z", "a", "-bd", "-tzip", "-mm=Deflate", "-mcu=on", out("7z-deflate.zip"), "tree"], work)
        run(["7z", "a", "-bd", "-tzip", "-mm=LZMA", "-mcu=on", out("7z-lzma.zip"), "tree"], work)
        py_zip(ARCHIVES / "py-deflate.zip", tree, zipfile.ZIP_DEFLATED)
        py_zip(ARCHIVES / "py-bzip2.zip", tree, zipfile.ZIP_BZIP2)
        py_zip(ARCHIVES / "py-lzma.zip", tree, zipfile.ZIP_LZMA)
        py_zip(ARCHIVES / "py-zip64.zip", tree, zipfile.ZIP_DEFLATED, force_zip64=True)
        py_zip(ARCHIVES / "py-zstd.zip", tree, zipfile.ZIP_ZSTANDARD)
        # Deflate64 and PPMd (variant I, restore method 0, from 7-Zip; method 1, cut-off, from pyppmd), with the big
        # files so the 1 MB model fills and is restarted or cut down.
        run(["7z", "a", "-bd", "-tzip", "-mm=Deflate64", out("7z-deflate64.zip"), "tree", "big"], work)
        run(["7z", "a", "-bd", "-tzip", "-mm=PPMd:mem=1m:o=8", out("7z-ppmd.zip"), "tree", "big"], work)
        ppmd_zip(ARCHIVES / "ppmd-cutoff.zip", {**tree, **big}, 16, 1, 1)
        for name in ["infozip-deflate", "infozip-stored", "infozip-bzip2", "infozip-stream", "7z-deflate", "7z-lzma",
                     "py-deflate", "py-bzip2", "py-lzma", "py-zip64", "py-zstd"]:
            holds(f"{name}.zip", every_file)
        for name in ["7z-deflate64", "7z-ppmd", "ppmd-cutoff"]:
            holds(f"{name}.zip", {**every_file, **big})

        # Encrypted zip: the traditional cipher (Info-ZIP, also streamed, and 7-Zip) and WinZip AES (7-Zip).
        run(["zip", "-q", "-r", "-P", "secret", out("infozip-crypto.zip"), "tree"], work)
        with open(ARCHIVES / "infozip-crypto-stream.zip", "wb") as streamed:
            run(["sh", "-c", "zip -q -r -P secret - tree | cat"], work, stdout=streamed)
        run(["7z", "a", "-bd", "-tzip", "-psecret", "-mem=ZipCrypto", out("7z-zipcrypto.zip"), "tree"], work)
        run(["7z", "a", "-bd", "-tzip", "-psecret", "-mem=AES128", out("7z-aes128.zip"), "tree"], work)
        run(["7z", "a", "-bd", "-tzip", "-psecret", "-mem=AES256", "-mm=LZMA", out("7z-aes256.zip"), "tree"], work)
        for name in ["infozip-crypto", "infozip-crypto-stream", "7z-zipcrypto", "7z-aes128", "7z-aes256"]:
            holds(f"{name}.zip", every_file, "secret")

        # tar: GNU tar in each of its formats, Python's tarfile, links, and a gzip-compressed tarball.
        for fmt in ["gnu", "oldgnu", "posix", "ustar"]:
            run(["tar", f"--format={fmt}", *gnu, "-cf", out(f"gnu-{fmt}.tar"), "tree"], work)
            holds(f"gnu-{fmt}.tar", every_file)
        run(["tar", "--format=posix", *gnu, "-czf", out("gnu-posix.tar.gz"), "tree"], work)
        holds("gnu-posix.tar.gz", every_file)
        py_tar(ARCHIVES / "py-gnu.tar", tree, tarfile.GNU_FORMAT)
        py_tar(ARCHIVES / "py-pax.tar", tree, tarfile.PAX_FORMAT)
        holds("py-gnu.tar", every_file)
        holds("py-pax.tar", every_file)
        hard = tarfile.TarInfo("tree/readme-again.txt")
        hard.type = tarfile.LNKTYPE
        hard.linkname = "tree/readme.txt"
        soft = tarfile.TarInfo("tree/readme-link.txt")
        soft.type = tarfile.SYMTYPE
        soft.linkname = "readme.txt"
        py_tar(ARCHIVES / "links.tar", tree, tarfile.PAX_FORMAT, [(hard, None), (soft, None)])
        # A hard link unpacks to a copy of its target; a symbolic link is skipped (spec/archive.md, ARC6).
        holds("links.tar", {**every_file, "tree/readme-again.txt": tree["tree/readme.txt"]})

        # RAR 5 (RAR 7) and RAR 4 (RAR 6, `-ma4`): each compression level, solid archives, BLAKE2sp hashes, PPMd,
        # and each RAR 2.9 filter forced on (`-mc<x>+`; `-mct-` keeps PPMd off so the LZ filters are used).
        rars = [
            ("rar5-m1.rar", rar7, ["-m1"]),
            ("rar5-m3.rar", rar7, ["-m3"]),
            ("rar5-m5-solid.rar", rar7, ["-m5", "-s"]),
            ("rar5-blake2.rar", rar7, ["-m3", "-htb"]),
            ("rar5-stored.rar", rar7, ["-m0"]),
            ("rar4-m3.rar", rar6, ["-ma4", "-m3", "-mct-"]),
            ("rar4-m5-solid.rar", rar6, ["-ma4", "-m5", "-s", "-mct-"]),
            ("rar4-ppmd.rar", rar6, ["-ma4", "-mct+"]),
            ("rar4-ppmd-solid.rar", rar6, ["-ma4", "-mct+", "-s"]),
            ("rar4-delta.rar", rar6, ["-ma4", "-mcd+", "-mct-"]),
            ("rar4-x86.rar", rar6, ["-ma4", "-mce+", "-mct-"]),
            ("rar4-audio.rar", rar6, ["-ma4", "-mca+", "-mct-"]),
            ("rar4-rgb.rar", rar6, ["-ma4", "-mcc+", "-mct-"]),
            ("rar4-stored.rar", rar6, ["-ma4", "-m0"]),
        ]
        for name, tool, options in rars:
            run([tool, "a", "-idq", "-tsm", "-tsc-", "-tsa-", *options, out(name), "tree"], work)
            holds(name, every_file)

        # Encrypted RAR: entries (`-p`) and headers too (`-hp`), in both formats; RAR 5 with checksums turned into
        # MACs (its default) and with BLAKE2sp hashes.
        encrypted = [
            ("rar5-encrypted.rar", rar7, ["-psecret", "-m3"]),
            ("rar5-encrypted-blake2.rar", rar7, ["-psecret", "-m3", "-htb"]),
            ("rar5-encrypted-headers.rar", rar7, ["-hpsecret", "-m5", "-s"]),
            ("rar4-encrypted.rar", rar6, ["-ma4", "-psecret", "-m3", "-mct-"]),
            ("rar4-encrypted-headers.rar", rar6, ["-ma4", "-hpsecret", "-m5", "-s", "-mct-"]),
        ]
        for name, tool, options in encrypted:
            run([tool, "a", "-idq", "-tsm", "-tsc-", "-tsa-", *options, out(name), "tree"], work)
            holds(name, every_file, "secret")

        # Multi-volume RAR (`-v`), in both formats and both naming schemes, plain and encrypted; the big files split.
        volume_sets = [
            ("rar5-volumes", rar7, ["-m3", "-v30k"], None),
            ("rar5-volumes-encrypted", rar7, ["-hpsecret", "-m5", "-s", "-v30k"], "secret"),
            ("rar4-volumes", rar6, ["-ma4", "-m3", "-mct-", "-v30k"], None),
            ("rar4-volumes-old-names", rar6, ["-ma4", "-m3", "-mct-", "-vn", "-v30k"], None),
            ("rar4-volumes-encrypted", rar6, ["-ma4", "-psecret", "-m3", "-mct-", "-v30k"], "secret"),
        ]
        for stem, tool, options, password in volume_sets:
            run([tool, "a", "-idq", "-tsm", "-tsc-", "-tsa-", *options, out(f"{stem}.rar"), "tree", "big"], work)
            first = sorted(p.name for p in ARCHIVES.iterdir() if p.name.startswith(stem + ".") and
                           (p.name.endswith(".rar")))[0]
            holds(first, {**every_file, **big}, password)
            volumes(first)

        # The ARM filter, which no RAR version can be made to choose: a block encoded here (see `rar5_arm_block`).
        arm = make_arm(4000)
        (ARCHIVES / "rar5-arm.rar").write_bytes(rar5_arm_archive("arm.bin", arm))
        holds("rar5-arm.rar", {"arm.bin": arm})

        # Damaged and refused archives.
        def flip_in(name, data, needle):
            blob = bytearray((ARCHIVES / name).read_bytes())
            at = bytes(blob).index(needle)
            blob[at + len(needle) // 2] ^= 0x20
            return bytes(blob)

        readme = tree["tree/readme.txt"]
        needle = readme[1000:1040]
        (ARCHIVES / "bad-crc.zip").write_bytes(flip_in("infozip-stored.zip", readme, needle))
        fails("bad-crc.zip", "checksum")
        (ARCHIVES / "bad-crc5.rar").write_bytes(flip_in("rar5-stored.rar", readme, needle))
        fails("bad-crc5.rar", "checksum")
        (ARCHIVES / "bad-crc4.rar").write_bytes(flip_in("rar4-stored.rar", readme, needle))
        fails("bad-crc4.rar", "checksum")
        evil = {"tree/ok.txt": b"fine\n", "../evil.txt": b"outside\n"}
        py_zip(ARCHIVES / "traversal.zip", tree, zipfile.ZIP_DEFLATED, names=evil)
        fails("traversal.zip", "unsafe path")
        py_tar(ARCHIVES / "traversal.tar", evil, tarfile.PAX_FORMAT)
        fails("traversal.tar", "unsafe path")
        blob = bytearray((ARCHIVES / "gnu-ustar.tar").read_bytes())
        blob[10] ^= 0x01  # inside the first header's name, so its checksum no longer matches
        (ARCHIVES / "bad-header.tar").write_bytes(bytes(blob))
        fails("bad-header.tar", "corrupt tar")
        (ARCHIVES / "truncated.tar").write_bytes((ARCHIVES / "gnu-ustar.tar").read_bytes()[:15000])
        fails("truncated.tar", "truncated tar")
        # Encrypted archives without the password, and with a wrong one.
        for name in ["7z-zipcrypto.zip", "7z-aes256.zip", "rar5-encrypted.rar", "rar4-encrypted.rar"]:
            fails(name, "needs a password")
            fails(name, "the password does not open", "wrong")
        for name in ["rar5-encrypted-headers.rar", "rar4-encrypted-headers.rar"]:
            fails(name, "`the headers` needs a password")
            fails(name, "the password does not open `the headers`", "wrong")

    header = "# archive|path|size|sha256: unpacking archives/<archive> gives this file (with the `!password`); `!part`: another volume; `!error|<text>[|<password>]`: unpacking fails with <text>.\n"
    (HERE / "expected.txt").write_text(header + "\n".join(expected) + "\n", encoding="utf-8", newline="\n")
    (HERE / "SHA256SUMS").write_text(sums_text(), encoding="utf-8", newline="\n")


def sums_text():
    return "".join(f"{sha(p.read_bytes())}  {p.name}\n" for p in sorted(ARCHIVES.iterdir()))


# ---- the check ------------------------------------------------------------------------------------------------------


def expected_by_archive():
    """(archive -> {path: (size, sha256)}, archive -> password, archive -> [other volumes], [(archive, text, password)])."""
    files, passwords, parts, errors = {}, {}, {}, []
    for line in (HERE / "expected.txt").read_text(encoding="utf-8").splitlines():
        if not line or line.startswith("#"):
            continue
        fields = line.split("|")
        if fields[1] == "!error":
            errors.append((fields[0], fields[2], fields[3] if len(fields) > 3 else None))
        elif fields[1] == "!password":
            passwords[fields[0]] = fields[2]
        elif fields[1] == "!part":
            parts.setdefault(fields[0], []).append(fields[2])
        else:
            files.setdefault(fields[0], {})[fields[1]] = (int(fields[2]), fields[3])
    return files, passwords, parts, errors


def read_with_stdlib(path, password=None):
    """path -> bytes of every regular file, or None when the standard library cannot read the archive."""
    name = path.name
    try:
        if name.endswith(".zip"):
            with zipfile.ZipFile(path) as z:
                if password:
                    z.setpassword(password.encode())
                return {i.filename: z.read(i) for i in z.infolist() if not i.is_dir()}
        if name.endswith(".tar") or name.endswith(".tar.gz"):
            with tarfile.open(path) as t:
                out = {}
                for m in t.getmembers():
                    if m.isfile() or m.islnk():
                        out[m.name] = t.extractfile(m).read()
                return out
    except (NotImplementedError, RuntimeError, zipfile.BadZipFile) as failure:
        if "compression" in str(failure) or "encrypted" in str(failure) or isinstance(failure, NotImplementedError):
            return None
        raise
    return None


def check():
    problems = []
    tree = all_files()
    files, passwords, parts, errors = expected_by_archive()
    on_disk = {p.name for p in ARCHIVES.iterdir()}
    if (HERE / "SHA256SUMS").read_text(encoding="utf-8") != sums_text():
        problems.append("SHA256SUMS does not match the files in archives/")
    named = set(files) | {e[0] for e in errors} | {v for vs in parts.values() for v in vs}
    if named != on_disk:
        problems.append(f"expected.txt and archives/ disagree: {sorted(named ^ on_disk)}")
    for archive, text, password in errors:
        if archive not in files and archive not in on_disk:
            problems.append(f"expected.txt: the refused archive {archive} is missing")
    for archive, members in files.items():
        for path, (size, digest) in members.items():
            source = tree.get(path, tree["tree/readme.txt"] if path == "tree/readme-again.txt" else None)
            if source is None or len(source) != size or sha(source) != digest:
                problems.append(f"expected.txt: {archive} lists {path}, which is not a file of make_tree")
        if not (ARCHIVES / archive).is_file():
            continue
        held = read_with_stdlib(ARCHIVES / archive, passwords.get(archive))
        if held is None:
            continue
        got = {p: (len(d), sha(d)) for p, d in held.items()}
        if got != members:
            problems.append(f"{archive}: the standard library reads {sorted(set(got) ^ set(members))[:5]} differently")
    # The hand-encoded ARM block is the one this script writes.
    arm = make_arm(4000)
    if (ARCHIVES / "rar5-arm.rar").read_bytes() != rar5_arm_archive("arm.bin", arm):
        problems.append("rar5-arm.rar is not the archive rar5_arm_archive writes")
    return problems


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--rar", help="RAR 7 or later, for RAR 5 archives")
    parser.add_argument("--rar6", help="RAR 6, for RAR 4 archives (-ma4)")
    options = parser.parse_args()
    if not options.check:
        if not options.rar or not options.rar6:
            parser.error("writing the fixtures needs --rar and --rar6")
        make_archives(options.rar, options.rar6)
        print(f"wrote {len(list(ARCHIVES.iterdir()))} archives")
    problems = check()
    for problem in problems:
        print(problem)
    sys.exit(1 if problems else 0)


if __name__ == "__main__":
    main()
