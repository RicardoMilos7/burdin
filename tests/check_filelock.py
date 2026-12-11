#!/usr/bin/env python3
"""Checks the `filelock` official package (stage 3, issue #594; spec/filelock.md).

Runs:
  * `burdin test packages/filelock` (debug and --release): the package's `test` items and doc tests.
  * A conformance driver built with an implicit `use filelock` (pinned as official in `burdin.lock`), run as three
    processes: one holds an exclusive lock, a second's `try_lock` finds it busy in both modes, and a third's `lock`
    waits until the holder releases it (FL1-FL3).
"""

from __future__ import annotations

import subprocess
import sys
import time
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGE = ROOT / "packages" / "filelock"

problems: list[str] = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use filelock.{FileLock, LockMode}

fn main() {
    let args = env.args()
    let mode = args[1].as_str()
    if mode == "hold" {
        let lock = FileLock.lock(args[2].as_str(), LockMode.Exclusive).unwrap()
        println("locked")
        io.stdout().flush().unwrap()
        let _ = io.stdin().read_line()
        lock.unlock().unwrap()
        println("ok hold")
    } else if mode == "try" {
        let wanted = if args[3].as_str() == "shared" { LockMode.Shared } else { LockMode.Exclusive }
        match FileLock.try_lock(args[2].as_str(), wanted).unwrap() {
            Option.Some(_) => println("acquired"),
            Option.None => println("busy"),
        }
    } else if mode == "wait" {
        let lock = FileLock.lock(args[2].as_str(), LockMode.Exclusive).unwrap()
        println("acquired {:?}", lock.mode())
    }
}
"""


def run(args: list, cwd: Path | None = None, timeout: int = 1800) -> subprocess.CompletedProcess:
    return subprocess.run(
        [str(a) for a in args],
        cwd=str(cwd) if cwd else str(ROOT),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
        timeout=timeout,
    )


def check_locks(binary: Path, work: Path) -> None:
    lock_path = work / "shared.lock"
    holder = subprocess.Popen(
        [str(binary), "hold", str(lock_path)],
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        encoding="utf-8",
    )
    waiter = None
    try:
        first = holder.stdout.readline().strip()
        check(first == "locked", f"the holder did not report its lock: {first!r}")
        for wanted in ("shared", "exclusive"):
            tried = run([binary, "try", lock_path, wanted])
            check(
                tried.returncode == 0 and tried.stdout.strip() == "busy",
                f"try_lock ({wanted}) while another process holds the lock: {tried.stdout!r} {tried.stderr!r}",
            )
        waiter = subprocess.Popen(
            [str(binary), "wait", str(lock_path)],
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            encoding="utf-8",
        )
        time.sleep(0.5)
        check(waiter.poll() is None, "FileLock.lock returned while another process held the lock")
        holder.stdin.write("\n")
        holder.stdin.flush()
        out, err = holder.communicate(timeout=60)
        check(holder.returncode == 0 and "ok hold" in out, f"the holder failed: {out!r} {err!r}")
        out, err = waiter.communicate(timeout=60)
        check(
            waiter.returncode == 0 and out.strip() == "acquired Exclusive",
            f"the waiter did not get the lock after the holder released it: {out!r} {err!r}",
        )
        tried = run([binary, "try", lock_path, "exclusive"])
        check(tried.stdout.strip() == "acquired", f"try_lock after every holder exited: {tried.stdout!r}")
    finally:
        for proc in (holder, waiter):
            if proc is not None and proc.poll() is None:
                proc.kill()
                proc.wait()


def main() -> int:
    driver = harness.require_burdin()

    # 1. The package's tests and doc tests, debug and release.
    for flags in ([], ["--release"]):
        label = "release" if flags else "debug"
        res = run([driver, "test", PACKAGE, *flags])
        check(res.returncode == 0, f"burdin test packages/filelock ({label}) failed:\n{res.stdout}\n{res.stderr}")

    with harness.temporary_dir("burdin-filelock-check-") as td:
        work = Path(td)
        pkg = work / "filelock_check"
        (pkg / "src").mkdir(parents=True)
        (pkg / "burdin.toml").write_text(
            '[package]\nname = "filelock_check"\nversion = "0.1.0"\nedition = "2027"\n', encoding="utf-8"
        )
        (pkg / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")
        binary = work / ("filelock_check_bin.exe" if harness.PLATFORM == "windows" else "filelock_check_bin")
        build = run([driver, "build", pkg, "-o", binary])
        check(build.returncode == 0, f"the conformance driver failed to build:\n{build.stdout}\n{build.stderr}")
        if build.returncode == 0:
            lock = (pkg / "burdin.lock").read_text(encoding="utf-8") if (pkg / "burdin.lock").exists() else ""
            check(
                'name = "filelock"' in lock and 'source = "official"' in lock,
                f"burdin.lock does not pin `filelock` as official:\n{lock}",
            )
            check_locks(binary, work)

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        print(f"check_filelock: {len(problems)}/{checks} checks failed", file=sys.stderr)
        return 1
    print(f"check_filelock: {checks}/{checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
