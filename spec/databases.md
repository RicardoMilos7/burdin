# Databases

Stage 3, issue #269. The database driver interface, the connection pool, the statement cache, and the drivers:
SQLite, PostgreSQL, MySQL and MariaDB, Microsoft SQL Server, Redis, and MongoDB. Each is an official package
(`spec/packages.md`, PKG15): `use db`, `use sqlite`, `use postgres`, `use mysql`, `use mssql`, `use redis`, and
`use mongodb`, with no manifest entry. Like the other packages, they are an experiment, not a production client.

| Package | What it is | How it talks to the database |
| --- | --- | --- |
| `db` | the interfaces, values, rows, errors, URLs, the pool, and the statement cache | — |
| `dbnet` | the socket the network drivers share: buffering, timeouts, TLS, message bytes, SCRAM-SHA-256 | `std.net` and `tls` |
| `sqlite` | SQLite 3 | the C bridge to the system's `libsqlite3` (`winsqlite3` on Windows) |
| `postgres` | PostgreSQL 10 and later | the frontend/backend protocol 3.0, in Carrot |
| `mysql` | MySQL 5.7 and 8, MariaDB 10.6 and later | the client/server protocol 4.1, in Carrot |
| `mssql` | SQL Server 2016 and later | TDS 7.4 (and TDS 8.0 for strict encryption), in Carrot |
| `redis` | Redis 6 and later, Valkey | RESP3, or RESP2, in Carrot |
| `mongodb` | MongoDB 3.6 and later | OP_MSG and BSON, in Carrot |

Oracle is not covered: its protocol is not published, and its only client library (OCI, the Instant Client) cannot be
installed by CI or shipped under the dependency policy (`docs/dependencies.md`).

## Decisions

**The C bridge only where the database is a library.** The issue asked for the C bridge "where a C client exists".
SQLite is a library, not a server: there is no protocol to speak, so `sqlite` links `libsqlite3` through `extern "C"`
blocks, as `tls` links OpenSSL. Every server database is spoken to in Carrot instead, although C clients exist for
most (libpq, libmysqlclient, hiredis, mongo-c-driver; SQL Server has only ODBC). The reasons, in order:

1. A C client blocks the thread in its own socket calls. A Carrot driver uses `std.net`, whose sockets go through the
   reactor (`spec/io.md`), so a task waiting on the database leaves the worker free for other tasks.
2. No C client needs to be installed to build or run a program, on any of the six targets (`spec/cross-compilation.md`),
   and nothing has to be found by a build script. libmysqlclient is also GPL, which the dependency policy does not
   allow (`docs/dependencies.md`).
3. One TLS implementation (`tls`) and one timeout model serve every driver, and every driver's errors are the same
   `db.DbError`.
4. The protocols are documented, and each driver is tested against an in-process server that plays the protocol
   byte for byte, so the tests need no database (`tests/s3_db`, and the `selftest.ct` of each package).

**Pooling is generic and lives in `db`** (DB6). A pool holds any `Connector`'s connections, so one implementation
serves every driver, Redis and MongoDB included. **Statement caching is per connection** (DB7), because a prepared
statement belongs to the connection that prepared it in every one of these protocols.

## The values (DB1)

- **DB1.** `db.Value` has six kinds: `Null`, `Bool(bool)`, `Int(i64)`, `Float(f64)`, `Text(String)`, and
  `Bytes(List<u8>)`. Every driver reads a column into one of them: integers of every width are `Int` (an unsigned
  64-bit value above `i64` is `Text`), floating-point numbers are `Float`, character data is `Text`, binary data is
  `Bytes`, and the types with no exact counterpart (decimals, money, dates, times, intervals, UUIDs, JSON, network
  addresses) are `Text` in the form the server prints them, so nothing is rounded. `Value.from` converts a `bool`,
  every integer up to `u32`, `f32`, `f64`, `str`, and `String`. A parameter is a `Value` too; a `Text` parameter is
  converted by the server where the statement needs another type.

## Rows and results (DB2)

- **DB2.** `query` returns `Rows`: the column names, shared by every row, and the rows in the order the server sent
  them, all read before `query` returns. A `Row` is read by index or by name: `get`, `is_null`, `int`, `float`,
  `bool`, `text`, `bytes`, and `opt_int`/`opt_text` for a nullable column; a missing column is `NoColumn` or
  `ColumnIndex`, and a value of the wrong kind is `Type`. `execute` returns an `ExecResult`: the rows affected, and
  the last insert id where the database reports one (SQLite and MySQL; PostgreSQL and SQL Server report none: use
  `RETURNING` or `OUTPUT`). `query_one` is `NoRows` without a row and `query_opt` is `None`.

## Errors (DB3)

- **DB3.** Every driver reports `db.DbError`: `InvalidUrl`, `Connect` (the address and the reason), `Auth`, `Tls`,
  `Server` (the server's code and message), `Protocol`, `Io`, `Timeout`, `Closed`, `NoRows`, `NoColumn`,
  `ColumnIndex`, `Type`, `Param`, `Unsupported`, and `PoolTimeout`. `code()` is the server's code as text (an
  SQLSTATE for PostgreSQL, the error number for MySQL, SQL Server, and MongoDB, the extended result code for SQLite,
  the first word of a Redis error). `is_connection_failure()` is true for `Connect`, `Io`, `Timeout`, and `Closed`.
  `is_unique_violation()` is true for PostgreSQL 23505, MySQL 1062, SQLite 2067 and 1555, SQL Server 2601 and 2627,
  and MongoDB 11000.

## The interfaces (DB4, DB5)

- **DB4.** `Session` is what a pool needs of a connection: `ping`, `is_broken`, and `reset`, which makes the connection
  ready for its next user. Every driver's client implements it.
- **DB5.** `Connection requires Session` is the SQL interface: `execute`, `query`, `batch` (several statements, no
  parameters), `in_transaction`, `begin`, `commit`, `rollback`, `query_one`, and `query_opt`. SQL is passed to the
  server unchanged, with the database's own parameters: `?` for SQLite and MySQL, `$1` for PostgreSQL, `@p1` for SQL
  Server. `db.transaction(conn, body)` begins, runs `body`, and commits when it returns `Ok` or rolls back when it
  returns `Err`. `Connector` opens a connection: `type Conn: Session` and `connect`. Each driver's configuration is a
  `Connector`.

## The pool (DB6)

- **DB6.** `Pool<K: Connector>` opens connections only when `get` finds none idle and fewer than `max_size` open, and
  reuses the connection returned most recently (so the others age out when the load drops). `get` waits up to
  `acquire_timeout` for a connection to come back, and then is `PoolTimeout`. Before lending an idle connection out it
  closes one idle longer than `idle_timeout` or older than `max_lifetime`, and pings one idle longer than
  `test_after_idle` (closing it when the ping fails). A `PooledConn` derefs to the connection with `conn()`, is a
  `Connection` itself when the driver's client is, and goes back to the pool when dropped: `reset` first (an SQL
  connection rolls back an open transaction; a Redis connection discards an open `MULTI`), and closed instead when
  `is_broken` or `reset` fails. `detach` takes the connection out of the pool for good. Clones of a pool share it, so a
  pool may be handed to several tasks. The defaults are 10 connections, 30 seconds to wait, 10 minutes idle, 30 minutes
  of life, and a ping after 30 seconds idle.

## The statement cache (DB7)

- **DB7.** Each connection keeps a least-recently-used `StatementCache` of prepared statements, keyed by the SQL text
  (with the parameter types where the protocol fixes them at prepare time: PostgreSQL and SQL Server). A statement with
  parameters is prepared the first time and reused while it stays in the cache; an evicted statement is closed on the
  server, before the connection's next statement. A capacity of 0 turns the cache off. `cache_stats()` reports the
  size, the hits, and the misses. The capacities default to 64 (SQLite) and 100 (the others).

## URLs (DB8)

- **DB8.** `DbUrl.parse` reads `scheme://user:password@host:port,host:port/database?key=value&...`, percent-decoding
  each part. Each driver's `Config.parse` takes its own schemes and options and rejects an unknown option with
  `InvalidUrl`: `postgres://` and `postgresql://`; `mysql://` and `mariadb://`; `sqlserver://` and `mssql://`;
  `redis://`, `rediss://`, and `valkey://`; `mongodb://` (`mongodb+srv://` needs DNS SRV records and is
  `Unsupported`). `sqlite` takes a path, `:memory:`, or a `sqlite://` URL (`Options.parse`).

## The network layer (DB9)

- **DB9.** `dbnet.Stream` connects with a timeout, buffers reads, and can start TLS on the connection after the
  driver's own negotiation (PostgreSQL's `SSLRequest`, MySQL's `CLIENT_SSL`, or at once for `rediss://`, MongoDB, and
  TDS 8.0). `TlsMode` is `Disable`, `Prefer` (TLS when the server offers it, without verification), `Require`
  (TLS without verification), or `VerifyFull` (the certificate and the host name are verified against the system's
  roots or `root_cert`). A failed read or write marks the stream broken, and a broken connection reports
  `is_broken()`. TLS goes through the `tls` package, so a program that uses a network driver links OpenSSL 3, like
  `http`. `dbnet.Scram` is SCRAM-SHA-256 (RFC 5802, RFC 7677), shared by PostgreSQL and MongoDB.

## SQLite (SQ1-SQ6)

- **SQ1.** The package links `sqlite3` on Unix and `winsqlite3` on Windows (`[target.unix.link]` and
  `[target.windows.link]`), and calls
  it through `extern "C"` declarations. `sqlite.version()` is the library's version.
- **SQ2.** `sqlite.open(path)` or `Options.open()` gives a `Database`, one connection and a `db.Connection`. `Options`
  has `read_only`, `create`, `busy_timeout` (5 seconds), `statement_cache`, and `init` statements run after opening
  (`PRAGMA foreign_keys = ON` by default). Parameters are `?`, `?NNN`, `:name`, `@name`, and `$name`, bound in order.
- **SQ3.** A column's value follows its storage class: `INTEGER` is `Int`, `REAL` is `Float`, `TEXT` is `Text`, `BLOB`
  is `Bytes`, and `NULL` is `Null`. A `Bool` parameter is stored as 0 or 1.
- **SQ4.** Prepared statements are kept in the statement cache (DB7) and reset after each use.
- **SQ5.** `batch` runs every statement of a script in turn.
- **SQ6.** An error is `Server` with the extended result code and SQLite's message (`SQLITE_BUSY`, 5, once the busy
  timeout has passed).

## PostgreSQL (PG1-PG9)

- **PG1.** `postgres.connect(url)` or `Config.connect()` gives a `Client`, a `db.Connection`.
- **PG2.** The client sends the startup message (protocol 3.0) with `user`, `database`, `application_name`, and
  `client_encoding=UTF8`, after an `SSLRequest` when the TLS mode is not `Disable`.
- **PG3.** Authentication: trust, cleartext password, MD5, and SCRAM-SHA-256 (with the server's signature verified).
  A refused login is `Auth`.
- **PG4.** Statements use the extended protocol: Parse, Describe, Bind, Execute, and Sync in one write; parameters
  travel as text with their type (`int8`, `float8`, `bool`, `bytea`) or unspecified for `Text` and `Null`; results are
  read as text and converted by the column's type.
- **PG5.** Statements are named and cached (DB7); a cache hit sends only Bind, Execute, and Sync.
- **PG6.** An `ErrorResponse` is `Server` with its SQLSTATE and message; severity `FATAL` or `PANIC` breaks the
  connection. Notices are ignored.
- **PG7.** `batch` uses the simple protocol, so a script may hold several statements. `COPY` is `Unsupported`.
- **PG8.** `take_notifications()` returns the `NOTIFY` messages that arrived with earlier answers (`LISTEN` first).
- **PG9.** `parameter(name)`, `server_version()`, `process_id()`, and `is_tls()` report what the server said.

## MySQL and MariaDB (MY1-MY9)

- **MY1.** `mysql.connect(url)` or `Config.connect()` gives a `Client`, a `db.Connection`.
- **MY2.** The client reads the protocol 10 greeting, asks for TLS with `CLIENT_SSL` when the mode is not `Disable`
  (`ssl-mode` in the URL), and answers with protocol 4.1 capabilities, `utf8mb4`, and the database.
- **MY3.** Authentication: `mysql_native_password`, and `caching_sha2_password` with its fast path, its full path over
  TLS, and its full path without TLS by RSA-OAEP with the server's public key; an auth switch request is followed. A
  refused login is `Auth`.
- **MY4.** A statement without parameters runs as a text query; one with parameters is prepared and run with the binary
  protocol. Columns convert by type and flags (unsigned, binary).
- **MY5.** Prepared statements are cached (DB7); an evicted one is closed with `COM_STMT_CLOSE`.
- **MY6.** `execute` reports the affected rows and the last insert id from the OK packet.
- **MY7.** An error packet is `Server` with the error number and the SQLSTATE and message.
- **MY8.** `batch` sends the script as one text query with `CLIENT_MULTI_STATEMENTS` and reads every result.
- **MY9.** `server_version()`, `connection_id()`, and `is_tls()`; `reset` rolls back an open transaction.

## SQL Server (MS1-MS9)

- **MS1.** `mssql.connect(url)` or `Config.connect()` gives a `Client`, a `db.Connection`.
- **MS2.** Messages are split into TDS packets of the negotiated size (4096 at first); each request starts with the
  ALL_HEADERS block carrying the current transaction descriptor.
- **MS3.** With `encrypt=false` (the default) the client sends PRELOGIN saying it does not support encryption, and a
  server that requires it is refused with `Unsupported`. With `encrypt=strict` it speaks TDS 8.0: TLS first, offering
  the ALPN protocol `tds/8.0`, then PRELOGIN and LOGIN7. TLS inside the TDS 7.4 login (`encrypt=true`) is not supported.
  The strict path is checked only as far as the TLS handshake: the SQL Server 2022 Linux image refuses strict logins
  with error 17821 even with a valid certificate (microsoft/mssql-docker#878). LOGIN7 carries SQL Server
  authentication; a refused login (18456 and its kin) is `Auth`.
- **MS4.** A statement without parameters is an SQL batch; one with parameters is an RPC with parameters named `@p1`,
  `@p2`, ...: `Int` is `bigint`, `Float` is `float`, `Bool` is `bit`, `Text` and `Null` are `nvarchar(4000)` (or
  `nvarchar(max)` when longer), and `Bytes` is `varbinary(8000)` (or `max`).
- **MS5.** Every data type is read: the integers, `bit`, `float`, `real`, `decimal`, `numeric`, `money`,
  `smallmoney`, the character and Unicode types (8-bit text as UTF-8 when it is valid UTF-8, Windows-1252 otherwise),
  `binary`, `varbinary`, the `max` types (in chunks), `text`, `ntext`, `image`, `xml`, `uniqueidentifier`, `date`,
  `time`, `datetime`, `smalldatetime`, `datetime2`, and `datetimeoffset` (as local time and offset). `sql_variant` is
  `Unsupported`.
- **MS6.** A statement with parameters is prepared with `sp_prepexec` and run again with `sp_execute` (DB7); an evicted
  handle is released with `sp_unprepare`. With the cache off, `sp_executesql` runs each.
- **MS7.** `begin`, `commit`, and `rollback` use `BEGIN TRANSACTION`, `COMMIT TRANSACTION`, and `ROLLBACK
  TRANSACTION`; the descriptor the server returns is sent with every request until the transaction ends.
- **MS8.** An ERROR token is `Server` with the error number and message; severity 20 or higher breaks the connection.
  `execute` reports the rows every statement affected; there is no last insert id.
- **MS9.** `server_version()`, `database()`, `is_tls()`, and `cache_stats()`; `reset` rolls back an open transaction.

## Redis (RD1-RD10)

- **RD1.** `redis.connect(url)` or `Config.connect()` gives a `Client`, a `db.Session`. The client says `HELLO 3`
  with the credentials, falls back to RESP2 and `AUTH` when the server does not know `HELLO`, then `SELECT`s the
  database and sets the client name. A refused password is `Auth`.
- **RD2.** `Reply` is every RESP2 and RESP3 type: nil, simple string, integer, bulk string, array, map, set, double,
  boolean, big number, verbatim string, and push. `text`, `int`, `float`, `bytes`, `items`, and `strings` read one
  whichever protocol carried it.
- **RD3.** `run(Cmd)` sends any command; an error reply is `Server` whose code is the error's first word (`WRONGTYPE`).
- **RD4.** Typed helpers cover strings, counters, keys and expiry, hashes, lists, sets, sorted sets, streams (RD10),
  and `PUBLISH`; anything else goes through `run`.
- **RD5.** `pipeline` sends queued commands in one write and returns each reply or error in its place;
  `transaction` wraps them in `MULTI` and `EXEC` and is `None` when a `WATCH`ed key changed.
- **RD6.** `subscribe`, `psubscribe`, `unsubscribe`, and `next_message(timeout)`; a push that arrives while waiting
  for a command's answer is kept for `next_message`.
- **RD7.** Errors follow DB3; a reply that cannot be parsed breaks the connection.
- **RD8.** `Config` is a `Connector`. `reset` discards an open `MULTI` and drops unread messages; a subscribed
  connection fails `reset`, so a pool closes it.
- **RD9.** Lua scripts: `eval` and `evalsha` take the script (or its SHA-1), the keys, and the arguments, and return
  the script's reply; `script_load` returns the digest the server stored. A `Script` holds a source and its SHA-1,
  computed by the client; `run_script` sends `EVALSHA` and sends `EVAL` with the source only when the server answers
  `NOSCRIPT`, so the text crosses the network once per server.
- **RD10.** Streams: `xadd` (an explicit ID or `*`) returns the new entry's ID; `xlen`, `xrange`, and `xdel`; `xread`
  reads up to `count` entries after an ID without blocking. Consumer groups: `xgroup_create` (with `MKSTREAM`),
  `xreadgroup` (the entries no consumer of the group was given yet, `>`), and `xack`. A `StreamEntry` is the ID and
  the field-value pairs in their order; a read with nothing new is an empty list, whether RESP3 sent a null or a map
  and RESP2 an array of streams.

Sentinel and Cluster are not supported: a client connects to one server. Discovering a master through Sentinel and
routing keys by hash slot across a cluster are later steps (issue #556).

## MongoDB (MG1-MG9)

- **MG1.** `Document` is an ordered BSON document and `Bson` every BSON type (deprecated ones read as their modern
  equivalent); `ObjectId.new()` makes an id. `encode` and `decode` follow BSON 1.1 and refuse malformed input with
  `Protocol`. `Display` writes relaxed Extended JSON.
- **MG2.** Every command is one OP_MSG with the command as its body and `$db`; the reply's body is checked for `ok`.
- **MG3.** `mongodb.connect(url)` or `Config.connect()` tries the hosts in order and says `hello` with the driver and
  the operating system. A server below wire version 6 (MongoDB 3.6) is `Unsupported`. One server is used; there is no
  replica-set monitoring.
- **MG4.** A user authenticates with SCRAM-SHA-256 through `saslStart` and `saslContinue`, against `authSource`.
- **MG5.** `find`, `find_with` (sort, projection, limit, skip, batch size), `find_one`, `aggregate`, and `count` read
  the whole result, following the cursor with `getMore`.
- **MG6.** `insert_one` and `insert_many` (an `_id` is added first when missing; batches follow the server's limits),
  `update_one`, `update_many`, `upsert_one`, `replace_one`, `delete_one`, `delete_many`, `create_index`,
  `drop_collection`, and `list_collections`.
- **MG7.** A reply whose `ok` is not 1, the first write error, or a write concern error is `Server` with the numeric
  code and `codeName: errmsg`.
- **MG9.** `Config` is a `Connector`; a `Client` is a `Session` whose `reset` has nothing to undo.

## Tests

- Each package's `test` items and documentation examples: `carrot test packages/<name>`, run by
  `carrot_test_driver check_databases` and `carrot_test_driver check_source_tests`. The network clients' `selftest.ct` run them against
  scripted servers in the same process.
- `tests/s3_db/drivers`: SQLite end to end through a pool, and scripted PostgreSQL (cleartext and MD5, the extended
  protocol, the cache, an error) and MySQL (native password, a text result set, an OK, an error) servers. The expected
  password hashes were computed independently with Python's `hashlib`.
- `tests/db_live/<name>`: each driver against a real server, compared with `tests/db_live/<name>.out`, when
  `CARROT_TEST_POSTGRES`, `CARROT_TEST_MYSQL`, `CARROT_TEST_MSSQL`, `CARROT_TEST_REDIS`, or `CARROT_TEST_MONGODB` is
  set. The MySQL test prints the same lines for MySQL 8.4 and MariaDB 11.
