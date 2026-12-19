#!/usr/bin/env python3
"""Measure Carrot compile latency, Wasmtime end-to-end startup, and wasm size."""

import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def run(argv, cwd, env):
    start = time.perf_counter_ns()
    result = subprocess.run(argv, cwd=cwd, env=env, capture_output=True, timeout=120)
    elapsed = (time.perf_counter_ns() - start) / 1_000_000
    if result.returncode:
        raise SystemExit(
            f"{argv[0]} failed ({result.returncode}):\n"
            f"{result.stderr.decode('utf-8', errors='replace')}"
        )
    return elapsed, result.stdout


def sample_summary(samples):
    return {"median_ms": round(statistics.median(samples), 3),
            "min_ms": round(min(samples), 3),
            "max_ms": round(max(samples), 3)}


def measure(source, carrot, wasmtime, profile, samples, directory):
    env = os.environ.copy()
    # Do not place generated artifacts below the official package directory.
    env["CARROT_TARGET_DIR"] = str(directory / "native-target")
    flags = [] if profile == "dev" else ["--release"]
    native = directory / "native"
    _, _ = run([carrot, "build", *flags, str(source), "-o", str(native)], directory, env)
    _, expected = run([str(native)], directory, env)

    module = directory / "bench.wasm"
    builds, executions = [], []
    for sample in range(samples):
        env["CARROT_TARGET_DIR"] = str(directory / f"wasm-target-{sample}")
        duration, _ = run(
            [carrot, "build", "--target", "wasm32-wasi", *flags, str(source),
             "-o", str(module)], directory, env
        )
        builds.append(duration)
        duration, stdout = run([wasmtime, "run", str(module)], directory, env)
        if stdout != expected:
            raise SystemExit(f"WASI stdout differs from native for {source}")
        executions.append(duration)
    return {
        "build_fresh_target": sample_summary(builds),
        "wasmtime_process_and_program": sample_summary(executions),
        "module_bytes": module.stat().st_size,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--carrot", type=lambda p: str(Path(p).resolve()), required=True)
    parser.add_argument("--wasmtime", type=lambda p: str(Path(p).resolve()), required=True)
    parser.add_argument("--samples", type=int, default=5)
    parser.add_argument("--source", type=Path, default=Path(__file__).with_name("workload.ct"))
    args = parser.parse_args()
    if not 3 <= args.samples <= 25:
        parser.error("--samples must be between 3 and 25")

    result = {}
    with tempfile.TemporaryDirectory(prefix="carrot-wasm-bench-") as home:
        for profile in ("dev", "release"):
            directory = Path(home) / profile
            directory.mkdir()
            result[profile] = measure(
                args.source.resolve(), args.carrot, args.wasmtime, profile, args.samples, directory
            )
    print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
