#!/usr/bin/env python3
"""Pair Carrot CLI builds on Linux; verify their output and retain raw measurements."""

import argparse
import json
import os
from pathlib import Path
import platform
import re
import statistics
import subprocess
import sys
import tempfile
import time

FIXTURES = Path(__file__).resolve().parent / "fixtures"
PHASE = re.compile(r"^phase (.+?): (\d+(?:\.\d+)?) ms$", re.MULTILINE)


def run_build(argv, env, log):
    """wait4 reports per-build RSS instead of the high-water mark of all earlier children."""
    actions = [
        (os.POSIX_SPAWN_OPEN, 1, str(log), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600),
        (os.POSIX_SPAWN_DUP2, 1, 2),
    ]
    start = time.perf_counter()
    pid = os.posix_spawn(argv[0], argv, env, file_actions=actions)
    _, status, usage = os.wait4(pid, 0)
    elapsed = time.perf_counter() - start
    trace = log.read_text(encoding="utf-8", errors="replace")
    if os.waitstatus_to_exitcode(status):
        raise RuntimeError(f"{argv[0]} build failed:\n{trace}")
    phases = {}
    for name, value in PHASE.findall(trace):
        phases[name] = phases.get(name, 0.0) + float(value)
    return {
        "elapsed_ms": elapsed * 1000,
        "max_rss_kib": usage.ru_maxrss,
        "cpu_ms": (usage.ru_utime + usage.ru_stime) * 1000,
        "phases_ms": phases,
        "log": trace,
    }


def sample(compiler, flags, source, output_expected, jobs, run_dir, seed=None, expected_archives=None):
    run_dir.mkdir()
    env = dict(os.environ, CARROT_HOME=str(run_dir / "home"), CARROT_TARGET_DIR=str(run_dir / "target"),
               CARROT_JOBS=str(jobs))
    executable = run_dir / "program"
    if seed is not None:
        run_build([str(compiler), "build", "--offline", "-v", *flags, str(seed), "-o", str(run_dir / "seed")],
                  env, run_dir / "seed.log")
    argv = [str(compiler), "build", "--offline", "-v", *flags, str(source), "-o", str(executable)]
    results = {}
    for name in ("cold", "warm"):
        results[name] = run_build(argv, env, run_dir / f"{name}.log")
        if expected_archives is not None and name == "cold":
            if "library code `std`" in results[name]["phases_ms"]:
                raise RuntimeError("std was rebuilt after prewarming")
            archives = sorted((run_dir / "home/cache/std/libraries").glob("perf_archive_*.a"))
            if len(archives) != expected_archives:
                raise RuntimeError(f"expected {expected_archives} local archives, found {len(archives)}")
            for archive in archives:
                members = subprocess.check_output(["ar", "t", archive], text=True).splitlines()
                if len(members) != 1:
                    raise RuntimeError(f"{archive.name} has {len(members)} members")
            results[name]["one_member_archives"] = len(archives)
        actual = subprocess.run([executable], env=env, capture_output=True, check=True)
        if actual.stdout != output_expected or actual.stderr:
            raise RuntimeError(f"{compiler} {name} executable output mismatch: stdout={actual.stdout!r}, "
                               f"stderr={actual.stderr!r}, expected stdout={output_expected!r}")
    return results


def paired_metrics(before, after):
    deltas = [100 * (y - x) / x for x, y in zip(before, after, strict=True) if x > 0]
    return {
        "baseline_median": statistics.median(before),
        "candidate_median": statistics.median(after),
        "paired_delta_pct_median": statistics.median(deltas) if deltas else None,
        "paired_delta_pct_range": [min(deltas), max(deltas)] if deltas else None,
    }


def summarize(pairs):
    summary = {}
    for temperature in ("cold", "warm"):
        before = [pair["baseline"][temperature] for pair in pairs]
        after = [pair["candidate"][temperature] for pair in pairs]
        row = {metric: paired_metrics([x[metric] for x in before], [x[metric] for x in after])
               for metric in ("elapsed_ms", "cpu_ms", "max_rss_kib")}
        # Missing phases are not zeros: a cache hit may have skipped the phase entirely.
        common_phases = set.intersection(*(set(x["phases_ms"]) for x in before + after))
        row["phases_ms"] = {
            name: paired_metrics([x["phases_ms"][name] for x in before], [x["phases_ms"][name] for x in after])
            for name in sorted(common_phases)
        }
        summary[temperature] = row
    return summary


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", type=Path, required=True, help="first built Carrot driver")
    parser.add_argument("--candidate", type=Path, required=True, help="second built Carrot driver")
    parser.add_argument("--source", type=Path, default=FIXTURES / "library_build.ct")
    parser.add_argument("--expected", type=Path, default=FIXTURES / "library_build.stdout")
    parser.add_argument("--profile", choices=["debug", "release"], default="release")
    parser.add_argument("--jobs", type=int, default=1, help="CARROT_JOBS for every build")
    parser.add_argument("--pairs", type=int, default=5, help="paired runs, alternating AB/BA")
    parser.add_argument("--prewarm-source", type=Path, help="build this file outside timing in each sample's cache")
    parser.add_argument("--expect-small-archives", type=int,
                        help="check the seeded fixture kept std warm and produced this many one-member archives")
    parser.add_argument("--output", type=Path, required=True, help="new file for JSON results")
    args = parser.parse_args()
    if sys.platform != "linux" or args.pairs < 1 or args.jobs < 1:
        parser.error("Linux is required; --pairs and --jobs must be positive")
    if args.expect_small_archives is not None and (args.expect_small_archives < 1 or args.prewarm_source is None):
        parser.error("--expect-small-archives requires a positive count and --prewarm-source")
    seed = args.prewarm_source.resolve(strict=True) if args.prewarm_source else None
    compilers = {name: getattr(args, name).resolve(strict=True) for name in ("baseline", "candidate")}
    source = args.source.resolve(strict=True)
    expected = args.expected.read_bytes()
    flags = ["--release"] if args.profile == "release" else []
    report = {
        "host": {"os": platform.system(), "kernel": platform.release(), "machine": platform.machine(),
                 "logical_cpus_available": len(os.sched_getaffinity(0))},
        "jobs": args.jobs,
        "profile": args.profile,
        "source": str(source),
        "prewarm_source": str(seed) if seed is not None else None,
        "compilers": {name: {"path": str(path),
                             "version": subprocess.check_output([path, "--version"], text=True).strip()}
                      for name, path in compilers.items()},
        "pairs": [],
    }
    if args.output.exists():
        parser.error("--output must not already exist")
    # Keep one sample's compiler cache live at a time; cold means a fresh Carrot cache, not a cold OS cache.
    for index in range(args.pairs):
        order = tuple(compilers) if index % 2 == 0 else tuple(reversed(compilers))
        pair = {"order": order}
        for name in order:
            with tempfile.TemporaryDirectory(prefix="carrot-driver-perf-") as directory:
                pair[name] = sample(compilers[name], flags, source, expected, args.jobs, Path(directory) / "build",
                                    seed, args.expect_small_archives)
        report["pairs"].append(pair)
    report["summary"] = summarize(report["pairs"])
    with args.output.open("x", encoding="utf-8") as result:
        json.dump(report, result, indent=2)
        result.write("\n")


if __name__ == "__main__":
    main()
