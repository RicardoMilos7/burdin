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

## Inspect and import a DDS DXT1 texture

- `images.inspect_dds_bc1_mips(bytes, Limits.default())` returns dimensions,
  byte offset, length and block-row stride for every level. The ranges
  address the original DDS slice, so reading raw BC1 blocks needs no copy.
- `images.decode_dds_bc1_mips(bytes, Limits.default())` returns one
  straight-alpha RGBA8 `Image` per level, base level first. It does not
  generate missing levels or convert color space.
- `images.decode_dds_bc1(bytes, Limits.default())` still accepts only a single
  2D surface. It rejects a chain instead of dropping its smaller images.

This subset covers tightly packed 2D legacy DXT1, with one layer and one
face. Non-power-of-two extents halve separately, rounded down to at least
one texel. Partial chains are allowed; a compressed level always contains
at least one 8-byte block. A supplied DDS linear size describes level 0,
not the entire chain. BC1 can contain a transparent-black selector, and
partial edge blocks are cropped when decoding to RGBA8. The full layout
and the combined potential RGBA8 size are checked against `Limits`
before returning metadata or allocating rasters.

For GPU upload of the decoded RGBA8 images, allocate
`gpu.Device.rgba_mip_chain` with the base image dimensions and the number of
stored levels, then call `gpu.Device.update_rgba_mip` for each image index
with that image's `as_bytes()`. The raw BC1 ranges describe logical
extents and tightly packed bytes; they are not a GPU row-alignment
guarantee. Direct compressed upload is not supported by this API.

These explicit functions do not add `Format.Dds` or change
`detect_format`, `decode`, `open`, or `save`. DX10 headers, arrays, cube
maps, volume textures, other codecs, and KTX2 remain unsupported.
See Microsoft's [DDS texture layout](https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dds-file-layout-for-textures)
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
