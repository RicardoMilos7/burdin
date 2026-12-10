#!/usr/bin/env python3
"""Checks the `dotenv` official package (stage 3, issue #541).

Runs:
  * `burdin test packages/dotenv` (debug and --release)
  * Fixture-driven conformance driver using `use dotenv` (verifying implicit
    official-package resolution and `burdin.lock` pinning with `source = "official"`),
    parsing `tests/dotenv/sample.env`, loading into process environment without
    overriding existing variables, and struct deserialization.
"""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "dotenv"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use dotenv

struct Config : Deserialize, Eq, Debug {
    host: String,
    port: u16,
    debug: bool,
    base: String,
    data_dir: String,
    fallback: String,
    escaped: String,
    literal: String,
    multiline: String,
}

fn main() {
    let args = env.args()
    let mode = args[1]
    let path = args[2]

    if mode.as_str() == "parse" {
        let m = dotenv.parse_file(path.as_str()).unwrap()
        assert_eq((*m.get(&String.from("HOST")).unwrap()).clone(), String.from("127.0.0.1"))
        assert_eq((*m.get(&String.from("PORT")).unwrap()).clone(), String.from("8080"))
        assert_eq((*m.get(&String.from("DEBUG")).unwrap()).clone(), String.from("true"))
        assert_eq((*m.get(&String.from("DATA_DIR")).unwrap()).clone(), String.from("/opt/burdin/data"))
        assert_eq((*m.get(&String.from("FALLBACK")).unwrap()).clone(), String.from("fallback_value"))
        assert_eq((*m.get(&String.from("ESCAPED")).unwrap()).clone(), String.from("hello\nworld\t$raw"))
        assert_eq((*m.get(&String.from("LITERAL")).unwrap()).clone(), String.from("no $BASE expansion\\n"))
        assert_eq((*m.get(&String.from("MULTILINE")).unwrap()).clone(), String.from("line 1\nline 2\nline 3"))
        println("ok parse")
    } else if mode.as_str() == "load" {
        // HOST is pre-set by the test harness; PORT is unset.
        let count = dotenv.load_file(path.as_str()).unwrap()
        assert(count >= 1)
        assert_eq(env.get("HOST"), Option.Some(String.from("preset.host")))
        assert_eq(env.get("PORT"), Option.Some(String.from("8080")))
        assert_eq(env.get("DATA_DIR"), Option.Some(String.from("/opt/burdin/data")))
        println("ok load")
    } else if mode.as_str() == "deserialize" {
        let cfg = dotenv.from_file<Config>(path.as_str()).unwrap()
        assert_eq(cfg.host, String.from("127.0.0.1"))
        assert_eq(cfg.port, 8080)
        assert_eq(cfg.debug, true)
        assert_eq(cfg.data_dir, String.from("/opt/burdin/data"))
        assert_eq(cfg.fallback, String.from("fallback_value"))
        println("ok deserialize")
    }
}
"""


def main() -> int:
    burdin = str(harness.require_burdin())
    env = os.environ.copy()
    env["BURDIN_PACKAGES"] = str(PACKAGES)

    # 1. Source tests in debug and release
    for extra in ([], ["--release"]):
        res = subprocess.run([burdin, "test", *extra, str(PACKAGES / "dotenv")], env=env, text=True, capture_output=True)
        check(res.returncode == 0, f"burdin test {' '.join(extra)} packages/dotenv failed:\n{res.stdout}\n{res.stderr}")

    # 2. Fixture-driven conformance package using `use dotenv`
    with tempfile.TemporaryDirectory(prefix="burdin_dotenv_check_") as tmp:
        pkg_dir = Path(tmp) / "dotenvcheck"
        (pkg_dir / "src").mkdir(parents=True)
        (pkg_dir / "burdin.toml").write_text('[package]\nname = "dotenvcheck"\nversion = "0.1.0"\n', encoding="utf-8")
        (pkg_dir / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")

        build = subprocess.run([burdin, "build", str(pkg_dir)], cwd=str(pkg_dir), env=env, text=True, capture_output=True)
        check(build.returncode == 0, f"build fixture driver failed:\n{build.stdout}\n{build.stderr}")

        lock_path = pkg_dir / "burdin.lock"
        check(lock_path.is_file(), "burdin.lock was not created")
        if lock_path.is_file():
            lock_text = lock_path.read_text(encoding="utf-8")
            check('name = "dotenv"' in lock_text and 'source = "official"' in lock_text,
                  f"burdin.lock did not pin official dotenv:\n{lock_text}")

        if build.returncode == 0:
            fixture = FIXTURES / "sample.env"
            for mode in ("parse", "load", "deserialize"):
                run_env = env.copy()
                if mode == "load":
                    run_env["HOST"] = "preset.host"
                    run_env.pop("PORT", None)
                    run_env.pop("DATA_DIR", None)
                run = subprocess.run(
                    [burdin, "run", str(pkg_dir), "--", mode, str(fixture)],
                    cwd=str(pkg_dir),
                    env=run_env,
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
    print(f"check_dotenv: {checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
