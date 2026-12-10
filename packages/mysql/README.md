# mysql

A MySQL and MariaDB client in pure Burdin (stage 3, issue #269; `spec/databases.md`, MY1-MY9). `use mysql` loads it;
no `burdin.toml` entry is needed. TLS goes through `tls`, so a program that uses it links OpenSSL 3.

```burdin
use db.{Connection, Value}
use mysql

fn main(): Result<()> {
    let mut client = mysql.connect("mysql://root:secret@localhost/shop")?
    let done = client.execute("INSERT INTO people (name) VALUES (?)", [Value.from("Ada")].to_list().as_slice())?
    println("id {:?}", done.last_insert_id)
    Result.Ok(())
}
```

Protocol 4.1 with `mysql_native_password` and `caching_sha2_password` (over TLS or with RSA-OAEP), text and binary
result sets, prepared statements kept in a per-connection cache, multi-statement `batch`, and TLS through
`ssl-mode`. A `Config` is a `db.Connector` for `db.Pool`.
