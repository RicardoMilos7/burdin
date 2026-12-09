#!/usr/bin/env python3
"""Checks the `websocket` official package (stage 3, issue #263).

Runs:
  * `burdin test packages/websocket` (debug and --release)
  * `packages/websocket/examples/echo_server` and verifies its output
  * `packages/websocket/examples/chat_broadcast` and verifies its output
"""

import os
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PACKAGES = ROOT / "packages"
WS_PKG = PACKAGES / "websocket"


def find_burdin() -> str:
    env_bin = os.environ.get("BURDIN")
    if env_bin:
        return env_bin
    for candidate in [ROOT / "target" / "release" / "burdin", ROOT / "target" / "debug" / "burdin"]:
        if candidate.is_file():
            return str(candidate)
    return "burdin"


def run_cmd(cmd: list[str], env: dict[str, str]) -> subprocess.CompletedProcess:
    return subprocess.run(cmd, env=env, text=True, capture_output=True)


def main() -> int:
    burdin = find_burdin()
    env = os.environ.copy()
    env["BURDIN_PACKAGES"] = str(PACKAGES)

    # 1. Source tests in debug and release
    for extra in ([], ["--release"]):
        res = run_cmd([burdin, "test", *extra, str(WS_PKG)], env)
        if res.returncode != 0:
            print(f"FAIL: burdin test {' '.join(extra)} packages/websocket", file=sys.stderr)
            print(res.stdout, file=sys.stderr)
            print(res.stderr, file=sys.stderr)
            return 1

    # 2. echo_server example
    echo_expected = (
        "text: echo: hello websocket\n"
        "binary len: 4\n"
        "fragmented: echo: chunk-1 chunk-2\n"
        "pong: ping-payload\n"
        "closed: 1000 goodbye\n"
    )
    res = run_cmd([burdin, "run", str(WS_PKG / "examples" / "echo_server")], env)
    if res.returncode != 0 or res.stdout != echo_expected:
        print("FAIL: echo_server example", file=sys.stderr)
        print(f"expected:\n{echo_expected}\ngot:\n{res.stdout}\nstderr:\n{res.stderr}", file=sys.stderr)
        return 1

    # 3. chat_broadcast example
    chat_expected = (
        "client1 protocol: chat.v1\n"
        "client2 protocol: chat.v1\n"
        "client1 got: [ack] alice: hi\n"
        "client2 got: [ack] bob: hello\n"
    )
    res = run_cmd([burdin, "run", str(WS_PKG / "examples" / "chat_broadcast")], env)
    if res.returncode != 0 or res.stdout != chat_expected:
        print("FAIL: chat_broadcast example", file=sys.stderr)
        print(f"expected:\n{chat_expected}\ngot:\n{res.stdout}\nstderr:\n{res.stderr}", file=sys.stderr)
        return 1

    print("check_websocket: all checks passed (debug/release tests + 2 examples)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
