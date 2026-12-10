# mssql

A Microsoft SQL Server client in pure Burdin (stage 3, issue #269; `spec/databases.md`, MS1-MS9). `use mssql` loads
it; no `burdin.toml` entry is needed.

```burdin
use db.{Connection, Value}
use mssql

fn main(): Result<()> {
    let mut client = mssql.connect("sqlserver://sa:secret@localhost/shop")?
    let rows = client.query("SELECT TOP 5 name FROM people WHERE age > @p1", [Value.Int(30)].to_list().as_slice())?
    println("{} rows", rows.len())
    Result.Ok(())
}
```

TDS 7.4 with SQL Server logins; batches, and parameterized statements prepared once with `sp_prepexec` and kept in a
per-connection cache; every data type read into a `db.Value`; transactions through the transaction descriptor. TLS is
TDS 8.0's strict encryption (`encrypt=strict`, SQL Server 2022); a server that requires the older encryption inside
the login is refused. A `Config` is a `db.Connector` for `db.Pool`.
