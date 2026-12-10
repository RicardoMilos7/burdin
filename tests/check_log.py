#!/usr/bin/env python3
"""Checks the `log` official package (stage 3, issue #563).

Runs:
  * `burdin test packages/log` (debug and --release)
  * Fixture-driven conformance driver using implicit `use log`
    (verifying official-package resolution, `burdin.lock` pinning with
    `source = "official"`, `EnvFilter` fixtures, compact/JSON formatting
    fixtures, `BURDIN_LOG` env filtering, task-propagating spans, rolling
    files, and non-blocking async sink).
"""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "log"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use log.{
    EnvFilter,
    Field,
    FormatKind,
    LEVEL_DEBUG,
    LEVEL_INFO,
    Level,
    Logger,
    MemorySink,
    NonBlockingSink,
    Record,
    RollingFileSink,
    Span,
    format_compact,
    format_json,
    level_enabled,
}

const COMPTIME_MAX: u8 = LEVEL_INFO

fn main() {
    let args = env.args()
    let mode = args[1]

    if mode.as_str() == "filters" {
        let text = io.read_to_string(args[2].as_str()).unwrap()
        for line in text.lines() {
            let trimmed = line.trim()
            if trimmed.len() == 0 {
                continue
            }
            let mut parts = List<String>.new()
            for p in trimmed.split("|") {
                parts.push(p.to_string())
            }
            let filter = EnvFilter.parse(parts[0].as_str()).unwrap()
            let target = parts[1].as_str()
            let level = Level.parse(parts[2].as_str()).unwrap()
            let expected = parts[3].as_str() == "true"
            assert_eq(filter.matches(level, target), expected)
        }
        println("ok filters")
    } else if mode.as_str() == "formats" {
        let text = io.read_to_string(args[2].as_str()).unwrap()
        for line in text.lines() {
            let trimmed = line.trim()
            if trimmed.len() == 0 {
                continue
            }
            let mut parts = List<String>.new()
            for p in trimmed.split("|") {
                parts.push(p.to_string())
            }
            let nanos = i64.parse(parts[0].as_str()).unwrap()
            let level = Level.parse(parts[1].as_str()).unwrap()
            let rec = Record.with_timestamp(nanos, level, parts[2].as_str(), parts[3].as_str())
            assert_eq(format_compact(&rec).as_str(), parts[4].as_str())
            assert_eq(format_json(&rec).as_str(), parts[5].as_str())
        }
        println("ok formats")
    } else if mode.as_str() == "env_spans" {
        let mem = MemorySink.new(FormatKind.Json)
        let logger = Logger.with_sink(mem.clone())
        assert(logger.enabled(Level.Debug, "http.server"))
        assert(!logger.enabled(Level.Debug, "app"))

        let root = logger.span_on("req", "http.server").int("id", 99)
        let h = root.spawn(|s: Span| {
            task.yield()
            s.debug("in worker")
        })
        h.join()

        assert_eq(mem.len(), 1)
        let line = mem.lines()[0].clone()
        assert(line.contains("\"message\":\"in worker\""))
        assert(line.contains("\"id\":99"))

        // Compile-time disabled path
        let mut hit = false
        if level_enabled(COMPTIME_MAX, LEVEL_DEBUG) {
            hit = true
        }
        assert(!hit)
        println("ok env_spans")
    } else if mode.as_str() == "rolling_async" {
        let base = args[2].as_str()
        let rolling = RollingFileSink.new(base, 64, 2, FormatKind.Compact)
        let nb = NonBlockingSink.new(rolling, 32)
        let logger = Logger.builder().level(Level.Info).target("job").sink(nb.clone()).build()
        let mut i: i64 = 0
        while i < 6 {
            logger.info_event("tick").int("i", i).send()
            i = i + 1
        }
        nb.shutdown()
        assert_eq(nb.dropped_count(), 0)
        assert(fs.exists(base))
        assert(fs.exists(format("{base}.1").as_str()))
        println("ok rolling_async")
    }
}
"""


def run_driver(driver: Path, args: list[str], cwd: Path | None = None) -> subprocess.CompletedProcess:
    env = os.environ.copy()
    env["BURDIN_PACKAGES"] = str(PACKAGES)
    return subprocess.run(
        [str(driver), *args],
        cwd=str(cwd) if cwd else str(ROOT),
        env=env,
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )


def main() -> int:
    driver = harness.require_burdin()
    pkg = PACKAGES / "log"

    # 1. Package unit tests (debug and release)
    for flag in ([], ["--release"]):
        label = "release" if flag else "debug"
        res = run_driver(driver, ["test", str(pkg), *flag])
        check(
            res.returncode == 0,
            f"burdin test packages/log ({label}) failed:\n{res.stdout}\n{res.stderr}",
        )

    # 2. Fixture-driven conformance program using implicit `use log`
    with tempfile.TemporaryDirectory(prefix="burdin-log-check-") as td:
        tmp = Path(td)
        (tmp / "burdin.toml").write_text(
            '[package]\nname = "log_check"\nversion = "0.1.0"\nedition = "2027"\n',
            encoding="utf-8",
        )
        (tmp / "src").mkdir()
        (tmp / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")

        out_bin = tmp / ("log_check.exe" if sys.platform == "win32" else "log_check")
        build = run_driver(driver, ["build", str(tmp), "-o", str(out_bin)])
        check(
            build.returncode == 0,
            f"conformance driver build failed:\n{build.stdout}\n{build.stderr}",
        )
        if build.returncode == 0:
            lockfile = (tmp / "burdin.lock").read_text(encoding="utf-8") if (tmp / "burdin.lock").exists() else ""
            check(
                'name = "log"' in lockfile and 'source = "official"' in lockfile,
                f"burdin.lock missing official pin for log:\n{lockfile}",
            )

            for mode, arg, extra_env in [
                ("filters", str(FIXTURES / "filters.txt"), {}),
                ("formats", str(FIXTURES / "formats.txt"), {}),
                ("env_spans", "", {"BURDIN_LOG": "info,http=debug"}),
                ("rolling_async", str(tmp / "app.log"), {}),
            ]:
                cmd = [str(out_bin), mode] + ([arg] if arg else [])
                run_env = os.environ.copy()
                run_env.update(extra_env)
                r = subprocess.run(cmd, env=run_env, capture_output=True, text=True, encoding="utf-8")
                check(
                    r.returncode == 0 and f"ok {mode}" in r.stdout,
                    f"mode {mode} failed (rc={r.returncode}):\nstdout: {r.stdout}\nstderr: {r.stderr}",
                )

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        print(f"check_log: {len(problems)}/{checks} checks failed", file=sys.stderr)
        return 1
    print(f"check_log: {checks}/{checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
