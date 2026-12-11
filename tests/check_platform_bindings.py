#!/usr/bin/env python3
"""Checks the `linux`, `macos`, and `windows` official platform binding packages (stage 3, issue #599).

Runs:
  * `burdin test` (debug and --release) on `packages/linux`, `packages/macos`, `packages/windows`
  * C-compiler layout verification on the host OS against the real system headers
  * Implicit `use linux` / `use macos` / `use windows` resolution and `burdin.lock` official pinning
"""

import os
import platform
import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


burdin = harness.require_burdin(
    2, "error: compiler driver not found. Build it first or set BURDIN=/path/to/burdin"
)

env = os.environ.copy()
env["BURDIN_PACKAGES"] = str(PACKAGES)

# 1. Run `burdin test` in debug and --release for all three packages.
for pkg in ("linux", "macos", "windows"):
    pkg_dir = PACKAGES / pkg
    check((pkg_dir / "burdin.toml").is_file(), f"missing packages/{pkg}/burdin.toml")
    check((pkg_dir / "README.md").is_file(), f"missing packages/{pkg}/README.md")
    for profile in ("debug", "release"):
        cmd = [burdin, "test", str(pkg_dir)]
        if profile == "release":
            cmd.append("--release")
        r = subprocess.run(cmd, env=env, capture_output=True, text=True)
        check(
            r.returncode == 0,
            f"burdin test packages/{pkg} ({profile}) failed:\n{r.stdout}\n{r.stderr}",
        )

# 2. Verify host OS C ABI struct sizes against the real system C compiler.
LINUX_C_CHECK = r"""
#include <stdio.h>
#include <stddef.h>
#include <stdint.h>
#include <poll.h>
#include <sys/inotify.h>
#include <sys/uio.h>
#include <sys/socket.h>
#include <netinet/in.h>
#include <sys/un.h>
#include <netdb.h>
#include <signal.h>
#include <time.h>
#include <pthread.h>

#define CHECK(expr) if (!(expr)) { fprintf(stderr, "FAIL: %s\n", #expr); return 1; }

int main(void) {
    CHECK(sizeof(struct pollfd) == 8);
    CHECK(_Alignof(struct pollfd) == 4);
    CHECK(sizeof(struct inotify_event) == 16);
    CHECK(_Alignof(struct inotify_event) == 4);
    CHECK(sizeof(struct iovec) == 16);
    CHECK(_Alignof(struct iovec) == 8);
    CHECK(sizeof(struct sockaddr) == 16);
    CHECK(sizeof(struct sockaddr_in) == 16);
    CHECK(sizeof(struct sockaddr_in6) == 28);
    CHECK(sizeof(struct sockaddr_un) == 110);
    CHECK(sizeof(struct sockaddr_storage) == 128);
    CHECK(sizeof(struct addrinfo) == 48);
    CHECK(sizeof(sigset_t) == 128);
    CHECK(sizeof(struct sigaction) == 152);
    CHECK(sizeof(struct timespec) == 16);
    CHECK(sizeof(pthread_mutex_t) == 40);
    CHECK(sizeof(pthread_cond_t) == 48);
    return 0;
}
"""

MACOS_C_CHECK = r"""
#include <stdio.h>
#include <stddef.h>
#include <stdint.h>
#include <poll.h>
#include <sys/event.h>
#include <sys/uio.h>
#include <sys/socket.h>
#include <netinet/in.h>
#include <sys/un.h>
#include <netdb.h>
#include <signal.h>
#include <time.h>
#include <pthread.h>

#define CHECK(expr) if (!(expr)) { fprintf(stderr, "FAIL: %s\n", #expr); return 1; }

int main(void) {
    CHECK(sizeof(struct pollfd) == 8);
    CHECK(sizeof(struct kevent) == 32);
    CHECK(sizeof(struct iovec) == 16);
    CHECK(sizeof(struct sockaddr) == 16);
    CHECK(sizeof(struct sockaddr_in) == 16);
    CHECK(sizeof(struct sockaddr_in6) == 28);
    CHECK(sizeof(struct sockaddr_un) == 106);
    CHECK(sizeof(struct sockaddr_storage) == 128);
    CHECK(sizeof(struct addrinfo) == 48);
    CHECK(sizeof(struct sigaction) == 16);
    CHECK(sizeof(struct timespec) == 16);
    CHECK(sizeof(pthread_mutex_t) == 64);
    CHECK(sizeof(pthread_cond_t) == 48);
    return 0;
}
"""

host_sys = platform.system()
if host_sys in ("Linux", "Darwin"):
    c_src = LINUX_C_CHECK if host_sys == "Linux" else MACOS_C_CHECK
    with tempfile.TemporaryDirectory() as tmp:
        c_file = Path(tmp) / "layout_check.c"
        exe_file = Path(tmp) / "layout_check"
        c_file.write_text(c_src)
        cc = subprocess.run(["cc", str(c_file), "-o", str(exe_file)], capture_output=True, text=True)
        check(cc.returncode == 0, f"C layout check compile failed:\n{cc.stderr}")
        if cc.returncode == 0:
            run_c = subprocess.run([str(exe_file)], capture_output=True, text=True)
            check(run_c.returncode == 0, f"C layout check failed:\n{run_c.stderr}")

# 3. Verify implicit official-package resolution and lockfile pinning for all three packages.
with tempfile.TemporaryDirectory() as tmp:
    for pkg, check_expr in (
        ("linux", "use linux.files.O_RDONLY\nfn main() { assert(O_RDONLY == 0) }\n"),
        ("macos", "use macos.files.AT_FDCWD\nfn main() { assert(AT_FDCWD == -2) }\n"),
        ("windows", "use windows.fs.OPEN_EXISTING\nfn main() { assert(OPEN_EXISTING == 3) }\n"),
    ):
        proj = Path(tmp) / f"use_{pkg}"
        (proj / "src").mkdir(parents=True)
        (proj / "burdin.toml").write_text(f'[package]\nname = "use_{pkg}"\nversion = "0.1.0"\nedition = "2027"\n')
        (proj / "src" / "main.bd").write_text(check_expr)
        r = subprocess.run([burdin, "run", str(proj)], env=env, capture_output=True, text=True)
        check(r.returncode == 0, f"implicit `use {pkg}` failed:\n{r.stdout}\n{r.stderr}")
        lock = proj / "burdin.lock"
        check(
            lock.is_file() and 'source = "official"' in lock.read_text(),
            f"burdin.lock did not pin official package `{pkg}`",
        )

if problems:
    for p in problems:
        print(f"FAIL: {p}", file=sys.stderr)
    sys.exit(1)

print(f"platform bindings checks passed ({checks} checks)")
