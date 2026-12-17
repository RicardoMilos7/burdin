"""Install *only* the pinned wgpu-native runtime into an explicit directory.

Not a build hook. Invoked manually, for example:
  python3 packages/gpu/tools/provider.py target/wgpu
"""
import hashlib
import io
from pathlib import Path
import platform
import sys
import urllib.request
from zipfile import ZipFile

VERSION = "v29.0.1.1"
RELEASE = "https://github.com/gfx-rs/wgpu-native/releases/download"
SHA256 = {
    "linux-aarch64": "015fcdf1dbae82e614a783cc38017e5399ae0927a889fe9b69c9b664bc61b47a",
    "linux-x86_64": "95a4d90c071005a98d03eab348beaa6b07e16eb00d1dcdb9f8348f75eb97ec5a",
    "macos-aarch64": "a5797a37b1adf720bcd5dcffb291edbbd5b7b14be0a3874c28e6393a655a7a3e",
    "macos-x86_64": "8e2f7378548ddd0e2cf21e7d864dda46e953f0af724855a33778b85ead206d41",
    "windows-aarch64-msvc": "4a876421a8c1e5fe72f849b3722214280fe485cb1c56f77f8b0c82414be5b29f",
    "windows-x86_64-msvc": "7e67d7445c42aeb85e30f88930fd8d7d83ee769e3390aeb1ada75ebf3cf78132",
}


def install(directory: Path) -> Path:
    machine = platform.machine().lower()
    arch = {"amd64": "x86_64", "arm64": "aarch64"}.get(machine, machine)
    os = {"darwin": "macos", "win32": "windows"}.get(sys.platform, sys.platform)
    target = f"{os}-{arch}" + ("-msvc" if os == "windows" else "")
    if target not in SHA256:
        raise SystemExit(f"No pinned wgpu-native build for {target}")
    url = f"{RELEASE}/{VERSION}/wgpu-{target}-release.zip"
    with urllib.request.urlopen(url, timeout=90) as response:
        payload = response.read(64 * 1024 * 1024)
    if hashlib.sha256(payload).hexdigest() != SHA256[target]:
        raise SystemExit(f"SHA256 mismatch for {url}; refusing to install")
    lib = {"windows": "wgpu_native.dll", "macos": "libwgpu_native.dylib",
           "linux": "libwgpu_native.so"}[os]
    with ZipFile(io.BytesIO(payload)) as archive:
        data = archive.read("lib/" + lib)
    directory.mkdir(parents=True, exist_ok=True)
    path = directory / lib
    if path.exists() and path.read_bytes() != data:
        raise SystemExit(f"Refusing to overwrite {path} (choose an empty directory)")
    if not path.exists():
        with path.open("xb") as out:
            out.write(data)
    return path.resolve()


if __name__ == "__main__":
    if len(sys.argv) != 2:
        raise SystemExit("usage: provider.py OUTPUT_DIRECTORY")
    print(install(Path(sys.argv[1])))
