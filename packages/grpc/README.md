# `grpc`

Official gRPC client and server package for Carrot (issue #551).

## Features

- gRPC over HTTP/2 (`http.H2Connection`, `h2c` and TLS ALPN `"h2"`).
- All four RPC patterns: unary, server-streaming, client-streaming, and bidirectional streaming.
- Metadata (ASCII and `-bin` base64-encoded binary headers), `grpc-timeout` deadlines, and cooperative cancellation.
- All 17 standard gRPC status codes with `google.rpc.Status` (`grpc-status-details-bin`) protobuf details.
- Length-Prefixed-Message (LPM) framing with `identity` and `gzip` compression.
- Standard `grpc.health.v1.Health` health checking and `grpc.reflection.v1.ServerReflection` services.
- Service trait (`<Service>Server`) and client stub (`<Service>Client`) code generation via `protobuf.generate_grpc_module`.
