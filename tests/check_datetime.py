#!/usr/bin/env python3
"""Checks the `datetime` official package (stage 3, issue #566).

Runs:
  * `burdin test packages/datetime` (debug and --release)
  * Fixture-driven conformance driver using `use datetime` and `use json`
    (verifying implicit official-package resolution, `burdin.lock` pinning with
    `source = "official"`, RFC 3339 / RFC 2822 / DST disambiguation fixtures,
    and JSON serialization round-trips of all datetime types).
"""

import subprocess
import sys
import tempfile
from pathlib import Path

import harness

ROOT = harness.ROOT
PACKAGES = ROOT / "packages"
FIXTURES = harness.TESTS / "datetime"

problems = []
checks = 0


def check(condition: bool, message: str) -> None:
    global checks
    checks += 1
    if not condition:
        problems.append(message)


PROGRAM = r"""use datetime.{
    CalendarDuration,
    Date,
    DateTime,
    Disambiguation,
    OffsetDateTime,
    Time,
    TimeZone,
    ZonedDateTime,
    check_format,
    parse_iso_datetime,
    parse_rfc2822,
    parse_rfc3339,
}
use json

const CHECKED_FMT: str = check_format("%Y-%m-%d %H:%M:%S %z")

struct Event : Serialize, Deserialize, Eq, Debug {
    name: String,
    day: Date,
    at: Time,
    civil: DateTime,
    utc: OffsetDateTime,
    zoned: ZonedDateTime,
    span: CalendarDuration,
}

fn main() {
    let args = env.args()
    let mode = args[1]

    if mode.as_str() == "rfc3339" {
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
            let parsed = parse_rfc3339(parts[0].as_str()).unwrap()
            let utc_str = format("{}", parsed.to_utc())
            assert_eq(utc_str, parts[1])
        }
        println("ok rfc3339")
    } else if mode.as_str() == "rfc2822" {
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
            let parsed = parse_rfc2822(parts[0].as_str()).unwrap()
            let utc_str = format("{}", parsed.to_utc())
            assert_eq(utc_str, parts[1])
        }
        println("ok rfc2822")
    } else if mode.as_str() == "dst" {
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
            let tz = TimeZone.get(parts[0].as_str()).unwrap()
            let dt = parse_iso_datetime(parts[1].as_str()).unwrap()
            let disambig = match parts[2].as_str() {
                "compatible" => Disambiguation.Compatible,
                "earlier" => Disambiguation.Earlier,
                "later" => Disambiguation.Later,
                "reject" => Disambiguation.Reject,
                _ => panic("unknown disambiguation"),
            }
            let zdt = dt.in_tz(tz, disambig).unwrap()
            assert_eq(format("{}", zdt), parts[3])
        }
        println("ok dst")
    } else if mode.as_str() == "serde" {
        let ny = TimeZone.get("America/New_York").unwrap()
        let ev = Event {
            name: String.from("launch"),
            day: Date.new(2026, 12, 10).unwrap(),
            at: Time.hms(18, 15, 24).unwrap(),
            civil: DateTime.from_ymd_hms(2026, 12, 10, 18, 15, 24).unwrap(),
            utc: parse_rfc3339("2026-12-10T17:15:24Z").unwrap(),
            zoned: DateTime.from_ymd_hms(2026, 3, 8, 3, 30, 0).unwrap().in_tz(ny, Disambiguation.Reject).unwrap(),
            span: CalendarDuration.from_days(2).with_hours(3),
        }
        let encoded = json.to_string(&ev).unwrap()
        let decoded = json.from_str<Event>(encoded.as_str()).unwrap()
        assert_eq(decoded, ev)
        let formatted = ev.utc.format_with(CHECKED_FMT).unwrap()
        assert_eq(formatted, String.from("2026-12-10 17:15:24 +0000"))
        println("ok serde")
    }
}
"""


def run_driver(driver: Path, args: list[str], cwd: Path | None = None) -> subprocess.CompletedProcess:
    return subprocess.run(
        [str(driver), *args],
        cwd=str(cwd) if cwd else str(ROOT),
        capture_output=True,
        text=True,
        encoding="utf-8",
        errors="replace",
    )


def main() -> int:
    driver = harness.require_burdin()
    pkg = PACKAGES / "datetime"

    # 1. Package unit tests (debug and release)
    for flag in ([], ["--release"]):
        label = "release" if flag else "debug"
        res = run_driver(driver, ["test", str(pkg), *flag])
        check(
            res.returncode == 0,
            f"burdin test packages/datetime ({label}) failed:\n{res.stdout}\n{res.stderr}",
        )

    # 2. Fixture-driven conformance program using implicit `use datetime`
    with tempfile.TemporaryDirectory(prefix="burdin-datetime-check-") as td:
        tmp = Path(td)
        (tmp / "burdin.toml").write_text(
            '[package]\nname = "dt_check"\nversion = "0.1.0"\nedition = "2027"\n',
            encoding="utf-8",
        )
        (tmp / "src").mkdir()
        (tmp / "src" / "main.bd").write_text(PROGRAM, encoding="utf-8")

        out_bin = tmp / ("dt_check.exe" if sys.platform == "win32" else "dt_check")
        build = run_driver(driver, ["build", str(tmp), "-o", str(out_bin)])
        check(
            build.returncode == 0,
            f"conformance driver build failed:\n{build.stdout}\n{build.stderr}",
        )
        if build.returncode == 0:
            lockfile = (tmp / "burdin.lock").read_text(encoding="utf-8") if (tmp / "burdin.lock").exists() else ""
            check(
                'name = "datetime"' in lockfile and 'source = "official"' in lockfile,
                f"burdin.lock missing official pin for datetime:\n{lockfile}",
            )

            for mode, fixture in [
                ("rfc3339", str(FIXTURES / "rfc3339.txt")),
                ("rfc2822", str(FIXTURES / "rfc2822.txt")),
                ("dst", str(FIXTURES / "dst_transitions.txt")),
                ("serde", ""),
            ]:
                cmd = [str(out_bin), mode] + ([fixture] if fixture else [])
                r = subprocess.run(cmd, capture_output=True, text=True, encoding="utf-8")
                check(
                    r.returncode == 0 and f"ok {mode}" in r.stdout,
                    f"mode {mode} failed (rc={r.returncode}):\nstdout: {r.stdout}\nstderr: {r.stderr}",
                )

    if problems:
        for p in problems:
            print(f"FAIL: {p}", file=sys.stderr)
        print(f"check_datetime: {len(problems)}/{checks} checks failed", file=sys.stderr)
        return 1
    print(f"check_datetime: {checks}/{checks} checks passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
