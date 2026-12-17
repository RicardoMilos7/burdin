"""Recreate the tiny original COLR v0 test face (Python 3, FontTools 4.61).

All outlines are rectangles drawn here. No existing font data is incorporated.
Only the checked-in result is needed to run the tests.
"""
from pathlib import Path

from fontTools.feaLib.builder import addOpenTypeFeaturesFromString
from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen


def box(rect):
    pen = TTGlyphPen(None)
    if rect is not None:
        x0, y0, x1, y1 = rect
        pen.moveTo((x0, y0))
        pen.lineTo((x0, y1))
        pen.lineTo((x1, y1))
        pen.lineTo((x1, y0))
        pen.closePath()
    return pen.glyph()


# Multiples of 32 give exact pixel boundaries at 32px/em. Each colour
# layer has its own left bearing; some layers overlap, others are translucent.
outlines = {
    ".notdef": (64, 0, 480, 768),
    "space": None,
    "A": (64, 0, 576, 768),
    "woman": (128, 384, 512, 768),
    "joiner": None,
    "laptop": (384, 0, 960, 384),
    "tech": (64, -128, 960, 768),
    "body": (64, -128, 704, 320),
    "screen": (384, 0, 960, 384),
    "highlight": (544, 128, 800, 224),
    "base": (704, -128, 960, -64),
}
metrics = {name: (1024, rect[0] if rect else 0) for name, rect in outlines.items()}
metrics.update({"joiner": (0, 0), "space": (512, 0), "A": (640, 64)})
out = Path(__file__).parent / "src" / "data"
out.mkdir(parents=True, exist_ok=True)


def face(name, order, cmap):
    builder = FontBuilder(1024, isTTF=True)
    builder.setupGlyphOrder(order)
    builder.setupCharacterMap(cmap)
    builder.setupGlyf({key: box(outlines[key]) for key in order})
    builder.setupHorizontalMetrics({key: metrics[key] for key in order})
    builder.setupHorizontalHeader(ascent=832, descent=-192)
    builder.setupNameTable({
        "familyName": name, "styleName": "Regular",
        "psName": name.replace(" ", ""), "fullName": name,
    })
    builder.setupOS2(sTypoAscender=832, sTypoDescender=-192, usWinAscent=832, usWinDescent=192)
    builder.setupPost()
    builder.font["head"].created = builder.font["head"].modified = 3800000000
    builder.font.recalcTimestamp = False
    return builder


font = face("Carrot Test Color", list(outlines), {
    32: "space", 65: "A", 0x1F469: "woman", 0x200D: "joiner", 0x1F4BB: "laptop",
})
font.setupCPAL([[
    (1, 0, 0, 1), (0, 1, 0, 1), (0, 0, 1, 1),
    (1, 1, 1, 128 / 255), (1, 0, 0, 128 / 255),
]])
font.setupCOLR({"tech": [
    ("woman", 0), ("body", 1), ("screen", 2), ("highlight", 3), ("base", 4),
]}, version=0)
addOpenTypeFeaturesFromString(
    font.font,
    "languagesystem DFLT dflt; feature liga { sub woman joiner laptop by tech; } liga;",
)
font.save(out / "color.ttf")

# Exercise the color face as a fallback too. The primary has only Latin.
plain = face("Carrot Test Plain", [".notdef", "space", "A"], {32: "space", 65: "A"})
plain.save(out / "plain.ttf")
