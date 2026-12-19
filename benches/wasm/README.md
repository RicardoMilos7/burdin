# WASI benchmark

Run from the checkout with the WASI SDK selected and Wasmtime installed:

```sh
python3 benches/wasm/measure.py --carrot /absolute/path/to/carrot \
  --wasmtime /absolute/path/to/wasmtime --samples 5
```

The workload builds a list of 8,192 integers, scans it 256 times, and prints
a checksum. The script compares the exact output with a native executable
before reporting timings. Each WASI compile uses a fresh target directory;
the run measurement includes starting Wasmtime and normal Wasmtime cache
behavior. It is not a measurement of guest execution time alone.

## First Linux baseline

Carrot WASI integration, LLVM 23.1.8, WASI SDK 35.0 and Wasmtime 51.0.2 on
one Linux x86-64 cloud host, five runs per profile:

| Profile | Median build | Median Wasmtime + program | Module size |
| --- | ---: | ---: | ---: |
| Dev | 245.8 ms | 13.8 ms | 107,571 bytes |
| Release | 338.0 ms | 10.4 ms | 86,153 bytes |

For this workload, release produced a module about 20% smaller. The
process-plus-program measurements varied enough that these five samples
do not establish a general runtime speedup. This is a baseline for future
WASI changes, not a comparison with another compiler.

## Browser baseline and bulk memory

On the same portable workload, Node.js 24.24 running the browser loader
produced a 33,676-byte dev module and an 11,337-byte release module (about
66% smaller), plus a 23,958-byte loader in either profile. Five samples
showed median builds of 217 ms and 403 ms respectively; Node startup plus
the program was 85 ms and 69 ms. Build timings include other machine
activity; the byte counts are deterministic for the tested artifacts.
Reproduce with `measure.py --carrot /absolute/carrot
--browser-node /absolute/node` and `CARROT_WASM_LD` pointing to wasm-ld.

The browser provider also switched from byte loops to Wasm bulk-memory
instructions. An isolated Node benchmark of 384 operations over 1 MiB,
median of seven warmed alternating samples, observed:

| Primitive | Byte loop | Bulk memory |
| --- | ---: | ---: |
| Copy | 125.78 ms | 9.14 ms |
| Overlapping move | 115.16 ms | 5.33 ms |
| Fill | 65.49 ms | 4.61 ms |

These times are for individual memory primitives, not whole apps. To run
the same comparison, use [`bulk.sh`](bulk.sh) with `CARROT_CLANG` and
`CARROT_WASM_LD` set to the SDK's clang and wasm-ld.
