---
title: Coming from Rust
description: "A Carrot cheat sheet for Rust users: values, ownership, errors, traits, and concurrency mapped side by side."
---

Carrot shares Rust's biggest bets: compile-time memory safety, no garbage collector, moves and borrows, `Result` and
`Option`, and a standard toolchain. Most Rust habits carry over. The differences are mostly simplifications: Carrot has
no lifetime annotations, no macros, no `async`, and a smaller trait system. This page walks through each idea in a short
comparison, starting with the everyday syntax and finishing with ownership and concurrency.

## Printing and variables

Both languages declare variables with `let`. A binding is immutable unless it is marked `mut`, and both let you shadow a
name with a new `let`. The main syntactic difference is that Carrot statements end at the newline (no semicolons) and
printing is a function call with interpolation inside the string literal instead of a macro.

### Rust

In Rust you write `println!` with a format string, pass the value as an argument, and end each statement with `;`.

```rust
fn main() {
    let name = "Carrot";
    let mut count = 0;
    count += 1;
    println!("{name}: {count}");
}
```

### Carrot

In Carrot `println` is an ordinary function. The `{...}` holes are part of the string literal, are type-checked, and
accept any expression, so there is no separate argument list.

```carrot
fn main() {
    let name = "Carrot"
    let mut count = 0
    count += 1
    println("{name}: {count}")
}
```

`+=` works on numbers. Strings are different: use `push_str(text)` or `push(char)` to grow an owned `String`, or join
with `String + str`. Items are visible to other files in the same package by default; `priv` hides an item from other
packages, replacing `pub(crate)`/`pub` declarations.

## Functions and closures

Functions declare their parameter types and return type. Rust writes the return type after `->`; Carrot writes it after a
colon. In both languages the final expression of a block is its value, so `return` is only needed for an early exit.
Closures are written between pipes, and Carrot asks you to annotate every closure parameter type.

### Rust

```rust
fn add(a: i32, b: i32) -> i32 {
    a + b
}

fn main() {
    let double = |x: i32| x * 2;
    println!("{} {}", add(2, 3), double(4));
}
```

### Carrot

```carrot
fn add(a: i32, b: i32): i32 {
    a + b
}

fn main() {
    let double = |x: i32| x * 2
    println("{add(2, 3)} {double(4)}")
}
```

A closure with a block body and a return type is written `|x: i32|: i32 { ... }`. The function types are
`Fn(i32): i32`, `FnMut(...)`, and `FnOnce(...)`. Paths use `.` everywhere — `String.from`, `Option.Some`,
`Result.Ok`, `List<i32>.new` — instead of `::`.

## Strings and interpolation

Rust has `String` for owned text and `&str` for a borrowed view; formatting is done with the `format!` family of macros.
Carrot keeps the same owned/borrowed split, writes the view type as `str` without an `&`, and makes interpolation part of
every string literal.

### Rust

```rust
let name = "Carrot";
let greeting = format!("hello, {name}");
let view: &str = &greeting;
```

### Carrot

```carrot
fn main() {
    let name = "Carrot"
    let greeting = "hello, {name}"
    println("{greeting}")
}
```

A string literal with at least one `{...}` hole is an owned `String`; a literal with no holes is a `str` view. There is no
`format!` macro: writing `"hello, {name}"` directly builds the `String`, and the compiler checks every hole. To include
a literal `{` or `}`, write `{{` or `}}`. For putting text together without allocating, borrow `s.as_str()` or pass the
`String` where a `str` is expected; `String + str` returns a new owned `String`.

## Collections

Rust's standard collections become Carrot types with shorter names and slightly different lookup rules. Both languages
use `new()` to create an empty collection; in Carrot the element types are written on the type, as in
`List<i32>.new()`. Lookups borrow the key or return an `Option` of a reference to the stored value.

### Rust

```rust
let mut xs: Vec<i32> = Vec::new();
xs.push(1);
xs.push(2);

let mut counts: HashMap<String, i32> = HashMap::new();
counts.insert("a".to_string(), 1);
```

### Carrot

```carrot
fn main() {
    let mut xs = List<i32>.new()
    xs.push(1)
    xs.push(2)

    let mut counts = Map<String, i32>.new()
    counts.insert(String.from("a"), 1)
    match counts.get(&String.from("a")) {
        Option.Some(n) => println("{n}"),
        Option.None => println("missing"),
    }
}
```

| Rust | Carrot | Notes |
| --- | --- | --- |
| `Vec<T>` | `List<T>` | Growable; `push`, `pop`, `insert`, `remove`, `len`, `contains`, `sort`. |
| `&[T]` | `[T]` | A slice view; no `&` is written. |
| `HashMap<K, V>` | `Map<K, V>` | Iteration order is unspecified. Keys need `Eq` and `Hash`. |
| `HashSet<T>` | `Set<T>` | |
| `VecDeque<T>` | `Deque<T>` | `push_front`, `push_back`, `pop_front`, `pop_back`. |
| `Box<T>` | `Heap<T>` | `Heap.new(x)` allocates; dereference with `*`. |
| `Rc<T>` / `Arc<T>` | `Shared<T>` | `Shared.new(x)`, `clone()`, and `get()`. |

A `for x in xs` loop borrows the collection, so you can keep using it afterwards. `for x in xs.into_iter()` moves each
element out and consumes the collection. Closures passed to `filter` receive a reference, so write `*x` to read the
value; `map` receives copyable numbers by value.

## Structs, methods, and traits

A struct groups named fields, and methods live in a block associated with the type. Rust uses `impl Point { ... }`;
Carrot writes `Point { ... }` with no `impl` keyword. The receiver forms match Rust: `&self` reads, `&mut self`
changes, and `self` consumes. Derives are not attributes in Carrot; they follow a colon on the struct declaration.

### Rust

```rust
struct Point {
    x: i32,
    y: i32,
}

impl Point {
    fn new(x: i32, y: i32) -> Self {
        Point { x, y }
    }
}

fn main() {
    let p = Point::new(3, 4);
    println!("{}", p.x);
}
```

### Carrot

```carrot
struct Point {
    x: i32
    y: i32
}

Point {
    fn new(x: i32, y: i32): Point {
        Point { x, y }
    }
}

fn main() {
    let p = Point.new(3, 0)
    println("{p.x}")
}
```

Rust traits become `interface` declarations. Just as Rust requires `impl Speaker for Dog`, Carrot requires a block that
names both the interface and the type — `Dog: Speaker { ... }` — and that block contains the method bodies. A value whose
concrete type is only known through an interface is `any Speaker`, the counterpart of `Box<dyn Speaker>`. Generic bounds
use the same `<T: Speaker>` syntax.

### Rust

```rust
trait Speaker {
    fn speak(&self) -> String;
}

impl Speaker for Dog {
    fn speak(&self) -> String {
        format!("{} says woof", self.name)
    }
}
```

### Carrot

```carrot
interface Speaker {
    fn speak(&self): String
}

struct Dog {
    name: String
}

Dog: Speaker {
    fn speak(&self): String {
        "{self.name} says woof"
    }
}
```

Carrot derives are written on the type: `struct Point: Copy, Clone, Eq, Debug { ... }`. There is no `unsafe` in
ordinary code — only C calls need it — and no `#[derive(...)]` attributes.

## Enums and match

Enums in both languages have variants that can be unit-like, hold a tuple of values, or hold named fields. `match` reads
a value by pattern and must cover every variant, so adding a new variant causes a compile error wherever a match is
missing a case. Carrot writes variant paths with a dot (`Shape.Circle`) and omits trailing commas in patterns.

### Rust

```rust
enum Shape {
    Circle(f64),
    Rect { w: f64, h: f64 },
    Dot,
}

fn area(s: Shape) -> f64 {
    match s {
        Shape::Circle(r) => 3.14 * r * r,
        Shape::Rect { w, h } => w * h,
        Shape::Dot => 0.0,
    }
}
```

### Carrot

```carrot
enum Shape {
    Circle(f64)
    Rect { w: f64, h: f64 }
    Dot
}

fn area(s: Shape): f64 {
    match s {
        Shape.Circle(r) => 3.14 * r * r,
        Shape.Rect { w, h } => w * h,
        Shape.Dot => 0.0,
    }
}

fn main() {
    println("{area(Shape.Circle(2.0))}")
}
```

Patterns support literals, bindings, `_`, tuples, enum variants, and `if` guards, just as in Rust. The
[enums guide](/guide/enums-and-match/) covers generic enums and recursive types (which put the recursion behind
`Heap<T>`). `Option<T>` and `Result<T, E>` are ordinary enums, so they are matched the same way.

## Option, Result, and errors

Both languages use `Option<T>` for a value that may be missing and `Result<T, E>` for an operation that may fail, with
`?` to pass a failure to the caller. Carrot has no `?`-free exception mechanism either: `Result<T>` with one type
argument means `Result<T, AnyError>`, a general error type that plays the role of `Box<dyn Error>` or most of `anyhow`.
Error enums replace the `thiserror` pattern.

### Rust

```rust
fn parse_port(text: &str) -> Result<u16, std::num::ParseIntError> {
    let port: u16 = text.parse()?;
    Ok(port)
}
```

### Carrot

```carrot
error enum ConfigError {
    Missing(String) "missing key {0}"
    Parse(ParseIntError) from "not a number: {0}"
}

fn port(text: str): Result<i32, ConfigError> {
    let n = i32.parse(text)?
    if n <= 0 {
        return Result.Err(ConfigError.Missing(String.from("port")))
    }
    Result.Ok(n)
}

fn main() {
    match port("80") {
        Result.Ok(p) => println("port {p}"),
        Result.Err(e) => println("error: {e}"),
    }
}
```

An `error enum` is an enum whose variants each carry a printable message; `{0}` or a field name inserts the variant's
data into that message, so `println("{e}")` prints `missing key port`. The `from` keyword on a variant tells `?` how to
convert a lower-level error — here `ParseIntError` — automatically, matching what `#[from]` does in `thiserror`. `?`
works only inside a function whose return type can carry the failure (`Result` or `Option`). For a fallback instead of a
match, `orelse` unwraps an `Option` or `Result`: `let p = maybe_port orelse 8080`.

## Ownership and lifetimes

Moves, `&T` shared borrows, and `&mut T` exclusive borrows work much as they do in Rust. What disappears are lifetime
annotations: the checker looks at one function at a time, using its signature and body alone. Carrot also makes views
(`str`, `[T]`) separate types rather than references, so a function that reads text takes `str` directly.

### Rust

```rust
fn trimmed<'a>(text: &'a str) -> &'a str {
    text.trim()
}

fn main() {
    println!("[{}]", trimmed("  hello  "));
}
```

### Carrot

```carrot
fn trimmed(text: str): str {
    text.trim()
}

fn main() {
    println("[{trimmed("  hello  ")}]")
}
```

The rule that replaces lifetimes is deliberately simple: a function may return a view or a reference only of **one**
borrowed parameter, and never of a local or of an owned parameter. If the result could come from either of two
parameters, the compiler refuses and asks you to return an owned `String` or `List<T>` instead. This is less flexible
than Rust's lifetimes, and it is what makes every function checkable from its own signature. For the same reason, struct
fields and enum payloads cannot store references; use owned values, `Heap<T>`, or `Shared<T>`.

A parameter binding is never mutable in Carrot: write `let mut x = x` inside the function if you need to change it.
`Mutex<T>` works like Rust's, except `lock(|v| ...)` receives a closure and holds the lock while the closure runs rather
than returning a guard. A closure that is stored or returned moves what it uses; one passed directly to a call borrows
it.

## Concurrency

Both languages start work in the background and wait on a handle. Rust's `std::thread::spawn` returns a handle whose
`join()` yields a `Result` because the thread may have panicked; Carrot's `task.spawn` runs the closure on a managed
worker pool and returns a `JoinHandle` whose `join()` waits and yields the closure's value directly. For calls that block
for a long time, such as file or network I/O, `thread.spawn` starts a dedicated OS thread.

### Rust

```rust
let handle = std::thread::spawn(|| 6 * 7);
println!("answer {}", handle.join().unwrap());
```

### Carrot

```carrot
fn main() {
    let handle = task.spawn(|| 6 * 7)
    println("answer {handle.join()}")
}
```

Threads communicate through channels. Carrot's `Channel<T>.unbounded()` never blocks a sender; `bounded(n)` applies
backpressure and adds `try_send`. Clone the channel to give another sender a handle, and use `recv()` to take the next
value (which returns a `Result` or `Option` depending on the form). Shared mutable state uses `Mutex<T>`, `RwLock<T>`, or
the `atomic` module. There is no `async` or `.await`: tasks and channels cover the same ground for the programs Carrot
targets.

## Modules, packages, and tooling

In Rust a crate has `mod` declarations, visibility keywords, and a `Cargo.toml`. In Carrot every `.ct` file is a module
named by its path under `src/`; there is no `mod` declaration, and items are visible across the package by default.
`use util.{helper}` imports names from a sibling module, and a package's `carrot.toml` declares path or git dependencies
and features.

| Rust | Carrot |
| --- | --- |
| `mod`, `pub`, `pub(crate)` | each file is a module; public by default, `priv` hides from other packages |
| `use crate::util::helper` | `use util.{helper}` |
| `Cargo.toml` | `carrot.toml` |
| `cargo new`, `cargo run`, `cargo test` | `carrot new`, `carrot run`, `carrot test` |
| `rustfmt`, `clippy` | `carrot fmt`, `carrot lint` |
| `#[test]` and `assert_eq!` | `test "name" { assert_eq(a, b)? }` |

Dependencies do not come from crates.io: use a path or git repository in `carrot.toml`, or the official packages that
ship with the compiler. `use json` loads the `json` package with no manifest entry. Tests are top-level `test` blocks and
are run by `carrot test`; see the [testing guide](/guide/testing/). There are no macros and no build script syntax
beyond `build.ct` — ordinary Carrot code that generates sources at build time.
