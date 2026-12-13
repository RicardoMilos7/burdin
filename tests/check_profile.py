#!/usr/bin/env python3
"""Conformance tests for `carrot profile` (`spec/profile.md`, issue #1348)."""

import json
import os
import re
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def find_driver() -> Path:
    exe = "carrot.exe" if sys.platform == "win32" else "carrot"
    for profile in ("ci", "debug", "release"):
        candidate = ROOT / "target" / profile / exe
        if candidate.is_file():
            return candidate
    raise SystemExit("carrot driver not found in target/{ci,debug,release}")


DRIVER = find_driver()


def run_profile(args: list[str], cwd: Path, env: dict[str, str] | None = None) -> subprocess.CompletedProcess[str]:
    merged = os.environ.copy()
    if env:
        merged.update(env)
    return subprocess.run(
        [str(DRIVER), "profile", *args],
        cwd=cwd,
        env=merged,
        text=True,
        capture_output=True,
        timeout=120,
    )


def parse_folded(text: str) -> list[tuple[list[str], int]]:
    out = []
    for line in text.strip().splitlines():
        m = re.match(r"^(.+) (\d+)$", line)
        assert m, f"invalid folded line: {line!r}"
        out.append((m.group(1).split(";"), int(m.group(2))))
    return out


def check_hot_cold(tmp: Path) -> None:
    src = tmp / "hot_cold.ct"
    src.write_text(
        """\
fn cold(n: i64): i64 {
    return n + 1
}

fn hot(iters: i64): i64 {
    let mut acc: i64 = 0
    let mut i: i64 = 0
    while i < iters {
        acc = (acc * 1103515245 + 12345) ^ i
        i += 1
    }
    return acc
}

fn main() {
    let a = cold(41)
    let b = hot(80_000_000)
    println("{a} {b}")
}
"""
    )

    # 1. Default backend (perf_event_open on Linux if permitted, else sigprof; sigprof on macOS; thread on Windows)
    folded_path = tmp / "hot.folded"
    res = run_profile([str(src), "-O0", "--format", "folded", "-o", str(folded_path)], cwd=tmp)
    assert res.returncode == 0, f"carrot profile failed:\n{res.stderr}"
    stacks = parse_folded(folded_path.read_text())
    total = sum(c for _, c in stacks)
    hot_samples = sum(c for frames, c in stacks if any("hot" in f for f in frames))
    assert total >= 5, f"expected >= 5 samples, got {total}\nstderr:\n{res.stderr}"
    assert hot_samples * 2 >= total, f"expected `hot` to have >= 50% of samples ({hot_samples}/{total})\nstacks: {stacks}"

    # 2. Forced SIGPROF fallback on Linux
    if sys.platform.startswith("linux"):
        fb_path = tmp / "hot_sigprof.folded"
        res_fb = run_profile(
            [str(src), "--format", "folded", "-o", str(fb_path)],
            cwd=tmp,
            env={"CARROT_PROFILE_BACKEND": "sigprof"},
        )
        assert res_fb.returncode == 0, f"sigprof fallback failed:\n{res_fb.stderr}"
        assert "backend: sigprof" in res_fb.stderr, f"expected sigprof backend in stderr:\n{res_fb.stderr}"
        fb_stacks = parse_folded(fb_path.read_text())
        assert sum(c for _, c in fb_stacks) >= 5, "sigprof fallback captured too few samples"

    # 3. Validate SVG, Speedscope JSON, and pprof formats
    svg_path = tmp / "hot.svg"
    res_svg = run_profile([str(src), "-O0", "--format", "svg", "-o", str(svg_path)], cwd=tmp)
    assert res_svg.returncode == 0, f"svg failed:\n{res_svg.stderr}"
    svg_text = svg_path.read_text()
    root = ET.fromstring(svg_text)
    assert root.tag.endswith("svg"), f"unexpected SVG root tag: {root.tag}"
    assert "searchPrompt" in svg_text and "hot" in svg_text

    ss_path = tmp / "hot.speedscope.json"
    res_ss = run_profile([str(src), "-O0", "--format", "speedscope", "-o", str(ss_path)], cwd=tmp)
    assert res_ss.returncode == 0, f"speedscope failed:\n{res_ss.stderr}"
    ss = json.loads(ss_path.read_text())
    assert ss["$schema"] == "https://www.speedscope.app/file-format-schema.json"
    assert len(ss["shared"]["frames"]) > 0
    assert len(ss["profiles"]) > 0

    pb_path = tmp / "hot.pb"
    res_pb = run_profile([str(src), "-O0", "--format", "pprof", "-o", str(pb_path)], cwd=tmp)
    assert res_pb.returncode == 0, f"pprof failed:\n{res_pb.stderr}"
    pb_bytes = pb_path.read_bytes()
    assert b"samples" in pb_bytes and b"count" in pb_bytes and b"hot" in pb_bytes


def check_generics(tmp: Path) -> None:
    src = tmp / "generics.ct"
    src.write_text(
        """\
fn spin<T>(seed: i64, iters: i64): i64 {
    let mut acc: i64 = seed
    let mut i: i64 = 0
    while i < iters {
        acc = (acc * 1664525 + 1013904223) ^ i
        i += 1
    }
    return acc
}

fn main() {
    let r = spin<i64>(1, 80_000_000)
    println("{r}")
}
"""
    )
    folded_path = tmp / "gen.folded"
    res = run_profile([str(src), "-O0", "--format", "folded", "-o", str(folded_path)], cwd=tmp)
    assert res.returncode == 0, f"generics profile failed:\n{res.stderr}"
    text = folded_path.read_text()
    assert "spin<i64>" in text, f"expected Carrot generic syntax `spin<i64>` in:\n{text}"


def check_tasks(tmp: Path) -> None:
    src = tmp / "tasks.ct"
    src.write_text(
        """\
use std.task

fn work_a(iters: i64): i64 {
    let mut acc: i64 = 1
    let mut i: i64 = 0
    while i < iters {
        acc = (acc * 1103515245 + 12345) ^ i
        i += 1
    }
    return acc
}

fn work_b(iters: i64): i64 {
    let mut acc: i64 = 2
    let mut i: i64 = 0
    while i < iters {
        acc = (acc * 1664525 + 1013904223) ^ i
        i += 1
    }
    return acc
}

fn main() {
    let a = task.spawn(|| work_a(60_000_000))
    let b = task.spawn(|| work_b(60_000_000))
    let ra = a.join()
    let rb = b.join()
    println("{ra} {rb}")
}
"""
    )
    folded_path = tmp / "tasks.folded"
    env = {"CARROT_PROFILE_BACKEND": "sigprof"} if sys.platform.startswith("linux") else None
    res = run_profile([str(src), "-O0", "--format", "folded", "-o", str(folded_path)], cwd=tmp, env=env)
    assert res.returncode == 0, f"tasks profile failed:\n{res.stderr}"
    text = folded_path.read_text()
    assert "carrot_rt_ctx_entry" not in text, f"scheduler frame leaked into task stack:\n{text}"
    assert "work_a" in text or "work_b" in text, f"expected task work functions in:\n{text}"


def check_duration_freq_and_stacks(tmp: Path) -> None:
    """Regression test for #1455: controlled duration, --freq scaling, and multi-frame stack walking."""
    src = tmp / "controlled.ct"
    src.write_text(
        """\
use std.time

fn hot_leaf(deadline_ms: u64): i64 {
    let t0 = time.Instant.now()
    let mut acc: i64 = 1
    while t0.elapsed().as_millis() < deadline_ms {
        let mut i: i64 = 0
        while i < 50_000 {
            acc = (acc * 1103515245 + 12345) ^ i
            i += 1
        }
    }
    return acc
}

fn middle_frame(ms: u64): i64 {
    return hot_leaf(ms) + 1
}

fn main() {
    let r = middle_frame(250)
    println("{r}")
}
"""
    )
    low_path = tmp / "low_freq.folded"
    res_low = run_profile([str(src), "-O0", "--freq", "100", "--format", "folded", "-o", str(low_path)], cwd=tmp)
    assert res_low.returncode == 0, f"low freq profile failed:\n{res_low.stderr}"
    low_stacks = parse_folded(low_path.read_text())
    low_total = sum(c for _, c in low_stacks)

    high_path = tmp / "high_freq.folded"
    res_high = run_profile([str(src), "-O0", "--freq", "999", "--format", "folded", "-o", str(high_path)], cwd=tmp)
    assert res_high.returncode == 0, f"high freq profile failed:\n{res_high.stderr}"
    high_stacks = parse_folded(high_path.read_text())
    high_total = sum(c for _, c in high_stacks)
    hot_samples = sum(c for frames, c in high_stacks if any("hot_leaf" in f for f in frames))
    deep_samples = sum(
        c for frames, c in high_stacks if any("middle_frame" in f for f in frames) and any("hot_leaf" in f for f in frames)
    )

    assert high_total >= 50, f"expected >= 50 samples for 250ms @ 999Hz, got {high_total}\nstderr:\n{res_high.stderr}"
    assert high_total > low_total * 2, (
        f"expected 999Hz ({high_total}) to capture >2x more samples than 100Hz ({low_total})"
    )
    assert hot_samples * 2 >= high_total, (
        f"expected `hot_leaf` to have >= 50% of samples ({hot_samples}/{high_total})\nstacks: {high_stacks}"
    )
    assert deep_samples * 2 >= high_total, (
        f"expected multi-frame `middle_frame;...;hot_leaf` stacks ({deep_samples}/{high_total})\nstacks: {high_stacks}"
    )


def check_idle_threads_excluded(tmp: Path) -> None:
    """Regression test for #1455: idle/waiting threads must not dominate busy work."""
    src = tmp / "idle_busy.ct"
    src.write_text(
        """\
use std.task
use std.time

fn busy_work(ms: u64): i64 {
    let t0 = time.Instant.now()
    let mut acc: i64 = 1
    while t0.elapsed().as_millis() < ms {
        let mut i: i64 = 0
        while i < 50_000 {
            acc = (acc * 1103515245 + 12345) ^ i
            i += 1
        }
    }
    return acc
}

fn idle_wait(): i64 {
    time.sleep(time.Duration.from_millis(260))
    return 0
}

fn main() {
    let s1 = task.spawn(|| idle_wait())
    let s2 = task.spawn(|| idle_wait())
    let s3 = task.spawn(|| idle_wait())
    let b = task.spawn(|| busy_work(250))
    let r = b.join()
    let _ = s1.join()
    let _ = s2.join()
    let _ = s3.join()
    println("{r}")
}
"""
    )
    folded_path = tmp / "idle_busy.folded"
    env = {"CARROT_PROFILE_BACKEND": "sigprof"} if sys.platform.startswith("linux") else None
    res = run_profile([str(src), "-O0", "--freq", "999", "--format", "folded", "-o", str(folded_path)], cwd=tmp, env=env)
    assert res.returncode == 0, f"idle_busy profile failed:\n{res.stderr}"
    stacks = parse_folded(folded_path.read_text())
    total = sum(c for _, c in stacks)
    busy_samples = sum(c for frames, c in stacks if any("busy_work" in f for f in frames))
    assert total >= 50, f"expected >= 50 samples, got {total}\nstderr:\n{res.stderr}"
    assert busy_samples * 2 >= total, (
        f"expected `busy_work` to dominate over idle threads ({busy_samples}/{total})\nstacks: {stacks}"
    )


def check_bench_and_test(tmp: Path) -> None:
    """Regression test for #1455: `carrot profile --bench` and `--test` capture samples."""
    src = tmp / "bench_test.ct"
    src.write_text(
        """\
use std.time

fn hot_work(ms: u64): i64 {
    let t0 = time.Instant.now()
    let mut acc: i64 = 1
    while t0.elapsed().as_millis() < ms {
        let mut i: i64 = 0
        while i < 20_000 {
            acc = (acc * 1103515245 + 12345) ^ i
            i += 1
        }
    }
    return acc
}

bench "hot work benchmark" {
    let _ = hot_work(10)
}

test "hot work test" {
    let r = hot_work(200)
    assert(r != 0)?
}
"""
    )
    bench_out = tmp / "bench.folded"
    res_b = run_profile(
        [str(src), "-O0", "--bench", "hot work benchmark", "--format", "folded", "-o", str(bench_out)],
        cwd=tmp,
    )
    assert res_b.returncode == 0, f"--bench profile failed:\n{res_b.stderr}"
    bench_stacks = parse_folded(bench_out.read_text())
    bench_total = sum(c for _, c in bench_stacks)
    bench_hot = sum(c for frames, c in bench_stacks if any("hot_work" in f for f in frames))
    assert bench_total >= 50, f"expected >= 50 samples for --bench, got {bench_total}\nstderr:\n{res_b.stderr}"
    assert bench_hot * 2 >= bench_total, f"expected `hot_work` in --bench ({bench_hot}/{bench_total})\n{bench_stacks}"

    test_out = tmp / "test.folded"
    res_t = run_profile(
        [str(src), "-O0", "--test", "hot work test", "--format", "folded", "-o", str(test_out)],
        cwd=tmp,
    )
    assert res_t.returncode == 0, f"--test profile failed:\n{res_t.stderr}"
    test_stacks = parse_folded(test_out.read_text())
    test_total = sum(c for _, c in test_stacks)
    test_hot = sum(c for frames, c in test_stacks if any("hot_work" in f for f in frames))
    assert test_total >= 20, f"expected >= 20 samples for --test, got {test_total}\nstderr:\n{res_t.stderr}"
    assert test_hot * 2 >= test_total, f"expected `hot_work` in --test ({test_hot}/{test_total})\n{test_stacks}"


def check_perf_data(tmp: Path) -> None:
    perf_txt = tmp / "sample.perf.txt"
    perf_txt.write_text(
        """\
myapp 1234 100.001: 1 cpu-clock:
\t401000 carrot.hot+0x14 (/tmp/myapp)
\t401200 carrot.main+0x20 (/tmp/myapp)

myapp 1234 100.002: 1 cpu-clock:
\t401000 carrot.hot+0x14 (/tmp/myapp)
\t401200 carrot.main+0x20 (/tmp/myapp)

"""
    )
    out = tmp / "from_perf.folded"
    res = run_profile(["--perf-data", str(perf_txt), "--format", "folded", "-o", str(out)], cwd=tmp)
    assert res.returncode == 0, f"--perf-data failed:\n{res.stderr}"
    assert out.read_text().strip() == "main;hot 2", f"unexpected --perf-data output: {out.read_text()!r}"


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="carrot_profile_test_") as d:
        tmp = Path(d)
        check_hot_cold(tmp)
        check_duration_freq_and_stacks(tmp)
        check_idle_threads_excluded(tmp)
        check_bench_and_test(tmp)
        check_generics(tmp)
        check_tasks(tmp)
        check_perf_data(tmp)
    print("check_profile.py: all checks passed")


if __name__ == "__main__":
    main()
