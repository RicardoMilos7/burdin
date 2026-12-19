"""Small trusted fixture shared by the Carrot package's integration tests."""

import os
from pathlib import Path
import sys
import time


def echo(data):
    return data


def raises(data):
    raise ValueError("fixture exception")


def wrong(data):
    return "not bytes"


def invalid_utf8(data):
    return bytes([255])


def expands(data):
    return b"x" * (1024 * 1024 + 1)


def protocol_error(data):
    os._exit(0)


def record(data):
    # The test checks the actual private directory after the caller returns.
    Path(__file__).with_name("worker-path.txt").write_bytes(
        os.fsencode(Path(sys.argv[0]).parent)
    )
    if data == b"timeout":
        time.sleep(20)
    if data == b"raise":
        raise RuntimeError("after recording")
    return data


def format_report(*, title, values, twice, factor, detail):
    scale = factor * (2 if twice else 1)
    return {
        "title": title.upper(),
        "values": [value * scale for value in values],
        "note": detail["note"],
        "ok": True,
    }


def add(*values):
    return sum(values)


def unsupported_json():
    return b"bytes are not JSON"


def nonfinite_json():
    return float("inf")


def huge_json():
    return "a" * (1024 * 1024)


def cyclic_json():
    data = []
    data.append(data)
    return data


def returns_null():
    return None
