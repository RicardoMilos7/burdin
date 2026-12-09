---
title: Image Processing & Codecs
description: Decoding, encoding, format detection, resizing, cropping, color conversion, and animated GIFs with the official images package.
---

The official `images` package provides pure-Burdin image decoding, encoding, format detection, safety limits, and
processing operations. It supports PNG, baseline JPEG, GIF (including animations), lossless WebP, BMP, ICO/CUR, QOI,
PNM (P1–P7), and baseline TIFF.

Runnable example packages live in
[`packages/images/examples/`](https://github.com/RicardoMilos7/burdin/tree/main/packages/images/examples):

- [`basic_processing`](https://github.com/RicardoMilos7/burdin/tree/main/packages/images/examples/basic_processing) —
  create an image, draw rectangles, crop, resize with `Filter.Bilinear`, convert to grayscale, and encode to PNG and
  JPEG.
- [`format_converter`](https://github.com/RicardoMilos7/burdin/tree/main/packages/images/examples/format_converter) —
  detect formats from magic bytes and round-trip an image through PNG, QOI, BMP, PNM, TIFF, ICO, and lossless WebP.
- [`gif_animation`](https://github.com/RicardoMilos7/burdin/tree/main/packages/images/examples/gif_animation) —
  construct a multi-frame `GifAnimation` with per-frame delays and transparency, encode it, and decode the frames back.

## Create, resize, and encode an image

```burdin
use images
use images.{Filter, Format, Image, Rgba}

fn main() {
    let mut canvas = Image.filled(16, 16, Rgba.rgb(24, 48, 96)).unwrap()
    images.fill_rect(&mut canvas, 4, 4, 8, 8, Rgba.rgb(240, 180, 40))

    let cropped = images.crop(&canvas, 2, 2, 12, 12).unwrap()
    let resized = images.resize(&cropped, 24, 24, Filter.Bilinear).unwrap()

    let png = images.encode(&resized, Format.Png).unwrap()
    let decoded = images.decode(png.as_slice()).unwrap()
    println("{}x{} png={} bytes exact={}", decoded.width(), decoded.height(), png.len(), decoded == resized)
}
```
