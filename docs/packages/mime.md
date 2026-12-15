# `mime` package

Official MIME media-type, extension lookup, content sniffing, and streaming `multipart/form-data` package (issue #548;
`spec/mime.md`).

## Features

- **`MediaType`**: RFC 9110 / RFC 2045 parsing, case-insensitive parameter lookup, `essence()`, `eq_essence()`, wildcard
  `matches()`, `with_param()`, and canonical `to_string()`.
- **Extension lookup**: `from_extension(ext)`, `from_path(path)`, and `extensions_for(essence)`.
- **Content sniffing**: `sniff(bytes)` inspects common magic numbers (PNG, JPEG, GIF, WebP, WAV, BMP, ICO, PDF, WASM,
  ZIP, GZIP, Zstandard, 7-Zip, RAR, TAR, OGG, FLAC, MP3, WebM, MP4, AVIF, WOFF/WOFF2) and text/markup (HTML, XML, SVG,
  JSON, UTF-8 plain text), falling back to `application/octet-stream`.
- **Streaming `multipart/form-data` parser**: `MultipartReader<R: Read>` with `MultipartLimits` (`max_parts`,
  `max_header_bytes`, `max_part_bytes`, `max_total_bytes`, `spool_threshold`) that spools large file parts to temporary
  files on disk via `tempfile.TempFile`.
- **Multipart writer**: `MultipartWriter` builds `multipart/form-data` bodies (`field`, `file_bytes`, `file_from_path`,
  `content_type`, `finish`) for `http.Request`.
