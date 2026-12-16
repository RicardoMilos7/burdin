---
title: Portable SIMD
description: Work with many numeric lanes at once using safe portable vectors, masks, and reductions.
---

The official `simd` package applies an operation to multiple numeric lanes at once.
LLVM generates vector instructions for x86-64 or arm64, splitting wide vectors
when needed. Import it with `use simd`; no dependency entry or unsafe block is needed.

```carrot
use simd

fn main() {
    let samples = simd.f32x4.from_array([-2.0, -0.5, 0.5, 2.0])
    let limited = samples.clamp(&simd.f32x4.splat(-1.0), &simd.f32x4.splat(1.0))
    assert_eq(limited.get(0), -1.0)
    assert_eq(limited.get(3), 1.0)
    println("{limited:?}")
}
```

Use the aliases (`f32x4`, `f32x8`, `i32x4`, `u8x16`, `u8x32`, and more) or
import `use simd.{Simd, Mask}` for `Simd<T, N>` and `Mask<T, N>`. Elements are
8/16/32/64-bit signed and unsigned integers or `f32`/`f64`. Lane counts are powers
of two from 1 to 64. `value.lanes()` returns the lane count.

## Comparisons and selection

Operators `+ - * /` work lane by lane; integer `% & | ^ !` and `shl`/`shr` do too.
Integer operations wrap even in debug builds. Choose `saturating_add` or
`saturating_sub` when overflow should clamp to the element bounds.

`==` compares entire vectors. `simd_eq`, `simd_ne`, `simd_lt`, `simd_le`,
`simd_gt`, and `simd_ge` return masks. A true lane in `select(a, b)` chooses `a`.

```carrot
use simd

fn main() {
    let values = simd.i32x4.from_array([1, 8, 3, 10])
    let large = values.simd_gt(&simd.i32x4.splat(5))
    assert_eq(large.to_bitmask(), 10)
    assert(large.any())
    assert(!large.all())
    let count = large.select(&simd.i32x4.splat(1), &simd.i32x4.splat(0)).reduce_sum()
    assert_eq(count, 2)
}
```

Masks also support `& | ^ !`, `from_bitmask`, `from_array`, `to_array`, and `get`.
The least significant bit is lane zero; a bitmask fits in `u64`, even for 64 lanes.

## Memory and tails

`from_array` copies a fixed array into a vector. `load`/`from_slice` check for at
least N elements. `load_or_default` fills missing elements with zero; use it for
the last partial chunk. `store(&mut array)` and `store_slice(&mut list, offset)`
check capacity before writing and preserve elements outside the destination range.

```carrot
use simd

fn main() {
    let tail = [7, 8]
    let vector = simd.i32x4.load_or_default(tail[0..2])
    assert_eq(vector.reduce_sum(), 15)
    let mut output = [0; 5]
    vector.store(&mut output)
    assert_eq(output[0], 7)
    assert_eq(output[3], 0)
}
```

Zero-filled inactive lanes can match a zero needle or satisfy a comparison. Limit
the mask to active lanes, or use a scalar tail when searching or counting.

## Math and rearrangement

Reduce with `reduce_sum`, `reduce_product`, `reduce_min`, `reduce_max`, or integer
`reduce_and`/`reduce_or`/`reduce_xor`. Float sums and products fold left to right
from lane zero without reassociation. An algorithm accumulating multiple chunks
in separate lanes can still group its values differently from a scalar loop.

`min`, `max`, `abs`, `clamp`, and float `sqrt`, `mul_add`, `floor`, `ceil`, `round`,
`trunc` operate lane by lane. `mul_add` is fused; `round` breaks ties away from
zero. Min/max ignore one NaN, and their signed-zero results are -0/+0 respectively.
Clamp preserves an input NaN and an in-range signed zero, following scalar clamp.

`reverse`, `rotate_lanes_left`/`right`, checked `swizzle`, and
`interleave`/`deinterleave` rearrange lanes. `cast<U>()` converts each lane using
scalar `as` rules, including saturating float-to-integer conversions.

The package has [ten complete scalar/SIMD example programs](https://github.com/RicardoMilos7/carrot/tree/main/packages/simd/examples).
Each starts with the scalar function in a comment, then implements the SIMD program.
The [package guide](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/README.md)
lists their uses and the [specification](https://github.com/RicardoMilos7/carrot/blob/main/spec/simd.md)
defines layout, arithmetic, and IEEE edge cases.

Vectors use ordinary scalar-aligned arrays at function boundaries and native LLVM
vector values inside operations. There is no runtime CPU dispatch. Stores into
borrowed slice views, associated constants such as `LANES`, and array const
parameters for swizzles are not exposed; use the documented store methods,
`value.lanes()`, and checked index arrays.
