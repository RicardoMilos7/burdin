# Official `mime` package

Issue #548: MIME media types, extension lookup, content sniffing, streaming `multipart/form-data` parsing with per-part
size limits and disk spooling, and a multipart writer for the HTTP client.

The package lives at `packages/mime/` and is loaded implicitly by `use mime` (pinned as `source = "official"` in
`carrot.lock`).

## Rules

### MM1 — Media type parsing and comparison

`MediaType.parse(text: str): Result<MediaType, MimeError>` parses an RFC 9110 / RFC 2045 media type of the form
`type/subtype *( OWS ";" OWS parameter )`, where:

- `type` and `subtype` are non-empty HTTP tokens (`tchar`: `!#$%&'*+-.^_`|~` and ASCII alphanumerics) and are
  normalized to ASCII lowercase.
- Parameters are `name=value` pairs where `name` is a non-empty HTTP token (normalized to ASCII lowercase) and `value`
  is either a token or a `quoted-string` (`"..."` with `\`-escaped characters).
- Optional whitespace (`' '` and `'\t'`) is allowed around `;` and at the start/end of the input.
- Duplicate parameter names are rejected with `MimeError.InvalidMediaType`.
- `MediaType.essence()` returns `"{type}/{subtype}"` without parameters.
- `MediaType.eq_essence(&other)` compares `type` and `subtype` (ignoring parameters).
- `MediaType.param(name)` looks up a parameter case-insensitively.
- `MediaType.charset()` is a convenience for `param("charset")`.
- `MediaType.to_string()` formats the canonical media type, quoting parameter values that are empty or contain
  non-token characters.
- `MediaType.matches(&pattern)` supports wildcards: `*/*` matches any media type, `type/*` matches any subtype of
  `type`, and `type/subtype` matches exact type and subtype.

### MM2 — Extension lookup

- `from_extension(ext: str): Option<MediaType>` maps a file extension (case-insensitive, with or without a leading `.`)
  to its canonical `MediaType`.
- `from_path(path: str): Option<MediaType>` extracts the final extension from a file path (ignoring directory
  components separated by `/` or `\`) and delegates to `from_extension`.
- `extensions_for(essence: str): List<String>` returns the known extensions (lowercase, without leading `.`) for a
  media type essence (case-insensitive).

### MM3 — Content sniffing

- `sniff(bytes: [u8]): MediaType` inspects leading magic bytes (following the WHATWG MIME Sniffing Standard for common
  formats) to detect image (`image/png`, `image/jpeg`, `image/gif`, `image/webp`, `image/bmp`, `image/x-icon`,
  `image/avif`), archive/compression (`application/zip`, `application/gzip`, `application/x-tar`, `application/zstd`,
  `application/x-7z-compressed`, `application/x-rar-compressed`), document/media (`application/pdf`, `application/wasm`,
  `audio/mpeg`, `audio/ogg`, `audio/wav`, `audio/flac`, `video/mp4`, `video/webm`, `font/woff`, `font/woff2`), and
  text/markup (`text/html; charset=utf-8`, `application/xml`, `application/json`, `text/plain; charset=utf-8`),
  falling back to `application/octet-stream` for binary data.

### MM4 — Streaming `multipart/form-data` parser

- `parse_boundary(content_type: str): Result<String, MimeError>` extracts and validates the `boundary` parameter from a
  `multipart/*` `Content-Type` header (1..=70 characters, RFC 2046).
- `MultipartLimits` configures:
  - `max_parts: usize` (default 1000)
  - `max_header_bytes: usize` (default 16 KiB per part)
  - `max_part_bytes: u64` (default 10 MiB per part)
  - `max_total_bytes: u64` (default 50 MiB across all parts)
  - `spool_threshold: usize` (default 64 KiB; file parts larger than this are spooled to a temporary file on disk via
    `tempfile.TempFile`; set to `0` to always spool file parts to disk)
- `MultipartReader<R: Read>` streams a `multipart/form-data` body from any `Read` source (such as `ByteReader` over a
  `List<u8>` or an HTTP request body):
  - `MultipartReader.new(reader: R, boundary: str)` and `MultipartReader.with_limits(reader: R, boundary: str, limits: MultipartLimits)`.
  - `next_part(&mut self): Result<Option<Part>, MimeError>` reads the next part, enforcing `max_parts`,
    `max_header_bytes`, `max_part_bytes`, and `max_total_bytes`.
  - Parses `Content-Disposition` (`name` and optional `filename`), `Content-Type` (optional `MediaType`), and raw
    part headers.
  - Non-file parts and small file parts are held in memory (`PartData.Memory(List<u8>)`); file parts exceeding
    `spool_threshold` are spooled to disk (`PartData.File(TempFile)`), which is automatically removed on drop unless
    persisted.
  - `Part.text()`, `Part.bytes()`, `Part.is_file()`, `Part.is_spooled()`, `Part.size()`, and `Part.temp_path()` provide
    ergonomic access.

### MM5 — Multipart writer for the HTTP client

- `MultipartWriter` builds a `multipart/form-data` body with a generated (or explicit) boundary:
  - `MultipartWriter.new()` generates a random boundary; `MultipartWriter.with_boundary(boundary: str)` uses a caller-
    supplied boundary (validated per RFC 2046).
  - `content_type(&self): String` returns `multipart/form-data; boundary=<boundary>`.
  - `field(&mut self, name: str, value: str)` adds a text form field.
  - `file_bytes(&mut self, name: str, filename: str, content_type: str, data: [u8])` adds a binary file part.
  - `file_from_path(&mut self, name: str, path: str)` reads a file from disk, guesses its `Content-Type` via
    `from_path` / `sniff`, and adds it as a file part.
  - `finish(self): List<u8>` appends the closing `--<boundary>--\r\n` and returns the wire bytes, ready to pass to
    `http.Request.post(url)?.header("Content-Type", ct).body_bytes(bytes.as_slice())`.

## Verification

- `packages/mime/src/tests.ct` — unit tests covering MM1–MM5.
- `tests/mime/` — fixture-driven test vectors for media types, extensions, magic-number sniffing, and multipart
  round-trips (including in-process HTTP client/server upload and disk spooling).
- `target/carrot_test_driver check_mime` — runs package unit/doc tests in debug and release, verifies the official
  `carrot.lock` pin, and runs the fixture suite.
