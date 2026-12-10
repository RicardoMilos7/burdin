# redis

A Redis and Valkey client in pure Burdin (stage 3, issue #269; `spec/databases.md`, RD1-RD8). `use redis` loads it;
no `burdin.toml` entry is needed. `rediss://` goes through `tls`, so a program that uses it links OpenSSL 3.

```burdin
use redis
use redis.{Cmd, Pipeline}

fn main(): Result<()> {
    let mut client = redis.connect("redis://:secret@localhost/0")?
    client.set_ex("session", "token", 3600)?
    println("{:?}", client.get("session")?)
    let mut pipeline = Pipeline.new()
    pipeline.add(Cmd.new("INCR").arg("hits"))
    pipeline.add(Cmd.new("INCR").arg("hits"))
    println("{:?}", client.transaction(&pipeline)?)
    Result.Ok(())
}
```

RESP3 (with a fallback to RESP2), any command through `run`, typed helpers for strings, hashes, lists, sets, and sorted
sets, pipelines, `MULTI`/`EXEC` transactions, and pub/sub. A `Config` is a `db.Connector`, so a `db.Pool` can hold
Redis connections.
