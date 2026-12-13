---
title: Arbitrary precision with bignum
description: Work with BigUint, BigInt, Rational, Decimal, and BigDecimal for exact and high precision calculations.
---

The official `bignum` package ships with Carrot. Import it directly; it does not need a dependency entry in
`carrot.toml`.

```carrot
use bignum.{BigDecimal, BigInt, BigUint, DecimalContext, Rational, RoundingMode}

fn main() {
    let combinations = BigUint.binomial(100, 50)
    println("100 choose 50 = {combinations}")

    let exact = Rational.from_ratio_i64(1, 3).unwrap()
    println("one third = {exact}; to 8 places = {exact:.8}")

    let pi = BigDecimal.pi(40)
    let root = BigDecimal.from_i64(2).sqrt(40).unwrap()
    println("pi = {pi}")
    println("sqrt(2) = {root}")

    let context = DecimalContext.new(12, RoundingMode.HalfEven)
    let one = BigDecimal.from_i64(1)
    let three = BigDecimal.from_i64(3)
    println("one third at 12 digits = {}", context.div(&one, &three).unwrap())
}
```

## Choosing a number type

- `BigUint` and `BigInt` provide integers without a fixed bit limit. They include roots, combinatorics, modular
  arithmetic, probable-prime checks, bit queries, and conversions to and from byte arrays. `BigInt` byte arrays use
  signed two's-complement encoding.
- `Rational` keeps fractions exact and reduced. Use `continued_fraction` and `limit_denominator` when an exact value
  needs a small-denominator approximation, such as a decimal approximation to a measured quantity.
- `Decimal` stores a bounded 96-bit coefficient and up to 28 decimal places, which fits common money and accounting
  values. Checked arithmetic and its transcendental methods return `Option` when a value cannot fit.
- `BigDecimal` stores a coefficient and scale without a fixed precision limit. Division and transcendental
  operations take a significant-digit count or a scale, so rounding stays explicit.

```carrot
use bignum.{BigDecimal, BigInt, BigUint, Rational}

fn main() {
    let x = BigDecimal.parse("123456789012345678901234567890.25").unwrap()
    println("log10(x) = {}", x.log10(30).unwrap())
    println("sin(0.5) = {}", BigDecimal.parse("0.5").unwrap().sin(30))

    let negative = BigInt.from_i64(-129)
    println("signed bytes = {}", negative.to_signed_bytes_be().to_hex())

    let measured = Rational.parse("3.141592653589793").unwrap()
    let max_denominator = BigUint.from_u64(1000)
    println("small fraction = {}", measured.limit_denominator(&max_denominator))
}
```

`DecimalContext { precision, rounding }` groups the same policy for a sequence of rounded calculations. Its `add`,
`sub`, `mul`, `div`, `sqrt`, `ln`, and `exp` methods return results at that significant-digit precision. See the
[bignum specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/bignum.md) for domains, rounding rules,
and the full API. `BigDecimal.tan` returns `None` when the requested precision cannot distinguish its input from a
tangent pole.
