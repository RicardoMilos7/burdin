# DNS client (`dns`, issue #552)

The official `dns` package is a recursive stub resolver written in Carrot on `std`, with `http` and `tls` for DNS
over HTTPS and DNS over TLS. A program loads it with `use dns` (no `[dependencies]` entry; PKG15). DNSSEC validation
is out of scope. `tests/dns` and `tests/s3_dns/fixtures` are the fixtures and their conformance case, and
`packages/dns/src/tests.ct` holds the package tests.

## DNS1: Messages and header flags

`DnsMessage` has public `id`, `flags`, `questions`, `answers`, `authority`, and `additional` fields.
`DnsMessage.query(id, name, rtype)` sets the RD bit (0x0100) and one class-IN question. The flag bits follow RFC 1035:

- QR 0x8000 (`is_response`, `set_response`), AA 0x0400 (`is_authoritative`), TC 0x0200 (`is_truncated`,
  `set_truncated`), RD 0x0100 (`recursion_desired`), RA 0x0080 (`recursion_available`,
  `set_recursion_available`).
- The low four bits are the RCODE (`rcode`, `set_rcode`). `RCode` names 0–5 and keeps others as `Unknown(u16)`.

`encode()` writes the compressed wire form, `encode_uncompressed()` writes no compression pointers, and both
produce the same logical message after `decode`. A message or record longer than 65535 bytes, or a section with more
than 65535 entries, is `DnsError.TooLarge`.

## DNS2: Domain names

`DnsName` is a sequence of labels ending implicitly at the root. `DnsName.parse` accepts presentation text:

- Labels are separated by `.`; one trailing `.` is optional, `.` is the root, and an empty label is rejected.
- A backslash escapes the next character. `\DDD` is a decimal byte escape and must have three digits with a value at
  most 255. Unescaped non-ASCII text is rejected (a label is bytes).
- Each label is 1 to 63 bytes and the wire form (length bytes, label bytes, and root byte) is at most 255 bytes.
- `to_text()` writes labels joined by `.`; bytes outside printable ASCII, and `.` and `\` inside a label, are escaped
  as `\.`, `\\`, or `\DDD`. The root prints `.`.
- Names compare with `==` and hash without regard to ASCII case (RFC 4343). `wire_len`, `label_count`, `is_root`,
  `is_subdomain_of`, `with_suffix`, and `from_labels` are the other helpers.

## DNS3: Compression and decoding

The encoder keeps a table of suffix name offsets. A suffix already written within the first 0x3fff bytes is replaced
by a two-byte `0xc000 | offset` pointer; suffixes of the same case are shared. Names in NS, CNAME, PTR, MX, and SOA
RDATA may be compressed; SRV and SVCB/HTTPS targets are written without compression (RFC 2782, RFC 9460).

The decoder accepts pointers anywhere a name can appear, including RDATA, and advances only over the original path.
It rejects:

- a pointer past the end of the message or a pointer chain longer than 128 jumps (a loop),
- label types with the 0x40 or 0x80 bits set (extended labels),
- a label length over 63 or a label or name past the message or over 255 decoded wire bytes,
- a wire message shorter than 12 bytes, truncated header counts, truncated RDATA, or trailing bytes after the last
  declared record.

Every failure is `DnsError.Wire { offset, reason }` with the byte offset where the fault was found.

## DNS4: Record types and RDATA

`RecordType` maps the numeric codes: A 1, NS 2, CNAME 5, SOA 6, PTR 12, MX 15, TXT 16, AAAA 28, SRV 33, OPT 41,
SVCB 64, HTTPS 65, ANY 255, and CAA 257; other numbers are `Unknown(u16)`. `RecordClass` covers IN 1, CS 2, CH 3,
HS 4, NONE 254, ANY 255, and `Unknown(u16)`. `to_u16`, `from_u16`, and `to_text` (the mnemonic, `TYPE<n>`,
`CLASS<n>`, or `RCODE<n>`) round-trip.

`RData` variants and their wire forms:

| Record | `RData` variant | RDATA |
| --- | --- | --- |
| A | `A(Ipv4Addr)` | 4 address bytes |
| AAAA | `Aaaa(Ipv6Addr)` | 16 address bytes |
| NS, CNAME, PTR | `Ns`, `Cname`, `Ptr(DnsName)` | one name |
| MX | `Mx { preference, exchange }` | `u16` preference and name |
| TXT | `Txt(List<List<u8>>)` | one or more length-prefixed strings, each at most 255 bytes |
| SRV | `Srv { priority, weight, port, target }` | three `u16`s and uncompressed target name |
| SOA | `Soa { mname, rname, serial, refresh, retry, expire, minimum }` | two names and five `u32`s |
| CAA | `Caa { flags, tag, value }` | `flags`, tag length, tag, value bytes as UTF-8 text |
| SVCB, HTTPS | `Svcb(SvcbRecord)` / `Https(SvcbRecord)` | `u16` priority, uncompressed target, then for each `SvcParam` a `u16` key, `u16` length, and bytes |
| any other, OPT, ANY | `Unknown(List<u8>)` | raw RDATA bytes preserved |

`Ipv4Addr` and `Ipv6Addr` have `new`, `octets`, `to_text` (dotted decimal or RFC 5952 lowercase compressed form with
the first longest zero run replaced by `::`), and `parse`. `IpAddr` is `V4(Ipv4Addr)` or `V6(Ipv6Addr)`;
`Ipv6Addr.parse` accepts `::` once and an embedded dotted IPv4 in the last group. Decoding rejects wrong-length A or
AAAA data, a trailing byte after a name, a truncated TXT string or SVCB parameter, a bad CAA tag, and a record whose
RDATA runs past the message.

## DNS5: Queries

`Resolver.query(name, rtype)` sends a recursive class-IN query and returns the full response. The response must have
QR set (`NotResponse`), the same transaction ID (`WrongId { expected, got }`), and RCODE NOERROR
(`Rcode { code, name }`). `lookup(name, rtype)` returns the typed `RData` of answers of that type; when the answer
has only a CNAME for the current name it follows it up to eight hops and then returns `NoRecords { name, rtype }`.
`lookup_a`, `lookup_aaaa`, `lookup_ptr`, and `lookup_txt` are typed wrappers; `lookup_ptr` queries
`reverse_name(&addr)` (`d.c.b.a.in-addr.arpa` or reversed nibbles under `ip6.arpa`).

## DNS6: Configuration

`ResolverConfig` has public fields `nameservers: List<ServerAddr>`, `search: List<String>`, `ndots: u32`, `timeout:
Duration`, `attempts: u32`, `rotate: bool`, and `use_vc: bool`. Defaults are no nameservers, no search list, ndots 1,
5 seconds, and 2 attempts.

`ResolverConfig.parse(text)` reads resolv.conf text. `#` and `;` start a comment. `nameserver` accepts only IPv4 or
IPv6 literals (invalid and unknown lines are ignored); `domain` replaces the search list with one name; `search`
replaces it with the following words; `options` understands `ndots:N`, `timeout:N` (N > 0 seconds), `attempts:N` (N >
0), `rotate`, and `use-vc`/`usevc`. If no nameserver was found, `127.0.0.1:53` is added. `from_file(path)` reads a
file and turns an I/O error into `DnsError.Io`. `system()` reads `/etc/resolv.conf` on Unix and on Windows reads the
`HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters` values `NameServer`, `DhcpNameServer`, `Domain`, and
`SearchList` and those of each `Interfaces\{name}` subkey.

`ServerAddr` is `host` and `port` (default 53); `parse` accepts `host`, `host:port`, and `[ipv6]:port`, and `to_text`
brackets IPv6 literals.

## DNS7: Transports, retries, and timeouts

`Resolver` has a public `config`, `transport`, and `cache_enabled`. The transport is:

- `Transport.Udp` (default): send one datagram and wait one response; a response with TC set is repeated over TCP
  against the same nameserver.
- `Transport.Tcp`: two-byte big-endian length prefix in both directions, used directly, or for UDP fallback, or when
  `config.use_vc` is set.
- `Transport.Tls { server_name, port }` (`Transport.dot(name)` sets port 853): DNS over TLS (RFC 7858), the same
  two-byte length prefix over a verified `tls.TlsStream`.
- `Transport.Https { url, method }` (`Transport.doh(url)` is GET, `Transport.doh_post(url)` is POST): DNS over HTTPS
  (RFC 8484). GET appends `dns=<base64url without padding>` to the URL query; POST sends the query as the body.
  Both send `Accept: application/dns-message`; POST sends `Content-Type: application/dns-message`; a non-200 status
  is `HttpStatus`, and the response body is decoded as a DNS message.

Each attempt waits at most `config.timeout` for the response; connect, read, and write on sockets and TLS streams use
that limit. One query tries each nameserver in order (starting at the next one per query when `rotate` is set) and
repeats the list `config.attempts` times, at least once. A socket, TLS, or HTTP timeout surfaces as
`DnsError.Timeout { server, attempts }`; other I/O, TLS, and HTTP failures carry the operation, server, URL, and
reason. `std` sockets are IPv4-only; an IPv6 nameserver is reported as an I/O error and IPv6 connection candidates
are skipped by `connect_tcp`.

## DNS8: DNS over TLS and HTTPS trust

`Resolver.trust(&TrustStore)` builds a `tls.ClientConfig` and an `http.Client` that trust exactly that store and use
them for future DoT and DoH queries. `Resolver.insecure_skip_verify()` turns certificate and host-name verification
off for both (tests only). Without either call, the system trust store is used and verification is on. A TLS or HTTP
configuration failure is reported as `DnsError.Tls` or `DnsError.Http`.

## DNS9: TTL cache

`Cache.new(max_entries)` (0 means unlimited) maps a question (`name`, `rtype`, `class`) to a response. `insert`
stores a response with records and a positive smallest TTL, returning false for an empty message or one whose
smallest TTL is 0. An entry expires after the smallest TTL among all its answer, authority, and additional records.
`get(question, now)` returns a clone whose record TTLs are reduced by the whole seconds since `insert`; a missing or
expired entry returns `None` and an expired entry is removed. When full, `insert` first removes expired entries and
then evicts the entry that expires first. `remove_expired(now)` drops expired entries and returns the count;
`clear()` and `len()` are provided. The resolver uses `Instant.now()` and its own 1024-entry cache; a cached
response is given the ID of the current query and does not touch the network.

## DNS10: Addresses and Happy Eyeballs

`happy_eyeballs_order(addresses)` follows RFC 8305 section 3's address ordering: it preserves the order within the
IPv4 and IPv6 families and interleaves them starting with the family of the first address; when a family runs out the
rest of the other family follows in order.

`Resolver.resolve(name)` queries A and AAAA, combines the `IpAddr` results, and returns them in Happy Eyeballs order;
when one query fails or has no records, the other family's addresses are returned. If both fail, the last error is
returned. `Resolver.connect_tcp(name, port, timeout)` resolves and orders, then tries each IPv4 candidate in that
order with `TcpStream.connect_timeout` until one connects.

## DNS11: Errors

`DnsError` is an `error enum` with variants `Name`, `Wire { offset, reason }`, `TooLarge { size }`, `Rcode { code,
name }`, `NoRecords { name, rtype }`, `NoNameservers`, `Timeout { server, attempts }`, `Io { op, server, reason }`,
`Tls { server, reason }`, `Http { url, reason }`, `HttpStatus { url, status }`, `Truncated`, `WrongId { expected,
got }`, and `NotResponse`. `is_timeout()` is true for `Timeout` and for the transport variants whose reason is
`timed out`. No DNS operation panics on malformed input or network failure.

## Verification

- Package unit and in-process tests: `packages/dns/src/tests.ct` (debug and release through `carrot test packages/dns`),
  covering name parsing and escapes, known-answer wire bytes, compression, malformed messages, every record type
  round trip, IPv4/IPv6 formatting and parsing, Happy Eyeballs order, reverse names, resolv.conf parsing and files,
  TTL cache decrement/expiry/eviction, UDP with retry and cache, UDP-to-TCP fallback, timeout, DNS over TLS, and DNS
  over HTTPS GET and POST against an in-process TLS server. Doc examples run with `carrot test --doc`.
- Fixtures: `tests/dns/wire.tsv` (known answers, exact compressed bytes, all-record-type round trips, malformed
  messages), `tests/dns/names.tsv`, `tests/dns/config.tsv` with `tests/dns/resolv/*.conf`, `tests/dns/happy.tsv`, and
  `tests/dns/cache.tsv`.
- Conformance case: `tests/s3_dns/fixtures` (`//@ run`, `//> cases=53 failures=0`) runs every fixture row, a reverse
  name case, and in-process UDP lookup, UDP-cache, TCP-fallback, and timeout cases.
- `target/carrot_test_driver check_dns` runs `carrot test packages/dns` in debug and release, builds a temporary
  program from the conformance case with `use dns` (checking the official pin in `carrot.lock`), verifies the fixture
  files and documentation exist, and runs the fixture program. CI runs it on Linux, macOS, and Windows in
  `tools-pkg-net`.
