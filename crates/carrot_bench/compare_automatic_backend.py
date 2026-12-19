#!/usr/bin/env python3
"""Measure automatic-vs-explicit-LLVM dev routing, including ordinary LLVM fallback and cache hits."""
import argparse
import json
import os
from pathlib import Path
import statistics
import tempfile
import time

def bounded_fixture(functions=120):
    lines = []
    expected = 0
    for i in range(functions):
        mask, seed, bit = 1023 + (i % 5), (i + 1) * 13, 1 << (i % 9)
        lines.append(f"fn work{i}(x: u64): u64 {{ ((x & {mask}) ^ {seed}) | {bit} }}")
        expected ^= (((i * 3 + 1) & mask) ^ seed) | bit
    groups = []
    for group, first in enumerate(range(0, functions, 12)):
        terms = " ^ ".join(f"work{i}({i * 3 + 1})" for i in range(first, min(first + 12, functions)))
        lines.append(f"fn group{group}(): u64 {{ {terms} }}")
        groups.append(f"group{group}()")
    lines.append("fn main() {")
    lines.append("    let bits = " + " ^ ".join(groups))
    lines.append(f"    if bits != {expected} {{ return }}")
    lines.append('    println("scalar-ok")')
    lines.append("}")
    return "\n".join(lines) + "\n"

FALLBACK = 'fn main() { let message = "scalar-ok".to_string(); println("{}", message) }\n'
CODEGEN = "phase codegen:"
CRANELIFT = "Cranelift (automatic)"

def run(driver, env, src, llvm, verbose, d):
    argv = [str(driver), "run", "--offline"]
    if llvm:
        argv.append("--backend=llvm")
    if verbose:
        argv.append("-v")
    argv.append(str(src))
    out, err = d / "auto.stdout", d / "auto.stderr"
    actions = [(os.POSIX_SPAWN_OPEN, fd, str(file), os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
               for fd, file in [(1, out), (2, err)]]
    before = time.perf_counter()
    _, status, usage = os.wait4(os.posix_spawn(argv[0], argv, env, file_actions=actions), 0)
    elapsed = time.perf_counter() - before
    trace = err.read_text()
    if os.waitstatus_to_exitcode(status) or out.read_bytes() != b"scalar-ok\n":
        raise RuntimeError(f"{argv} failed, stdout {out.read_bytes()!r}:\n{trace}")
    return {"ms": elapsed * 1_000, "rss_kib": usage.ru_maxrss, "trace": trace}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("driver", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--rounds", type=int, default=7)
    parser.add_argument("--cold-only", action="store_true", help="start every trial with empty compiler caches")
    a = parser.parse_args()
    if a.rounds < 1:
        parser.error("--rounds must be positive")
    driver = a.driver.resolve(strict=True)
    records = {}
    with tempfile.TemporaryDirectory(prefix="carrot-auto-perf-") as root:
        base = Path(root)
        for label, src_text, expected in [
            ("scalar-120", bounded_fixture(120), CRANELIFT),
            ("llvm-fallback", FALLBACK, CODEGEN),
        ]:
            d = base / label
            d.mkdir()
            src = d / "sample.ct"
            src.write_text(src_text)
            if a.cold_only:
                rows = {"llvm": [], "automatic": []}
                for i in range(a.rounds):
                    names = ("llvm", "automatic") if i % 2 == 0 else ("automatic", "llvm")
                    for name in names:
                        with tempfile.TemporaryDirectory(prefix="cold-", dir=d) as new:
                            attempt = Path(new)
                            env = dict(os.environ, CARROT_HOME=str(attempt / "home"),
                                       CARROT_TARGET_DIR=str(attempt / "target"), CARROT_JOBS="1")
                            result = run(driver, env, src, name == "llvm", True, attempt)
                            expected_route = CODEGEN if name == "llvm" else expected
                            if expected_route not in result["trace"] or (expected_route == CODEGEN and CRANELIFT in result["trace"]):
                                raise RuntimeError(f"{name} {label} did not select {expected_route!r}:\n{result['trace']}")
                            rows[name].append(result)
                records[f"{label}/cold"] = rows
                continue
            envs = {}
            for name in ("llvm", "automatic"):
                envs[name] = dict(os.environ, CARROT_HOME=str(d / name / "home"),
                                  CARROT_TARGET_DIR=str(d / name / "target"), CARROT_JOBS="1")
                # Warm backend-specific homes; for automatic scalar builds the std archive may not be needed.
                trace = run(driver, envs[name], src, name == "llvm", True, d)["trace"]
                expected_route = CODEGEN if name == "llvm" else expected
                if expected_route not in trace or (expected_route == CODEGEN and CRANELIFT in trace):
                    raise RuntimeError(f"{name} {label} did not select {expected_route!r}:\n{trace}")
            for verbose in (True, False):
                mode = "edited" if verbose else "unchanged"
                rows = {"llvm": [], "automatic": []}
                if not verbose:
                    src.write_text(src_text + "// prime script cache\n")
                    for name in rows:
                        run(driver, envs[name], src, name == "llvm", False, d)
                for i in range(a.rounds):
                    if verbose:
                        src.write_text(src_text + f"// controlled edit {i}\n")
                    names = ("llvm", "automatic") if i % 2 == 0 else ("automatic", "llvm")
                    for name in names:
                        rows[name].append(run(driver, envs[name], src, name == "llvm", verbose, d))
                records[f"{label}/{mode}"] = rows
    summary = {}
    for case, rows in records.items():
        control, candidate = [rows[name] for name in ("llvm", "automatic")]
        delta = [100 * (y["ms"] - x["ms"]) / x["ms"] for x, y in zip(control, candidate, strict=True)]
        summary[case] = {
            "llvm_median_ms": statistics.median(x["ms"] for x in control),
            "automatic_median_ms": statistics.median(y["ms"] for y in candidate),
            "paired_median_pct": statistics.median(delta),
            "paired_range_pct": [min(delta), max(delta)],
        }
    with a.output.open("x") as f:
        json.dump({"rounds": a.rounds, "summary": summary, "records": records}, f, indent=2)
    print(json.dumps(summary, indent=2))

if __name__ == "__main__":
    main()
