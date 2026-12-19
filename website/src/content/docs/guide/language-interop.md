---
title: Call code in other languages
description: Connect Carrot with local Python, JavaScript, C#, Swift, and Kotlin code in both directions.
---

Choose the adapter for the language you already have. Each package includes
an example of Carrot calling the other language and an example of that
language calling Carrot. The setups use local tools and do not install a
runtime for you.

| Language | Carrot calls… | That language calls Carrot through… |
| --- | --- | --- |
| [Python](https://github.com/RicardoMilos7/carrot/tree/main/packages/python) | A named function in a trusted local module using an explicit CPython executable. | A local CPython Limited API wheel; its shim copies the result and releases Carrot-owned storage. |
| [JavaScript](https://github.com/RicardoMilos7/carrot/tree/main/packages/javascript) | A named ES module export under Node.js **or Bun**. | A Node-API addon and generated TypeScript declarations, importable by Node.js and Bun. |
| [C#](https://github.com/RicardoMilos7/carrot/tree/main/packages/csharp) | An explicitly selected, built .NET console adapter. | `LibraryImport` for a C ABI, with `SafeHandle` for Carrot-owned resources. |
| [Swift](https://github.com/RicardoMilos7/carrot/tree/main/packages/swift) | A compiled Swift library at an explicit path through a versioned C interface. | A SwiftPM modulemap, generated header, and `Result` wrapper; the package documents an XCFramework build for macOS. |
| [Kotlin/JVM](https://github.com/RicardoMilos7/carrot/tree/main/packages/kotlin) | A trusted, built Kotlin JAR through an explicit Java executable. | A JNI shim that wraps native lifetime in a closeable Kotlin session. |

## Start with one function

1. With the package available in your compiler’s package directory, import the
   API you need, for example `use python.Function`. Follow its guide for the
   required runtime, build command, and exact function signature.
2. Exchange a small value first. The examples use byte buffers so embedded
   NULs survive, and typed errors so a failed call isn't mistaken for a
   successful empty response. Convert richer values at the boundary with an
   application-owned schema.
3. For the other direction, build the Carrot library first and run the
   other language's local fixture against that artifact. Rebuild the adapter
   when a native signature changes.

## Generate named, typed bindings

With a compiler that includes `carrot interop`, you can export ordinary Carrot
functions without writing a C shim. In `src/api.ct`, declare the marker once:

```carrot
annotation python on fn

#[python]
fn add(left: i32, right: i32): i32 {
    left + right
}
```

```sh
carrot interop --lang python --module api --source src/api.ct --out src/interop_python
```

Add the generated `src/interop_python/main.ct` as a binary target and build
it. Python's `carrot_exports.load` takes the executable and the generated
`bindings.json`, then gives you `client.add(20, right=22)`. The other markers
are `#[javascript]` (Node.js and Bun), `#[csharp]`, `#[swift]`, and
`#[kotlin]`. C#, Swift, and Kotlin get generated typed source; the JavaScript
helper emits an ES module and TypeScript declarations.

Calls can take several named arguments and pass lists, optional values, and
records. Errors from a fallible Carrot function are reported as failed calls.
Large exact integers should cross the JavaScript boundary as strings.
Generated bindings use a local process, not the native ABI in the table
above. Keep the native adapters when you need in-process calls.

## Know which side owns the boundary

A process-backed adapter starts trusted code with normal user permissions;
it is not a sandbox and does not share the other language's heap. A native
adapter runs in the caller's process. Only load or start code you trust, use
explicit paths, and don't pass untrusted input as a runtime or module path.

At a native boundary, agree on layout, pointer lifetime, and error mapping.
Borrow buffers only for the documented lifetime. If Carrot allocates a native
result, use the library's release function rather than freeing it in another
runtime. See [the C interop guide](/guide/c-bridge/) for those rules in detail.

## Pick a verified starting point

The examples have offline smoke runners for the following **Linux x86-64**
combinations. These are tested starting points, not a platform support matrix.

| Pair | What the local verification exercises |
| --- | --- |
| Python 3.12 and 3.13 | Calls in both directions, explicit local imports, deadlines and cleanup, and the same Limited API wheel on both versions. |
| Node 22, Node 24, and Bun 1.3 | Calls in both directions, rejected promises, deadlines, exact-size byte buffers, and native result ownership. |
| .NET 8 | Calls in both directions, deadlines and cleanup, error paths, and Carrot allocations released through explicit disposal or GC. |
| Swift 6.4 | Actual Swift-to-Carrot and Carrot-to-Swift calls, SwiftPM tests, invalid pointers at the native boundary, and repeated use of one loaded library. |
| Kotlin 2.2 on JDK 21 | Calls in both directions, deadlines, bounded binary files, JNI exception mapping, and concurrent calls racing close. |

For a process-backed call, use the package's timeout option if the foreign
code can block. A deadline is not a sandbox or permission boundary. For
Swift, the synchronous native call runs in the caller's address space;
use a trusted provider with a bounded lifetime. Generated-client round trips also passed on each listed Linux runtime. Native Windows and macOS
coverage is not established by the Linux tests, and XCFramework assembly
still needs Xcode verification.
