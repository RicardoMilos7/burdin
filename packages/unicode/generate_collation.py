"""Generate DUCET 15.1.0 and the UTF-8 subset of the official UCA order tests.

Run with Python 3, an unpacked UCD directory, allkeys.txt and CollationTest.zip.
No host Unicode library or network access is required. See LICENSE-UNICODE.txt.
"""
from pathlib import Path
import itertools
import re
import struct
import sys
import zipfile
import zlib


HERE = Path(__file__).resolve().parent
TABLE = HERE / "src/tables/collation.bin"
TESTS = HERE.parents[1] / "tests/s3_unicode/collation/src"
PAGE = 128
CE = re.compile(r"\[([.*])([0-9A-F]+)\.([0-9A-F]+)\.([0-9A-F]+)\]")


def bounds(span):
    ends = span.split("..")
    return int(ends[0], 16), int(ends[-1], 16) + 1


def properties(source, name):
    for line in source.read_text(encoding="utf-8").splitlines():
        content = line.partition("#")[0].strip()
        if content:
            span, prop = content.split(";")
            if prop.strip() == name:
                yield bounds(span.strip())


def implicit_ranges(ucd, directives):
    # UTS #10, Table 16. @implicitweights includes unassigned positions, but
    # only assigned characters in these blocks receive siniform weights.
    unassigned = {cp for lo, hi in properties(ucd / "extracted/DerivedGeneralCategory.txt", "Cn")
                  for cp in range(lo, hi) if 0x17000 <= cp <= 0x1B2FF}
    bases = {}
    ranges = []
    for lo, hi, base in directives:
        offset = bases.setdefault(base, lo)
        for assigned, group in itertools.groupby(range(lo, hi), key=lambda cp: cp not in unassigned):
            if assigned:
                values = list(group)
                ranges.append((values[0], values[-1] + 1, base, offset))
    for lo, hi in properties(ucd / "PropList.txt", "Unified_Ideograph"):
        # Zero offset selects the Han algorithm, including the high CP bits.
        core = 0x4E00 <= lo < hi <= 0xA000 or 0xF900 <= lo < hi <= 0xFB00
        ranges.append((lo, hi, 0xFB40 if core else 0xFB80, 0))
    return sorted(ranges)


def element(marker, primary, secondary, tertiary):
    p, s, t = (int(value, 16) for value in (primary, secondary, tertiary))
    assert p <= 0xFFFF and s <= 0x3FF and t <= 0x1F
    return (p << 16) | (s << 6) | (t << 1) | (marker == "*")


def generate(ucd, allkeys):
    if "Version 15.1.0" not in (ucd / "ReadMe.txt").read_text(encoding="utf-8"):
        raise ValueError("expected UCD 15.1.0")
    lines = allkeys.read_text(encoding="utf-8").splitlines()
    if "@version 15.1.0" not in lines:
        raise ValueError("expected DUCET 15.1.0")
    entries, directives = {}, []
    for line in lines:
        content = line.partition("#")[0].strip()
        if content.startswith("@implicitweights"):
            span, base = content.split(";")
            directives.append((*bounds(span.split()[1]), int(base, 16)))
        elif content and not content.startswith("@"):
            chars, mapping = content.split(";")
            key = tuple(int(cp, 16) for cp in chars.split())
            elements = tuple(element(*parts) for parts in CE.findall(mapping))
            assert 1 <= len(key) <= 3 and 1 <= len(elements) <= 31
            assert not CE.sub("", mapping).strip() and key not in entries
            entries[key] = elements
    assert len(entries) == 34198
    contractions = sorted(k for k in entries if len(k) > 1)
    prefixes = {k[:i] for k in contractions for i in range(1, len(k))}
    assert all(k[:1] in entries and 0 not in k for k in contractions)
    assert all(max(k) >= 128 for k in contractions)  # ASCII-only fast path.
    implicit = implicit_ranges(ucd, directives)

    # Top bit clear: one inlined element. Otherwise bits 0..23 address an
    # interned sequence, bits 24..28 give its length, bit 30 marks a prefix.
    # A missing entry is distinct from a single all-zero (ignorable) element.
    pages = sorted({0} | {k[0] // PAGE for k in entries})
    index = {page: n + 1 for n, page in enumerate(pages)}
    directory = bytearray()
    for page in range(0x110000 // PAGE):
        directory += struct.pack("<H", index.get(page, 0))
    records = bytearray(b"\xff" * (4 * PAGE * (len(pages) + 1)))
    start = 12 + len(directory) + len(records)
    pool_start = start + 16 * (len(contractions) + len(implicit))
    pool, offsets = bytearray(), {}

    def descriptor(key):
        elements = entries[key]
        if len(elements) == 1 and elements[0] < 0x80000000 and key not in prefixes:
            return elements[0]
        if elements not in offsets:
            offsets[elements] = pool_start + len(pool)
            pool.extend(struct.pack(f"<{len(elements)}I", *elements))
        assert offsets[elements] < 1 << 24
        return 0x80000000 | ((key in prefixes) << 30) | (len(elements) << 24) | offsets[elements]

    for key in sorted(entries):
        if len(key) == 1:
            page, slot = divmod(key[0], PAGE)
            struct.pack_into("<I", records, 4 * (index[page] * PAGE + slot), descriptor(key))
    extra = bytearray()
    for key in contractions:
        extra += struct.pack("<4I", key[0], key[1], key[2] if len(key) == 3 else 0, descriptor(key))
    for row in implicit:
        extra += struct.pack("<4I", *row)
    header = struct.pack("<3I", start, len(contractions), len(implicit))
    TABLE.write_bytes(header + directory + records + extra + pool)


def order_tests(archive, name):
    source = archive.read(f"CollationTest/CollationTest_{name}_SHORT.txt").decode("utf-8")
    if "# UCA Version: 15.1.0" not in source:
        raise ValueError("expected CollationTest.zip 15.1.0")
    rows, skipped = [], 0
    for line in source.splitlines():
        key = tuple(int(cp, 16) for cp in line.partition("#")[0].split())
        if not key:
            continue
        if any(0xD800 <= cp <= 0xDFFF for cp in key):
            skipped += 1  # Isolated UTF-16 surrogates cannot appear in a Carrot str.
            continue
        rows.append(key)
    assert skipped == 30
    # Split each column into low, middle and high octets before compressing.
    # Do not reorder rows: the expected result is adjacent non-decreasing keys.
    columns = max(map(len, rows))
    encoded = bytearray(struct.pack("<IB", len(rows), columns))
    encoded.extend(map(len, rows))
    for i in range(columns):
        values = [row[i] for row in rows if i < len(row)]
        encoded += struct.pack("<I", len(values))
        for shift in (0, 8, 16):
            encoded.extend((cp >> shift) & 255 for cp in values)
    (TESTS / f"{name.lower()}.zlib").write_bytes(zlib.compress(encoded, 9))


if __name__ == "__main__":
    ucd, allkeys, tests = map(Path, sys.argv[1:])
    generate(ucd, allkeys)
    TESTS.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(tests) as archive:
        for name in ("NON_IGNORABLE", "SHIFTED"):
            order_tests(archive, name)
