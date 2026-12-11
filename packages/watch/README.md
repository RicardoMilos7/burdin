# `watch`

Cross-platform filesystem watching for Burdin (issue #592).

## Usage

```burdin
use watch.{EventKind, WatchMode, watch}

fn main() {
    let mut watcher = watch(".", WatchMode.Recursive).unwrap()
    let events = watcher.events()
    for ev in events.iter() {
        println("{:?} {}", ev.kind, ev.path)
        if ev.kind == EventKind.Remove {
            break
        }
    }
    watcher.close()
}
```

## Features

- **Backends:** `inotify` on Linux, `kqueue` on macOS, `ReadDirectoryChangesW` on Windows, and a cross-platform
  `Backend.Poll` fallback.
- **Recursive watches:** `WatchMode.Recursive` watches existing and newly created subdirectories.
- **Debouncing:** `Config.with_debounce(...)` coalesces rapid events on the same path (`Create` + `Modify` -> `Create`,
  `Create` + `Remove` -> dropped, `Remove` + `Create` -> `Modify`, `Modify` + `Remove` -> `Remove`).
- **Rename pairing:** `RenamePairer` pairs OS rename halves (by cookie on Linux or sequentially/heuristically on other
  backends) into `EventKind.Rename` with `from` and `path`.
- **Channel delivery:** `watcher.events()` returns a `std.channel.Channel<Event>` usable with `.recv()`, `.try_recv()`,
  `for ev in events.iter()`, and `select`.
