# WASI preview 1 conformance

Run from the root of a built checkout (spec/wasm.md, issue #836):

```sh
export CARROT_CC_WASM32_WASI="$WASI_SDK_PATH/bin/clang"
export CARROT_SYSROOT_WASM32_WASI="$WASI_SDK_PATH/share/wasi-sysroot"
export CARROT_WASI_RUNNER=/absolute/path/to/wasmtime
python3 tests/check_wasm.py --carrot target/ci/carrot
```

The Linux CI lane pins WASI SDK 35.0 and Wasmtime 51.0.2. The harness tests the
actual CLI in debug and release by default:

- Build existing portable programs and compare exact exit status, stdout, and
  stderr against native. The existing fixtures define the golden output, so a
  shared regression cannot pass merely by occurring on both targets.
- Check command-module imports/exports and instantiate each module in Wasmtime.
  The two profiles cover CLI arguments (including nonzero exit), Unicode,
  collections/allocators, raw I/O, environment, clock/entropy, filesystem
  preopens (including no implicit access), and 32-bit target/layout facts.
- Invoke `carrot run` for standard I/O, argv, and exit forwarding, and
  `carrot test` for named tests from several existing milestone projects.
- Assert every WASI refusal happens at the marked source line, in both
  `carrot check` and `carrot build`. Show that a dead compile-time branch
  containing a native operation still builds.

The roster in the harness is explicit: a missing, invalid, or changed fixture
fails the run instead of silently counting as skipped. Native-only tests in
the original milestones (such as m11's LLVM-C and linker fixture) are not
treated as portable. The `refusals/` files have source markers but no general
runner directives because those errors are target-specific.

For local fixture development, `--native-only` audits the native reference
programs without requiring the WASI SDK or runtime; it does not verify WASI.
Use `--profile debug` or `--profile release` to investigate one configuration.
