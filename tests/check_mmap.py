#!/usr/bin/env python3
"""Checks the `mmap` official package (stage 3, issue #594; spec/mmap.md).

Runs:
  * `burdin test packages/mmap` (debug and --release): the package's `test` items and doc tests.
  * A conformance driver built with an implicit `use mmap` (pinned as official in `burdin.lock`) that:
      - maps the tests/mmap/sample.bin fixture and reports its FNV-1a hash, checked against Python (MM1);
      - rewrites a copy of the fixture through `MmapMut`, checked by reading the file back (MM2);
      - truncates a mapped file: SIGBUS on Linux, `panic: invalid memory access` on macOS, a refused truncation
        on Windows (MM5).
  * The compile-fail fixtures in tests/mmap: a view of a map cannot outlive the map, and the map cannot be dropped or
    written while a view is live (MM3).
"""

from __future__ import annotations

import shutil
import signal
import subprocess
import sys
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGE = ROOT / "packages" / "mmap"
FIXTURES = harness.TESTS / "mmap"

problems: list[str] = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use mmap.{Mmap, MmapMut}

/// FNV-1a, 64 bits.
fn fnv1a(bytes: [u8]): u64 {
    let mut hash: u64 = 14695981039346656037
    for b in bytes {
        hash = hash ^ (b as u64)
        hash = hash.wrapping_mul(1099511628211)
    }
    hash
}

fn main() {
    let args = env.args()
    let mode = args[1].as_str()
    if mode == "map" {
        let map = Mmap.open(args[2].as_str()).unwrap()
        println("len {}", map.len())
        println("fnv {}", fnv1a(map.as_slice()))
        println("ok map")
    } else if mode == "mapmut" {
        let mut map = MmapMut.open(args[2].as_str()).unwrap()
        let mut i: usize = 0
        while i < map.len() {
            map[i] = map[i] ^ 90
            i = i + 1
        }
        map.flush().unwrap()
        println("ok mapmut")
    } else if mode == "truncate" {
        let map = Mmap.open(args[2].as_str()).unwrap()
        println("mapped {}", map.len())
        io.stdout().flush().unwrap()
        let mut options = fs.OpenOptions.new()
        options.write(true)
        let mut handle = options.open(args[2].as_str()).unwrap()
        match handle.set_len(0) {
            Result.Ok(()) => {
                println("truncated")
                io.stdout().flush().unwrap()
                // The pages past the new end are gone: this read faults (MM5).
                println("read {}", map[map.len() - 1])
            }
            Result.Err(e) => println("refused {:?}", e.kind()),
        }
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


def fnv1a(data: bytes) -> int:
    value = 14695981039346656037
    for b in data:
        value ^= b
        value = (value * 1099511628211) & 0xFFFFFFFFFFFFFFFF
    return value


def field(output: str, name: str) -> str:
    for line in output.splitlines():
        if line.startswith(name + " "):
            return line[len(name) + 1 :].strip()
    return ""


def new_package(work: Path, name: str, source: str) -> Path:
    pkg = work / name
    (pkg / "src").mkdir(parents=True)
    (pkg / "burdin.toml").write_text(
        f'[package]\nname = "{name}"\nversion = "0.1.0"\nedition = "2027"\n', encoding="utf-8"
    )
    (pkg / "src" / "main.bd").write_text(source, encoding="utf-8")
    return pkg


def check_truncation(binary: Path, work: Path) -> None:
    target = work / "truncate.bin"
    shutil.copyfile(FIXTURES / "sample.bin", target)
    res = run([binary, "truncate", target])
    check("mapped 20000" in res.stdout, f"truncate: the file was not mapped: {res.stdout!r} {res.stderr!r}")
    if harness.PLATFORM == "windows":
        # MM5: Windows refuses to shrink a file with a mapped view (ERROR_USER_MAPPED_FILE).
        check(
            res.returncode == 0 and "refused" in res.stdout and "truncated" not in res.stdout,
            f"truncate on Windows: expected the truncation to be refused: {res.stdout!r} {res.stderr!r}",
        )
        check(target.stat().st_size == 20000, "truncate on Windows: the mapped file changed length")
    else:
        # MM5: the read past the new end faults and ends the process; nothing is read.
        check("truncated" in res.stdout, f"truncate: the file was not truncated: {res.stdout!r} {res.stderr!r}")
        check("read " not in res.stdout, f"truncate: a byte past the new end was read: {res.stdout!r}")
        if harness.PLATFORM == "macos":
            # The runtime's fault handler takes SIGBUS on macOS and reports it as a panic.
            check(
                res.returncode == 134 and "panic: invalid memory access" in res.stderr,
                f"truncate on macOS: expected `panic: invalid memory access` and status 134, got "
                f"{res.returncode}: {res.stdout!r} {res.stderr!r}",
            )
        else:
            check(
                res.returncode == -signal.SIGBUS,
                f"truncate: expected SIGBUS, got exit status {res.returncode}: {res.stdout!r} {res.stderr!r}",
            )

def check_compile_fail(driver: str, work: Path) -> None:
    for fixture in sorted(FIXTURES.glob("*.bd")):
        source = fixture.read_text(encoding="utf-8")
        first = source.splitlines()[0]
        check(first.startswith("// expect: E"), f"{fixture.name}: the first line must be `// expect: <code>`")
        code = first.split(":", 1)[1].strip()
        pkg = new_package(work, f"cf_{fixture.stem}", source)
        res = run([driver, "check", pkg])
        check(
            res.returncode != 0 and f"error[{code}]" in res.stderr,
            f"{fixture.name}: expected error {code}, got exit {res.returncode}:\n{res.stderr}",
        )


def main() -> int:
    driver = harness.require_burdin()

    # 1. The package's tests and doc tests, debug and release.
    for flags in ([], ["--release"]):
        label = "release" if flags else "debug"
        res = run([driver, "test", PACKAGE, *flags])
        check(res.returncode == 0, f"burdin test packages/mmap ({label}) failed:\n{res.stdout}\n{res.stderr}")

    with harness.temporary_dir("burdin-mmap-check-") as td:
        work = Path(td)
        pkg = new_package(work, "mmap_check", PROGRAM)
        binary = work / ("mmap_check_bin.exe" if harness.PLATFORM == "windows" else "mmap_check_bin")
        build = run([driver, "build", pkg, "-o", binary])
        check(build.returncode == 0, f"the conformance driver failed to build:\n{build.stdout}\n{build.stderr}")
        if build.returncode == 0:
            lock = (pkg / "burdin.lock").read_text(encoding="utf-8") if (pkg / "burdin.lock").exists() else ""
            check(
                'name = "mmap"' in lock and 'source = "official"' in lock,
                f"burdin.lock does not pin `mmap` as official:\n{lock}",
            )

            # MM1: the map's bytes are the file's bytes.
            sample = (FIXTURES / "sample.bin").read_bytes()
            res = run([binary, "map", FIXTURES / "sample.bin"])
            check(res.returncode == 0 and "ok map" in res.stdout, f"map: {res.stdout!r} {res.stderr!r}")
            check(field(res.stdout, "len") == str(len(sample)), f"map: wrong length {field(res.stdout, 'len')}")
            check(field(res.stdout, "fnv") == str(fnv1a(sample)), f"map: wrong FNV-1a {field(res.stdout, 'fnv')}")

            # MM2: writes through a shared writable map reach the file.
            copy = work / "mapmut.bin"
            shutil.copyfile(FIXTURES / "sample.bin", copy)
            res = run([binary, "mapmut", copy])
            check(res.returncode == 0 and "ok mapmut" in res.stdout, f"mapmut: {res.stdout!r} {res.stderr!r}")
            check(copy.read_bytes() == bytes(b ^ 0x5A for b in sample), "mapmut: the file does not hold the XORed bytes")

            check_truncation(binary, work)

        check_compile_fail(driver, work)

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        print(f"check_mmap: {len(problems)}/{checks} checks failed", file=sys.stderr)
        return 1
    print(f"check_mmap: {checks}/{checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
