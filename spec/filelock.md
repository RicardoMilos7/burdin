# The `filelock` package: advisory file locks

This file is the behavior of the `filelock` official package: shared and exclusive advisory file locks (issue #594).
It is an ordinary Carrot package in `packages/filelock`, reached with `use filelock` and no manifest entry
(`packages.md`, PKG15). It calls the operating system directly through `extern "C"` (`stdlib.md`, "C bridge"),
behind compile-time `if target.os == ...` branches (`const-eval.md`, CE4), so each target references only its own
system's symbols.

```
enum LockMode : Copy, Clone, Eq, Debug { Shared, Exclusive }

struct FileLock : Drop {
    fn lock(path: str, mode: LockMode): Result<FileLock, IoError>
    fn try_lock(path: str, mode: LockMode): Result<Option<FileLock>, IoError>
    fn path(&self): str
    fn mode(&self): LockMode
    fn unlock(self): Result<(), IoError>
}
```

Every failure is an `IoError` (`errors.md`, ERR10): `Read` or `Write` with the path, the portable kind, and the
operating system's code (`errno` on Linux and macOS, the Win32 code on Windows).

## Rules

- **FL1. Modes.** A `FileLock` holds a shared or an exclusive lock on a whole file: any number of shared locks
  may be held at once, and an exclusive lock only when no other is. The locks are advisory: they keep out other
  `FileLock`s on the same path, in this process or another, and not plain reads and writes. A lock is held by an
  open descriptor of the lock file (`flock` on Linux and macOS, `LockFileEx` on Windows), so two `FileLock`s of one
  process exclude each other like two processes do.
- **FL2. Taking a lock.** `lock` and `try_lock` open the lock file for reading, creating it when it is missing.
  Every attempt is non-blocking (`LOCK_NB`, `LOCKFILE_FAIL_IMMEDIATELY`) and made on the calling thread, so its error
  code is read where it was set. `try_lock` makes one attempt and returns `None` when another lock conflicts
  (`EWOULDBLOCK`, `ERROR_LOCK_VIOLATION`). `lock` repeats the attempt until it succeeds, pausing with
  `std.time.sleep` from 1 ms, doubling up to 50 ms; in a task each pause parks the task (`tasks.md`), so a task that
  waits for a lock another task of the same process holds cannot starve that task by holding its worker. An
  interrupted attempt (`EINTR`) is repeated. Any other failure is an `IoError`.
- **FL3. Release.** Dropping the `FileLock` closes the descriptor, which releases the lock; `unlock` does the
  same and reports a failure to close. The operating system releases every lock of a process that ends.

## Tests

| Rule | Tests |
| --- | --- |
| FL1-FL3 | `packages/filelock/src/tests.ct` (`exclusive locks exclude every other lock`, `shared locks share ...`), `carrot_test_driver check_filelock` (a holder, `try_lock`, and a waiting `lock` in three processes) |

`target/carrot_test_driver check_filelock` runs them all; CI runs it on Linux, macOS, and Windows.
