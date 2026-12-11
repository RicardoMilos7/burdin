#!/usr/bin/env python3
"""Checks the `tempfile` official package (stage 3, issue #594; spec/tempfile.md).

Runs:
  * `burdin test packages/tempfile` (debug and --release): the package's `test` items and doc tests.
  * A conformance driver built with an implicit `use tempfile` (pinned as official in `burdin.lock`) that:
      - writes the tests/tempfile/sample.txt fixture through a `TempFile` and persists it, byte-for-byte (TMP5);
      - leaves a kept temporary file and directory whose permissions are owner-only on Linux and macOS (TMP2, TMP3);
      - removes temporary files and directories on drop (TMP4).
"""

from __future__ import annotations

import stat
import subprocess
import sys
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGE = ROOT / "packages" / "tempfile"
FIXTURES = harness.TESTS / "tempfile"

problems: list[str] = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use tempfile.{TempDir, TempFile, TempOptions}

fn main() {
    let args = env.args()
    let mode = args[1].as_str()
    if mode == "persist" {
        // persist <dir> <fixture> <target>
        let data = fs.read(args[3].as_str()).unwrap()
        let mut file = TempFile.new_in(args[2].as_str()).unwrap()
        let temp_path = file.path().to_string()
        file.write(data.as_slice()).unwrap()
        file.sync_all().unwrap()
        file.persist(args[4].as_str()).unwrap()
        println("temp {temp_path}")
        println("ok persist")
    } else if mode == "keep" {
        // keep <dir>: a kept file and a kept directory, for the permission checks.
        let mut options = TempOptions.new()
        options.prefix("kept-")
        let file = options.file_in(args[2].as_str()).unwrap()
        println("file {}", file.keep())
        let dir = options.dir_in(args[2].as_str()).unwrap()
        println("dir {}", dir.keep())
        println("ok keep")
    } else if mode == "drop" {
        // drop <dir>: everything made here is gone when `main` returns.
        let dir = TempDir.new_in(args[2].as_str()).unwrap()
        fs.write(dir.join("inner.txt").as_str(), "inner".as_bytes()).unwrap()
        let mut file = TempFile.new_in(args[2].as_str()).unwrap()
        file.write("temporary".as_bytes()).unwrap()
        println("dir {}", dir.path())
        println("file {}", file.path())
        println("ok drop")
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


def field(output: str, name: str) -> str:
    for line in output.splitlines():
        if line.startswith(name + " "):
            return line[len(name) + 1 :].strip()
    return ""


def main() -> int:
    driver = harness.require_burdin()

    # 1. The package's tests and doc tests, debug and release.
    for flags in ([], ["--release"]):
        label = "release" if flags else "debug"
        res = run([driver, "test", PACKAGE, *flags])
        check(res.returncode == 0, f"burdin test packages/tempfile ({label}) failed:\n{res.stdout}\n{res.stderr}")

    with harness.temporary_dir("burdin-tempfile-check-") as td:
        work = Path(td)
        pkg = work / "tempfile_check"
        (pkg / "src").mkdir(parents=True)
        (pkg / "burdin.toml").write_text(
            '[package]\nname = "tempfile_check"\nversion = "0.1.0"\nedition = "2027"\n', encoding="utf-8"
        )
        (pkg / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")
        binary = work / ("tempfile_check_bin.exe" if harness.PLATFORM == "windows" else "tempfile_check_bin")
        build = run([driver, "build", pkg, "-o", binary])
        check(build.returncode == 0, f"the conformance driver failed to build:\n{build.stdout}\n{build.stderr}")
        if build.returncode == 0:
            lock = (pkg / "burdin.lock").read_text(encoding="utf-8") if (pkg / "burdin.lock").exists() else ""
            check(
                'name = "tempfile"' in lock and 'source = "official"' in lock,
                f"burdin.lock does not pin `tempfile` as official:\n{lock}",
            )

            # TMP5: a persisted temporary file has exactly the bytes written, under the new name only.
            target = work / "persisted.txt"
            res = run([binary, "persist", work, FIXTURES / "sample.txt", target])
            check(res.returncode == 0 and "ok persist" in res.stdout, f"persist: {res.stdout!r} {res.stderr!r}")
            check(
                target.is_file() and target.read_bytes() == (FIXTURES / "sample.txt").read_bytes(),
                "persist: the target does not hold the fixture's bytes",
            )
            temp_path = field(res.stdout, "temp")
            check(temp_path != "" and not Path(temp_path).exists(), f"persist: the temporary name remains: {temp_path}")

            # TMP2, TMP3: owner-only permissions on Linux and macOS.
            res = run([binary, "keep", work])
            check(res.returncode == 0 and "ok keep" in res.stdout, f"keep: {res.stdout!r} {res.stderr!r}")
            kept_file = Path(field(res.stdout, "file"))
            kept_dir = Path(field(res.stdout, "dir"))
            check(kept_file.is_file() and kept_file.name.startswith("kept-"), f"keep: no kept file at {kept_file}")
            check(kept_dir.is_dir() and kept_dir.name.startswith("kept-"), f"keep: no kept directory at {kept_dir}")
            if harness.PLATFORM != "windows" and kept_file.is_file() and kept_dir.is_dir():
                file_mode = stat.S_IMODE(kept_file.stat().st_mode)
                dir_mode = stat.S_IMODE(kept_dir.stat().st_mode)
                check(file_mode == 0o600, f"a temporary file's mode is {oct(file_mode)}, not 0o600")
                check(dir_mode == 0o700, f"a temporary directory's mode is {oct(dir_mode)}, not 0o700")

            # TMP4: removal on drop.
            res = run([binary, "drop", work])
            check(res.returncode == 0 and "ok drop" in res.stdout, f"drop: {res.stdout!r} {res.stderr!r}")
            for name in ("dir", "file"):
                path = field(res.stdout, name)
                check(path != "" and not Path(path).exists(), f"drop: the temporary {name} remains: {path}")

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        print(f"check_tempfile: {len(problems)}/{checks} checks failed", file=sys.stderr)
        return 1
    print(f"check_tempfile: {checks}/{checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
