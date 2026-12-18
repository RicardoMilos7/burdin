# `linux`

Raw Linux (POSIX and Linux-specific) C ABI bindings for Carrot, generated with `carrot bindgen` from C headers and checked in per module.

```carrot
use linux
```

## Modules

- `linux.files` — file descriptors, `open`/`openat`/`close`/`read`/`write`/`lseek`/`fcntl`/`pipe`/`pipe2`/`poll`/`epoll`/`inotify`, and file constants.
- `linux.sockets` — BSD/POSIX sockets (`socket`, `bind`, `listen`, `accept`, `accept4`, `connect`, `send`, `recv`, `setsockopt`, `getsockopt`, `shutdown`, `getaddrinfo`, `sockaddr*`, `addrinfo`).
- `linux.signals` — POSIX signals (`kill`, `raise`, `sigaction`, `sigprocmask`, `sigemptyset`, `sigaddset`, `SIG*`, `SA_*`).
- `linux.memory` — virtual memory (`mmap`, `munmap`, `mprotect`, `madvise`, `msync`, `mlock`, `munlock`, `sysconf`, `PROT_*`, `MAP_*`).
- `linux.threads` — POSIX threads and clocks (`pthread_create`, `pthread_join`, `pthread_detach`, `pthread_self`, `pthread_mutex_*`, `pthread_cond_*`, `timespec`, `clock_gettime`, `nanosleep`, `sched_yield`).
- `linux.errno` — `__errno_location` and standard Linux `E*` error number constants.
- `linux.alsa` — ALSA `libasound` constants (`SND_PCM_*`, `SND_ERR_*`), `snd_pcm_format_bytes`, and `snd_pcm_*` declarations.
- `linux.pulse` — PulseAudio / PipeWire constants (`PA_SAMPLE_*`, `PA_STREAM_*`, `PA_COMMAND_*`, `PA_TAG_*`, `PA_PROTOCOL_VERSION`), `pa_sample_spec`, `pa_buffer_attr`, `pa_channel_map`, and `pa_simple_*` declarations.

All `extern "C"` functions are raw bindings and require `unsafe` to call. Structs carry compile-time `size()` and `align()` assertions matching the Linux 64-bit C ABI.
