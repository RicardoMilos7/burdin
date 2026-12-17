"""Rebuild the tiny outline/shaping fixtures. Python 3 + fonttools 4.61.

Pass the directory of the Noto Sans TrueType family as the first argument.
The exact original font versions and copyrights are in LICENSE-NOTO.txt.
"""
from pathlib import Path
import sys
from fontTools import subset
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.t2CharStringPen import T2CharStringPen
from fontTools.ttLib import TTFont

out = Path(__file__).parent / "src/data"
out.mkdir(parents=True, exist_ok=True)

for label, family, text in [
    ("Latin", "", "AV fiTe\u0301éoffice"),
    ("Arabic", "Arabic", " سلامالعربية"),
    ("Devanagari", "Devanagari", " नमस्तेक्षि"),
]:
    font = TTFont(Path(sys.argv[1]) / ("NotoSans" + family + "-Regular.ttf"), recalcTimestamp=False)
    options = subset.Options()
    options.hinting = False
    options.name_IDs = [0, 1, 2, 3, 4, 5, 6, 13, 14]
    cutter = subset.Subsetter(options)
    cutter.populate(text=text)
    cutter.subset(font)
    name = "Carrot Test " + label
    for entry in font["name"].names:
        if entry.nameID in (1, 3, 4, 6):
            value = name.replace(" ", "") if entry.nameID == 6 else name
            entry.string = value.encode(entry.getEncoding())
    font.save(out / (label.lower() + ".ttf"))

# An original CFF fixture: a single cubic arch. No third-party outline data.
builder = FontBuilder(1000, isTTF=False)
builder.setupGlyphOrder([".notdef", "A"])
builder.setupCharacterMap({65: "A"})
builder.setupHorizontalMetrics({".notdef": (500, 0), "A": (600, 50)})
builder.setupHorizontalHeader(ascent=800, descent=-200)
builder.setupNameTable({"familyName": "Carrot Test CFF", "styleName": "Regular",
                        "psName": "CarrotTestCFF", "fullName": "Carrot Test CFF"})
builder.setupOS2(sTypoAscender=800, sTypoDescender=-200, usWinAscent=800, usWinDescent=200)
builder.setupPost()
pen = T2CharStringPen(600, None)
pen.moveTo((50, 0))
pen.curveTo((50, 840), (550, 840), (550, 0))
pen.lineTo((470, 0))
pen.curveTo((470, 660), (130, 660), (130, 0))
pen.closePath()
builder.setupCFF("CarrotTestCFF", {}, {
    ".notdef": T2CharStringPen(500, None).getCharString(),
    "A": pen.getCharString(),
}, {})
builder.font["head"].created = builder.font["head"].modified = 3800000000
builder.font.recalcTimestamp = False
builder.save(out / "arch.otf")
