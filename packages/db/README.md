# db

The database driver interface and connection pool (stage 3, issue #269; the exact behavior is `spec/databases.md`).
`use db` loads it; no `burdin.toml` entry is needed. The drivers are their own packages: `sqlite`, `postgres`,
`mysql`, `mssql`, `redis`, and `mongodb`.

```burdin
use db.{Connection, Pool, PoolConfig, Value}
use postgres

fn main(): Result<()> {
    let pool = Pool.new(postgres.Config.parse("postgres://app:secret@localhost/shop")?, PoolConfig.new())
    let mut conn = pool.get()?
    let rows = conn.query("SELECT name FROM people WHERE age > $1", [Value.Int(30)].to_list().as_slice())?
    for row in rows.rows.iter() {
        println(row.text_named("name")?)
    }
    db.transaction(conn.conn(), |c| {
        let _ = c.execute("UPDATE people SET visits = visits + 1", List<Value>.new().as_slice())?
        db.ok(())
    })?
    Result.Ok(())
}
```

What it has:

- `Value`: `Null`, `Bool`, `Int`, `Float`, `Text`, `Bytes`, and `Value.from` for the common types.
- `Rows`, `Row` (by index or column name), and `ExecResult` (rows affected, last insert id).
- `DbError`, one error type for every driver, with `code()`, `is_connection_failure()`, and `is_unique_violation()`.
- `Session`, `Connection`, and `Connector`: what a pool needs, the SQL interface, and how to open a connection.
- `Pool` and `PoolConfig`: a generic pool with a size limit, an acquire timeout, idle and lifetime limits, a ping before
  reusing an idle connection, and `reset` (a rollback) when a connection comes back.
- `StatementCache`: the per-connection LRU cache of prepared statements each SQL driver uses.
- `DbUrl`: the `scheme://user:password@host:port/database?options` parser the drivers share.
