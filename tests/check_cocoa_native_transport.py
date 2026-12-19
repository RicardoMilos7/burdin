#!/usr/bin/env python3
"""Compile the C11 AppKit transport and test native-free ownership/ABI helpers.

This does not validate AppKit, WindowServer, Metal, hardware DPI, IME or VoiceOver.
Run the separate cocoa_appkit_smoke.c on a Mac with a graphical login session.
"""
from pathlib import Path
import os
import shlex
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "tests/window/native/cocoa_transport.c"
cc = shlex.split(os.environ.get("CC", "cc"))
flags = ["-std=c11", "-Wall", "-Wextra", "-Werror"]
with tempfile.TemporaryDirectory(prefix="carrot-cocoa-transport-") as temporary:
    binary = Path(temporary) / "transport"
    subprocess.run(cc + flags + ["-O2", str(SOURCE), "-lm", "-o", str(binary)], check=True)
    subprocess.run([str(binary)], check=True)
    # This is syntax coverage of both messenger branches, NOT an arm64 cross-build.
    for stret in ["0", "1"]:
        subprocess.run(cc + flags + [f"-DCW_COCOA_USE_STRET={stret}", "-fsyntax-only", str(SOURCE)], check=True)
    subprocess.run(cc + flags + ["-D__APPLE__", "-fsyntax-only", str(SOURCE)], check=True)
print("AppKit C11 syntax and pure transport checks passed; native desktop checks remain separate")
