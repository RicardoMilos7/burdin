---
title: "Carrot 0.10.0: Precompiled Libraries, Parallel Builds, and a Huge Wave of Official Packages"
description: "Carrot 0.10.0 ships precompiled .ctlib libraries, parallel compilation, incremental checked-state reuse, up to 20x faster stdlib primitives, and 18+ new official packages."
date: 2026-12-17
author: "Carrot Team"
version: "0.10.0"
---

Carrot **0.10.0** is out today, and it is our biggest release yet.

This release focuses on two things that define day-to-day developer experience: **making builds and runtime primitives dramatically faster**, and **shipping a comprehensive, batteries-included set of official packages**—from HTTP/2, QUIC/HTTP/3, gRPC, and OAuth to 2D vector graphics, cross-platform windowing, portable SIMD, and Prometheus/OTLP metrics.

You can install or upgrade to `0.10.0` right away with the installer or toolchain manager:

```bash
carrot toolchain install 0.10.0
```

---

## Faster Builds: From Seconds to Fractions of a Second

Until `0.10.0`, every new Carrot project paid the cost of parsing, type-checking, and compiling `std` and any official packages it imported. In `0.10.0`, `std`, all official packages, and dependencies are compiled into versioned, checksummed **`.ctlib` libraries**—and **every release archive now ships `std` and all official packages precompiled out of the box**.

When you build a program that imports `json` or `http`, the compiler opens the precompiled library in **0.10 ms**, reads only the entries you actually reference, checks and compiles only *your* code, and links the rest. Unused official packages stay completely dormant—they are never parsed, evaluated, or linked.

### Cold & Warm Build Benchmarks

| Benchmark | Before | Carrot 0.10.0 | Speedup |
| --- | --- | --- | --- |
| Cold query (`query-cold/small`, warm library cache) | ~121 ms | **9.3–10.8 ms** | **~12× faster** |
| Open `std.ctlib` (`ctlib/open`) | — | **0.10 ms** | — |
| `use json` (debug build, with release bundle) | several seconds | **0.17 s** (91 ms check, 26 ms codegen, 24 ms link) | **>10× faster** |
| `use json` + `use http` (with release bundle) | several seconds | **0.23 s** debug / **0.30 s** `--release` / **0.20 s** `test` | — |
| `--release` hello world | 711 ms | **474 ms** | **1.5× faster** |

### Parallel Compilation & Incremental Reuse

When you *do* build dependencies from source—or edit a large project—the compiler now does far less work and runs it in parallel:

- **Parallel library and program compilation**: Library archives and codegen units compile concurrently across cores. On a 16-core cold build of a program importing `http`, `json`, and `regex` with an empty `CARROT_HOME`:

| Cold Build (16 cores) | Serial (`-j 1`) | Parallel | Speedup |
| --- | --- | --- | --- |
| Debug wall time | 24.78 s | **4.82 s** | **5.1× faster** |
| Release wall time | 36.55 s | **6.02 s** | **6.1× faster** |

- **Persistent incremental checks & fastest linker**: `carrot check`, `build`, `run`, and `test` now persist syntax trees, checked bodies, and memory-check results in `target/carrot/incremental/`, and automatically pick the fastest available system linker (`lld`, `mold`, or `lld-link` on Windows):

| Incremental Edit | Before | Carrot 0.10.0 |
| --- | --- | --- |
| Function bodies re-checked | 3,496 | **2** |
| `carrot check` (parse & check) | ~1,285 ms | **~280 ms** (**4.6× faster**) |
| `carrot build` (parse & check) | ~1,350–1,900 ms | **~520 ms** |
| Linking | ~190–280 ms | **~115–150 ms** |

- **Shared checked libraries across debug and release**: Switching from a debug build to your first `--release` build no longer re-parses and re-checks your dependency graph—release parse/check time dropped from **2,285.56 ms to 40.63 ms (98.2% less)**, parsing just 1 file instead of 64, while cutting checked cache disk usage in half (**101.64 MiB → 50.82 MiB**).
- **LLVM 23 & `--timings`**: Carrot `0.10.0` upgrades to **LLVM 23 (`23.1.7`)**, adds per-unit lowering and memory-check memoization, and introduces `carrot build --timings` so you can inspect exactly where every millisecond of your build goes.

---

## Faster Runtime & Standard Library

Performance didn't stop at the compiler:

- **~20× faster directory walking in tasks (`std.fs.walk_with`)**: Previously, recursive directory traversal inside an async task paid a park/wake `offload` round trip per directory. `walk_with` runs the entire recursive walk in a single offload with reused path buffers, while `ReadDir` and `DirEntries` now refill in 64-entry batches. On a 10,200-entry tree (200 directories × 50 files) inside a task, traversal time dropped from **480 ms to 24.5 ms**.
- **5.6× faster `ThreadPool.map` and `ThreadPool.for_each`**: Worker threads now claim contiguous batches of items per atomic fetch-add instead of contending on every single item. On 16 workers processing 20,000 items, runtime dropped from **10,844 µs to 1,927 µs**.
- **Zero safepoint overhead on plain threads**: Optimized builds now version hot loops on task membership so plain OS threads run a fast path with no cooperative safepoint polling, while tasks retain full responsiveness.

---

## A Huge Wave of New Official Packages

Official packages in Carrot need no `carrot.toml` entry—just write `use <package>` and they are ready to go (and now precompiled in the release bundle). `0.10.0` adds official packages across every major domain:

### Portable SIMD (`simd`)

Write safe, portable vector code with `f32x4`, `i32x4`, `u8x16`, `Simd<T, N>`, and `Mask<T, N>`—no `unsafe` required. LLVM lowers operations directly to native x86-64 and ARM64 vector instructions:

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

### 2D Vector Graphics (`graphics`) & Cross-Platform Windowing (`window`)

`graphics` brings an anti-aliased scanline rasterizer with Bézier paths, affine transforms, linear/radial gradients, image patterns, Porter-Duff blending, and SVG rendering. Pair it with the new `window` package for native window lifecycles, DPI scaling, keyboard/mouse input, clipboard access, and raw GPU handles:

```carrot
use graphics.{Canvas, LinearGradient, LineCap, LineJoin, Paint, Path, Rgba, Stroke}

fn main() {
    let mut canvas = Canvas.filled(48, 48, Rgba.rgb(18, 24, 32)).unwrap()
    let gradient = LinearGradient.new(4.0, 4.0, 44.0, 4.0)
        .stop(0.0, Rgba.rgb(255, 90, 40))
        .stop(1.0, Rgba.rgb(40, 120, 255))
    canvas.fill(&Path.round_rect(4.0, 4.0, 40.0, 16.0, 4.0), &Paint.linear(gradient))
    let stroke = Stroke.new(2.5).cap(LineCap.Round).join(LineJoin.Round).dash([4.0, 2.0])
    canvas.stroke(&Path.circle(24.0, 34.0, 8.0), &Paint.rgb(255, 220, 80), &stroke)
    let image = canvas.to_image()
    println("{}x{}", image.width(), image.height())
}
```

### Networking, Web & Auth

- **`http` (HTTP/2) & `quic` (QUIC / HTTP/3)**: Modern multiplexed transport and framing support.
- **`grpc`**: gRPC client/server support with protobuf service codegen.
- **`url` & `mime`**: WHATWG-compliant URL parsing, media types, content sniffing, and HTTP multipart.
- **`dns` & `proxy`**: Native DNS resolution plus HTTP `CONNECT`, SOCKS5, and environment proxy configuration.
- **`jwt` & `oauth`**: Full JWT/JOSE (JWS, JWE, JWK/JWKS, RFC 7515–7519 & 7638) and OAuth 2.0 / OpenID Connect (PKCE, discovery, ID tokens, UserInfo, loopback listener).

### Systems, Observability & Utilities

- **`checksum`**: Fast CRC-32/32C/64, Adler-32, xxHash, FNV-1a, SipHash, and wyhash.
- **`subprocess`**: Pipelines, process-tree control, and PTYs (alongside `std.pty`).
- **`metrics`**: Counters, gauges, and histograms with Prometheus and OTLP export.
- **`semver`**, **`console`**, **`glob`**, **`parser`** (combinators + Pratt parsing), **concurrency utilities** (deadlines, cancellation, synchronization), and expanded **`bignum`** transcendental math.

---

## Supply-Chain Checks & Tooling

- **Supply-chain security**: Audit dependencies and enforce policies with `carrot audit`, `carrot deny`, and `carrot audit --unsafe`.
- **Richer package & registry CLI**: Added `carrot remove`, `[patch]` overrides, `owner`, `logout`, `uninstall`, `info`, lockfile merges, and offline workspace support.
- **Self-hosted test driver & release tooling**: Carrot's own conformance runner and release packaging pipeline are now written in Carrot itself.

---

## Try It Out

Grab `0.10.0` from the [GitHub Release](https://github.com/RicardoMilos7/carrot/releases/tag/v0.10.0) or see the [Installation Guide](/getting-started/installation/) to get started. For the full list of commits, check the [v0.9.0...v0.10.0 changelog](https://github.com/RicardoMilos7/carrot/compare/v0.9.0...v0.10.0).
