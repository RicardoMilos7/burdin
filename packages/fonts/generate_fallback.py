"""Regenerate Carrot Mono from DejaVu Sans Mono 2.37, using Pillow 13.

This is a maintainer tool; the compiler and application need neither Pillow nor
a system font. Refer to LICENSE-DEJAVU.txt for the license of the glyphs.
"""
from pathlib import Path
import sys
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
