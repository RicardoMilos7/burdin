#!/usr/bin/env python3
"""Check session cleanup on real terminals, including panic and failed setup (#1373)."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile

import harness

CLIENT = """use tui.{Session, TerminalError}
use std.task.spawn

fn worker_panic(): i32 {
    panic("session panic")
}

fn exercise(action: str): Result<(), TerminalError> {
    let session = if action == "inline" { Session.open_inline()? } else { Session.open()? }
    session.write("ready")?
    if action == "second" {
        assert(Session.open().is_err())
    }
    if action == "worker" {
        let worker = spawn(|| { worker_panic() })
        worker.join()
    }
    if action == "early" {
        return Result.Err(TerminalError.Read)
    }
    if action == "panic" || action == "inline" {
        panic("session panic")
    }
    Result.Ok(())
}

fn main() {
    let args = env.args()
    match exercise(args[1]) {
        Result.Ok(_) => println("done")
        Result.Err(TerminalError.Read) => println("early")
        Result.Err(TerminalError.Write) => panic("setup write failed")
        _ => panic("unexpected terminal error")
    }
    if args[1] == "after" {
        panic("after drop")
    }
}
"""


def terminal_modes(fd):
    """The termios settings a session must restore on `fd`."""
    import termios

    modes = termios.tcgetattr(fd)
    if sys.platform == "darwin":
        # The kernel sets PENDIN itself when a terminal returns to canonical mode, and keeps it
        # until the next input is processed. It is not a setting the program can restore.
        modes[3] &= ~termios.PENDIN
    return modes


def check(binary, action):
    import pty
    import select
    import termios

    master, slave = pty.openpty()
    output = slave
    try:
        original = terminal_modes(slave)
        if action == "failed":
            # Still a tty, so setup changes termios before the first write fails.
            output = os.open(os.ttyname(slave), os.O_RDONLY | os.O_NOCTTY)
        result = subprocess.run([binary, action], stdin=slave, stdout=output, stderr=slave, timeout=10)
        assert terminal_modes(slave) == original, action
        data = bytearray()
        while select.select([master], [], [], 0.1)[0]:
            data.extend(os.read(master, 4096))
        if action == "failed":
            assert result.returncode and b"panic: setup write failed" in data, data
            return
        inline = action == "inline"
        enter, leave = (b"\x1b7", b"\x1b8") if inline else (b"\x1b[?1049h", b"\x1b[?1049l")
        assert data.index(enter) < data.index(b"ready") < data.index(leave), data
        assert data.count(leave) == 1 and data.count(b"\x1b[?25h") == 1, data
        for mode in (1004, 1000, 1003, 1006, 2004):
            prefix = f"\x1b[?{mode}".encode()
            assert data.index(prefix + b"h") < data.index(b"ready") < data.index(prefix + b"l"), data
        if action in ("panic", "inline", "after", "worker"):
            message = b"after drop" if action == "after" else b"session panic"
            assert result.returncode and data.index(b"\x1b[?25h") < data.index(b"panic: " + message), data
        else:
            assert result.returncode == 0 and (b"early" if action == "early" else b"done") in data, data
    finally:
        if output != slave:
            os.close(output)
        os.close(slave)
        os.close(master)


def check_console(binary):
    import ctypes
    from ctypes import wintypes

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.GetStdHandle.restype = wintypes.HANDLE
    kernel.GetConsoleMode.argtypes = [wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)]

    def modes():
        values = []
        for handle in (-10, -11):
            mode = wintypes.DWORD()
            if not kernel.GetConsoleMode(kernel.GetStdHandle(handle), ctypes.byref(mode)):
                raise ctypes.WinError(ctypes.get_last_error())
            values.append(mode.value)
        return values

    for action in ("normal", "early", "second", "panic", "inline", "after", "worker"):
        original = modes()
        result = subprocess.run([binary, action], timeout=15)
        assert modes() == original, action
        assert (result.returncode == 0) == (action in ("normal", "early", "second")), action


def main():
    with tempfile.TemporaryDirectory(prefix="tui-panic-") as directory:
        work = Path(directory)
        source = work / "main.ct"
        # A C export with the same name but a different ABI must never run as a hook.
        source.write_text(
            'extern "C" fn carrot_before_panic(value: i32): i32 { panic("wrong hook") }\n'
            'fn main() { panic("original panic") }\n',
            encoding="utf-8",
        )
        result = subprocess.run([harness.require_carrot(), "run", source], capture_output=True, timeout=30)
        assert result.returncode != 0 and b"panic: original panic" in result.stderr, result
        assert b"panic: wrong hook" not in result.stderr, result
        source.write_text(CLIENT, encoding="utf-8")
        binary = work / ("client.exe" if os.name == "nt" else "client")
        for flags in ([], ["--release"]):
            subprocess.run([harness.require_carrot(), "build", source, "-o", binary, *flags], check=True, timeout=120)
            if os.name == "posix":
                for action in ("normal", "early", "second", "panic", "inline", "after", "worker", "failed"):
                    check(binary, action)
            elif "--console" in sys.argv:
                check_console(binary)
    if os.name == "nt" and "--console" not in sys.argv:
        print("built clients; see TERMINAL.md for console checks")
    else:
        print("tui session cleanup passed")


if __name__ == "__main__":
    main()
