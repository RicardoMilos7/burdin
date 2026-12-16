---
title: Coming from Go
description: "A Carrot cheat sheet for Go users: structs, interfaces, errors, slices, and goroutines mapped side by side."
---

Go and Carrot share a taste for small structs, methods on types, explicit errors, and lightweight concurrency. You will
recognize the shape of most programs. The biggest differences are memory and absence: Carrot has no garbage collector
and no `nil` in ordinary code, every fallible operation returns a `Result` the compiler will not let you ignore, and
shared data has to be marked explicitly. This page walks through each idea with a short comparison and the rules behind
it.

## Printing and variables

Go declares variables with `:=` for a new inferred binding or `var` when you want an explicit type, and prints with the
`fmt` package. Carrot also has `let`, adds `mut` when a binding changes, and makes `println` a function in the prelude.
Both languages infer types, so you rarely write annotations inside a function body.

### Go

In Go, `count` starts as an `int` and `fmt.Println` takes any number of values separated by spaces. `name` is a string.

```go
package main

import "fmt"

func main() {
    name := "Carrot"
    var count int
    count++
    fmt.Println(name, count)
}
```

### Carrot

Carrot writes `let` for every binding and `let mut` when the value changes. String interpolation builds a single string
and type-checks each hole, and there are no `$`-style format verbs to get wrong.

```carrot
fn main() {
    let name = "Carrot"
    let mut count = 0
    count += 1
    println("{name} {count}")
}
```

Integers have explicit widths — `i32` is the default inferred integer, with `i64`, `u32`, `u8`, `usize`, and the rest
available when a width matters. There is no plain `int` type. Strings are `String` when owned and `str` for a read-only
view; a literal without `{...}` holes is a `str`. Positions and lengths use `usize`, so `list.len()` returns a `usize`.
`++` does not exist; write `count += 1`.

## Functions and multiple returns

Both languages write functions with `func`-style or `fn`-style declarations and support several return values. Go returns
a tuple-like pair and handles a `nil` error separately; Carrot returns a real tuple for ordinary multiple values, and
returns `Result<T, E>` when an operation can fail.

### Go

Here `divmod` returns two integers, and the caller destructures them with `q, r :=`.

```go
func divmod(a, b int) (int, int) {
    return a / b, a % b
}

func main() {
    q, r := divmod(17, 5)
    fmt.Println(q, r)
}
```

### Carrot

Carrot writes the tuple type as `(i32, i32)` and uses `let (q, r) = ...` to take it apart. Parameter and return types
are separated by `:`, and a function's last expression is its return value.

```carrot
fn divmod(a: i32, b: i32): (i32, i32) {
    (a / b, a % b)
}

fn main() {
    let (q, r) = divmod(17, 5)
    println("{q} {r}")
}
```

When a function can fail, prefer `Result<T, E>` over a second `error` return value. The caller then handles the failure
through `match` or passes it along with `?`, described under [Errors](#errors).

## Structs and methods

A Go struct groups fields, and methods are declared outside the type with a receiver parameter — `(s *Stack)` for a
pointer receiver or `(s Stack)` for a value receiver. Carrot puts fields in a `struct` and puts methods inside a block
named after the type. The receiver spelling changes from `*Stack` to `&mut self`, but the call site stays the same:
`p.push(1)` borrows the value according to the receiver.

### Go

`Push` mutates the stack through a pointer receiver; `Len` only reads it.

```go
type Stack struct {
    items []int
}

func (s *Stack) Push(v int) {
    s.items = append(s.items, v)
}

func (s *Stack) Len() int {
    return len(s.items)
}

func main() {
    s := &Stack{}
    s.Push(1)
    fmt.Println(s.Len())
}
```

### Carrot

Carrot has no zero-value construction, so a constructor is an associated function such as `Stack.new()`. Methods that
change a value take `&mut self` and require the caller's binding to be `mut`.

```carrot
struct Stack {
    items: List<i32>
}

Stack {
    fn new(): Stack {
        Stack { items: List<i32>.new() }
    }

    fn push(&mut self, v: i32) {
        self.items.push(v)
    }

    fn len(&self): usize {
        self.items.len()
    }
}

fn main() {
    let mut s = Stack.new()
    s.push(1)
    println("{s.len()}")
}
```

A value receiver becomes `&self`, a pointer receiver becomes `&mut self`, and a method that consumes the value uses a
bare `self`. The call site never writes `&` or `*`: the receiver in the method signature decides how the call borrows the
value.

## Slices, arrays, maps, and sets

Go's `[]T` is a growable slice header, `[N]T` is a fixed array, and `map[K]V` is a hash map. Carrot separates the
growable collection (`List<T>`), the fixed array (`[T; N]`), and the borrowed view (`[T]`) into distinct types, so the
length and ownership are never hidden in a header. `List` is created with `List<T>.new()`, and `push` replaces
`append`.

### Go

A Go map lookup returns `(value, ok)`, and modifying a slice requires assigning the result of `append` back.

```go
xs := []int{1, 2, 3}
xs = append(xs, 4)

m := map[string]int{"a": 1}
v, ok := m["a"]
if ok {
    fmt.Println(v)
}
```

### Carrot

Carrot's `List` grows in place through `push`, and a `Map` lookup borrows the key and returns an `Option` reference. The
compiler forces both cases of that `Option` to be handled.

```carrot
fn main() {
    let mut xs = List<i32>.new()
    xs.push(1)
    xs.push(2)
    xs.push(3)
    xs.push(4)

    let mut m = Map<String, i32>.new()
    m.insert(String.from("a"), 1)
    match m.get(&String.from("a")) {
        Option.Some(v) => println("{v}"),
        Option.None => println("missing"),
    }
}
```

| Go | Carrot | Notes |
| --- | --- | --- |
| `[]int` | `List<i32>` | Growable; `List<i32>.new()`. |
| `[]int` passed to a function | `[i32]` | A slice view; pass `list.as_slice()` or an array range `xs[0..3]`. |
| `[3]int` | `[i32; 3]` | The length is part of the type. |
| `map[string]int` | `Map<String, i32>` | Order is unspecified. |
| `len(xs)` | `xs.len()` | Returns `usize`. |
| `for i, v := range xs` | `for (i, v) in xs.iter().enumerate()` | `iter()` borrows the collection. |
| `for i := 0; i < n; i++` | `for i in 0..n` | No `++` or `--`. |
| `copy`, `append` | `push`, `clone`, `extend` | The collection owns its elements. |

A `for x in xs` loop borrows the list, so the list remains usable after the loop and cannot be changed during it. To move
the elements out instead, call `xs.into_iter()`, which consumes the list. Sets are `Set<T>` and double-ended queues are
`Deque<T>`; neither needs importing.

## Interfaces

Go interfaces are satisfied implicitly: any type with the right methods fits. Carrot keeps the interface declaration but
requires the type to state that it implements the interface, in a `Dog: Speaker` block. That adds one line per
type/interface pair and makes the relationship readable from the type's own file. Go's embedding has no direct
counterpart; use a field and delegation, or an interface.

### Go

`Dog` implements `Speaker` simply by declaring `Speak`. `announce` accepts any `Speaker`.

```go
type Speaker interface {
    Speak() string
}

type Dog struct{ name string }

func (d Dog) Speak() string { return d.name + " says woof" }

func announce(s Speaker) { fmt.Println(s.Speak()) }
```

### Carrot

In Carrot the interface is `interface Speaker`, the method is `speak(&self)`, and `Dog: Speaker { ... }` supplies the
implementation. A generic function can accept any type implementing the interface; use `any Speaker` when the concrete
type is only known at run time.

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

fn announce<T: Speaker>(s: &T) {
    println(s.speak())
}

fn main() {
    let d = Dog { name: String.from("rex") }
    announce(&d)
}
```

Unlike Go, interface satisfaction is explicit at the type site. That also means a type may implement two interfaces with
methods of the same name only when the signatures agree, and there are no method expressions or embedded interfaces.

## Errors

Go returns an `error` as an extra value and relies on the caller to check `if err != nil`; wrapping uses
`fmt.Errorf` with `%w`, and ignoring the check compiles. Carrot returns `Result<T, E>` as the whole return value. The
caller handles `Err` with `match`, or writes `?` to return it early; an `error enum` gives each failure a printable
message, and `from` on a variant performs the wrapping automatically.

### Go

The Go version checks the conversion error, wraps it with `%w`, and checks the error again in `main`.

```go
func port(text string) (int, error) {
    n, err := strconv.Atoi(text)
    if err != nil {
        return 0, fmt.Errorf("not a number: %w", err)
    }
    return n, nil
}

func main() {
    p, err := port("80")
    if err != nil {
        fmt.Println("error:", err)
        return
    }
    fmt.Println("port", p)
}
```

### Carrot

The Carrot version declares one `error enum` whose `Parse` variant converts a `ParseIntError` through `from`. The `?`
after `i32.parse(text)` replaces the `if err != nil` block.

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

An `error enum` is an enum whose variants carry a message; `{0}` or a named field inserts that variant's data, so
printing `e` writes `not a number: ...` or `missing key port`. `Result<T>` is shorthand for `Result<T, AnyError>`, which
accepts any error type and can carry context messages. `?` is available only inside a function returning `Result` or
`Option`, and `main` itself may return `Result<()>`. For bugs that should stop the program immediately, use `panic(msg)`;
there is no `recover`.

## Defer and cleanup

Go's `defer` schedules a call for when the enclosing function returns, and is commonly used for `Close` or unlocking.
Carrot has no `defer`. Cleanup belongs to the type: implement `Drop` with a `drop(&mut self)` method, and the compiler
inserts the call when the value leaves its scope. A block `{ ... }` creates a smaller scope when one resource should be
released sooner than the end of the function.

### Go

The deferred `Close` runs when the surrounding function returns, even on an early return.

```go
f, err := os.Open("data.txt")
if err != nil {
    return err
}
defer f.Close()
```

### Carrot

Here `Logger` prints its message when it goes out of scope at the end of `main`.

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
    println("using {log.name}")
}
```

`Drop` runs in reverse order of declaration, so the last value created is cleaned up first. Standard library handles
such as files implement `Drop`. If a value is moved, its new owner is responsible for dropping it — the old name can no
longer be used.

## Goroutines and channels

A goroutine is a function started by `go f()`, and channels move values between goroutines. In Carrot the unit of work is
a *task*: `task.spawn(|| ...)` runs a closure on a pool of worker threads and returns a `JoinHandle`, whose `join()`
waits for the closure's result. Channels are `Channel<T>.unbounded()` (never blocks a sender) or `bounded(n)` (applies
backpressure). Clones of a channel are handles for more senders.

### Go

The goroutine sends into an unbuffered channel, and the caller receives once from it.

```go
ch := make(chan int)
go func() {
    ch <- 6 * 7
}()
fmt.Println(<-ch)
```

### Carrot

The task closure moves `out` (a cloned channel handle) and sends the answer; `results.recv()` takes it back, and `join()`
waits for the task to finish.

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

A task's closure takes its variables by move, because the task may outlive the function that started it; a borrowed
value cannot be moved into a task. Share read-only or locked state through `Shared<T>`, `Mutex<T>`, `RwLock<T>`, or
`atomic` values. `Mutex::lock(|v| ...)` runs a closure while the lock is held rather than returning a guard. For blocking
work that would occupy a worker for a long time, `thread.spawn` starts a dedicated OS thread and returns a thread handle.
Cancellation, timers, and scopes are available through the concurrency utilities; see the
[concurrency guide](/guide/concurrency/).

## Memory without a collector

Go moves escaping values to the heap and lets the garbage collector reclaim them. Carrot decides at compile time where
each value lives and when it is freed:

- A value lives in the variable or temporary that owns it and is freed when that scope ends.
- Assigning or passing a non-`Copy` value moves it; the old name cannot be used. Call `.clone()` when both names need a
  value.
- Borrowing uses `&T` for shared reads and `&mut T` for mutation; the call site writes `&x` or `&mut x`. A borrow cannot
  outlive its owner, and a value cannot be moved or mutated while borrowed.
- Views `str` and `[T]` are borrowed without an `&`. They cannot be stored in structs, enums, or collections, and a
  function can return a view only from its one borrowed input.
- `Heap<T>` stores an owned value on the heap; `Shared<T>` provides reference-counted sharing for values that outlive a
  scope. Collections (`List`, `Map`, `Set`) own and allocate their contents.
- Cleanup belongs to the type: implement `Drop`, and the destructor runs at scope exit.

Because the checker works one function body at a time from signatures alone, there are no lifetime annotations to learn.
The [ownership guide](/guide/ownership/) has the full rule set.

## Modules and tooling

Go groups files into packages by directory and uses capitalization to export identifiers. Carrot has one module per
`.ct` file named by its path under `src/`, items are public across the package by default, and `priv` hides an item from
other packages. Neither language needs header files; Carrot goes further and has no separate interface-only files or
build tags — conditional compilation uses compile-time `if` on `target.os` or `target.arch`.

| Go | Carrot |
| --- | --- |
| package per directory, `import "app/util"` | module per file; `use util.{helper}` |
| exported by capital letter | public by default; `priv` hides from other packages |
| `go build`, `go run`, `go test` | `carrot build`, `carrot run`, `carrot test` |
| `go.mod` | `carrot.toml` and `carrot.lock` |
| `gofmt` | `carrot fmt` |
| `go vet` | `carrot lint` |
| `fmt.Println` | `println` |
| `os.Exit(1)` | `process.exit(1)` |
| `os.Args` | `env.args()` |
| `defer` | `Drop` impl or a scope block |
| `go test` | `carrot test` with `test "name" { ... }` blocks |

Carrot's official packages need no manifest entry: `use json` or `use http` loads a package that ships with the
compiler. Path and git dependencies are declared under `[dependencies]` in `carrot.toml`. `carrot new app` creates a
package, `carrot fmt` formats in one canonical style, and `carrot doc` generates API docs from doc comments. See the
[packages guide](/guide/packages-and-modules/) and the [quickstart](/getting-started/quickstart/).
