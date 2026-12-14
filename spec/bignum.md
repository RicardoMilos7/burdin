# The `bignum` package

`bignum` is the official package for arbitrary-precision integers, exact fractions, and decimal floating point
(issue #568). It is written in Carrot (`packages/bignum`), ships with the compiler, and is loaded with `use bignum`
and no manifest entry (`spec/packages.md`, PKG15-PKG18). The rules below are normative; the known-answer fixtures in
`tests/bignum` and the `test` items in `packages/bignum/src` are their executable form.

## BN1: The types

| Type | Value | Representation |
| --- | --- | --- |
| `BigUint` | a non-negative integer of any size | 32-bit limbs, least significant first, no trailing zero limb |
| `BigInt` | an integer of any size | a sign and a `BigUint` magnitude; zero is never negative |
| `Rational` | a fraction | a `BigInt` numerator over a positive `BigUint` denominator, in lowest terms |
| `Decimal` | `±c / 10^s` with `c < 2^96` and `0 <= s <= 28` | one `u128` (BN6) |
| `BigDecimal` | `c / 10^s` for any `BigInt` `c` and `i64` `s` | a coefficient and a scale |

Every type is a value: `Clone`, and `Decimal` is also `Copy`. `BigUint`, `BigInt`, and `Rational` have exactly one
representation per value, so `Eq` and `Hash` are derived and compare the value. `Decimal` and `BigDecimal` keep the
written scale (`1.50` is not `1.5` in representation), and their `Eq`, `Ord`, and `Hash` compare the value: `1.5 ==
1.50`, and the two hash alike (the hash is of the normalized value).

## BN2: Operators

The types implement the operator interfaces of `spec/operators.md` (OP2): `Add`, `Sub`, `Mul`, `Div`, `Rem`, and
`Ord`; `BigInt`, `Rational`, `Decimal`, and `BigDecimal` also `Neg`; `BigUint` and `BigInt` also `BitAnd`, `BitOr`,
and `BitXor`; and `BigInt` also `Not`. The operands are borrowed (OP8), so both stay usable, and compound assignment
works through the same interfaces (`acc += x`). A literal never adopts one of these types (OP7): write
`x + BigInt.from_i64(1)`.

An operator panics where the built-in integers would: a zero divisor, a `BigUint` subtraction below zero, and a
`Decimal` overflow. Each such operation has a `checked_` method that returns `Option` instead (`checked_sub`,
`checked_div`, `checked_rem`, and, on `Decimal`, `checked_add`, `checked_sub`, `checked_mul`).

## BN3: `BigUint` arithmetic

Multiplication is schoolbook when either operand has fewer than 32 limbs and Karatsuba otherwise; the result does
not depend on which is used. Division is Knuth's algorithm D. `pow(u32)` is binary exponentiation; `mod_pow` is
left-to-right with a four-bit window, and a zero modulus panics. `gcd` is Euclid's (`gcd(0, 0) = 0`); `lcm` is 0 when
either operand is. `sqrt` and `nth_root` round down. `shl` and `shr` shift by any `usize`. `to_f64` is the nearest
`f64` with ties to even, or infinity beyond `f64.MAX`; `from_f64` truncates and is `None` for NaN, an infinity, or a
value at most -1.

## BN4: `BigInt` arithmetic

`/` truncates toward zero and `%` takes the sign of the dividend, exactly like `i64`. `div_floor` and `mod_floor`
round the quotient toward negative infinity (the remainder takes the sign of the divisor); `div_euclid` and
`rem_euclid` give a remainder in `0..|divisor|`. `div_round(divisor, mode)` rounds the exact quotient with a
`RoundingMode` (BN6). The bitwise operators act on the infinite two's-complement form, like `i64`: `!x` is `-x - 1`,
and `shr` rounds toward negative infinity. `mod_pow(e, m)` is `None` unless `m > 0`; its result is in `0..m`, and a
negative exponent uses `mod_inverse`, which is `None` when the value and `m` share a factor. `extended_gcd` returns
`(g, x, y)` with `g >= 0` and `self * x + other * y == g`.

## BN5: `Rational`

A `Rational` is reduced by the gcd after every operation, and its denominator is positive. `new` and
`from_ratio_i64` are `None` for a zero denominator; `/` panics on a zero divisor and `checked_div` is `None`. `%` is
`a - b * trunc(a / b)`. `pow(i32)` with a negative exponent inverts (it panics for zero). `floor`, `ceil`, `trunc`, and
`round` (half away from zero) give a `BigInt`. `from_f64` is the exact value of a finite float. `to_f64` is the
nearest `f64` with ties to even in the normal range. `to_decimal_string(dp, mode)` is the value rounded to `dp` places
with exactly `dp` digits after the point.

## BN6: `Decimal` and rounding

A `Decimal` is stored in one `u128`: the coefficient in bits 0-95, the scale in bits 96-103, and the sign in bit 127;
every other bit is zero, and zero is never negative. `to_bits` and `from_bits` expose this form (`from_bits` is
`None` for any other bit pattern).

An operation computes its exact result `v` and then **fits** it: it rounds `v` with the operation's rounding mode at
the largest scale `s`, at most the operation's preferred scale, whose coefficient `round(v * 10^s)` is below `2^96`.
When not even `s = 0` fits, the result is an overflow. The preferred scale is the larger operand scale for `+`, `-`,
and `%`; the sum of the scales (at most 28) for `*`; and 28 for `/`, whose result then drops its trailing zeros. So
`1.10 + 2.205` is `3.305`, `1.5 * 2.0` is `3.00`, `10 / 4` is `2.5`, and `1 / 3` is `0.3333333333333333333333333333`.
The arithmetic rounding mode is `HalfEven`.

`RoundingMode` is `HalfEven`, `HalfUp` (a tie away from zero), `HalfDown` (a tie toward zero), `Up` (away from
zero), `Down` (toward zero), `Ceiling`, and `Floor`. `round_dp_with(dp, mode)` rounds to at most `dp` places and
leaves a value with fewer places unchanged; `round_dp` is `HalfEven`; `round`, `trunc`, `floor`, and `ceil` round to
an integer. `rescale(s, mode)` sets the scale exactly and is `None` above 28 or on overflow. `normalize` drops
trailing zeros. `from_rational(r, mode)` fits `r` with `mode`.

## BN7: `BigDecimal`

`+`, `-`, `*`, and `%` are exact (the result has the larger scale for `+`, `-`, and `%`, and the sum of the scales
for `*`). A quotient may have no finite expansion, so division is explicit: `div_with(other, scale, mode)` is the
quotient rounded to `scale` places (`None` for a zero divisor), `div_exact` is the exact quotient with no trailing
zeros or `None`, and the `/` operator is `div_with` at `max(scale of either operand, 0) + 32` places, `HalfEven`,
then normalized. `with_scale(s, mode)` sets the scale; `round_sig(digits, mode)` keeps that many significant digits;
`normalize` drops trailing zeros (and may make the scale negative: `1200` becomes `12` at scale -2).
`to_decimal(mode)` fits the value into a `Decimal` (BN6).

## BN8: Text

`BigUint.from_str_radix(text, radix)` reads digits in radix 2 to 36 (letters in either case) with no sign;
`BigInt.from_str_radix` also accepts one leading `+` or `-`. `parse` is radix 10. `Decimal.parse`,
`BigDecimal.parse`, and `Rational.parse` read `[sign]digits[.digits][(e|E)[sign]digits]`, with at least one digit
before or after the point and an exponent of at most 1,000,000 in magnitude; the written scale is kept (`1.50` has
scale 2, `1.5e3` has scale -2 as a `BigDecimal` and 0 as a `Decimal`). `Rational.parse` also reads `n/d`.
`Decimal.parse` rounds digits beyond 28 places `HalfEven` and reports `Overflow` when the integer part does not fit.
There are no underscores, spaces, or radix prefixes.

`Display` prints the decimal digits, with `-` for a negative value, honoring the placeholder's width, fill,
alignment, `+`, and `0` (`spec/format.md`, FM3). A `Rational` prints `n/d`, or `n` for an integer. `Decimal` and
`BigDecimal` print positional digits with the point at the scale (never an exponent). A precision on a `Rational`,
`Decimal`, or `BigDecimal` prints exactly that many places, rounded `HalfEven`; a negative value keeps its `-` even
when it rounds to zero (`-0.00`). `Debug` prints the same text as `Display`. `to_str_radix` and
`BigDecimal.to_scientific_string` give the other forms.

## BN9: Errors

Parsing returns `Result<T, BigNumError>`:

| Variant | When |
| --- | --- |
| `Empty` | the text is empty |
| `InvalidDigit { position }` | the byte offset of the first character that does not belong; a sign, slash, point, or `e` with no digit after it reports the offset where the digit was expected |
| `InvalidRadix { radix }` | a radix outside 2 to 36 (checked first) |
| `ZeroDenominator` | `Rational.parse` of `n/0` |
| `Overflow` | a `Decimal` out of range, or an exponent beyond 1,000,000 |

## BN10: Number theory, approximation, and transcendental functions

`BigUint` exposes `factorial(n)` and `binomial(n, k)` for `u32` inputs; `BigInt` exposes the same operations for
non-negative `i64` inputs up to `u32::MAX`, returning `None` for negative or larger values. The unsigned binomial
returns zero when `k > n`; the signed form returns `None` when `k > n`. `comb` aliases `BigUint.binomial`.
`is_probable_prime(rounds)` rejects values below two and even
composites, then tests the requested deterministic Miller-Rabin witnesses starting at two; zero rounds performs no
witness passes. A `true` result is a probable prime, not a proof for arbitrary-size values. Both integer types provide
`cbrt`, `ilog2`, `ilog10`, `trailing_zeros`, and `count_ones`; logarithms and trailing-zero counts are `None` for
zero, and bit counts on `BigInt` describe its magnitude (not its infinite two's-complement sign extension).
`BigInt.nth_root(n)` rounds down, returns `None` for a negative even root, and panics for `n == 0`. Its cube root
rounds negative values toward negative infinity. Signed byte conversion reads and writes minimal two's-complement
encodings in either endian order; zero encodes as one zero byte and an empty input decodes as zero.

`Rational.is_positive`, `min`, `max`, and `clamp` operate on the exact value; `clamp` panics for reversed bounds.
`limit_denominator(max)` returns the closest value with a positive denominator no greater than `max`, comparing exact
distances and choosing the first continued-fraction bound on a tie. A zero maximum panics. `continued_fraction`
returns the canonical simple continued fraction (a signed first term and positive later terms), and
`from_continued_fraction` accepts that form or returns `None` for an empty sequence or nonpositive later term.

`Decimal.powi`, `sqrt`, `ln`, and `exp` compute through `BigDecimal` and fit the result to `Decimal`, returning
`None` for a domain error or overflow. `min_with`, `max_with`, and `clamp` compare two values; `min()` and `max()` keep
their existing no-argument meanings as the representable limits. `BigDecimal` adds integer powers, real roots, floor,
ceiling, truncation, fractional part, `log2`, `log10`, `powf`, sine, cosine, tangent, inverse trigonometric functions,
and the constants `pi(digits)` and `e(digits)`. Precision arguments count significant decimal digits and round half
to even. Domain failures return `None` for roots, logarithms, tangent inputs too close to a pole to resolve at the
requested precision, and inverse sine/cosine; `powf` supports negative bases only for integral exponents.
`BigDecimal.floor`, `ceil`, and `trunc` return `BigInt`; `fract` returns
the signed fractional part. `BigDecimal.nth_root` returns `None` when `n > i32::MAX`, which is its current internal
exponentiation limit. `DecimalContext { precision, rounding }` supplies context-rounded `add`, `sub`, `mul`,
`div`, `sqrt`, `ln`, and `exp` operations; a zero precision is treated as one digit.

## BN11: Tests

| Rule | Tests |
| --- | --- |
| BN1-BN4 | `tests/bignum/biguint.kat`, `tests/bignum/bigint.kat`; the `test` items in `packages/bignum/src/tests.ct` (property tests against `u64`, `i64`, and `i128`; Karatsuba against schoolbook; division identities; hashing and sorting; panics) |
| BN5 | `tests/bignum/rational.kat`; `rationals stay in lowest terms`, `rational approximations and continued fractions` |
| BN6 | `tests/bignum/decimal.kat`; `decimals agree with i128 at a common scale`, `rounding modes on decimals`, `decimal limits`, `decimal powers and context rounding` |
| BN7 | `tests/bignum/bigdecimal.kat`; `BigDecimal roots, constants, and transcendental functions` |
| BN8-BN10 | the `parse`, `fromradix`, `fmt`, and `advanced` cases of every fixture; `integer number theory and signed byte conversions`; `format specifiers on every type`, `radix conversion round trips` |

`carrot_test_driver regen_bignum` computes every expected answer independently (Python integers and `fractions.Fraction`,
with BN6-BN8 transcribed), and `carrot_test_driver check_bignum` runs the fixtures through `tests/bignum/runner`, checks that
the runner notices a wrong answer, and checks the official pin in `carrot.lock`. CI runs it on Linux, macOS, and
Windows.
