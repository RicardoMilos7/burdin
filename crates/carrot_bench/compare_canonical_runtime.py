"""Compare LLVM, bare Cranelift AOT, and its canonical runtime probe on Linux."""

import argparse
import json
import os
from pathlib import Path
import statistics
import tempfile

from compare_development import measure


OUTPUT = 'print("first "); println("♠"); println(""); print("flush on return")'
EXPECTED = "first ♠\n\nflush on return".encode("utf-8")
MODES = [
    ("llvm", "--backend=llvm", "0", "phase codegen:"),
    ("bare", "--backend=cranelift", "0", "phase Cranelift codegen:"),
    ("canonical", "--backend=cranelift", "1", "phase Cranelift codegen:"),
]


def bitwise():
    functions = "".join(f"fn mask{i}(x: u64): u64 {{ (x ^ {i + 1}) & 1023 }}\n" for i in range(120))
    calls = "".join(f"    result = mask{i}(result)\n" for i in range(120))
    return (
        functions + "fn run(x: u64): u64 {\n    let mut result: u64 = x\n" + calls +
        f"    result\n}}\nfn main() {{ if run(40) == 80 {{ {OUTPUT} }} }}\n"
    )


def compare(driver, program):
    data = {mode: [] for mode, _, _, _ in MODES}
    with tempfile.TemporaryDirectory(prefix="carrot-canon-perf-") as directory:
        root = Path(directory)
        src = root / "main.ct"
        env = dict(os.environ, CARROT_HOME=str(root / "home"), CARROT_TARGET_DIR=str(root / "target"), CARROT_JOBS="1")
        for i in range(-1, 9):
            src.write_text(program + f"// round {i}\n", encoding="utf-8")
            rotation = i % len(MODES)
            for mode, flag, canonical, phase in MODES[rotation:] + MODES[:rotation]:
                item = measure(driver, dict(env, CARROT_CRANELIFT_RUNTIME_EXPERIMENT=canonical),
                               [flag, str(src)], root, EXPECTED)
                trace = item["trace"]
                if not any(line.startswith(phase) for line in trace.splitlines()):
                    raise RuntimeError(f"{mode}: missing backend phase\n{trace}")
                if ("private canonical-runtime AOT probe" in trace) != (mode == "canonical"):
                    raise RuntimeError(f"{mode}: unexpected process runtime selection\n{trace}")
                if i >= 0:
                    data[mode].append(item)

    def paired(baseline, candidate):
        return statistics.median(
            100 * (b["ms"] - a["ms"]) / a["ms"] for a, b in zip(data[baseline], data[candidate], strict=True)
        )

    report = {
        mode: {k: statistics.median(sample[k] for sample in samples) for k in ("ms", "cpu_ms", "max_rss_kib")}
        for mode, samples in data.items()
    }
    for mode in ("bare", "canonical"):
        report[mode]["paired_ms_vs_llvm"] = paired("llvm", mode)
    report["canonical"]["paired_ms_vs_bare"] = paired("bare", "canonical")
    return {"summary": report, "raw": data}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("driver", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    if args.output.exists():
        parser.error("output already exists")
    driver = args.driver.resolve(strict=True)
    reports = {}
    for case, program in {"print": f"fn main() {{ {OUTPUT} }}\n", "bitwise_120": bitwise()}.items():
        reports[case] = compare(driver, program)
        print(case, json.dumps(reports[case]["summary"]), flush=True)
    with args.output.open("x") as out:
        json.dump(reports, out, indent=2)


if __name__ == "__main__":
    main()
