# `quic`

Official QUIC v1 (RFC 9000 / 9001 / 9002), QPACK (RFC 9204), and HTTP/3 (RFC 9114) package for Carrot, implemented
natively over `std.net.UdpSocket` and `crypto`.

```carrot
use quic
```

## Features

- **Variable-length integers (`varint`)**: RFC 9000 Section 16 1/2/4/8-byte varint codec up to `2^62 - 1`.
- **Packets & protection (`packet`)**: QUIC v1 Long and Short headers, RFC 9001 Initial salt + HKDF-Expand-Label key
  derivation, and AES-128-GCM packet protection.
- **Frames (`frame`)**: encode/decode for all QUIC v1 transport frames (`PADDING`, `PING`, `ACK`, `RESET_STREAM`,
  `STOP_SENDING`, `CRYPTO`, `NEW_TOKEN`, `STREAM`, `MAX_DATA`, `MAX_STREAM_DATA`, `MAX_STREAMS`, `DATA_BLOCKED`,
  `STREAM_DATA_BLOCKED`, `STREAMS_BLOCKED`, `NEW_CONNECTION_ID`, `RETIRE_CONNECTION_ID`, `PATH_CHALLENGE`,
  `PATH_RESPONSE`, `CONNECTION_CLOSE`, `HANDSHAKE_DONE`).
- **Loss detection & NewReno (`recovery`)**: RFC 9002 RTT estimator (`smoothed_rtt`, `rttvar`, `min_rtt`), packet-number
  threshold loss detection, PTO calculation, and NewReno congestion control.
- **QUIC transport (`conn`)**: `QuicClient`, `QuicServer`, `QuicConnection`, and `QuicStream` over `UdpSocket`.
- **QPACK (`qpack`)**: RFC 9204 static table (99 entries), dynamic table, field section prefix, and Huffman coding.
- **HTTP/3 (`h3`)**: RFC 9114 frames (`DATA`, `HEADERS`, `CANCEL_PUSH`, `SETTINGS`, `PUSH_PROMISE`, `GOAWAY`,
  `MAX_PUSH_ID`), `H3Client`, and `H3Server`.

See `spec/quic.md` for the full specification and design decisions.
