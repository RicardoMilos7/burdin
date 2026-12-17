"""Measure the first-frame fixture. No downloads or build steps.

Build examples/first_frame.ct in release mode, strip a copy, then pass that
copy here. Use --native to run on a desktop instead of SDL's dummy driver.
The first launch is reported separately; it is not necessarily a cold cache.
"""

import argparse
import math
import os
from pathlib import Path
import statistics
import subprocess
import time


def p95(samples: list[float]) -> float:
    return sorted(samples)[math.ceil(len(samples) * 0.95) - 1]


def measure(binary: Path, gpu: bool, native: bool, count: int, strict_surface: bool) -> float:
    env = os.environ.copy()
    env["RADISH_STARTUP_GPU"] = "1" if gpu else "0"
    if native:
        # Honour an explicit X11/Wayland selection but not a left-over dummy
        # driver from the headless test suite.
        for key in ("SDL_VIDEO_DRIVER", "SDL_VIDEODRIVER"):
            if env.get(key) == "dummy":
                del env[key]
    else:
        env.update(SDL_VIDEO_DRIVER="dummy", SDL_VIDEODRIVER="dummy", GSETTINGS_BACKEND="memory")
    backend = None
    wall = []
    app = []
    for _ in range(count + 1):
        start = time.perf_counter_ns()
        result = subprocess.run(
            [str(binary)], env=env, text=True, stdout=subprocess.PIPE, timeout=30, check=True
        )
        wall.append((time.perf_counter_ns() - start) / 1e6)
        name, micros = result.stdout.strip().split()
        expected = {"software"}
        if gpu:
            expected = {"gpu-surface"} if strict_surface else {"gpu-surface", "gpu-readback"}
        if (backend and backend != name) or name not in expected:
            raise SystemExit(f"Unexpected or unstable presentation backend: {name}")
        backend = name
        app.append(int(micros) / 1000)
    print(f"{backend}, first launch: main-to-first-frame {app[0]:.2f} ms, process {wall[0]:.2f} ms")
    frame_median = statistics.median(app[1:])
    print(f"{backend}, {count} warm runs: main-to-first-frame median {frame_median:.2f} ms, "
          f"p95 {p95(app[1:]):.2f} ms; process median {statistics.median(wall[1:]):.2f} ms, "
          f"p95 {p95(wall[1:]):.2f} ms")
    return frame_median


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--gpu", action="store_true", help="also measure the strict GPU path")
    parser.add_argument("--native", action="store_true", help="open real desktop windows")
    parser.add_argument("--require-surface", action="store_true", help="reject GPU readback; implies --native and --gpu")
    parser.add_argument("--enforce-budgets", action="store_true", help="verify the release size and native first-frame budgets")
    parser.add_argument("--runs", type=int, default=20, help="timed launches after the first")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    if args.enforce_budgets and args.runs < 20:
        parser.error("--enforce-budgets requires at least 20 timed launches")
    if args.enforce_budgets or args.require_surface:
        args.native = args.gpu = args.require_surface = True
    binary = args.executable.resolve(strict=True)
    size = binary.stat().st_size
    print(f"executable bytes: {size}")
    software = measure(binary, False, args.native, args.runs, False)
    gpu = measure(binary, True, args.native, args.runs, args.require_surface) if args.gpu else None
    if args.enforce_budgets:
        failures = [
            label for label, measured, budget in (
                ("stripped executable", size, 10 * 1024 * 1024),
                ("software median", software, 100),
                ("direct GPU median", gpu, 500),
            ) if measured >= budget
        ]
        if failures:
            raise SystemExit("Release budget exceeded: " + ", ".join(failures))
        print("PASS stripped-size and native first-frame release budgets")


if __name__ == "__main__":
    main()
