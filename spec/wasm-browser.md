# WebAssembly for browsers

This is the contract for the browser target (#1530). Unlike
[the WASI target](wasm.md), this target does not import WASI or grant
filesystem, process, or environment access to the guest.

## Target and artifacts

WB1. `wasm32-unknown-unknown` selects `Arch.Wasm32` and `Os.Browser`.
Its 32-bit pointer and integer layout is the same as the WASI target
(WA2). Compile-time evaluation and build scripts run on the host. The
browser target's build output is a freestanding `.wasm` module and an
adjacent JavaScript ES module. The same ES module supports browsers,
workers, and Node.js for tests that do not need a DOM. Running a program
under Node does not grant guest access to Node's filesystem, process or
network APIs.

WB2. Link a WebAssembly object without a WASI sysroot, without system CRT
or native libraries, and without allowing arbitrary undefined symbols.
The module exports its linear memory, an explicit entry function and
the allocation/free entry points needed by the loader. No start section
runs application code before the host has initialized the module.
The loader resolves the module relative to itself by default and may
accept an explicitly provided path, bytes, or precompiled module.

## Runtime and interoperation

WB3. The freestanding runtime supports ordinary values, strings,
collections, math and allocation. It forwards standard output, errors
and clock reads through the explicit `carrot_host` import namespace.
Host pointer/length pairs always refer to the current module instance's
linear memory; the host checks bounds and refreshes views when memory
grows. Ordinary successful termination and a panic or WebAssembly trap
are distinguishable. An OS-provided signal handler, native unwinder,
or native stack trace is not part of this target.

WB4. Applications pass an explicit registry of host functions into the
loader rather than exposing JavaScript globals to the guest. The
`browser` package exposes named app requests and cooperative replies.
The wire format uses UTF-8 data with an explicit length; the bridge does
not rely on NUL termination or silently round integers. App code can
register host functions that use DOM, canvas, fetch, or timers, subject
to the browser's own permissions and policies. Neither direct C
linkage nor a WASI import is a way to call JavaScript.

An app exports a scalar function explicitly:

```carrot
extern "js" fn add(left: i32, right: i32): i32 {
    left + right
}

fn main() {}
```

JavaScript uses `instantiate` from the generated ES module, starts the
instance with `run()`, and invokes a declared export using
`callExport("add", 40, 2)`. Scalars use WebAssembly's numeric ABI
(JavaScript `BigInt` for 64-bit integers). Unsigned results have the same
bits as the signed WebAssembly result; JavaScript can interpret them with
`>>> 0` or `BigInt.asUintN(64, value)`. These exports are not C bindings and
do not implicitly serialize Carrot strings, records, or memory references.
The registered-function bridge handles UTF-8 strings and arbitrary bytes
explicitly and provides a convenience codec for little-endian `f64`.

WB5. A pending result or host object is identified by an opaque handle
owned by one instance. A completion must not re-enter Carrot while the
original call is still executing. The guest observes completion after
it polls, and the loader retires completed or cancelled handles;
invalid handles and rejected promises must not become successful
values. A cooperative pending result is not the native stackful
`std.task` scheduler and does not create worker threads.

## Refusals and verification

WB6. Filesystem, child process, sockets, signals, dynamic linking,
pseudo terminals, memory mapping, native task/thread primitives, and
native C libraries are unavailable. Sanitizers, PGO, fuzzing and
debugger support require native tooling and are refused. A branch
removed by compile-time target evaluation does not use a capability.
Unsupported calls are diagnosed at source rather than becoming
undefined linker symbols or mock successes.

WB7. Compare portable Carrot programs in debug and release with their
native stdout and exit status. Verify the freestanding module's import
list and export contract, test the ES module under Node, and run in
headless Chromium for browser-only behavior. Interop evidence must
include Unicode and binary edge cases, signed/numeric values, a real
DOM effect, promise fulfillment and rejection, opaque handles and
bounds validation. A loader-only fixture proves the JavaScript ABI,
not that the Carrot compiler can emit callers for it.
