"""Regenerate Carrot Mono from DejaVu 2.37 using Pillow 13 and FontTools 4.61.

This is a maintainer tool; the compiler and application need neither Pillow nor
a system font. Refer to LICENSE-DEJAVU.txt for the license of the glyphs.
"""
from pathlib import Path
import struct
import sys
from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont

font = ImageFont.truetype(sys.argv[1], 24, layout_engine=ImageFont.Layout.BASIC)
if font.getname()[0] != "DejaVu Sans Mono":
    raise ValueError("use DejaVuSansMono.ttf")
out = bytearray()
for cp in [*range(32, 127), *range(160, 256), 0xFFFD]:
    mask = Image.new("L", (15, 29))
    ImageDraw.Draw(mask).text((0, 23), chr(cp), anchor="ls", fill=255, font=font)
    out.extend(mask.tobytes())
Path(__file__).with_name("src").joinpath("mono.bin").write_bytes(out)

# Additional UI symbols and scripts use a sorted, zero-run compressed table.
# Do not bake .notdef glyphs into it: coverage inquiries must remain honest.
mono_path = Path(sys.argv[1])
sans_path = mono_path.with_name("DejaVuSans.ttf")
sans = ImageFont.truetype(str(sans_path), 20, layout_engine=ImageFont.Layout.BASIC)
mono_chars = TTFont(mono_path).getBestCmap()
sans_chars = TTFont(sans_path).getBestCmap()
requested = set(range(0x100, 0x250)) | set(range(0x370, 0x530)) | set(range(0x1E00, 0x2000))
requested |= set(range(0x5D0, 0x5EB))
requested |= set(map(ord, (
    "‐‑‒–—―‘’‚‛“”„‟†‡•‣․‥…‰′″‹›‼⁄⁇⁈⁉€₹₽₿₩₺₴₫₪℅℉ℓ№℗℠™ℹ"
    "←↑→↓↔↕↖↗↘↙↩↪↰↱↶↷⇐⇑⇒⇓⇔⇕⇥⇧⌘⌥⌫⌦⌨⏎⏏⌚⌛"
    "−∓√∞∧∨∩∪≈≠≤≥≡⊕⊗⋮⋯⌂┌┐└┘─│├┤┬┴┼"
    "■□▪▫▲△▶▷▼▽◀◁◆◇○◌●◐◑◒◓◦☀☁☂☃★☆☐☑☒☔☕☰☺☻♡♥♦♣♠♪♫⚠⚡⚙✓✔✕✖✗✘✚✦✧❮❯"
)))

def pack(data):
    payload = bytearray()
    at = 0
    while at < len(data):
        value = data[at]
        at += 1
        payload.append(value)
        if value == 0:
            stop = min(at + 254, len(data))
            start = at
            while at < stop and data[at] == 0:
                at += 1
            payload.append(at - start + 1)
    return payload

entries = []
for cp in sorted(requested):
    if cp in mono_chars:
        face, x = font, 0
    elif cp in sans_chars:
        face = sans
        left, _, right, _ = face.getbbox(chr(cp), anchor="ls")
        x = (15 - (right - left)) // 2 - left
    else:
        continue
    mask = Image.new("L", (15, 29))
    ImageDraw.Draw(mask).text((x, 23), chr(cp), anchor="ls", fill=255, font=face)
    if mask.getbbox():
        entries.append((cp, pack(mask.tobytes())))

index = bytearray(struct.pack("<H", len(entries)))
pool = bytearray()
for cp, glyph in entries:
    index.extend(struct.pack("<HI", cp, 2 + len(entries) * 6 + len(pool)))
    pool.extend(glyph)
Path(__file__).with_name("src").joinpath("symbols.bin").write_bytes(index + pool)
