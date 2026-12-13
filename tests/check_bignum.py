#!/usr/bin/env python3
"""Checks the `bignum` official package (stage 3, issue #568; spec/bignum.md).

Needs a built driver (CARROT selects it, like tests/run_tests.py). CARROT_PACKAGES points at a copy of this
repository's `packages/` folder, so nothing touches an installed compiler.

What it checks:
  * the manifest, the module files, and the README of `packages/bignum`;
  * the fixtures under `tests/bignum` are the ones `tests/bignum/regenerate.py` writes (`--check`), and every fixture
    file is one this script knows the mode of;
  * every known-answer case, through the runner in `tests/bignum/runner`: each line of each fixture file prints
    `name: ok`, and the runner ends with `failures=0`. The fixtures cover BigUint and BigInt arithmetic
    (Karatsuba-sized products, algorithm D's edge cases, modular exponentiation, gcd, roots, radix conversion, and
    float conversion), exact Rational results, the Decimal and BigDecimal rules of BN6-BN8, and issue #1476's
    number-theory and transcendental APIs. Python computes integer, rational, and fixed-decimal answers; the advanced
    fixture includes independent reference constants for transcendental results.
  * the runner notices a wrong answer: a fixture with one flipped digit must report a failure;
  * `use bignum` loads the package with no manifest entry, and `carrot.lock` pins it with `source = "official"`.

The package's own `test` items (property tests against i64/u64, Karatsuba against schoolbook multiplication, hashing,
sorting, panics) run under tests/check_source_tests.py, in debug and release.
"""

import os
import re
import shutil
import sys
from pathlib import Path

import harness

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


carrot = harness.require_carrot()

FIXTURES = harness.TESTS / "bignum"
RUNNER = FIXTURES / "runner"
PACKAGES = harness.ROOT / "packages"
PACKAGE = PACKAGES / "bignum"

# fixture file -> (runner mode, the fewest cases it must hold)
KNOWN_ANSWERS = {
    "biguint.kat": ("uint", 800),
    "bigint.kat": ("int", 1200),
    "rational.kat": ("rat", 700),
    "decimal.kat": ("dec", 1200),
    "bigdecimal.kat": ("bdec", 700),
    "advanced.kat": ("advanced", 40),
}
MODULES = [
    "bignum.ct",
    "biguint.ct",
    "bigint.ct",
    "rational.ct",
    "decimal.ct",
    "bigdecimal.ct",
    "round.ct",
    "text.ct",
    "errors.ct",
]
MANIFEST = '[package]\nname = "bignumkat"\nversion = "0.1.0"\n'


def write(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    harness.write_text(path, content)


manifest_text = harness.read_text(PACKAGE / "carrot.toml")
check(re.search(r'^name = "bignum"$', manifest_text, re.M) is not None, 'packages/bignum does not declare `name = "bignum"`')
check(re.search(r'^version = "\d+\.\d+\.\d+"$', manifest_text, re.M) is not None, "packages/bignum has no version")
for module in MODULES:
    check((PACKAGE / "src" / module).is_file(), f"packages/bignum has no src/{module}")
readme = PACKAGE / "README.md"
check(readme.is_file() and "use bignum" in harness.read_text(readme), "packages/bignum/README.md is missing or does not show `use bignum`")

# The fixtures are the ones the generator writes, and every fixture file is accounted for.
generator = FIXTURES / "regenerate.py"
regenerated = harness.run([sys.executable, str(generator), "--check"], cwd=harness.ROOT)
check(
    regenerated.returncode == 0,
    f"tests/bignum fixtures are out of date: {harness.text(harness.normalize(regenerated.stdout)).strip()[:300]}",
)
on_disk = {path.name for path in FIXTURES.glob("*.kat")}
check(
    on_disk == set(KNOWN_ANSWERS),
    f"tests/bignum fixtures and this script disagree: only on disk {sorted(on_disk - set(KNOWN_ANSWERS))}, "
    f"only here {sorted(set(KNOWN_ANSWERS) - on_disk)}",
)

with harness.temporary_dir("carrot-bignum-") as work:
    env = dict(os.environ)
    env["CARROT_HOME"] = str(work / "home")
    official = work / "packages"
    shutil.copytree(PACKAGES, official)
    env["CARROT_PACKAGES"] = str(official)

    def err(result):
        return harness.text(harness.normalize(result.stderr))

    def out(result):
        return harness.text(harness.normalize(result.stdout))

    app = work / "app"
    write(app / "carrot.toml", MANIFEST)
    write(app / "src" / "main.ct", harness.read_text(RUNNER / "src" / "main.ct"))
    built = harness.run([carrot, "build", "."], cwd=app, env=env)
    check(built.returncode == 0, f"the bignum package or its runner did not build: {err(built)[:800]}")
    binary = harness.executable_in(app, "bignumkat")
    check(binary.is_file(), "`carrot build .` did not produce the runner")

    if binary.is_file():
        total = 0
        for file_name, (mode, minimum) in sorted(KNOWN_ANSWERS.items()):
            fixture = FIXTURES / file_name
            lines = [line for line in harness.read_text(fixture).splitlines() if line.strip() and not line.startswith("#")]
            check(len(lines) >= minimum, f"tests/bignum/{file_name} has too few cases ({len(lines)}, want at least {minimum})")
            result = harness.run([binary, mode, str(fixture)], cwd=app, env=env)
            report = out(result).strip().splitlines()
            check(result.returncode == 0, f"{file_name} ended with status {result.returncode}: {err(result)[:300]}")
            check(
                bool(report) and re.fullmatch(r"cases=\d+ failures=0", report[-1]) is not None,
                f"{file_name}: {[l for l in report if 'FAIL' in l][:5] or report[-1:]}",
            )
            passed = {line[: -len(": ok")] for line in report if line.endswith(": ok")}
            for line in lines:
                name = line.split("|")[0]
                check(name in passed, f"{file_name}: case `{name}` did not pass")
            total += len(lines)
        check(total >= 4840, f"only {total} known-answer cases in all")

        # The runner must notice a wrong answer: one changed digit in a product and in a decimal quotient.
        for file_name, mode, prefix in [("biguint.kat", "uint", "mul_40|"), ("decimal.kat", "dec", "div_3|")]:
            line = next(l for l in harness.read_text(FIXTURES / file_name).splitlines() if l.startswith(prefix))
            head, _, expected = line.rpartition("|")
            last = expected[-1]
            flipped = expected[:-1] + ("1" if last != "1" else "2")
            wrong = work / f"wrong_{mode}.kat"
            write(wrong, f"{head}|{flipped}\n")
            broken = harness.run([binary, mode, str(wrong)], cwd=app, env=env)
            check("FAIL" in out(broken) and "failures=0" not in out(broken), f"the runner did not report a wrong `{prefix[:-1]}`")

    # The lockfile pins the package with the official source (PKG15, PKG17).
    lock_path = app / "carrot.lock"
    lock = harness.read_text(lock_path) if lock_path.exists() else ""
    check('name = "bignum"' in lock, "carrot.lock does not name the bignum package")
    check('source = "official"' in lock, "carrot.lock does not record the official source")
    locked = harness.run([carrot, "build", ".", "--locked"], cwd=app, env=env)
    check(locked.returncode == 0, f"`--locked` rejected the fresh lockfile: {err(locked)[:300]}")

print(f"Checked the bignum package ({checks} checks)")

if harness.report_problems(problems):
    sys.exit(1)
print("No problems.")
