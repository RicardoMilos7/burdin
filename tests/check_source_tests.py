#!/usr/bin/env python3
"""Runs the `test` items written in the sources of the standard library and the official packages (issues #940, #941).

Needs a built driver (BURDIN selects it, like tests/run_tests.py).
Usage: tests/check_source_tests.py [--release] [--list] [name ...]

A library's tests live next to the code they test: the tests of `List` are `test` items in `std/src/list.bd`, and the
tests of the `crypto` package are in `packages/crypto/src/` (tests/README.md, "Tests in the sources"). This script
copies `std/` and each `packages/<name>/` into a temporary directory, so a build never writes into the repository,
and runs `burdin test` on each copy with `--skip "(line "`: the doc tests are `<owner> (line N)` and are checked by
tests/check_std_docs.py and the package scripts instead. A library with no `test` item is skipped.

It fails when any test fails, when a library's tests do not build, or when the report names fewer tests than the
sources declare (a test that is not discovered). `name` limits the run to `std` or the named packages; `--release`
builds the tests with optimizations, as CI does in a second run; `--list` prints each library's test count only.
"""

import os
import re
import shutil
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import harness

TEST_ITEM = re.compile(r"^test \"", re.M)
SUMMARY = re.compile(r"test result: ([0-9]+) passed, ([0-9]+) failed(?:, ([0-9]+) ignored)?")
DOC_TEST_SKIP = "(line "


def libraries():
    """Every library whose sources may hold tests: `std`, then the official packages in name order."""
    found = [("std", harness.ROOT / "std")]
    for manifest in sorted((harness.ROOT / "packages").glob("*/burdin.toml")):
        found.append((manifest.parent.name, manifest.parent))
    return found


def declared_tests(directory: Path) -> int:
    return sum(len(TEST_ITEM.findall(harness.read_text(path))) for path in sorted((directory / "src").rglob("*.bd")))


def run_library(burdin: str, name: str, directory: Path, release: bool):
    """Runs one library's tests in a copy; returns (problem or None, summary text)."""
    expected = declared_tests(directory)
    with harness.temporary_dir(f"burdin-source-tests-{name}-") as work:
        copy = work / name
        shutil.copytree(directory, copy, ignore=shutil.ignore_patterns("target"))
        command = [burdin, "test", str(copy), "--skip", DOC_TEST_SKIP]
        if release:
            command.append("--release")
        env = dict(os.environ)
        env["BURDIN_HOME"] = str(work / ".burdin-home")
        # A package that uses another official package finds it in this repository, not an installed compiler.
        env["BURDIN_PACKAGES"] = str(harness.ROOT / "packages")
        proc = harness.run(command, cwd=work, env=env, merge=True, timeout=1800)
        output = harness.text(proc.stdout)
    match = None
    for found in SUMMARY.finditer(output):
        match = found
    if match is None:
        return f"{name}: no test summary (status {proc.returncode})\n{output[-4000:]}", ""
    passed, failed, ignored = (int(group or 0) for group in match.groups())
    summary = f"{name}: {passed} passed, {failed} failed, {ignored} ignored"
    if failed or proc.returncode != 0:
        return f"{summary}\n{output[-8000:]}", summary
    if passed + ignored != expected:
        return f"{name}: the sources declare {expected} tests, but the run reports {passed + ignored}", summary
    return None, summary


def main(argv) -> int:
    release = "--release" in argv
    list_only = "--list" in argv
    names = [arg for arg in argv if not arg.startswith("--")]
    selected = [(name, path) for name, path in libraries() if not names or name in names]
    unknown = sorted(set(names) - {name for name, _ in selected})
    if unknown:
        print(f"unknown library: {', '.join(unknown)}", file=sys.stderr)
        return 2
    with_tests = [(name, path) for name, path in selected if declared_tests(path) > 0]
    if list_only:
        for name, path in selected:
            print(f"{name}: {declared_tests(path)} tests")
        return 0

    burdin = harness.require_burdin()
    profile = "release" if release else "debug"
    with ThreadPoolExecutor(max_workers=2) as pool:
        results = list(pool.map(lambda item: run_library(burdin, item[0], item[1], release), with_tests))
    problems = []
    for problem, summary in results:
        if summary:
            print(summary)
        if problem:
            problems.append(problem)
    tested = {name for name, _ in with_tests}
    skipped = [name for name, _ in selected if name not in tested]
    if skipped:
        print(f"no tests yet: {', '.join(skipped)}")
    if problems:
        return harness.report_problems(problems)
    total = sum(declared_tests(path) for _, path in with_tests)
    print(f"Ran the source tests of {len(with_tests)} libraries ({total} tests, {profile})")
    return 0


if __name__ == "__main__":
    sys.stdout.reconfigure(newline="\n")
    sys.exit(main(sys.argv[1:]))
