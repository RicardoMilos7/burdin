# `images`

Image decoding, encoding, format detection, and processing in pure Carrot (issues #267, #325, #326, #327, #617).

```carrot
use images
use images.{Filter, Format, Image, Rgba}

fn main() {
    let mut img = Image.filled(16, 16, Rgba.rgb(30, 60, 120)).unwrap()
    images.fill_rect(&mut img, 4, 4, 8, 8, Rgba.rgb(240, 180, 40))

    let resized = images.resize(&img, 32, 32, Filter.Bilinear).unwrap()
    let png = images.encode(&resized, Format.Png).unwrap()
    let decoded = images.decode(png.as_slice()).unwrap()
    println("{}x{} ({} bytes PNG)", decoded.width(), decoded.height(), png.len())
}
```

## Supported formats

| Format | Decode | Encode | Notes |
| --- | --- | --- | --- |
| PNG | Yes | Yes | Gray8, GrayAlpha8, Rgb8, Rgba8, indexed palette + tRNS, 8/16-bit, all 5 filters, Adam7 interlacing |
| JPEG | Yes | Yes | Baseline DCT (SOF0), 4:4:4/4:2:2/4:2:0 decode, grayscale, quality 1–100; clear `Unsupported` error on progressive/arithmetic |
| GIF | Yes | Yes | GIF87a/GIF89a, global/local palettes, transparency, interlacing, multi-frame `GifAnimation` |
| WebP | Yes (VP8L) | Yes (VP8L) | RIFF/WEBP container, lossless VP8L decode & encode; clear `Unsupported` error on lossy VP8 |
| BMP | Yes | Yes | 24-bit BGR, 32-bit BGRA, 8-bit paletted, top-down and bottom-up |
| ICO / CUR | Yes | Yes | Multi-entry directory (`decode_ico_entries`), PNG & 32-bit DIB payloads, CUR hotspots |
| QOI | Yes | Yes | Full QOI specification (RGB & RGBA) |
| PNM | Yes | Yes | P1–P6 (PBM, PGM, PPM) and P7 PAM |
| TIFF | Yes | Yes | Baseline TIFF (`II` and `MM`), uncompressed, PackBits, and Deflate; Gray, RGB, RGBA, Palette |

## Import a DDS DXT1 texture as RGBA

Call `images.decode_dds_bc1(bytes, Limits.default())` to explicitly decode
one 2D legacy DDS/DXT1 color surface into a straight-alpha RGBA8 `Image`.
BC1 blocks use RGB565 endpoints and can contain a transparent-black
selector. Partial edge blocks are cropped to the declared image size.
A supplied linear size must match the computed tightly packed block
count; extra data and unsupported multiple surfaces are rejected rather
than silently flattened. The normal dimension and decoded-byte limits
apply, and no raster is allocated before validating its layout.

This opt-in import does not add `Format.Dds` or change `detect_format`,
`decode`, `open`, or `save`. It does not decode DX10 headers/arrays, mip
chains, cube faces, volume textures or other codecs, or upload compressed
bytes to the GPU. The subset follows the [DDS file layout](https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dx-graphics-dds-pguide)
and [DXT1 block layout](https://learn.microsoft.com/en-us/windows/win32/direct3d9/opaque-and-1-bit-alpha-textures).

## Processing operations

- `resize(img, width, height, filter)` with `Filter.Nearest`, `Filter.Bilinear`, `Filter.Bicubic`, and `Filter.Lanczos3`
- `crop(img, x, y, width, height)`
- `flip_horizontal`, `flip_vertical`, `rotate90`, `rotate180`, `rotate270`
- `fill_rect`, `overlay`, `Image.get_pixel`, `Image.set_pixel`, `Image.blend_pixel`
- Color conversion: `to_rgba8`, `to_rgb8`, `to_gray8`, `to_gray_alpha8`, `convert`, `srgb_to_linear`, `linear_to_srgb`, `rgb_to_luma_bt709`, `rgb_to_luma_bt601`
- Format detection and safety limits: `detect_format`, `decode_with_limits`, `Limits`

## Examples

Runnable example packages live in `packages/images/examples/`:

- `basic_processing` — create an image, draw, crop, resize, convert color types, and encode to PNG and JPEG
- `format_converter` — detect format from magic bytes and round-trip across PNG, QOI, BMP, PNM, TIFF, ICO, and WebP
- `gif_animation` — build a multi-frame animated GIF with per-frame delays and transparency, encode, and decode it back
