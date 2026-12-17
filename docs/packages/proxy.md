# proxy

Proxy support for outgoing TCP connections: HTTP `CONNECT` with Basic authentication, SOCKS5 with no-auth and username/password (including remote DNS resolution), SOCKS4a, `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`/`NO_PROXY` handling, and a SOCKS5 server for tests, in pure Carrot (issue #553; `spec/proxy.md`).

Version `0.1.0`. Use it with `use proxy`; it is an official package, so `carrot.toml` needs no entry for it. The package's own guide is [`packages/proxy/README.md`](../../packages/proxy/README.md), and its decisions are in [`spec/proxy.md`](../../spec/proxy.md).

## Requirements

Nothing beyond the compiler and `std` (`TcpStream`, percent-encoding, and base64).

## Worked example

Parses proxy URLs, checks `NO_PROXY` rules, and selects a proxy from the environment without opening a socket.

```carrot
use proxy

fn main() {
    let p = proxy.ProxyUrl.parse("socks5://ada:s3cret@proxy.test:1080").unwrap()
    println("{} {}:{}", p.kind.scheme(), p.host, p.port)
    println("bypass: {}", proxy.no_proxy_matches("localhost,.internal.test", "api.internal.test", 443))
    let settings = proxy.ProxySettings.from_parts(
        Option.Some("http://127.0.0.1:3128".to_string()),
        Option.None,
        Option.None,
        Option.Some("localhost".to_string()),
    )
    println("proxy: {:?}", settings.proxy_for("http", "example.test", 80).unwrap().unwrap().host)
}
```

Save it as `main.ct` and run it with `carrot run main.ct`, or copy the body into a package that declares `use proxy`. Every public item's doc comment is a runnable example, checked by `carrot test --doc`.

## Surface

Every public item and public method. Names are shown as `carrot doc` shows them: an item is `module.Name`, and a public method is `module.Type.method`. Each row's summary is the first sentence of the item's doc comment; the full text and the examples are on the generated site.

| Item | Signature | Summary |
| --- | --- | --- |
| `errors.ProxyError` | `error enum ProxyError : Clone, Eq, Debug` | An error from parsing a proxy URL, selecting a proxy, or opening a tunnel through one. |
| `errors.ProxyError.is_connection_failure` | `fn is_connection_failure(&self): bool` | Whether the failure happened before a tunnel was established, so repeating a safe request may succeed. |
| `errors.ProxyError.is_timeout` | `fn is_timeout(&self): bool` | Whether the failure was a timeout waiting for the proxy or the connection to it. |
| `settings.no_proxy_matches` | `fn no_proxy_matches(rules: str, host: str, port: u16): bool` | Whether `host:port` matches the comma- or whitespace-separated `NO_PROXY` rules (PX8). |
| `settings.ProxySettings` | `struct ProxySettings : Clone, Eq, Debug` | Proxy settings read from the environment (PX7): `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, and `NO_PROXY`, with. |
| `settings.ProxySettings.connect` | `fn connect( &self, scheme: str, host: str, port: u16, timeout: Option<Duration>, ): Result<TcpStream, ProxyError>` | Opens a TCP connection to `host:port`, through the selected proxy when one applies and directly otherwise. |
| `settings.ProxySettings.from_env` | `fn from_env(): ProxySettings` | Reads the environment: `HTTP_PROXY`/`http_proxy`, `HTTPS_PROXY`/`https_proxy`, `ALL_PROXY`/`all_proxy`, and. |
| `settings.ProxySettings.from_parts` | `fn from_parts( http_proxy: Option<String>, https_proxy: Option<String>, all_proxy: Option<String>, no_proxy: Option<String>, ): ProxySettings` | Settings with the given values, for tests or configuration files. |
| `settings.ProxySettings.proxy_for` | `fn proxy_for(&self, scheme: str, host: str, port: u16): Result<Option<ProxyUrl>, ProxyError>` | The proxy for a target scheme, host, and port (PX7), or `None` when `NO_PROXY` covers the target or no. |
| `socks5_server.Socks5Auth` | `struct Socks5Auth : Clone, Eq, Debug` | Username and password for a `Socks5Server` that requires authentication (RFC 1929). |
| `socks5_server.Socks5Auth.new` | `fn new(username: str, password: str): Socks5Auth` | Creates credentials for `username` and `password`. |
| `socks5_server.Socks5Server` | `struct Socks5Server` | A minimal SOCKS5 CONNECT server for tests (PX9). |
| `socks5_server.Socks5Server.addr` | `fn addr(&self): String` | The `127.0.0.1:port` address the server listens on. |
| `socks5_server.Socks5Server.bind` | `fn bind(auth: Option<Socks5Auth>): Result<Socks5Server, ProxyError>` | Starts a server on `127.0.0.1:0` (an ephemeral port). |
| `socks5_server.Socks5Server.bind_addr` | `fn bind_addr(addr: str, auth: Option<Socks5Auth>): Result<Socks5Server, ProxyError>` | Starts a server on `addr`, such as `127.0.0.1:0`. |
| `socks5_server.Socks5Server.port` | `fn port(&self): u16` | The port the server listens on. |
| `socks5_server.Socks5Server.serve` | `fn serve(&self, count: usize): Result<(), ProxyError>` | Accepts and serves exactly `count` connections, each on its own thread, and returns when all of them have. |
| `socks5_server.Socks5Server.serve_one` | `fn serve_one(&self): Result<(), ProxyError>` | Accepts one connection and serves it on the calling thread. |
| `url.ProxyKind` | `enum ProxyKind : Copy, Clone, Eq, Debug` | The protocol a proxy speaks. |
| `url.ProxyKind.default_port` | `fn default_port(self): u16` | The port used when a proxy URL gives none: 80 for `http`, 1080 for both SOCKS schemes. |
| `url.ProxyKind.scheme` | `fn scheme(self): String` | The scheme name for this proxy kind. |
| `url.ProxyUrl` | `struct ProxyUrl : Clone, Eq, Debug` | A parsed proxy endpoint: `scheme://[user[:password]@]host[:port]`. |
| `url.ProxyUrl.connect` | `fn connect(&self, target_host: str, target_port: u16, timeout: Option<Duration>): Result<TcpStream, ProxyError>` | Opens a TCP tunnel to `target_host:target_port` through this proxy (PX3). |
| `url.ProxyUrl.parse` | `fn parse(text: str): Result<ProxyUrl, ProxyError>` | Parses `text` (PX1). |
| `url.ProxyUrl.to_text` | `fn to_text(&self): String` | The URL written out again. |

## Verification

`carrot_test_driver check_proxy` runs the package's unit and doc tests in debug and release, the vectors in `tests/proxy/vectors.tsv`, and the conformance program `tests/s3_proxy` (HTTP CONNECT, SOCKS5, SOCKS4a, HTTPS through CONNECT, and the environment). Run it with `target/carrot_test_driver check_proxy`.
