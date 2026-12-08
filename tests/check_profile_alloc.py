#!/usr/bin/env python3
"""Check `burdin run --profile-alloc` and `--profile-alloc-flamegraph` (issue #633)."""

from __future__ import annotations

import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def find_driver() -> Path:
    exe = "burdin.exe" if os.name == "nt" else "burdin"
    for profile in ("debug", "release"):
        candidate = ROOT / "target" / profile / exe
        if candidate.is_file():
            return candidate
    raise SystemExit("burdin driver not found; run `cargo build -p burdin_driver` first")


def run_driver(driver: Path, args: list[str]) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [str(driver), *args],
        cwd=ROOT,
        text=True,
        capture_output=True,
        check=False,
    )


def main() -> int:
    driver = find_driver()
    fixture = "tests/profile_alloc/known_sites.bd"
    golden_txt = (ROOT / "tests/profile_alloc/known_sites.golden.txt").read_text(encoding="utf-8")
    golden_folded = (ROOT / "tests/profile_alloc/known_sites.golden.folded").read_text(encoding="utf-8")

    # 1. Text report matches golden output.
    res = run_driver(driver, ["run", "--profile-alloc", fixture])
    if res.returncode != 0:
        print(f"FAIL: burdin run --profile-alloc exited with {res.returncode}\n{res.stderr}", file=sys.stderr)
        return 1
    if res.stdout.replace("\r\n", "\n") != "ok\n":
        print(f"FAIL: unexpected stdout: {res.stdout!r}", file=sys.stderr)
        return 1
    actual_txt = res.stderr.replace("\r\n", "\n")
    if actual_txt != golden_txt:
        print("FAIL: text report mismatch\n--- expected ---\n" + golden_txt + "\n--- actual ---\n" + actual_txt, file=sys.stderr)
        return 1

    # 2. Folded flamegraph output matches golden output.
    with tempfile.TemporaryDirectory() as tmp:
        folded_path = Path(tmp) / "alloc.folded"
        res2 = run_driver(driver, ["run", "--profile-alloc-flamegraph", str(folded_path), fixture])
        if res2.returncode != 0:
            print(f"FAIL: --profile-alloc-flamegraph exited with {res2.returncode}\n{res2.stderr}", file=sys.stderr)
            return 1
        actual_folded = folded_path.read_text(encoding="utf-8").replace("\r\n", "\n")
        if actual_folded != golden_folded:
            print(
                "FAIL: folded flamegraph mismatch\n--- expected ---\n"
                + golden_folded
                + "\n--- actual ---\n"
                + actual_folded,
                file=sys.stderr,
            )
            return 1

    # 3. Reject --profile-alloc on `burdin build`.
    res3 = run_driver(driver, ["build", "--profile-alloc", fixture])
    if res3.returncode == 0:
        print("FAIL: `burdin build --profile-alloc` should fail", file=sys.stderr)
        return 1

    print("check_profile_alloc: all checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
