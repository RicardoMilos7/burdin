#!/usr/bin/env python3
"""Checks the `ini` official package (stage 3, issue #541).

Runs:
  * `burdin test packages/ini` (debug and --release)
  * Fixture-driven conformance driver using `use ini` (verifying implicit
    official-package resolution and `burdin.lock` pinning with `source = "official"`),
    round-trip comment/order preservation, duplicate-key policies, and struct
    deserialization.
"""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "ini"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use ini

struct Database : Deserialize, Eq, Debug {
    host: String,
    port: u16,
    ssl: bool,
    password: String,
}

struct Logging : Deserialize, Eq, Debug {
    level: String,
    format: String,
}

struct Config : Deserialize, Eq, Debug {
    app: String,
    workers: i32,
    database: Database,
    logging: Logging,
}

fn main() {
    let args = env.args()
    let mode = args[1]
    let path = args[2]

    if mode.as_str() == "roundtrip" {
        let orig = io.read_to_string(path.as_str()).unwrap()
        let doc = ini.parse(orig.as_str()).unwrap()
        assert_eq(doc.to_string(), orig)
        println("ok roundtrip")
    } else if mode.as_str() == "edit" {
        let mut doc = ini.parse_file(path.as_str()).unwrap()
        doc.set("database", "port", "6432")
        let rendered = doc.to_string()
        assert(rendered.contains("; Application configuration"))
        assert(rendered.contains("# Primary database connection"))
        assert(rendered.contains("port = 6432 ; postgres default"))
        println("ok edit")
    } else if mode.as_str() == "deserialize" {
        let cfg = ini.from_file<Config>(path.as_str()).unwrap()
        assert_eq(cfg.app, String.from("burdin-demo"))
        assert_eq(cfg.workers, 4)
        assert_eq(cfg.database.host, String.from("db.internal"))
        assert_eq(cfg.database.port, 5432)
        assert_eq(cfg.database.ssl, true)
        assert_eq(cfg.database.password, String.from("p@ss;word #1"))
        assert_eq(cfg.logging.level, String.from("info"))
        assert_eq(cfg.logging.format, String.from("json\tcompact"))
        println("ok deserialize")
    } else if mode.as_str() == "duplicates" {
        let text = io.read_to_string(path.as_str()).unwrap()
        let d_last = ini.parse(text.as_str()).unwrap()
        assert_eq(d_last.get("section", "key"), Option.Some(String.from("second")))

        let mut opts_first = ini.ParseOptions.default()
        opts_first.duplicate_keys = ini.DuplicatePolicy.FirstWins
        let d_first = ini.parse_with_options(text.as_str(), opts_first).unwrap()
        assert_eq(d_first.get("section", "key"), Option.Some(String.from("first")))

        let mut opts_err = ini.ParseOptions.default()
        opts_err.duplicate_keys = ini.DuplicatePolicy.Error
        assert(ini.parse_with_options(text.as_str(), opts_err).is_err())
        println("ok duplicates")
    }
}
"""


def main() -> int:
    burdin = str(harness.require_burdin())
    env = os.environ.copy()
    env["BURDIN_PACKAGES"] = str(PACKAGES)

    # 1. Source tests in debug and release
    for extra in ([], ["--release"]):
        res = subprocess.run([burdin, "test", *extra, str(PACKAGES / "ini")], env=env, text=True, capture_output=True)
        check(res.returncode == 0, f"burdin test {' '.join(extra)} packages/ini failed:\n{res.stdout}\n{res.stderr}")

    # 2. Fixture-driven conformance package using `use ini`
    with tempfile.TemporaryDirectory(prefix="burdin_ini_check_") as tmp:
        pkg_dir = Path(tmp) / "inicheck"
        (pkg_dir / "src").mkdir(parents=True)
        (pkg_dir / "burdin.toml").write_text('[package]\nname = "inicheck"\nversion = "0.1.0"\n', encoding="utf-8")
        (pkg_dir / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")

        build = subprocess.run([burdin, "build", str(pkg_dir)], cwd=str(pkg_dir), env=env, text=True, capture_output=True)
        check(build.returncode == 0, f"build fixture driver failed:\n{build.stdout}\n{build.stderr}")

        lock_path = pkg_dir / "burdin.lock"
        check(lock_path.is_file(), "burdin.lock was not created")
        if lock_path.is_file():
            lock_text = lock_path.read_text(encoding="utf-8")
            check('name = "ini"' in lock_text and 'source = "official"' in lock_text,
                  f"burdin.lock did not pin official ini:\n{lock_text}")

        if build.returncode == 0:
            for mode, fixture in [
                ("roundtrip", FIXTURES / "sample.ini"),
                ("edit", FIXTURES / "sample.ini"),
                ("deserialize", FIXTURES / "sample.ini"),
                ("duplicates", FIXTURES / "duplicates.ini"),
            ]:
                run = subprocess.run(
                    [burdin, "run", str(pkg_dir), "--", mode, str(fixture)],
                    cwd=str(pkg_dir),
                    env=env,
                    text=True,
                    capture_output=True,
                )
                check(run.returncode == 0, f"{mode}: non-zero exit {run.returncode}:\n{run.stdout}\n{run.stderr}")
                check(run.stdout.strip() == f"ok {mode}",
                      f"{mode}: expected 'ok {mode}', got '{run.stdout.strip()}'")

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        return 1
    print(f"check_ini: {checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
