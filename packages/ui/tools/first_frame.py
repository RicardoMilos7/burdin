"""Measure the first-frame fixture. No downloads or build steps.

Build examples/first_frame.ct in release mode, strip a copy, then pass that
copy here. Use --native to run on a desktop instead of SDL's dummy driver.
The first launch is reported separately; it is not necessarily a cold cache.
"""

import argparse
import os
from pathlib import Path
import statistics
import subprocess
import time


def measure(binary: Path, gpu: bool, native: bool, count: int) -> None:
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
        expected = {"gpu-surface", "gpu-readback"} if gpu else {"software"}
        if (backend and backend != name) or name not in expected:
            raise SystemExit(f"Unexpected or unstable presentation backend: {name}")
        backend = name
        app.append(int(micros) / 1000)
    print(f"{backend}, first launch: main-to-first-frame {app[0]:.2f} ms, process {wall[0]:.2f} ms")
    print(f"{backend}, median of {count}: main-to-first-frame {statistics.median(app[1:]):.2f} ms, "
          f"process {statistics.median(wall[1:]):.2f} ms")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("executable", type=Path)
    parser.add_argument("--gpu", action="store_true", help="also measure the strict GPU path")
    parser.add_argument("--native", action="store_true", help="open real desktop windows")
    parser.add_argument("--runs", type=int, default=20, help="timed launches after the first")
    args = parser.parse_args()
    if args.runs < 1:
        parser.error("--runs must be positive")
    binary = args.executable.resolve(strict=True)
    print(f"executable bytes: {binary.stat().st_size}")
    measure(binary, False, args.native, args.runs)
    if args.gpu:
        measure(binary, True, args.native, args.runs)


if __name__ == "__main__":
    main()
