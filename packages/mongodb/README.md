# mongodb

A MongoDB client in pure Burdin (stage 3, issue #269; `spec/databases.md`, MG1-MG9). `use mongodb` loads it; no
`burdin.toml` entry is needed. TLS goes through `tls`, so a program that uses it links OpenSSL 3.

```burdin
use mongodb
use mongodb.{Bson, Document}

fn main(): Result<()> {
    let mut client = mongodb.connect("mongodb://app:secret@localhost/shop")?
    let id = client.insert_one("people", Document.new().with("name", Bson.from("Ada")).with("age", Bson.from(36)))?
    let adults = client.find("people", Document.new().with("age", Bson.from(Document.new().with("$gte", Bson.from(18)))))?
    println("{} {}", id, adults.len())
    Result.Ok(())
}
```

BSON documents with every type and Extended JSON output; OP_MSG; SCRAM-SHA-256; find with sort, projection, limit,
and skip, following cursors; aggregation; inserts, updates, upserts, deletes, and indexes. A `Config` is a
`db.Connector`, so a `db.Pool` can hold MongoDB connections. One server is used: there is no replica-set monitoring.
