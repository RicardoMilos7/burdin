# Browser WebAssembly compiler conformance

Run from the root of a built checkout (spec/wasm-browser.md, issue #1530):

```sh
export CARROT_WASM_LD="$WASI_SDK_PATH/bin/wasm-ld"
export CHROMIUM=/absolute/path/to/chrome-headless-shell
python3 tests/check_wasm_browser_compiler.py --carrot target/ci/carrot
```

The Linux CI lane pins the SDK (for its linker only), Node, and Chrome
Headless Shell. The browser compiler test does not use a WASI sysroot.
Run `--profile debug` or `--profile release` to investigate one configuration.

The suite compares portable native output and exit status with the actual
generated browser module and loader under Node, validates the module's ISA
and import/export contract, and checks `carrot run` and `carrot test`.
A real headless Chrome process runs the generated loader on an ephemeral
loopback HTTP origin. Browser-target filesystem and environment refusals
and the shared native-service refusals are checked at their source locations.

`tests/check_wasm_browser.py` separately verifies the JavaScript loader and
raw ABI; that suite alone does not demonstrate Carrot source compilation.
