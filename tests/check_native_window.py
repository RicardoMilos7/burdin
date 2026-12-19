#!/usr/bin/env python3
"""Deterministic native transport checks; never shows a window or opens a clipboard.

Actual OS smoke commands live beside each backend and in the native window
example. This script is evidence of portable C contracts, not desktop readiness.
"""
from pathlib import Path
import ctypes.util
import os
import shlex
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
flags = ["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"]


def check_windows():
    """The shared registry and the Win32 services, on windows that are never shown."""
    prefix = os.environ.get("LLVM_SYS_231_PREFIX", "")
    compiler = os.environ.get("CC") or shutil.which("clang", path=os.path.join(prefix, "bin")) or shutil.which("clang")
    if not compiler:
        raise SystemExit("The native window checks need clang (LLVM_SYS_231_PREFIX, PATH, or CC)")
    libraries = [f"-l{name}" for name in ("user32", "gdi32", "shell32", "imm32", "ole32", "uuid")]
    tests = [
        ("packages/window/tests/native_transport.c", ["--registry-only"]),
        ("packages/window/native/tests/win32_desktop.c", []),
    ]
    with tempfile.TemporaryDirectory(prefix="carrot-native-window-") as temporary:
        for source, arguments in tests:
            binary = Path(temporary) / (Path(source).stem + ".exe")
            subprocess.run([compiler] + flags + ["-D_CRT_SECURE_NO_WARNINGS", str(ROOT / source)] + libraries + ["-o", str(binary)], check=True)
            subprocess.run([str(binary)] + arguments, check=True, timeout=60)


if sys.platform == "win32":
    check_windows()
    print("Native transport checks passed; no window was shown and the clipboard was left alone")
    raise SystemExit(0)
cc = shlex.split(os.environ.get("CC", "cc"))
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
    if sys.platform.startswith("linux"):
        # Message boxes run stand-ins for zenity and kdialog. With D-Bus and
        # GIO, the tray and theme run against stand-ins on a private bus.
        desktop = Path(temporary) / "linux-desktop"
        subprocess.run(cc + flags + [str(ROOT / "packages/window/native/tests/linux_desktop.c"), "-ldl", "-pthread", "-o", str(desktop)], check=True)
        subprocess.run([str(desktop)], check=True, timeout=60)
        if shutil.which("dbus-run-session") and ctypes.util.find_library("gio-2.0"):
            env = dict(os.environ, CARROT_TEST_PRIVATE_BUS="1")
            subprocess.run(["dbus-run-session", "--", str(desktop), "--private-bus"], env=env, check=True, timeout=60)
        else:
            print("Optional tray and theme checks not run (no dbus-run-session or GIO)")
    if sys.platform.startswith("linux") and ctypes.util.find_library("gio-2.0"):
        binary = Path(temporary) / "portal"
        subprocess.run(cc + flags + [str(ROOT / "packages/window/native/tests/portal.c"), "-ldl", "-o", str(binary)], check=True)
        subprocess.run([str(binary)], check=True)
    else:
        print("Optional portal codec smoke not run (no Linux GIO)")
print("Native transport checks passed; no real desktop, clipboard, dialog, GPU or screen-reader test was run")
