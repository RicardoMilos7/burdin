# `quic`

Official QUIC v1 (RFC 9000/9001/9002), QPACK (RFC 9204), and HTTP/3 (RFC 9114) package over `std.net.UdpSocket` and
`crypto`.

```carrot
use quic
```

- Variable-length integers, QUIC v1 Long/Short packet headers, RFC 9001 Initial key derivation, and AES-128-GCM protection.
- QUIC v1 transport frames, bidirectional/unidirectional streams, and connection/stream flow control.
- RFC 9002 loss detection (RTT estimation, packet-number threshold, PTO) and NewReno congestion control.
- RFC 9204 QPACK header compression and RFC 9114 HTTP/3 framing, `H3Client`, and `H3Server`.

Specification: `spec/quic.md`.
