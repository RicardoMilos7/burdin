# redis

A Redis and Valkey client in pure Burdin (stage 3, issues #269 and #556; `spec/databases.md`, RD1-RD10). `use redis` loads it;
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

RESP3 (with a fallback to RESP2), any command through `run`, typed helpers for strings, keys, hashes, lists, sets,
sorted sets, and streams (with consumer groups), Lua scripts sent by digest, pipelines, `MULTI`/`EXEC` transactions, and
pub/sub. A `Config` is a `db.Connector`, so a `db.Pool` can hold
Redis connections.

A script is sent by its SHA-1, and by its source only the first time a server sees it:

```burdin
use redis
use redis.{Script}

fn main(): Result<()> {
    let mut client = redis.connect("redis://localhost")?
    let bump = Script.new("return redis.call('INCRBY', KEYS[1], ARGV[1])")
    let keys = ["hits".to_string()].to_list()
    let args = ["5".to_string()].to_list()
    println("{:?}", client.run_script(&bump, keys.as_slice(), args.as_slice())?.int())

    let fields = [("temp".to_string(), "21".to_string())].to_list()
    let id = client.xadd("readings", "*", fields.as_slice())?
    for entry in client.xrange("readings", "-", "+")?.iter() {
        println("{} {:?}", entry.id, entry.get("temp"))
    }
    println("added {}", id)
    Result.Ok(())
}
```

Sentinel and Cluster are not supported yet: a client talks to one server.
