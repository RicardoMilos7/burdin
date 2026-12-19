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

## Know which side owns the boundary

A process-backed adapter starts trusted code with normal user permissions;
it is not a sandbox and does not share the other language's heap. A native
adapter runs in the caller's process. Only load or start code you trust, use
explicit paths, and don't pass untrusted input as a runtime or module path.

At a native boundary, agree on layout, pointer lifetime, and error mapping.
Borrow buffers only for the documented lifetime. If Carrot allocates a native
result, use the library's release function rather than freeing it in another
runtime. See [the C interop guide](/guide/c-bridge/) for those rules in detail.
