"""Regenerate the embedded Unicode 15.1 tables and corresponding conformance vectors.

Run with Python 3 and an unpacked UCD directory as the sole argument. No host
Unicode implementation or network access participates in the build. Data and
derived fixtures are distributed under LICENSE-UNICODE.txt.
"""
from pathlib import Path
import bz2
import struct
import sys
import zlib

UCD = Path(sys.argv[1])
HERE = Path(__file__).resolve().parent
TABLES = HERE / "src/tables"
TESTS = HERE.parents[1] / "tests/s3_unicode/vectors/src/data"
TABLES.mkdir(parents=True, exist_ok=True)
TESTS.mkdir(parents=True, exist_ok=True)
if "Version 15.1.0" not in (UCD / "ReadMe.txt").read_text(encoding="utf-8"):
    raise SystemExit("use UCD 15.1.0 (https://www.unicode.org/Public/15.1.0/ucd/)")

# The order here is also the wire encoding used by the Carrot rules.
GCB = "Other CR LF Control Extend ZWJ Regional_Indicator Prepend SpacingMark L V T LV LVT".split()
WB = ("Other CR LF Newline Extend ZWJ Regional_Indicator Format Katakana Hebrew_Letter "
      "ALetter Single_Quote Double_Quote MidNumLet MidLetter MidNum Numeric ExtendNumLet WSegSpace").split()
SB = "Other CR LF Sep Extend Format Sp Lower Upper OLetter Numeric ATerm SContinue STerm Close".split()
LB = ("XX AL BK CR LF CM NL WJ ZW GL SP ZWJ B2 BA BB HY CB CL CP EX IN NS OP QU IS NU PO PR SY "
      "AI AK AP AS CJ EB EM H2 H3 HL ID JL JV JT RI SA SG VF VI").split()
BIDI = "L R AL EN ES ET AN CS NSM BN B S WS ON LRE LRO RLE RLO PDF LRI RLI FSI PDI".split()

def source(name):
    path = UCD / (name + ".txt")
    data = path.read_bytes() if path.exists() else bz2.decompress(Path(str(path) + ".bz2").read_bytes())
    return data.decode("utf-8").splitlines()

def rows(name):
    for line in source(name):
        content = line.partition("#")[0].strip()
        if content and not content.startswith("@"):
            yield [column.strip() for column in content.split(";")]

def points(text):
    ends = text.split("..")
    return range(int(ends[0], 16), int(ends[-1], 16) + 1)

def scalar_bytes(chars):
    return "".join(chr(int(cp, 16)) for cp in chars.split()).encode()

def records(name):
    for span, *values in rows(name):
        for cp in points(span):
            yield cp, values

# Every scalar maps to eight bytes: grapheme, shared flags, word, sentence,
# line break, bidi, canonical combining class, and width/category flags.
props = bytearray(0x110000 * 8)
for column, name, classes in [(0, "auxiliary/GraphemeBreakProperty", GCB),
                               (2, "auxiliary/WordBreakProperty", WB),
                               (3, "auxiliary/SentenceBreakProperty", SB),
                               (4, "LineBreak", LB)]:
    for cp, (value,) in records(name):
        props[8 * cp + column] = classes.index(value)

# Apply the derived defaults in order before the explicit ranges.
for line in (UCD / "extracted/DerivedBidiClass.txt").read_text(encoding="utf-8").splitlines():
    if line.startswith("# @missing: "):
        bounds, prop = line[12:].split("; ")
        idx = BIDI.index({"Left_To_Right": "L", "Right_To_Left": "R", "Arabic_Letter": "AL",
                          "European_Terminator": "ET"}[prop])
        for cp in points(bounds):
            props[8 * cp + 5] = idx
for cp, (value,) in records("extracted/DerivedBidiClass"):
    props[8 * cp + 5] = BIDI.index(value)
for cp, fields in records("DerivedCoreProperties"):
    if fields[0] == "InCB":
        props[8 * cp + 1] |= ["None", "Consonant", "Extend", "Linker"].index(fields[1])
    elif fields[0] in ("Cased", "Case_Ignorable", "Default_Ignorable_Code_Point"):
        props[8 * cp + 1] |= {"Cased": 8, "Case_Ignorable": 16, "Default_Ignorable_Code_Point": 32}[fields[0]]
for cp, (value,) in records("emoji/emoji-data"):
    if value == "Extended_Pictographic":
        props[8 * cp + 1] |= 4
    if value == "Emoji_Presentation":
        props[8 * cp + 1] |= 64
for cp, (value,) in records("EastAsianWidth"):
    if value in ("W", "F"):
        props[8 * cp + 7] |= 1
    if value in ("W", "F", "H"):
        props[8 * cp + 7] |= 2
for cp, (value,) in records("extracted/DerivedGeneralCategory"):
    if value in ("Mn", "Me", "Cc", "Cf", "Zl", "Zp"):
        props[8 * cp + 7] |= 4
    if value in ("Mn", "Mc"):
        props[8 * cp + 7] |= 8
    if value == "Pi":
        props[8 * cp + 7] |= 16
    if value == "Pf":
        props[8 * cp + 7] |= 32
    if value == "Cn":
        props[8 * cp + 7] |= 64
for fields in rows("UnicodeData"):
    props[8 * int(fields[0], 16) + 6] = int(fields[3])

# A two-stage page table avoids binary-searching ranges on the cursor hot path.
pages = {}
indices = bytearray()
for start in range(0, len(props), 64 * 8):
    page = bytes(props[start:start + 64 * 8])
    indices.extend(struct.pack("<H", pages.setdefault(page, len(pages))))
(TABLES / "properties.bin").write_bytes(indices + b"".join(pages))

# Length-prefixed UTF-8 test input and expected byte offsets, including the
# cursor sentinel at zero (LB2 forbids a line break there, unlike GB1/WB1).
for name in ["Grapheme", "Word", "Sentence", "Line"]:
    data = bytearray()
    for (record,) in rows("auxiliary/" + name + "BreakTest"):
        offsets = [0]
        text = bytearray()
        for token in record.split():
            if token == "÷":
                if offsets[-1] != len(text):
                    offsets.append(len(text))
            elif token != "×":
                text.extend(scalar_bytes(token))
        data.extend(struct.pack("<HH", len(text), len(offsets)))
        data.extend(text)
        data.extend(struct.pack("<" + "H" * len(offsets), *offsets))
    (TESTS / (name.lower() + ".bin")).write_bytes(data)

# UnicodeData simple case mappings, canonical decompositions, and composition
# pairs. Compatibility decompositions are added only for NFKD/NFKC.
canonical, compat, lower, upper, title, fold = {}, {}, {}, {}, {}, {}
excluded = {cp for cp, fields in records("DerivedNormalizationProps")
            if fields[0] == "Full_Composition_Exclusion"}
compositions = {}

def sequence(text):
    return tuple(int(item, 16) for item in text.split())

for fields in rows("UnicodeData"):
    cp = int(fields[0], 16)
    if fields[5]:
        parts = fields[5].split()
        if parts[0].startswith("<"):
            compat[cp] = sequence(" ".join(parts[1:]))
        else:
            mapping = sequence(fields[5])
            canonical[cp] = compat[cp] = mapping
            if len(mapping) == 2 and cp not in excluded:
                compositions[mapping] = cp
    for target, value in [(upper, fields[12]), (lower, fields[13]), (title, fields[14] or fields[12])]:
        if value:
            target[cp] = sequence(value)

# Locale-independent special casing; Final_Sigma is contextual and evaluated
# by the caller. Locale-specific Turkic and Lithuanian tailorings are excluded.
for cp, lo, ti, up, condition, *_ in rows("SpecialCasing"):
    if not condition:
        for target, value in [(lower, lo), (title, ti), (upper, up)]:
            target[int(cp, 16)] = sequence(value)
for cp, status, mapping, *_ in rows("CaseFolding"):
    if status in ("C", "F"):
        fold[int(cp, 16)] = sequence(mapping)

def decompose(cp, mappings):
    if cp not in mappings:
        return (cp,)
    return tuple(target for item in mappings[cp] for target in decompose(item, mappings))

# Each section starts with a fixed-width sorted index (key, length | byte
# offset), followed by an interned u32 scalar pool. All positions are relative
# to their section. The final index maps canonical pairs to a composite.
sections = []
for mapping in (canonical, compat, lower, upper, title, fold):
    entries = []
    for cp, seq in sorted(mapping.items()):
        if mapping is canonical or mapping is compat:
            seq = decompose(cp, mapping)
        if seq != (cp,):
            entries.append((cp, seq))
    index = bytearray(struct.pack("<I", len(entries)))
    pool, offsets = bytearray(), {}
    for cp, seq in entries:
        if seq not in offsets:
            offsets[seq] = 4 + 8 * len(entries) + len(pool)
            pool.extend(struct.pack("<" + "I" * len(seq), *seq))
        assert offsets[seq] < 2**24 and 0 < len(seq) < 256
        index.extend(struct.pack("<II", cp, offsets[seq] | (len(seq) << 24)))
    sections.append(index + pool)

pairs = bytearray(struct.pack("<I", len(compositions)))
for (a, b), cp in sorted(compositions.items()):
    pairs.extend(struct.pack("<III", a, b, cp))
sections.append(pairs)
headers = bytearray()
offset = 4 * len(sections)
for section in sections:
    headers.extend(struct.pack("<I", offset))
    offset += len(section)
(TABLES / "mappings.bin").write_bytes(headers + b"".join(sections))

# NormalizationTest has five UTF-8 columns per row; 0x80+n aliases column n
# of this row. Most rows contain only two distinct strings.
vectors = bytearray()
for columns in rows("NormalizationTest"):
    values = [scalar_bytes(field) for field in columns[:5]]
    for i, value in enumerate(values):
        assert len(value) < 128
        if value in values[:i]:
            vectors.append(128 + values.index(value))
        else:
            vectors.append(len(value))
            vectors.extend(value)
# Part 1 also requires *every other assigned scalar* to be stable under
# all four forms. Store the complement as disjoint half-open ranges.
part, listed = None, set()
for line in source("NormalizationTest"):
    content = line.partition("#")[0].strip()
    if content.startswith("@"):
        part = content
    elif content and part == "@Part1":
        listed.add(int(content.partition(";")[0], 16))
ranges = []
for cp in range(0x110000):
    if (props[8 * cp + 7] & 64) or 0xD800 <= cp <= 0xDFFF or cp in listed:
        continue
    if ranges and ranges[-1][1] == cp:
        ranges[-1][1] += 1
    else:
        ranges.append([cp, cp + 1])
unchanged = struct.pack("<H", len(ranges)) + b"".join(struct.pack("<II", *pair) for pair in ranges)
(TESTS / "normalization.bin").write_bytes(unchanged + vectors)

vectors = bytearray()
for cp, seq in sorted(fold.items()):
    original = chr(cp).encode()
    expected = "".join(chr(c) for c in seq).encode()
    vectors.extend(bytes([len(original), len(expected)]) + original + expected)
(TESTS / "fold.bin").write_bytes(vectors)

# Paired brackets for N0 and the mirroring mapping for L4. The pair's
# high byte distinguishes opening (1) and closing (2) brackets.
mirrors = {int(cp, 16): int(target, 16) for cp, target in rows("BidiMirroring")}
brackets = {int(cp, 16): int(target, 16) | ((1 if kind == "o" else 2) << 24)
            for cp, target, kind in rows("BidiBrackets")}
bracket_table = bytearray()
for cp in sorted(set(mirrors) | set(brackets)):
    bracket_table.extend(struct.pack("<III", cp, mirrors.get(cp, cp), brackets.get(cp, 0)))
(TABLES / "brackets.bin").write_bytes(bracket_table)

# BidiCharacterTest.txt and BidiTest.txt have a small combined alphabet.
# The latter permits any representative with the specified bidi class.
representatives = dict(zip(BIDI, [
    0x61, 0x5D0, 0x627, 0x31, 0x2B, 0x24, 0x661, 0x2C, 0x300, 0xAD, 0x2029, 0x9, 0x20,
    0x21, 0x202A, 0x202D, 0x202B, 0x202E, 0x202C, 0x2066, 0x2067, 0x2068, 0x2069]))
for bc, cp in representatives.items():
    assert BIDI[props[8 * cp + 5]] == bc
alphabet = {}

def bidi_record(out, codes, mask, level, levels, order):
    assert len(codes) == len(levels) and len(codes) < 256 and len(order) == len(levels) - levels.count(255)
    record = out.setdefault(len(codes), bytearray())
    record.append(mask | level << 3)
    record.extend(alphabet.setdefault(c, len(alphabet)) for c in codes)
    record.extend(levels)
    record.extend(order)
    record.extend(bytes([255]) * (len(codes) - len(order)))

def bidi_levels(text):
    return bytes(255 if item == "x" else int(item) for item in text.split())

# The low three mask bits are auto, LTR, RTL. A paragraph level of 2
# indicates that only levels and order, not the paragraph base, are given.
characters = {}
for codes, direction, level, levels, order in rows("BidiCharacterTest"):
    bidi_record(characters, sequence(codes), (2, 4, 1)[int(direction)], int(level),
                bidi_levels(levels), bytes(map(int, order.split())))
classes = {}
for line in source("BidiTest"):
    content = line.partition("#")[0].strip()
    if content.startswith("@Levels:"):
        levels = bidi_levels(content.partition(":")[2])
    elif content.startswith("@Reorder:"):
        order = bytes(map(int, content.partition(":")[2].split()))
    elif content and not content.startswith("@"):
        values, mask = content.split(";")
        bidi_record(classes, [representatives[c] for c in values.split()], int(mask, 16), 2, levels, order)
dictionary = bytes([len(alphabet)]) + b"".join(struct.pack("<I", cp) for cp in alphabet)
bidi_dir = TESTS.parents[2] / "bidi/src"
bidi_dir.mkdir(parents=True, exist_ok=True)
# Column-major groups of equal sequence length keep the complete corpora
# small (~150 KiB total), without requiring separate files at test time.
for path, groups in [("characters", characters), ("classes", classes)]:
    payload = bytearray(dictionary)
    for length, records_blob in sorted(groups.items()):
        stride = 1 + length * 3
        assert len(records_blob) % stride == 0
        payload.extend(struct.pack("<BI", length, len(records_blob) // stride))
        for column in range(stride):
            payload.extend(records_blob[column::stride])
    (bidi_dir / (path + ".zlib")).write_bytes(zlib.compress(payload, 9))
