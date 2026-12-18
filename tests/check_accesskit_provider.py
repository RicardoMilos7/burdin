#!/usr/bin/env python3
"""Offline provider/status/staged mock smoke, never a real accessibility client.

Foreign targets use non-executable header fixtures only. Linux compiles a local
pinned-symbol mock, then runs the real Radish transport against that mock from a
staged bundle. No upstream provider, SDL runtime, GUI or screen reader is used.
"""
from pathlib import Path
import hashlib
import json
import os
import platform
import shlex
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
TOOLS = ROOT / "packages/radish/tools"
sys.path.insert(0, str(TOOLS))
import accesskit_provider as provider  # noqa: E402
import stage  # noqa: E402
from test_stage import header  # noqa: E402

subprocess.run([sys.executable, "-m", "unittest", "discover", "-s", str(TOOLS), "-p", "test_accesskit_provider.py"], check=True)
if not sys.platform.startswith("linux"):
    print("Provider integrity fixtures passed; Linux staged mock loader smoke not run on this OS")
    raise SystemExit(0)
arch = {"x86_64": "x86_64", "amd64": "x86_64", "aarch64": "aarch64", "arm64": "aarch64"}.get(platform.machine().lower())
if arch is None:
    print("Provider integrity fixtures passed; no staged native mock for this Linux architecture")
    raise SystemExit(0)

cc = shlex.split(os.environ.get("CC", "cc"))
flags = ["-std=c11", "-O2", "-Wall", "-Wextra", "-Werror"]
source = ROOT / "packages/radish/tests/native_access.c"
# carrot_ui.c delegates windowing to this shim, as the driver links them. No probe opens a window.
window = str(ROOT / "packages/window/native/carrot_window.c")
with tempfile.TemporaryDirectory(prefix="carrot-accesskit-provider-") as temporary:
    root = Path(temporary)
    mock_library = root / "controlled-mock.so"
    probe = root / "probe"
    bridge = root / "bridge"
    incomplete = root / "missing-symbol.so"
    (root / "incomplete.c").write_text("int not_an_accesskit_provider(void) { return 0; }\n")
    subprocess.run(cc + flags + ["-DCARROT_TEST_ACCESSKIT_PROVIDER", "-fPIC", "-shared", str(source), "-o", str(mock_library)], check=True)
    subprocess.run(cc + flags + ["-fPIC", "-shared", str(root / "incomplete.c"), "-o", str(incomplete)], check=True)
    subprocess.run(cc + flags + [str(ROOT / "packages/radish/tests/access_provider.c"), window, "-pthread", "-ldl", "-lm", "-o", str(probe)], check=True)
    subprocess.run(cc + flags + [str(source), window, "-pthread", "-ldl", "-lm", "-o", str(bridge)], check=True)
    for value, expected in (("relative.so", "2"), (str(root / "absent.so"), "3"), (str(incomplete), "4"), (str(mock_library), "1")):
        env = {**os.environ, "CARROT_ACCESSKIT_LIBRARY": value}
        subprocess.run([str(probe), "0"], env=env, check=True)
        subprocess.run([str(probe), expected], env=env, check=True)
    env = {**os.environ, "CARROT_ACCESSKIT_LIBRARY": str(root / "absent.so")}
    subprocess.run([str(probe), "3", str(mock_library)], env=env, check=True)

    # The mock is local audited test source, not a purported official binary.
    # Its digest is generated only for fixture consistency, not origin evidence.
    manifest = root / "provider-input.json"
    manifest.write_text(json.dumps({
        "format": 1, "provider": "accesskit-c", "version": provider.VERSION,
        "source_commit": provider.SOURCE, "target": "linux-" + arch,
        "library": {"file": mock_library.name, "sha256": hashlib.sha256(mock_library.read_bytes()).hexdigest()},
        "license": {"file": str(ROOT / "packages/radish/native/LICENSE.accesskit"), "sha256": provider.LICENSE_SHA256},
    }))
    supplied = root / "provisioned"
    provider.provision(manifest, supplied)
    sdl_fixture = root / "sdl-header-only"
    sdl_fixture.write_bytes(header("linux", arm=arch == "aarch64", library=True))
    (root / "fixture-notice").write_text("Synthetic file/type fixture; not SDL or AccessKit upstream code.\n")
    application = root / "app.json"
    application.write_text(json.dumps({
        "name": "AccessFixture", "identifier": "org.example.accessfixture", "version": "0.1.0", "target": "linux-" + arch,
        "executable": bridge.name, "providers": {
            "sdl3": {"file": sdl_fixture.name, "version": "3.2.10", "license": "fixture-notice"},
            "accesskit": provider.stage_entry(supplied),
        },
    }))
    bundle = root / "bundle with spaces"
    staged = stage.stage(application, bundle)
    stage.verify(bundle)
    # The standard launcher selects the bundle provider, not the developer env.
    env = {**os.environ, "CARROT_ACCESSKIT_LIBRARY": str(root / "wrong.so")}
    subprocess.run([str(bundle / staged["entrypoint"])], cwd=root, env=env, check=True)
    print("Staged mock provider loaded from bundle: native bridge name/action/retirement smoke passed")
print("AccessKit integrity/discovery/staging checks passed; no real provider or screen-reader verification")
