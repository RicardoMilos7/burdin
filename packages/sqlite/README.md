# sqlite

SQLite through the C bridge (stage 3, issue #269; `spec/databases.md`, SQ1-SQ6). `use sqlite` loads it; no
`burdin.toml` entry is needed. It links the system's SQLite: install `libsqlite3-dev` on Debian and Ubuntu (macOS has
it, and Windows uses `winsqlite3` from the Windows SDK).

```burdin
use db.{Connection, Value}
use sqlite

fn main(): Result<()> {
    let mut db = sqlite.open("app.db")?
    db.batch("CREATE TABLE IF NOT EXISTS notes (id INTEGER PRIMARY KEY, body TEXT NOT NULL)")?
    let done = db.execute("INSERT INTO notes (body) VALUES (?)", [Value.from("hello")].to_list().as_slice())?
    println("note {:?}", done.last_insert_id)
    Result.Ok(())
}
```

A `Database` is a `db.Connection`; `sqlite.Options` (the path, read-only, create, the busy timeout, the statement
cache, and statements to run after opening) is a `db.Connector`, so a `db.Pool` can hold SQLite connections.
