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
