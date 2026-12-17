---
title: DNS
description: "Resolve names with the dns package: wire messages, resolver configuration, caching, UDP/TCP, DNS over TLS and HTTPS, and Happy Eyeballs ordering."
---

The official `dns` package is a DNS client written in Carrot. Import it with `use dns`; no
`carrot.toml` entry is needed. Plain lookups use `std` sockets. DNS over TLS and DNS over HTTPS
use the official `tls` and `http` packages, so a program that uses them links OpenSSL 3 on Linux
and macOS and SChannel on Windows. DNSSEC validation is not part of the package.

## Messages and records

`DnsMessage` encodes and decodes the wire format, including name compression in questions and
RDATA. `DnsName` parses presentation names with escapes and compares them without regard to ASCII
case.

```carrot
use dns.{DnsMessage, DnsName, RecordType}

fn main() {
    let query = DnsMessage.query(0x1234, DnsName.parse("example.com").unwrap(), RecordType.A)
    let wire = query.encode().unwrap()
    assert_eq(wire.len(), 29)
    let back = DnsMessage.decode(wire.as_slice()).unwrap()
    assert_eq(back, query)
    assert(back.recursion_desired())
    println("{:04x} {:?} {}", back.id, back.questions[0].rtype, back.questions[0].name)
}
```

The typed RDATA covers `A`, `AAAA`, `NS`, `CNAME`, `PTR`, `MX`, `TXT`, `SRV`, `SOA`, `CAA`,
`SVCB`, and `HTTPS`; unknown record types keep their bytes in `RData.Unknown`. `RecordType`,
`RecordClass`, and `RCode` keep unknown numeric values in their `Unknown` variants.

```carrot
use dns.{DnsName, DnsRecord, Ipv4Addr, RData, RecordClass, RecordType}

fn main() {
    let record = DnsRecord {
        name: DnsName.parse("example.com").unwrap(),
        rtype: RecordType.A,
        class: RecordClass.In,
        ttl: 300,
        data: RData.A(Ipv4Addr.new(192, 0, 2, 1)),
    }
    match record.data {
        RData.A(addr) => println("{}", addr.to_text()),
        _ => println("not an A record"),
    }
}
```

## Configuration and cache

`ResolverConfig.parse` reads `/etc/resolv.conf` text (`nameserver`, `domain`, `search`, and
`options ndots:`, `timeout:`, `attempts:`, `rotate`, `use-vc`). `ResolverConfig.from_file` reads a
file, and `ResolverConfig.system()` reads `/etc/resolv.conf` on Unix or the Tcpip registry
parameters on Windows.

```carrot
use dns.{ResolverConfig, ServerAddr}

fn main() {
    let config = ResolverConfig.parse("nameserver 192.0.2.53\noptions timeout:2 attempts:3\nsearch example.test\n")
    assert_eq(config.nameservers.len(), 1)
    assert_eq(config.nameservers[0].to_text().as_str(), "192.0.2.53:53")
    assert_eq(config.attempts, 3)
    assert_eq(config.timeout.as_secs(), 2)
    assert_eq(config.search[0].as_str(), "example.test")
}
```

`Cache` stores responses by question, expires them after the smallest TTL of their records, and
counts TTLs down by whole elapsed seconds. The resolver uses one automatically; you can also use
a `Cache` directly with explicit `std.time.Instant` values.

```carrot
use dns.{Cache, DnsMessage, DnsName, DnsQuestion, DnsRecord, Ipv4Addr, RData, RecordClass, RecordType}
use std.time.{Duration, Instant}

fn main() {
    let t0 = Instant.from_start(Duration.zero())
    let t5 = Instant.from_start(Duration.from_secs(5))
    let question = DnsQuestion.new(DnsName.parse("example.com").unwrap(), RecordType.A)
    let mut message = DnsMessage.query(1, question.name.clone(), RecordType.A)
    message.answers.push(DnsRecord {
        name: question.name.clone(),
        rtype: RecordType.A,
        class: RecordClass.In,
        ttl: 10,
        data: RData.A(Ipv4Addr.new(192, 0, 2, 1)),
    })
    let mut cache = Cache.new(16)
    assert(cache.insert(&question, &message, t0))
    assert_eq(cache.get(&question, t5).unwrap().answers[0].ttl, 5)
    assert(cache.get(&question, Instant.from_start(Duration.from_secs(10))).is_none())
}
```

## Resolving

`Resolver` sends UDP queries with TCP fallback when the TC bit is set, retries nameservers up to
`config.attempts` times, waits `config.timeout` per attempt, and rotates nameservers when
`config.rotate` is set. `lookup_a`, `lookup_aaaa`, `lookup_ptr`, `lookup_txt`, and `lookup` return
typed answers; `lookup` follows CNAME chains up to eight hops. `query` returns the whole response
message. A cached answer does not touch the network.

```carrot
use dns.{Resolver, ResolverConfig, ServerAddr, Transport}
use std.time.Duration

fn main() {
    let mut config = ResolverConfig.new()
    config.nameservers.push(ServerAddr.new("127.0.0.1", 53))
    config.timeout = Duration.from_secs(2)
    let mut resolver = Resolver.new(config)
    // Choose UDP (the default), TCP, DNS over TLS, or DNS over HTTPS.
    resolver.transport = Transport.dot("dns.example")
    assert_eq(format("{:?}", resolver.transport).contains("Tls"), true)
    assert_eq(format("{:?}", Transport.doh("https://dns.example/dns-query")).contains("Https"), true)
}
```

DNS over HTTPS uses RFC 8484: `Transport.doh(url)` sends `GET` with the base64url-encoded query in
the `dns` parameter, and `Transport.doh_post(url)` sends the wire message as the body with
`Content-Type: application/dns-message`. `Transport.dot(server_name)` uses port 853.
`Resolver.trust(&TrustStore)` verifies DoT and DoH against the given certificate authorities;
`Resolver.insecure_skip_verify()` turns verification off for tests.

For dual-stack names, `Resolver.resolve(name)` queries A and AAAA and returns `IpAddr` values in
Happy Eyeballs order (RFC 8305): the IPv4 and IPv6 lists keep their relative order and are
interleaved starting with the family of the first address. `happy_eyeballs_order` exposes the
ordering directly, `reverse_name` builds `in-addr.arpa` and `ip6.arpa` names, and
`Resolver.connect_tcp(name, port, timeout)` tries the ordered IPv4 candidates with
`TcpStream.connect_timeout`.

```carrot
use dns.{IpAddr, Ipv4Addr, Ipv6Addr, happy_eyeballs_order, reverse_name}

fn main() {
    let v4 = IpAddr.V4(Ipv4Addr.new(192, 0, 2, 1))
    let v6 = IpAddr.V6(Ipv6Addr.parse("2001:db8::1").unwrap())
    let ordered = happy_eyeballs_order(&List.from([v6, v4]))
    assert_eq(ordered[0], v6)
    assert_eq(ordered[1], v4)
    assert_eq(reverse_name(&v4).to_text().as_str(), "1.2.0.192.in-addr.arpa")
}
```

The precise rules, record layouts, error variants, and test list are in
[`spec/dns.md`](https://github.com/RicardoMilos7/carrot/blob/main/spec/dns.md). The package guide
is [`packages/dns/README.md`](https://github.com/RicardoMilos7/carrot/blob/main/packages/dns/README.md).
