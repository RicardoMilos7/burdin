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
font = FontBuilder(1024, isTTF=True)
font.setupGlyphOrder(list(outlines))
font.setupCharacterMap({
    32: "space", 65: "A", 0x1F469: "woman", 0x200D: "joiner", 0x1F4BB: "laptop",
})
font.setupGlyf({key: box(rect) for key, rect in outlines.items()})
metrics = {name: (1024, rect[0] if rect else 0) for name, rect in outlines.items()}
metrics.update({"joiner": (0, 0), "space": (512, 0), "A": (640, 64)})
font.setupHorizontalMetrics(metrics)
font.setupHorizontalHeader(ascent=832, descent=-192)
font.setupNameTable({
    "familyName": "Carrot Test Color", "styleName": "Regular",
    "psName": "CarrotTestColor", "fullName": "Carrot Test Color",
})
font.setupOS2(sTypoAscender=832, sTypoDescender=-192, usWinAscent=832, usWinDescent=192)
font.setupPost()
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
font.font["head"].created = font.font["head"].modified = 3800000000
font.font.recalcTimestamp = False
font.save(Path(__file__).parent / "src" / "data" / "color.ttf")
