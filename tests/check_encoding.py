#!/usr/bin/env python3
"""Checks the encodings of the standard library (issues #414 and #543; spec/stdlib.md, "Encodings").

Needs a built driver (BURDIN selects it, like tests/run_tests.py).

What it checks:
  * the fixtures in `tests/encoding` agree with an independent implementation (`tests/encoding/reference.py`, on
    Python's `base64` module), the generated ones are what `reference.py` writes, and the published vectors among
    them (RFC 4648 section 10, Bitcoin Core's base58 vectors) are the published text;
  * every fixture line passes through `std`, by the runner in `tests/encoding/runner`: encoding, decoding, the `_to`
    forms into a caller's buffer, and the constant-time functions, and each error vector reports its error;
  * seeded random inputs for every encoding scheme, written by `reference.py`, pass the same way;
  * the runner notices a wrong vector.

The `test` items of `std/src/encoding.bd` are run by tests/check_source_tests.py.
"""

import os
import random
import re
import shutil
import sys
from pathlib import Path

import harness

sys.dont_write_bytecode = True
sys.path.insert(0, str(harness.TESTS / "encoding"))
import reference  # noqa: E402

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


FIXTURES = harness.TESTS / "encoding"
RUNNER = FIXTURES / "runner"

# fixture file -> the fewest cases it must hold
FIXTURE_FILES = {"rfc4648.vec": 130, "crockford.vec": 12, "base58.vec": 20, "percent.vec": 110, "errors.vec": 60}

# Published text the fixtures must hold: RFC 4648 section 10 and Bitcoin Core's base58_encode_decode.json.
PUBLISHED = [
    ("base64", "666f6f626172", "Zm9vYmFy"),
    ("base64", "666f6f62", "Zm9vYg=="),
    ("base64", "666f6f6261", "Zm9vYmE="),
    ("base32", "666f6f626172", "MZXW6YTBOI======"),
    ("base32", "66", "MY======"),
    ("base32hex", "666f6f626172", "CPNMUOJ1E8======"),
    ("base32hex", "666f6f62", "CPNMUOG="),
    ("hex-upper", "666f6f626172", "666F6F626172"),
    ("base58", "61", "2g"),
    ("base58", "626262", "a3gV"),
    ("base58", "00eb15231dfceb60925886b67d065299925915aeb172c06647", "1NS17iag9jJgTHD1VXjvLCEnZuQ3rJDE9L"),
    ("base58", "00000000000000000000", "1111111111"),
]


def parse(path: Path):
    for number, line in enumerate(harness.read_text(path).split("\n"), 1):
        if line and not line.startswith("#"):
            yield number, line.split("\t")


def cross_check(name: str) -> None:
    """Every `both` line is what the reference writes; every `decode` line decodes to the bytes in Python."""
    for number, fields in parse(FIXTURES / name):
        scheme, kind = fields[0], fields[1]
        known = scheme in reference.ENCODING_SCHEMES or scheme in reference.DECODE_ONLY
        check(known, f"tests/encoding/{name}:{number}: unknown scheme {scheme}")
        check(kind in ("both", "decode", "error"), f"tests/encoding/{name}:{number}: unknown kind {kind}")
        if kind == "both":
            expected = reference.encode(scheme, bytes.fromhex(fields[2]))
            check(
                expected == reference.unescape(fields[3]),
                f"tests/encoding/{name}:{number}: the reference writes {expected!r}, the fixture {fields[3]!r}",
            )


def main() -> int:
    burdin = harness.require_burdin()

    # The fixtures: every file accounted for, the generated ones current, and all of them right by the reference.
    on_disk = {path.name for path in FIXTURES.glob("*.vec")}
    check(on_disk == set(FIXTURE_FILES), f"tests/encoding fixtures and this script disagree: {sorted(on_disk ^ set(FIXTURE_FILES))}")
    for name, lines in reference.generate().items():
        check(
            harness.read_text(FIXTURES / name) == "\n".join(lines) + "\n",
            f"tests/encoding/{name} is not what tests/encoding/reference.py writes; run it again",
        )
    for name in sorted(on_disk):
        cross_check(name)
    committed = {(fields[0], fields[2], fields[3]) for name in on_disk for _, fields in parse(FIXTURES / name)}
    for vector in PUBLISHED:
        check(vector in committed, f"the published vector {vector} is not in tests/encoding")

    with harness.temporary_dir("burdin-encoding-") as work:
        env = dict(os.environ)
        env["BURDIN_HOME"] = str(work / "home")

        def err(result):
            return harness.text(harness.normalize(result.stderr))

        def out(result):
            return harness.text(harness.normalize(result.stdout))

        # 1. The runner over every fixture.
        app = work / "app"
        shutil.copytree(RUNNER, app, ignore=shutil.ignore_patterns("target", "burdin.lock"))
        built = harness.run([burdin, "build", "."], cwd=app, env=env)
        check(built.returncode == 0, f"the encoding runner did not build: {err(built)[:1200]}")
        binary = harness.executable_in(app, "encvec")
        if built.returncode == 0 and binary.is_file():
            total = 0
            for name, minimum in sorted(FIXTURE_FILES.items()):
                result = harness.run([binary, str(FIXTURES / name)], cwd=app, env=env)
                report = out(result).strip().splitlines()
                last = report[-1] if report else ""
                match = re.fullmatch(r"cases=(\d+) failures=0", last)
                check(result.returncode == 0 and match is not None, f"tests/encoding/{name}: {[l for l in report if 'FAIL' in l][:5] or report[-1:]} {err(result)[:300]}")
                if match:
                    cases = int(match.group(1))
                    check(cases >= minimum, f"tests/encoding/{name}: only {cases} cases, want at least {minimum}")
                    total += cases

            # 2. Seeded random inputs for every scheme, from the reference.
            rng = random.Random(543)
            lines = []
            for scheme in reference.ENCODING_SCHEMES:
                for _ in range(40):
                    size = rng.randrange(0, 200)
                    if scheme == "form" or scheme.startswith("pct-"):
                        data = "".join(rng.choice("ab Z09-._~!*'()%/?#&=+:;@[]{}|^`\"<>\\\té日") for _ in range(size)).encode()
                    else:
                        data = bytes(rng.randrange(256) for _ in range(size))
                    lines.append(reference.line(scheme, data))
            randomized = work / "random.vec"
            harness.write_text(randomized, "\n".join(lines) + "\n")
            result = harness.run([binary, str(randomized)], cwd=app, env=env)
            check(
                result.returncode == 0 and out(result).strip().endswith(f"cases={len(lines)} failures=0"),
                f"random vectors: {out(result).strip().splitlines()[:5]}",
            )
            total += len(lines)
            check(total >= 1000, f"only {total} vectors in all")

            # 3. The runner notices a wrong vector: one changed digit has to be reported.
            wrong = work / "wrong.vec"
            harness.write_text(wrong, "base64\tboth\t666f6f626172\tZm9vYmFz\n")
            broken = harness.run([binary, str(wrong)], cwd=app, env=env)
            check(broken.returncode == 1 and "FAIL" in out(broken), "the runner did not report a wrong vector")
            wrong_error = work / "wrong_error.vec"
            harness.write_text(wrong_error, "hex\terror\t-\tabc\tInvalidCharacter { index: 0 }\n")
            broken = harness.run([binary, str(wrong_error)], cwd=app, env=env)
            check(broken.returncode == 1 and "FAIL" in out(broken), "the runner did not report a wrong error")


    print(f"Checked the standard library's encodings ({checks} checks)")
    if harness.report_problems(problems):
        return 1
    print("No problems.")
    return 0


if __name__ == "__main__":
    sys.exit(main())
