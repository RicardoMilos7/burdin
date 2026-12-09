---
title: HTTP/1.1 Server
description: Barebones HTTP/1.1 server with routing, composable middleware, chunked responses, limits, and graceful shutdown.
---

The official `http` package includes both an HTTP/1.1 client and a barebones HTTP/1.1 (and HTTPS) server. The server is
intentionally small: it handles connections, HTTP/1.1 framing, limits, graceful shutdown, and composable `Handler`
wrappers without imposing a web framework.

Runnable example packages covering every server feature live in
[`packages/http/examples/`](https://github.com/RicardoMilos7/burdin/tree/main/packages/http/examples):

- [`bare_server`](https://github.com/RicardoMilos7/burdin/tree/main/packages/http/examples/bare_server) — `Handler`,
  `ServerConfig`, keep-alive connection reuse, and graceful shutdown via `ShutdownHandle`.
- [`routing_and_middleware`](https://github.com/RicardoMilos7/burdin/tree/main/packages/http/examples/routing_and_middleware) —
  `Router` (`:param`, `*wildcard`, `query_param`, `404`/`405`), `IntoResponse`, generic zero-boxing middleware
  (`ErrorHandler`, `Timeout`, `Cors`, `RequestLogger`), `POST` body reading, and `413 Payload Too Large` limits.
- [`streaming_and_upgrade`](https://github.com/RicardoMilos7/burdin/tree/main/packages/http/examples/streaming_and_upgrade) —
  `ServerResponse.chunked` with trailers, `Expect: 100-continue`, `101 Switching Protocols` upgrade handoff, and
  `parse_request_head` (`ParseMode.Strict` / `ParseMode.Lenient` with request-smuggling rejection).

## Minimal server with graceful shutdown

```burdin
use http
use http.{Client, Handler, HttpError, IntoResponse, Server, ServerConfig, ServerRequest, ServerResponse}

struct Greeter {}

Greeter : Handler {
    fn handle(&self, req: ServerRequest): Result<ServerResponse, HttpError> {
        let body = format("hello from burdin! path={}", req.path)
        Result.Ok(body.into_response().with_header("X-Server", "burdin-bare"))
    }
}

fn main() {
    let config = ServerConfig.new().max_body_bytes(65536)
    let server = Server.with_config("127.0.0.1:0", config).unwrap()
    let addr = server.local_addr()
    let shutdown = server.shutdown_handle()

    let handle = spawn(|| {
        server.serve(Greeter {}).unwrap()
    })

    let client = Client.new()
    let mut resp = client.get(format("http://{}/hello", addr).as_str()).unwrap()
    println("{} {}", resp.status, resp.text().unwrap())

    shutdown.shutdown()
    let _ = shutdown.wait_drained(Duration.from_secs(2))
    let _ = handle.join()
}
```
