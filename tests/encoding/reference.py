"""Reference encoders for the fixtures of `std`'s encodings (issues #414 and #543), on Python's standard library.

tests/check_encoding.py imports this module to check every committed fixture line against an implementation that is
not `std`'s, and to generate random vectors. `python3 tests/encoding/reference.py` rewrites the generated fixture
files (`*.vec` except `errors.vec`, which is written by hand) from the inputs listed here.
"""

import base64
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent

B58 = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
CROCKFORD = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"

# The ASCII bytes each percent-encode set escapes (std's `ASCII_CONTROLS`, `URL_FRAGMENT`, ...) (bytes from 128 up are always escaped).
CONTROLS = set(range(0x20)) | {0x7F, ord("%")}
FRAGMENT = CONTROLS | set(b' "<>`')
QUERY = CONTROLS | set(b' "#<>')
PATH = QUERY | set(b"?^`{}")
USERINFO = PATH | set(b"/:;=@[\\]|")
COMPONENT = USERINFO | set(b"$&+,")
FORM = COMPONENT | set(b"!'()~")
ALNUM = set(b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789")
NON_ALPHANUMERIC = set(range(128)) - ALNUM
UNRESERVED = set(range(128)) - ALNUM - set(b"-._~")
SETS = {
    "pct-controls": CONTROLS,
    "pct-fragment": FRAGMENT,
    "pct-query": QUERY,
    "pct-path": PATH,
    "pct-userinfo": USERINFO,
    "pct-component": COMPONENT,
    "pct-nonalnum": NON_ALPHANUMERIC,
    "pct-unreserved": UNRESERVED,
}


def b58encode(data: bytes) -> str:
    zeros = len(data) - len(data.lstrip(b"\0"))
    number = int.from_bytes(data, "big")
    digits = ""
    while number:
        number, r = divmod(number, 58)
        digits = B58[r] + digits
    return "1" * zeros + digits


def crockford(data: bytes) -> str:
    text = base64.b32encode(data).decode().rstrip("=")
    return text.translate(str.maketrans("ABCDEFGHIJKLMNOPQRSTUVWXYZ234567", CROCKFORD))


def percent(data: bytes, escaped: set, plus: bool = False) -> str:
    out = []
    for b in data:
        if plus and b == 0x20:
            out.append("+")
        elif b >= 0x80 or b in escaped:
            out.append("%%%02X" % b)
        else:
            out.append(chr(b))
    return "".join(out)


def mime(data: bytes) -> str:
    text = base64.b64encode(data).decode()
    return "\r\n".join(text[i : i + 76] for i in range(0, len(text), 76))


def encode(scheme: str, data: bytes):
    """The text a scheme writes for the bytes, or None for a scheme that only decodes."""
    if scheme == "hex":
        return data.hex()
    if scheme == "hex-upper":
        return data.hex().upper()
    if scheme == "base64":
        return base64.b64encode(data).decode()
    if scheme == "base64-nopad":
        return base64.b64encode(data).decode().rstrip("=")
    if scheme == "base64url":
        return base64.urlsafe_b64encode(data).decode()
    if scheme == "base64url-nopad":
        return base64.urlsafe_b64encode(data).decode().rstrip("=")
    if scheme == "base64-mime":
        return mime(data)
    if scheme == "base32":
        return base64.b32encode(data).decode()
    if scheme == "base32-nopad":
        return base64.b32encode(data).decode().rstrip("=")
    if scheme == "base32hex":
        return base64.b32hexencode(data).decode()
    if scheme == "base32hex-nopad":
        return base64.b32hexencode(data).decode().rstrip("=")
    if scheme == "crockford":
        return crockford(data)
    if scheme == "base58":
        return b58encode(data)
    if scheme in SETS:
        return percent(data, SETS[scheme])
    if scheme == "form":
        return percent(data, FORM, plus=True)
    return None


# Schemes whose `both` lines the runner also passes through the constant-time functions.
CONSTANT_TIME = {
    "hex", "hex-upper", "base64", "base64-nopad", "base64url", "base64url-nopad", "base64-mime",
    "base32", "base32-nopad", "base32hex", "base32hex-nopad", "crockford",
}
ENCODING_SCHEMES = [
    "hex", "hex-upper", "base64", "base64-nopad", "base64url", "base64url-nopad", "base64-mime", "base32",
    "base32-nopad", "base32hex", "base32hex-nopad", "crockford", "base58", *SETS, "form",
]
DECODE_ONLY = {
    "base64-lenient", "base64-canonical", "base64-nopad-canonical", "base32-lenient", "base32-canonical",
    "crockford-canonical", "pct-lenient",
}


def escape(text: str) -> str:
    return text.replace("\\", "\\\\").replace("\t", "\\t").replace("\r", "\\r").replace("\n", "\\n")


def unescape(text: str) -> str:
    out, i = [], 0
    while i < len(text):
        if text[i] == "\\" and i + 1 < len(text):
            out.append({"\\": "\\", "t": "\t", "r": "\r", "n": "\n"}[text[i + 1]])
            i += 2
        else:
            out.append(text[i])
            i += 1
    return "".join(out)


def line(scheme: str, data: bytes) -> str:
    return f"{scheme}\tboth\t{data.hex()}\t{escape(encode(scheme, data))}"


RFC4648 = [b"", b"f", b"fo", b"foo", b"foob", b"fooba", b"foobar"]
BINARY = [bytes([0xFB, 0xFF, 0xBF]), bytes([0, 0, 0]), bytes([0xFF] * 7), bytes(range(256)), b"\0\x01 \x7f\x80\xfe"]
BITCOIN = [
    "", "61", "626262", "636363", "73696d706c792061206c6f6e6720737472696e67",
    "00eb15231dfceb60925886b67d065299925915aeb172c06647", "516b6fcd0f", "bf4f89001e670274dd", "572e4794",
    "ecac89cad93923c02321", "10c8511e", "00000000000000000000",
    "000111d38e5fc9071ffcd20b4a763cc9ae4f252bb4e48fd66a835e252ada93ff480d6dd43dc62a641155a5",
]
URL_TEXTS = [
    "", "abc", "a b", "100%", "a/b?c=d&e=f#g", "user:pa ss@host", "~tilde_dash-dot.", "{\"json\": [1, 2]}",
    "caf\u00e9 \u65e5\u672c", "tab\there\nnew", "!$&'()*+,;=:@", "[ipv6]|^`\\",
]


def generate() -> dict:
    files = {}
    rfc = ["# RFC 4648 section 10, every alphabet, padded and unpadded; then binary inputs that reach every digit."]
    for scheme in ["hex", "hex-upper", "base64", "base64-nopad", "base64url", "base64url-nopad", "base32",
                   "base32-nopad", "base32hex", "base32hex-nopad"]:
        rfc += [line(scheme, data) for data in RFC4648 + BINARY]
    rfc.append("# RFC 2045 MIME: lines of 76 characters joined by CRLF.")
    rfc += [line("base64-mime", data) for data in RFC4648 + BINARY + [bytes(range(57)), bytes(range(58)), b"x" * 300]]
    files["rfc4648.vec"] = rfc
    files["crockford.vec"] = ["# Crockford's base32: the RFC 4648 bit layout with Crockford's alphabet."] + [
        line("crockford", data) for data in RFC4648 + BINARY + [b"Hello, World!", bytes(range(32))]
    ]
    files["base58.vec"] = ["# Base58, Bitcoin alphabet: the vectors of Bitcoin Core's base58_encode_decode.json."] + [
        line("base58", bytes.fromhex(h)) for h in BITCOIN
    ] + [line("base58", data) for data in RFC4648 + BINARY[:3]]
    pct = ["# Percent-encoding with each predefined set, and the form encoding."]
    for scheme in [*SETS, "form"]:
        pct += [line(scheme, t.encode()) for t in URL_TEXTS]
    pct.append("# Every ASCII byte through every set.")
    pct += [line(scheme, bytes(range(128))) for scheme in [*SETS, "form"]]
    files["percent.vec"] = pct
    return files


if __name__ == "__main__":
    for name, lines in generate().items():
        (HERE / name).write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
        print(f"wrote tests/encoding/{name} ({len(lines)} lines)")
    sys.exit(0)
