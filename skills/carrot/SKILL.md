---
name: carrot
description: >-
  Official guide for writing, checking, building, testing, formatting, linting,
  and debugging Carrot (.ct) programs and packages. Use when working in a Carrot
  project (carrot.toml) or writing Carrot code: covers syntax, value semantics,
  local borrowing without lifetimes, parameters and call sites, strings and
  views, collections and iteration, sorting, error handling, command-line
  programs (the args package, stdin, TTY, environment, exit codes), tests and
  fixtures, the carrot CLI, the standard library, official packages (json,
  toml, csv, yaml, xml, http, tls, regex, crypto, math, args), parallel work,
  and C FFI.
---

# Carrot Language & Toolchain

Carrot is a native-compiled systems language with compile-time memory safety, no
garbage collector, and value semantics. Source files use `.ct`; packages have a
`carrot.toml` manifest.

## Documentation: Look It Up Before Guessing

Carrot is young and differs from Rust in many small ways, so do not infer a
signature from Rust or from compiler errors. Check the official docs first:

| Source | Use it for |
| --- | --- |
| [Standard library API](https://ricardomilos7.github.io/carrot/api/) | Module, type, and method signatures of `std` and the official packages (`fs`, `io`, `env`, `process`, `List`, `Map`, `str`, `args`, `json`, ...) |
| [Language docs](https://ricardomilos7.github.io/carrot/) | Syntax and semantics: the guide (ownership, strings, collections, errors, testing), examples, the CLI reference, and the language reference |
| `carrot explain <CODE>` | The full explanation of a diagnostic, such as `carrot explain E0123` |
| `carrot std` | The same standard library API, served offline on localhost by the installed compiler (matches its version exactly) |
| `carrot doc --std --output-format json` | The standard library API as JSON, for searching signatures from a script |

Useful guide pages: [ownership](https://ricardomilos7.github.io/carrot/guide/ownership/),
[strings and formatting](https://ricardomilos7.github.io/carrot/guide/strings-and-formatting/),
[collections](https://ricardomilos7.github.io/carrot/guide/collections/),
[closures and iterators](https://ricardomilos7.github.io/carrot/guide/closures-and-iterators/),
[errors](https://ricardomilos7.github.io/carrot/guide/errors/),
[testing](https://ricardomilos7.github.io/carrot/guide/testing/), and the
[CLI reference](https://ricardomilos7.github.io/carrot/reference/cli/). When the
hosted docs and the installed compiler disagree, the compiler wins: it may be a
different version (`carrot --version`), and `carrot std` shows its own API.

## Syntax at a Glance (Key Differences from Rust / C)

Do not assume Rust syntax. Carrot differs in these core ways:

- **Return types use `:`**, not `->`: `fn add(a: i32, b: i32): i32 { a + b }`
- **Semicolons are not used** at the end of statements.
- **Paths use `.` everywhere**, never `::`: `String.from("hi")`,
  `Option.Some(42)`, `Result.Ok(v)`, `List<i32>.new()`.
- **Derives follow `:` on the type**, not `#[derive(...)]`:
  `struct Point: Copy, Clone, Eq, Debug { x: i32, y: i32 }` (`carrot fmt`
  writes it `struct Point : Copy, ...` with one field per line, each ending in
  `,`).
- **Methods go in a block named after the type**; there is no `impl` keyword:
  ```carrot
  struct Counter {
      hits: u32,
  }

  Counter {
      fn new(): Counter {
          Counter { hits: 0 }
      }

      fn hit(&mut self) {
          self.hits = self.hits + 1
      }
  }

  fn main() {
      let mut c = Counter.new()
      c.hit()
      println("hits: {c.hits}")
  }
  ```
- **Interfaces & implementations** use `interface` and `Type: Interface`:
  ```carrot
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
  `println("hello {name}, debug={val:?}")`. Because of that, a literal `{` or
  `}` in **any** string literal is written `{{` or `}}`.
- **Fallback operator `orelse`** unwraps `Option` or `Result` with a default:
  `let port = maybe_port orelse 8080`.
- **Visibility**: there is no `pub`. Items are public by default; use `priv` to
  hide an item from other packages. A `use` in `src/lib.ct` (the root) re-exports
  to dependents; `priv use` there imports without re-exporting.
- **`main` may return `Result<()>`**, so `?` works in it; an error is printed to
  standard error and the program exits with a failure status.
- **Tests** are top-level `test "name" { ... }` blocks using `assert(...)` /
  `assert_eq(a, b)?`. Attributes go before the test: `#[should_panic]`.
- **References are second-class** and there is no `&str` or `&[T]` to write:
  `str` and `[T]` are the borrowed view types.

## Ownership, Borrowing, and Memory Rules

Carrot checks memory locally—one function body at a time, from signatures
only—with **no lifetime annotations**.

1. **Moves vs `Copy`:** Non-`Copy` types (`String`, `List<T>`, structs owning
   heap data) move on assignment and when passed by value. Use `.clone()` when
   both names need a value. Primitives, `&T`, and structs/enums deriving `Copy`
   are copied.
2. **Parameters (the call writes what the signature says):**
   - `x: T`: **owns** the argument. Call `f(a)`; it moves (or copies). The
     binding is immutable: there is no `mut x: T` (write `let mut x = x`).
   - `x: &T`: **shared borrow**. Call `f(&a)`; the caller keeps `a`.
   - `x: &mut T`: **exclusive borrow**. Bind `let mut a`, call `f(&mut a)`, and
     write through it with `*x = v` or `x.field = v`.
   - `x: str` / `x: [T]`: a **view** of text or elements. Pass a literal, a
     `String`, or `list.as_slice()` with no `&`; the caller keeps its value.
   - `own x: T` and `mut x: T` are the old (edition 2026) spellings: edition
     2027 rejects `own` with `E0002` and `mut` with `E0001`.
   - A missing or extra `&` is `E0003`, with a fix. Receivers: `self`
     (consumes), `&self`, `&mut self`; a method call borrows the receiver
     itself: `a.method()`.
   - In a body, fields and methods auto-dereference; write `*x` where the value
     itself is needed (`match *x`, `(*x).clone()`, `==`). `x.clone()` on a
     `&String` clones the reference, not the string.
3. **Lexical borrows (`&x`, `&mut x`):** A borrow is live until its last use.
   Multiple readers are allowed; a `&mut` borrow or write is rejected while any
   borrow is still live (`E0111`).
4. **Views (`str`, `[T]`, `&T`):** Second-class. Cannot be stored in structs,
   enums, or collections (`E0120`), cannot be returned from a local or an owned
   parameter (`E0122`), cannot outlive a temporary (`E0123`: bind the owner to
   a `let` first), and a function returning a view must derive it from **at
   most one** borrowed parameter (`E0121`). Return an owned `String` or
   `List<T>` when combining inputs.
5. **Heap & shared ownership:** Use `Heap.new(val)` (`Heap<T>`) for single
   heap values and recursive types; use `Shared.new(val)` (`Shared<T>`) for
   reference-counted sharing (with `Mutex<T>` or `RwLock<T>` for mutation).

These are the rules of **edition 2027**, the default (and what `carrot new`
writes). A package whose `carrot.toml` names edition 2026 or earlier uses older
parameter syntax; `carrot fix --migrate .` rewrites a 2026 package to 2027.

When you hit a compiler error, run `carrot explain <CODE>` (e.g.
`carrot explain E0100`) or `carrot check --explain`. See
[Memory, Borrowing, and Errors](./references/memory-and-errors.md) for the
parameter forms, the diagnostic table, and idiomatic fixes.

## Common Pitfalls (Each Verified Against the Compiler)

- **`for x in list.iter()` names the element itself.** Pass `&x` where a
  `&T` is expected (`set.contains(&x)`, `map.get(&k)`); reading `x.field` or
  calling `x.method()` needs nothing extra.
- **`a.cmp(&b)` borrows its argument**, so comparators read
  `|a: &Row, b: &Row|: Ordering { a.n.cmp(&b.n) }`. `Ordering` is in the
  prelude.
- **Map and set lookups borrow the key**: `map.get(&key)`,
  `map.contains_key(&String.from("k"))`, `set.contains(&x)`.
- **`str.split` takes a `str`** (`s.split(",")`); use `split_char(',')` for a
  `char`.
- **A view of a temporary cannot be bound** (`E0123`):
  `let t = make().trim()` fails; write `let owned = make()` then
  `let t = owned.trim()`, or own the result (`make().trim().to_string()`).
- **There is no `\x` or `\u` escape.** Escapes are `\n \r \t \\ \" \0`;
  build other characters from a number (`(27 as u32).to_char()`) or bytes.
- **An enum value used inside a closure must be `Copy`** (`E0101` otherwise):
  declare `enum Mode: Copy, Eq { ... }`.
- **`for (_, v) in map.into_iter()` can leak the key** when `v` is a struct
  (`carrot test` fails with a leak). Use `map.into_values()`, `map.iter()`, or
  name the key (`(_k, v)`).
- **`carrot test` runs each test in a fresh, empty temporary directory**, not
  the package root: create fixtures inside the test.
- **`println(x)` takes a `str`**: a `String` works, a `&String` does not; use
  `println("{x}")`.
- **Share read-only rules across jobs.** Clone a `Shared<List<Rule>>` handle
  per job and copy the list only in scopes that add rules.
  [Sharing immutable config and rule sets](./references/memory-and-errors.md#sharing-immutable-config-and-rule-sets)
- **Keep literal-backed specs as views.** A generic `LangSpec<str>` avoids
  allocating strings for each lookup. Own the fields that need to be stored.
  [Generic structs with string views](./references/memory-and-errors.md#generic-structs-with-string-views)
- **Use tasks for CPU work and OS threads for blocking batches.** File I/O
  inside a task can pay a helper-pool round trip for each operation.
  [Parallel execution and blocking I/O](./references/parallel-execution.md)

## Toolchain Workflow

Run commands against a single `.ct` file or a package directory (`.`, containing
`carrot.toml`):

- **Fast feedback:** `carrot check .` (type-check + memory-check, no codegen;
  add `--tests` to check `test` blocks too)
- **Build & run:** `carrot run .` / `carrot build .` (`--release`, `-o <out>`)
- **Test & bench:** `carrot test .` (leaks fail tests automatically),
  `carrot test . <filter>`, `carrot bench .`
- **Format & lint:** `carrot fmt .` (single canonical style, no options; run it
  after every edit, before `carrot fmt --check .`), `carrot lint . --fix`,
  `carrot fix .` (applies compiler + linter safe fixes)
- **Projects & deps:** `carrot new <name>` (`--lib`), `carrot init`,
  `carrot add <pkg> --path <dir>` (or `--git <url>`), `carrot vendor`
- **Docs & inspect:** `carrot doc .` (`--serve` to browse it), `carrot std` (serves
  the standard library's docs on localhost, offline), `carrot explain <E-code>`,
  `carrot expand .`, `carrot asm <fn>`, `carrot bloat .`, `carrot lsp`

See [Toolchain, Packages, and Testing](./references/toolchain-and-testing.md)
for package layout, `carrot.toml`, test fixtures, the formatting workflow, and
build scripts.

## Reuse Before Writing: Check What Already Exists

Before writing a helper, reaching for C FFI, or concluding that Carrot lacks a
capability, check both `std` and the official packages. Search by what the code
needs to do as well as by the API name you expect.

1. Search the API for your compiler version with `carrot std` or
   `carrot doc --std --output-format json`. Use the
   [published API](https://ricardomilos7.github.io/carrot/api/) to browse.
2. In a Carrot checkout, search both `std/src/` and `packages/`. Check the
   package's README or tests for usage and verify that the API is public.
3. Check a small call with `carrot check` using the project's toolchain before
   relying on the API or declaring it missing.

| Need | Already there |
| --- | --- |
| hex, base64, URL (percent) encoding | `std` encodings: `hex_encode`, `hex_decode`, `base64_encode`, `base64_url_encode`, `url_encode`, `url_decode` |
| command-line flags, options, subcommands, help, completions | the `args` package (`derive Args`) |
| JSON, TOML, CSV, YAML, XML, INI, `.env`, MessagePack, CBOR, protobuf, bincode | `json`, `toml`, `csv`, `yaml`, `xml`, `ini`, `dotenv`, `msgpack`, `cbor`, `protobuf`, `bincode` |
| layered configuration (files, environment, defaults) | `config` |
| hashes, HMAC, key derivation, ciphers, signatures | `crypto` (and `x509` for certificates) |
| compression and archives | `compress`, `archive` |
| HTTP (1.1 / 2 / 3), QUIC, TLS, WebSocket, URLs, MIME | `http`, `quic`, `tls`, `websocket`, `url`, `mime` |
| databases | `db` with `sqlite`, `postgres`, `mysql`, `mssql`, `redis`, `mongodb` |
| regular expressions, numerics, images | `regex`, `math`, `images` |

If what you need is close but missing (a variant, an option, a function the
module plainly should have), do not reimplement the module locally. Use what
exists, keep any workaround small, and file an issue in the Carrot repository
describing the gap:

```sh
gh issue create --repo RicardoMilos7/carrot \
  --title "encoding: add <the missing piece>" \
  --label enhancement --label stdlib \
  --body "What is missing, the use case, and the workaround used meanwhile."
```

Use the `stdlib` label for `std` and the closest existing labels otherwise.

## Standard Library, Official Packages & C FFI

- **Prelude (no import needed):** `Option`, `Result`, `AnyError`, `String`,
  `str`, `List`, `Map`, `Set`, `Heap`, `Shared`, `Ordering`, `Reverse`, `print`,
  `println`, `eprint`, `eprintln`, `format`, `assert`, `assert_eq`, `assert_ne`,
  `panic`.
- **`std` modules (use via module name):** `fs`, `io`, `rw`, `time`, `random`,
  `env`, `process`, `mem`, `iter`, `slice`, `fmt`, `hash`, `task`, `thread`,
  `channel`, `marker`, `atomic`, `parallel`, `sync`, `alloc`, `serialize`.
- **Official packages (import with `use <name>`, never in `carrot.toml`):**
  `json`, `toml`, `csv`, `yaml`, `xml`, `http`, `tls`, `regex`, `crypto`, `math`,
  `args`, and more (see the table above).
  ```carrot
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

## Reference Files

Read the one that matches the task:

- [Memory, Borrowing, and Errors](./references/memory-and-errors.md):
  which parameter form to use, references and views, `Heap`/`Shared`, the
  borrow and move diagnostics, and `Option`/`Result`/`error enum`/`AnyError`.
- [Strings and Text](./references/strings-and-text.md): `String` vs `str`,
  splitting and trimming, views of temporaries, escapes and braces, control
  characters and bytes, and format specifiers.
- [Collections, Iteration, and Sorting](./references/collections-and-iteration.md):
  `List`, `Map`, `Set`, what a `for` loop binds, when to write `&x`, map
  iteration without leaks, sorting with `Ordering`, and enums in closures.
- [Command-Line Programs](./references/cli-programs.md): the `args` package,
  stdin, TTY detection, environment variables, exit codes, files, child
  processes, and compile-time `embed`.
- [Toolchain, Packages, and Testing](./references/toolchain-and-testing.md):
  package layout, `carrot.toml`, the CLI, tests and fixtures, leak checking,
  formatting, and build scripts.
- [Standard Library, Packages, and FFI](./references/stdlib-and-packages.md):
  the `std` modules, iterators and closures, existentials (`impl`/`any`),
  official packages, and FFI patterns.
- [Parallel Execution and Blocking I/O](./references/parallel-execution.md):
  pipeline chunking, scoped tasks, OS threads, and scheduling batches of files.
