#!/usr/bin/env python3
"""End-to-end black-box tests for testing enhancements #1217-#1236."""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BURDIN = ROOT / "target" / "debug" / ("burdin.exe" if os.name == "nt" else "burdin")


def run_burdin(*args: str, env_extra: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    env = os.environ.copy()
    if env_extra:
        env.update(env_extra)
    return subprocess.run([str(BURDIN), *args], capture_output=True, text=True, env=env)


def main() -> int:
    if not BURDIN.exists():
        print(f"error: {BURDIN} does not exist", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory(prefix="burdin-testing-") as tmp:
        base = Path(tmp)

        # 1. Tags, --tag, --exclude-tag, #[only] + --ci (#1221)
        tags_file = base / "tags.bd"
        tags_file.write_text(
            """#[tag("fast")]
test "fast one" { assert(true)? }

#[tag("slow", "network")]
test "slow net" { assert(true)? }
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(tags_file), "--tag", "fast")
        assert r.returncode == 0 and "1 passed, 0 failed, 1 filtered out" in r.stdout, r.stdout + r.stderr
        r = run_burdin("test", str(tags_file), "--exclude-tag", "slow")
        assert r.returncode == 0 and "1 passed, 0 failed, 1 filtered out" in r.stdout, r.stdout + r.stderr

        only_file = base / "only.bd"
        only_file.write_text(
            """#[only]
test "focused" { assert(true)? }
test "other" { assert(false)? }
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(only_file))
        assert r.returncode == 0 and "1 passed, 0 failed, 1 filtered out" in r.stdout, r.stdout + r.stderr
        r = run_burdin("test", str(only_file), "--ci")
        assert r.returncode == 1 and "#[only]" in r.stderr, r.stdout + r.stderr

        # 2. --sequential, --fail-fast, --shuffle, --seed (#1222, #1227)
        sched_file = base / "sched.bd"
        sched_file.write_text(
            """test "a" { assert(false)? }
test "b" { assert(false)? }
test "c" { assert(true)? }
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(sched_file), "--sequential", "--fail-fast=1")
        assert r.returncode == 1 and "1 failed" in r.stdout and "2 not run" in r.stdout, r.stdout + r.stderr

        seed_file = base / "seed.bd"
        seed_file.write_text(
            """test "reads seed" {
    assert_eq(testing.seed(), 12345 as u64)?
}
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(seed_file), "--seed", "12345", "--shuffle=42")
        assert r.returncode == 0 and "1 passed, 0 failed" in r.stdout, r.stdout + r.stderr

        # 3. Runtime skips, assumptions, #[only_if], #[pass_env], --short, --fail-on-skip (#1230)
        skip_file = base / "skips.bd"
        skip_file.write_text(
            """test "runtime skip" {
    skip("not available")
}

test "assume false" {
    assume(false, "precondition missing")?
    assert(false)?
}

#[only_if(env: "BURDIN_FEATURE_FLAG")]
#[pass_env("BURDIN_FEATURE_FLAG")]
test "env gated" {
    match env.get("BURDIN_FEATURE_FLAG") {
        Option.Some(v) => assert_eq(v, String.from("yes"))?,
        Option.None => assert(false)?,
    }
}

#[long]
test "long test" {
    assert(true)?
}
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(skip_file), "--short")
        assert r.returncode == 0 and "0 passed, 0 failed, 4 skipped" in r.stdout, r.stdout + r.stderr
        r = run_burdin("test", str(skip_file), "--short", "--fail-on-skip")
        assert r.returncode == 1, r.stdout + r.stderr
        r = run_burdin("test", str(skip_file), env_extra={"BURDIN_FEATURE_FLAG": "yes"})
        assert r.returncode == 0 and "2 passed, 0 failed, 2 skipped" in r.stdout, r.stdout + r.stderr

        # 4. #[cases_from("...")] (#1219) and #[files("...")] + assert_golden + --update-golden (#1234)
        data_pkg = base / "datapkg"
        (data_pkg / "src").mkdir(parents=True)
        (data_pkg / "testdata").mkdir(parents=True)
        (data_pkg / "burdin.toml").write_text('[package]\nname = "datapkg"\nversion = "0.1.0"\n', encoding="utf-8")
        (data_pkg / "cases.json").write_text("[[1, 2, 3], [4, 5, 9]]", encoding="utf-8")
        (data_pkg / "testdata" / "a.in").write_text("hello", encoding="utf-8")
        (data_pkg / "testdata" / "b.in").write_text("world", encoding="utf-8")
        (data_pkg / "src" / "main.bd").write_text(
            """use std.path.Path

#[cases_from("cases.json")]
test "from json" (a: i32, b: i32, want: i32) {
    assert_eq(a + b, want)?
}

#[files("testdata/*.in")]
test "from files" (p: Path, content: String) {
    assert(content.len() == 5)?
    assert(p.as_str().ends_with(".in"))?
}
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(data_pkg))
        assert r.returncode == 0 and "4 passed, 0 failed" in r.stdout, r.stdout + r.stderr

        # 5. Doc test `// Output:` and `// Unordered output:` (#1235)
        doc_file = base / "docout.bd"
        doc_file.write_text(
            """/// Prints greeting.
/// ```
/// println("hello")
/// println("world")
/// // Output:
/// // hello
/// // world
/// ```
fn greet() {}

/// Unordered output.
/// ```
/// println("b")
/// println("a")
/// // Unordered output:
/// // a
/// // b
/// ```
fn unordered() {}
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(doc_file), "--doc")
        assert r.returncode == 0 and "2 passed, 0 failed" in r.stdout, r.stdout + r.stderr

        # 6. `burdin fmt` handles `#[...]` on `test` and `group "name" { ... }` (#1217, #1228)
        fmt_file = base / "fmt_test.bd"
        fmt_file.write_text(
            '#[tag("a")]\ngroup "g" {\n    #[ignore("later")]\n    test "t" {\n        assert(true)?\n    }\n}\n',
            encoding="utf-8",
        )
        r = run_burdin("fmt", "--check", str(fmt_file))
        assert r.returncode == 0, f"burdin fmt --check failed:\n{r.stdout}\n{r.stderr}"

    print("Checked all testing enhancements (#1217-#1236)")
    print("No problems.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
