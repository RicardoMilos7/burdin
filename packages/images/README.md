# `images`

Image decoding, encoding, format detection, and processing in pure Carrot (issues #267, #325, #326, #327, #617, #1788).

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
| APNG | Yes (`decode_apng`) | No | Frame rectangles, blend/dispose ops, delays, loop count, bounded frame count and bytes; see below |
| JPEG | Yes | Yes | Baseline DCT (SOF0), 4:4:4/4:2:2/4:2:0 decode, grayscale, quality 1–100; clear `Unsupported` error on progressive/arithmetic |
| GIF | Yes | Yes | GIF87a/GIF89a, global/local palettes, transparency, interlacing, multi-frame `GifAnimation` |
| WebP | Yes (VP8L) | Yes (VP8L) | RIFF/WEBP container, lossless VP8L decode & encode; clear `Unsupported` error on lossy VP8 |
| BMP | Yes | Yes | 24-bit BGR, 32-bit BGRA, 8-bit paletted, top-down and bottom-up |
| ICO / CUR | Yes | Yes | Multi-entry directory (`decode_ico_entries`), PNG & 32-bit DIB payloads, CUR hotspots |
| QOI | Yes | Yes | Full QOI specification (RGB & RGBA) |
| PNM | Yes | Yes | P1–P6 (PBM, PGM, PPM) and P7 PAM |
| TIFF | Yes | Yes | Baseline TIFF (`II` and `MM`), uncompressed, PackBits, and Deflate; Gray, RGB, RGBA, Palette |

## Decode APNG frames

APNG goes through an explicitly named decoder, not the GIF facade: an APNG has a default image that may sit
outside the animation, and frames are sub-rectangles with their own blend and disposal. `decode`, `decode_png`,
and `open` are unchanged and return the default image of any PNG, animated or not.

- `images.decode_apng(bytes, Limits.default(), max_frames)` returns an `ApngAnimation` with the canvas size,
  `loop_count` (`0` is forever), `default_image`, `default_is_frame`, and `frames`.
- Each `ApngFrame` has an RGBA8 `image` of its rectangle, `x_offset`/`y_offset`, `delay_num`/`delay_den`
  (`delay_ms()` reads a zero denominator as 100), `dispose` (`None`, `Background`, `Previous`), and `blend`
  (`Source`, `Over`).
- When an `fcTL` precedes the `IDAT`, the default image is also frame 0 (`default_is_frame`). Otherwise the
  default image is shown only by non-APNG decoders and is not played.
- `anim.compose()` renders every frame onto a transparent canvas, applying blend and the previous frame's
  disposal (a first-frame `Previous` acts as `Background`).
- `max_frames` is checked against `acTL` before decoding, and the canvas, each frame, and the sum of the default
  image and frames as RGBA8 are checked against `Limits`: `ImageError.LimitExceeded`. A broken sequence (wrong
  `fcTL`/`fdAT` numbers, a frame outside the canvas, a count that disagrees with `acTL`, a PNG with no `acTL`) is
  `ImageError.InvalidData`. There is no APNG encoder.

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
with that image's `as_bytes()`. On a device requested with
`texture_compression_bc`, `gpu.Device.bc1_mip_chain` and
`gpu.Device.update_bc1_mip` can instead consume the original block
ranges directly. The pinned GPU provider requires both base dimensions
to be multiples of four; for example, the 7×5 DDS fixture still needs
the CPU decode path. The offsets describe logical levels and packed
blocks, not the padded row layout of a GPU copy buffer.

These explicit functions do not add `Format.Dds` or change
`detect_format`, `decode`, `open`, or `save`. DX10 headers, arrays, cube
maps, volume textures, other codecs, and KTX2 remain unsupported.
See Microsoft's [DDS texture layout](https://learn.microsoft.com/en-us/windows/win32/direct3ddds/dds-file-layout-for-textures)
and [DXT1 block layout](https://learn.microsoft.com/en-us/windows/win32/direct3d9/opaque-and-1-bit-alpha-textures).

## Export explicit raster pages to PDF

`encode_raster_pdf(pages, RasterPdfOptions.new(width_points, height_points, background, margin_points: 0))`
accepts one straight-alpha RGBA8 `Image` per page. Paper uses points (72 per inch);
612×792 is US Letter and 595×842 is rounded A4. Each raster is fitted and
centered inside the margin without cropping or stretching. The explicit
opaque `Rgb` background fills the paper and flattens alpha using rounded
sRGB-channel source-over, without an ICC or linear-light conversion.

This opt-in encoder returns deterministic PDF 1.4 bytes. It makes no file,
printer, viewer or network request and inserts no dates, file paths, titles,
actions, links, attachments or external resources. Choose the output path
in your application and explicitly write the returned bytes if desired.

There are hard limits: 1–32 pages, 16,384 pixels per image axis and 8 Mi pixels
across all pages (32 MiB RGBA8 input). The borrowed rasters are not copied:
one output allocation holds uncompressed RGB data plus at most 2 KiB per
page and 4 KiB, less than 24.067 MiB. Preflight validates every page before
allocating the document. These export limits are separate from decoder
`Limits` and cannot be raised. Raster quality depends on the source pixels;
a 240 DPI full Letter page fits this limit, while a 300 DPI full Letter
page needs a smaller raster. Export is synchronous.

PDF is not added to `Format`, `detect_format`, `decode`, `open`, or `save`.
There is no PDF reader, native print dialog, automatic pagination, selectable
text, vector drawing, tagged accessibility, embedded font, PDF/A or color
management guarantee. For its image XObjects, page tree and byte-offset
cross-reference table, see the [Adobe PDF reference](https://opensource.adobe.com/dc-acrobat-sdk-docs/pdfstandards/pdfreference1.7old.pdf).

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
