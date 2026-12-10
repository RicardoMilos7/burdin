#!/usr/bin/env python3
"""Checks the `collections` official package (stage 3, issue #577).

Runs:
  * `burdin test packages/collections` (debug and --release)
  * Every runnable example in `packages/collections/examples/*.bd`
  * Implicit `use collections` resolution and `burdin.lock` pinning with
    `source = "official"` in a fresh consumer package.
"""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
EXAMPLES = PACKAGES / "collections" / "examples"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


def run(args, env=None, cwd=None) -> subprocess.CompletedProcess:
    return subprocess.run(
        args,
        cwd=cwd or ROOT,
        env=env,
        capture_output=True,
        text=True,
    )


def main() -> int:
    burdin = harness.require_burdin()
    env = dict(os.environ)
    env["BURDIN_PACKAGES"] = str(PACKAGES)

    # 1. Unit and property tests in debug and release.
    for extra in ([], ["--release"]):
        label = "release" if extra else "debug"
        res = run([str(burdin), "test", *extra, str(PACKAGES / "collections")], env=env)
        check(
            res.returncode == 0,
            f"burdin test packages/collections ({label}) failed:\n{res.stdout}\n{res.stderr}",
        )

    # 2. All runnable examples.
    expected_examples = [
        "arena_interner.bd",
        "bitset.bd",
        "btree.bd",
        "cache.bd",
        "index_map.bd",
        "ring_buffer.bd",
        "slot_map.bd",
        "small_list.bd",
    ]
    for name in expected_examples:
        path = EXAMPLES / name
        check(path.is_file(), f"missing example {path}")
        if path.is_file():
            res = run([str(burdin), "run", str(path)], env=env)
            check(
                res.returncode == 0,
                f"example {name} failed:\n{res.stdout}\n{res.stderr}",
            )

    # 3. Consumer package with implicit `use collections` + `burdin.lock` pin.
    with tempfile.TemporaryDirectory(prefix="burdin_collections_") as tmp:
        pkg_dir = Path(tmp) / "app"
        src_dir = pkg_dir / "src"
        src_dir.mkdir(parents=True)
        (pkg_dir / "burdin.toml").write_text(
            '[package]\nname = "app"\nversion = "0.1.0"\nedition = "2027"\n',
            encoding="utf-8",
        )
        (src_dir / "main.bd").write_text(
            "use collections.{BTreeMap, BitSet, IndexMap, LruCache, RingBuffer, SlotMap, SmallList, StringInterner}\n"
            "\n"
            "fn main() {\n"
            "    let mut m = BTreeMap<i32, i32>.new()\n"
            "    let _ = m.insert(2, 20)\n"
            "    let _ = m.insert(1, 10)\n"
            '    println("ok {}", *m.first_key().unwrap())\n'
            "}\n",
            encoding="utf-8",
        )
        res = run([str(burdin), "run", str(pkg_dir)], env=env, cwd=pkg_dir)
        check(
            res.returncode == 0 and res.stdout.strip() == "ok 1",
            f"consumer package failed:\n{res.stdout}\n{res.stderr}",
        )
        lockfile = pkg_dir / "burdin.lock"
        check(lockfile.is_file(), "consumer package did not write burdin.lock")
        if lockfile.is_file():
            lock_text = lockfile.read_text(encoding="utf-8")
            check(
                'name = "collections"' in lock_text and 'source = "official"' in lock_text,
                f"burdin.lock missing official collections pin:\n{lock_text}",
            )

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        print(f"check_collections: {len(problems)}/{checks} failed", file=sys.stderr)
        return 1
    print(f"check_collections: {checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
