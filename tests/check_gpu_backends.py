#!/usr/bin/env python3
"""Check the pinned GPU ABI, provider failure path and backend matrix (#1351)."""
import os
import platform
import re
import shutil
import sys
import tempfile
from pathlib import Path

sys.dont_write_bytecode = True
from check_gpu import EXE, FIXTURES, PACKAGE, build_example, environment, matrix, options, run


def bindings(args, env):
    for path in (PACKAGE / "src").glob("*.ct"):
        text = path.read_text(encoding="utf-8")
        if re.search(r"\b(?:WGPU[A-Za-z]+|wgpu[A-Z]\w+)", text):
            raise AssertionError(f"{path}: leaked provider declaration")
        if path.name == "ffi.ct" and re.search(r"^\s*(?:blocking )?fn cgp_", text, re.MULTILINE):
            raise AssertionError("scalar bindings must be package-private")
    # Bindgen's layout diagnostics and macro spellings depend on the target
    # ABI. The checked-in full-module digest uses one canonical generator.
    if sys.platform == "linux" and platform.machine().lower() == "x86_64":
        run([sys.executable, PACKAGE / "tools/bindgen.py", "--carrot", args.carrot, "--check"], env)
        print("PASS pinned headers, raw bindgen golden, dispatch table and private ABI")
    else:
        print("SKIP full bindgen golden: canonical target is Linux x86_64")


def msvc_presentation_compiler(env):
    # Windows variable names are case insensitive, even when env has been
    # copied into a plain dict. Finding cl.exe by itself does not locate the
    # SDK/CRT headers and link libraries supplied by VsDevCmd/vcvarsall.
    values = {key.upper(): value for key, value in env.items()}
    path = values.get("PATH", "")
    compiler = shutil.which("cl.exe", path=path) if path else None
    if not compiler:
        return None, "cl.exe is not on PATH. Install Visual Studio Build Tools with Desktop development with C++."
    missing = [key for key in ("INCLUDE", "LIB")
               if not any(item.strip() for item in values.get(key, "").split(";"))]
    if missing:
        return None, f"cl.exe is available but the MSVC/Windows SDK environment is missing {', '.join(missing)}."
    return compiler, None


def presentation(tmp, env, available):
    if not available:
        print("SKIP presentation shader: no adapter")
        return
    exe = tmp / ("check_blit" + EXE)
    source = PACKAGE / "tests/presentation.c"
    if os.name == "nt":
        compiler, unavailable = msvc_presentation_compiler(env)
        if unavailable:
            print(f"SKIP Windows presentation.c oracle: {unavailable} "
                  "Open a Visual Studio Native Tools Command Prompt for your architecture "
                  "and rerun. The GPU backend matrix already ran.")
            return
        run([compiler, "/nologo", "/std:c11", "/O2", source, f"/Fe{exe}", f"/Fo{tmp / 'blit.obj'}"], env)
    else:
        libs = ["-ldl", "-pthread"] if sys.platform == "linux" else []
        run([os.getenv("CC", "cc"), "-std=c11", "-O2", source, *libs, "-o", exe], env)
    for index, name in enumerate(("Auto", "Vulkan", "Metal", "Dx12", "GL")):
        if name in available:
            print(f"{name}: {run([exe, index], env, timeout=90).strip()}")


def setup_callers(args, env, tmp, missing):
    mode = ["--release"] if args.release else []
    exe = tmp / ("setup_callers" + EXE)
    run([args.carrot, "build", FIXTURES / "setup_callers.ct", "-o", exe, *mode], env)
    run([exe, "missing"], missing)
    print("PASS Instance.new and Device.open report their caller and the failed setup stage")
    return exe


def check():
    args = options(__doc__)
    env = environment(args)
    bindings(args, env)
    with tempfile.TemporaryDirectory(prefix="carrot-gpu-abi-") as directory:
        tmp = Path(directory)
        exe = build_example(args, tmp, env)
        missing = {**env, "CARROT_WGPU_LIBRARY": str(tmp / "does-not-exist")}
        output = run([exe, "Auto"], missing, expect=1)
        if "wgpu-native not found" not in output or "CARROT_WGPU_LIBRARY" not in output:
            raise AssertionError(f"expected actionable missing-provider diagnostic\n{output}")
        print("PASS missing runtime library is a recoverable error")
        setup = setup_callers(args, env, tmp, missing)
        available = matrix(args, env, exe)
        if available:
            run([setup, "valid"], env)
            print("PASS Device.open succeeds and subsequent validation still reports its caller")
        presentation(tmp, env, available)


if __name__ == "__main__":
    check()
