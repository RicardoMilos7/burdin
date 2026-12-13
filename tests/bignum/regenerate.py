#!/usr/bin/env python3
"""Writes the known-answer fixtures of the `bignum` package (issue #568; spec/bignum.md).

    python3 tests/bignum/regenerate.py           rewrite the .kat files
    python3 tests/bignum/regenerate.py --check   fail when a .kat file differs from what this script writes

Every expected answer is computed here, independently of the package: Python's integers for BigUint and BigInt,
`fractions.Fraction` for Rational, and a transcription of the rules of spec/bignum.md (BN6-BN8) over exact fractions
for Decimal and BigDecimal. The inputs come from a seeded generator, so the files are the same on every run.

A fixture line is `name|op|arg|...|expected`. The runner (tests/bignum/runner) parses each argument with the
package's own parser, applies the operation, prints the result the same way, and compares the text.
"""

import math
import random
import struct
import sys
from fractions import Fraction
from pathlib import Path

if hasattr(sys, "set_int_max_str_digits"):
    sys.set_int_max_str_digits(0)

HERE = Path(__file__).resolve().parent
MASK96 = (1 << 96) - 1
MAX_SCALE = 28
MODES = ["half_even", "half_up", "half_down", "up", "down", "ceiling", "floor"]


# ----- shared rules ---------------------------------------------------------------------------------------------------


class ParseError(Exception):
    pass


def invalid(position):
    return ParseError(f"invalid digit at byte {position}")


EMPTY = "cannot parse a number from empty text"
OVERFLOW = "the number is out of range"
ZERO_DEN = "the denominator is zero"


def cmp(a, b):
    return (a > b) - (a < b)


def div_round(n, d, mode):
    """`n / d` rounded to an integer (spec/bignum.md, BN6)."""
    q, r = divmod(abs(n), abs(d))
    negative = (n < 0) != (d < 0)
    half = cmp(2 * r, abs(d))
    inexact = r != 0
    up = False
    if inexact:
        up = {
            "up": True,
            "down": False,
            "ceiling": not negative,
            "floor": negative,
            "half_up": half >= 0,
            "half_down": half > 0,
            "half_even": half > 0 or (half == 0 and q % 2 == 1),
        }[mode]
    q = q + 1 if up else q
    return -q if negative else q


def trunc_div(a, b):
    q = abs(a) // abs(b)
    return -q if (a < 0) != (b < 0) else q


def trunc_rem(a, b):
    return a - b * trunc_div(a, b)


def point_string(q, dp):
    digits = str(abs(q))
    sign = "-" if q < 0 else ""
    if dp == 0:
        return sign + digits
    if len(digits) <= dp:
        return sign + "0." + "0" * (dp - len(digits)) + digits
    return sign + digits[: len(digits) - dp] + "." + digits[len(digits) - dp :]


def parse_int(text, radix=10, signed=True):
    """BigInt.from_str_radix / BigUint.from_str_radix (BN8)."""
    if radix < 2 or radix > 36:
        raise ParseError(f"radix {radix} is not between 2 and 36")
    if text == "":
        raise ParseError(EMPTY)
    start = 0
    negative = False
    if signed and text[0] in "+-":
        negative = text[0] == "-"
        start = 1
        if start == len(text):
            raise invalid(start)
    value = 0
    for i in range(start, len(text)):
        c = text[i].lower()
        d = int(c, 36) if c.isascii() and c.isalnum() else 99
        if d >= radix:
            raise invalid(i)
        value = value * radix + d
    return -value if negative else value


def parse_scientific(text):
    """`[sign]digits[.digits][(e|E)[sign]digits]` as (coefficient, exponent) (BN8)."""
    b = text.encode()
    if not b:
        raise ParseError(EMPTY)
    i = 0
    negative = b[0] == 45
    if b[0] in (43, 45):
        i = 1
    digits = ""
    frac = 0
    seen_point = False
    while i < len(b):
        c = b[i]
        if 48 <= c <= 57:
            digits += chr(c)
            if seen_point:
                frac += 1
        elif c == 46 and not seen_point:
            seen_point = True
        elif c in (101, 69):
            break
        else:
            raise invalid(i)
        i += 1
    if not digits:
        raise invalid(i)
    exp = 0
    if i < len(b):
        start = i
        i += 1
        exp_negative = False
        if i < len(b) and b[i] in (43, 45):
            exp_negative = b[i] == 45
            i += 1
        if i >= len(b):
            raise invalid(start)
        while i < len(b):
            c = b[i]
            if not 48 <= c <= 57:
                raise invalid(i)
            exp = exp * 10 + (c - 48)
            if exp > 1_000_000:
                raise ParseError(OVERFLOW)
            i += 1
        if exp_negative:
            exp = -exp
    coeff = int(digits)
    return (-coeff if negative else coeff), exp - frac


def f64_bits(x):
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def int_to_f64_bits(n):
    try:
        return f"{f64_bits(float(n)):016x}"
    except OverflowError:
        return "fff0000000000000" if n < 0 else "7ff0000000000000"


def to_radix(n, radix):
    if n == 0:
        return "0"
    digits = "0123456789abcdefghijklmnopqrstuvwxyz"
    out = []
    while n:
        n, r = divmod(n, radix)
        out.append(digits[r])
    return "".join(reversed(out))


def isqrt_n(a, n):
    """The largest r with r^n <= a."""
    if a < 2:
        return a
    lo, hi = 0, 1 << (a.bit_length() // n + 1)
    while lo < hi:
        mid = (lo + hi + 1) // 2
        if mid**n <= a:
            lo = mid
        else:
            hi = mid - 1
    return lo


# ----- Rational -------------------------------------------------------------------------------------------------------


def rat_text(r):
    return str(r.numerator) if r.denominator == 1 else f"{r.numerator}/{r.denominator}"


def parse_rational(text):
    i = text.find("/")
    if i >= 0:
        if i == 0:
            raise invalid(0)
        n = parse_int(text[:i])
        try:
            d = parse_int(text[i + 1 :])
        except ParseError as e:
            message = str(e)
            if message == EMPTY:
                raise invalid(i + 1)
            if message.startswith("invalid digit at byte "):
                raise invalid(int(message.rsplit(" ", 1)[1]) + i + 1)
            raise
        if d == 0:
            raise ParseError(ZERO_DEN)
        return Fraction(n, d)
    coeff, exp = parse_scientific(text)
    return Fraction(coeff) * Fraction(10) ** exp


# ----- Decimal (BN6) --------------------------------------------------------------------------------------------------
# A decimal is (coefficient, scale) with a signed coefficient; zero is never negative.


def fit(value, max_scale, mode="half_even"):
    """`value` rounded at the largest scale <= max_scale whose coefficient fits in 96 bits, or None."""
    for s in range(max_scale, -1, -1):
        q = div_round(value.numerator * 10**s, value.denominator, mode)
        if abs(q) <= MASK96:
            return (q, s)
    return None


def dec_value(d):
    return Fraction(d[0], 10 ** d[1])


def dec_text(d):
    return point_string(d[0], d[1])


def dec_normalize(d):
    c, s = d
    while s > 0 and c % 10 == 0:
        c //= 10
        s -= 1
    return (c, s)


def dec_parse(text):
    coeff, exp = parse_scientific(text)
    if coeff == 0:
        s = 0 if exp >= 0 else min(-exp, MAX_SCALE)
        return (0, s)
    digits = len(str(abs(coeff)))
    if digits + exp > 29:
        raise ParseError(OVERFLOW)
    if digits + exp < -29:
        return (0, MAX_SCALE)
    if exp >= 0:
        r = fit(Fraction(coeff * 10**exp), 0)
    else:
        r = fit(Fraction(coeff, 10 ** (-exp)), min(-exp, MAX_SCALE))
    if r is None:
        raise ParseError(OVERFLOW)
    return r


def dec_add(a, b):
    s = max(a[1], b[1])
    return fit(Fraction(a[0] * 10 ** (s - a[1]) + b[0] * 10 ** (s - b[1]), 10**s), s)


def dec_mul(a, b):
    s = a[1] + b[1]
    return fit(Fraction(a[0] * b[0], 10**s), min(s, MAX_SCALE))


def dec_div(a, b):
    if b[0] == 0:
        return None
    r = fit(Fraction(a[0] * 10 ** b[1], b[0] * 10 ** a[1]), MAX_SCALE)
    return None if r is None else dec_normalize(r)


def dec_rem(a, b):
    if b[0] == 0:
        return None
    s = max(a[1], b[1])
    r = trunc_rem(a[0] * 10 ** (s - a[1]), b[0] * 10 ** (s - b[1]))
    return fit(Fraction(r, 10**s), s)


def dec_round(a, dp, mode):
    if dp >= a[1]:
        return a
    return (div_round(a[0], 10 ** (a[1] - dp), mode), dp)


def dec_rescale(a, scale, mode):
    if scale > MAX_SCALE:
        return None
    if scale <= a[1]:
        q = div_round(a[0], 10 ** (a[1] - scale), mode)
    else:
        q = a[0] * 10 ** (scale - a[1])
    return (q, scale) if abs(q) <= MASK96 else None


def dec_fmt(a, precision):
    r = dec_round((abs(a[0]), a[1]), precision, "half_even")
    body = point_string(r[0] * 10 ** max(precision - r[1], 0), precision)
    return ("-" if a[0] < 0 else "") + body


def dec_bits(a):
    sign = 1 << 127 if a[0] < 0 else 0
    return f"{sign | (a[1] << 96) | abs(a[0]):032x}"


def opt(d, show=dec_text):
    return "none" if d is None else show(d)


# ----- BigDecimal (BN7) -----------------------------------------------------------------------------------------------


def bd_parse(text):
    coeff, exp = parse_scientific(text)
    return (coeff, -exp)


def bd_with_scale(a, scale, mode):
    if scale >= a[1]:
        return (a[0] * 10 ** (scale - a[1]), scale)
    return (div_round(a[0], 10 ** (a[1] - scale), mode), scale)


def bd_text(a, precision=None):
    target = precision if precision is not None else max(a[1], 0)
    v = bd_with_scale((abs(a[0]), a[1]), target, "half_even")
    return ("-" if a[0] < 0 else "") + point_string(v[0], target)


def bd_align(a, b):
    s = max(a[1], b[1])
    return a[0] * 10 ** (s - a[1]), b[0] * 10 ** (s - b[1]), s


def bd_normalize(a):
    if a[0] == 0:
        return (0, 0)
    c, s = a
    while c % 10 == 0:
        c //= 10
        s -= 1
    return (c, s)


def bd_value(a):
    return Fraction(a[0]) * Fraction(10) ** (-a[1])


def bd_div_with(a, b, scale, mode):
    if b[0] == 0:
        return None
    k = scale + b[1] - a[1]
    n, d = (a[0] * 10**k, b[0]) if k >= 0 else (a[0], b[0] * 10 ** (-k))
    return (div_round(n, d, mode), scale)


def bd_from_rational_exact(r):
    den = r.denominator
    twos = fives = 0
    while den % 2 == 0:
        den //= 2
        twos += 1
    while den % 5 == 0:
        den //= 5
        fives += 1
    if den != 1:
        return None
    k = max(twos, fives)
    return (r.numerator * 2 ** (k - twos) * 5 ** (k - fives), k)


def bd_div_exact(a, b):
    if b[0] == 0:
        return None
    q = bd_from_rational_exact(bd_value(a) / bd_value(b))
    return None if q is None else bd_normalize(q)


def bd_div(a, b):
    scale = max(a[1], b[1], 0) + 32
    return bd_normalize(bd_div_with(a, b, scale, "half_even"))


def bd_round_sig(a, digits, mode):
    have = len(str(abs(a[0])))
    want = max(digits, 1)
    if a[0] == 0 or have <= want:
        return a
    r = bd_with_scale(a, a[1] - (have - want), mode)
    if len(str(abs(r[0]))) > want:
        r = bd_with_scale(r, r[1] - 1, "down")
    return r


def bd_sci(a):
    if a[0] == 0:
        return "0"
    digits = str(abs(a[0]))
    exp = len(digits) - 1 - a[1]
    mantissa = digits[0] + ("." + digits[1:] if len(digits) > 1 else "")
    return ("-" if a[0] < 0 else "") + mantissa + f"e{exp}"


# ----- generators -----------------------------------------------------------------------------------------------------


class Cases:
    def __init__(self):
        self.lines = []
        self.counts = {}

    def add(self, op, *fields):
        n = self.counts.get(op, 0)
        self.counts[op] = n + 1
        self.lines.append("|".join([f"{op}_{n}", op, *[str(f) for f in fields]]))

    def text(self, header):
        return "".join(f"# {line}\n" for line in header) + "\n".join(self.lines) + "\n"


def rand_uint(rng, bits_max):
    bits = rng.randint(1, bits_max)
    v = rng.getrandbits(bits)
    # Sometimes a run of ones or zeros, which exercises the carries and algorithm D's add-back step.
    kind = rng.random()
    if kind < 0.1:
        v = (1 << bits) - 1
    elif kind < 0.15:
        v = 1 << (bits - 1)
    return v


def gen_biguint(rng):
    c = Cases()
    sizes = [8, 32, 64, 65, 128, 200, 512]
    karatsuba = [1100, 1500, 2100, 3000, 4500]
    for size in sizes + karatsuba:
        reps = 12 if size < 1000 else 5
        for _ in range(reps):
            a, b = rand_uint(rng, size), rand_uint(rng, size)
            c.add("add", a, b, a + b)
            c.add("sub", a, b, a - b if a >= b else "none")
            c.add("mul", a, b, a * b)
    for size in sizes + karatsuba:
        for _ in range(10 if size < 1000 else 4):
            a = rand_uint(rng, size * 2)
            b = rand_uint(rng, size) or 1
            q, r = divmod(a, b)
            c.add("divrem", a, b, f"{q} {r}")
    # Algorithm D edge: divisors whose top limb has the high bit set, and quotients needing the add-back step.
    for a, b in [
        ((1 << 128) - 1, (1 << 64) + 1),
        ((1 << 192) - 1, (1 << 128) - 1),
        (0x7FFF800000000000_0000000000000000_0000000000000000, 0x800000000000000000000001),
        ((1 << 96) * 0xFFFFFFFF, (1 << 64) - 1),
        (0x1_0000_0000_0000_0000_0000_0003, 0x2_0000_0000_0000_0001),
    ]:
        q, r = divmod(a, b)
        c.add("divrem", a, b, f"{q} {r}")
    for _ in range(25):
        a = rand_uint(rng, 300)
        e = rng.randint(0, 40)
        c.add("pow", a, e, a**e)
    for bits in [16, 64, 128, 256, 512, 1024, 2048]:
        for _ in range(4 if bits < 1024 else 2):
            m = rand_uint(rng, bits) | 1
            a = rand_uint(rng, bits)
            e = rand_uint(rng, bits)
            c.add("modpow", a, e, m, pow(a, e, m))
    c.add("modpow", 5, 0, 1, 0)
    c.add("modpow", 0, 0, 7, 1)
    for _ in range(30):
        a, b = rand_uint(rng, 400), rand_uint(rng, 400)
        g = rand_uint(rng, 100)
        c.add("gcd", a * g, b * g, math.gcd(a * g, b * g))
        c.add("lcm", a, b, a * b // math.gcd(a, b) if a and b else 0)
    for _ in range(30):
        a = rand_uint(rng, 1200)
        c.add("sqrt", a, isqrt_n(a, 2))
        n = rng.randint(2, 7)
        c.add("nroot", a, n, isqrt_n(a, n))
    for v in [0, 1, 3, 4, 15, 16, 17, (1 << 64) - 1, 1 << 64, (1 << 128) + 1]:
        c.add("sqrt", v, isqrt_n(v, 2))
    for _ in range(30):
        a = rand_uint(rng, 700)
        n = rng.randint(0, 300)
        c.add("shl", a, n, a << n)
        c.add("shr", a, n, a >> n)
    for _ in range(30):
        a, b = rand_uint(rng, 300), rand_uint(rng, 300)
        c.add("and", a, b, a & b)
        c.add("or", a, b, a | b)
        c.add("xor", a, b, a ^ b)
    for radix in range(2, 37):
        a = rand_uint(rng, 500)
        c.add("toradix", a, radix, to_radix(a, radix))
        text = to_radix(a, radix)
        mixed = "".join(ch.upper() if rng.random() < 0.5 else ch for ch in text)
        c.add("fromradix", mixed, radix, a)
    c.add("toradix", 0, 16, "0")
    for text, radix in [("", 10), ("12a", 10), ("+1", 10), ("-1", 10), ("1 2", 10), ("z", 35), ("10", 37), ("10", 1)]:
        try:
            expected = parse_int(text, radix, signed=False)
        except ParseError as e:
            expected = f"err:{e}"
        c.add("fromradix", text, radix, expected)
    for _ in range(40):
        a = rand_uint(rng, 1100)
        c.add("f64", a, int_to_f64_bits(a))
    # Ties and near-ties of the float conversion.
    for v in [(1 << 53) + 1, (1 << 54) + 2, (1 << 54) + 6, (1 << 64) + (1 << 11), ((1 << 53) + 1) << 70, (((1 << 53) + 1) << 70) + 1, (1 << 1024) - 1, 1 << 1024]:
        c.add("f64", v, int_to_f64_bits(v))
    for _ in range(20):
        a = rand_uint(rng, 200)
        c.add("bytes", a, a.to_bytes((a.bit_length() + 7) // 8, "big").hex())
    return c


def rand_int(rng, bits_max):
    v = rand_uint(rng, bits_max)
    return -v if rng.random() < 0.5 else v


def gen_bigint(rng):
    c = Cases()
    for size in [8, 63, 64, 65, 127, 128, 129, 300, 1500]:
        for _ in range(10 if size < 1000 else 4):
            a, b = rand_int(rng, size), rand_int(rng, size)
            c.add("add", a, b, a + b)
            c.add("sub", a, b, a - b)
            c.add("mul", a, b, a * b)
            if b:
                c.add("div", a, b, trunc_div(a, b))
                c.add("rem", a, b, trunc_rem(a, b))
                c.add("divfloor", a, b, a // b)
                c.add("modfloor", a, b, a % b)
                q = trunc_div(a, b)
                r = trunc_rem(a, b)
                if r < 0:
                    q, r = (q + 1, r - b) if b < 0 else (q - 1, r + b)
                c.add("diveuclid", a, b, q)
                c.add("remeuclid", a, b, r)
    for a, b in [(7, 2), (-7, 2), (7, -2), (-7, -2), (5, 2), (-5, 2), (1, 3), (-1, 3), (2, 3), (-2, 3), (0, 5)]:
        for mode in MODES:
            c.add("divround", a, b, mode, div_round(a, b, mode))
    for _ in range(30):
        a, b = rand_int(rng, 200), rand_int(rng, 100) or 1
        mode = rng.choice(MODES)
        c.add("divround", a, b, mode, div_round(a, b, mode))
    for _ in range(40):
        a, b = rand_int(rng, 300), rand_int(rng, 300)
        c.add("and", a, b, a & b)
        c.add("or", a, b, a | b)
        c.add("xor", a, b, a ^ b)
        c.add("not", a, ~a)
        n = rng.randint(0, 200)
        c.add("shr", a, n, a >> n)
        c.add("shl", a, n, a << n)
    for _ in range(20):
        a = rand_int(rng, 200)
        e = rng.randint(0, 25)
        c.add("pow", a, e, a**e)
    for _ in range(40):
        m = rand_uint(rng, 256) + 2
        a = rand_int(rng, 256)
        e = rand_int(rng, 256)
        try:
            expected = pow(a, e, m)
        except ValueError:
            expected = "none"
        c.add("modpow", a, e, m, expected)
        try:
            inv = pow(a, -1, m)
        except ValueError:
            inv = "none"
        c.add("modinv", a, m, inv)
    c.add("modpow", 3, 5, 0, "none")
    c.add("modpow", 3, 5, -7, "none")
    for _ in range(30):
        a, b = rand_int(rng, 300), rand_int(rng, 300)
        c.add("egcd", a, b, math.gcd(a, b))
    c.add("egcd", 0, 0, 0)
    c.add("egcd", 0, -5, 5)
    for v in [0, 1, -1, (1 << 63) - 1, -(1 << 63), 1 << 63, -(1 << 63) - 1, (1 << 64) - 1]:
        c.add("toi64", v, v if -(1 << 63) <= v < (1 << 63) else "none")
    for v in [(1 << 127) - 1, -(1 << 127), 1 << 127, -(1 << 127) - 1]:
        c.add("toi128", v, v if -(1 << 127) <= v < (1 << 127) else "none")
    for _ in range(30):
        a = rand_int(rng, 1100)
        c.add("f64", a, int_to_f64_bits(a))
    for _ in range(20):
        radix = rng.randint(2, 36)
        a = rand_int(rng, 300)
        text = ("-" if a < 0 else "") + to_radix(abs(a), radix)
        c.add("toradix", a, radix, text)
        c.add("fromradix", text, radix, a)
    for text in ["", "-", "+", "+12", "--1", "1-", "12 ", " 12", "0x10", "007"]:
        try:
            expected = parse_int(text)
        except ParseError as e:
            expected = f"err:{e}"
        c.add("parse", text, expected)
    for value, spec, expected in [
        (-42, ">8", "     -42"),
        (42, "+", "+42"),
        (-42, "08", "-0000042"),
        (42, "*^9", "***42****"),
        (123456789012345678901234567890, "<35", "123456789012345678901234567890     "),
        (-7, "", "-7"),
    ]:
        c.add("fmt", value, spec, expected)
    return c


def rand_rational(rng, bits=120):
    n = rand_int(rng, bits)
    d = rand_uint(rng, bits) or 1
    return Fraction(n, d)


def gen_rational(rng):
    c = Cases()
    for _ in range(60):
        a, b = rand_rational(rng), rand_rational(rng)
        c.add("add", rat_text(a), rat_text(b), rat_text(a + b))
        c.add("sub", rat_text(a), rat_text(b), rat_text(a - b))
        c.add("mul", rat_text(a), rat_text(b), rat_text(a * b))
        c.add("div", rat_text(a), rat_text(b), rat_text(a / b) if b else "none")
        if b:
            q = trunc_div(a.numerator * b.denominator, a.denominator * b.numerator)
            c.add("rem", rat_text(a), rat_text(b), rat_text(a - b * q))
        c.add("cmp", rat_text(a), rat_text(b), cmp(a, b))
    c.add("div", "1/2", "0", "none")
    for _ in range(40):
        a = rand_rational(rng, 80)
        c.add("floor", rat_text(a), a.numerator // a.denominator)
        c.add("ceil", rat_text(a), -((-a.numerator) // a.denominator))
        c.add("trunc", rat_text(a), trunc_div(a.numerator, a.denominator))
        c.add("round", rat_text(a), div_round(a.numerator, a.denominator, "half_up"))
        dp = rng.randint(0, 30)
        mode = rng.choice(MODES)
        c.add("dec", rat_text(a), dp, mode, point_string(div_round(a.numerator * 10**dp, a.denominator, mode), dp))
        e = rng.randint(-6, 6)
        c.add("pow", rat_text(a), e, rat_text(a**e) if a or e >= 0 else "none")
    for x in ["5/8", "-5/8", "3/8", "-3/8", "1/2", "-1/2", "5/2", "-5/2"]:
        for mode in MODES:
            r = parse_rational(x)
            c.add("dec", x, 0, mode, point_string(div_round(r.numerator, r.denominator, mode), 0))
            c.add("dec", x, 1, mode, point_string(div_round(r.numerator * 10, r.denominator, mode), 1))
    for _ in range(40):
        a = rand_rational(rng, 200)
        c.add("f64", rat_text(a), f"{f64_bits(float(a)):016x}")
    for x in [0.1, -0.1, 0.5, 1e300, -2.5e-300, 5e-324, 1.7976931348623157e308, 123.456, 0.0, -0.0]:
        bits = f"{f64_bits(x):016x}"
        c.add("fromf64", bits, rat_text(Fraction(x)))
    for text in ["3/4", "-6/4", "6/-4", "+10/5", "0/7", "1.5", "-1.25e-3", "12e2", ".5", "5.", "1/0", "/3", "3/", "1/2/3", "1.5/2", "", "-", "1e", "1e+", "e5", "1.2.3", "1x"]:
        try:
            expected = rat_text(parse_rational(text))
        except ParseError as e:
            expected = f"err:{e}"
        c.add("parse", text, expected)
    for value, spec, expected in [("1/3", ".4", "0.3333"), ("-2/3", ".3", "-0.667"), ("7/2", ">6", "   7/2"), ("7/2", "+", "+7/2"), ("-1/1000", ".2", "-0.00"), ("5", "05", "00005")]:
        c.add("fmt", value, spec, expected)
    return c


def rand_decimal_text(rng):
    kind = rng.random()
    if kind < 0.6:
        digits = rng.randint(1, 20)
        scale = rng.randint(0, min(digits + 2, 28))
    elif kind < 0.85:
        digits = rng.randint(20, 29)
        scale = rng.randint(0, 28)
    else:
        digits = rng.randint(1, 8)
        scale = rng.randint(0, 6)
    coeff = rng.randrange(10 ** (digits - 1), 10**digits)
    if coeff > MASK96:
        coeff //= 10
    sign = "-" if rng.random() < 0.4 else ""
    return sign + point_string(coeff, scale)


def gen_decimal(rng):
    c = Cases()
    for _ in range(120):
        ta, tb = rand_decimal_text(rng), rand_decimal_text(rng)
        a, b = dec_parse(ta), dec_parse(tb)
        c.add("add", ta, tb, opt(dec_add(a, b)))
        c.add("sub", ta, tb, opt(dec_add(a, (-b[0], b[1]))))
        c.add("mul", ta, tb, opt(dec_mul(a, b)))
        c.add("div", ta, tb, opt(dec_div(a, b)))
        c.add("rem", ta, tb, opt(dec_rem(a, b)))
        c.add("cmp", ta, tb, cmp(dec_value(a), dec_value(b)))
    for ta, tb in [
        ("0.1", "0.2"),
        ("1.10", "2.205"),
        ("79228162514264337593543950335", "1"),
        ("79228162514264337593543950335", "0.4"),
        ("79228162514264337593543950335", "0.5"),
        ("-79228162514264337593543950335", "-1"),
        ("1", "3"),
        ("2", "3"),
        ("10", "4"),
        ("1.00", "1"),
        ("0.0000000000000000000000000001", "0.0000000000000000000000000001"),
        ("0.0000000000000000000000000001", "10"),
        ("7922816251426433759354395033.5", "10"),
        ("1", "0"),
        ("0", "0"),
        ("1.5", "2.0"),
        ("-7.5", "2"),
        ("7.5", "-2"),
        ("1e-28", "0.5"),
        ("12345678901234567890.123456789", "98765.4321"),
    ]:
        a, b = dec_parse(ta), dec_parse(tb)
        c.add("add", ta, tb, opt(dec_add(a, b)))
        c.add("mul", ta, tb, opt(dec_mul(a, b)))
        c.add("div", ta, tb, opt(dec_div(a, b)))
        c.add("rem", ta, tb, opt(dec_rem(a, b)))
    for _ in range(60):
        ta = rand_decimal_text(rng)
        a = dec_parse(ta)
        dp = rng.randint(0, 28)
        mode = rng.choice(MODES)
        c.add("round", ta, dp, mode, dec_text(dec_round(a, dp, mode)))
        scale = rng.randint(0, 30)
        c.add("rescale", ta, scale, mode, opt(dec_rescale(a, scale, mode)))
        p = rng.randint(0, 30)
        c.add("fmt", ta, p, dec_fmt(a, p))
        c.add("f64", ta, f"{f64_bits(float(dec_value(a))):016x}")
        c.add("bits", ta, dec_bits(a))
    for x in ["2.5", "-2.5", "3.5", "-3.5", "2.45", "-2.45", "2.55", "0.5", "-0.5", "1.0"]:
        a = dec_parse(x)
        for mode in MODES:
            c.add("round", x, 0, mode, dec_text(dec_round(a, 0, mode)))
            c.add("round", x, 1, mode, dec_text(dec_round(a, 1, mode)))
    for text in [
        "0", "-0", "0.000", "-0.0", "1.50", "-1.50", "+3", "1.5e3", "1.5E-3", "12e-30", "1e-29", "1e-30", "0e5",
        "79228162514264337593543950335", "79228162514264337593543950336", "-79228162514264337593543950335.4",
        "79228162514264337593543950335.5", "1e28", "1e29", "9.9e28", "0.12345678901234567890123456789",
        "0.00000000000000000000000000005", "0.00000000000000000000000000015", "3.14159265358979323846264338327950288",
        "", "-", ".", "1.2.3", "1e", "1e+", "e5", "1x", "1_000", " 1", "1e1000001",
    ]:
        try:
            expected = dec_text(dec_parse(text))
        except ParseError as e:
            expected = f"err:{e}"
        c.add("parse", text, expected)
    for value, spec, expected in [("-1.50", ">8", "   -1.50"), ("1.5", "+", "+1.5"), ("-1.5", "08.3", "-001.500"), ("2.675", ".2", "2.68"), ("2.665", ".2", "2.66"), ("-0.001", ".2", "-0.00")]:
        c.add("fmtspec", value, spec, expected)
    for text in ["1/3", "-2/3", "1/7", "79228162514264337593543950335/1", "158456325028528675187087900671/2", "158456325028528675187087900672/1", "1/100000000000000000000000000000"]:
        r = parse_rational(text)
        for mode in ["half_even", "up", "floor"]:
            c.add("fromrat", text, mode, opt(fit(r, MAX_SCALE, mode)))
    return c


def rand_bd_text(rng):
    digits = rng.randint(1, 60)
    coeff = rng.randrange(10 ** (digits - 1), 10**digits)
    sign = "-" if rng.random() < 0.4 else ""
    if rng.random() < 0.2:
        return f"{sign}{coeff}e{rng.randint(-10, 10)}"
    return sign + point_string(coeff, rng.randint(0, digits + 3))


def gen_bigdecimal(rng):
    c = Cases()
    for _ in range(80):
        ta, tb = rand_bd_text(rng), rand_bd_text(rng)
        a, b = bd_parse(ta), bd_parse(tb)
        x, y, s = bd_align(a, b)
        c.add("add", ta, tb, bd_text((x + y, s)))
        c.add("sub", ta, tb, bd_text((x - y, s)))
        c.add("mul", ta, tb, bd_text((a[0] * b[0], a[1] + b[1])))
        c.add("rem", ta, tb, bd_text((trunc_rem(x, y), s)))
        c.add("div", ta, tb, bd_text(bd_div(a, b)))
        scale = rng.randint(-5, 60)
        mode = rng.choice(MODES)
        c.add("divwith", ta, tb, scale, mode, bd_text(bd_div_with(a, b, scale, mode)))
        c.add("cmp", ta, tb, cmp(bd_value(a), bd_value(b)))
        c.add("sci", ta, bd_sci(a))
        digits = rng.randint(1, 30)
        c.add("sig", ta, digits, mode, bd_text(bd_round_sig(a, digits, mode)))
    for ta, tb in [("1", "3"), ("1", "8"), ("1", "4"), ("10", "0.25"), ("2", "7"), ("-6.25", "2.5"), ("1", "1024"), ("0", "5"), ("100", "1")]:
        a, b = bd_parse(ta), bd_parse(tb)
        c.add("divexact", ta, tb, opt(bd_div_exact(a, b), bd_text))
        c.add("div", ta, tb, bd_text(bd_div(a, b)))
    c.add("divexact", "1", "0", "none")
    for text in ["1.50", "-1.5e3", "12e-2", "0.000", "-0", "123456789012345678901234567890.123456789", "1e", "", "1.2.3", "+.5"]:
        try:
            expected = bd_text(bd_parse(text))
        except ParseError as e:
            expected = f"err:{e}"
        c.add("parse", text, expected)
    for value, spec, expected in [("-1.50", ">8", "   -1.50"), ("1.25", ".1", "1.2"), ("1.35", ".1", "1.4"), ("15e2", "", "1500"), ("1.5", ".4", "1.5000"), ("7", "+05", "+0007")]:
        c.add("fmt", value, spec, expected)
    for x in ["0.1", "-123.456", "1e-300", "6.02214076e23"]:
        c.add("f64", x, f"{f64_bits(float(bd_value(bd_parse(x)))):016x}")
    for x in [0.1, -0.5, 1e-5, 2.0**-30]:
        bits = f"{f64_bits(x):016x}"
        c.add("fromf64", bits, bd_text(bd_from_rational_exact(Fraction(x))))
    return c


def gen_advanced(rng):
    c = Cases()

    def add(kind, op, *fields):
        key = f"{kind}_{op}"
        n = c.counts.get(key, 0)
        c.counts[key] = n + 1
        c.lines.append("|".join([f"{key}_{n}", op, *[str(field) for field in fields]]))

    # Integer number theory, roots, bit queries, and signed encodings.
    add("uint", "factorial", 20, math.factorial(20))
    add("uint", "binomial", 100, 50, math.comb(100, 50))
    add("uint", "cbrt", 10**60 + 123, isqrt_n(10**60 + 123, 3))
    add("uint", "prime", 2**127 - 1, 12, "true")
    add("uint", "prime", 561, 12, "false")
    add("uint", "ilog2", 1024, 10)
    add("uint", "ilog10", 999, 2)
    add("uint", "trailingzeros", 40, 3)
    add("uint", "countones", 255, 8)
    add("int", "factorial", 20, math.factorial(20))
    add("int", "binomial", 20, 6, math.comb(20, 6))
    add("int", "cbrt", -9, -3)
    add("int", "nroot", -9, 3, -3)
    add("int", "nroot", -9, 2, "none")
    add("int", "signedbytes", -129, "ff7f 7fff")
    add("int", "prime", 97, 8, "true")
    add("int", "prime", -97, 8, "false")
    add("int", "ilog2", -1024, 10)
    add("int", "ilog10", -999, 2)
    add("int", "trailingzeros", -40, 3)
    add("int", "countones", -255, 8)

    # Rational approximations and canonical continued fractions.
    add("rat", "limitden", "3.141592653589793", 1000, "355/113")
    add("rat", "cf", "415/93", "4 2 6 7")
    add("rat", "fromcf", 4, 2, 6, 7, "415/93")

    # Bounded Decimal methods.
    add("dec", "powi", 2, 10, "1024")
    add("dec", "sqrt", 4, "2")
    add("dec", "ln", 1, "0")
    add("dec", "exp", 0, "1")
    add("dec", "exp", 1, "2.7182818284590452353602874714")
    add("dec", "clamp", "-3", "0", "10", "0")

    # High precision decimal constants, roots, logs, powers, and inverse/trigonometric functions.
    add("bdec", "pi", 20, "3.1415926535897932385")
    add("bdec", "e", 20, "2.7182818284590452354")
    add("bdec", "exp", 1, 20, "2.7182818284590452354")
    add("bdec", "exp", -1, 20, "0.36787944117144232160")
    add("bdec", "ln", 2, 20, "0.69314718055994530942")
    add("bdec", "log2", 8, 20, "3.0000000000000000000")
    add("bdec", "log10", 1000, 20, "3.0000000000000000000")
    add("bdec", "powi", 2, 10, 20, "1024")
    add("bdec", "powf", 16, "0.5", 20, "4.0000000000000000000")
    add("bdec", "powf", -2, 3, 20, "-8")
    add("bdec", "powf", -2, "0.5", 20, "none")
    add("bdec", "sqrt", 2, 20, "1.4142135623730950488")
    add("bdec", "cbrt", -27, 20, "-3.0000000000000000000")
    add("bdec", "nroot", 81, 4, 20, "3.0000000000000000000")
    add("bdec", "sin", 0, 20, "0")
    add("bdec", "cos", 0, 20, "1")
    add("bdec", "tan", 0, 20, "0")
    add("bdec", "tan", "1.5707963267948966192313216916397514", 20, "none")
    add("bdec", "asin", "0.5", 20, "0.52359877559829887308")
    add("bdec", "acos", "0.5", 20, "1.0471975511965977462")
    add("bdec", "atan", 1, 20, "0.78539816339744830962")
    add("bdec", "floor", "-1.25", -2)
    add("bdec", "ceil", "-1.25", -1)
    add("bdec", "trunc", "-1.25", -1)
    add("bdec", "fract", "-1.25", "-0.25")
    add("bdec", "contextdiv", 1, 3, 3, "half_even", "0.333")
    return c


FILES = {
    "biguint.kat": (gen_biguint, 5680),
    "bigint.kat": (gen_bigint, 5681),
    "rational.kat": (gen_rational, 5682),
    "decimal.kat": (gen_decimal, 5683),
    "bigdecimal.kat": (gen_bigdecimal, 5684),
    "advanced.kat": (gen_advanced, 1476),
}


def render(name):
    generate, seed = FILES[name]
    cases = generate(random.Random(seed))
    header = [
        f"Known answers for the bignum package (issue #568), written by tests/bignum/regenerate.py (seed {seed}).",
        "Do not edit by hand: change the generator and rerun it. A line is name|op|arguments...|expected.",
    ]
    return cases.text(header)


def main():
    check = "--check" in sys.argv[1:]
    stale = []
    for name in FILES:
        text = render(name)
        path = HERE / name
        if check:
            if not path.exists() or path.read_text(encoding="utf-8") != text:
                stale.append(name)
        else:
            path.write_text(text, encoding="utf-8", newline="\n")
    if stale:
        print("out of date: " + ", ".join(stale) + " (run python3 tests/bignum/regenerate.py)")
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
