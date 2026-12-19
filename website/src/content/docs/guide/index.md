---
title: Language guide
description: A step-by-step tour of Carrot, from variables and control flow to ownership, error handling, generics, and concurrency.
---

The language guide teaches Carrot in reading order. Each chapter introduces one concept with short, runnable examples and
explains why the language works that way.

If you have not installed the compiler yet, start with [installation](/getting-started/installation/) and the
[quickstart](/getting-started/quickstart/).

## Core language

Read these chapters in order if you are new to Carrot:

1. [Basics](/guide/basics/) — bindings, primitive types, mutability, and expressions.
2. [Control flow](/guide/control-flow/) — `if` expressions, `while`, `for` loops, and `break`/`continue`.
3. [Functions](/guide/functions/) — parameters, return values, default and named arguments.
4. [Strings and formatting](/guide/strings-and-formatting/) — `String`, `str`, interpolation, and `Display`/`Debug`.
5. [Structs and methods](/guide/structs-and-methods/) — defining data types, `impl` blocks, and extension methods.
6. [Enums and match](/guide/enums-and-match/) — tagged unions, exhaustive pattern matching, and `Option`.
7. [Ownership and borrowing](/guide/ownership/) — moves, copies, shared and mutable borrows, and call-site annotations.
8. [Error handling](/guide/errors/) — `Result`, `?`, error enums, `AnyError`, and context.

## Abstraction and metaprogramming

9. [Generics and interfaces](/guide/generics-and-interfaces/) — parametric types, interface bounds, and `any`.
10. [Constant evaluation](/guide/const-evaluation/) — compile-time `const` expressions and target checks.
11. [Reflection and derives](/guide/reflection-and-derives/) — `@derive` and compile-time type metadata.
12. [Global variables](/guide/globals/) — `const` and `static` bindings.
13. [Closures and iterators](/guide/closures-and-iterators/) — anonymous functions, captures, and lazy iterator chains.

## Standard library, concurrency, and projects

14. [Collections](/guide/collections/) — `List`, `Map`, `Set`, slices, and sorting.
15. [Concurrency](/guide/concurrency/) — tasks, channels, `select`, threads, `ThreadLocal`, and parallel iteration.
16. [Packages and modules](/guide/packages-and-modules/) — `carrot.toml`, dependencies, workspaces, and C interop.
17. [Arbitrary precision with bignum](/guide/bignum/) — big integers, exact fractions, and decimal calculations.
18. [Platform bindings](/guide/platform-bindings/) — OS-specific bindings (`linux`, `macos`, `windows`) and `extern "C"`.
19. [Testing](/guide/testing/) — `test` items, `carrot test`, fuzzing, and mutation testing.

## Work with other languages

[Language interop](/guide/language-interop/) explains how to call Python, JavaScript (Node and Bun), C#, Swift, or Kotlin from Carrot, and how to call back into Carrot.

## Where to go next

- Prefer learning from complete programs? Browse the [examples](/examples/).
- Coming from another language? Read the [comparison guides](/coming-from/).
- Writing Carrot code for others to read? Follow the [style guide](/guide/style-guide/) for naming, module layout,
  error handling, ownership conventions, and test organization.
- Looking for a CLI flag, standard-library module, or error code? Open the [reference](/reference/).
- Contributing to the compiler? Start with the [contributor architecture guide](/guide/contributor-architecture/).
