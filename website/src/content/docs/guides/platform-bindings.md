---
title: Platform bindings
description: Raw OS C ABI bindings for Linux, macOS, and Windows.
---

Burdin ships three separate official packages for low-level operating system bindings, generated with `burdin bindgen` and checked in per target:

- `linux` — Linux POSIX and Linux-specific bindings (`files`, `sockets`, `signals`, `memory`, `threads`, `errno`)
- `macos` — macOS / Darwin POSIX and kqueue bindings (`files`, `sockets`, `signals`, `memory`, `threads`, `errno`)
- `windows` — Win32 API bindings (`types`, `fs`, `console`, `registry`, `sockets`, `com`)

All `extern "C"` functions in these packages are raw bindings and require `unsafe` to call. Every `repr(C)` struct carries compile-time `size()` and `align()` assertions matching the platform C ABI.

## Using `linux`

```burdin
use linux.files.{O_RDONLY, pollfd}

fn main() {
    assert(O_RDONLY == 0)
    assert(pollfd.size() == 8)
}
```

## Using `macos`

```burdin
use macos.files.{AT_FDCWD, kevent_t}

fn main() {
    assert(AT_FDCWD == -2)
    assert(kevent_t.size() == 32)
}
```

## Using `windows`

```burdin
use windows.fs.{OPEN_EXISTING, OVERLAPPED}

fn main() {
    assert(OPEN_EXISTING == 3)
    assert(OVERLAPPED.size() == 32)
}
```
