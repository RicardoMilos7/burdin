# dbnet

What the network database drivers share (stage 3, issue #269; `spec/databases.md`, DB9). `use dbnet` loads it; it is
meant for drivers, not programs.

```burdin
use dbnet.{Stream, TlsMode, TlsOptions}

fn open(host: str): Stream {
    let stream = Stream.connect(host, 5432, Duration.from_secs(5)).unwrap()
    stream.start_tls(host, &TlsOptions.new(TlsMode.VerifyFull)).unwrap()
}
```

- `Stream`: a buffered TCP connection with a timeout that can start TLS (through `tls`, so it links OpenSSL 3) after a
  driver's own negotiation; a failure marks it broken.
- `TlsMode` (`Disable`, `Prefer`, `Require`, `VerifyFull`) and `TlsOptions` (the trust roots and ALPN).
- `Writer` and `Reader`: big- and little-endian integers, floats, C strings, and patched lengths.
- `Scram`: SCRAM-SHA-256 (RFC 5802 and RFC 7677), checked against the RFC's exchange.
