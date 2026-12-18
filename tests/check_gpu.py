#!/usr/bin/env python3
"""Exercise the public gpu package on every available native backend (#1350)."""
import argparse
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
PACKAGE = ROOT / "packages/gpu"
FIXTURES = ROOT / "tests/gpu"
EXE = ".exe" if os.name == "nt" else ""
BC1_TEST = "sample compressed BC1 mips including partial edge blocks"
BACKENDS = ("Auto", "Vulkan", "Metal", "Dx12", "GL")
CARROT = os.getenv("CARROT") or next(
    (str(path) for profile in ("ci", "debug", "release")
     if (path := ROOT / "target" / profile / ("carrot" + EXE)).is_file()), "carrot")


def options(description):
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("--carrot", default=CARROT)
    parser.add_argument("--release", action="store_true")
    provider = parser.add_mutually_exclusive_group()
    provider.add_argument("--provider", type=Path, help="path to wgpu-native v29.0.1.1")
    provider.add_argument("--install-provider", type=Path,
                          help="opt in to a SHA256-verified release download into this directory")
    parser.add_argument("--require-software", action="store_true",
                        help="fail if explicit fallback-adapter selection never works")
    parser.add_argument("--require-backend", choices=BACKENDS[1:], action="append", default=[])
    parser.add_argument("--allow-no-adapter", action="store_true",
                        help="allow a host with a working provider but no usable adapters")
    return parser.parse_args()


def run(command, env, *, expect=0, timeout=300):
    result = subprocess.run([str(x) for x in command], cwd=ROOT, env=env, text=True,
                            encoding="utf-8", errors="replace", capture_output=True, timeout=timeout)
    text = result.stdout + result.stderr
    if result.returncode != expect:
        raise AssertionError(f"{command}: expected exit {expect}, got {result.returncode}\n{text}")
    return text


def environment(args):
    env = {**os.environ, "CARROT_PACKAGES": str(ROOT / "packages")}
    if args.install_provider:
        path = run([sys.executable, PACKAGE / "tools/provider.py",
                    args.install_provider.resolve()], env).strip()
        env["CARROT_WGPU_LIBRARY"] = path
    if args.provider:
        env["CARROT_WGPU_LIBRARY"] = str(args.provider.resolve(strict=True))
    return env


def compare(name, output):
    # Golden rows in straight RGBA8 order. The triangle's diagonal misses
    # every sample center; 1 LSB covers normalized blend/rounding differences.
    expected = bytes.fromhex((FIXTURES / f"{name}.rgba.hex").read_text(encoding="ascii"))
    line = re.search(rf"^{name} ([0-9a-f]+)$", output, re.MULTILINE)
    if not line:
        raise AssertionError(f"missing {name} readback\n{output}")
    actual = bytes.fromhex(line[1])
    if len(actual) != 8 * 8 * 4 or len(expected) != len(actual):
        raise AssertionError(f"invalid {name} image size")
    for offset, (a, b) in enumerate(zip(actual, expected)):
        if abs(a - b) > 1:
            y, x = divmod(offset // 4, 8)
            raise AssertionError(f"{name} ({x},{y}) {'RGBA'[offset % 4]}: got {a}, expected {b} ±1")


def build_example(args, tmp, env):
    exe = tmp / ("headless" + EXE)
    mode = ["--release"] if args.release else []
    run([args.carrot, "build", PACKAGE / "examples/headless.ct", "-o", exe, *mode], env)
    return exe


def matrix(args, env, exe):
    available = {}
    fallback = set()
    for name in BACKENDS:
        for software in (False, True):
            extra = ["software"] if software else []
            out = run([exe, name, *extra], env, timeout=90)
            label = name + (" (fallback)" if software else "")
            if out.startswith("SKIP "):
                # Only request_adapter may report an unsupported backend.
                # A missing provider or a shader/device error is never a skip.
                if f"SKIP {name}: Instance.request_adapter:" not in out:
                    raise AssertionError(out)
                reason = " ".join(out.partition("Caused by:")[2].split()) or out.strip()
                print(f"SKIP {label}: {reason}")
                continue
            info = re.search(r"^adapter (Vulkan|Metal|Dx12|GL) software=(true|false) (.*)$", out, re.MULTILINE)
            if not info or (name != "Auto" and info[1] != name) or (software and info[2] != "true"):
                raise AssertionError(f"wrong device selected for {label}\n{out}")
            if not re.search(rf"^PASS {name}$", out, re.MULTILINE):
                raise AssertionError(f"missing completion marker for {label}\n{out}")
            if "matmul 17.5 2 51 -23" not in out or "reduction 36" not in out or "timestamp period " not in out:
                raise AssertionError(f"compute/extension mismatch for {label}\n{out}")
            if "indirect triangle matches direct" not in out:
                raise AssertionError(f"GPU-generated draw mismatch for {label}\n{out}")
            compare("triangle", out)
            compare("quad", out)
            if software:
                fallback.add(name)
            else:
                available[name] = info[1]
            print(f"PASS {label}: {info[0]}")
    if available and "Auto" not in available:
        raise AssertionError("automatic adapter selection failed despite an available adapter")
    if not available and not args.allow_no_adapter:
        raise AssertionError("no GPU adapter found; install a driver or use --allow-no-adapter on unsupported runners")
    if args.require_software and not fallback:
        raise AssertionError("no explicit software adapter found")
    for name in args.require_backend:
        if name not in available:
            raise AssertionError(f"missing required backend: {name}")
    return available


def package_tests(args, env, tmp):
    mode = ["--release"] if args.release else []
    # Name every required case: a removed or renamed fixture must not turn
    # a missing compile-fail test into an empty successful glob.
    for name in ("drop_while_mapped", "unmap_while_mapped", "unmap_typed_while_mapped",
                 "write_while_mapped", "submit_twice", "finish_twice", "device_send", "unsafe_raw"):
        path = FIXTURES / f"{name}.ct"
        expected = re.match(r"// expect: (E\d+)\n", path.read_text(encoding="utf-8"))
        if not expected:
            raise AssertionError(f"{path}: missing expected diagnostic")
        output = run([args.carrot, "check", path, "--diagnostic-format", "short"], env, expect=1)
        # Raw handle access may report both the unsafe call and the pointer.
        if set(re.findall(r"error\[(E\d+)\]", output)) != {expected[1]}:
            raise AssertionError(f"{path}: expected only {expected[1]}\n{output}")
    print("PASS mapped-view, one-shot, task and raw-handle compile failures")
    # The ordinary test runner deliberately strips the provider environment.
    # Run the same library tests a second time with the real library loaded.
    print(run([args.carrot, "test", PACKAGE, *mode], env).strip())
    listed = run([args.carrot, "test", PACKAGE, "--lib", "--list", "--format", "json", *mode], env)
    names = [json.loads(line)["name"] for line in listed.splitlines() if line.startswith("{")]
    if BC1_TEST not in names:
        raise AssertionError(f"missing opt-in test: {BC1_TEST}")
    # A direct run bypasses the runner's `only_if`, so apply the opt-in here. A required backend opts in.
    env = dict(env)
    if args.require_backend:
        env.setdefault("CARROT_GPU_BC1_ORACLE", args.require_backend[0].lower())
    exe = tmp / ("library_tests" + EXE)
    run([args.carrot, "build", "--tests", PACKAGE, "-o", exe, *mode], env)
    ran = 0
    for i, name in enumerate(names):
        if name == BC1_TEST and "CARROT_GPU_BC1_ORACLE" not in env:
            print(f"SKIP {name}: set CARROT_GPU_BC1_ORACLE or pass --require-backend")
            continue
        run([exe, i], env, timeout=90)
        ran += 1
    print(f"PASS {ran} library tests with provider environment")


def check():
    args = options(__doc__)
    env = environment(args)
    with tempfile.TemporaryDirectory(prefix="carrot-gpu-") as directory:
        tmp = Path(directory)
        package_tests(args, env, tmp)
        matrix(args, env, build_example(args, tmp, env))


if __name__ == "__main__":
    check()
