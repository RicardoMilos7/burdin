#!/usr/bin/env python3
"""Experimental, serial LLVM/Cranelift AOT/JIT CLI comparison with checked output."""
import argparse
import json
import os
from pathlib import Path
import statistics
import tempfile
import time

def fixture(n):
    source = []
    terms = []
    expected = 0
    for i in range(n):
        seed = i % 97 + 1
        source.append(
            f"fn work{i}(n: i64): i64 {{\n"
            f"    let mut total: i64 = {seed}\n"
            f"    let mut i: i64 = 0\n"
            f"    while i < n {{\n"
            f"        total = (total * {3 + i % 11} + i) % 941\n"
            f"        i += 1\n"
            f"    }}\n"
            f"    total\n"
            f"}}\n\n"
        )
        terms.append(f"    total += work{i}(24)")
        for j in range(24):
            seed = (seed * (3 + i % 11) + j) % 941
        expected += seed
    return "".join(source) + "\n".join(["fn main() {", "    let mut total: i64 = 0", *terms,
                                           f"    assert(total == {expected})", '    println("scalar-ok")', "}", ""])

def measure(exe, env, args, directory, expected):
    argv = [str(exe), "run", "--offline", "-v", *args]
    out, err = directory / "stdout", directory / "stderr"
    actions = [(os.POSIX_SPAWN_OPEN, i, str(file), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
               for i, file in [(1, out), (2, err)]]
    start = time.perf_counter()
    _, status, usage = os.wait4(os.posix_spawn(argv[0], argv, env, file_actions=actions), 0)
    elapsed = time.perf_counter() - start
    stdout = out.read_bytes()
    stderr = err.read_text()
    if os.waitstatus_to_exitcode(status) or stdout != expected:
        raise RuntimeError(f"{args} failed: {stdout!r}\n{stderr}")
    return {"ms": elapsed * 1000, "max_rss_kib": usage.ru_maxrss,
            "cpu_ms": (usage.ru_utime + usage.ru_stime) * 1000, "trace": stderr}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("driver", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--rounds", type=int, default=9)
    parser.add_argument("--functions", type=int, default=120)
    parser.add_argument("--jobs", type=int, default=1)
    parser.add_argument("--source", type=Path, help="use a standalone Carrot source instead of the generated fixture")
    parser.add_argument("--expected-line", default="scalar-ok", help="exact stdout line (excluding its newline)")
    args = parser.parse_args()
    if args.rounds < 1 or args.functions < 1 or args.jobs < 1:
        parser.error("--rounds, --functions, and --jobs must be positive")
    modes = [
        ("llvm", ["--backend=llvm"]),
        ("cranelift_aot", ["--backend=cranelift"]),
        ("cranelift_jit", ["--jit"]),
    ]
    results = {mode: [] for mode, _ in modes}
    with tempfile.TemporaryDirectory(prefix="carrot-dev-perf-") as directory:
        root = Path(directory)
        src = root / (args.source.name if args.source else "scalar.ct")
        content = args.source.read_text(encoding="utf-8") if args.source else fixture(args.functions)
        expected = (args.expected_line + "\n").encode("utf-8")
        src.write_text(content, encoding="utf-8")
        env = dict(os.environ, CARROT_HOME=str(root / "home"), CARROT_TARGET_DIR=str(root / "target"),
                   CARROT_JOBS=str(args.jobs))
        # Warm the frontend and LLVM archives once so this tests repeated edit/run costs, not installing the stdlib.
        for mode, options in modes:
            measure(args.driver.resolve(), env, [*options, str(src)], root, expected)
        for i in range(args.rounds):
            # A semantically inert source edit makes any whole-artifact cache miss in every round.
            src.write_text(content + f"\n// round {i}\n", encoding="utf-8")
            for mode, options in modes[i % 3:] + modes[:i % 3]:
                results[mode].append(measure(args.driver.resolve(), env, [*options, str(src)], root, expected))
    medians = {mode: {key: statistics.median(row[key] for row in samples)
                      for key in ["ms", "max_rss_kib", "cpu_ms"]} for mode, samples in results.items()}
    for mode, row in medians.items():
        row["paired_elapsed_delta_pct"] = statistics.median(
            100 * (y["ms"] - x["ms"]) / x["ms"] for x, y in zip(results["llvm"], results[mode], strict=True)
        )
    with args.output.open("x") as stream:
        json.dump({"cases": results, "medians": medians, "functions": None if args.source else args.functions,
                   "source": str(args.source) if args.source else None, "jobs": args.jobs}, stream, indent=2)
    print(json.dumps(medians, indent=2))

if __name__ == "__main__":
    main()
