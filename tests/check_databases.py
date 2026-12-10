#!/usr/bin/env python3
"""Checks the database packages (stage 3, issue #269; spec/databases.md).

Needs a built driver (BURDIN selects it, like tests/run_tests.py). BURDIN_PACKAGES points at a copy of this
repository's `packages/` folder, so nothing touches an installed compiler. Building `sqlite` needs the SQLite library
(`libsqlite3-dev` on Debian and Ubuntu; macOS has it, and Windows uses `winsqlite3` from the SDK). The network drivers
link OpenSSL 3 through `tls`, like `http`.

What it checks:
  * the manifest, the module files, and the README of each package: `db` (the interface, values, rows, errors, the
    pool, and the statement cache), `dbnet` (the socket with TLS, message bytes, and SCRAM-SHA-256), `sqlite` (the C
    bridge), and the pure-Burdin protocol drivers `postgres`, `mysql`, `mssql`, `redis`, and `mongodb`;
  * `burdin test` on each package passes, with at least the number of tests it has today: the documentation examples,
    the known-answer tests (SCRAM's RFC 7677 exchange, MySQL's password scrambles and RSA-OAEP, BSON bytes, TDS
    values), and the scripted-server tests that run each network client against an in-process server;
  * `use postgres` loads the package and the ones it uses with no manifest entry, and `burdin.lock` pins each with
    `source = "official"`; `--locked` accepts the pin;
  * the live tests under `tests/db_live/`, each against a real server, when its URL is in the environment:
    BURDIN_TEST_POSTGRES, BURDIN_TEST_MYSQL (MySQL 8 or MariaDB 10.6 and later print the same), BURDIN_TEST_MSSQL,
    BURDIN_TEST_REDIS, and BURDIN_TEST_MONGODB. Each prints exactly `tests/db_live/<name>.out`. A test whose variable
    is not set is reported as skipped; with BURDIN_REQUIRE_LIVE=1 a skipped one is a problem (the CI job with
    service containers sets it).

The conformance case `tests/s3_db/drivers` (SQLite end to end, and scripted PostgreSQL and MySQL servers) runs under
tests/run_tests.py, and the packages' `test` items also run under tests/check_source_tests.py, not here.
"""

import hashlib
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


burdin = harness.require_burdin()

PACKAGES = harness.ROOT / "packages"
LIVE = harness.TESTS / "db_live"

# Each package, its modules, and the fewest tests `burdin test` must run.
EXPECTED = {
    "db": (["db.bd", "errors.bd", "value.bd", "row.bd", "conn.bd", "cache.bd", "pool.bd", "url.bd", "selftest.bd"], 80),
    "dbnet": (["dbnet.bd", "stream.bd", "bytes.bd", "scram.bd"], 50),
    "sqlite": (["sqlite.bd", "ffi.bd", "database.bd", "selftest.bd"], 20),
    "postgres": (["postgres.bd", "config.bd", "proto.bd", "client.bd"], 20),
    "mysql": (["mysql.bd", "config.bd", "proto.bd", "rsa.bd", "client.bd"], 30),
    "mssql": (["mssql.bd", "proto.bd", "client.bd", "selftest.bd"], 30),
    "redis": (["redis.bd", "reply.bd", "client.bd", "script.bd", "selftest.bd"], 90),
    "mongodb": (["mongodb.bd", "bson.bd", "client.bd", "selftest.bd"], 70),
}

# The live tests: the folder under tests/db_live, and the variables with the server's URL.
LIVE_TESTS = {
    "postgres": ["BURDIN_TEST_POSTGRES"],
    "mysql": ["BURDIN_TEST_MYSQL"],
    "mssql": ["BURDIN_TEST_MSSQL"],
    "redis": ["BURDIN_TEST_REDIS"],
    "mongodb": ["BURDIN_TEST_MONGODB"],
}


def tree_checksum(directory: Path) -> str:
    """PKG7: `sha256:` and the SHA-256 of every file's path, a NUL, its length, a NUL, and its bytes, by path."""
    files = []
    for path in directory.rglob("*"):
        relative = path.relative_to(directory).as_posix()
        if path.is_file() and relative.split("/")[0] not in (".git", "target"):
            files.append((relative, path))
    digest = hashlib.sha256()
    for relative, path in sorted(files):
        data = path.read_bytes()
        digest.update(relative.encode() + b"\0" + str(len(data)).encode() + b"\0" + data)
    return "sha256:" + digest.hexdigest()


def write(path: Path, content: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    harness.write_text(path, content)


for name, (modules, _) in EXPECTED.items():
    package = PACKAGES / name
    manifest = package / "burdin.toml"
    check(manifest.is_file() and f'name = "{name}"' in harness.read_text(manifest), f"packages/{name}/burdin.toml is missing or misnamed")
    for module in modules:
        check((package / "src" / module).is_file(), f"packages/{name}/src/{module} is missing")
    readme = package / "README.md"
    check(readme.is_file() and f"use {name}" in harness.read_text(readme), f"packages/{name}/README.md is missing or does not show `use {name}`")
check((harness.ROOT / "spec" / "databases.md").is_file(), "spec/databases.md is missing")
listed = harness.read_text(PACKAGES / "README.md")
for name in EXPECTED:
    check(f"- `{name}`" in listed, f"packages/README.md does not list `{name}`")

with harness.temporary_dir("burdin-databases-") as work:
    env = dict(os.environ)
    env["BURDIN_HOME"] = str(work / "home")
    official = work / "packages"
    shutil.copytree(PACKAGES, official, ignore=shutil.ignore_patterns("target"))
    env["BURDIN_PACKAGES"] = str(official)

    def run_in(directory, *arguments):
        return harness.run([burdin, *arguments], cwd=directory, env=env)

    def err(result):
        return harness.text(harness.normalize(result.stderr))

    for name, (_, minimum) in EXPECTED.items():
        tested = run_in(official / name, "test", ".")
        out = harness.text(harness.normalize(tested.stdout))
        summary = re.findall(r"test result: (\d+) passed, (\d+) failed", out)
        check(tested.returncode == 0 and bool(summary) and summary[-1][1] == "0", f"`burdin test packages/{name}` failed: {out[-1500:]}{err(tested)[-800:]}")
        check(bool(summary) and int(summary[-1][0]) >= minimum, f"`burdin test packages/{name}` ran too few tests: {summary[-1:]} (want {minimum})")
        print(f"packages/{name}: {summary[-1][0] if summary else '?'} tests")

    # `use postgres` reaches the package, and the lockfile pins it and what it uses (PKG15, PKG17).
    app = work / "app"
    write(app / "burdin.toml", '[package]\nname = "dbapp"\nversion = "0.1.0"\n')
    write(
        app / "src" / "main.bd",
        "use postgres\n\nfn main() {\n    let config = postgres.Config.parse(\"postgres://u@h/d\").unwrap()\n    println(\"{}\", config.port)\n}\n",
    )
    built = run_in(app, "run", ".")
    check(built.returncode == 0 and harness.text(built.stdout).strip() == "5432", f"`use postgres` did not build and run: {err(built)[:600]}")
    lock = harness.read_text(app / "burdin.lock") if (app / "burdin.lock").is_file() else ""
    for name in ["postgres", "db", "dbnet"]:
        check(f'checksum = "{tree_checksum(official / name)}"' in lock, f"burdin.lock does not pin the {name} package's files")
    check('source = "official"' in lock, "burdin.lock does not record the official source")
    locked = run_in(app, "build", ".", "--locked")
    check(locked.returncode == 0, f"`--locked` rejected the fresh lockfile: {err(locked)[:300]}")

    # The live tests, against real servers.
    require = os.environ.get("BURDIN_REQUIRE_LIVE") == "1"
    for name, variables in LIVE_TESTS.items():
        missing = [v for v in variables if not os.environ.get(v)]
        if missing:
            print(f"tests/db_live/{name}: skipped ({', '.join(missing)} not set)")
            check(not require, f"tests/db_live/{name} did not run: {', '.join(missing)} not set and BURDIN_REQUIRE_LIVE=1")
            continue
        folder = work / "live" / name
        shutil.copytree(LIVE / name, folder, ignore=shutil.ignore_patterns("target", "burdin.lock"))
        ran = run_in(folder, "run", ".")
        got = harness.text(harness.normalize(ran.stdout)).splitlines()
        wanted = harness.read_text(LIVE / f"{name}.out").splitlines()
        check(ran.returncode == 0, f"tests/db_live/{name} ended with status {ran.returncode}: {err(ran)[-600:]}")
        if got != wanted:
            first = next((i for i in range(max(len(got), len(wanted))) if i >= len(got) or i >= len(wanted) or got[i] != wanted[i]), 0)
            check(False, f"tests/db_live/{name} printed other lines than {name}.out; first difference at line {first + 1}: "
                  f"got {got[first] if first < len(got) else '(nothing)'!r}, want {wanted[first] if first < len(wanted) else '(nothing)'!r}")
        else:
            check(True, "")
            print(f"tests/db_live/{name}: {len(got)} lines match")

print(f"Checked the database packages ({checks} checks)")

if harness.report_problems(problems):
    sys.exit(1)
print("No problems.")
