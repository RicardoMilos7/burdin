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


def compare(driver, program, expected, modes):
    data = {mode: [] for mode, _, _, _ in modes}
    with tempfile.TemporaryDirectory(prefix="carrot-canon-perf-") as directory:
        root = Path(directory)
        src = root / "main.ct"
        env = dict(os.environ, CARROT_HOME=str(root / "home"), CARROT_TARGET_DIR=str(root / "target"), CARROT_JOBS="1")
        for i in range(-1, 9):
            src.write_text(program + f"// round {i}\n", encoding="utf-8")
            rotation = i % len(modes)
            for mode, flag, canonical, phase in modes[rotation:] + modes[:rotation]:
                item = measure(driver, dict(env, CARROT_CRANELIFT_RUNTIME_EXPERIMENT=canonical),
                               [flag, str(src)], root, expected)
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
    for mode in data.keys() - {"llvm"}:
        report[mode]["paired_ms_vs_llvm"] = paired("llvm", mode)
    if "bare" in data:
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
    fixtures = Path(__file__).resolve().parent.parent / "carrot_driver/tests/dev_backend_cases"
    runtime_modes = [mode for mode in MODES if mode[0] != "bare"]
    cases = {
        "print": (f"fn main() {{ {OUTPUT} }}\n", EXPECTED, MODES),
        "bitwise_120": (bitwise(), EXPECTED, MODES),
        "dynamic_arrays": (
            (fixtures / "dynamic_arrays.ct").read_text(encoding="utf-8"), b"dynamic array parity\n",
            runtime_modes,
        ),
        "local_str_views": (
            (fixtures / "local_str_views.ct").read_text(encoding="utf-8"),
            "inner ♠\0leaf\n♠\0leaf".encode("utf-8"),
            runtime_modes,
        ),
        "local_small_result": (
            (fixtures / "local_small_result.ct").read_text(encoding="utf-8"),
            b"construct ok\nzero\nnegative\n",
            runtime_modes,
        ),
        "local_small_option": (
            (fixtures / "local_small_option.ct").read_text(encoding="utf-8"),
            b"none\nzero\nnegative\n",
            runtime_modes,
        ),
        "small_sum_arguments": (
            (fixtures / "small_sum_arguments.ct").read_text(encoding="utf-8"),
            b"owned sum arguments\n",
            runtime_modes,
        ),
        "small_result_propagation": (
            (fixtures / "small_result_propagation.ct").read_text(encoding="utf-8"),
            b"ok accepted\nreturned\n",
            runtime_modes,
        ),
    }
    for case, (program, expected, modes) in cases.items():
        reports[case] = compare(driver, program, expected, modes)
        print(case, json.dumps(reports[case]["summary"]), flush=True)
    with args.output.open("x") as out:
        json.dump(reports, out, indent=2)


if __name__ == "__main__":
    main()
