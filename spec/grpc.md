# gRPC (`grpc`)

Status: implemented (issue #551).

The `grpc` official package implements gRPC clients and servers over HTTP/2 (`http.H2Connection`), together with
`.proto` `service` parsing and service trait / client stub code generation in `protobuf`.

## Rules

- **GRPC-1 (Package surface).** `use grpc` loads the official `grpc` package with no `[dependencies]` entry. It
  re-exports `StatusCode`, `StatusDetail`, `Status`, `Metadata`, `MetadataEntry`, `Compression`, `Request`, `Response`,
  `CancellationToken`, `CallOptions`, `GrpcChannel`, `ServerContext`, `GrpcHandler`, `GrpcServer`, `ServingStatus`,
  `HealthCheckRequest`, `HealthCheckResponse`, `HealthService`, `ReflectionRequest`, `ReflectionResponse`, and
  `ReflectionService`.
- **GRPC-2 (Code generation).** `protobuf.parse_proto` parses `service` blocks and `rpc` definitions (unary,
  server-streaming, client-streaming, and bidirectional streaming). `protobuf.generate_grpc_module` and
  `protobuf.generate_grpc_services` generate `<Service>Server` interfaces and `<Service>Client` stubs.
- **GRPC-3 (Wire framing and compression).** Length-Prefixed-Message (LPM) framing encodes a 1-byte compressed flag,
  4-byte big-endian length, and payload. `identity` and `gzip` (via `compress.gzip`) are supported, with configurable
  max message size enforced via `StatusCode.ResourceExhausted`.
- **GRPC-4 (Metadata, deadlines, cancellation, status details).** `Metadata` supports lowercased ASCII headers and
  base64-encoded `-bin` binary headers. `grpc-message` is percent-encoded/decoded, `grpc-timeout` supports `H`, `M`,
  `S`, `m`, `u`, `n` units, `CancellationToken` cancels calls with `StatusCode.Cancelled` (and `RST_STREAM`), and
  `Status` encodes/decodes `google.rpc.Status` protobuf wire bytes for `grpc-status-details-bin`.
- **GRPC-5 (Health checking and server reflection).** `HealthService` implements `grpc.health.v1.Health` (`Check` and
  `Watch`). `ReflectionService` implements `grpc.reflection.v1.ServerReflection` (`ServerReflectionInfo` for
  `list_services`, `file_containing_symbol`, and `file_by_filename`).

## Tests

- Unit and in-process HTTP/2 client/server tests: `packages/grpc/src/tests.ct` (`carrot test packages/grpc`)
- Fixtures: `tests/grpc/vectors.tsv`
- Driver check: `carrot_test_driver check_grpc` (`tests/driver/src/programs/grpc.txt`)
