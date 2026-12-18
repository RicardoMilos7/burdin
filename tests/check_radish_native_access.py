#!/usr/bin/env python3
"""Exercise the Linux NativeRunner AccessKit bridge without a desktop."""
from pathlib import Path
import os
import shlex
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "packages/radish/tests/native_access.c"
# carrot_ui.c delegates windowing to this shim, as the driver links them.
WINDOW = str(ROOT / "packages/window/native/carrot_window.c")
cc = shlex.split(os.environ.get("CC", "cc"))
flags = ["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"]
with tempfile.TemporaryDirectory(prefix="carrot-radish-access-") as temporary:
    directory = Path(temporary)
    provider = directory / "libaccesskit-test.so"
    binary = directory / "native_access"
    subprocess.run(cc + flags + ["-DCARROT_TEST_ACCESSKIT_PROVIDER", "-fPIC", "-shared", str(SOURCE), "-o", str(provider)], check=True)
    subprocess.run(cc + flags + [str(SOURCE), WINDOW, "-pthread", "-ldl", "-lm", "-o", str(binary)], check=True)
    env = {**os.environ, "CARROT_ACCESSKIT_LIBRARY": str(provider)}
    subprocess.run([str(binary)], env=env, check=True)
    env["CARROT_ACCESSKIT_LIBRARY"] = str(directory / "missing.so")
    subprocess.run([str(binary), "--missing"], env=env, check=True)
