# HTTP/1.1 Server Specification

Status: Stage 3 (issues #261, #665, #666, #314, #315, #316, #317).

The `http` package provides a barebones HTTP/1.1 server alongside the HTTP/1.1 client (`spec/http-client.md`). It is deliberately small and composable: it handles connections, HTTP/1.1 framing, limits, graceful shutdown, and minimal request/response primitives. A batteries-included web framework belongs in a separate package built on top of `Handler`.

## Package Organization

`packages/http/src/` is split into focused modules, all re-exported from `http.bd`:

- `errors.bd` — `HttpError`
- `method.bd` — `Method` and RFC 9110 token helpers
- `headers.bd` — `Header`, `Headers`
- `url.bd` — `Url` parsing and reference resolution
- `request.bd` — client `Request`
- `wire.bd` — HTTP/1.1 wire parsing & framing (`ResponseHead`, `RequestHead`, `ParseMode`, `Framing`, `BodyReader`, `parse_response_head`, `parse_request_head`, `framing_of`, `request_framing_of`, `keeps_alive`, `encode_chunked`)
- `response.bd` — client `Body`, `Response`, `Conn`, `Idle`, `Transport`, `Budget`
- `client.bd` — `Client`
- `handler.bd` — `Handler`, `IntoResponse`, `ServerBody`, `ServerRequest`, `ServerResponse`, `Extensions`, `Router`
- `middleware.bd` — composable `Handler` wrappers (`Cors`, `ErrorHandler`, `RequestLogger`, `Timeout`)
- `server.bd` — `Server`, `ServerConfig`, `ShutdownHandle`, connection loop, TLS, limits, graceful shutdown

## Design Decisions (#665)

### HS1: Shared Types Without a Separate `http-types` Package

`Method`, `Header`, `Headers`, `Url`, `Framing`, and `HttpError` live directly in `http` and are shared by both the client and the server. `ServerRequest` and `ServerResponse` are distinct from the client's `Request` and `Response`: a server request carries parsed target/path/query/params/extensions/remote address and an already-bounded body, while a server response is produced by a handler rather than streamed from a pooled client socket.

### HS2: `Handler` Interface and Middleware Composition

Every handler and middleware implements `Handler`:

```burdin
interface Handler {
    fn handle(&self, req: ServerRequest): Result<ServerResponse, HttpError>
}
```

- **Generic middleware composition**: Middleware wraps an inner `H : Handler` generically (e.g. `Cors<H>`, `ErrorHandler<H>`, `RequestLogger<H>`), so middleware stacks are monomorphized with zero heap boxing per layer.
- **Existential dispatch where heterogeneous**: `Router` stores `any Handler` entries (`spec/existentials.md`) so routes with different handler types can be dispatched from one table.

### HS3: Bodies, Trailers, and Extensions

- `ServerBody` supports:
  - `ServerBody.Empty` — no body (`Content-Length: 0` when appropriate)
  - `ServerBody.Bytes(List<u8>)` — buffered body with known `Content-Length`
  - `ServerBody.Chunked { chunks: List<List<u8>>, trailers: Headers }` — `Transfer-Encoding: chunked` with optional trailer fields
- `Extensions` is a per-request key-value store (`Map<String, String>`) attached by middleware and read by handlers (`req.extensions.get("...")`, `req.extensions.insert("...", "...")`).

## HTTP/1.1 Connection Handling (#666)

### HS4: Request-Line and Header Parsing (`ParseMode`)

- `parse_request_head(head: [u8], mode: ParseMode): Result<RequestHead, HttpError>` parses `METHOD SP request-target SP HTTP/1.x CRLF headers`.
- `ParseMode.Strict` (default) requires `CRLF` line endings, valid token methods, valid HTTP/1.0 or HTTP/1.1 versions, valid header field names, and a `Host` header on HTTP/1.1 requests.
- `ParseMode.Lenient` also accepts bare `LF` line endings and trims extra linear whitespace around the request line.

### HS5: Request Smuggling Rejection

Both strict and lenient modes reject:
- Conflicting `Content-Length` and `Transfer-Encoding` headers in the same request (`400 Bad Request`).
- Multiple `Content-Length` headers with differing values (`400 Bad Request`).
- Invalid or negative `Content-Length` values (`400 Bad Request`).
- Unsupported `Transfer-Encoding` codings (`501 Not Implemented` or `400 Bad Request`).
- Obsolete header line folding (`400 Bad Request`).

### HS6: Keep-Alive, `Expect: 100-continue`, Chunked, and Upgrade

- **Keep-alive**: HTTP/1.1 connections stay open by default unless `Connection: close` is sent or `max_requests_per_conn` is reached; HTTP/1.0 connections close unless `Connection: keep-alive` is sent.
- **`Expect: 100-continue`**: When a request includes `Expect: 100-continue` and passes head/size validation, the server writes `HTTP/1.1 100 Continue\r\n\r\n` before reading the request body.
- **Chunked transfer encoding**: Incoming chunked request bodies are decoded with `BodyReader` under `max_body_bytes`; outgoing `ServerBody.Chunked` responses are written with chunk framing and optional trailers.
- **Protocol upgrade**: When a handler returns `101 Switching Protocols`, the server writes the 101 response and stops reading HTTP/1.1 requests on that connection.

## Barebones Routing, Request Parsing, and Conversion (#314, #315)

### HS7: Request Parsing and Minimal `Router`

- `ServerRequest` provides `method`, `target`, `path`, `query`, `headers`, `body`, `params`, `extensions`, `remote_addr`, plus helpers: `param(name)`, `query_param(name)`, `query_params()`, `header(name)`, `body_bytes()`, `body_text()`.
- `Router` implements `Handler` and matches `(Method, pattern)` where patterns support exact segments (`/health`), named parameters (`/users/:id`), and trailing wildcards (`/files/*rest`). Unmatched paths return `404 Not Found`; matched paths with a different method return `405 Method Not Allowed`.

### HS8: Response Conversion (`IntoResponse`)

`IntoResponse` converts common return types (`ServerResponse`, `String`, `str`, `(u16, String)`, `(u16, str)`) into a `ServerResponse`.

## Middleware and Error Handling (#316)

### HS9: Composable Middleware

- `ErrorHandler<H>` converts `HttpError` from an inner handler into a consistent HTTP response (`400`, `408`, `413`, `500`).
- `Cors<H>` attaches configured `Access-Control-Allow-*` headers and answers `OPTIONS` preflight requests.
- `RequestLogger<H>` records `(method, path, status, elapsed_ms)` for each request.
- `Timeout<H>` enforces a deadline on request handling and returns `408 Request Timeout` / `504 Gateway Timeout` if exceeded.

## Graceful Shutdown, Limits, and TLS (#317)

### HS10: Limits and Graceful Shutdown

- `ServerConfig` enforces:
  - `max_header_bytes` (default `65536`)
  - `max_headers` (default `128`)
  - `max_body_bytes` (default `1048576`)
  - `header_read_timeout` (default `10s`)
  - `idle_timeout` (default `30s`)
  - `write_timeout` (default `10s`)
  - `max_requests_per_conn` (default `100`)
  - `parse_mode` (default `ParseMode.Strict`)
  - `tls: Option<tls.ServerConfig>` (default `None`)
- `ShutdownHandle` allows another thread to call `shutdown()`: the server stops accepting new connections, waits for in-flight requests to finish, and returns `Ok(())` from `serve`.
