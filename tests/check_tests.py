#!/usr/bin/env python3
"""Validates the structure of the conformance tests (directives and error codes).

It does not compile anything. Usage: tests/check_tests.py

This replaces the former check-tests.sh and check-tests.ps1 pair: one implementation for every platform.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

KIND_WORDS = (
    "run",
    "run-abort",
    "compile-fail",
    "test-compile-fail",
    "burdin-test",
    "bench-compile-fail",
    "burdin-bench",
    "undecided",
)
EXCEPTIONS_HEADING = "### Codes without a compile-fail test"
BURDIN_TEST_REGEX = re.compile(r"^burdin-test passed=[0-9]+ failed=[0-9]+( ignored=[0-9]+)?$")
MARKER_REGEX = re.compile(rb"//~ (E[0-9]{4})")
SUGGESTIONS_HEADING = "### Codes with suggestions"
SUGGEST_REGEX = re.compile(r"^suggest: (E[0-9]{4}) (machine-applicable|maybe-incorrect|has-placeholders|unspecified): .+$")
FIXED_ERROR_REGEX = re.compile(r"^fixed-error: E[0-9]{4}$")
BURDIN_TEST_COUNTS_REGEX = re.compile(r"^burdin-test passed=([0-9]+) failed=([0-9]+)(?: ignored=([0-9]+))?$")
TEST_ITEM_REGEX = re.compile(rb"^\s*test \"")
# A converted folder holds a unit package, `<folder>/unit`, with its run-and-compare programs as `test` items
# (issue #1145), and README.md's "Unit packages" table lists it with `all`. A `run` or `run-abort` program left in it
# must say why it stays a program: `keep-run: reason`, or a directive a `test` item cannot express (standard input,
# arguments, the exit status).
UNIT_PACKAGE = "unit"
UNIT_HEADING = "## Unit packages"
UNIT_ROW_REGEX = re.compile(r"^\| `([A-Za-z0-9_]+)` \| `([A-Za-z0-9_]+)/unit` \| (all|new tests) \|$")
KEEP_RUN_DIRECTIVES = (b"keep-run:", b"stdin:", b"stdin-eof:", b"args:", b"exit-code:")


def read(path: Path) -> str:
    return path.read_bytes().replace(b"\r", b"").decode("utf-8", "replace")


def section(lines, start_marker: str, end_marker=None):
    """The `sed -n '/start/,/end/p'` range: both markers are included, like `sed`."""
    start = next((index for index, line in enumerate(lines) if line.startswith(start_marker)), None)
    if start is None:
        return None
    end = len(lines)
    if end_marker is not None:
        for index in range(start + 1, len(lines)):
            if lines[index].startswith(end_marker):
                end = index + 1
                break
    return lines[start:end]


def codes_in(lines) -> set:
    return {match.group(1) for line in lines for match in re.finditer(r"^\| (E[0-9]{4}) \|", line)}


def package_of(path: Path, tests_dir: Path):
    """The package directory a test file belongs to (the nearest ancestor with a burdin.toml inside tests/), or None
    for a one-file test."""
    directory = path.parent
    while directory != tests_dir and directory != directory.parent:
        if (directory / "burdin.toml").is_file():
            return directory
        directory = directory.parent
    return None


def test_items(path: Path, tests_dir: Path) -> int:
    """The `test` items a `burdin test` run of this test's target declares: every line that starts `test "` in the
    file, or in every `.bd` file under the package's `src` directory."""
    package = package_of(path, tests_dir)
    sources = [path] if package is None else sorted((package / "src").rglob("*.bd"))
    return sum(
        1
        for source in sources
        for line in source.read_bytes().replace(b"\r", b"").split(b"\n")
        if TEST_ITEM_REGEX.match(line)
    )


def converted_folder(path: Path, tests_dir: Path, converted):
    """The top-level folder of `path` when README.md lists it as converted and `path` is not in its unit package."""
    parts = path.relative_to(tests_dir).parts
    if len(parts) < 2 or parts[0] not in converted or parts[1] == UNIT_PACKAGE:
        return None
    return tests_dir / parts[0]


def unit_table(readme, tests_dir: Path, problems):
    """README.md's unit packages: the set of converted folders. Every row names a unit package that exists, and every
    unit package has a row."""
    rows = section(readme, UNIT_HEADING, "## Running") or []
    if not rows:
        problems.append(f'README.md: missing the "{UNIT_HEADING}" section')
    converted = set()
    listed = set()
    for line in rows:
        if not line.startswith("| `"):
            continue
        match = UNIT_ROW_REGEX.match(line)
        if match is None or match.group(1) != match.group(2):
            problems.append(f"README.md: malformed unit package row: {line}")
            continue
        folder = match.group(1)
        listed.add(folder)
        if not (tests_dir / folder / UNIT_PACKAGE / "burdin.toml").is_file():
            problems.append(f"README.md: {folder}/{UNIT_PACKAGE} is listed but has no burdin.toml")
        if match.group(3) == "all":
            converted.add(folder)
    for manifest in sorted(tests_dir.glob(f"*/{UNIT_PACKAGE}/burdin.toml")):
        folder = manifest.parent.parent.name
        if folder not in listed:
            problems.append(f"{folder}/{UNIT_PACKAGE}: a unit package missing from README.md's \"Unit packages\" table")
    return converted


def main() -> int:
    tests_dir = Path(__file__).resolve().parent
    readme_path = tests_dir / "README.md"
    if not readme_path.is_file():
        print(f"missing {readme_path}", file=sys.stderr)
        return 1
    readme = read(readme_path).split("\n")

    registry = section(readme, "## Error codes", EXCEPTIONS_HEADING) or []
    known = codes_in(registry)

    exceptions = section(readme, EXCEPTIONS_HEADING, "#")
    if exceptions is None:
        exceptions = []
    documented = []
    for line in exceptions:
        match = re.match(r"^\| (E[0-9]{4}) \|([^|]*)\|", line)
        if match:
            documented.append((match.group(1), match.group(2).strip()))
    documented_codes = {code for code, _ in documented}

    # The codes that carry suggestions, and the tests that witness them (`spec/fix.md`, FX12).
    suggestion_rows = section(readme, SUGGESTIONS_HEADING, "## ") or []
    suggestion_codes = {
        match.group(1) for line in suggestion_rows for match in [re.match(r"^\| (E[0-9]{4}) \|", line)] if match
    }
    suggested = set()

    problems = []
    converted = unit_table(readme, tests_dir, problems)
    counts = {kind: 0 for kind in KIND_WORDS}
    total = 0
    used = set()

    files = []
    for path in sorted(tests_dir.rglob("*.bd"), key=lambda p: p.as_posix()):
        if path.suffix != ".bd":
            continue  # GNU grep's --include is case-sensitive, even on Windows
        data = path.read_bytes()
        if any(line.startswith(b"//@ ") for line in data.replace(b"\r", b"").split(b"\n")):
            files.append(path)

    for path in files:
        total += 1
        rel = path.relative_to(tests_dir).as_posix()
        lines = path.read_bytes().replace(b"\r", b"").split(b"\n")
        directives = [line[4:] for line in lines if line.startswith(b"//@ ")]
        n_expected = sum(1 for line in lines if line.startswith(b"//> "))
        markers = []
        for number, line in enumerate(lines, 1):
            for match in MARKER_REGEX.finditer(line):
                markers.append((number, match.group(1).decode("ascii")))

        kinds = []
        for directive in directives:
            word = re.split(rb"[ :]", directive, maxsplit=1)[0].decode("ascii", "replace")
            if word in KIND_WORDS:
                kinds.append(word)
        if not kinds:
            problems.append(f"{rel}: no test kind directive")
            continue

        primary = "undecided" if "undecided" in kinds else kinds[0]
        counts[primary] += 1

        if primary != "undecided" and len(kinds) > 1:
            problems.append(f"{rel}: more than one test kind")
        if primary == "undecided":
            continue

        if primary in ("run", "run-abort") and converted_folder(path, tests_dir, converted) is not None:
            if not any(directive.startswith(KEEP_RUN_DIRECTIVES) for directive in directives):
                problems.append(
                    f"{rel}: a {primary} program in a converted folder; move it into "
                    f"{rel.split('/')[0]}/{UNIT_PACKAGE} as `test` items or give it a `//@ keep-run: reason`"
                )
        for directive in directives:
            if directive.startswith(b"keep-run") and not re.match(rb"^keep-run: \S", directive):
                problems.append(f"{rel}: `//@ keep-run` needs a reason (keep-run: reason)")
            elif directive.startswith(b"keep-run") and primary not in ("run", "run-abort"):
                problems.append(f"{rel}: `//@ keep-run` only applies to a run or run-abort test")

        if primary == "run":
            if markers:
                problems.append(f"{rel}: run test has //~ markers")
        elif primary == "run-abort":
            if not any(directive.startswith(b"stderr:") for directive in directives):
                problems.append(f"{rel}: run-abort needs a //@ stderr: line")
        elif primary in ("compile-fail", "test-compile-fail"):
            if not markers:
                problems.append(f"{rel}: {primary} needs at least one //~ marker")
            if n_expected > 0:
                problems.append(f"{rel}: {primary} must not have //> lines")
        elif primary == "burdin-test":
            counts_match = next(
                (
                    match
                    for match in (
                        BURDIN_TEST_COUNTS_REGEX.match(directive.decode("ascii", "replace")) for directive in directives
                    )
                    if match
                ),
                None,
            )
            package = package_of(path, tests_dir)
            if counts_match is None:
                problems.append(f"{rel}: burdin-test needs passed=N failed=M [ignored=N]")
            elif package is not None and (package / "build.bd").is_file():
                pass  # a build script may generate test items (spec/build-scripts.md, BS4)
            elif any(tok in path.read_bytes() for tok in (b"#[case(", b"#[values(", b"#[cases_from(", b"#[files(")):
                pass  # parameterized/file-driven tests expand into multiple cases at compile time (#1219, #1234)
            else:
                # A burdin-test case states its exact test count, so a test that is dropped or not discovered fails
                # here as well as in the run (issue #1145).
                declared = sum(int(group or 0) for group in counts_match.groups())
                found = test_items(path, tests_dir)
                if declared != found:
                    problems.append(
                        f"{rel}: burdin-test counts {declared} tests, but the package declares {found} `test` items"
                    )

        suggests = [d.decode("utf-8", "replace") for d in directives if d.startswith(b"suggest:")]
        fixed = [d.decode("utf-8", "replace") for d in directives if d.startswith(b"fixed-error:")]
        for directive in suggests:
            match = SUGGEST_REGEX.match(directive)
            if not match:
                problems.append(f"{rel}: invalid directive `//@ {directive}` (suggest: CODE APPLICABILITY: message)")
                continue
            suggested.add(match.group(1))
            if match.group(1) not in suggestion_codes:
                problems.append(f"{rel}: {match.group(1)} has a suggestion but is not in README.md's codes with suggestions")
        for directive in fixed:
            if not FIXED_ERROR_REGEX.match(directive):
                problems.append(f"{rel}: invalid directive `//@ {directive}` (fixed-error: CODE)")
        if fixed and not suggests:
            problems.append(f"{rel}: fixed-error without a suggest directive")
        if suggests and primary not in ("run", "run-abort", "compile-fail", "test-compile-fail"):
            problems.append(f"{rel}: suggest directives need a run, run-abort, compile-fail, or test-compile-fail test")

        for number, code in markers:
            used.add(code)
            if code not in known:
                problems.append(f"{rel}:{number}: unknown error code {code}")

    print(f"Checked {total} tests:")
    for kind in (
        "compile-fail",
        "test-compile-fail",
        "bench-compile-fail",
        "burdin-test",
        "burdin-bench",
        "run",
        "run-abort",
        "undecided",
    ):
        print(f"  {kind:<18} {counts[kind]}")

    # Every registered code needs a compile-fail marker (or a test-compile-fail one) or a documented reason. A code
    # with neither fails CI, so adding a diagnostic means adding a test (issue #445).
    if not any(EXCEPTIONS_HEADING in line for line in readme):
        problems.append(f'README.md: missing the "{EXCEPTIONS_HEADING}" section')
    for code in sorted(documented_codes):
        if code not in known:
            problems.append(f"README.md: documented exception {code} is not in the registry")
        elif code in used:
            problems.append(f"README.md: {code} has a compile-fail test; remove it from the documented exceptions")
    for code, reason in documented:
        if not reason:
            problems.append(f"README.md: the exception for {code} has no reason")
    for code in sorted(known):
        if code not in used and code not in documented_codes:
            problems.append(f"error code {code} has no compile-fail test; add one or document why it cannot have one")

    if not suggestion_rows:
        problems.append(f'README.md: missing the "{SUGGESTIONS_HEADING}" section')
    for code in sorted(suggestion_codes):
        if code not in known:
            problems.append(f"README.md: {code} is listed with suggestions but is not in the registry")
        elif code not in suggested:
            problems.append(f"README.md: {code} is listed with suggestions but no test has a `//@ suggest: {code}` line")

    # std/src/int.bd is generated; it must match its generator (issue #704).
    sys.path.insert(0, str(tests_dir))
    import gen_int_std

    if gen_int_std.OUT.read_bytes().decode("utf-8").replace(chr(13), "") != gen_int_std.render():
        problems.append("std/src/int.bd is out of date: run python3 tests/gen_int_std.py")

    # std/src/atomic.bd is generated too (issue #217).
    import gen_atomic_std

    if gen_atomic_std.OUT.read_bytes().decode("utf-8").replace(chr(13), "") != gen_atomic_std.render():
        problems.append("std/src/atomic.bd is out of date: run python3 tests/gen_atomic_std.py")

    if problems:
        print()
        print("Problems:")
        for problem in problems:
            print(f"  {problem}")
        return 1
    print("No structural problems.")
    return 0


if __name__ == "__main__":
    # Keep the checker's output byte-identical on every platform; Python would otherwise write CRLF on Windows.
    sys.stdout.reconfigure(newline="\n")
    sys.exit(main())
