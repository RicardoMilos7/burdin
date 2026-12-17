# `dns`

A DNS client for Carrot (issue #552): a wire-format message codec with name compression, typed queries for A, AAAA,
CNAME, MX, TXT, SRV, NS, PTR, SOA, CAA, and HTTPS/SVCB, `/etc/resolv.conf` and Windows resolver configuration, UDP
with TCP fallback, retries and timeouts, a TTL-respecting cache, Happy Eyeballs address ordering, DNS over TLS, and
DNS over HTTPS, in pure Carrot on `http` and `tls`.

Version `0.1.0`. Use it with `use dns`; it is an official package, so `carrot.toml` needs no entry for it. The
package's own guide is [`packages/dns/README.md`](../../packages/dns/README.md), and its decisions are in
[`spec/dns.md`](../../spec/dns.md).

## Requirements

On Linux and macOS, `dns` imports `tls` and `http`, so a program that uses DNS over TLS or DNS over HTTPS links
OpenSSL 3 (see the [`tls` page](tls.md#requirements)). Plain UDP and TCP DNS needs nothing beyond the compiler and
`std`; on Windows TLS uses SChannel. DNSSEC validation is out of scope.

## Example

```carrot
use dns.{DnsMessage, DnsName, RecordType}

fn main() {
    let query = DnsMessage.query(0x1234, DnsName.parse("example.com").unwrap(), RecordType.A)
    let wire = query.encode().unwrap()
    assert_eq(DnsMessage.decode(wire.as_slice()).unwrap(), query)
    println("{:?}", query.questions[0].rtype)
}
```

## Surface

Every public item and public method, in source order. Signatures are exactly what `carrot doc` reports.

| Item | Signature | Summary |
| --- | --- | --- |
| `address.Ipv4Addr` | `struct Ipv4Addr : Copy, Clone, Eq, Hash` | An IPv4 address. |
| `address.Ipv4Addr.new` | `fn new(a: u8, b: u8, c: u8, d: u8): Ipv4Addr` | Builds an address from its four octets. |
| `address.Ipv4Addr.to_u32` | `fn to_u32(self): u32` | The address as one 32-bit number, the first octet in the highest byte. |
| `address.Ipv4Addr.from_u32` | `fn from_u32(bits: u32): Ipv4Addr` | The address from one 32-bit number. |
| `address.Ipv4Addr.octets` | `fn octets(self): (u8, u8, u8, u8)` | The four octets, in network order. |
| `address.Ipv4Addr.to_text` | `fn to_text(self): String` | The dotted-decimal text, such as `192.0.2.1`. |
| `address.Ipv4Addr.parse` | `fn parse(text: str): Option<Ipv4Addr>` | Parses the dotted-decimal form `a.b.c.d`. |
| `address.Ipv6Addr` | `struct Ipv6Addr : Copy, Clone, Eq, Hash` | An IPv6 address, stored as its sixteen octets in network order. |
| `address.Ipv6Addr.new` | `fn new(octets: [u8; 16]): Ipv6Addr` | Builds an address from its sixteen octets in network order. |
| `address.Ipv6Addr.octets` | `fn octets(self): [u8; 16]` | The sixteen octets in network order. |
| `address.Ipv6Addr.groups` | `fn groups(self): [u16; 8]` | The eight 16-bit groups, in order. |
| `address.Ipv6Addr.to_text` | `fn to_text(self): String` | The RFC 5952 text form: lowercase hexadecimal groups, the longest run of two or more zero groups replaced by |
| `address.Ipv6Addr.parse` | `fn parse(text: str): Option<Ipv6Addr>` | Parses an RFC 5952 or RFC 4291 text address. `::` may appear once; the last group may be a dotted IPv4 |
| `address.IpAddr` | `enum IpAddr : Copy, Clone, Eq, Hash, Debug` | An IPv4 or IPv6 address. |
| `address.IpAddr.to_text` | `fn to_text(self): String` | The address as text: dotted decimal, or the RFC 5952 IPv6 form. |
| `address.IpAddr.is_v4` | `fn is_v4(self): bool` | Whether this is an IPv4 address. |
| `address.IpAddr.is_v6` | `fn is_v6(self): bool` | Whether this is an IPv6 address. |
| `address.happy_eyeballs_order` | `fn happy_eyeballs_order(addresses: &List<IpAddr>): List<IpAddr>` | Orders addresses for connection attempts following Happy Eyeballs (RFC 8305, section 3): the list is split by |
| `address.reverse_name` | `fn reverse_name(addr: &IpAddr): DnsName` | The reverse-lookup name for an address: `d.c.b.a.in-addr.arpa` for IPv4, or the reversed nibbles under |
| `cache.Cache` | `struct Cache` | A cache of complete DNS responses keyed by question. A record's time to live counts down with the caller's clock, |
| `cache.Cache.new` | `fn new(max_entries: usize): Cache` | A cache that holds at most `max_entries` responses; 0 means no limit. |
| `cache.Cache.len` | `fn len(&self): usize` | How many responses are cached, including ones whose TTL has run out but have not been pruned yet. |
| `cache.Cache.clear` | `fn clear(&mut self)` | Drops every cached response. |
| `cache.Cache.insert` | `fn insert(&mut self, question: &DnsQuestion, message: &DnsMessage, now: Instant): bool` | Stores `message` for `question` at time `now`, if it has records with a positive TTL. Returns whether it was |
| `cache.Cache.get` | `fn get(&mut self, question: &DnsQuestion, now: Instant): Option<DnsMessage>` | Returns the cached response for `question` at time `now`, with all record TTLs reduced by the whole seconds |
| `cache.Cache.remove_expired` | `fn remove_expired(&mut self, now: Instant): usize` | Removes every entry whose TTL has run out at `now` and returns how many were removed. |
| `config.ServerAddr` | `struct ServerAddr : Clone, Eq, Debug` | A DNS server endpoint: a host and a port. |
| `config.ServerAddr.new` | `fn new(host: str, port: u16): ServerAddr` | A server at `host` and `port`. |
| `config.ServerAddr.parse` | `fn parse(text: str): Result<ServerAddr, DnsError>` | Parses `host`, `host:port`, or `[ipv6]:port`. A port that is not given is 53. |
| `config.ServerAddr.to_text` | `fn to_text(&self): String` | The endpoint as text: `host:port`, with brackets around an IPv6 literal. |
| `config.ResolverConfig` | `struct ResolverConfig : Clone, Eq, Debug` | The resolver configuration read from `/etc/resolv.conf`, the Windows registry, or built by hand. |
| `config.ResolverConfig.new` | `fn new(): ResolverConfig` | A configuration with no nameservers, no search list, `ndots` 1, a 5-second timeout and 2 attempts. |
| `config.ResolverConfig.parse` | `fn parse(text: str): ResolverConfig` | Parses `/etc/resolv.conf` text. Comments start at `#` or `;`; `nameserver`, `domain`, `search`, and the |
| `config.ResolverConfig.from_file` | `fn from_file(path: str): Result<ResolverConfig, DnsError>` | Reads the configuration from a file such as `/etc/resolv.conf`. |
| `config.ResolverConfig.system` | `fn system(): ResolverConfig` | The host's resolver configuration: `/etc/resolv.conf` on Unix, and the Tcpip registry parameters on Windows. |
| `errors.DnsError` | `error enum DnsError : Clone, Debug` | Every failure a DNS operation reports. A parsing, transport, or protocol failure is a value, never a panic. |
| `errors.DnsError.is_timeout` | `fn is_timeout(&self): bool` | Whether this error is a timeout: a DNS attempt timed out, or a transport reported a timed-out I/O operation. |
| `message.RecordType` | `enum RecordType : Copy, Clone, Eq, Hash, Debug` | A DNS record type (RFC 1035 and later assignments). |
| `message.RecordType.to_u16` | `fn to_u16(self): u16` | The numeric type code. |
| `message.RecordType.from_u16` | `fn from_u16(value: u16): RecordType` | The record type for a numeric code. |
| `message.RecordType.to_text` | `fn to_text(self): String` | The mnemonic text, such as `A` or `HTTPS`; an unknown type is `TYPE<n>`. |
| `message.RecordClass` | `enum RecordClass : Copy, Clone, Eq, Hash, Debug` | The class of a DNS question or record. |
| `message.RecordClass.to_u16` | `fn to_u16(self): u16` | The numeric class code. |
| `message.RecordClass.from_u16` | `fn from_u16(value: u16): RecordClass` | The class for a numeric code. |
| `message.RecordClass.to_text` | `fn to_text(self): String` | The mnemonic text, such as `IN`. |
| `message.RCode` | `enum RCode : Copy, Clone, Eq, Hash, Debug` | A DNS response code (RCODE). |
| `message.RCode.to_u16` | `fn to_u16(self): u16` | The numeric RCODE. |
| `message.RCode.from_u16` | `fn from_u16(value: u16): RCode` | The RCODE for a numeric value. |
| `message.RCode.to_text` | `fn to_text(self): String` | The mnemonic text, such as `NXDOMAIN`; an unknown code is `RCODE<n>`. |
| `message.SvcParam` | `struct SvcParam : Clone, Eq, Debug` | One key/value pair of a SVCB or HTTPS record (RFC 9460): `key` is the SvcParamKey and `value` its raw bytes. |
| `message.SvcbRecord` | `struct SvcbRecord : Clone, Eq, Debug` | The RDATA of an SVCB or HTTPS record (RFC 9460). |
| `message.RData` | `enum RData : Clone, Eq, Debug` | The data of a DNS record, typed by record kind. Unrecognized types keep their raw RDATA. |
| `message.DnsQuestion` | `struct DnsQuestion : Clone, Eq, Debug` | A DNS question: a name, a record type, and a class. |
| `message.DnsQuestion.new` | `fn new(name: DnsName, rtype: RecordType): DnsQuestion` | An Internet-class question. |
| `message.DnsRecord` | `struct DnsRecord : Clone, Eq, Debug` | One resource record. |
| `message.DnsMessage` | `struct DnsMessage : Clone, Eq, Debug` | A complete DNS message: header flags and the four sections. |
| `message.DnsMessage.query` | `fn query(id: u16, name: DnsName, rtype: RecordType): DnsMessage` | A standard recursive query for `name` and `rtype`, in class IN, with the given transaction ID. |
| `message.DnsMessage.is_response` | `fn is_response(&self): bool` | Whether the QR bit says this message is a response. |
| `message.DnsMessage.is_authoritative` | `fn is_authoritative(&self): bool` | Whether the AA bit says the answer is authoritative. |
| `message.DnsMessage.is_truncated` | `fn is_truncated(&self): bool` | Whether the TC bit says the response was truncated and should be repeated over TCP. |
| `message.DnsMessage.recursion_desired` | `fn recursion_desired(&self): bool` | Whether the RD bit asks for recursion. |
| `message.DnsMessage.recursion_available` | `fn recursion_available(&self): bool` | Whether the RA bit says the server offers recursion. |
| `message.DnsMessage.rcode` | `fn rcode(&self): RCode` | The response code in the low four bits of the flags. |
| `message.DnsMessage.set_response` | `fn set_response(&mut self, on: bool)` | Sets or clears the QR bit. |
| `message.DnsMessage.set_truncated` | `fn set_truncated(&mut self, on: bool)` | Sets or clears the TC bit. |
| `message.DnsMessage.set_recursion_available` | `fn set_recursion_available(&mut self, on: bool)` | Sets or clears the RA bit. |
| `message.DnsMessage.set_rcode` | `fn set_rcode(&mut self, rcode: RCode)` | Sets the response code bits. |
| `message.DnsMessage.encode` | `fn encode(&self): Result<List<u8>, DnsError>` | Encodes the message into DNS wire format, compressing repeated suffix names. |
| `message.DnsMessage.encode_uncompressed` | `fn encode_uncompressed(&self): Result<List<u8>, DnsError>` | Encodes the message without compression pointers. |
| `message.DnsMessage.decode` | `fn decode(data: [u8]): Result<DnsMessage, DnsError>` | Decodes a complete DNS wire message. Compression pointers are followed with loop and bounds checks; trailing |
| `name.DnsName` | `struct DnsName : Clone, Debug` | A domain name: a sequence of labels, ending implicitly at the root. Names compare without regard to ASCII case |
| `name.DnsName.root` | `fn root(): DnsName` | The root name `.`, with no labels. |
| `name.DnsName.parse` | `fn parse(text: str): Result<DnsName, DnsError>` | Parses a presentation-form name. Labels are separated by `.`; one trailing `.` marks the root and is optional. |
| `name.DnsName.to_text` | `fn to_text(&self): String` | The presentation form, without a trailing dot unless this is the root (`.`). Dots and backslashes inside a |
| `name.DnsName.is_root` | `fn is_root(&self): bool` | Whether this is the root name. |
| `name.DnsName.label_count` | `fn label_count(&self): usize` | How many labels the name has; the root has none. |
| `name.DnsName.wire_len` | `fn wire_len(&self): usize` | The length of the name when encoded on the wire, including the final root byte. |
| `name.DnsName.is_subdomain_of` | `fn is_subdomain_of(&self, other: &DnsName): bool` | Whether this name is `other` or a subdomain of `other`, comparing without regard to ASCII case. |
| `name.DnsName.with_suffix` | `fn with_suffix(&self, suffix: &DnsName): DnsName` | A name with the same labels and suffix `suffix` appended: `a` + (`b`, `c`) is `a.b.c`. |
| `name.DnsName.from_labels` | `fn from_labels(labels: &List<String>): Result<DnsName, DnsError>` | Builds a name from its labels, each a presentation-form label (escapes allowed). |
| `resolver.Transport` | `enum Transport : Clone, Eq, Debug` | How a `Resolver` carries its queries. |
| `resolver.Transport.dot` | `fn dot(server_name: str): Transport` | DNS over TLS on port 853, checking the certificate against `server_name`. |
| `resolver.Transport.doh` | `fn doh(url: str): Transport` | DNS over HTTPS with `GET`. |
| `resolver.Transport.doh_post` | `fn doh_post(url: str): Transport` | DNS over HTTPS with `POST`. |
| `resolver.DohMethod` | `enum DohMethod : Copy, Clone, Eq, Debug` | The HTTP method used for DNS over HTTPS. |
| `resolver.Resolver` | `struct Resolver : Clone` | A DNS resolver: a configuration, a transport, a TTL cache, and retry/timeout handling. Clone shares the cache and |
| `resolver.Resolver.new` | `fn new(config: ResolverConfig): Resolver` | A resolver with `config`, UDP transport, and a 1024-entry TTL cache. |
| `resolver.Resolver.system` | `fn system(): Resolver` | A resolver with the host's configuration (`ResolverConfig.system`). |
| `resolver.Resolver.trust` | `fn trust(&mut self, store: &TrustStore): Result<(), DnsError>` | Trusts exactly the authorities in `store` for DNS over TLS and DNS over HTTPS. |
| `resolver.Resolver.insecure_skip_verify` | `fn insecure_skip_verify(&mut self): Result<(), DnsError>` | Turns off certificate and host name verification for DNS over TLS and DNS over HTTPS. Use it only in tests. |
| `resolver.Resolver.clear_cache` | `fn clear_cache(&self)` | Empties the TTL cache. |
| `resolver.Resolver.cache_len` | `fn cache_len(&self): usize` | How many responses are in the TTL cache. |
| `resolver.Resolver.query` | `fn query(&self, name: &DnsName, rtype: RecordType): Result<DnsMessage, DnsError>` | Sends a query for `name` and `rtype` and returns the whole response message. A cached response is returned |
| `resolver.Resolver.lookup` | `fn lookup(&self, name: &DnsName, rtype: RecordType): Result<List<RData>, DnsError>` | Returns the typed RDATA of every answer of type `rtype`, following CNAME chains in the response up to eight |
| `resolver.Resolver.lookup_a` | `fn lookup_a(&self, name: &DnsName): Result<List<Ipv4Addr>, DnsError>` | The IPv4 addresses of `name`. |
| `resolver.Resolver.lookup_aaaa` | `fn lookup_aaaa(&self, name: &DnsName): Result<List<Ipv6Addr>, DnsError>` | The IPv6 addresses of `name`. |
| `resolver.Resolver.lookup_ptr` | `fn lookup_ptr(&self, addr: &IpAddr): Result<List<DnsName>, DnsError>` | The PTR names of `addr`, querying its `in-addr.arpa` or `ip6.arpa` reverse name. |
| `resolver.Resolver.lookup_txt` | `fn lookup_txt(&self, name: &DnsName): Result<List<String>, DnsError>` | The text of every TXT character string of `name`, decoded as UTF-8 with invalid bytes replaced. |
| `resolver.Resolver.resolve` | `fn resolve(&self, name: &DnsName): Result<List<IpAddr>, DnsError>` | Resolves `name` to IPv4 and IPv6 addresses and returns them in Happy Eyeballs (RFC 8305) order: the two |
| `resolver.Resolver.connect_tcp` | `fn connect_tcp(&self, name: &DnsName, port: u16, timeout: Duration): Result<TcpStream, DnsError>` | Resolves `name` and connects a TCP stream to `port` in Happy Eyeballs order, giving each attempt at most |

## Verification

`tests/dns` holds the fixture set (wire known answers and malformed messages, domain names, resolv.conf samples,
the TTL cache, Happy Eyeballs order, and all-record-type round trips), and `tests/s3_dns/fixtures` is the conformance
case that runs them and in-process UDP/TCP lookups. The package's unit tests and in-process DoT/DoH tests live in
`packages/dns/src/tests.ct`. `target/carrot_test_driver check_dns` runs the package tests in debug and release, builds
a fixture program with `use dns`, checks the official pin, and runs every fixture row; it runs on Linux, macOS, and
Windows.
