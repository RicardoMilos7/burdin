# simd

Portable, safe SIMD for Carrot. Version `0.1.0`; import with `use simd`.
LLVM emits native vector operations and splits wider vectors for the selected target.
No CPU detection, feature attributes, or unsafe blocks are needed.

```carrot
use simd

fn main() {
    let a = simd.f32x4.from_array([1.0, 2.0, 3.0, 4.0])
    let b = simd.f32x4.splat(2.0)
    let selected = a.simd_gt(&b).select(&a, &b)
    assert_eq((a * b).reduce_sum(), 20.0)
    println("selected: {selected:?}")
}
```

For generic code, import `use simd.{Simd, Mask}` and write `Simd<f32, 4>` or
`Mask<f32, 4>`. Aliases cover every combination of `i8`, `i16`, `i32`, `i64`,
`u8`, `u16`, `u32`, `u64`, `f32`, `f64` with 1, 2, 4, 8, 16, 32, or 64 lanes.

- Construct with `splat`, `from_array`, `load`/`from_slice`, or `load_or_default`
  for a zero-filled tail. Read `get`, replace a lane with `with`, copy `to_array`,
  or query `value.lanes()`.
- Use `+ - * /`, unary `-`, integer `% & | ^ !`, and `shl`/`shr`. Integers wrap
  in every build profile. Division by zero panics; signed MIN / -1 wraps to MIN.
  `saturating_add` and `saturating_sub` clamp instead of wrapping.
- Lane comparisons use `simd_eq`, `simd_ne`, `simd_lt`, `simd_le`, `simd_gt`,
  `simd_ge`. `==` remains whole-vector equality. Masks provide `any`, `all`,
  `get`, `select`, boolean operators, `from_array`/`to_array`, and bitmasks with
  lane zero in the least significant bit.
- Reduce with `reduce_sum`, `reduce_product`, `reduce_min`, `reduce_max`, and
  integer `reduce_and`/`reduce_or`/`reduce_xor`. Float sum and product fold from
  lane zero, left to right, without reassociation. A vectorized algorithm can
  still group its inputs differently from a scalar algorithm.
- Use `min`, `max`, `abs`, `clamp`, float `sqrt`, fused `mul_add`, `floor`,
  `ceil`, `round` (ties away from zero), and `trunc`. Min/max ignore a single NaN
  and settle signed-zero ties as -0/+0 respectively.
  Clamp preserves input NaNs and in-range signed zeros, like scalar clamp.
- Rearrange with checked `swizzle`, `reverse`, `rotate_lanes_left`/`right`,
  `interleave`/`deinterleave`. `cast<U>()` follows scalar `as` semantics, including
  saturating float-to-integer conversions.
- `store(&mut array)` writes the first N elements after checking capacity.
  `store_slice(&mut list, offset)` checks an entire List range before writing.
  Neither needs vector alignment. Stores through borrowed slice views are not
  exposed in this version. All values use Carrot's ordinary aggregate ABI,
  scalar alignment, Copy/Clone, Default, Eq, and array-style Debug output.

## Ten scalar/SIMD example programs

Each file starts with the scalar program's function in a comment; the executable
program demonstrates the SIMD version and asserts its result.

| Program | Demonstrates |
| --- | --- |
| [dot_product.ct](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/examples/dot_product.ct) | Float dot product with a partial final vector |
| [byte_search.ct](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/examples/byte_search.ct) | Byte comparison masks and a safe scalar tail |
| [saxpy.ct](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/examples/saxpy.ct) | Scale and add, with explicit fused-rounding guidance |
| [clamp_samples.ct](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/examples/clamp_samples.ct) | Bounding audio samples |
| [brighten_pixels.ct](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/examples/brighten_pixels.ct) | Saturating byte arithmetic |
| [count_above_threshold.ct](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/examples/count_above_threshold.ct) | Comparison, selection, and integer reduction |
| [point_distances.ct](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/examples/point_distances.ct) | Four point distances and vector square root |
| [interleave_audio.ct](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/examples/interleave_audio.ct) | Interleaving and recovering stereo channels |
| [sum_with_tail.ct](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/examples/sum_with_tail.ct) | Wrapping integer reduction with an empty/partial tail |
| [select_discounts.ct](https://github.com/RicardoMilos7/carrot/blob/main/packages/simd/examples/select_discounts.ct) | Conditional price discounts and bitmask ordering |

The precise rules are in [spec/simd.md](https://github.com/RicardoMilos7/carrot/blob/main/spec/simd.md). Run
`python3 tests/check_simd.py` for the integer oracle, IEEE edges, four execution
modes, all examples and doc examples, official pin, invalid calls, and all six
targets' IR/assembly checks. `carrot bench benches/simd` compares scalar/vector
dot products and byte search; measurements depend on target and workload.
