"""Regenerate Carrot Mono from DejaVu 2.37 using Pillow 13 and FontTools 4.61.

Use --strikes-only with the pinned font to make the additional Latin strikes.
This is a maintainer tool; the compiler and application need neither Pillow nor
a system font. Refer to LICENSE-DEJAVU.txt for the license of the glyphs.
"""
import hashlib
from pathlib import Path
import struct
import sys
from fontTools.ttLib import TTFont
from PIL import Image, ImageDraw, ImageFont, __version__, features

# Only common physical sizes are stored; layout still uses the exact requested
# f64 size. The 24px master and the tiny-size path are intentionally untouched.
STRIKE_QUARTERS = (50, 52, 60, 64, 65, 72, 78, 80, 90, 104, 108, 120, 128, 144, 160, 192, 256)
STRIKE_MONO_SHA256 = "54bf827eb99404e8f430c330ad30f063334f637eba0109b6a18d4f566a8e9dd8"
MONO_SCALARS = (*range(32, 127), *range(160, 256), 0xFFFD)


def strike_pack(mask):
    """Literal gray bytes; 0 and 255 are followed by their positive run length."""
    packed = bytearray()
    i = 0
    while i < len(mask):
        value = mask[i]
        i += 1
        packed.append(value)
        if value in (0, 255):
            start = i
            while i < len(mask) and i - start < 254 and mask[i] == value:
                i += 1
            packed.append(i - start + 1)
    return packed


def make_strikes(mono_path):
    if hashlib.sha256(mono_path.read_bytes()).hexdigest() != STRIKE_MONO_SHA256:
        raise ValueError("strikes require the pinned DejaVu Sans Mono 2.37 font (see README)")
    if __version__ != "13.0.0" or features.version_module("freetype2") != "2.14.3":
        raise ValueError("strikes require Pillow 13.0.0 with FreeType 2.14.3")

    # CMS1, u8 count, then (quarter-ppem, width, height, top) LE u16 records.
    # The directory after the records stores 193 LE u32 offsets per strike
    # (a start for each glyph and one past the last), into the shared pool.
    header = bytearray(b"CMS1" + bytes([len(STRIKE_QUARTERS)]))
    index = bytearray()
    pool = bytearray()
    pool_start = len(header) + len(STRIKE_QUARTERS) * (8 + 4 * (len(MONO_SCALARS) + 1))
    for q in STRIKE_QUARTERS:
        face = ImageFont.truetype(str(mono_path), q / 4, layout_engine=ImageFont.Layout.BASIC)
        width = (q * 5 + 16) // 32
        height = (q * 29 + 48) // 96
        top = (q * 23 + 48) // 96
        header.extend(struct.pack("<HHHH", q, width, height, top))
        for cp in MONO_SCALARS:
            # Preserve the full strike ink even in the few cells where a
            # hinted W/underscore or pipe extends one pixel past the frame.
            pad = 4
            padded = Image.new("L", (width + 2 * pad, height + 2 * pad))
            ImageDraw.Draw(padded).text((pad, top + pad), chr(cp), anchor="ls", fill=255, font=face)
            box = padded.getbbox()
            right, bottom = width + pad, height + pad
            if box:
                if box[0] < pad or box[1] < pad or box[2] >= padded.width or box[3] >= padded.height:
                    raise ValueError(f"unexpected strike overhang at U+{cp:04X}, {q / 4:g}px")
                right, bottom = max(right, box[2]), max(bottom, box[3])
            mask = padded.crop((pad, pad, right, bottom))
            if mask.size != (width, height):
                mask = mask.resize((width, height), Image.Resampling.BOX)
            index.extend(struct.pack("<I", pool_start + len(pool)))
            pool.extend(strike_pack(mask.tobytes()))
        index.extend(struct.pack("<I", pool_start + len(pool)))
    return bytes(header + index + pool)


if __name__ == "__main__" and len(sys.argv) > 1 and sys.argv[1] in ("--strikes-only", "--check-strikes"):
    if len(sys.argv) != 3:
        raise SystemExit("pass the pinned DejaVuSansMono.ttf path as the only argument")
    output = Path(__file__).with_name("src") / "mono_strikes.bin"
    data = make_strikes(Path(sys.argv[2]))
    if sys.argv[1] == "--check-strikes":
        if output.read_bytes() != data:
            raise SystemExit("mono_strikes.bin does not match the pinned offline raster")
    else:
        output.write_bytes(data)
    print(len(data), hashlib.sha256(data).hexdigest())
    raise SystemExit(0)


font = ImageFont.truetype(sys.argv[1], 24, layout_engine=ImageFont.Layout.BASIC)
if font.getname()[0] != "DejaVu Sans Mono":
    raise ValueError("use DejaVuSansMono.ttf")
out = bytearray()
for cp in MONO_SCALARS:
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
