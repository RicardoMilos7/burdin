#!/usr/bin/env python3
"""Black-box check for `burdin test --mutate` (issue #1226)."""

import json
import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BURDIN = ROOT / "target" / "debug" / ("burdin.exe" if os.name == "nt" else "burdin")


def run_burdin(*args: str, cwd: Path | None = None) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    return subprocess.run(
        [str(BURDIN), *args],
        cwd=cwd or ROOT,
        capture_output=True,
        text=True,
        env=env,
    )


def main() -> int:
    if not BURDIN.exists():
        print(f"error: {BURDIN} does not exist; build with `cargo build --bin burdin`", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory(prefix="burdin-mutate-") as tmp:
        pkg = Path(tmp) / "m"
        (pkg / "src").mkdir(parents=True)
        (pkg / "burdin.toml").write_text('[package]\nname = "m"\nversion = "0.1.0"\n', encoding="utf-8")

        # 1. Function with an untested boundary (`a < b` vs `a <= b`) -> mutant survives.
        (pkg / "src" / "main.bd").write_text(
            """fn is_smaller(a: i32, b: i32): bool {
    a < b
}

#[no_mutate]
fn ignored_helper(x: i32): i32 {
    x + 1
}

test "non-boundary check" {
    assert(is_smaller(1, 5))?
    assert(!is_smaller(5, 1))?
}
""",
            encoding="utf-8",
        )
        res = run_burdin("test", str(pkg), "--mutate")
        assert res.returncode == 1, f"expected surviving mutant to exit 1, got {res.returncode}\n{res.stdout}\n{res.stderr}"
        assert "survived:" in res.stdout and "`<` -> `<=`" in res.stdout, f"unexpected stdout:\n{res.stdout}"
        assert "mutation score: 0/1 killed" in res.stdout, f"unexpected score:\n{res.stdout}"

        # 2. JSON format check.
        res_json = run_burdin("test", str(pkg), "--mutate", "--format", "json")
        lines = [json.loads(line) for line in res_json.stdout.strip().splitlines() if line.strip()]
        assert len(lines) == 2, f"expected 2 json lines (1 mutant + summary), got {lines}"
        assert lines[0]["from"] == "<" and lines[0]["to"] == "<=" and lines[0]["killed"] is False
        assert lines[1]["event"] == "mutate_finished" and lines[1]["killed"] == 0 and lines[1]["total"] == 1

        # 3. Baseline mode: known survivor passes.
        survivor_line = [l for l in res.stdout.splitlines() if l.startswith("survived:")][0]
        # Extract `<loc> `from` -> `to`` key format
        key = survivor_line.removeprefix("survived:").strip().replace("  ", " ")
        baseline = Path(tmp) / "baseline.txt"
        baseline.write_text(key + "\n", encoding="utf-8")
        res_base = run_burdin("test", str(pkg), "--mutate", "--mutate-baseline", str(baseline))
        assert res_base.returncode == 0, f"expected baseline to pass, got {res_base.returncode}\n{res_base.stdout}\n{res_base.stderr}"

        # 4. Adding a boundary test kills the mutant (`1/1 killed`, exit 0).
        (pkg / "src" / "main.bd").write_text(
            """fn is_smaller(a: i32, b: i32): bool {
    a < b
}

#[no_mutate]
fn ignored_helper(x: i32): i32 {
    x + 1
}

test "non-boundary and boundary check" {
    assert(is_smaller(1, 5))?
    assert(!is_smaller(5, 1))?
    assert(!is_smaller(3, 3))?
}
""",
            encoding="utf-8",
        )
        res_killed = run_burdin("test", str(pkg), "--mutate", "-j", "2")
        assert res_killed.returncode == 0, f"expected all mutants killed, got {res_killed.returncode}\n{res_killed.stdout}\n{res_killed.stderr}"
        assert "mutation score: 1/1 killed (100%)" in res_killed.stdout, f"unexpected stdout:\n{res_killed.stdout}"

        # 5. Extended operators: Option.Some -> Option.None, statement removal, and loop-bound mutation.
        (pkg / "src" / "main.bd").write_text(
            """fn maybe_double(x: i32): Option<i32> {
    let mut sum: i32 = 0
    let mut i: i32 = 0
    while i < 2 {
        sum = sum + x
        i = i + 1
    }
    Option.Some(sum)
}

test "checks option and loop" {
    assert_eq(maybe_double(5), Option.Some(10))?
}
""",
            encoding="utf-8",
        )
        res_ext = run_burdin("test", str(pkg), "--mutate", "-j", "2", "--format", "json")
        ext_lines = [json.loads(l) for l in res_ext.stdout.strip().splitlines() if l.strip()]
        froms = {l.get("from") for l in ext_lines if "from" in l}
        assert "Option.Some(...)" in froms, f"expected Option.Some mutation in {ext_lines}"
        assert "<statement>" in froms, f"expected statement removal mutation in {ext_lines}"
        assert "2" in froms, f"expected loop-bound int mutation in {ext_lines}"

    print("Checked mutation testing (--mutate, #[no_mutate], JSON, --mutate-baseline)")
    print("No problems.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
