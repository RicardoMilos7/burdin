#!/usr/bin/env python3
"""Regenerates the known-answer fixtures of the `uuid` official package (issue #573).

Writes four tab-separated files next to this script; `carrot_test_driver check_uuid` compiles a program with `use uuid` and checks
its output against them. Every expected value here is computed independently of the Carrot code:

  * the version and variant layouts are written from RFC 9562 sections 5.1-5.8 and 6.1-6.2 as byte operations;
  * version 3 and 5 use Python's `uuid` module (MD5 and SHA-1 from `hashlib`);
  * ULIDs are encoded and decoded with a bit-by-bit Crockford base32 reference.

Each row is `op TAB a TAB b TAB c TAB expected`; `-` marks an unused column. Run it with `python3 regenerate.py`
after changing a row by hand only if the change is deliberate; the check fails on any mismatch.

  parse.txt      op `parse`: text -> canonical lowercase hyphenated form, or `ERR <Variant>`
  generate.txt   op `v1`, `v6`, `v7`, `v3`, `v5`, `v4`, `v8`, `ns`: fields -> hyphenated form
  ulid.txt       op `encode`: ms rand_hi rand_lo -> text; op `decode`: text -> `ms rand_hi rand_lo` or `ERR <Variant>`
  serialize.txt  op `json_uuid`, `json_uuid_bytes`, `json_ulid`, `json_ulid_bytes`: value -> JSON text;
                 op `roundtrip_uuid`, `roundtrip_ulid`: text -> JSON, parsed back, printed again
"""

import hashlib
import uuid as pyuuid
from pathlib import Path

HERE = Path(__file__).resolve().parent
MASK48 = (1 << 48) - 1
MASK64 = (1 << 64) - 1
CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"

NAMESPACES = {
    "dns": pyuuid.NAMESPACE_DNS,
    "url": pyuuid.NAMESPACE_URL,
    "oid": pyuuid.NAMESPACE_OID,
    "x500": pyuuid.NAMESPACE_X500,
}


def set_version(raw: bytearray, version: int) -> bytes:
    """RFC 9562 section 4.2 and 4.1: the version nibble and the RFC variant bits."""
    raw[6] = (raw[6] & 0x0F) | (version << 4)
    raw[8] = (raw[8] & 0x3F) | 0x80
    return bytes(raw)


def v1_bytes(ticks: int, clock_seq: int, node: int) -> bytes:
    time_low = ticks & 0xFFFFFFFF
    time_mid = (ticks >> 32) & 0xFFFF
    time_hi = ((ticks >> 48) & 0x0FFF) | 0x1000
    clock_hi = ((clock_seq >> 8) & 0x3F) | 0x80
    clock_lo = clock_seq & 0xFF
    return (
        time_low.to_bytes(4, "big")
        + time_mid.to_bytes(2, "big")
        + time_hi.to_bytes(2, "big")
        + bytes([clock_hi, clock_lo])
        + (node & MASK48).to_bytes(6, "big")
    )


def v6_bytes(ticks: int, clock_seq: int, node: int) -> bytes:
    time_high = (ticks >> 28) & 0xFFFFFFFF
    time_mid = (ticks >> 12) & 0xFFFF
    time_low = 0x6000 | (ticks & 0x0FFF)
    clock_hi = ((clock_seq >> 8) & 0x3F) | 0x80
    clock_lo = clock_seq & 0xFF
    return (
        time_high.to_bytes(4, "big")
        + time_mid.to_bytes(2, "big")
        + time_low.to_bytes(2, "big")
        + bytes([clock_hi, clock_lo])
        + (node & MASK48).to_bytes(6, "big")
    )


def v7_bytes(ms: int, rand_a: int, rand_b: int) -> bytes:
    word = 0x7000 | (rand_a & 0x0FFF)
    rest = (rand_b & ((1 << 62) - 1)) | (0b10 << 62)
    return (ms & MASK48).to_bytes(6, "big") + word.to_bytes(2, "big") + rest.to_bytes(8, "big")


def halves(hi: int, lo: int) -> bytearray:
    return bytearray(hi.to_bytes(8, "big") + lo.to_bytes(8, "big"))


def canonical(raw: bytes) -> str:
    return str(pyuuid.UUID(bytes=raw))


# The error a parse gives, by the rules of `Uuid.parse`: the length picks the form, then the first bad position.
def parse_reference(text: str) -> str:
    data = text.encode("ascii")
    total = len(data)
    start, width, hyphenated = 0, 32, False
    if total == 45:
        if data[:9].lower() != b"urn:uuid:":
            return "ERR InvalidFormat"
        start, width, hyphenated = 9, 36, True
    elif total == 38:
        if data[0] != ord("{") or data[37] != ord("}"):
            return "ERR InvalidFormat"
        start, width, hyphenated = 1, 36, True
    elif total == 36:
        width, hyphenated = 36, True
    elif total == 32:
        width, hyphenated = 32, False
    else:
        return "ERR InvalidLength"
    digits = []
    for i in range(width):
        at = start + i
        if hyphenated and i in (8, 13, 18, 23):
            if data[at] != ord("-"):
                return "ERR InvalidHyphen"
            continue
        ch = chr(data[at])
        if ch not in "0123456789abcdefABCDEF":
            return "ERR InvalidCharacter"
        digits.append(ch)
    h = "".join(digits).lower()
    return f"{h[0:8]}-{h[8:12]}-{h[12:16]}-{h[16:20]}-{h[20:32]}"


def ulid_text(ms: int, rand_hi: int, rand_lo: int) -> str:
    n = (ms << 80) | (rand_hi << 64) | rand_lo
    out = []
    for _ in range(26):
        out.append(CROCKFORD[n & 31])
        n >>= 5
    return "".join(reversed(out))


def ulid_decode(text: str) -> str:
    if len(text) != 26:
        return "ERR InvalidLength"
    n = 0
    for i, ch in enumerate(text.upper()):
        if ch == "I" or ch == "L":
            ch = "1"
        elif ch == "O":
            ch = "0"
        if ch not in CROCKFORD:
            return "ERR InvalidCharacter"
        value = CROCKFORD.index(ch)
        if i == 0 and value > 7:
            return "ERR Overflow"
        n = (n << 5) | value
    return f"{n >> 80} {(n >> 64) & 0xFFFF} {n & MASK64}"


def write(name: str, header: str, rows: list[tuple[str, ...]]) -> None:
    lines = [f"# {header}"]
    for row in rows:
        assert len(row) == 5, row
        assert all("\t" not in cell and "\n" not in cell for cell in row), row
        lines.append("\t".join(row))
    (HERE / name).write_text("\n".join(lines) + "\n", encoding="utf-8")


def parse_rows() -> list[tuple[str, ...]]:
    inputs = [
        "00000000-0000-0000-0000-000000000000",
        "ffffffff-ffff-ffff-ffff-ffffffffffff",
        "6ba7b810-9dad-11d1-80b4-00c04fd430c8",
        "6BA7B810-9DAD-11D1-80B4-00C04FD430C8",
        "6ba7b8109dad11d180b400c04fd430c8",
        "urn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8",
        "URN:UUID:6BA7B810-9DAD-11D1-80B4-00C04FD430C8",
        "{6ba7b810-9dad-11d1-80b4-00c04fd430c8}",
        "{6BA7B810-9DAD-11D1-80B4-00C04FD430C8}",
        "1ec9414c-232a-6b00-b3c8-9f6bdeced846",
        "017f22e2-79b0-7cc3-98c4-dc0c0c07398f",
        "6ba7b810-9dad-11d1-80b4-00c04fd430c",
        "6ba7b810-9dad-11d1-80b4-00c04fd430c8a",
        "6ba7b8109dad11d180b400c04fd430c",
        "6ba7b810x9dad-11d1-80b4-00c04fd430c8",
        "6ba7b810-9dad-11d1-80b4-00c04fd430cg",
        "6ba7b810-9dad-11d1-80b4-00c04fd430c8 ",
        "xrn:uuid:6ba7b810-9dad-11d1-80b4-00c04fd430c8",
        "{6ba7b810-9dad-11d1-80b4-00c04fd430c8",
        "{6ba7b810-9dad-11d1-80b4-00c04fd430c8x",
        "6ba7b810-9dad-11d1-80b4-00c04fd430c8}",
        "",
    ]
    return [("parse", text, "-", "-", parse_reference(text)) for text in inputs]


def generate_rows() -> list[tuple[str, ...]]:
    rows = []
    # Version 1 and version 6: the RFC 9562 Appendix A.1 and A.3 timestamp, clock sequence, and node.
    ticks_a = 0x1EC9414C232AB00  # 2022-02-22T19:22:22.00Z
    for ticks, clock, node in [
        (ticks_a, 0x33C8, 0x9F6BDECED846),
        (0, 0, 0),
        ((1 << 60) - 1, 0x3FFF, MASK48),
        (0x1B21DD213814000, 1, 0x010203040506),
    ]:
        rows.append(("v1", str(ticks), str(clock), str(node), canonical(v1_bytes(ticks, clock, node))))
        rows.append(("v6", str(ticks), str(clock), str(node), canonical(v6_bytes(ticks, clock, node))))
    # Version 7: the RFC 9562 Appendix A.6 millisecond timestamp and random bits.
    for ms, rand_a, rand_b in [
        (1645557742000, 0xCC3, 0x18C4DC0C0C07398F),
        (0, 0, 0),
        ((1 << 48) - 1, 0xFFF, (1 << 62) - 1),
    ]:
        rows.append(("v7", str(ms), str(rand_a), str(rand_b), canonical(v7_bytes(ms, rand_a, rand_b))))
    # Versions 3 and 5: the hashes of a namespace and a name, from Python's `uuid` module.
    for ns_name, name in [
        ("dns", "www.example.com"),
        ("dns", "python.org"),
        ("url", "https://example.com/a/b?c=d"),
        ("oid", "1.3.6.1.4.1.343"),
        ("x500", "cn=Jane Doe,o=Example"),
        ("dns", ""),
        ("dns", "été.example"),
    ]:
        rows.append(("v3", ns_name, name, "-", str(pyuuid.uuid3(NAMESPACES[ns_name], name))))
        rows.append(("v5", ns_name, name, "-", str(pyuuid.uuid5(NAMESPACES[ns_name], name))))
    # Version 4 and version 8 from explicit bits.
    for hi, lo in [(0x6BA7B8109DAD11D1, 0x80B400C04FD430C8), (0, 0), (MASK64, MASK64), (0x0123456789ABCDEF, 0xFEDCBA9876543210)]:
        rows.append(("v4", str(hi), str(lo), "-", canonical(set_version(halves(hi, lo), 4))))
        rows.append(("v8", str(hi), str(lo), "-", canonical(set_version(halves(hi, lo), 8))))
    # The namespaces of RFC 9562 Appendix C.
    for ns_name in NAMESPACES:
        rows.append(("ns", ns_name, "-", "-", str(NAMESPACES[ns_name])))
    return rows


def ulid_rows() -> list[tuple[str, ...]]:
    rows = []
    for ms, rand_hi, rand_lo in [
        (1469922850259, 0xD676, 0x4C61EFB99302BD5B),  # the ULID 01ARZ3NDEKTSV4RRFFQ69G5FAV
        (0, 0, 0),
        (MASK48, 0xFFFF, MASK64),
        (1, 0xABCD, 0x0123456789ABCDEF),
    ]:
        rows.append(("encode", str(ms), str(rand_hi), str(rand_lo), ulid_text(ms, rand_hi, rand_lo)))
    for text in [
        "01ARZ3NDEKTSV4RRFFQ69G5FAV",
        "01arz3ndektsv4rrffq69g5fav",
        "00000000000000000000000000",
        "7ZZZZZZZZZZZZZZZZZZZZZZZZZ",
        "0OOOOOOOOOOOOOOOOOOOOOOOOO",
        "0IIIIIIIIIIIIIIIIIIIIIIIII",
        "8ZZZZZZZZZZZZZZZZZZZZZZZZZ",
        "01ARZ3NDEKTSV4RRFFQ69G5FAU",
        "01ARZ3NDEKTSV4RRFFQ69G5FA",
        "ZZZZZZZZZZZZZZZZZZZZZZZZZZ",
    ]:
        rows.append(("decode", text, "-", "-", ulid_decode(text)))
    return rows


def serialize_rows() -> list[tuple[str, ...]]:
    rows = []
    for text in ["6ba7b810-9dad-11d1-80b4-00c04fd430c8", "00000000-0000-0000-0000-000000000000", "ffffffff-ffff-ffff-ffff-ffffffffffff"]:
        raw = pyuuid.UUID(text).bytes
        rows.append(("json_uuid", text, "-", "-", f'"{text}"'))
        rows.append(("json_uuid_bytes", text, "-", "-", "[" + ",".join(str(b) for b in raw) + "]"))
        rows.append(("roundtrip_uuid", text.upper(), "-", "-", text))
    for text in ["01ARZ3NDEKTSV4RRFFQ69G5FAV", "00000000000000000000000000", "7ZZZZZZZZZZZZZZZZZZZZZZZZZ"]:
        n = 0
        for ch in text:
            n = n * 32 + CROCKFORD.index(ch)
        raw = (n).to_bytes(16, "big")
        rows.append(("json_ulid", text, "-", "-", f'"{text}"'))
        rows.append(("json_ulid_bytes", text, "-", "-", "[" + ",".join(str(b) for b in raw) + "]"))
        rows.append(("roundtrip_ulid", text.lower(), "-", "-", text))
    return rows


def main() -> None:
    write("parse.txt", "op TAB text TAB - TAB - TAB expected (canonical text, or ERR <Variant>)", parse_rows())
    write("generate.txt", "op TAB fields TAB ... TAB expected (hyphenated lowercase UUID)", generate_rows())
    write("ulid.txt", "op TAB value TAB ... TAB expected (encode: text; decode: ms rand_hi rand_lo or ERR)", ulid_rows())
    write("serialize.txt", "op TAB value TAB - TAB - TAB expected JSON (or the value after a round trip)", serialize_rows())


if __name__ == "__main__":
    main()
