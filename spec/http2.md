# HTTP/2 (`http2`)

Status: implemented (issue #549).

The `http2` official package implements HTTP/2 (RFC 9113) and HPACK header compression (RFC 7541) in pure Carrot, and
plugs into the `http` package as an alternative to HTTP/1.1.

## Rules

- **H2-1 (Package surface).** `use http2` loads the official `http2` package with no `[dependencies]` entry. It
  re-exports `H2Error`, `ErrorCode`, `Frame`, `FrameType`, `FrameHeader`, `FrameFlags`, `Settings`, `FloodLimits`,
  `HpackHeader`, `HpackEncoder`, `HpackDecoder`, `StreamState`, `Stream`, `FlowWindow`, `H2Connection`, `H2Request`,
  `H2Response`, `H2Client`, `H2Server`, and `CONNECTION_PREFACE`.
- **H2-2 (Frame codec).** Every RFC 9113 frame type is encoded and decoded: `DATA` (0x0), `HEADERS` (0x1),
  `PRIORITY` (0x2), `RST_STREAM` (0x3), `SETTINGS` (0x4), `PUSH_PROMISE` (0x5), `PING` (0x6), `GOAWAY` (0x7),
  `WINDOW_UPDATE` (0x8), and `CONTINUATION` (0x9). Unknown frame types are preserved as `Frame.Unknown` and ignored
  per RFC 9113 Section 4.1. Frames exceeding `SETTINGS_MAX_FRAME_SIZE` (default 16,384, valid range 16,384..16,777,215)
  are rejected with `ErrorCode.FrameSizeError`.
- **H2-3 (Flood and DoS limits).** `FloodLimits` bounds:
  - `max_rst_streams` (rapid-reset protection, CVE-2023-44487)
  - `max_continuations` (`CONTINUATION` flood protection)
  - `max_settings_frames` (`SETTINGS` flood protection)
  - `max_header_list_size` (decoded header block budget)
  Exceeding any limit fails with `H2Error.FloodLimit` (`ErrorCode.EnhanceYourCalm`).
- **H2-4 (HPACK, RFC 7541).** `HpackEncoder` and `HpackDecoder` implement the 61-entry static table, FIFO dynamic
  table with configurable max size and dynamic table size updates, N-bit prefix integer encoding/decoding, all four
  header field representations (indexed, literal with incremental indexing, literal without indexing, literal never
  indexed), and the RFC 7541 Appendix B Huffman code with strict EOS padding validation.
- **H2-5 (Streams, flow control, and GOAWAY).** `Stream` tracks the RFC 9113 Section 5.1 state machine (`Idle`,
  `ReservedLocal`, `ReservedRemote`, `Open`, `HalfClosedLocal`, `HalfClosedRemote`, `Closed`). `FlowWindow` enforces
  connection-level and per-stream send/receive windows (initial 65,535 bytes, max 2,147,483,647 bytes; zero or
  overflowing `WINDOW_UPDATE` is rejected with `ProtocolError`/`FlowControlError`). `PRIORITY` frames are parsed and
  stored as advisory metadata. `GOAWAY` records `last_stream_id` and drains active streams gracefully while refusing
  higher stream IDs.
- **H2-6 (Transport: ALPN and `h2c`).** `H2Client` and `H2Server` support cleartext HTTP/2 with prior knowledge (`h2c`,
  validated by `PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n`) over `std.net.TcpStream`, and ALPN `"h2"` negotiation over `tls`
  (`TlsStream.alpn()`). The `http` package exposes `HttpVersion` (`Http11`, `Http2`) and `h2c` helpers so callers can
  use HTTP/2 alongside HTTP/1.1.

## Tests

- Unit tests: `packages/http2/src/tests.ct` (`carrot test packages/http2`)
- Fixtures: `tests/http2/hpack_vectors.tsv`
- Driver check: `carrot_test_driver check_http2` (`tests/driver/src/programs/http2.txt`)
