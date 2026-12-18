"""Build the two-face TTC from committed, already licensed Noto subsets.

Python 3 + FontTools 4.61.1. No downloads or original font files are needed.
The original family versions/copyrights remain in LICENSE-NOTO.txt.
"""
from hashlib import sha256
from pathlib import Path
from fontTools.ttLib import TTCollection, TTFont

root = Path(__file__).parent / "src/data"
inputs = {
    "latin.ttf": "7ede99237304ffa4e235a54ec91e412382c53feaceb345b1444b5ef30b6b3775",
    "arabic.ttf": "1d74c42203c440d2a0c30bd1c6a05153c5312c114e129e95f56ecafdb85af2e7",
}
for name, expected in inputs.items():
    if sha256((root / name).read_bytes()).hexdigest() != expected:
        raise SystemExit(f"unexpected committed fixture: {name}")
collection = TTCollection()
collection.fonts = [TTFont(root / name, recalcTimestamp=False) for name in inputs]
collection.save(root / "collection.ttc", shareTables=True)
for font in collection.fonts:
    font.close()
