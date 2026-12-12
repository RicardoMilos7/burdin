# postgres

A PostgreSQL client in pure Carrot (stage 3, issue #269; `spec/databases.md`, PG1-PG9). `use postgres` loads it; no
`carrot.toml` entry is needed. TLS goes through `tls`, so a program that uses it links OpenSSL 3.

```carrot
use db.{Connection, Value}
use postgres

fn main(): Result<()> {
    let mut client = postgres.connect("postgres://app:secret@localhost/shop?sslmode=prefer")?
    let row = client.query_one("SELECT count(*) FROM people WHERE age > $1", [Value.Int(30)].to_list().as_slice())?
    println("{}", row.int(0)?)
    Result.Ok(())
}
```

Protocol 3.0 with trust, cleartext, MD5, and SCRAM-SHA-256 logins; the extended protocol with a per-connection cache
of named statements; `batch` through the simple protocol; `LISTEN`/`NOTIFY`; and TLS through `sslmode`. A `Config` is
a `db.Connector` for `db.Pool`.
