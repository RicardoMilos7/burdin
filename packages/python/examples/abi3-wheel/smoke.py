"""Run after installing the same wheel into each local interpreter."""

import random

import carrot_bytes


def rejects(exception_type, value):
    try:
        carrot_bytes.reverse(value)
    except exception_type:
        return
    raise AssertionError(f"expected {exception_type.__name__} for {type(value).__name__}")


assert carrot_bytes.reverse(b"ab\0c\xff") == b"\xffc\0ba"
assert carrot_bytes.reverse(b"") == b""
full = bytes(range(256)) * 4096
assert carrot_bytes.reverse(full) == full[::-1]
rejects(ValueError, full + b"x")
for unsupported in (None, "not bytes", bytearray(b"abc"), memoryview(b"abc")):
    rejects(TypeError, unsupported)

# Retain a previous result to verify that later Carrot calls don't alias it.
previous = carrot_bytes.reverse(b"\x00previous\xff")
random_bytes = random.Random(1840)
for size in range(512):
    value = random_bytes.randbytes(size)
    assert carrot_bytes.reverse(value) == value[::-1]
assert previous == b"\xffsuoiverp\x00"
print("abi3 wheel: ownership, byte limits and repeated calls passed")
