# `filelock`

Advisory file locks (issue #594). It is an official package: use it with `use filelock`; no `burdin.toml` entry is
needed. The behavior is `spec/filelock.md`.

## Usage

```burdin
use filelock.{FileLock, LockMode}

fn main() {
    // Waits until no other process holds a lock on `app.lock`; released when `lock` is dropped.
    let lock = FileLock.lock("app.lock", LockMode.Exclusive).unwrap()
    match FileLock.try_lock("app.lock", LockMode.Shared).unwrap() {
        Option.Some(_) => println("unexpected"),
        Option.None => println("held elsewhere"),
    }
    drop(lock)
}
```

## Features

- `FileLock.lock` (waits) and `FileLock.try_lock` (returns `None` when busy), with `LockMode.Shared` or `Exclusive`.
- `flock` on Linux and macOS, `LockFileEx` on Windows; the lock is released on drop, by `unlock`, or when the process
  ends.
- Waiting parks a task instead of holding its worker.
