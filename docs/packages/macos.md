# `macos`

Version: `0.1.0`

```burdin
use macos
```

## Surface

| Item | Signature |
| --- | --- |
| `dl.RTLD_LAZY` | `const RTLD_LAZY: i32 = 1` |
| `dl.RTLD_NOW` | `const RTLD_NOW: i32 = 2` |
| `dl.RTLD_LOCAL` | `const RTLD_LOCAL: i32 = 4` |
| `dl.RTLD_GLOBAL` | `const RTLD_GLOBAL: i32 = 8` |
| `dl.dlopen` | `extern "C" fn dlopen(filename: CPtr<CChar>, flags: i32): CPtr<CVoid>` |
| `dl.dlsym` | `extern "C" fn dlsym(handle: CPtr<CVoid>, symbol: CPtr<CChar>): CPtr<CVoid>` |
| `dl.dlclose` | `extern "C" fn dlclose(handle: CPtr<CVoid>): i32` |
| `dl.dlerror` | `extern "C" fn dlerror(): CPtr<CChar>` |
| `errno.EPERM` | `const EPERM: i32 = 1` |
| `errno.ENOENT` | `const ENOENT: i32 = 2` |
| `errno.ESRCH` | `const ESRCH: i32 = 3` |
| `errno.EINTR` | `const EINTR: i32 = 4` |
| `errno.EIO` | `const EIO: i32 = 5` |
| `errno.ENXIO` | `const ENXIO: i32 = 6` |
| `errno.E2BIG` | `const E2BIG: i32 = 7` |
| `errno.ENOEXEC` | `const ENOEXEC: i32 = 8` |
| `errno.EBADF` | `const EBADF: i32 = 9` |
| `errno.ECHILD` | `const ECHILD: i32 = 10` |
| `errno.ENOMEM` | `const ENOMEM: i32 = 12` |
| `errno.EACCES` | `const EACCES: i32 = 13` |
| `errno.EFAULT` | `const EFAULT: i32 = 14` |
| `errno.EBUSY` | `const EBUSY: i32 = 16` |
| `errno.EEXIST` | `const EEXIST: i32 = 17` |
| `errno.EXDEV` | `const EXDEV: i32 = 18` |
| `errno.ENODEV` | `const ENODEV: i32 = 19` |
| `errno.ENOTDIR` | `const ENOTDIR: i32 = 20` |
| `errno.EISDIR` | `const EISDIR: i32 = 21` |
| `errno.EINVAL` | `const EINVAL: i32 = 22` |
| `errno.ENFILE` | `const ENFILE: i32 = 23` |
| `errno.EMFILE` | `const EMFILE: i32 = 24` |
| `errno.ENOTTY` | `const ENOTTY: i32 = 25` |
| `errno.EFBIG` | `const EFBIG: i32 = 27` |
| `errno.ENOSPC` | `const ENOSPC: i32 = 28` |
| `errno.ESPIPE` | `const ESPIPE: i32 = 29` |
| `errno.EROFS` | `const EROFS: i32 = 30` |
| `errno.EPIPE` | `const EPIPE: i32 = 32` |
| `errno.ERANGE` | `const ERANGE: i32 = 34` |
| `errno.EAGAIN` | `const EAGAIN: i32 = 35` |
| `errno.EWOULDBLOCK` | `const EWOULDBLOCK: i32 = 35` |
| `errno.EINPROGRESS` | `const EINPROGRESS: i32 = 36` |
| `errno.EALREADY` | `const EALREADY: i32 = 37` |
| `errno.EADDRINUSE` | `const EADDRINUSE: i32 = 48` |
| `errno.EADDRNOTAVAIL` | `const EADDRNOTAVAIL: i32 = 49` |
| `errno.ENETDOWN` | `const ENETDOWN: i32 = 50` |
| `errno.ENETUNREACH` | `const ENETUNREACH: i32 = 51` |
| `errno.ECONNABORTED` | `const ECONNABORTED: i32 = 53` |
| `errno.ECONNRESET` | `const ECONNRESET: i32 = 54` |
| `errno.ENOBUFS` | `const ENOBUFS: i32 = 55` |
| `errno.EISCONN` | `const EISCONN: i32 = 56` |
| `errno.ENOTCONN` | `const ENOTCONN: i32 = 57` |
| `errno.ETIMEDOUT` | `const ETIMEDOUT: i32 = 60` |
| `errno.ECONNREFUSED` | `const ECONNREFUSED: i32 = 61` |
| `errno.ELOOP` | `const ELOOP: i32 = 62` |
| `errno.ENAMETOOLONG` | `const ENAMETOOLONG: i32 = 63` |
| `errno.EHOSTUNREACH` | `const EHOSTUNREACH: i32 = 65` |
| `errno.ENOTEMPTY` | `const ENOTEMPTY: i32 = 66` |
| `errno.ENOSYS` | `const ENOSYS: i32 = 78` |
| `files.STDIN_FILENO` | `const STDIN_FILENO: i32 = 0` |
| `files.STDOUT_FILENO` | `const STDOUT_FILENO: i32 = 1` |
| `files.STDERR_FILENO` | `const STDERR_FILENO: i32 = 2` |
| `files.AT_FDCWD` | `const AT_FDCWD: i32 = -2` |
| `files.O_RDONLY` | `const O_RDONLY: i32 = 0` |
| `files.O_WRONLY` | `const O_WRONLY: i32 = 1` |
| `files.O_RDWR` | `const O_RDWR: i32 = 2` |
| `files.O_NONBLOCK` | `const O_NONBLOCK: i32 = 4` |
| `files.O_APPEND` | `const O_APPEND: i32 = 8` |
| `files.O_CREAT` | `const O_CREAT: i32 = 512` |
| `files.O_TRUNC` | `const O_TRUNC: i32 = 1024` |
| `files.O_EXCL` | `const O_EXCL: i32 = 2048` |
| `files.O_NOCTTY` | `const O_NOCTTY: i32 = 131072` |
| `files.O_EVTONLY` | `const O_EVTONLY: i32 = 32768` |
| `files.O_CLOEXEC` | `const O_CLOEXEC: i32 = 16777216` |
| `files.SEEK_SET` | `const SEEK_SET: i32 = 0` |
| `files.SEEK_CUR` | `const SEEK_CUR: i32 = 1` |
| `files.SEEK_END` | `const SEEK_END: i32 = 2` |
| `files.F_DUPFD` | `const F_DUPFD: i32 = 0` |
| `files.F_GETFD` | `const F_GETFD: i32 = 1` |
| `files.F_SETFD` | `const F_SETFD: i32 = 2` |
| `files.F_GETFL` | `const F_GETFL: i32 = 3` |
| `files.F_SETFL` | `const F_SETFL: i32 = 4` |
| `files.FD_CLOEXEC` | `const FD_CLOEXEC: i32 = 1` |
| `files.POLLIN` | `const POLLIN: i32 = 1` |
| `files.POLLPRI` | `const POLLPRI: i32 = 2` |
| `files.POLLOUT` | `const POLLOUT: i32 = 4` |
| `files.POLLERR` | `const POLLERR: i32 = 8` |
| `files.POLLHUP` | `const POLLHUP: i32 = 16` |
| `files.POLLNVAL` | `const POLLNVAL: i32 = 32` |
| `files.EVFILT_READ` | `const EVFILT_READ: i32 = -1` |
| `files.EVFILT_WRITE` | `const EVFILT_WRITE: i32 = -2` |
| `files.EVFILT_VNODE` | `const EVFILT_VNODE: i32 = -4` |
| `files.EVFILT_PROC` | `const EVFILT_PROC: i32 = -5` |
| `files.EVFILT_SIGNAL` | `const EVFILT_SIGNAL: i32 = -6` |
| `files.EVFILT_TIMER` | `const EVFILT_TIMER: i32 = -7` |
| `files.EV_ADD` | `const EV_ADD: u32 = 1` |
| `files.EV_DELETE` | `const EV_DELETE: u32 = 2` |
| `files.EV_ENABLE` | `const EV_ENABLE: u32 = 4` |
| `files.EV_DISABLE` | `const EV_DISABLE: u32 = 8` |
| `files.EV_ONESHOT` | `const EV_ONESHOT: u32 = 16` |
| `files.EV_CLEAR` | `const EV_CLEAR: u32 = 32` |
| `files.EV_EOF` | `const EV_EOF: u32 = 32768` |
| `files.EV_ERROR` | `const EV_ERROR: u32 = 16384` |
| `files.NOTE_DELETE` | `const NOTE_DELETE: u32 = 1` |
| `files.NOTE_WRITE` | `const NOTE_WRITE: u32 = 2` |
| `files.NOTE_EXTEND` | `const NOTE_EXTEND: u32 = 4` |
| `files.NOTE_ATTRIB` | `const NOTE_ATTRIB: u32 = 8` |
| `files.NOTE_LINK` | `const NOTE_LINK: u32 = 16` |
| `files.NOTE_RENAME` | `const NOTE_RENAME: u32 = 32` |
| `files.NOTE_REVOKE` | `const NOTE_REVOKE: u32 = 64` |
| `files.pollfd` | `struct pollfd : Copy repr(C)` |
| `files.kevent_t` | `struct kevent_t : Copy repr(C)` |
| `files.timespec_kevent` | `struct timespec_kevent : Copy repr(C)` |
| `files.iovec` | `struct iovec : Copy repr(C)` |
| `files.open` | `extern "C" fn open(pathname: CPtr<CChar>, flags: i32, ...): i32` |
| `files.openat` | `extern "C" fn openat(dirfd: i32, pathname: CPtr<CChar>, flags: i32, mode: u32): i32` |
| `files.close` | `extern "C" fn close(fd: i32): i32` |
| `files.read` | `extern "C" fn read(fd: i32, buf: CPtr<CVoid>, count: usize): isize` |
| `files.write` | `extern "C" fn write(fd: i32, buf: CPtr<CVoid>, count: usize): isize` |
| `files.pread` | `extern "C" fn pread(fd: i32, buf: CPtr<CVoid>, count: usize, offset: i64): isize` |
| `files.pwrite` | `extern "C" fn pwrite(fd: i32, buf: CPtr<CVoid>, count: usize, offset: i64): isize` |
| `files.lseek` | `extern "C" fn lseek(fd: i32, offset: i64, whence: i32): i64` |
| `files.fsync` | `extern "C" fn fsync(fd: i32): i32` |
| `files.ftruncate` | `extern "C" fn ftruncate(fd: i32, length: i64): i32` |
| `files.dup` | `extern "C" fn dup(oldfd: i32): i32` |
| `files.dup2` | `extern "C" fn dup2(oldfd: i32, newfd: i32): i32` |
| `files.pipe` | `extern "C" fn pipe(pipefd: CPtr<i32>): i32` |
| `files.fcntl` | `extern "C" fn fcntl(fd: i32, cmd: i32, ...): i32` |
| `files.poll` | `extern "C" fn poll(fds: CPtr<pollfd>, nfds: u32, timeout: i32): i32` |
| `files.kqueue` | `extern "C" fn kqueue(): i32` |
| `files.kevent` | `extern "C" fn kevent( kq: i32, changelist: CPtr<kevent_t>, nchanges: i32, eventlist: CPtr<kevent_t>, nevents: i32, timeout: CPtr<timespec_kevent>, ): i32` |
| `macos.MACOS_BINDINGS_VERSION` | `const MACOS_BINDINGS_VERSION: str = "0.1.0"` |
| `memory.PROT_NONE` | `const PROT_NONE: i32 = 0` |
| `memory.PROT_READ` | `const PROT_READ: i32 = 1` |
| `memory.PROT_WRITE` | `const PROT_WRITE: i32 = 2` |
| `memory.PROT_EXEC` | `const PROT_EXEC: i32 = 4` |
| `memory.MAP_SHARED` | `const MAP_SHARED: i32 = 1` |
| `memory.MAP_PRIVATE` | `const MAP_PRIVATE: i32 = 2` |
| `memory.MAP_FIXED` | `const MAP_FIXED: i32 = 16` |
| `memory.MAP_ANON` | `const MAP_ANON: i32 = 4096` |
| `memory.MAP_ANONYMOUS` | `const MAP_ANONYMOUS: i32 = 4096` |
| `memory.MADV_NORMAL` | `const MADV_NORMAL: i32 = 0` |
| `memory.MADV_RANDOM` | `const MADV_RANDOM: i32 = 1` |
| `memory.MADV_SEQUENTIAL` | `const MADV_SEQUENTIAL: i32 = 2` |
| `memory.MADV_WILLNEED` | `const MADV_WILLNEED: i32 = 3` |
| `memory.MADV_DONTNEED` | `const MADV_DONTNEED: i32 = 4` |
| `memory.MS_ASYNC` | `const MS_ASYNC: i32 = 1` |
| `memory.MS_INVALIDATE` | `const MS_INVALIDATE: i32 = 2` |
| `memory.MS_SYNC` | `const MS_SYNC: i32 = 16` |
| `memory._SC_PAGESIZE` | `const _SC_PAGESIZE: i32 = 29` |
| `memory._SC_NPROCESSORS_ONLN` | `const _SC_NPROCESSORS_ONLN: i32 = 58` |
| `memory.mmap` | `extern "C" fn mmap(addr: CPtr<CVoid>, length: usize, prot: i32, flags: i32, fd: i32, offset: i64): CPtr<CVoid>` |
| `memory.munmap` | `extern "C" fn munmap(addr: CPtr<CVoid>, length: usize): i32` |
| `memory.mprotect` | `extern "C" fn mprotect(addr: CPtr<CVoid>, len: usize, prot: i32): i32` |
| `memory.madvise` | `extern "C" fn madvise(addr: CPtr<CVoid>, length: usize, advice: i32): i32` |
| `memory.msync` | `extern "C" fn msync(addr: CPtr<CVoid>, length: usize, flags: i32): i32` |
| `memory.mlock` | `extern "C" fn mlock(addr: CPtr<CVoid>, len: usize): i32` |
| `memory.munlock` | `extern "C" fn munlock(addr: CPtr<CVoid>, len: usize): i32` |
| `memory.sysconf` | `extern "C" fn sysconf(name: i32): i64` |
| `process.WNOHANG` | `const WNOHANG: i32 = 1` |
| `process.WUNTRACED` | `const WUNTRACED: i32 = 2` |
| `process.WCONTINUED` | `const WCONTINUED: i32 = 16` |
| `process.getpid` | `extern "C" fn getpid(): i32` |
| `process.getppid` | `extern "C" fn getppid(): i32` |
| `process.getuid` | `extern "C" fn getuid(): u32` |
| `process.geteuid` | `extern "C" fn geteuid(): u32` |
| `process.getgid` | `extern "C" fn getgid(): u32` |
| `process.getegid` | `extern "C" fn getegid(): u32` |
| `process.fork` | `extern "C" fn fork(): i32` |
| `process.execve` | `extern "C" fn execve(pathname: CPtr<CChar>, argv: CPtr<CPtr<CChar>>, envp: CPtr<CPtr<CChar>>): i32` |
| `process.waitpid` | `extern "C" fn waitpid(pid: i32, wstatus: CPtr<i32>, options: i32): i32` |
| `process._exit` | `extern "C" fn _exit(status: i32)` |
| `process.setsid` | `extern "C" fn setsid(): i32` |
| `process.getpgid` | `extern "C" fn getpgid(pid: i32): i32` |
| `process.setpgid` | `extern "C" fn setpgid(pid: i32, pgid: i32): i32` |
| `process.umask` | `extern "C" fn umask(mask: u32): u32` |
| `process.chdir` | `extern "C" fn chdir(path: CPtr<CChar>): i32` |
| `process.getcwd` | `extern "C" fn getcwd(buf: CPtr<CChar>, size: usize): CPtr<CChar>` |
| `signals.SIGHUP` | `const SIGHUP: i32 = 1` |
| `signals.SIGINT` | `const SIGINT: i32 = 2` |
| `signals.SIGQUIT` | `const SIGQUIT: i32 = 3` |
| `signals.SIGILL` | `const SIGILL: i32 = 4` |
| `signals.SIGTRAP` | `const SIGTRAP: i32 = 5` |
| `signals.SIGABRT` | `const SIGABRT: i32 = 6` |
| `signals.SIGFPE` | `const SIGFPE: i32 = 8` |
| `signals.SIGKILL` | `const SIGKILL: i32 = 9` |
| `signals.SIGBUS` | `const SIGBUS: i32 = 10` |
| `signals.SIGSEGV` | `const SIGSEGV: i32 = 11` |
| `signals.SIGPIPE` | `const SIGPIPE: i32 = 13` |
| `signals.SIGALRM` | `const SIGALRM: i32 = 14` |
| `signals.SIGTERM` | `const SIGTERM: i32 = 15` |
| `signals.SIGSTOP` | `const SIGSTOP: i32 = 17` |
| `signals.SIGTSTP` | `const SIGTSTP: i32 = 18` |
| `signals.SIGCONT` | `const SIGCONT: i32 = 19` |
| `signals.SIGCHLD` | `const SIGCHLD: i32 = 20` |
| `signals.SIGUSR1` | `const SIGUSR1: i32 = 30` |
| `signals.SIGUSR2` | `const SIGUSR2: i32 = 31` |
| `signals.SIG_BLOCK` | `const SIG_BLOCK: i32 = 1` |
| `signals.SIG_UNBLOCK` | `const SIG_UNBLOCK: i32 = 2` |
| `signals.SIG_SETMASK` | `const SIG_SETMASK: i32 = 3` |
| `signals.SA_RESTART` | `const SA_RESTART: i32 = 2` |
| `signals.SA_RESETHAND` | `const SA_RESETHAND: i32 = 4` |
| `signals.SA_NOCLDSTOP` | `const SA_NOCLDSTOP: i32 = 8` |
| `signals.SA_NODEFER` | `const SA_NODEFER: i32 = 16` |
| `signals.SA_NOCLDWAIT` | `const SA_NOCLDWAIT: i32 = 32` |
| `signals.SA_SIGINFO` | `const SA_SIGINFO: i32 = 64` |
| `signals.sigset_t` | `type sigset_t = u32` |
| `signals.sigaction_` | `struct sigaction_ : Copy repr(C)` |
| `signals.kill` | `extern "C" fn kill(pid: i32, sig: i32): i32` |
| `signals.raise` | `extern "C" fn raise(sig: i32): i32` |
| `signals.sigprocmask` | `extern "C" fn sigprocmask(how: i32, set: CPtr<sigset_t>, oldset: CPtr<sigset_t>): i32` |
| `signals.sigaction` | `extern "C" fn sigaction(signum: i32, act: CPtr<sigaction_>, oldact: CPtr<sigaction_>): i32` |
| `sockets.AF_UNSPEC` | `const AF_UNSPEC: i32 = 0` |
| `sockets.AF_UNIX` | `const AF_UNIX: i32 = 1` |
| `sockets.AF_INET` | `const AF_INET: i32 = 2` |
| `sockets.AF_INET6` | `const AF_INET6: i32 = 30` |
| `sockets.SOCK_STREAM` | `const SOCK_STREAM: i32 = 1` |
| `sockets.SOCK_DGRAM` | `const SOCK_DGRAM: i32 = 2` |
| `sockets.SOCK_RAW` | `const SOCK_RAW: i32 = 3` |
| `sockets.IPPROTO_IP` | `const IPPROTO_IP: i32 = 0` |
| `sockets.IPPROTO_TCP` | `const IPPROTO_TCP: i32 = 6` |
| `sockets.IPPROTO_UDP` | `const IPPROTO_UDP: i32 = 17` |
| `sockets.IPPROTO_IPV6` | `const IPPROTO_IPV6: i32 = 41` |
| `sockets.SOL_SOCKET` | `const SOL_SOCKET: i32 = 65535` |
| `sockets.SO_REUSEADDR` | `const SO_REUSEADDR: i32 = 4` |
| `sockets.SO_KEEPALIVE` | `const SO_KEEPALIVE: i32 = 8` |
| `sockets.SO_BROADCAST` | `const SO_BROADCAST: i32 = 32` |
| `sockets.SO_LINGER` | `const SO_LINGER: i32 = 128` |
| `sockets.SO_REUSEPORT` | `const SO_REUSEPORT: i32 = 512` |
| `sockets.SO_SNDBUF` | `const SO_SNDBUF: i32 = 4097` |
| `sockets.SO_RCVBUF` | `const SO_RCVBUF: i32 = 4098` |
| `sockets.SO_SNDTIMEO` | `const SO_SNDTIMEO: i32 = 4101` |
| `sockets.SO_RCVTIMEO` | `const SO_RCVTIMEO: i32 = 4102` |
| `sockets.SO_ERROR` | `const SO_ERROR: i32 = 4103` |
| `sockets.SO_NOSIGPIPE` | `const SO_NOSIGPIPE: i32 = 4130` |
| `sockets.TCP_NODELAY` | `const TCP_NODELAY: i32 = 1` |
| `sockets.MSG_PEEK` | `const MSG_PEEK: i32 = 2` |
| `sockets.MSG_DONTWAIT` | `const MSG_DONTWAIT: i32 = 128` |
| `sockets.SHUT_RD` | `const SHUT_RD: i32 = 0` |
| `sockets.SHUT_WR` | `const SHUT_WR: i32 = 1` |
| `sockets.SHUT_RDWR` | `const SHUT_RDWR: i32 = 2` |
| `sockets.sockaddr` | `struct sockaddr : Copy repr(C)` |
| `sockets.in_addr` | `struct in_addr : Copy repr(C)` |
| `sockets.sockaddr_in` | `struct sockaddr_in : Copy repr(C)` |
| `sockets.in6_addr` | `struct in6_addr : Copy repr(C)` |
| `sockets.sockaddr_in6` | `struct sockaddr_in6 : Copy repr(C)` |
| `sockets.sockaddr_un` | `struct sockaddr_un : Copy repr(C)` |
| `sockets.sockaddr_storage` | `struct sockaddr_storage : Copy repr(C)` |
| `sockets.addrinfo` | `struct addrinfo : Copy repr(C)` |
| `sockets.socket` | `extern "C" fn socket(domain: i32, type_: i32, protocol: i32): i32` |
| `sockets.bind` | `extern "C" fn bind(sockfd: i32, addr: CPtr<sockaddr>, addrlen: u32): i32` |
| `sockets.listen` | `extern "C" fn listen(sockfd: i32, backlog: i32): i32` |
| `sockets.accept` | `extern "C" fn accept(sockfd: i32, addr: CPtr<sockaddr>, addrlen: CPtr<u32>): i32` |
| `sockets.connect` | `extern "C" fn connect(sockfd: i32, addr: CPtr<sockaddr>, addrlen: u32): i32` |
| `sockets.send` | `extern "C" fn send(sockfd: i32, buf: CPtr<CVoid>, len: usize, flags: i32): isize` |
| `sockets.recv` | `extern "C" fn recv(sockfd: i32, buf: CPtr<CVoid>, len: usize, flags: i32): isize` |
| `sockets.sendto` | `extern "C" fn sendto(sockfd: i32, buf: CPtr<CVoid>, len: usize, flags: i32, dest_addr: CPtr<sockaddr>, addrlen: u32): isize` |
| `sockets.recvfrom` | `extern "C" fn recvfrom( sockfd: i32, buf: CPtr<CVoid>, len: usize, flags: i32, src_addr: CPtr<sockaddr>, addrlen: CPtr<u32>, ): isize` |
| `sockets.setsockopt` | `extern "C" fn setsockopt(sockfd: i32, level: i32, optname: i32, optval: CPtr<CVoid>, optlen: u32): i32` |
| `sockets.getsockopt` | `extern "C" fn getsockopt(sockfd: i32, level: i32, optname: i32, optval: CPtr<CVoid>, optlen: CPtr<u32>): i32` |
| `sockets.getsockname` | `extern "C" fn getsockname(sockfd: i32, addr: CPtr<sockaddr>, addrlen: CPtr<u32>): i32` |
| `sockets.getpeername` | `extern "C" fn getpeername(sockfd: i32, addr: CPtr<sockaddr>, addrlen: CPtr<u32>): i32` |
| `sockets.shutdown` | `extern "C" fn shutdown(sockfd: i32, how: i32): i32` |
| `sockets.getaddrinfo` | `extern "C" fn getaddrinfo(node: CPtr<CChar>, service: CPtr<CChar>, hints: CPtr<addrinfo>, res: CPtr<CPtr<addrinfo>>): i32` |
| `sockets.freeaddrinfo` | `extern "C" fn freeaddrinfo(res: CPtr<addrinfo>)` |
| `termios.TCSANOW` | `const TCSANOW: i32 = 0` |
| `termios.TCSADRAIN` | `const TCSADRAIN: i32 = 1` |
| `termios.TCSAFLUSH` | `const TCSAFLUSH: i32 = 2` |
| `termios.TCIFLUSH` | `const TCIFLUSH: i32 = 1` |
| `termios.TCOFLUSH` | `const TCOFLUSH: i32 = 2` |
| `termios.TCIOFLUSH` | `const TCIOFLUSH: i32 = 3` |
| `termios.ICRNL` | `const ICRNL: u32 = 256` |
| `termios.IXON` | `const IXON: u32 = 512` |
| `termios.OPOST` | `const OPOST: u32 = 1` |
| `termios.CS8` | `const CS8: u32 = 768` |
| `termios.ECHO` | `const ECHO: u32 = 8` |
| `termios.ICANON` | `const ICANON: u32 = 256` |
| `termios.ISIG` | `const ISIG: u32 = 128` |
| `termios.IEXTEN` | `const IEXTEN: u32 = 1024` |
| `termios.VMIN` | `const VMIN: i32 = 16` |
| `termios.VTIME` | `const VTIME: i32 = 17` |
| `termios.termios` | `struct termios : Copy repr(C)` |
| `termios.isatty` | `extern "C" fn isatty(fd: i32): i32` |
| `termios.tcgetattr` | `extern "C" fn tcgetattr(fd: i32, termios_p: CPtr<termios>): i32` |
| `termios.tcsetattr` | `extern "C" fn tcsetattr(fd: i32, optional_actions: i32, termios_p: CPtr<termios>): i32` |
| `termios.tcdrain` | `extern "C" fn tcdrain(fd: i32): i32` |
| `termios.tcflush` | `extern "C" fn tcflush(fd: i32, queue_selector: i32): i32` |
| `threads.CLOCK_REALTIME` | `const CLOCK_REALTIME: i32 = 0` |
| `threads.CLOCK_MONOTONIC` | `const CLOCK_MONOTONIC: i32 = 6` |
| `threads.CLOCK_MONOTONIC_RAW` | `const CLOCK_MONOTONIC_RAW: i32 = 4` |
| `threads.CLOCK_UPTIME_RAW` | `const CLOCK_UPTIME_RAW: i32 = 8` |
| `threads.pthread_t` | `type pthread_t = CPtr<CVoid>` |
| `threads.timespec` | `struct timespec : Copy repr(C)` |
| `threads.pthread_attr_t` | `struct pthread_attr_t : Copy repr(C)` |
| `threads.pthread_mutex_t` | `struct pthread_mutex_t : Copy repr(C)` |
| `threads.pthread_mutexattr_t` | `struct pthread_mutexattr_t : Copy repr(C)` |
| `threads.pthread_cond_t` | `struct pthread_cond_t : Copy repr(C)` |
| `threads.pthread_condattr_t` | `struct pthread_condattr_t : Copy repr(C)` |
| `threads.pthread_rwlock_t` | `struct pthread_rwlock_t : Copy repr(C)` |
| `threads.pthread_create` | `extern "C" fn pthread_create( thread: CPtr<pthread_t>, attr: CPtr<pthread_attr_t>, start_routine: CPtr<CVoid>, arg: CPtr<CVoid>, ): i32` |
| `threads.pthread_join` | `extern "C" fn pthread_join(thread: pthread_t, retval: CPtr<CPtr<CVoid>>): i32` |
| `threads.pthread_detach` | `extern "C" fn pthread_detach(thread: pthread_t): i32` |
| `threads.pthread_self` | `extern "C" fn pthread_self(): pthread_t` |
| `threads.pthread_equal` | `extern "C" fn pthread_equal(t1: pthread_t, t2: pthread_t): i32` |
| `threads.pthread_mutex_init` | `extern "C" fn pthread_mutex_init(mutex: CPtr<pthread_mutex_t>, attr: CPtr<pthread_mutexattr_t>): i32` |
| `threads.pthread_mutex_destroy` | `extern "C" fn pthread_mutex_destroy(mutex: CPtr<pthread_mutex_t>): i32` |
| `threads.pthread_mutex_lock` | `extern "C" fn pthread_mutex_lock(mutex: CPtr<pthread_mutex_t>): i32` |
| `threads.pthread_mutex_trylock` | `extern "C" fn pthread_mutex_trylock(mutex: CPtr<pthread_mutex_t>): i32` |
| `threads.pthread_mutex_unlock` | `extern "C" fn pthread_mutex_unlock(mutex: CPtr<pthread_mutex_t>): i32` |
| `threads.pthread_cond_init` | `extern "C" fn pthread_cond_init(cond: CPtr<pthread_cond_t>, attr: CPtr<pthread_condattr_t>): i32` |
| `threads.pthread_cond_destroy` | `extern "C" fn pthread_cond_destroy(cond: CPtr<pthread_cond_t>): i32` |
| `threads.pthread_cond_wait` | `extern "C" fn pthread_cond_wait(cond: CPtr<pthread_cond_t>, mutex: CPtr<pthread_mutex_t>): i32` |
| `threads.pthread_cond_signal` | `extern "C" fn pthread_cond_signal(cond: CPtr<pthread_cond_t>): i32` |
| `threads.pthread_cond_broadcast` | `extern "C" fn pthread_cond_broadcast(cond: CPtr<pthread_cond_t>): i32` |
| `threads.clock_gettime` | `extern "C" fn clock_gettime(clk_id: i32, tp: CPtr<timespec>): i32` |
| `threads.nanosleep` | `extern "C" fn nanosleep(req: CPtr<timespec>, rem: CPtr<timespec>): i32` |
| `threads.sched_yield` | `extern "C" fn sched_yield(): i32` |
