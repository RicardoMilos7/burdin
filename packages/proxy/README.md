# proxy

Proxy support for outgoing TCP connections (issue #553; `spec/proxy.md`): HTTP `CONNECT` with Basic authentication,
SOCKS5 with no-auth and username/password (RFC 1928, RFC 1929) including remote DNS resolution, SOCKS4a,
`HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`/`NO_PROXY` handling, and a SOCKS5 server for tests. Use it with `use proxy`; no
`carrot.toml` entry is needed.

```carrot
use proxy

fn main(): Result<()> {
    let target = proxy.ProxyUrl.parse("socks5://127.0.0.1:1080")?
    let stream = target.connect("example.test", 443, Option.Some(Duration.from_secs(5)))?
    println("tunnel local port: {}", stream.local_addr()?.port())
    Result.Ok(())
}
```

## Proxy URLs

`ProxyUrl.parse` accepts `http://`, `socks5://` (and `socks5h://`), `socks4://`, and `socks4a://`, with an optional
`user:password@` (percent-decoded) and port; the default ports are 80 for `http` and 1080 for SOCKS. A value without a
scheme is an `http` proxy. `ProxyKind.scheme`, `ProxyKind.default_port`, and `ProxyUrl.to_text` complete the type.

`ProxyUrl.connect(target_host, target_port, timeout)` opens the tunnel and returns a `TcpStream`; for an HTTP proxy it
sends `CONNECT` with `Proxy-Authorization: Basic` when the URL has a user name, for SOCKS5 it offers no-auth and
username/password and sends host names for remote resolution, and for SOCKS4a it sends the user name as the user id and
the host name for the SOCKS4a extension. Failures are `ProxyError` values (`is_timeout`, `is_connection_failure`).

## Environment variables

`ProxySettings.from_env()` reads `HTTP_PROXY`/`http_proxy`, `HTTPS_PROXY`/`https_proxy`, `ALL_PROXY`/`all_proxy`, and
`NO_PROXY`/`no_proxy`; `ProxySettings.from_parts` takes the values directly. `proxy_for(scheme, host, port)` selects the
proxy for a target or returns `None` when `NO_PROXY` matches, and `connect` opens the tunnel or connects directly.
`no_proxy_matches(rules, host, port)` implements the matching rules: `*`, exact hosts and subdomains (a leading `.` or
`*.` is accepted), a trailing `:port`, and IPv4 CIDR ranges.

## Using it with `http`

The `http` client uses this package by default for proxy environment variables, and `Client.set_proxy` sets an explicit
proxy:

```carrot
use http

fn main(): Result<()> {
    let mut client = http.Client.new()
    client.set_proxy("http://127.0.0.1:3128")?
    let mut response = client.get("https://example.test/")?
    println("{}", response.text()?)
    Result.Ok(())
}
```

See `spec/http-client.md` (HC18) for the client's proxy rules (pooling, HTTPS over `CONNECT`, and no HTTP/3 through a
proxy).

## Test server

`Socks5Server` is a minimal SOCKS5 CONNECT server for tests: `Socks5Server.bind(auth)` listens on `127.0.0.1:0`,
`serve(count)` handles that many connections on their own threads, and `Socks5Auth.new(user, password)` enables RFC
1929 username/password authentication.

## Surface

```
ProxyUrl.parse(text) / to_text() / connect(host, port, timeout)
ProxyKind.Http / Socks5 / Socks4a, scheme(), default_port()
ProxySettings.from_env() / from_parts(http, https, all, no_proxy)
settings.proxy_for(scheme, host, port) / connect(scheme, host, port, timeout)
no_proxy_matches(rules, host, port)
ProxyError (error enum) with is_timeout() and is_connection_failure()
Socks5Server.bind(auth) / bind_addr(addr, auth) / port() / addr() / serve_one() / serve(count)
Socks5Auth.new(username, password)
```

## Tests

`tests/proxy/vectors.tsv` holds the URL, `NO_PROXY`, and environment-selection vectors. `packages/proxy/src/tests.ct`
runs scripted proxies and in-process servers, and `tests/s3_proxy` runs the `http` client over HTTP `CONNECT`, SOCKS5,
SOCKS4a, HTTPS through `CONNECT`, and the environment. `target/carrot_test_driver check_proxy` runs all of them.
