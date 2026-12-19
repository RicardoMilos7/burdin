# Browser WebAssembly loader conformance

Run the SDK peer in Node and in a headless Chromium page and worker:

```sh
python3 tests/check_wasm_browser.py --node /path/to/node \
    --clang /path/to/wasi-sdk/bin/clang --chromium /path/to/chrome-headless-shell
```

The fixture uses the SDK's compiler and linker, not wasi-libc: it targets
`wasm32-unknown-unknown` with `-ffreestanding -nostdlib`. The loader accepts only
declared `carrot_host` function imports. The test deliberately mutates a fixture
import namespace and verifies that the loader rejects the unapproved import.
The separate browser compiler conformance tests link and execute programs written
in Carrot.

The generated `.mjs` sidecar can load its adjacent `.wasm`, or accept an
explicit URL, byte view, or compiled module:

```js
import { instantiate, utf8Function } from "./app.mjs";

const app = await instantiate(undefined, {
    functions: {
        convert: utf8Function(text => text.toUpperCase()),
        delayed: utf8Function(async text => {
            await new Promise(resolve => setTimeout(resolve, 10));
            return text;
        }),
    },
});
try {
    const exitStatus = app.run(["value"], "app");
    const result = app.callExport("add", 20, 22);
} finally {
    app.dispose();
}
```

Register only functions you want the guest to invoke. The default has no
`fetch`, DOM, timer or object-access bridge. If you grant one, own that choice
in the registered callback. The loader does not impose a CPU or wall-clock
budget on the module or on callbacks.

Raw callbacks receive their own `Uint8Array` and return a `Uint8Array` or a
Promise resolving to one. The support helpers wrap UTF-8 strings and
little-endian binary64 values. The callback's second argument is a
session-local table, `{retain,get,release}`, for explicitly leased opaque
objects; your callback defines how to encode handles into the returned bytes.
Independent sessions never share objects. Each task request/reply is bounded
at 1 MiB and the session can keep at most 64 unreleased tasks.
A guest that keeps a task can poll it later, or a JavaScript caller can
`await app.waitTask(ticket)` and then call a guest export that consumes it.
Settlement never reenters a running guest.

The host suite covers:
- Node CLI argument forwarding, byte-exact stdout/stderr and controlled exits.
- UTF-8 split between host writes, pure exported calls, integer-address bounds,
  memory growth and copying across the heap boundary.
- Callback allowlists, typed adapters, exception/rejection reporting, invalid
  results, cancellation, stale handles, resource limits and isolation.
- Browser page DOM mutation, a real local fetch, timer Promise completion and
  identical loader behavior in a dedicated Worker.
- Secure random bytes, wall and monotonic clocks, ties-to-even fixed formatting,
  binary32 short formatting, scalar math and exactly rounded fused operations.
