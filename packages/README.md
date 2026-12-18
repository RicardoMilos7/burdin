# Official packages

The packages that ship with the compiler. Each folder here is an ordinary Carrot package with its own `carrot.toml`
and `src/`; a program uses one with `use json`, and needs no `[dependencies]` line:

```carrot
use json
```

An official package is never declared in `carrot.toml`: `use <name>` is the only way to reach one. A module a
build script produces cannot bring one in on its own; a hand-written file of the same
package that imports it loads it for the whole package. An official package is versioned with the compiler: the release
archive and the installers put this folder next to the `carrot` executable, and the lockfile pins the files of each one
(a different compiler brings different files). The behavior, including where the compiler looks for this folder, is
`spec/packages.md` (PKG15 to PKG18).

Official packages today:

- [`subprocess`](subprocess/README.md) — process builders, pipes, pipelines,
  process-tree control, and pseudo-terminals (issue #596).

- `json` — JSON reading and writing on the serialization framework (issue #255; `packages/json/README.md`).
- `toml` — TOML 1.0.0 documents, the canonical form, and the framework mapping (issue #256; `packages/toml/README.md`,
  `spec/toml.md`).
- `csv` — a record-at-a-time CSV reader and writer (issue #257; `packages/csv/README.md`).
- `yaml` — a safe YAML subset with anchors resolved (issue #258; `packages/yaml/README.md`).
- `xml` — an XML reader and writer with namespaces and a small DOM (issue #259; `packages/xml/README.md`).
- `http` — an HTTP/1.1 client with redirects, timeouts, safe retries, and per-origin connection reuse, and `https` over
  `tls` (so a program that uses it links OpenSSL 3) (issues #260, #262, #878; `packages/http/README.md`,
  `spec/http-client.md`).
- `proxy` — outgoing TCP proxies: HTTP `CONNECT` with Basic authentication, SOCKS5 (no-auth and username/password,
  remote DNS resolution), SOCKS4a, `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`/`NO_PROXY` handling, and a SOCKS5 server for
  tests (issue #553; `packages/proxy/README.md`, `spec/proxy.md`).
- `regex` — regular expressions on a Pike VM (no backtracking, so linear time), with named groups, flags, classes,
  replacement templates, and splitting; an experiment, not a Python `re` replacement (issue #264; `packages/regex/README.md`,
  `spec/regex.md`).
- `crypto` — hashes, HMAC, HKDF, PBKDF2, ChaCha20-Poly1305, AES-GCM, X25519, and Ed25519 in pure Carrot; an experiment,
  not a security claim (issue #266; `packages/crypto/README.md`, `spec/crypto.md`).
- `math` — numbers, statistics, `Vector<N>`, and fixed-size and heap-backed matrices over `f64`, with integer number theory
  and root finding (issue #268; `packages/math/README.md`, `spec/math.md`).
- `compress` — DEFLATE, zlib, gzip, Zstandard, LZ4, Snappy, bzip2, and Unix `compress` LZW, both ways, and Brotli, xz,
  and LZMA decoding, with streaming readers and writers and the CRC-32, CRC-32C, CRC-64, Adler-32, and xxHash
  checksums, in pure Carrot (issue #265; `packages/compress/README.md`, `spec/compress.md`).
- `archive` — ZIP (read and write, ZIP64), tar (read and write, GNU and pax), and RAR (RAR 4 and 5 read, encrypted and
  multi-volume; RAR 5 written stored) archives on `compress` and `crypto`, with unpacking that refuses paths outside
  the destination (issue #265; `packages/archive/README.md`, `spec/archive.md`).
- `x509` — DER and `derive Asn1`, PEM, RSA/EC/Ed25519 keys, X.509 certificates, CRLs, CSRs, PKCS#12 import, RFC 5280
  path validation, and certificate generation for tests, in pure Carrot on `crypto`; an experiment, not a security
  claim (issue #559; `packages/x509/README.md`, `spec/x509.md`).
- `args` — command-line argument parsing: a `Command`/`Arg` builder with options, flags, counts, positionals, nested
  subcommands, environment fallbacks, "did you mean" suggestions, `--help`, `derive Args` for a struct, and shell
  completion scripts and manual pages generated from the command, in pure Carrot (issue #561; `packages/args/README.md`,
  `spec/args.md`).

- `tls` — TLS 1.2 and 1.3 over OpenSSL 3 through the C bridge: certificates and keys, verified client connections, servers,
  and a `Read`/`Write` stream over `TcpStream` (issue #262; `packages/tls/README.md`, `spec/tls.md`). It links a system
  OpenSSL; an experiment, not a security claim.
- `images` — pure-Carrot image decoding, encoding, format detection, safety limits, and processing: PNG, baseline JPEG,
  GIF (including animations), lossless WebP, BMP, ICO/CUR, QOI, PNM (P1–P7), and baseline TIFF, plus resize, crop,
  flips/rotations, and color conversion, with PNG and TIFF compression from `compress` (issues #267, #325, #326, #327, #617;
  `packages/images/README.md`).
- `graphics` — two-dimensional vector graphics and rasterization: paths with lines, quadratic/cubic Béziers and
  arcs, affine transforms, non-zero and even-odd fills, strokes with caps/joins/dashes, solid/linear/radial gradient
  and image-pattern paints, an anti-aliased scanline rasterizer with Porter-Duff blending, SVG path data parsing and
  a minimal SVG renderer, and tolerance-based image comparison, in pure Carrot on `images`, `math`, and `xml`
  (issue #619; `packages/graphics/README.md`, `spec/graphics.md`).
- [`audio`](audio/README.md) — PCM16 sample mixing, WAVE bytes, and seeking or looping a clip in memory; no device
  playback or recording yet (issue #627; `spec/audio.md`).
- [`radish`](../docs/packages/radish-design.md) — Radish, a desktop UI framework under development: typed declarative elements,
  themes, display lists, and developer inspection helpers (issue #271; `spec/ui.md`).
- [`unicode`](unicode/README.md) — grapheme boundaries, cluster-aware cursor navigation, width, and paragraph direction
  from pinned Unicode 15.1 data (issue #581; `spec/unicode.md`).
- `websocket` — RFC 6455 WebSocket handshake and frame protocol on top of `http`, `crypto`, and tasks, with ping/pong
  and close handling (issue #263; `packages/websocket/README.md`).
- `url` — WHATWG URL parsing and serializing: the full state machine with IDNA/punycode, IPv4/IPv6, and opaque
  hosts, relative resolution, typed component accessors and setters, and `application/x-www-form-urlencoded`
  parsing (issue #547; `packages/url/README.md`, `spec/url.md`).
- `dns` — DNS client: wire-format message codec with name compression, typed queries for A, AAAA, CNAME, MX, TXT,
  SRV, NS, PTR, SOA, CAA, and HTTPS/SVCB, `/etc/resolv.conf` and Windows resolver configuration, UDP with TCP
  fallback, retries and timeouts, a TTL-respecting cache, Happy Eyeballs ordering, DNS over TLS, and DNS over HTTPS
  (issue #552; `packages/dns/README.md`, `spec/dns.md`).
- [`parser`](parser/README.md) — combinators for text and binary input, streaming, recovery, and Pratt parsing (issue #579; `spec/parser.md`).
- `checksum` — fast checksums and non-cryptographic hashes: CRC-32 (IEEE and Castagnoli), CRC-64 (ECMA-182 and XZ),
  Adler-32, xxHash (XXH32, XXH64, XXH3-64, XXH3-128), FNV-1a, SipHash-1-3/2-4, and wyhash, with streaming and one-shot
  APIs and a `HashAdapter` for `std.hash.Hash` (issue #560; `packages/checksum/README.md`, `spec/checksum.md`).
- `semver` — Semantic Versioning 2.0.0 versions and Cargo-compatible requirements: parsing, precedence, formatting,
  caret/tilde/wildcard/exact/comparison comparators, comma groups (AND), `||` alternatives (OR), and the same
  pre-release matching rule as the build tool (issue #575; `packages/semver/README.md`, `spec/semver.md`).
- `jwt` — JSON Web Tokens, Signatures, Encryption, and Keys (RFC 7515–7519, RFC 7638): JWS compact and JSON
  serialization (`HS256/384/512`, `RS256/PS256`, `ES256/384`, `EdDSA`), JWK/JWKS with HTTP fetching and caching,
  JWT claims validation (`exp`, `nbf`, `iat` with leeway, `iss`, `aud`, `sub`, custom claims), `alg: none` and
  algorithm-confusion rejection by default, and compact JWE (`dir`, `A128/192/256KW`, `A128/192/256GCM`,
  `A128CBC-HS256`, `A256CBC-HS512`) (issue #558; `packages/jwt/README.md`, `spec/jwt.md`).
- `oauth` — OAuth 2.0 and OpenID Connect 1.0 client (RFC 6749, RFC 7009, RFC 7636, RFC 8252, RFC 8628): Authorization
  Code with PKCE, Client Credentials, Refresh Token, Device Authorization Grant, Token Revocation, OIDC Discovery,
  JWKS-backed ID token validation via `jwt`, UserInfo endpoint, and a loopback redirect listener for native/CLI apps
  (issue #557; `packages/oauth/README.md`, `spec/oauth.md`).
- `bincode` — compact, fast, non-self-describing binary serialization (varint and fixed-width integers, endianness,
  safety limits, and trailing optional fields) on the serialization framework (issue #540; `packages/bincode/README.md`).
- `msgpack` — MessagePack reader and writer on the serialization framework: all MessagePack types including `ext` and
  `Timestamp`, compact and width-preserving encoding, zero-copy `str`/`bin` views, streaming with depth and size limits,
  and byte-offset + field-path errors (issue #537; `packages/msgpack/README.md`).
- `protobuf` — Protocol Buffers wire-format runtime (varints, zigzag, fixed32/64, length-delimited, packed/unpacked
  repeated, unknown-field preservation, merge semantics), well-known types, canonical Proto3 JSON mapping on `json`,
  a proto2/proto3 `.proto` parser, and a deterministic `build.ct` code generator (issue #539; `packages/protobuf/README.md`).
- `cbor` — CBOR (RFC 8949) reader and writer on the serialization framework: major types 0–7, indefinite-length
  strings/arrays/maps, semantic tags (date/time, bignum, decimal fraction, URI, self-describe), IEEE 754 binary16
  half-precision floats, Core Deterministic Encoding (RFC 8949 section 4.2) with sorted map keys and shortest forms,
  and depth/length/allocation limits with byte-offset and field-path errors (issue #538; `packages/cbor/README.md`).
- `ini` — INI configuration reader, comment- and order-preserving writer, duplicate-key policies, quoting, and
  `Deserialize` integration on the serialization framework (issue #541; `packages/ini/README.md`).
- `dotenv` — `.env` file reader (`KEY=value`, `export`, single/double/backtick quotes, escapes, `${VAR}` expansion,
  multiline values), process-environment loader without overriding existing variables, and `Deserialize` integration on
  the serialization framework (issue #541; `packages/dotenv/README.md`).
- `charset` — conversion between UTF-8 and legacy text encodings following the WHATWG Encoding Standard: UTF-16LE/BE
  with BOM sniffing, UTF-32LE/BE, Latin-1/Windows-1252 and the other 27 single-byte code pages, Shift_JIS, EUC-JP,
  GBK/GB18030, Big5, and EUC-KR, with streaming decoders, replacement/fatal/HTML error modes, and WHATWG label
  resolution (issue #544; `packages/charset/README.md`).
- `config` — declarative layered configuration loading (`derive Config, Deserialize` with `#[Config]` and `#[Field]`,
  merging defaults, TOML/JSON/YAML/INI/dotenv files, environment variables, and CLI flags, with provenance errors and
  `ConfigWatcher` reloading) (issue #542; `packages/config/README.md`).
- `datetime` — calendar dates, wall-clock times, exact and calendar durations, IANA TZif/POSIX time zones (system
  zoneinfo, Windows mapping, and embedded fallback), explicit DST disambiguation, RFC 3339 / ISO 8601 / RFC 2822 /
  compile-time-checked `strftime` parsing and formatting, and `Serialize`/`Deserialize` support (issue #566;
  `packages/datetime/README.md`).
- `rand` — seedable generators (`Pcg32`, `Xoshiro256StarStar`, `ChaCha8Rng`/`12`/`20`), direct OS-entropy CSPRNG
  (`OsRng`), unbiased ranges, statistical distributions (normal, log-normal, exponential, Poisson, binomial, gamma,
  beta, Bernoulli), $O(1)$ weighted choice (`WeightedIndex` via Vose's Alias Method), and shuffling/sampling for
  `List<T>`, with reproducible seeded streams (issue #570; `packages/rand/README.md`).
- `tempfile` — secure temporary files and directories: unique names, owner-only permissions, removal on drop, and
  persisting by an atomic rename (issue #594; `spec/tempfile.md`, `packages/tempfile/README.md`).
- `mmap` — read-only and read-write memory maps, read through `[u8]` views the borrow rules tie to the map, and
  anonymous maps (issue #594; `spec/mmap.md`, `packages/mmap/README.md`).
- `filelock` — shared and exclusive advisory file locks (`flock`, `LockFileEx`), released on drop (issue #594;
  `spec/filelock.md`, `packages/filelock/README.md`).
- `html` — a tolerant HTML parser with queries by tag, id, class, and attribute, text extraction, escaping, and a
  default-deny sanitizer (issue #1309; `spec/html.md`, `packages/html/README.md`).
- `markdown` — CommonMark 0.31.2 and GitHub Flavored Markdown (tables, task lists, strikethrough, autolinks,
  footnotes) to a tree with source spans and to safe HTML (issue #545; `spec/markdown.md`,
  `packages/markdown/README.md`).
- `template` — a text and HTML template engine: interpolation, conditionals, loops, includes, inheritance, filters,
  contextual auto-escaping, and errors with the template name, line, and column (issue #546; `spec/template.md`,
  `packages/template/README.md`).
- [`tui`](tui/README.md) — native terminal sessions, task-driven input, double-buffered rendering, layout, widgets, charts and headless tests (issue #270).
- `console` — small terminal helpers: ANSI styles with `NO_COLOR`/`CLICOLOR_FORCE` and Windows virtual-terminal mode,
  Unicode display width, terminal size and tty checks, task-redrawn progress bars, spinners, multi-bar displays,
  interactive prompts, and box-drawing tables (issue #562; `packages/console/README.md`, `spec/console.md`).
- `window` — cross-platform windowing, DPI scaling, fullscreen, cursor control, keyboard/IME/mouse/touch/gamepad/drag-and-drop events, clipboard, and raw GPU surface handles with Win32, Cocoa, Wayland, X11, and headless backends (issue #623; `packages/window/README.md`, `spec/window.md`).
- `watch` — cross-platform file and directory watching (`inotify` on Linux, `kqueue` on macOS,
  `ReadDirectoryChangesW` on Windows, and a polling fallback) with recursive watches, event debouncing, rename pairing,
  and `std.channel.Channel<Event>` delivery (issue #592; `packages/watch/README.md`).
- `linux` — raw Linux (POSIX and Linux-specific) C ABI bindings generated with `carrot bindgen` for files, sockets,
  signals, memory, threads, and errno (issue #599; `packages/linux/README.md`).
- `macos` — raw macOS (Darwin / BSD POSIX and kqueue) C ABI bindings generated with `carrot bindgen` for files,
  sockets, signals, memory, threads, and errno (issue #599; `packages/macos/README.md`).
- `windows` — raw Win32 API C ABI bindings generated with `carrot bindgen` for core types, file system, console,
  registry, Winsock2 sockets, and COM basics (issue #599; `packages/windows/README.md`).
- `collections` — extra data structures beyond `std`: `BTreeMap`/`BTreeSet`, `IndexMap`/`IndexSet`, `SmallList<T, N>`,
  `BitSet`/`BitVec`, `RingBuffer<T>`, generational `SlotMap<V>`/`SlotKey`, `TypedArena<T>` and `StringInterner` on
  `std.alloc.Arena`, and count-/weight-bounded `LruCache`/`LfuCache` (issue #577; `packages/collections/README.md`).
- `uuid` — UUIDs (RFC 9562) in versions 1, 3, 4, 5, 6, 7, and 8, with the nil and max UUIDs, the four text forms
  (hyphenated, simple, URN, braced), monotonic generators (`UuidGen` for versions 1, 6, and 7; `UlidGen` for ULIDs), ULIDs
  (26-character Crockford base32, sortable by time), and `Serialize`/`Deserialize` as text or bytes (issue #573;
  `packages/uuid/README.md`).
- `bignum` — arbitrary-precision integers (`BigUint`, `BigInt`: operators, Karatsuba multiplication, Knuth division,
  modular exponentiation and inverse, gcd, roots, radix 2 to 36), exact fractions (`Rational`, always in lowest terms),
  a fixed 128-bit decimal (`Decimal`) and an arbitrary-precision one (`BigDecimal`) with explicit rounding modes, and
  parsing and `Display` with the format specifiers (issue #568; `spec/bignum.md`, `packages/bignum/README.md`).
- `log` — structured logging and tracing with `Level`, targets, `Display`/`Debug` key-value `Field`s,
  `CARROT_LOG` `EnvFilter` with longest-prefix matching, task-propagating `Span`s (`Span.spawn`), sinks
  (`PrettySink`, `CompactSink`, `JsonSink`, `RollingFileSink`, `NonBlockingSink`, `MultiSink`, `MemorySink`), and
  compile-time level filtering (`level_enabled`) (issue #563; `packages/log/README.md`).
- `metrics` — lock-free `Counter`, `Gauge`, and `Histogram` with labels, a `Registry` with Prometheus text
  exposition and an `http.Handler`, OTLP protobuf export of metrics and `log` spans over HTTP and gRPC, and a
  process-metrics collector for CPU, resident memory, and file descriptors (issue #564; `packages/metrics/README.md`,
  `spec/metrics.md`).

The database packages (issue #269; `spec/databases.md`):

- `db` — the driver interface (`Connection`, `Session`, `Connector`), `Value`, rows, one `DbError`, URLs, a generic
  connection pool, and the per-connection statement cache (`packages/db/README.md`).
- `dbnet` — what the network drivers share: a buffered socket with timeouts and TLS through `tls`, message bytes, and
  SCRAM-SHA-256 (`packages/dbnet/README.md`).
- `sqlite` — SQLite through the C bridge to the system's library (`packages/sqlite/README.md`).
- `postgres` — PostgreSQL's protocol 3.0 in pure Carrot: SCRAM, the extended protocol, `LISTEN`/`NOTIFY`, and TLS
  (`packages/postgres/README.md`).
- `mysql` — MySQL and MariaDB in pure Carrot: `caching_sha2_password` (with RSA-OAEP), the binary protocol, and TLS
  (`packages/mysql/README.md`).
- `mssql` — SQL Server's TDS 7.4 in pure Carrot: `sp_prepexec` statements, every data type, and transactions
  (`packages/mssql/README.md`).
- `redis` — Redis and Valkey in pure Carrot: RESP3 and RESP2, pipelines, transactions, pub/sub, streams, and Lua
  scripts (issue #556; `packages/redis/README.md`).
- `mongodb` — MongoDB in pure Carrot: BSON, OP_MSG, SCRAM-SHA-256, cursors, and CRUD (`packages/mongodb/README.md`).

Later libraries are added here, one folder each, as they are written.

A test that needs an official package points `CARROT_PACKAGES` at the fixtures in `tests/packages/official` instead of
using the real ones, so it does not change when a package here does.
