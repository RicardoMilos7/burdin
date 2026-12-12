#!/usr/bin/env python3
"""Exercise the public tui API, screen snapshots and a real terminal session (#270)."""

import os
from pathlib import Path
import subprocess
import tempfile
import time

import harness
import check_tui_operations
import check_tui_panic

PACKAGE = harness.ROOT / "packages" / "tui"
EXAMPLES = PACKAGE / "examples"
FIXTURES = harness.TESTS / "tui"


def check_terminal(binary, name):
    import fcntl
    import pty
    import select
    import struct
    import termios

    master, slave = pty.openpty()

    def resize(columns):
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 6, columns, 0, 0))

    output = bytearray()

    def expect(needle):
        deadline = time.monotonic() + 10
        while needle not in output:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not select.select([master], [], [], remaining)[0]:
                raise AssertionError(f"missing {needle!r} in {output!r}")
            output.extend(os.read(master, 4096))

    try:
        resize(32)
        original = check_tui_panic.terminal_modes(slave)
        with subprocess.Popen([binary], stdin=slave, stdout=slave, stderr=slave) as child:
            try:
                if name == "inline":
                    expect(b"\x1b7")
                    expect(b"\x1b[6;1HBuilding")
                    expect(b"\x1b[5;1HCompiled 3 modules")
                    expect(b"\x1b[6;1HFinished")
                    expect(b"\x1b8")
                    assert child.wait(timeout=10) == 0
                    assert b"\x1b[?1049h" not in output
                    assert check_tui_panic.terminal_modes(slave) == original
                    return
                expect(b"\x1b[?1049h")
                if name == "events":
                    expect(b"Application task sent a message")
                    os.write(master, b"\x1b[200~hello\x1b[201~")
                    expect(b"hello")
                    resize(40)
                    expect("Viewport: 40 × 6".encode())
                    os.write(master, b"\x1b")
                elif name == "explorer":
                    expect(b"> Layout")
                    os.write(master, b"\x1b[B")
                    expect(b"> Text")
                    os.write(master, b"\x1b[<65;4;3M")
                    expect(b"> Charts")
                    os.write(master, b"q")
                else:
                    expect(b"Count 0")
                    assert not termios.tcgetattr(slave)[3] & (termios.ECHO | termios.ICANON)
                    expect(b"\x1b[2;8H1")  # application message
                    expect(b"\x1b[3;8H1")  # timer
                    os.write(master, b"+")
                    expect(b"\x1b[2;8H2")  # single-cell update without Enter
                    resize(40)
                    expect(("┌Counter" + "─" * 31 + "┐").encode())
                    os.write(master, b"q")
                expect(b"\x1b[?1049l")
                expect(b"\x1b[?25h")
                assert child.wait(timeout=10) == 0
                assert check_tui_panic.terminal_modes(slave) == original
            finally:
                if child.poll() is None:
                    child.kill()
    finally:
        os.close(master)
        os.close(slave)


def main():
    carrot = harness.require_carrot()
    for flags in ([], ["--release"]):
        subprocess.run([carrot, "test", PACKAGE, *flags], check=True, timeout=180)
    with tempfile.TemporaryDirectory(prefix="carrot-tui-") as directory:
        work = Path(directory)
        (work / "carrot.toml").write_text(
            '[package]\nname = "screen"\nversion = "0.1.0"\nedition = "2027"\n', encoding="utf-8"
        )
        (work / "src").mkdir()
        binary = work / ("screen.exe" if os.name == "nt" else "screen")
        for example in sorted(EXAMPLES.glob("*.ct")):
            # Compile as a client with no path dependencies. This exercises root reexports and official pinning.
            (work / "src/main.ct").write_bytes(example.read_bytes())
            subprocess.run([carrot, "build", work, "-o", binary], check=True, timeout=120)
            if example.stem in ("counter", "events", "inline", "explorer"):
                result = subprocess.run([binary], stdin=subprocess.DEVNULL, capture_output=True, timeout=15)
                assert result.returncode != 0 and not result.stdout, result
                if os.name == "posix":
                    check_terminal(binary, example.stem)
                continue
            data = subprocess.check_output([binary], timeout=15)
            if example.stem == "dashboard":
                expected = harness.read_text(FIXTURES / "dashboard.txt").splitlines()
                assert data.decode().splitlines() == [line.ljust(30) for line in expected], data
            elif example.stem == "diff":
                assert data == (
                    b"\x1b[0m\x1b[1;1H\x1b[1mBuild\x1b[0m             "
                    b"\x1b[2;1H\x1b[33mRunning\x1b[0m           \x1b[2;1H\x1b[32mPassed\x1b[0m "
                ), data
            else:
                assert data.strip(), example
        lock = harness.read_text(work / "carrot.lock")
        assert 'name = "tui"' in lock and 'source = "official"' in lock, lock
    check_tui_operations.main()
    check_tui_panic.main()
    print("tui examples, fixtures and official pin passed")


if __name__ == "__main__":
    main()
