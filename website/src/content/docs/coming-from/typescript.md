---
title: Coming from TypeScript
description: "A Carrot cheat sheet for TypeScript and JavaScript users: types, objects, optional values, errors, and async work mapped side by side."
---

TypeScript adds static types to JavaScript; Carrot goes further by compiling to native code and checking memory and
errors ahead of time. Familiar parts stay: `let`, closures, interpolation, `interface`, and `map`/`filter` chains.
Several runtime concepts become explicit types: `undefined`, exceptions, promises, and object mutability. Each section
below explains the idea first, then shows the TypeScript and Carrot versions next to each other.

## Printing and variables

JavaScript and TypeScript declare bindings with `let` and `const`; `const` freezes the binding, not the object it points
to. Carrot also uses `let`, with `let mut` marking the only bindings that may change. Both infer types from the initial
value, and TypeScript puts the annotation after the name (`name: string`), as Carrot does. Logging uses `console.log`
in JavaScript and `println` in Carrot, with `{...}` holes for interpolation.

### TypeScript

In TypeScript `let name: string` needs an explicit annotation here, and the template literal builds the output string.

```ts
let name: string = "Carrot";
let count = 0;
count += 1;
console.log(`${name}: ${count}`);
```

### Carrot

In Carrot `let name: String = String.from("Carrot")` makes an owned string; `count` is inferred as `i32` and needs
`mut` because it is incremented. `println` prints the interpolated string.

```carrot
fn main() {
    let name: String = String.from("Carrot")
    let mut count = 0
    count += 1
    println("{name}: {count}")
}
```

There is no implicit `any` and no runtime coercion: `"1" + 1` does not silently produce `"11"`. Integer literals default
to `i32` and decimal literals to `f64`; write another type such as `let port: u16 = 8080` when a width matters. A
`const` becomes `const NAME: T = value` for compile-time constants.

## Functions and closures

TypeScript functions declare parameter and return types and infer the return type if omitted. Carrot functions declare
both, using `:` before the return type instead of `: number` after the parameter list. Arrow functions become closures
with `|...|`, and unlike TypeScript, Carrot requires a type annotation on every closure parameter. The final expression in
a block is the return value in both languages.

### TypeScript

The TypeScript `add` returns `number`; `double` is an arrow function whose parameter type is inferred from the annotation.

```ts
function add(a: number, b: number): number {
  return a + b;
}

const double = (x: number) => x * 2;
console.log(add(2, 3), double(4));
```

### Carrot

The Carrot `add` returns `i32`, and `double` is written `|x: i32| x * 2`.

```carrot
fn add(a: i32, b: i32): i32 {
    a + b
}

fn main() {
    let double = |x: i32| x * 2
    println("{add(2, 3)} {double(4)}")
}
```

A closure with a multi-statement body uses braces and may state its return type after the parameter list, as in
`|x: i32|: i32 { ... }`. A function type is written `Fn(i32): i32`, so closures can be stored in variables, passed to
other functions, and returned. A block's last expression is its value, so `return` is only needed for an early exit.
Named and default arguments are supported; see the functions guide.

## Strings and interpolation

JavaScript strings are UTF-16 and mutable through methods that return new strings; template literals use backticks and
`${...}`. Carrot strings are UTF-8: `String` owns and grows its characters, while `str` is a read-only view. Template
literals become ordinary double-quoted strings with `{...}` holes, and every hole is type-checked by the compiler.
Write `{{` and `}}` for literal braces.

### TypeScript

The backtick template literal interpolates `name` with `${...}` and `toUpperCase()` returns a new string.

```ts
const name = "Carrot";
const greeting = `hello, ${name}!`;
console.log(greeting.toUpperCase());
```

### Carrot

Carrot needs no prefix: the `{name}` hole marks interpolation, and `to_uppercase()` returns an owned `String`.

```carrot
fn main() {
    let name = "Carrot"
    let greeting = "hello, {name}!"
    println(greeting.to_uppercase())
}
```

A literal with at least one hole is a `String`; one without holes is a `str`. `String.from(text)` creates an owned copy
of a view, `s.as_str()` borrows a `String` back as a `str`, and `String + str` joins without consuming either side.
Format specifiers go inside the hole after a colon, as in `"{price:.2}"` or `"{n:>6}"`. Methods such as `split`,
`trim`, `starts_with`, and `contains` accept `str` views, so a `String` can be passed without an `&` or copy.

## Objects and methods

A JavaScript object is a dynamic bag of properties; a TypeScript class adds fields, a constructor, and methods with
`this`. Carrot replaces dynamic objects with `struct` declarations: the fields are fixed at compile time, and methods
live in a block named after the type. `new` and constructors become an associated function such as `Counter.new()`.
`this` becomes a receiver: `&self` to read, `&mut self` to change, or `self` to consume. The caller does not pass `this`.

### TypeScript

The TypeScript class initializes `hits` at field declaration, has an `add` method, and is constructed with `new`.

```ts
class Counter {
  hits = 0;

  add(n: number) {
    this.hits += n;
  }
}

const c = new Counter();
c.add(3);
console.log(c.hits);
```

### Carrot

The Carrot `Counter` struct declares its field, `new()` builds the initial value, and `add` takes `&mut self` so the
binding `c` must be `mut`.

```carrot
struct Counter {
    hits: i32
}

Counter {
    fn new(): Counter {
        Counter { hits: 0 }
    }

    fn add(&mut self, n: i32) {
        self.hits += n
    }
}

fn main() {
    let mut c = Counter.new()
    c.add(3)
    println("{c.hits}")
}
```

There is no prototype chain or dynamic property addition: every field must be declared and every field access is
checked. Fields are public by default; `priv` hides items from other packages. Structs are values: assigning one moves
its fields (or copies them if the type derives `Copy`), so two names never point at the same mutable object unless you
opt in with `Shared<T>`.

## Interfaces and type unions

TypeScript interfaces describe a structural shape, and any object with matching members satisfies the interface. Carrot
interfaces are nominal: an interface declares method signatures, and a type must state its implementation in a
`Circle: Shape { ... }` block containing the method bodies. That extra block makes implementations discoverable from
the type's file. A TypeScript union of variants with a discriminant maps to a Carrot `enum` and a `match` that must
cover every variant.

### TypeScript

A class `implements Shape` and a function taking the interface; the interface is satisfied structurally.

```ts
interface Shape {
  area(): number;
}

class Circle implements Shape {
  constructor(private r: number) {}
  area() { return 3.14 * this.r * this.r; }
}

function report(s: Shape) {
  console.log(s.area());
}
```

### Carrot

The Carrot interface has a method with an explicit receiver, the `Circle: Shape` block holds the implementation, and
`report<T: Shape>` is a generic function accepting any implementation.

```carrot
interface Shape {
    fn area(&self): f64
}

struct Circle {
    r: f64
}

Circle: Shape {
    fn area(&self): f64 {
        3.14 * self.r * self.r
    }
}

fn report<T: Shape>(s: &T) {
    println("{s.area()}")
}

fn main() {
    let c = Circle { r: 2.0 }
    report(&c)
}
```

For runtime polymorphism, use `any Shape` as the type of a value whose concrete type is only known at run time; this is
the safe counterpart of an interface-typed variable. There is no `unknown`/type assertion: a value must be matched
against concrete types or converted explicitly, and there is no `instanceof` operator built on hidden class metadata.

## Optional values and null

TypeScript tracks `undefined` and `null` with union types such as `number | undefined`, and shortens checks with `??`
and optional chaining `?.`. Even so, non-null assertions and loose casts can bypass the check. Carrot has no `null` or
`undefined` in ordinary code: a value that may be missing is `Option<T>`, either `Option.Some(v)` or `Option.None`.
`match` forces both cases, and `orelse` is the direct counterpart of `??`, supplying a fallback value. `unwrap()`
panics on `Option.None` when absence is a bug.

### TypeScript

The return type says the function may produce `undefined`, and `??` chooses the fallback.

```ts
function findEven(xs: number[]): number | undefined {
  for (const x of xs) {
    if (x % 2 === 0) return x;
  }
  return undefined;
}

const n = findEven([1, 3, 4]) ?? -1;
console.log(n);
```

### Carrot

The Carrot function returns `Option<i32>`, `orelse` gives the fallback, and `match` handles both cases explicitly.

```carrot
fn find_even(xs: [i32]): Option<i32> {
    for x in xs {
        if x % 2 == 0 {
            return Option.Some(x)
        }
    }
    Option.None
}

fn main() {
    let xs = [1, 3, 4]
    let n = find_even(xs[0..3]) orelse -1
    println("{n}")
    match find_even(xs[0..3]) {
        Option.Some(v) => println("found {v}"),
        Option.None => println("missing"),
    }
}
```

Optional chaining `a?.b` becomes a `match` on `a` (or a helper method) because there is no special `?.` operator.
`is_some()` and `is_none()` ask without taking the value, and `unwrap_or_default()` supplies the type's default. Since
`Option` is a normal enum, it can be stored in a struct, passed across tasks, or nested.

## Errors

JavaScript throws values and catches them with `try`/`catch`; a thrown value can be anything and is not visible in the
function's signature. Carrot has no exceptions. A fallible function returns `Result<T, E>`, with `Result.Ok(v)` or
`Result.Err(e)`. The caller handles it with `match` or forwards it with `?`. An `error enum` gives each failure variant a
printable message, and `from` converts a lower-level error into your error type when `?` crosses the boundary.

### TypeScript

The TypeScript function throws an `Error` for invalid input, and the caller wraps the call in `try`/`catch`.

```ts
function parsePort(text: string): number {
  const n = Number.parseInt(text, 10);
  if (Number.isNaN(n) || n <= 0) {
    throw new Error(`bad port: ${text}`);
  }
  return n;
}

try {
  console.log(parsePort("80"));
} catch (e) {
  console.error(e);
}
```

### Carrot

The Carrot version declares `PortError` with a `Bad` variant and a `Parse` variant that converts `ParseIntError`. `?`
returns early on a parse failure.

```carrot
error enum PortError {
    Bad(String) "bad port: {0}"
    Parse(ParseIntError) from "not a number: {0}"
}

fn parse_port(text: str): Result<i32, PortError> {
    let n = i32.parse(text)?
    if n <= 0 {
        return Result.Err(PortError.Bad(String.from(text)))
    }
    Result.Ok(n)
}

fn main() {
    match parse_port("80") {
        Result.Ok(port) => println("port {port}"),
        Result.Err(e) => println("error: {e}"),
    }
}
```

Printing an error value writes its message: here `bad port: abc` or `not a number: abc`. `Result<T>` means
`Result<T, AnyError>`, which accepts any error type and lets `context("...")` add a message as it propagates. `?` is
allowed only inside a function returning `Result` or `Option`; `main` can return `Result<()>`. Use `panic(msg)` for
unrecoverable bugs; cleanup that JavaScript would put in `finally` belongs in a `Drop` implementation.

## Arrays, maps, and iteration

TypeScript arrays are growable, `Map<K, V>` is a hash map, and `filter`/`map`/`reduce` create pipelines on arrays. Carrot
has fixed arrays `[T; N]` (with the length in the type) and slices `[T]` (a borrowed view), plus `List<T>` for growable
sequences, `Map<K, V>`, and `Set<T>`. `List<T>.new()` creates an empty list and `push` adds elements. Iterator adapters
are lazy: `filter` and `map` build a chain that does no work until a consumer such as `collect()`, `to_list()`, `fold()`,
or `sum()` runs.

### TypeScript

The TypeScript array literal is dynamically sized, and `filter`/`map` build eager intermediate arrays.

```ts
const xs = [1, 2, 3, 4];
const doubled = xs.filter((x) => x % 2 === 0).map((x) => x * 2);

const ages = new Map<string, number>();
ages.set("ana", 31);
console.log(ages.get("ana"));
```

### Carrot

Carrot binds the array first so its iterator does not outlive a temporary. `filter` receives a reference (`&i32`), so
the predicate dereferences it with `*x`; the type annotation on `doubled` tells `collect` which collection to build.

```carrot
fn main() {
    let xs = [1, 2, 3, 4]
    let doubled: List<i32> = xs
        .iter()
        .filter(|x: &i32|: bool { *x % 2 == 0 })
        .map(|x: i32|: i32 { x * 2 })
        .collect()
    println("{doubled:?}")

    let mut ages = Map<String, i32>.new()
    ages.insert(String.from("ana"), 31)
    match ages.get(&String.from("ana")) {
        Option.Some(age) => println("{age}"),
        Option.None => println("missing"),
    }
}
```

| TypeScript | Carrot | Notes |
| --- | --- | --- |
| `xs: number[]` | `List<i32>` or `[i32; N]` / `[i32]` | Growable list, fixed array, or slice view. |
| `xs.push(x)` | `xs.push(x)` | On a `mut List`. |
| `xs.filter(p)` | `xs.iter().filter(p)` | Receives `&T`; dereference with `*`. |
| `xs.map(f)` | `xs.iter().map(f)` | Receives `T` for copyable values. |
| `xs.reduce(f, seed)` | `xs.iter().fold(seed, f)` | |
| `new Map<K, V>()` | `Map<K, V>.new()` | Lookup returns `Option<&V>`; iterate by sorting keys for stable output. |
| `new Set<T>()` | `Set<T>.new()` | |
| `for (const x of xs)` | `for x in xs` | A loop borrows the collection. |

A `for x in xs` loop borrows the collection so it stays usable afterwards; `for x in xs.into_iter()` consumes the
collection and yields owned values. Closures annotate all parameter types, so longer chains spell out `|x: &i32|` and
`|x: i32|`. Strings are UTF-8, so indexes are not UTF-16 code units; use `.chars()` to iterate characters.

## Async work

JavaScript runs on an event loop and represents future values with `Promise`, written with `async` and `await`.
Carrot has no `async`/`await` and no event loop runtime. Concurrency uses *tasks*: `task.spawn(|| ...)` runs a closure on
a worker pool and returns a `JoinHandle`, whose `join()` waits for and returns the closure's result. Tasks communicate
with channels (`Channel<T>.unbounded()` or `bounded(n)`), and shared state uses `Mutex<T>`, `RwLock<T>`, atomics, or
`Shared<T>`. For blocking calls such as file I/O, `thread.spawn` starts a dedicated OS thread.

### TypeScript

The `async` function returns a promise, and `await` suspends until the value is ready.

```ts
async function fetchAnswer(): Promise<number> {
  return 6 * 7;
}

const answer = await fetchAnswer();
console.log(answer);
```

### Carrot

The Carrot version clones the channel for the task, sends the result, receives it, and joins the handle.

```carrot
fn main() {
    let results = Channel<i32>.unbounded()
    let out = results.clone()
    let h = task.spawn(|| {
        let _sent = out.send(6 * 7)
    })
    println("answer {results.recv().unwrap()}")
    h.join()
}
```

A task closure takes its captured variables by move, so a borrowed value cannot be moved into a task; clone or share
what the task needs. `results.recv()` waits for the next value, and `join()` waits for the task itself. Error handling in
tasks uses the same `Result` and `?` rules as synchronous code rather than rejected promises. Cancellation, timers, and
scoped task groups are available through the concurrency utilities; see the [concurrency guide](/guide/concurrency/).

## Modules, packages, and tooling

TypeScript and JavaScript split code across files with `import`/`export`, and npm manages packages through
`package.json`. In Carrot every `.ct` file under `src/` is a module named by its path; there is no `export` keyword
because items are public across the package by default, and `priv` hides an item from other packages. `use util.{helper}`
imports a name, and `use util as u` gives a module an alias. A package is a folder with `carrot.toml` and `src/`.

| TypeScript / JavaScript | Carrot |
| --- | --- |
| `import { helper } from "./util"` | `use util.{helper}` |
| `export function f` | every item is public by default; `priv` hides it from other packages |
| `package.json`, `npm install` | `carrot.toml`, `carrot.lock`; path and git dependencies |
| third-party npm package | official packages (`use json`, `use http`) ship with the compiler |
| `tsc`, `node dist/main.js` | `carrot check`, `carrot build`, `carrot run` |
| `vitest` / `jest` | `carrot test` with `test "name" { ... }` blocks |
| `prettier`, `eslint` | `carrot fmt`, `carrot lint` |
| `console.log` | `println` |

A test is a top-level block:

```carrot
fn add(a: i32, b: i32): i32 {
    a + b
}

test "adds numbers" {
    assert_eq(add(2, 3), 5)?
}

fn main() {
    println("{add(2, 3)}")
}
```

Carrot compiles to a native executable with no runtime interpreter or garbage collector. A package can be run with
`carrot run .` or built with `carrot build --release`; `carrot doc` generates API documentation from doc comments. See
the [packages guide](/guide/packages-and-modules/) and the [testing guide](/guide/testing/).
