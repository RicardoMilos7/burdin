"""Run after installing the same wheel into each local interpreter."""
import carrot_bytes

assert carrot_bytes.reverse(b"ab\0c\xff") == b"\xffc\0ba"
assert carrot_bytes.reverse(b"") == b""
try:
    carrot_bytes.reverse(bytes(1048577))
except ValueError:
    pass
else:
    raise AssertionError("expected typed Carrot limit error")
