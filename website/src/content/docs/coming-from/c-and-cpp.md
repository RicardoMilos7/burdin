---
title: Coming from C and C++
description: "A Carrot cheat sheet for C and C++ users: pointers, memory, destructors, collections, and C interop mapped side by side."
---

Carrot keeps C's control and reach without its hazards: there is no pointer arithmetic, no null pointers in ordinary
code, no undefined behavior from bad indexes, and no header files. It still has destructors, value semantics, and direct
calls to C. If you write C or C++, most of your design instincts carry over — structs, explicit sizes, stack values,
manual heap boxes, cleanup at scope exit — while the compiler takes over the bookkeeping that causes memory bugs. This
page compares the everyday constructs side by side and explains where the rules differ.

## Printing and variables

Both languages have fixed-width integer types and value-semantics variables. C and C++ declare a variable with a type
and allow mutation freely; Carrot declares bindings with `let` and requires `mut` before a value can change. Printing
through `printf` or `std::cout` is replaced by `println`, where `{...}` holes interpolate values with compile-time type
checking instead of format strings.

### C++

C++ streams use `<<` chaining; `std::string` owns its characters and `+=` appends.

```cpp
#include <iostream>
#include <string>

int main() {
    std::string name = "Carrot";
    int count = 0;
    count += 1;
    std::cout << name << ": " << count << "\n";
}
```

### C

The C version uses a string literal and `printf` with `%s` and `%d` specifiers.

```c
#include <stdio.h>

int main(void) {
    const char *name = "Carrot";
    int count = 0;
    count += 1;
    printf("%s: %d\n", name, count);
}
```

### Carrot

Carrot has no headers or preprocessor. `println` is in the prelude, the interpolation is checked, and `mut` marks the one
binding that changes.

```carrot
fn main() {
    let name = "Carrot"
    let mut count = 0
    count += 1
    println("{name}: {count}")
}
```

Carrot's default integer literal is `i32`, with `i8`/`i16`/`i32`/`i64`/`i128`, unsigned variants, and `usize` explicit
when width matters. Write `{{` and `}}` for literal braces inside strings. `const NAME: T = value` declares a
compile-time constant; `static` declares a global and `static mut` requires `unsafe` to write.

## Functions and references

C++ passes by value, by `const T&` for read-only views, or by `T&` for mutation, and the call site does not show whether
a reference is mutated unless the parameter says so. Carrot keeps the same idea with `&T` and `&mut T`, and requires the
call site to write `&x` or `&mut x`, making the borrow visible where it happens. A read-only slice `[T]` replaces
`const std::vector<T>&`. C's raw pointers and manual length arguments disappear from ordinary code.

### C++

`add_to` mutates through a reference, and `square` returns by value.

```cpp
void add_to(int& total, int value) {
    total += value;
}

int square(int x) {
    return x * x;
}
```

### Carrot

Carrot writes the same functions with `&mut i32` and a return type after `:`. `main` must mark `total` as `mut` before
taking `&mut total`.

```carrot
fn add_to(total: &mut i32, value: i32) {
    *total += value
}

fn square(x: i32): i32 {
    x * x
}

fn main() {
    let mut total = 0
    add_to(&mut total, 5)
    println("{square(total)}")
}
```

Inside `add_to`, `*total` reads or writes through the exclusive borrow. `as` converts between number types; for a
conversion that can fail (for example a large integer to a smaller one) use `T.try_from(value)`, which returns a
`Result`. There is no `sizeof`-driven code: arrays and slices carry their length, and a `[T]` parameter accepts any
array or list slice without a separate length argument.

## Structs and methods

C++ puts fields and methods in the same `struct` or `class` and marks methods `const` to promise they do not modify the
object. Carrot separates the field declaration from the method block: `struct Point { ... }` defines the data, and
`Point { ... }` defines associated functions and methods. A method taking `&self` is the equivalent of a `const` member
function; `&mut self` is a non-const one. There is no header/implementation split and no `impl` keyword.

### C++

The C++ struct has inline methods, with `sum() const` and `move(...)`.

```cpp
struct Point {
    int x;
    int y;

    int sum() const { return x + y; }
    void move(int dx, int dy) { x += dx; y += dy; }
};
```

### Carrot

The Carrot version writes the same fields and puts the methods in the `Point` block. Calling `translate` requires a `mut`
binding.

```carrot
struct Point {
    x: i32
    y: i32
}

Point {
    fn sum(&self): i32 {
        self.x + self.y
    }

    fn translate(&mut self, dx: i32, dy: i32) {
        self.x += dx
        self.y += dy
    }
}

fn main() {
    let mut p = Point { x: 1, y: 2 }
    println("{p.sum()}")
    p.translate(3, 4)
    println("{p.sum()}")
}
```

Fields and methods are public by default; `priv` hides an item from other packages (not from files in the same package).
Derives are written after a colon: `struct Point: Copy, Clone, Eq, Debug { ... }`.

## Memory and destructors

C++ uses `new`/`delete`, smart pointers (`std::unique_ptr`, `std::shared_ptr`), and destructors with RAII. Carrot keeps
RAII and deterministic destruction but removes raw `new` and `delete` from ordinary code. `Heap<T>` is the owned heap box
(`std::unique_ptr<T>`), `Shared<T>` is reference-counted (`std::shared_ptr<T>`), and a `Drop` implementation is a
destructor that runs automatically when the value leaves scope. Assignment moves owning values rather than copying
them, so two names never own one allocation.

### C++

The `Logger` destructor prints when `log` leaves `main`, and `value` is a `unique_ptr` freed automatically.

```cpp
struct Logger {
    std::string name;
    ~Logger() { std::cout << "closing " << name << "\n"; }
};

int main() {
    Logger log{"main"};
    auto value = std::make_unique<int>(42);
    std::cout << *value << "\n";
}
```

### Carrot

`Logger: Drop` implements the destructor, `Heap.new(42)` allocates the boxed integer, and `*value` dereferences it.

```carrot
struct Logger {
    name: String
}

Logger: Drop {
    fn drop(&mut self) {
        println("closing {self.name}")
    }
}

fn main() {
    let log = Logger { name: String.from("main") }
    let value = Heap.new(42)
    println("{*value}")
}
```

A value moved into another variable or function is freed by its new owner; the old name cannot be used. `.clone()` makes
an explicit copy when two owners are needed. `Drop` runs in reverse order of creation when a scope ends, including
during unwinding from a panic. If you need a deeper manual structure, `Heap<T>` supports recursive types.

## Arrays, slices, and collections

C++ uses `std::vector<T>` for growable arrays, `std::string` for text, `std::map`/`std::unordered_map` for key-value
pairs, and raw arrays with pointer-plus-length for fixed buffers. Carrot has `List<T>` for growable sequences, `[T; N]`
for fixed arrays with the length in the type, `[T]` for a borrowed slice view, `String`/`str` for owned/borrowed text,
`Map<K, V>` for unordered maps, and `Set<T>` for sets. `std::array` maps to `[T; N]`.

### C++

The C++ version pushes into a vector and inserts into a `std::map`.

```cpp
std::vector<int> xs = {1, 2, 3};
xs.push_back(4);

std::map<std::string, int> ages;
ages["ana"] = 31;
```

### Carrot

Carrot creates collections with `new()` and writes the element types on the type. `Map` is unordered like
`std::unordered_map`, and insertion takes owned keys.

```carrot
fn main() {
    let mut xs = List<i32>.new()
    xs.push(1)
    xs.push(2)
    xs.push(3)
    xs.push(4)

    let mut ages = Map<String, i32>.new()
    ages.insert(String.from("ana"), 31)
    println("{xs.len()} {ages.len()}")
}
```

| C / C++ | Carrot | Notes |
| --- | --- | --- |
| `std::vector<T>` | `List<T>` | Growable; owns its elements. |
| `std::array<T, N>` / `T[N]` | `[T; N]` | The length is part of the type. |
| `T*` + length / `std::span<T>` | `[T]` | A slice view; pass `list.as_slice()` or an array range. |
| `std::string` | `String` | Owned, growable UTF-8 text. |
| `std::string_view` / `const char*` | `str` | A read-only text view. |
| `std::map` / `std::unordered_map` | `Map<K, V>` | Unordered; lookup returns `Option<&V>`. |
| `std::unordered_set<T>` | `Set<T>` | |
| `std::deque<T>` | `Deque<T>` | Double-ended queue. |
| `T* p = new T(...)` | `Heap.new(value)` | Frees itself when its owner goes out of scope. |
| `std::shared_ptr<T>` | `Shared<T>` | `Shared.new(value)`, `clone()`, `get()`. |
| raw `T*` at a C boundary | `CPtr<T>` | Only for `extern "C"` calls. |

An index past the end is a checked panic, not a read past the buffer. A slice `[i32]` is a view: it cannot be stored in
a struct or collection, and a function may return a slice only from its one borrowed parameter.

## Errors and absence

C has `errno` and sentinel values; C++ has exceptions, `std::optional`, `std::expected`, and `nullptr`. Carrot replaces
all of those with two enums: `Option<T>` for a value that may be missing (`Some`/`None`) and `Result<T, E>` for an
operation that may fail (`Ok`/`Err`). There is no `null` in ordinary code and no exception machinery. `?` passes an
`Err` up to the caller, and `match` forces you to handle both cases. An `error enum` with message variants maps
naturally onto user-facing errors.

### C++

The C++ `find` returns a raw pointer or `nullptr` for "not found"; the caller must remember to check it.

```cpp
int* find(int n) {
    static int value = 7;
    if (n == 7) return &value;
    return nullptr;
}
```

### Carrot

`find_even` returns `Option<i32>`, and `parse_port` returns `Result<i32, ParseIntError>` with `?` forwarding the parse
failure.

```carrot
fn find_even(xs: [i32]): Option<i32> {
    for x in xs {
        if x % 2 == 0 {
            return Option.Some(x)
        }
    }
    Option.None
}

fn parse_port(text: str): Result<i32, ParseIntError> {
    let n = i32.parse(text)?
    Result.Ok(n)
}

fn main() {
    let xs = [1, 3, 4]
    println("{find_even(xs[0..3]).unwrap()}")
    match parse_port("80") {
        Result.Ok(port) => println("port {port}"),
        Result.Err(e) => println("bad port: {e}"),
    }
}
```

`unwrap()` panics if the call returns `None`, so use it when a missing value means a bug and handle normal absence with
`match` or `orelse`. `Result<T>` means `Result<T, AnyError>`, which carries any error type; `.context("...")` adds a
message. For cleanup on every exit path, implement `Drop` instead of a manual `goto cleanup` or `finally`. A `scope` block
`{ ... }` is the equivalent of an inner C block for releasing resources early.

## Enums and matching

C and C++ `enum` values are named constants (or `enum class`), and a `switch` statement is not required to cover every
case. `std::variant` adds type-safe unions, but visiting them needs templated boilerplate. Carrot's `enum` combines the
two: each variant can be unit-like, hold a tuple, or hold named fields, and `match` must handle every variant. Adding a
variant to an enum therefore causes compile errors at each place that must be updated.

### C++

The `enum class Color` and `switch` return a string for each case; the compiler does not warn if a case is missed.

```cpp
enum class Color { Red, Green, Blue };

const char* name(Color c) {
    switch (c) {
        case Color::Red: return "red";
        case Color::Green: return "green";
        case Color::Blue: return "blue";
    }
}
```

### Carrot

The Carrot `Shape` enum stores data in its `Circle` and `Rect` variants, and `area` matches each with a binding.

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
    println("{area(Shape.Rect { w: 2.0, h: 5.0 })}")
}
```

Variants are named through the enum (`Shape.Circle`), patterns can bind tuple elements or named fields, and guards
`if cond` add conditions to arms. Option and Result are ordinary enums, so the same `match` syntax handles them.

## Calling C

Carrot's C bridge is explicit and small. Declare the C functions in an `extern "C"` block, then call them inside an
`unsafe` block because the compiler cannot verify what the C code does. `CPtr<T>` is the raw-pointer type at this
boundary; ordinary values, references, and slices are the safe interface around it.

### C

A C declaration of `abs`:

```c
int abs(int n);
```

### Carrot

The Carrot declaration mirrors the C signature; the call is wrapped in `unsafe`.

```carrot
extern "C" {
    fn abs(n: i32): i32
}

fn main() {
    let n = unsafe { abs(-7) }
    println("{n}")
}
```

Calling `abs` with a wrong-width integer or wrong number of arguments is still caught at compile time; `unsafe` only
marks that the call crosses into C. System libraries are linked through the `[link]` table in `carrot.toml` or the
appropriate platform API. The rest of a Carrot program never needs `unsafe`, and a C function cannot break the ownership
rules inside safe Carrot code.

## Undefined behavior and panics

C and C++ leave out-of-bounds access, signed overflow, division by zero, and invalid pointer use as undefined behavior —
the program may return a wrong value or corrupt memory. Carrot gives each of these a defined outcome. Checks are done at
runtime where they cannot be proven safe at compile time, and the compiler removes checks it can prove redundant.

### C

The C version reads past the end of `xs`; the result is undefined and could print anything or crash.

```c
int xs[3] = {1, 2, 3};
int i = 7;
printf("%d\n", xs[i]);
```

### Carrot

The Carrot version compiles, and when it runs the index check stops the program with a message naming the index and
length.

```carrot
fn main() {
    let xs = [1, 2, 3]
    let i: usize = 7
    println("{xs[i]}")
}
```

The defined outcomes are:

- An index past the end panics with the index and length.
- Signed integer overflow panics in a debug build and wraps in a release build. Use `wrapping_add`, `checked_add` (which
  returns an `Option`), or `saturating_add` when you need a particular rule.
- Division by zero panics.
- A string slice that falls inside a multi-byte UTF-8 character panics; `s.get(a, b)` returns an `Option` instead.
- A failed `unwrap()` panics; there is no silent sentinel like `-1` unless you write one.

## Build, modules, and tooling

C and C++ split declarations into headers and definitions into source files, then use CMake, Make, or another build
system to compile and link. Carrot has no headers and no separate declaration: a `.ct` file is a module, items are visible
across the package by default, and `use util.{helper}` imports a name from a sibling module. A package is a folder with
`carrot.toml` and `src/`, and a single file can be built or run directly.

| C / C++ | Carrot |
| --- | --- |
| `#include "x.h"`, header + source | one `.ct` file is a module; `use util.{helper}` imports names |
| `CMake`, `make` | `carrot build`, `carrot run`, `carrot test` |
| `-O2`, `-g` | `carrot build --release`, `carrot build -g`, profiles in `carrot.toml` |
| `gdb` / `lldb` | `carrot debug`, or attach gdb/lldb to a `-g` build |
| compiler flags per file | `carrot.toml` manifest, profiles, and `[link]` for system libraries |
| `extern` declarations in headers | `extern "C" { ... }` blocks in Carrot source |
| `va_list` / `printf` formats | `println("{name}: {count}")` interpolation checked by the compiler |
| `#define` constants | `const` declarations |
| `static_assert` | compile-time `if` and `const` evaluation |

Dependencies are paths or git repositories in `carrot.toml`, and the official packages (`use json`, `use http`, ...)
need no manifest entry. `carrot build` writes a native executable, `carrot test` runs top-level `test "name" { ... }`
blocks, and `carrot fmt` keeps one canonical style. See the [packages guide](/guide/packages-and-modules/) and the
[CLI reference](/reference/cli/).
