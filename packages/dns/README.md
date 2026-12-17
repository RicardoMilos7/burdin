# `dns`

Official Carrot package for DNS (issue #552; the behavior is `spec/dns.md`): a wire-format message codec with name
compression, typed queries, resolver configuration, a TTL cache, UDP/TCP lookup, DNS over TLS and DNS over HTTPS,
and Happy Eyeballs ordering. Load it with `use dns`; no `carrot.toml` entry is needed.

```carrot
use dns.{DnsMessage, DnsName, RecordType}

fn main() {
    let query = DnsMessage.query(0x1234, DnsName.parse("example.com").unwrap(), RecordType.A)
    let wire = query.encode().unwrap()
    let back = DnsMessage.decode(wire.as_slice()).unwrap()
    assert_eq(back, query)
    println("{}", query.questions[0].rtype)
}
```

DNS over TLS and HTTPS use the official `tls` and `http` packages, so a program that uses them links OpenSSL 3 on
Linux and macOS (`libssl-dev`, or `brew install openssl@3` with `LIBRARY_PATH`). On Windows TLS uses SChannel.
Plain UDP and TCP DNS needs only `std`. DNSSEC validation is out of scope.

## Wire format

- `DnsMessage` has `id`, `flags`, and the question, answer, authority, and additional sections. `query(id, name,
  rtype)` builds a recursive query; `encode()`, `encode_uncompressed()`, and `decode(bytes)` convert between the
  message and DNS wire format.
- Name compression is both written and read. Decoding follows pointers with bounds and loop checks, rejects
  extended label types, labels over 63 bytes, names over 255 wire bytes, truncated RDATA, and trailing bytes.
- `DnsName` parses and prints presentation names with `.`, backslash escapes, and `\DDD` byte escapes. Names compare
  and hash without regard to ASCII case.
- `RecordType`, `RecordClass`, and `RCode` cover the standard codes and keep unknown numbers in an `Unknown` variant.
- `RData` is typed for `A`, `AAAA`, `NS`, `CNAME`, `PTR`, `MX`, `TXT`, `SRV`, `SOA`, `CAA`, `SVCB`, and `HTTPS`;
  unrecognized record types keep their raw bytes in `RData.Unknown`.

## Resolver configuration and cache

- `ResolverConfig.parse(text)` reads `/etc/resolv.conf`: `nameserver`, `domain`, `search`, and the `options`
  `ndots:`, `timeout:`, `attempts:`, `rotate`, and `use-vc`. `from_file` reads a path, and `system()` reads
  `/etc/resolv.conf` on Unix or the Tcpip registry parameters (`NameServer`, `DhcpNameServer`, `Domain`,
  `SearchList`, including per-interface keys) on Windows.
- `ServerAddr` is a host and port, with `parse` accepting `host`, `host:port`, and `[ipv6]:port`.
- `Cache` stores responses by question. It expires an entry after the smallest TTL of its records, decrements every
  record's TTL by the whole seconds elapsed, skips zero-TTL responses, and evicts the entry that expires first when
  full.

## Resolver

`Resolver.new(config)` resolves over UDP with TCP fallback on truncation, retries up to `config.attempts`, waits
`config.timeout` per attempt, rotates nameservers when `config.rotate` is set, and uses TCP from the start when
`config.use_vc` is set. Responses must match the query ID, be marked as responses, and have RCODE NOERROR. A TTL
cache (1024 entries by default) answers repeated questions without a network round trip; `clear_cache()` and
`cache_len()` inspect it.

- `query(name, rtype)` returns the whole response message; `lookup(name, rtype)` returns the typed `RData` answers
  and follows CNAME chains up to eight hops.
- `lookup_a`, `lookup_aaaa`, `lookup_ptr`, `lookup_txt` are typed convenience methods. `lookup_ptr(addr)` builds the
  `in-addr.arpa` or `ip6.arpa` reverse name with `reverse_name`.
- `resolve(name)` queries both A and AAAA and returns `IpAddr` values ordered by `happy_eyeballs_order` (RFC 8305):
  the two families are interleaved starting with the family of the first address, keeping each family's order.
  `connect_tcp(name, port, timeout)` resolves, orders, and tries the IPv4 candidates with
  `TcpStream.connect_timeout` (std sockets are IPv4-only, so IPv6 candidates are skipped).
- Set `resolver.transport` to `Transport.Udp` (default), `Transport.Tcp`, `Transport.Tls { server_name, port }`
  (or `Transport.dot(server_name)` for port 853), or `Transport.Https { url, method }`
  (`Transport.doh(url)` for GET, `Transport.doh_post(url)` for POST per RFC 8484). DoH sends
  `Accept: application/dns-message`, POSTs `Content-Type: application/dns-message`, requires HTTP 200, and parses
  the DNS message in the body.
- `trust(&TrustStore)` verifies DoT and DoH against exactly those authorities; `insecure_skip_verify()` is for
  tests only. Both use the `tls` and `http` packages.

## Tests

`packages/dns/src/tests.ct` has unit tests and in-process servers over loopback for UDP, UDP-to-TCP fallback, DoT,
and DoH (GET and POST), plus timeout and cache cases. `tests/dns/` holds the fixture files (wire known answers,
malformed messages, names, the TTL cache, Happy Eyeballs order, and resolv.conf samples), and `tests/s3_dns/fixtures`
is the conformance case that runs them with in-process UDP/TCP lookups. `target/carrot_test_driver check_dns` runs
the package tests in debug and release, builds a fixture program with `use dns`, checks the official pin, and runs
every fixture row on Linux, macOS, and Windows.
