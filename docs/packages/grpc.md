# `grpc`

Official gRPC client and server package over HTTP/2 (`use grpc`).

- Unary, server-streaming, client-streaming, and bidirectional RPCs over HTTP/2.
- Metadata (ASCII & `-bin`), `grpc-timeout` deadlines, cooperative cancellation, `gzip` compression, and
  `grpc-status-details-bin` rich status details.
- Standard `grpc.health.v1.Health` and `grpc.reflection.v1.ServerReflection` services.
- `.proto` `service` parsing and `<Service>Server` / `<Service>Client` codegen in `protobuf`.

See `spec/grpc.md` for the full specification.
