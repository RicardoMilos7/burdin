---
name: burdin
description: >-
  Official guide for writing, checking, building, testing, formatting, linting,
  and debugging Burdin (.bd) programs and packages. Use when working in a Burdin
  project (burdin.toml) or writing Burdin code: covers syntax, value semantics,
  local borrowing without lifetimes, error handling, the burdin CLI, the
  standard library, official packages (json, toml, csv, yaml, xml, http, tls,
  regex, crypto, math), and C FFI.
---

# Burdin Language & Toolchain

Burdin is a native-compiled systems language with compile-time memory safety, no
garbage collector, and value semantics. Source files use `.bd`; packages have a
`burdin.toml` manifest.

## Syntax at a Glance (Key Differences from Rust / C)

Do not assume Rust syntax. Burdin differs in these core ways:

- **Return types use `:`**, not `->`: `fn add(a: i32, b: i32): i32 { a + b }`
- **Semicolons are not used** at the end of statements.
- **Paths use `.` everywhere**, never `::`: `String.from("hi")`,
  `Option.Some(42)`, `Result.Ok(v)`, `List<i32>.new()`.
- **Derives follow `:` on the type**, not `#[derive(...)]`:
  `struct Point: Copy, Clone, Eq, Debug { x: i32, y: i32 }`
- **Interfaces & implementations** use `interface` and `Type: Interface`:
  ```burdin
  interface Shape {
      fn area(&self): f64
  }

  struct Square {
      side: f64
  }

  Square: Shape {
      fn area(&self): f64 { self.side * self.side }
  }

  fn main() {
      let s = Square { side: 3.0 }
      println("area: {s.area()}")
  }
  ```
- **String interpolation** works directly inside string literals:
  `println("hello {name}, debug={val:?}")`.
- **Fallback operator `orelse`** unwraps `Option` or `Result` with a default:
  `let port = maybe_port orelse 8080`.
- **Visibility**: there is no `pub`. Items are public by default; use `priv` to
  hide an item from other packages. A `use` in `src/lib.bd` (the root) re-exports
  to dependents; `priv use` there imports without re-exporting.
- **Tests** are top-level `test "name" { ... }` blocks using `assert(...)` /
  `assert_eq(a, b)?`. Attributes go before the test: `#[should_panic]`.
- **References are second-class** and there is no `&str` or `&[T]` to write:
  `str` and `[T]` are the borrowed view types.

## Ownership, Borrowing, and Memory Rules

Burdin checks memory locally—one function body at a time, from signatures
only—with **no lifetime annotations**.

1. **Moves vs `Copy`:** Non-`Copy` types (`String`, `List<T>`, structs owning
   heap data) move on assignment and when passed by value. Use `.clone()` when
   both names need a value. Primitives, `&T`, and structs/enums deriving `Copy`
   are copied.
2. **Parameters (the call writes what the signature says):**
   - `x: T`: **owns** the argument. Call `f(a)`; it moves (or copies). The
     binding is immutable: there is no `mut x: T`.
   - `x: &T`: **shared borrow**. Call `f(&a)`; the caller keeps `a`.
   - `x: &mut T`: **exclusive borrow**. Bind `let mut a`, call `f(&mut a)`, and
     write through it with `*x = v` or `x.field = v`.
   - A missing or extra `&` is `E0003`, with a fix. `str` and `[T]` parameters
     are already views: no `&`.
   - Receivers: `self` (consumes), `&self`, `&mut self`. A method call borrows
     the receiver itself: `a.method()`.
   - In a body, fields and methods auto-dereference; write `*x` where the value
     itself is needed (`match *x`, `(*x).clone()`, `==`).
3. **Lexical borrows (`&x`, `&mut x`):** A borrow is live until its last use.
   Multiple readers are allowed; a `&mut` borrow or write is rejected while any
   borrow is still live (`E0111`).
4. **Views (`str`, `[T]`, `&T`):** Second-class. Cannot be stored in structs,
   enums, or collections (`E0120`), cannot be returned from a local or an owned
   parameter (`E0122`), and a function returning a view must derive it from
   **at most one** borrowed parameter (`E0121`). Return an owned `String` or
   `List<T>` when combining inputs.
5. **Heap & shared ownership:** Use `Heap.new(val)` (`Heap<T>`) for single
   heap values and recursive types; use `Shared.new(val)` (`Shared<T>`) for
   reference-counted sharing (with `Mutex<T>` or `RwLock<T>` for mutation).

These are the rules of **edition 2027**, the default (and what `burdin new`
writes). A package whose `burdin.toml` names edition 2026 or earlier uses older
parameter syntax; `burdin fix --migrate .` rewrites a 2026 package to 2027.

When you hit a compiler error, run `burdin explain <CODE>` (e.g.
`burdin explain E0100`) or `burdin check --explain`. See
[Memory, Borrowing, and Errors](./references/memory-and-errors.md) for the
diagnostic table and idiomatic fixes.

## Toolchain Workflow

Run commands against a single `.bd` file or a package directory (`.`, containing
`burdin.toml`):

- **Fast feedback:** `burdin check .` (type-check + memory-check, no codegen)
- **Build & run:** `burdin run .` / `burdin build .` (`--release`, `-o <out>`)
- **Test & bench:** `burdin test .` (leaks fail tests automatically),
  `burdin test . <filter>`, `burdin bench .`
- **Format & lint:** `burdin fmt .` (single canonical style, no options),
  `burdin lint . --fix`, `burdin fix .` (applies compiler + linter safe fixes)
- **Projects & deps:** `burdin new <name>` (`--lib`), `burdin init`,
  `burdin add <pkg> --path <dir>` (or `--git <url>`), `burdin vendor`
- **Docs & inspect:** `burdin doc .` (`--serve` to browse it), `burdin std` (serves
  the standard library's docs on localhost, offline), `burdin explain <E-code>`,
  `burdin expand .`, `burdin asm <fn>`, `burdin bloat .`, `burdin lsp`

See [Toolchain, Packages, and Testing](./references/toolchain-and-testing.md)
for package layout, `burdin.toml`, test attributes, and cross-compilation.

## Standard Library, Official Packages & C FFI

- **Prelude (no import needed):** `Option`, `Result`, `AnyError`, `String`,
  `str`, `List`, `Map`, `Set`, `Heap`, `Shared`, `print`, `println`, `eprint`,
  `eprintln`, `format`, `assert`, `assert_eq`, `assert_ne`, `panic`.
- **`std` modules (use via module name):** `fs`, `io`, `rw`, `time`, `random`,
  `env`, `process`, `mem`, `iter`, `slice`, `fmt`, `hash`, `task`, `thread`,
  `channel`, `marker`, `atomic`, `parallel`, `sync`, `alloc`, `serialize`.
- **Official packages (import with `use <name>`, never in `burdin.toml`):**
  `json`, `toml`, `csv`, `yaml`, `xml`, `http`, `tls`, `regex`, `crypto`, `math`.
  ```burdin
  use json

  struct Config: Serialize, Deserialize {
      host: String
      port: u16
  }

  fn main() {
      let cfg = Config { host: String.from("localhost"), port: 8080 }
      let text = json.to_string(&cfg).unwrap()
      println(text)
  }
  ```
- **C FFI:** Declare C symbols in `extern "C" { ... }` using integers, floats,
  and `CPtr<T>`. Calling C functions requires `unsafe { ... }`. Use
  `if target.os == target.Os.Linux` (a compile-time condition) for platform-specific calls.

See [Standard Library, Packages, and FFI](./references/stdlib-and-packages.md)
for iterators, existentials (`impl`/`any`), concurrency, official packages, and
FFI patterns.
