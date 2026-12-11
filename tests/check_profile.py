#!/usr/bin/env python3
"""Conformance tests for `burdin profile` (`spec/profile.md`, issue #1348)."""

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
    exe = "burdin.exe" if sys.platform == "win32" else "burdin"
    for profile in ("ci", "debug", "release"):
        candidate = ROOT / "target" / profile / exe
        if candidate.is_file():
            return candidate
    raise SystemExit("burdin driver not found in target/{ci,debug,release}")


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
    src = tmp / "hot_cold.bd"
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
    assert res.returncode == 0, f"burdin profile failed:\n{res.stderr}"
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
            env={"BURDIN_PROFILE_BACKEND": "sigprof"},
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
    src = tmp / "generics.bd"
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
    assert "spin<i64>" in text, f"expected Burdin generic syntax `spin<i64>` in:\n{text}"


def check_tasks(tmp: Path) -> None:
    src = tmp / "tasks.bd"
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
    env = {"BURDIN_PROFILE_BACKEND": "sigprof"} if sys.platform.startswith("linux") else None
    res = run_profile([str(src), "-O0", "--format", "folded", "-o", str(folded_path)], cwd=tmp, env=env)
    assert res.returncode == 0, f"tasks profile failed:\n{res.stderr}"
    text = folded_path.read_text()
    assert "burdin_rt_ctx_entry" not in text, f"scheduler frame leaked into task stack:\n{text}"
    assert "work_a" in text or "work_b" in text, f"expected task work functions in:\n{text}"


def check_perf_data(tmp: Path) -> None:
    perf_txt = tmp / "sample.perf.txt"
    perf_txt.write_text(
        """\
myapp 1234 100.001: 1 cpu-clock:
\t401000 burdin.hot+0x14 (/tmp/myapp)
\t401200 burdin.main+0x20 (/tmp/myapp)

myapp 1234 100.002: 1 cpu-clock:
\t401000 burdin.hot+0x14 (/tmp/myapp)
\t401200 burdin.main+0x20 (/tmp/myapp)

"""
    )
    out = tmp / "from_perf.folded"
    res = run_profile(["--perf-data", str(perf_txt), "--format", "folded", "-o", str(out)], cwd=tmp)
    assert res.returncode == 0, f"--perf-data failed:\n{res.stderr}"
    assert out.read_text().strip() == "main;hot 2", f"unexpected --perf-data output: {out.read_text()!r}"


def main() -> None:
    with tempfile.TemporaryDirectory(prefix="burdin_profile_test_") as d:
        tmp = Path(d)
        check_hot_cold(tmp)
        check_generics(tmp)
        check_tasks(tmp)
        check_perf_data(tmp)
    print("check_profile.py: all checks passed")


if __name__ == "__main__":
    main()
