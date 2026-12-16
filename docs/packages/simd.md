# simd

Portable safe vector arithmetic, masks, IEEE math, and lane rearrangement.
Package version `0.1.0`. Import with `use simd`. See [the package guide](../../packages/simd/README.md)
and [the precise rules](../../spec/simd.md).

Stores accept fixed arrays or Lists; loads accept slices. Float sum/product keep lane order; integer arithmetic wraps.
See [ten scalar/SIMD example programs](../../packages/simd/examples/).

## Surface

Specialized integer and float implementations have separate rows with exact signatures.

| Item | Signature |
| --- | --- |
| `simd.Simd` | `struct Simd<T: Copy + Clone + Default + Eq + Debug, const N: usize> : Copy, Clone, Eq` |
| `simd.Simd.from_array` | `fn from_array(data: [T; N]): Simd<T, N>` |
| `simd.Simd.splat` | `fn splat(value: T): Simd<T, N>` |
| `simd.Simd.to_array` | `fn to_array(&self): [T; N]` |
| `simd.Simd.lanes` | `fn lanes(&self): usize` |
| `simd.Simd.load` | `fn load(values: [T]): Simd<T, N>` |
| `simd.Simd.from_slice` | `fn from_slice(values: [T]): Simd<T, N>` |
| `simd.Simd.load_or_default` | `fn load_or_default(values: [T]): Simd<T, N>` |
| `simd.Simd.store` | `fn store<const M: usize>(&self, destination: &mut [T; M])` |
| `simd.Simd.store_slice` | `fn store_slice(&self, destination: &mut List<T>, offset: usize = 0)` |
| `simd.Simd.get` | `fn get(&self, index: usize): T` |
| `simd.Simd.with` | `fn with(&self, index: usize, value: T): Simd<T, N>` |
| `simd.Simd.simd_eq` | `fn simd_eq(&self, other: &Simd<T, N>): Mask<T, N>` |
| `simd.Simd.simd_ne` | `fn simd_ne(&self, other: &Simd<T, N>): Mask<T, N>` |
| `simd.Simd.simd_lt` | `fn simd_lt(&self, other: &Simd<T, N>): Mask<T, N>` |
| `simd.Simd.simd_le` | `fn simd_le(&self, other: &Simd<T, N>): Mask<T, N>` |
| `simd.Simd.simd_gt` | `fn simd_gt(&self, other: &Simd<T, N>): Mask<T, N>` |
| `simd.Simd.simd_ge` | `fn simd_ge(&self, other: &Simd<T, N>): Mask<T, N>` |
| `simd.Simd.reduce_sum` | `fn reduce_sum(&self): T` |
| `simd.Simd.reduce_product` | `fn reduce_product(&self): T` |
| `simd.Simd.reduce_min` | `fn reduce_min(&self): T` |
| `simd.Simd.reduce_max` | `fn reduce_max(&self): T` |
| `simd.Simd.min` | `fn min(&self, other: &Simd<T, N>): Simd<T, N>` |
| `simd.Simd.max` | `fn max(&self, other: &Simd<T, N>): Simd<T, N>` |
| `simd.Simd.abs` | `fn abs(&self): Simd<T, N>` |
| `simd.Simd.reverse` | `fn reverse(&self): Simd<T, N>` |
| `simd.Simd.clamp` | `fn clamp(&self, lower: &Simd<T, N>, upper: &Simd<T, N>): Simd<T, N>` |
| `simd.Simd.cast` | `fn cast<U: Copy + Clone + Default + Eq + Debug>(&self): Simd<U, N>` |
| `simd.Simd.swizzle` | `fn swizzle(&self, indices: [usize; N]): Simd<T, N>` |
| `simd.Simd.rotate_lanes_left` | `fn rotate_lanes_left(&self, count: usize): Simd<T, N>` |
| `simd.Simd.rotate_lanes_right` | `fn rotate_lanes_right(&self, count: usize): Simd<T, N>` |
| `simd.Simd.interleave` | `fn interleave(&self, other: &Simd<T, N>): (Simd<T, N>, Simd<T, N>)` |
| `simd.Simd.deinterleave` | `fn deinterleave(&self, other: &Simd<T, N>): (Simd<T, N>, Simd<T, N>)` |
| `simd.Simd.reduce_and` | `fn reduce_and(&self): i8` |
| `simd.Simd.reduce_or` | `fn reduce_or(&self): i8` |
| `simd.Simd.reduce_xor` | `fn reduce_xor(&self): i8` |
| `simd.Simd.saturating_add` | `fn saturating_add(&self, other: &Simd<i8, N>): Simd<i8, N>` |
| `simd.Simd.saturating_sub` | `fn saturating_sub(&self, other: &Simd<i8, N>): Simd<i8, N>` |
| `simd.Simd.shl` | `fn shl(&self, other: &Simd<i8, N>): Simd<i8, N>` |
| `simd.Simd.shr` | `fn shr(&self, other: &Simd<i8, N>): Simd<i8, N>` |
| `simd.Simd.reduce_and` | `fn reduce_and(&self): i16` |
| `simd.Simd.reduce_or` | `fn reduce_or(&self): i16` |
| `simd.Simd.reduce_xor` | `fn reduce_xor(&self): i16` |
| `simd.Simd.saturating_add` | `fn saturating_add(&self, other: &Simd<i16, N>): Simd<i16, N>` |
| `simd.Simd.saturating_sub` | `fn saturating_sub(&self, other: &Simd<i16, N>): Simd<i16, N>` |
| `simd.Simd.shl` | `fn shl(&self, other: &Simd<i16, N>): Simd<i16, N>` |
| `simd.Simd.shr` | `fn shr(&self, other: &Simd<i16, N>): Simd<i16, N>` |
| `simd.Simd.reduce_and` | `fn reduce_and(&self): i32` |
| `simd.Simd.reduce_or` | `fn reduce_or(&self): i32` |
| `simd.Simd.reduce_xor` | `fn reduce_xor(&self): i32` |
| `simd.Simd.saturating_add` | `fn saturating_add(&self, other: &Simd<i32, N>): Simd<i32, N>` |
| `simd.Simd.saturating_sub` | `fn saturating_sub(&self, other: &Simd<i32, N>): Simd<i32, N>` |
| `simd.Simd.shl` | `fn shl(&self, other: &Simd<i32, N>): Simd<i32, N>` |
| `simd.Simd.shr` | `fn shr(&self, other: &Simd<i32, N>): Simd<i32, N>` |
| `simd.Simd.reduce_and` | `fn reduce_and(&self): i64` |
| `simd.Simd.reduce_or` | `fn reduce_or(&self): i64` |
| `simd.Simd.reduce_xor` | `fn reduce_xor(&self): i64` |
| `simd.Simd.saturating_add` | `fn saturating_add(&self, other: &Simd<i64, N>): Simd<i64, N>` |
| `simd.Simd.saturating_sub` | `fn saturating_sub(&self, other: &Simd<i64, N>): Simd<i64, N>` |
| `simd.Simd.shl` | `fn shl(&self, other: &Simd<i64, N>): Simd<i64, N>` |
| `simd.Simd.shr` | `fn shr(&self, other: &Simd<i64, N>): Simd<i64, N>` |
| `simd.Simd.reduce_and` | `fn reduce_and(&self): u8` |
| `simd.Simd.reduce_or` | `fn reduce_or(&self): u8` |
| `simd.Simd.reduce_xor` | `fn reduce_xor(&self): u8` |
| `simd.Simd.saturating_add` | `fn saturating_add(&self, other: &Simd<u8, N>): Simd<u8, N>` |
| `simd.Simd.saturating_sub` | `fn saturating_sub(&self, other: &Simd<u8, N>): Simd<u8, N>` |
| `simd.Simd.shl` | `fn shl(&self, other: &Simd<u8, N>): Simd<u8, N>` |
| `simd.Simd.shr` | `fn shr(&self, other: &Simd<u8, N>): Simd<u8, N>` |
| `simd.Simd.reduce_and` | `fn reduce_and(&self): u16` |
| `simd.Simd.reduce_or` | `fn reduce_or(&self): u16` |
| `simd.Simd.reduce_xor` | `fn reduce_xor(&self): u16` |
| `simd.Simd.saturating_add` | `fn saturating_add(&self, other: &Simd<u16, N>): Simd<u16, N>` |
| `simd.Simd.saturating_sub` | `fn saturating_sub(&self, other: &Simd<u16, N>): Simd<u16, N>` |
| `simd.Simd.shl` | `fn shl(&self, other: &Simd<u16, N>): Simd<u16, N>` |
| `simd.Simd.shr` | `fn shr(&self, other: &Simd<u16, N>): Simd<u16, N>` |
| `simd.Simd.reduce_and` | `fn reduce_and(&self): u32` |
| `simd.Simd.reduce_or` | `fn reduce_or(&self): u32` |
| `simd.Simd.reduce_xor` | `fn reduce_xor(&self): u32` |
| `simd.Simd.saturating_add` | `fn saturating_add(&self, other: &Simd<u32, N>): Simd<u32, N>` |
| `simd.Simd.saturating_sub` | `fn saturating_sub(&self, other: &Simd<u32, N>): Simd<u32, N>` |
| `simd.Simd.shl` | `fn shl(&self, other: &Simd<u32, N>): Simd<u32, N>` |
| `simd.Simd.shr` | `fn shr(&self, other: &Simd<u32, N>): Simd<u32, N>` |
| `simd.Simd.reduce_and` | `fn reduce_and(&self): u64` |
| `simd.Simd.reduce_or` | `fn reduce_or(&self): u64` |
| `simd.Simd.reduce_xor` | `fn reduce_xor(&self): u64` |
| `simd.Simd.saturating_add` | `fn saturating_add(&self, other: &Simd<u64, N>): Simd<u64, N>` |
| `simd.Simd.saturating_sub` | `fn saturating_sub(&self, other: &Simd<u64, N>): Simd<u64, N>` |
| `simd.Simd.shl` | `fn shl(&self, other: &Simd<u64, N>): Simd<u64, N>` |
| `simd.Simd.shr` | `fn shr(&self, other: &Simd<u64, N>): Simd<u64, N>` |
| `simd.Simd.sqrt` | `fn sqrt(&self): Simd<f32, N>` |
| `simd.Simd.floor` | `fn floor(&self): Simd<f32, N>` |
| `simd.Simd.ceil` | `fn ceil(&self): Simd<f32, N>` |
| `simd.Simd.round` | `fn round(&self): Simd<f32, N>` |
| `simd.Simd.trunc` | `fn trunc(&self): Simd<f32, N>` |
| `simd.Simd.mul_add` | `fn mul_add(&self, multiplier: &Simd<f32, N>, addend: &Simd<f32, N>): Simd<f32, N>` |
| `simd.Simd.sqrt` | `fn sqrt(&self): Simd<f64, N>` |
| `simd.Simd.floor` | `fn floor(&self): Simd<f64, N>` |
| `simd.Simd.ceil` | `fn ceil(&self): Simd<f64, N>` |
| `simd.Simd.round` | `fn round(&self): Simd<f64, N>` |
| `simd.Simd.trunc` | `fn trunc(&self): Simd<f64, N>` |
| `simd.Simd.mul_add` | `fn mul_add(&self, multiplier: &Simd<f64, N>, addend: &Simd<f64, N>): Simd<f64, N>` |
| `simd.Mask` | `struct Mask<T: Copy + Clone + Default + Eq + Debug, const N: usize> : Copy, Clone, Eq` |
| `simd.Mask.from_array` | `fn from_array(data: [bool; N]): Mask<T, N>` |
| `simd.Mask.splat` | `fn splat(value: bool): Mask<T, N>` |
| `simd.Mask.to_array` | `fn to_array(&self): [bool; N]` |
| `simd.Mask.get` | `fn get(&self, index: usize): bool` |
| `simd.Mask.any` | `fn any(&self): bool` |
| `simd.Mask.all` | `fn all(&self): bool` |
| `simd.Mask.to_bitmask` | `fn to_bitmask(&self): u64` |
| `simd.Mask.from_bitmask` | `fn from_bitmask(bits: u64): Mask<T, N>` |
| `simd.Mask.select` | `fn select(&self, yes: &Simd<T, N>, no: &Simd<T, N>): Simd<T, N>` |
| `simd.i8x1` | `type i8x1 = Simd<i8, 1>` |
| `simd.i8x2` | `type i8x2 = Simd<i8, 2>` |
| `simd.i8x4` | `type i8x4 = Simd<i8, 4>` |
| `simd.i8x8` | `type i8x8 = Simd<i8, 8>` |
| `simd.i8x16` | `type i8x16 = Simd<i8, 16>` |
| `simd.i8x32` | `type i8x32 = Simd<i8, 32>` |
| `simd.i8x64` | `type i8x64 = Simd<i8, 64>` |
| `simd.i16x1` | `type i16x1 = Simd<i16, 1>` |
| `simd.i16x2` | `type i16x2 = Simd<i16, 2>` |
| `simd.i16x4` | `type i16x4 = Simd<i16, 4>` |
| `simd.i16x8` | `type i16x8 = Simd<i16, 8>` |
| `simd.i16x16` | `type i16x16 = Simd<i16, 16>` |
| `simd.i16x32` | `type i16x32 = Simd<i16, 32>` |
| `simd.i16x64` | `type i16x64 = Simd<i16, 64>` |
| `simd.i32x1` | `type i32x1 = Simd<i32, 1>` |
| `simd.i32x2` | `type i32x2 = Simd<i32, 2>` |
| `simd.i32x4` | `type i32x4 = Simd<i32, 4>` |
| `simd.i32x8` | `type i32x8 = Simd<i32, 8>` |
| `simd.i32x16` | `type i32x16 = Simd<i32, 16>` |
| `simd.i32x32` | `type i32x32 = Simd<i32, 32>` |
| `simd.i32x64` | `type i32x64 = Simd<i32, 64>` |
| `simd.i64x1` | `type i64x1 = Simd<i64, 1>` |
| `simd.i64x2` | `type i64x2 = Simd<i64, 2>` |
| `simd.i64x4` | `type i64x4 = Simd<i64, 4>` |
| `simd.i64x8` | `type i64x8 = Simd<i64, 8>` |
| `simd.i64x16` | `type i64x16 = Simd<i64, 16>` |
| `simd.i64x32` | `type i64x32 = Simd<i64, 32>` |
| `simd.i64x64` | `type i64x64 = Simd<i64, 64>` |
| `simd.u8x1` | `type u8x1 = Simd<u8, 1>` |
| `simd.u8x2` | `type u8x2 = Simd<u8, 2>` |
| `simd.u8x4` | `type u8x4 = Simd<u8, 4>` |
| `simd.u8x8` | `type u8x8 = Simd<u8, 8>` |
| `simd.u8x16` | `type u8x16 = Simd<u8, 16>` |
| `simd.u8x32` | `type u8x32 = Simd<u8, 32>` |
| `simd.u8x64` | `type u8x64 = Simd<u8, 64>` |
| `simd.u16x1` | `type u16x1 = Simd<u16, 1>` |
| `simd.u16x2` | `type u16x2 = Simd<u16, 2>` |
| `simd.u16x4` | `type u16x4 = Simd<u16, 4>` |
| `simd.u16x8` | `type u16x8 = Simd<u16, 8>` |
| `simd.u16x16` | `type u16x16 = Simd<u16, 16>` |
| `simd.u16x32` | `type u16x32 = Simd<u16, 32>` |
| `simd.u16x64` | `type u16x64 = Simd<u16, 64>` |
| `simd.u32x1` | `type u32x1 = Simd<u32, 1>` |
| `simd.u32x2` | `type u32x2 = Simd<u32, 2>` |
| `simd.u32x4` | `type u32x4 = Simd<u32, 4>` |
| `simd.u32x8` | `type u32x8 = Simd<u32, 8>` |
| `simd.u32x16` | `type u32x16 = Simd<u32, 16>` |
| `simd.u32x32` | `type u32x32 = Simd<u32, 32>` |
| `simd.u32x64` | `type u32x64 = Simd<u32, 64>` |
| `simd.u64x1` | `type u64x1 = Simd<u64, 1>` |
| `simd.u64x2` | `type u64x2 = Simd<u64, 2>` |
| `simd.u64x4` | `type u64x4 = Simd<u64, 4>` |
| `simd.u64x8` | `type u64x8 = Simd<u64, 8>` |
| `simd.u64x16` | `type u64x16 = Simd<u64, 16>` |
| `simd.u64x32` | `type u64x32 = Simd<u64, 32>` |
| `simd.u64x64` | `type u64x64 = Simd<u64, 64>` |
| `simd.f32x1` | `type f32x1 = Simd<f32, 1>` |
| `simd.f32x2` | `type f32x2 = Simd<f32, 2>` |
| `simd.f32x4` | `type f32x4 = Simd<f32, 4>` |
| `simd.f32x8` | `type f32x8 = Simd<f32, 8>` |
| `simd.f32x16` | `type f32x16 = Simd<f32, 16>` |
| `simd.f32x32` | `type f32x32 = Simd<f32, 32>` |
| `simd.f32x64` | `type f32x64 = Simd<f32, 64>` |
| `simd.f64x1` | `type f64x1 = Simd<f64, 1>` |
| `simd.f64x2` | `type f64x2 = Simd<f64, 2>` |
| `simd.f64x4` | `type f64x4 = Simd<f64, 4>` |
| `simd.f64x8` | `type f64x8 = Simd<f64, 8>` |
| `simd.f64x16` | `type f64x16 = Simd<f64, 16>` |
| `simd.f64x32` | `type f64x32 = Simd<f64, 32>` |
| `simd.f64x64` | `type f64x64 = Simd<f64, 64>` |

## Example

```carrot
use simd

fn main() {
    let a = simd.i32x4.from_array([1, 2, 3, 4])
    assert_eq((a * a).reduce_sum(), 30)
}
```
