"""Check native TUI operations with interleaved user input and DEC reports."""
import os
import subprocess
import tempfile
from pathlib import Path

import harness


def exercise(binary):
    import fcntl
    import pty
    import select
    import struct
    import termios
    import time

    master, slave = pty.openpty()
    output = bytearray()

    def expect(needle):
        deadline = time.monotonic() + 10
        while needle not in output:
            remaining = deadline - time.monotonic()
            if remaining <= 0 or not select.select([master], [], [], remaining)[0]:
                raise AssertionError(f"missing {needle!r} in {output!r}")
            output.extend(os.read(master, 4096))

    try:
        fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 6, 32, 0, 0))
        with subprocess.Popen([binary], stdin=slave, stdout=slave, stderr=slave) as child:
            try:
                expect(b"\x1b[?6nready\x1b[?6n")
                fcntl.ioctl(slave, termios.TIOCSWINSZ, struct.pack("HHHH", 6, 32, 640, 480))
                os.write(master, b"a\x1b[?3;9Rb")
                expect(b"\x1b[2K\x1b7\x1b[2;5r\x1b[2;1H\x1b[1M\x1b[r\x1b8"
                       b"\x1b7\x1b[2;5r\x1b[2;1H\x1b[2L\x1b[r\x1b8"
                       b"\x1b7\x1b[6;1H\x1b[1L\x1b8")
                assert child.wait(timeout=10) == 0, output
            finally:
                if child.poll() is None:
                    child.kill()
    finally:
        os.close(master)
        os.close(slave)


def main():
    if os.name != "posix":
        return
    with tempfile.TemporaryDirectory() as work:
        binary = Path(work) / "operations"
        for flags in ([], ["--release"]):
            subprocess.run([harness.require_burdin(), "build", harness.TESTS / "tui/operations.bd",
                            "-o", binary, *flags], check=True, timeout=120)
            exercise(binary)
    print("native TUI operations passed")


if __name__ == "__main__":
    main()
