# Proxies

The `proxy` package (stage 3, issue #553; `packages/proxy`) opens outgoing TCP connections through HTTP `CONNECT`,
SOCKS5, and SOCKS4a proxies. It is an ordinary official package (`spec/packages.md`, PKG15-PKG18) written in Carrot over
`std`'s `TcpStream`, with no other package dependency. The `http` package imports it for `HTTP_PROXY`, `HTTPS_PROXY`,
`ALL_PROXY`, and `NO_PROXY` support (`spec/http-client.md`, HC18). The rule IDs are PX1-PX10. The package documentation,
`packages/proxy/README.md`, repeats the decisions for users.

The pure parts (URL parsing, `NO_PROXY` matching, and environment selection) are pinned by the fixture
`tests/proxy/vectors.tsv`, run by `tests/driver/src/programs/proxy.txt`. The networking parts are pinned by the unit and
documentation tests in `packages/proxy/src/tests.ct` (scripted proxy servers and an echo target in the same process) and
by the conformance program `tests/s3_proxy`, which runs the `http` client through every proxy kind, through TLS over
`CONNECT`, and with the environment variables set. No test reaches a real server on the Internet.
`carrot_test_driver check_proxy` runs all of them.

## PX1. Proxy URLs

`ProxyUrl.parse(text)` reads `scheme://[user[:password]@]host[:port]`, with an optional trailing `/`. The schemes are
`http` (default port 80), `socks5` and its alias `socks5h` (default port 1080, because SOCKS5 always sends host names
for remote resolution), and `socks4` and `socks4a` (default port 1080, both represented by `ProxyKind.Socks4a`). A text
without `://` is read as an `http` proxy. The scheme and host are lower-cased and credentials are percent-decoded; a bad
percent escape is `InvalidUrl`. An empty host, a port outside 1 to 65535, a path other than `/`, a query, a fragment, an
empty user info (`@host`), and an IPv6 proxy address are `InvalidUrl`; an unknown scheme is `UnsupportedScheme`. A space
or control character in the URL as written is `InvalidUrl`. `to_text` writes the URL with percent-encoded credentials
and the port always present, so two proxies that differ in any field have different text.

`ProxyKind.scheme` returns the scheme name (`socks4a` for both SOCKS4 schemes), and `ProxyKind.default_port` returns 80
or 1080. The fields `kind`, `host`, `port`, `username`, and `password` are public.

Tests: `tests/proxy/vectors.tsv` (`parse_ok`, `parse_err`); `parse and render proxy URLs` in `packages/proxy/src/tests.ct`.

## PX2. Errors

A failure is a `ProxyError`, never a panic: `InvalidUrl`, `UnsupportedScheme`, `InvalidInput`, `ConnectFailed`,
`Timeout`, `Io`, `HttpAuthRequired { status }` (an HTTP `407`), `HttpStatus { status, reason }`, `InvalidResponse`,
`AuthFailed`, `NoAcceptableAuth`, `MissingCredentials`, or `SocksRejected { code, message }`. `is_timeout` is true only
for `Timeout`; `is_connection_failure` is true for `ConnectFailed`, `Timeout`, and `Io`, so a caller can retry a safe
operation after a failure before the tunnel existed. `HttpError.Proxy(ProxyError)` in the `http` package delegates both
predicates (`spec/http-client.md`, HC18).

Tests: `connect failure and timeout classification` and the error cases in `packages/proxy/src/tests.ct`;
`tests/s3_proxy` checks the `http` error messages for `407`, failed SOCKS5 authentication, and `NO_PROXY`.

## PX3. Opening a tunnel

`ProxyUrl.connect(target_host, target_port, timeout)` connects to `proxy.host:proxy.port`, then performs the proxy's
handshake for `target_host:target_port` and returns the `TcpStream` as a tunnel to the target. `target_host` must not be
empty and `target_port` must not be 0. The timeout bounds the connection attempt and every wait of the handshake; the
returned stream has no timeout set. The connection to the proxy and each read or write of the handshake report
`Timeout` when they expire and `ConnectFailed` or `Io` otherwise. A failure closes the socket. The target host is never
resolved locally: an IPv4 literal is sent as address bytes, and every other name is sent to the proxy as a name.

Tests: `connect failure and timeout classification` in `packages/proxy/src/tests.ct`.

## PX4. HTTP CONNECT

An `http` proxy receives `CONNECT host:port HTTP/1.1`, `Host: host:port`, an optional
`Proxy-Authorization: Basic base64(user:password)` when the URL has a user name (an absent password is empty), and a
blank line; an IPv6 authority is bracketed. The reply is read one byte at a time up to 64 KiB so no byte after the head
is lost. The status line must be `HTTP/1.x` with a numeric status; `2xx` is success, `407` is
`HttpAuthRequired { status: 407 }`, any other status is `HttpStatus { status, reason }`, and a malformed line, a
non-numeric status, a premature close, or an oversized head is `InvalidResponse`. Credentials are taken from the proxy
URL; the request's own `Proxy-Authorization` header is not consumed.

Tests: `HTTP CONNECT with basic authentication and tunnel echo`, `HTTP CONNECT without authentication and proxy errors`
in `packages/proxy/src/tests.ct`; `http connect` and `http connect 407` in `tests/s3_proxy`.

## PX5. SOCKS5

A `socks5` proxy is spoken with RFC 1928 and RFC 1929. The greeting offers no-auth (`0x00`), and username/password
(`0x02`) when the URL has a user name; a `0xFF` choice is `NoAcceptableAuth`, and another method is `InvalidResponse`.
When `0x02` is chosen the client sends the user name and password (each at most 255 bytes; absent password is empty),
the server's version must be 1, and a non-zero status is `AuthFailed`; `0x02` without credentials is
`MissingCredentials`. The CONNECT request sends `0x01` with an IPv4 literal as address type 1, or every other target as
address type 3 (domain name) with its byte length, so the proxy resolves host names; a name longer than 255 bytes is
`InvalidInput`. The reply's reply code must be 0, otherwise it is `SocksRejected { code, message }` with the standard
RFC messages; the bound address and port are consumed for all three address types, and an unknown address type is
`InvalidResponse`.

Tests: `SOCKS5 sends host names for remote DNS and authenticates`, `SOCKS5 no-auth, auth failures, and reply errors` in
`packages/proxy/src/tests.ct`; `socks5` and `socks5 auth` in `tests/s3_proxy` (through the test server below).

## PX6. SOCKS4a

A `socks4a` proxy receives a SOCKS4 CONNECT: version 4, command 1, the port in network order, and either the four
octets of an IPv4 literal target or `0.0.0.1` followed by the user id (the URL's user name, empty when absent, at most
255 bytes, no NUL) and, for a host name, the name terminated by NUL (at most 255 bytes). An IPv4 target sends its four
octets and no name. An 8-byte reply is required; result code `90` is success, `91`, `92`, `93`, and any other code are
`SocksRejected { code, message }` with the standard messages, and a version other than 0 or 4 is `InvalidResponse`.

Tests: `SOCKS4a host name and literal IPv4` in `packages/proxy/src/tests.ct`; `socks4a` in `tests/s3_proxy`.

## PX7. The environment

`ProxySettings.from_env()` reads `HTTP_PROXY`/`http_proxy`, `HTTPS_PROXY`/`https_proxy`, `ALL_PROXY`/`all_proxy`, and
`NO_PROXY`/`no_proxy`. For each pair an upper-case non-empty variable wins over the lower-case one, and an empty
variable is unset. `ProxySettings.from_parts` takes the four values directly, trimming whitespace and treating empty as
unset. `settings.proxy_for(scheme, host, port)` returns `None` when `NO_PROXY` matches the target, then picks
`HTTPS_PROXY` for `https`, `HTTP_PROXY` for `http`, and falls back to `ALL_PROXY` for every scheme; it parses the
selected value with `ProxyUrl.parse`, so a malformed selected variable is that parse's `ProxyError`. An unselected
malformed variable is ignored. `settings.connect(scheme, host, port, timeout)` opens the selected proxy tunnel, or a
direct TCP connection when `proxy_for` returns `None`.

Tests: `settings pick variables and bypass targets`, `environment variables and precedence` in
`packages/proxy/src/tests.ct`; `settings` rows in `tests/proxy/vectors.tsv`; `env proxy` and `no proxy` in
`tests/s3_proxy`.

## PX8. `NO_PROXY` matching

`no_proxy_matches(rules, host, port)` splits the rules on commas and whitespace and trims each entry. Matching is
case-insensitive: `*` matches every host; an entry matches the host itself and every subdomain beneath it (a leading `.`
or `*.` is accepted and means the same); a trailing `:port` limits the entry to that port; an IPv4 CIDR entry
(`a.b.c.d/prefix`, prefix 0 to 32) matches an IPv4 target literal in its range; and an empty entry matches nothing.
The host is compared as given, without DNS resolution, so mapping a name requires a name or `*` entry.

Tests: `NO_PROXY matching rules` in `packages/proxy/src/tests.ct`; `no_proxy` rows in `tests/proxy/vectors.tsv`;
`no proxy` in `tests/s3_proxy`.

## PX9. A SOCKS5 server for tests

`Socks5Server` is a minimal SOCKS5 CONNECT server for in-process tests. `Socks5Auth.new(username, password)` creates
credentials. `Socks5Server.bind(auth)` listens on `127.0.0.1:0` and `bind_addr(addr, auth)` on a chosen address; `port`
and `addr` report the bound socket. With `auth` `Some`, the server requires method `0x02` and checks the user name and
password (reply status 1 on failure); with `None` it chooses no-auth (`0x00`) when offered, and replies `0xFF` when the
client offers no acceptable method. It accepts CONNECT (`0x01`) with an IPv4 or domain-name destination, replies with
the mapped SOCKS5 code when the target cannot be connected (connection refused 5, network unreachable 3, host
unreachable 4, timeout 6, other 1), and relays bytes both ways until either side closes. `serve_one` handles one
accepted connection on the calling thread; `serve(count)` accepts `count` connections, handles each on its own thread,
and returns when all have finished. It has no UDP ASSOCIATE or BIND support.

Tests: `SOCKS5 test server relays with and without credentials` in `packages/proxy/src/tests.ct`; `socks5` and
`socks5 auth` in `tests/s3_proxy`.

## PX10. The HTTP client and other callers

The `http` package imports `proxy` and exposes `Client.proxy`, `Client.proxy_from_env` (default true), `set_proxy`, and
`clear_proxy`; `spec/http-client.md` HC18 gives the exact rules, including the pool key and the `https` handshake over
the tunnel. Any other network package can call `ProxyUrl.connect` or `ProxySettings.connect` directly to open a tunnel
and use the returned `TcpStream` with its own protocol.

Tests: `tests/s3_proxy` (HTTP and HTTPS over `CONNECT`, SOCKS5, SOCKS4a, and the environment);
`tests/driver/src/programs/proxy.txt` plus `tests/proxy/vectors.tsv`.
