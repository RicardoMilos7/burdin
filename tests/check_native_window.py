#!/usr/bin/env python3
"""Deterministic native transport checks; never opens a desktop or clipboard.

Actual OS smoke commands live beside each backend and in the native window
example. This script is evidence of portable C contracts, not desktop readiness.
"""
from pathlib import Path
import ctypes.util
import os
import shlex
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
if sys.platform == "win32":
    raise SystemExit("Use tests/window/native_win32.c with the documented Windows compiler commands")
cc = shlex.split(os.environ.get("CC", "cc"))
flags = ["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"]
with tempfile.TemporaryDirectory(prefix="carrot-native-window-") as temporary:
    binary = Path(temporary) / "transport"
    libraries = ["-ldl", "-pthread"] if sys.platform.startswith("linux") else ["-lm"]
    subprocess.run(cc + flags + [str(ROOT / "packages/window/tests/native_transport.c")] + libraries + ["-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True)
    subprocess.run([sys.executable, str(ROOT / "tests/check_cocoa_native_transport.py")], check=True)
    uri_test = Path(temporary) / "file-uri"
    subprocess.run(cc + flags + [str(ROOT / "packages/window/native/tests/file_uri.c"), "-o", str(uri_test)], check=True)
    subprocess.run([str(uri_test)], check=True)
    rumble_test = Path(temporary) / "win32-rumble-mock"
    subprocess.run(cc + flags + [str(ROOT / "packages/window/native/tests/win32_rumble.c"), "-o", str(rumble_test)], check=True)
    subprocess.run([str(rumble_test)], check=True)
    work_area_test = Path(temporary) / "win32-work-area-mock"
    subprocess.run(cc + flags + [str(ROOT / "packages/window/native/tests/win32_work_area.c"), "-o", str(work_area_test)], check=True)
    subprocess.run([str(work_area_test)], check=True)
    if sys.platform.startswith("linux") and ctypes.util.find_library("wayland-client"):
        binary = Path(temporary) / "wayland"
        subprocess.run(cc + flags + [str(ROOT / "packages/window/native/tests/wayland_backend.c"), "-ldl", "-o", str(binary)], check=True)
        env = dict(os.environ, XDG_RUNTIME_DIR=str(Path(temporary) / "absent"), WAYLAND_DISPLAY="carrot-test-missing")
        subprocess.run([str(binary)], env=env, check=True)
    else:
        print("Optional Wayland provider smoke not run (no Linux libwayland-client)")
    if sys.platform.startswith("linux") and ctypes.util.find_library("gio-2.0"):
        binary = Path(temporary) / "portal"
        subprocess.run(cc + flags + [str(ROOT / "packages/window/native/tests/portal.c"), "-ldl", "-o", str(binary)], check=True)
        subprocess.run([str(binary)], check=True)
    else:
        print("Optional portal codec smoke not run (no Linux GIO)")
print("Native transport checks passed; no real desktop, clipboard, dialog, GPU or screen-reader test was run")
