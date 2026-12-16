# Portable SIMD (`simd`, issue #1343)

## SIMD1: Values and layout

`use simd` loads the official package. `Simd<T, N>` accepts `i8`, `i16`, `i32`, `i64`,
`u8`, `u16`, `u32`, `u64`, `f32`, and `f64`; `N` is a power of two from 1 through 64.
Construction and intrinsic calls reject other instances with E0003. The public value
contains an array, with that array's size and scalar alignment. Calls use the ordinary
aggregate ABI; operations load LLVM `<N x T>` values with scalar alignment. LLVM
legalizes vectors for the selected target, without CPU dispatch or feature promises.

`Simd` and `Mask<T, N>` have Copy, Clone, Eq, Debug, and Default value semantics.
`==` compares all lanes (IEEE equality for floats); `simd_eq`, `simd_ne`, `simd_lt`,
`simd_le`, `simd_gt`, and `simd_ge` return masks. This naming preserves the language's
scalar `Eq.eq` contract. Debug formatting prints the lane array.

## SIMD2: Construction and memory

`splat`, `from_array`, `to_array`, `from_slice`/`load`, `store`, `load_or_default`,
`get`, and `with` are safe. Loads and stores require at least N elements and ignore
the remaining elements. Tail loads zero-fill missing lanes. `get` and `with` panic
for an index >= N. Store takes an exclusive reference to an array; `store_slice`
takes an exclusive reference to a List and an offset. Neither requires vector alignment.
`value.lanes()` returns N (Carrot has no associated constants).

## SIMD3: Arithmetic

`+`, `-`, `*`, unary `-`, and integer reductions wrap in every build profile.
Integer division truncates toward zero; MIN / -1 is MIN, MIN % -1 is zero, and
division or remainder by zero panics. Integer `&`, `|`, `^`, `!`, `shl`, and `shr`
are lane-wise; shift counts are masked by element width minus one. Named shift
methods preserve the language's integer-only shift operators. Saturating add/sub
clamp to the element bounds. Float operators follow IEEE 754 without fast-math.

## SIMD4: Masks and reductions

Masks contain bool lanes. They support construction, lane access, boolean bitwise
operators, `any`, `all`, `to_bitmask` (lane zero is the least significant bit),
`from_bitmask` (ignores bits above N), and `select` (true chooses the first vector).
Integer reductions use LLVM vector reduce intrinsics. Float sum/product fold from
lane zero left to right, with one rounding per operation; they never reassociate.
Min/max reduce left to right using the lane min/max rule.

## SIMD5: Math and rearrangement

`min`/`max` return the numeric operand if just one is NaN, NaN if both are NaN;
minimum of opposite signed zeros is -0, maximum is +0. `abs` wraps signed MIN
and clears a float's sign bit. `clamp` panics for NaN bounds or any lower bound
greater than its upper bound. Clamp otherwise follows scalar clamp: an input NaN
and an in-range signed zero are preserved, because bounds use ordered comparisons.
Float `sqrt`, fused `mul_add`, `floor`, `ceil`, `round` (ties away from zero), and
`trunc` use LLVM intrinsics and matching
interpreter operations. No approximate math is implied.

`reverse`, lane rotations (count modulo N), `interleave` and `deinterleave`
rearrange values without changing bits. `swizzle([usize; N])` is checked: each
index must be below N. Literal masks can be optimized to a constant LLVM shuffle;
runtime masks use checked extraction. Array const parameters are not language syntax,
so swizzle accepts an ordinary array rather than introducing a new const parameter kind.
`cast<U>()` preserves the lane count and uses scalar `as` semantics, including
saturating float-to-integer conversions.

## Verification

`tests/simd/`, `tests/check_simd.py`, and `benches/simd/` cover the public surface,
integer edges, IEEE values, panics, invalid shapes, interpretation, vector IR and
x86-64/arm64 assembly. The check runs debug, release, and interpreted fixtures.
