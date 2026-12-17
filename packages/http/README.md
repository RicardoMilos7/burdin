# http

An HTTP/1.1 client over `std`'s `TcpStream`, and over TLS for `https` (issue #260, with #328, #329, and #330; the
behavior is `spec/http-client.md`). Use it with `use http`; no `carrot.toml` entry is needed.

```carrot
use http

fn main(): Result<()> {
    let client = http.Client.new()
    let mut response = client.get("http://example.test/greet?name=carrot")?
    println("{} {}", response.status, response.reason)
    println("{}", response.text()?)
    Result.Ok(())
}
```

## https

`https` URLs work the same way as `http` ones: `client.get("https://example.test/")`. The connection is TLS provided by
the official `tls` package (`spec/tls.md`), which `http` imports, so a program that uses `http` links OpenSSL 3
(`libssl-dev` on Linux, `brew install openssl@3` with `LIBRARY_PATH` on macOS; on Windows the driver finds an
installation itself, and `packages/tls/README.md` has the table). There is no switch to leave TLS out: `tls` is part of
`http`'s graph whenever `http` is used.

The server is verified: its certificate chain against the system's trust store, and its name against the host in the
URL (which is also sent as SNI). A failure is `HttpError.Tls(TlsError)` with the reason, it is never retried, and the
request is never sent, in plain text or otherwise. A program that names `tls` types (`TrustStore`, `ClientConfig`)
imports `tls` too; `http` does not re-export them (both packages are in the program's graph):

```carrot
// example: https
use http
use tls.TrustStore

fn main(): Result<()> {
    // The default client trusts the system's authorities.
    let client = http.Client.new()
    match client.get("https://example.test/") {
        Result.Ok(response) => println("{}", response.status),
        Result.Err(e) => {
            if e.is_verification() {
                println("the certificate is not acceptable: {}", e)
            } else {
                println("failed: {}", e)
            }
        }
    }

    // A program that knows its authority trusts exactly that one.
    let mut trust = TrustStore.empty()
    trust.add_pem_file("ca.pem")?
    let mut pinned = http.Client.new()
    pinned.trust(&trust)?
    let mut response = pinned.get("https://internal.example/")?
    println("{}", response.text()?)
    Result.Ok(())
}
```

`client.trust(store)` trusts exactly the authorities in a `tls.TrustStore`, `client.tls_config(config)` takes a whole
`tls.ClientConfig` (a minimum version, a client certificate), and `client.insecure_skip_verify()` turns verification
off: the connection is encrypted but talks to anyone, so it is for tests. The client offers the ALPN protocol
`http/1.1` and nothing else. Connections are pooled per scheme, host, and port, so an `http` and an `https` connection
to one port are never swapped; clones of a client share the pool, so give a client with another trust store its own
`Client.new()`. A TLS connection that ends without `close_notify` is not an orderly end: a body cut that way is
`HttpError.BodyTruncated`, even when the body has no length. The TLS handshake is bounded by `connect_timeout`.

Proxies are supported through the official `proxy` package (`spec/proxy.md`): `HTTP_PROXY`, `HTTPS_PROXY`,
`ALL_PROXY`, and `NO_PROXY` are honored by default, `client.set_proxy(url)` sets an explicit proxy, and the client tunnels
`http` and `https` with HTTP `CONNECT`, SOCKS5, or SOCKS4a (`spec/http-client.md`, HC18). Not provided: proxy
authentication beyond the credentials in the proxy URL, HTTP/3 over a proxy, session resumption, and any check beyond
what `tls` does (no revocation, no pinning). This is an experiment, not a security claim.

## Surface

```
Client.new()                                    a client with the defaults below
client.get(url) / head(url) / delete(url)       Result<Response, HttpError>
client.post(url, body) / put(url, body)         the body is text
client.send(request)                            any method, headers, and body
client.trust(store) / tls_config(config)        https: the authorities to trust, or a whole tls.ClientConfig
client.insecure_skip_verify()                   https: no verification (tests only)
client.set_proxy(url) / clear_proxy()           explicit proxy, or back to the environment (HC18)
client.idle_connections() / close_idle()        the connection pool

Request.new(method, url)                        Result<Request, HttpError>; also get, head, post, put, delete
request.header(name, value) / body_text(text) / body_bytes(bytes)

Response { status, reason, headers, url, redirects }
response.header(name) / is_success() / is_redirect() / trailers()
response.text() / bytes() / discard(limit) / close()
response.body                                   a `Read` over the body, for streaming

Url.parse(text) / join(reference) / to_text()   Url { scheme, host, port, path, query }
Headers                                         add, set, get, get_all, contains, remove, has_token
HttpError                                       an `error enum`: one variant per kind of failure (`Tls(TlsError)` for https)
```

The `Client` settings are public fields:

| field | default | meaning |
| --- | --- | --- |
| `connect_timeout` | 10 s | the limit on opening a connection |
| `read_timeout` | 30 s | the limit on any one wait for bytes, in the head and in the body |
| `total_timeout` | none | the limit on one `send`, redirects and retries included |
| `follow_redirects` | `true` | follow `301`, `302`, `303`, `307`, and `308` |
| `max_redirects` | 10 | more redirects than this is `HttpError.TooManyRedirects` |
| `max_retries` | 2 | how often a request that failed before any response byte is sent again |
| `retry_backoff`, `max_backoff` | 100 ms, 2 s | the wait before a retry, doubling up to the maximum |
| `retry_on_503` | `false` | repeat a safe request that got `503`, after its `Retry-After` |
| `user_agent` | `carrot-http/0.1` | sent unless the request has its own |
| `max_idle_per_host`, `idle_timeout` | 4, 30 s | the pool; `0` idle connections turns reuse off |
| `max_body` | 16 MiB | a body larger than this is `HttpError.BodyTooLarge` |
| `proxy` | `None` | explicit `proxy.ProxyUrl` for every request; `set_proxy(url)` sets it |
| `proxy_from_env` | `true` | use `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, and `NO_PROXY` when `proxy` is `None` |

A body that is read to its end gives its connection back to the pool, so the next request to the same host and port
reuses it. A body that is dropped unread closes the connection instead.

## Proxies

```carrot
use http

fn main(): Result<()> {
    let mut client = http.Client.new()
    client.set_proxy("socks5://user:pass@127.0.0.1:1080")?
    let mut response = client.get("https://example.test/")?
    println("{}", response.text()?)
    Result.Ok(())
}
```

Without `set_proxy`, the client reads `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, and `NO_PROXY` (and their lower-case
forms) for each request; `client.proxy_from_env = false` turns that off. `CONNECT` uses `Proxy-Authorization: Basic`
when the proxy URL has credentials, SOCKS5 offers no-auth and username/password and sends host names to the proxy, and
SOCKS4a sends the user name as its user id. HTTPS handshakes run inside the tunnel and HTTP/2 over ALPN works there;
HTTP/3 is skipped for proxied requests.

## Barebones HTTP/1.1 Server

The `http` package also includes a minimal HTTP/1.1 (and HTTPS) server (`spec/http-server.md`): `Handler`,
`ServerRequest`, `ServerResponse`, `ServerBody`, `IntoResponse`, `Router`, composable middleware (`Cors`,
`ErrorHandler`, `RequestLogger`, `Timeout`), `Server`, `ServerConfig`, and `ShutdownHandle`.

```carrot
// example: server
use http
use http.{Cors, ErrorHandler, Handler, HttpError, IntoResponse, Router, Server, ServerRequest, ServerResponse}

struct HelloHandler {}

HelloHandler : Handler {
    fn handle(&self, req: ServerRequest): Result<ServerResponse, HttpError> {
        let name = req.param("name").unwrap_or("world".to_string())
        Result.Ok(format("hello, {}", name).into_response())
    }
}

fn main() {
    let mut router = Router.new()
    router.get("/hello/:name", HelloHandler {})
    let app = ErrorHandler.new(Cors.new(router))
    let server = Server.bind("127.0.0.1:0").unwrap()
    let shutdown = server.shutdown_handle()
    shutdown.shutdown()
    let _ = server.serve(app)
}
```

## Tests

`tests/http/` holds golden fixtures for the parts that need no socket: URLs, headers, request and response heads, and
the body decoders. `tests/s3_http/client` runs the client against a scripted server in the same process, on port 0 of
127.0.0.1, `tests/s3_http/tls` does the same over TLS with the test certificates (`carrot_test_driver regen_tls`), and
`tests/s3_http/server` exercises the barebones HTTP/1.1 server (wire parsing, smuggling rejection, routing, extractors,
middleware, limits, `Expect: 100-continue`, `101` upgrade, and graceful shutdown), so no test touches the network.
`target/carrot_test_driver check_http` runs all of them and checks the implicit `use http` load and the official pins
(of `http` and of the `tls` it depends on). `tests/s3_proxy` and `target/carrot_test_driver check_proxy` cover the proxy
integration and the `proxy` package (`spec/proxy.md`).
