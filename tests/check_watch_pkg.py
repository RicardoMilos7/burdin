#!/usr/bin/env python3
"""Checks the `watch` official package (stage 3, issue #592).

Runs:
  * `burdin test packages/watch` (debug and --release)
  * Fixture-driven conformance driver using `use watch` (verifying implicit
    official-package resolution, `burdin.lock` pinning with `source = "official"`,
    debounce and rename-pairing fixtures, and live native + poll watching).
"""

import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "watch_pkg"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use watch.{
    Backend,
    Config,
    Debouncer,
    Event,
    EventKind,
    RawEvent,
    RawEventKind,
    RenamePairer,
    WatchMode,
    watch_with,
}
use std.channel.{Channel, TryRecv}
use std.fs.{create_dir, remove_file, rename, write}
use std.time.{Duration, Instant, sleep}

fn parse_kind(s: str): EventKind {
    if s == "create" {
        EventKind.Create
    } else if s == "modify" {
        EventKind.Modify
    } else if s == "remove" {
        EventKind.Remove
    } else if s == "rename" {
        EventKind.Rename
    } else if s == "metadata" {
        EventKind.Metadata
    } else {
        EventKind.Other
    }
}

fn kind_name(k: EventKind): str {
    match k {
        EventKind.Create => "create",
        EventKind.Modify => "modify",
        EventKind.Remove => "remove",
        EventKind.Rename => "rename",
        EventKind.Metadata => "metadata",
        EventKind.Other => "other",
    }
}

fn parse_u32(s: str): u32 {
    let mut n: u32 = 0
    for ch in s.chars() {
        let d = (ch as u32) - ('0' as u32)
        n = n * 10 + d
    }
    n
}

fn wait_for<F: Fn(&Event): bool>(ch: &Channel<Event>, timeout: Duration, pred: F): bool {
    let start = Instant.now()
    while start.elapsed() < timeout {
        match ch.try_recv() {
            TryRecv.Value(ev) => {
                let ok = pred(&ev)
                if ok {
                    return true
                }
            },
            TryRecv.Empty => sleep(Duration.from_millis(10)),
            TryRecv.Closed => return false,
        }
    }
    false
}

fn main() {
    let args = env.args()
    let mode = args[1]

    if mode.as_str() == "debounce" {
        let text = io.read_to_string(args[2].as_str()).unwrap()
        let t0 = Instant.now()
        let t_flush = t0.checked_add(Duration.from_millis(200)).unwrap()
        for line in text.lines() {
            let trimmed = line.trim()
            if trimmed.len() == 0 || trimmed.starts_with("#") {
                continue
            }
            let mut parts = List<String>.new()
            for p in trimmed.split("|") {
                parts.push(p.to_string())
            }
            let mut d = Debouncer.new(Duration.from_millis(50))
            let mut step: u64 = 0
            for tok in parts[0].as_str().split(",") {
                let ts = t0.checked_add(Duration.from_millis(step * 5)).unwrap()
                let _ = d.push(
                    Event {
                        kind: parse_kind(tok),
                        path: String.from("/fixture"),
                        from: Option.None,
                    },
                    ts,
                )
                step = step + 1
            }
            let out = d.flush_ready(t_flush)
            if parts[1].as_str() == "NONE" {
                assert_eq(out.len(), 0)
            } else {
                assert_eq(out.len(), 1)
                assert_eq(kind_name(out[0].kind), parts[1].as_str())
            }
        }
        println("ok debounce")
    } else if mode.as_str() == "rename" {
        let text = io.read_to_string(args[2].as_str()).unwrap()
        let t0 = Instant.now()
        let t_flush = t0.checked_add(Duration.from_millis(200)).unwrap()
        for line in text.lines() {
            let trimmed = line.trim()
            if trimmed.len() == 0 || trimmed.starts_with("#") {
                continue
            }
            let mut parts = List<String>.new()
            for p in trimmed.split("|") {
                parts.push(p.to_string())
            }
            let mut pairer = RenamePairer.new(Duration.from_millis(50))
            let mut emitted = List<Event>.new()
            if parts[0].len() > 0 {
                let c = parse_u32(parts[1].as_str())
                match pairer.push(RawEvent.with_cookie(RawEventKind.RenameFrom, parts[0].clone(), c, t0)) {
                    Option.Some(ev) => emitted.push(ev),
                    Option.None => {},
                }
            }
            if parts[2].len() > 0 {
                let c = parse_u32(parts[3].as_str())
                match pairer.push(RawEvent.with_cookie(RawEventKind.RenameTo, parts[2].clone(), c, t0)) {
                    Option.Some(ev) => emitted.push(ev),
                    Option.None => {},
                }
            }
            for ev in pairer.flush_expired(t_flush).into_iter() {
                emitted.push(ev)
            }
            assert_eq(emitted.len(), 1)
            assert_eq(kind_name(emitted[0].kind), parts[4].as_str())
            assert_eq(emitted[0].path, parts[5])
            if parts[6].len() > 0 {
                assert_eq(emitted[0].from, Option.Some(parts[6].clone()))
            } else {
                assert(emitted[0].from.is_none())
            }
        }
        println("ok rename")
    } else if mode.as_str() == "live" {
        let dir = args[2].as_str()
        create_dir(dir).unwrap()
        let cfg = Config.default()
            .with_backend(Backend.Auto)
            .with_debounce(Duration.from_millis(20))
        let mut w = watch_with(dir, WatchMode.Recursive, cfg).unwrap()
        let ch = w.events()
        let f1 = format("{}/one.txt", dir)
        let f2 = format("{}/two.txt", dir)
        write(f1.as_str(), "abc".as_bytes()).unwrap()
        assert(wait_for(&ch, Duration.from_secs(2), |e: &Event|: bool {
            e.kind == EventKind.Create && e.path.ends_with("one.txt")
        }))
        sleep(Duration.from_millis(50))
        rename(f1.as_str(), f2.as_str()).unwrap()
        assert(wait_for(&ch, Duration.from_secs(2), |e: &Event|: bool {
            e.kind == EventKind.Rename && e.path.ends_with("two.txt")
        }))
        sleep(Duration.from_millis(50))
        remove_file(f2.as_str()).unwrap()
        assert(wait_for(&ch, Duration.from_secs(2), |e: &Event|: bool {
            e.kind == EventKind.Remove && e.path.ends_with("two.txt")
        }))
        w.close()
        println("ok live")
    } else {
        panic("unknown mode")
    }
}
"""


def run(cmd: list[str], cwd: Path | None = None) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, check=False)


def main() -> int:
    burdin = harness.require_burdin()
    pkg = PACKAGES / "watch"

    for profile in ("debug", "release"):
        cmd = [str(burdin), "test", str(pkg)]
        if profile == "release":
            cmd.append("--release")
        r = run(cmd)
        check(
            r.returncode == 0,
            f"burdin test packages/watch ({profile}) failed:\n{r.stdout}\n{r.stderr}",
        )

    with tempfile.TemporaryDirectory(prefix="burdin-watch-check-") as td:
        work = Path(td)
        (work / "burdin.toml").write_text(
            '[package]\nname = "watch_check"\nversion = "0.1.0"\nedition = "2027"\n',
            encoding="utf-8",
        )
        src = work / "src"
        src.mkdir()
        (src / "main.bd").write_text(PROGRAM, encoding="utf-8")

        exe = work / ("watch_check.exe" if sys.platform == "win32" else "watch_check")
        build = run([str(burdin), "build", str(work), "-o", str(exe)], cwd=work)
        check(
            build.returncode == 0,
            f"conformance driver build failed:\n{build.stdout}\n{build.stderr}",
        )

        lock_path = work / "burdin.lock"
        check(lock_path.exists(), "burdin.lock was not created")
        if lock_path.exists():
            lock_text = lock_path.read_text(encoding="utf-8")
            check('name = "watch"' in lock_text, "burdin.lock missing watch entry")
            check('source = "official"' in lock_text, "burdin.lock missing source = official")

        check(exe.exists(), f"conformance binary not produced at {exe}")
        if exe.exists():
            for mode, fixture in (
                ("debounce", FIXTURES / "debounce_cases.txt"),
                ("rename", FIXTURES / "rename_cases.txt"),
                ("live", work / "live_watch_dir"),
            ):
                r = run([str(exe), mode, str(fixture)], cwd=work)
                check(
                    r.returncode == 0 and f"ok {mode}" in r.stdout,
                    f"conformance mode {mode} failed:\nstdout={r.stdout}\nstderr={r.stderr}",
                )

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        return 1
    print(f"check_watch_pkg: {checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
