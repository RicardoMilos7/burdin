"""Regenerate the embedded Unicode 15.1 tables and corresponding conformance vectors.

Run with Python 3 and an unpacked UCD directory as the sole argument. No host
Unicode implementation or network access participates in the build. Data and
derived fixtures are distributed under LICENSE-UNICODE.txt.
"""
from pathlib import Path
import bz2
import struct
import sys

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

def rows(name):
    path = UCD / (name + ".txt")
    data = path.read_bytes() if path.exists() else bz2.decompress(Path(str(path) + ".bz2").read_bytes())
    for line in data.decode("utf-8").splitlines():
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
