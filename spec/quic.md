# QUIC v1 and HTTP/3 (`quic`)

Status: implemented (issue #550).

The `quic` official package implements QUIC v1 (RFC 9000, RFC 9001, RFC 9002), QPACK (RFC 9204), and HTTP/3 (RFC 9114)
in pure Carrot on top of `std.net.UdpSocket` and `crypto`.

## Decisions

- **Native Carrot implementation over C bridge.** QUIC v1, QPACK, and HTTP/3 are implemented natively in Carrot using
  `std.net.UdpSocket` and the official `crypto` package (AES-128-GCM, HKDF-SHA256, SHA-256). This avoids external C
  library dependencies (`quiche`, `ngtcp2`, `msquic`) and guarantees identical behavior across Linux, macOS, and Windows
  CI builds. As with `crypto`, this is an educational/experimental implementation and not a production security claim.
- **Connection migration and stateless reset.** Deferred as follow-up enhancements; single-path UDP connections and
  graceful `CONNECTION_CLOSE` are implemented first.

## Rules

- **Q-1 (Package surface).** `use quic` loads the official `quic` package with no `[dependencies]` entry. It re-exports
  `QuicError`, `TransportError`, `H3Error`, `varint_encode`, `varint_decode`, `PacketType`, `PacketHeader`,
  `InitialKeys`, `derive_initial_keys`, `QuicFrame`, `LossDetector`, `NewReno`, `QuicStream`, `QuicConnection`,
  `QuicClient`, `QuicServer`, `QpackHeader`, `QpackEncoder`, `QpackDecoder`, `H3Frame`, `H3Settings`, `H3Request`,
  `H3Response`, `H3Client`, and `H3Server`.
- **Q-2 (Variable-length integers, RFC 9000 Section 16).** `varint_encode` and `varint_decode` handle 1-, 2-, 4-, and
  8-byte encodings up to `2^62 - 1`. Values above `4611686018427387903` fail with `QuicError.InvalidVarint`.
- **Q-3 (Packets and protection, RFC 9000 / RFC 9001).** Long headers (`Initial`, `ZeroRtt`, `Handshake`, `Retry`) and
  short headers (`OneRtt`) are encoded and decoded with QUIC v1 version `0x00000001`. `derive_initial_keys` derives
  client and server `key`, `iv`, and `hp` using the RFC 9001 Section 5.2 Initial salt (`0x38762cf7f55934b34d179ae6a4c80cadccbb7f0a`)
  and HKDF-Expand-Label (`"tls13 client in"`, `"tls13 server in"`, `"tls13 quic key"`, `"tls13 quic iv"`,
  `"tls13 quic hp"`). Packets are protected with AES-128-GCM and packet-number nonce XORing.
- **Q-4 (Frames, streams, and flow control, RFC 9000).** Encodes and decodes `PADDING`, `PING`, `ACK`, `RESET_STREAM`,
  `STOP_SENDING`, `CRYPTO`, `NEW_TOKEN`, `STREAM`, `MAX_DATA`, `MAX_STREAM_DATA`, `MAX_STREAMS`, `DATA_BLOCKED`,
  `STREAM_DATA_BLOCKED`, `STREAMS_BLOCKED`, `NEW_CONNECTION_ID`, `RETIRE_CONNECTION_ID`, `PATH_CHALLENGE`,
  `PATH_RESPONSE`, `CONNECTION_CLOSE`, and `HANDSHAKE_DONE`. Supports client/server bidirectional and unidirectional
  stream IDs and connection/stream flow-control limits.
- **Q-5 (Loss detection and NewReno congestion control, RFC 9002).** `LossDetector` tracks sent packets, updates
  `smoothed_rtt`, `rttvar`, and `min_rtt`, detects packet loss at packet-number threshold 3, and computes Probe Timeout
  (PTO). `NewReno` implements slow start, congestion avoidance, and recovery (`cwnd`, `ssthresh`, `bytes_in_flight`).
- **Q-6 (QPACK, RFC 9204).** `QpackEncoder` and `QpackDecoder` implement the 99-entry static table, dynamic table,
  field section prefix (Required Insert Count + Delta Base), indexed/literal representations, and Huffman coding.
- **Q-7 (HTTP/3, RFC 9114).** Encodes and decodes `DATA` (0x0), `HEADERS` (0x1), `CANCEL_PUSH` (0x3), `SETTINGS` (0x4),
  `PUSH_PROMISE` (0x5), `GOAWAY` (0x7), and `MAX_PUSH_ID` (0xd). `H3Client` and `H3Server` exchange HTTP/3 requests and
  responses over QUIC streams on `std.net.UdpSocket`.

## Tests

- Unit tests: `packages/quic/src/tests.ct` (`carrot test packages/quic`)
- Fixtures: `tests/quic/vectors.tsv`
- Driver check: `carrot_test_driver check_quic` (`tests/driver/src/programs/quic.txt`)
