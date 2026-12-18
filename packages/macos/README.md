# `macos`

Raw macOS (Darwin / BSD POSIX and kqueue) C ABI bindings for Carrot, generated with `carrot bindgen` from C headers and checked in per module.

```carrot
use macos
```

## Modules

- `macos.files` — file descriptors, `open`/`openat`/`close`/`read`/`write`/`lseek`/`fcntl`/`pipe`/`poll`/`kqueue`/`kevent`, and Darwin file constants (`AT_FDCWD = -2`, `O_EVTONLY`, `EVFILT_VNODE`, `NOTE_*`).
- `macos.sockets` — Darwin BSD sockets (`socket`, `bind`, `listen`, `accept`, `connect`, `send`, `recv`, `setsockopt`, `getsockopt`, `shutdown`, `getaddrinfo`, `sockaddr*` with `*_len` fields, `addrinfo`).
- `macos.signals` — Darwin POSIX signals (`kill`, `raise`, `sigaction`, `sigprocmask`, `SIG*`, `SA_*`).
- `macos.memory` — Darwin virtual memory (`mmap`, `munmap`, `mprotect`, `madvise`, `msync`, `mlock`, `munlock`, `sysconf`, `PROT_*`, `MAP_ANON`).
- `macos.threads` — Darwin POSIX threads and clocks (`pthread_create`, `pthread_join`, `pthread_detach`, `pthread_self`, `pthread_mutex_*`, `pthread_cond_*`, `timespec`, `clock_gettime`, `nanosleep`, `sched_yield`).
- `macos.errno` — `__error` and Darwin `E*` error number constants.
- `macos.coreaudio` — Core Audio / AudioToolbox constants (`kAudioFormat*`, `kAudioObject*`, `kAudioHardwareProperty*`, `kAudioDeviceProperty*`), `AudioStreamBasicDescription`, `AudioBuffer`, `AudioBufferList`, `AudioObjectPropertyAddress`, `AudioValueRange`, `SMPTETime`, `AudioTimeStamp`, and `AudioObjectGetPropertyData*`/`AudioQueue*` declarations.

All `extern "C"` functions are raw bindings and require `unsafe` to call. Structs carry compile-time `size()` and `align()` assertions matching the macOS 64-bit C ABI.
