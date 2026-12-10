---
title: Databases
description: One interface for SQLite, PostgreSQL, MySQL, and SQL Server, a connection pool, and clients for Redis and MongoDB.
---

The compiler ships database drivers as official packages. A `use` line loads one; nothing goes in `burdin.toml`.

| Package | Database | How it connects |
| --- | --- | --- |
| `sqlite` | SQLite | the system's SQLite library, through the C bridge |
| `postgres` | PostgreSQL | its wire protocol, written in Burdin |
| `mysql` | MySQL and MariaDB | its wire protocol, written in Burdin |
| `mssql` | SQL Server | TDS, written in Burdin |
| `redis` | Redis and Valkey | RESP3 and RESP2 (streams, Lua scripts, pub/sub), written in Burdin |
| `mongodb` | MongoDB | OP_MSG and BSON, written in Burdin |

The SQL drivers share the `db` package: the `Connection` interface, `Value`, `Rows`, one error type, and a
connection pool. The network drivers need no client library, and TLS uses the `tls` package (OpenSSL 3). The
exact behavior is
[`spec/databases.md`](https://github.com/RicardoMilos7/burdin/blob/main/spec/databases.md).

## One interface for SQL

Code written against `Connection` works with any SQL driver. Each database keeps its own parameter syntax: `?` for
SQLite and MySQL, `$1` for PostgreSQL, `@p1` for SQL Server.

```burdin
use db.{Connection, DbError, Value}
use sqlite

fn add_note<C: Connection>(conn: &mut C, body: str): Result<(), DbError> {
    let _ = conn.execute("INSERT INTO notes (body) VALUES (?)", [Value.from(body)].to_list().as_slice())?
    Result.Ok(())
}

fn main(): Result<()> {
    let mut conn = sqlite.open(":memory:")?
    conn.batch("CREATE TABLE notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL)")?
    add_note(&mut conn, "first")?
    add_note(&mut conn, "second")?
    let rows = conn.query("SELECT id, body FROM notes ORDER BY id", List<Value>.new().as_slice())?
    for row in rows.rows.iter() {
        println("{} {}", row.int(0)?, row.text_named("body")?)
    }
    Result.Ok(())
}
```

A value is one of six kinds: `Null`, `Bool`, `Int`, `Float`, `Text`, or `Bytes`. Decimals, dates, and UUIDs come back
as `Text`, in the form the server prints them, so nothing is rounded.

## Transactions

`db.transaction` begins a transaction, runs the closure, and commits when it returns `Ok`. It rolls back when the
closure returns `Err`.

```burdin
use db.{Connection, Value}
use sqlite

fn main(): Result<()> {
    let mut conn = sqlite.open(":memory:")?
    conn.batch("CREATE TABLE accounts (name TEXT PRIMARY KEY, balance INTEGER NOT NULL CHECK (balance >= 0))")?
    conn.batch("INSERT INTO accounts VALUES ('a', 10), ('b', 0)")?
    let moved = db.transaction(&mut conn, |c| {
        let _ = c.execute("UPDATE accounts SET balance = balance + 50 WHERE name = 'b'", List<Value>.new().as_slice())?
        c.execute("UPDATE accounts SET balance = balance - 50 WHERE name = 'a'", List<Value>.new().as_slice())
    })
    println("moved: {}", moved.is_ok())
    let row = conn.query_one("SELECT balance FROM accounts WHERE name = 'b'", List<Value>.new().as_slice())?
    println("b has {}", row.int(0)?)
    Result.Ok(())
}
```

This prints `moved: false` and `b has 0`: the second update breaks the `CHECK`, so the first one is rolled back too.

## A connection pool

`db.Pool` holds the connections of any driver: each driver's `Config` is a `Connector`. `get` lends a connection out,
and dropping it returns the connection to the pool. A connection with an open transaction is rolled back first.

```burdin
use db.{Connection, Pool, PoolConfig, Value}
use postgres

fn main(): Result<()> {
    let mut settings = PoolConfig.new()
    settings.max_size = 4
    let pool = Pool.new(postgres.Config.parse("postgres://app:secret@localhost/shop")?, settings)
    let mut conn = pool.get()?
    let rows = conn.query("SELECT name FROM people WHERE age > $1", [Value.Int(30)].to_list().as_slice())?
    println("{} people", rows.len())
    Result.Ok(())
}
```

Statements that take parameters are prepared once on each connection and kept in a small cache. When the same SQL
runs again, the driver skips parsing and planning.

## Redis and MongoDB

They are not SQL databases, so their clients have their own methods. They can still sit in a `db.Pool`.

```burdin
use mongodb
use mongodb.{Bson, Document}
use redis

fn main(): Result<()> {
    let mut cache = redis.connect("redis://localhost")?
    let visits = cache.incr("visits")?

    let mut store = mongodb.connect("mongodb://localhost/shop")?
    let _ = store.insert_one("visits", Document.new().with("n", Bson.from(visits)))?
    println("{} visits recorded", store.count("visits", Document.new())?)
    Result.Ok(())
}
```
