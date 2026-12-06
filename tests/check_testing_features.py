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

        # 7. TOML `#[cases_from("cases.toml")]` (#1219) and `List<u8>` in `#[files]` (#1234)
        (base / "cases.toml").write_text(
            '[[cases]]\nname = "small"\na = 2\nb = 3\nwant = 5\n\n[[cases]]\nname = "zero"\na = 0\nb = 9\nwant = 9\n',
            encoding="utf-8",
        )
        (base / "raw.bin").write_bytes(b"\x01\x02\xff\x00")
        toml_bin = base / "toml_and_bytes.bd"
        toml_bin.write_text(
            """#[cases_from("cases.toml")]
test "toml add" (a: i32, b: i32, want: i32) {
    assert_eq(a + b, want)?
}

#[files("*.bin")]
test "binary fixture" (data: List<u8>) {
    assert_eq(data.len(), 4)?
    assert_eq(data[0], 1 as u8)?
    assert_eq(data[2], 255 as u8)?
}
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(toml_bin))
        assert r.returncode == 0 and "3 passed, 0 failed" in r.stdout, r.stdout + r.stderr

        # 8. `[test]` in `burdin.toml` + `#[only_if(feature: ...)]` (#1221, #1227, #1230)
        cfg_pkg = base / "cfg_pkg"
        (cfg_pkg / "src").mkdir(parents=True)
        (cfg_pkg / "burdin.toml").write_text(
            """[package]
name = "cfg_pkg"
version = "0.1.0"

[features]
extra = []

[test]
tags = ["unit", "slow"]
exclude-tags = ["slow"]
parallel = false
""",
            encoding="utf-8",
        )
        (cfg_pkg / "src" / "main.bd").write_text(
            """#[tag("unit")]
test "fast one" {
    assert(true)?
}

#[tag("slow")]
test "slow one" {
    assert(true)?
}

#[tag("unt")]
test "typo tag" {
    assert(true)?
}

#[only_if(feature: "extra")]
test "feature gated" {
    assert(true)?
}
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(cfg_pkg))
        assert r.returncode == 0 and "2 passed, 0 failed" in r.stdout, r.stdout + r.stderr
        assert "1 skipped" in r.stdout, f"expected feature-gated test to be skipped:\n{r.stdout}"
        assert "did you mean `unit`" in r.stderr, f"expected tag typo warning:\n{r.stderr}"
        r = run_burdin("test", str(cfg_pkg), "--features", "extra", "--tag", "slow")
        assert r.returncode == 0 and "1 passed, 0 failed" in r.stdout, r.stdout + r.stderr

        # 9. `#[before_all]` / `#[after_all]` process hooks (#1231)
        hooks_file = base / "suite_hooks.bd"
        hooks_file.write_text(
            """#[before_all]
fn setup_suite() {
    let p = std.testing.shared_file("setup.txt")
    match std.fs.write(p.as_str(), "ready".as_bytes()) {
        Result.Ok(()) => {}
        Result.Err(e) => panic(format("{e}").as_str()),
    }
}

#[after_all]
fn teardown_suite() {
    let p = std.testing.shared_file("setup.txt")
    assert(std.fs.exists(p.as_str()))
}

test "reads before_all file" {
    let p = std.testing.shared_file("setup.txt")
    let bytes = std.fs.read(p.as_str())?
    assert_eq(String.from_utf8_lossy(bytes.as_slice()), String.from("ready"))?
}
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(hooks_file))
        assert r.returncode == 0 and "1 passed, 0 failed" in r.stdout, r.stdout + r.stderr

        # 10. Subtest JSON events & JUnit XML nested testcases (#1229)
        sub_file = base / "subtests_report.bd"
        sub_file.write_text(
            """use std.testing.TestContext

test "parent" (mut t: TestContext) {
    t.run("ok_child", || { assert_eq(1 + 1, 2)?; Result.Ok(()) })
    t.run("bad_child", || { assert_eq(1, 2)?; Result.Ok(()) })
}
""",
            encoding="utf-8",
        )
        junit_out = base / "subtests.xml"
        r = run_burdin("test", str(sub_file), "--format", "json", "--junit", str(junit_out))
        assert r.returncode == 1
        assert '"event":"subtest_passed"' in r.stdout and '"subtest":"ok_child"' in r.stdout, r.stdout
        assert '"event":"subtest_failed"' in r.stdout and '"subtest":"bad_child"' in r.stdout, r.stdout
        xml_text = junit_out.read_text(encoding="utf-8")
        assert 'name="parent/ok_child"' in xml_text and 'name="parent/bad_child"' in xml_text, xml_text

        # 11. Doc-test `--update-golden` rewrites `/// // Output:` in place (#1235)
        upd_doc = base / "update_doc.bd"
        upd_doc.write_text(
            """/// Demo.
/// ```
/// println("fresh")
/// // Output:
/// // stale
/// ```
fn demo() {}
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(upd_doc), "--doc", "--update-golden")
        assert r.returncode == 0 and "1 passed, 0 failed" in r.stdout, r.stdout + r.stderr
        assert "// fresh" in upd_doc.read_text(encoding="utf-8")
        r = run_burdin("test", str(upd_doc), "--doc")
        assert r.returncode == 0 and "1 passed, 0 failed" in r.stdout, r.stdout + r.stderr

        # 12. Property shrinking + regression file (#1223)
        prop_shrink = base / "prop_shrink.bd"
        prop_shrink.write_text(
            """#[property(cases: 50)]
test "shrinks to 10" (n: u64) {
    assert(n < 10)?
}
""",
            encoding="utf-8",
        )
        r = run_burdin("test", str(prop_shrink), "--seed", "42")
        assert r.returncode == 1, r.stdout + r.stderr
        assert "n=10" in r.stdout + r.stderr, f"expected counterexample shrunk to n=10:\n{r.stdout}\n{r.stderr}"
        reg_file = base / "regressions" / "shrinks_to_10.txt"
        assert reg_file.exists() and reg_file.read_text(encoding="utf-8").strip(), "expected regression seed saved"

    print("Checked all testing enhancements (#1217-#1236)")
    print("No problems.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
