# bignum

Arbitrary-precision integers, exact fractions, and decimal floating point for finance, cryptography, and exact
arithmetic (issue #568; `spec/bignum.md`). It is an official package: it ships with the compiler, and `use bignum`
loads it with no manifest entry.

```carrot
use bignum.{BigDecimal, BigInt, BigUint, Decimal, Rational, RoundingMode}
```

## What it provides

- **`BigUint`** and **`BigInt`**: integers of any size. `+ - * / %`, `& | ^`, unary `-` and `!` (on `BigInt`), and the
  comparisons are operators. Multiplication switches from schoolbook to Karatsuba at 32 limbs; division is Knuth's
  algorithm D. Also `pow`, `mod_pow`, `mod_inverse`, `gcd`, `lcm`, `extended_gcd`, `sqrt`, `nth_root`, `shl`/`shr`,
  bit access, floor and Euclidean division, conversion to and from `u64`/`i64`/`u128`/`i128`/`f64`/bytes, and radix
  2 to 36 (`to_str_radix`, `from_str_radix`).
- **`Rational`**: an exact fraction, always in lowest terms with a positive denominator. Arithmetic, comparison,
  `floor`/`ceil`/`round`, `pow`, the exact value of an `f64` (`from_f64`), and decimal expansion with a rounding mode.
- **`Decimal`**: a fixed 128-bit decimal (a 96-bit coefficient, a scale of 0 to 28, and a sign): about 28 significant
  digits, exact for amounts such as `0.1`. Overflow is `None` from the `checked_*` methods and a panic from the
  operators.
- **`BigDecimal`**: a decimal of any size and precision. `+ - * %` are exact; division takes an explicit scale and
  rounding mode (`div_with`) or is exact or `None` (`div_exact`).
- **`RoundingMode`**: `HalfEven` (the default), `HalfUp`, `HalfDown`, `Up`, `Down`, `Ceiling`, and `Floor`.

Every type parses from text with `parse`, prints with `{}`, and honors the format specifiers: width, fill,
alignment, `+`, `0`, and, for the fractional types, a precision (`{:.2}` rounds half to even).

```carrot
use bignum.{BigInt, Decimal, Rational, RoundingMode}

fn main() {
    // 2^200, exactly.
    let big = BigInt.from_i64(2).pow(200)
    println("{big}")

    // Money: no binary rounding error.
    let price = Decimal.parse("19.99").unwrap()
    let total = price * Decimal.from_i64(3)
    println("total {total}")                                   // total 59.97
    let tax = (total * Decimal.parse("0.0825").unwrap()).round_dp_with(2, RoundingMode.HalfUp)
    println("tax {tax}")                                       // tax 4.95

    // Exact fractions.
    let third = Rational.from_ratio_i64(1, 3).unwrap()
    println("{} = {:.5}", third + third, third + third)        // 2/3 = 0.66667
}
```

## Errors

Parsing returns `Result<T, BigNumError>`: `Empty`, `InvalidDigit { position }` (the byte offset of the first bad
character), `InvalidRadix { radix }`, `ZeroDenominator`, and `Overflow` (a `Decimal` out of range). Operations that
can fail have a `checked_*` form returning `Option`; the operators panic instead, like the built-in integers on a zero
divisor.

## Tests

`carrot test packages/bignum` runs the property tests against `i64`/`u64`, Karatsuba against schoolbook
multiplication, and the behaviors of hashing, sorting, and panics. `target/carrot_test_driver check_bignum` runs about 5,000
known-answer cases in `tests/bignum/*.kat`, which `carrot_test_driver regen_bignum` computes independently with Python's
integers and fractions.
