# `log`

Structured logging and tracing for Burdin (issue #563).

`log` is an official package: import it with `use log` without adding it to `burdin.toml`.

## Quick Start

```burdin
use log.{Logger}

fn main() {
    let logger = Logger.builder()
        .env_filter()
        .target("http.server")
        .pretty()
        .build()

    logger.info("listening on :8080")

    logger.info_event("request completed")
        .str("method", "GET")
        .str("path", "/health")
        .int("status", 200)
        .bool("cached", false)
        .send()
}
```

## Examples

### 1. Contextual Child Loggers (`with_target`, `with_str`, `with_int`)

Bind a target and shared fields once, then log without repeating them:

```burdin
use log.{Logger}

fn main() {
    let base = Logger.builder()
        .filter_spec("info,http=debug")
        .json()
        .build()
        .with_str("service", "billing")

    let http = base.with_target("http.server").with_int("port", 8080)
    http.debug("accepted connection")
    http.info_event("charge succeeded").str("currency", "USD").int("cents", 1999).send()
}
```

### 2. Custom `Display` and `Debug` Values

```burdin
use log.{Logger}

struct UserId : Debug {
    raw: u64,
}

UserId : Display {
    fn fmt(&self, f: &mut fmt.Formatter) {
        f.write_str(format("usr_{self.raw}").as_str())
    }
}

fn main() {
    let logger = Logger.compact()
    let uid = UserId { raw: 42 }
    logger.info_event("user signed in").display("user", &uid).send()
}
```

### 3. Spans Propagating Across Scheduler Tasks

Spans carry nested frames and structured fields and follow tasks across `task.spawn` and `task.yield()`:

```burdin
use log.{Logger, Span}

fn main() {
    let logger = Logger.builder().filter_spec("debug").target("http").json().build()

    let req = logger.span("request").str("req_id", "abc-123")
    let auth = req.child("auth").uint("user_id", 7)

    let worker = auth.spawn(|s: Span| {
        task.yield()
        let db = s.child("db_query")
        db.info_event("fetched profile").int("rows", 1).send()
    })
    worker.join()
}
```

### 4. Rolling Files & Non-Blocking Async Sink

```burdin
use log.{FormatKind, Level, Logger}

fn main() {
    let logger = Logger.builder()
        .level(Level.Info)
        .target("worker")
        .rolling_file("app.log", 10_485_760, 5, FormatKind.Json)
        .non_blocking(1024)
        .build()

    logger.info_event("job finished").int("processed", 420).send()
    logger.flush()
}
```

### 5. Zero-Cost Compile-Time Disabled Path

When `MAX_LEVEL` is a `const`, `level_enabled(MAX_LEVEL, LEVEL_DEBUG)` folds at compile time so disabled branches generate no code:

```burdin
use log.{LEVEL_DEBUG, LEVEL_INFO, Logger, level_enabled}

const MAX_LEVEL: u8 = LEVEL_INFO

fn main() {
    let logger = Logger.pretty()
    if level_enabled(MAX_LEVEL, LEVEL_DEBUG) {
        // Folded away at compile time when MAX_LEVEL is LEVEL_INFO.
        logger.debug("expensive diagnostic")
    }
}
```

### 6. Testing with `MemorySink`

```burdin
use log.{FormatKind, Level, Logger, MemorySink}

test "captures structured json logs" {
    let mem = MemorySink.new(FormatKind.Json)
    let logger = Logger.builder().level(Level.Info).target("auth").sink(mem.clone()).build()

    logger.info_event("login").str("user", "ada").send()

    assert_eq(mem.len(), 1)?
    assert(mem.lines()[0].contains("\"user\":\"ada\""))?
}
```
