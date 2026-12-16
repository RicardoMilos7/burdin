---
title: Coming from C#
description: "A Carrot cheat sheet for C# users: classes, properties, LINQ, nullable values, exceptions, and async mapped side by side."
---

C# and Carrot both favor objects, interfaces, generics, and collection pipelines. Carrot removes the managed runtime and
garbage collector, makes mutability and absence explicit in types, and turns exceptions into returned `Result` values.
Something familiar remains in every corner — `struct` with methods, `interface` implementations, generic functions, and
iterator chains — but the rules about ownership and failure are checked by the compiler. This page explains each idea
and shows the two languages side by side.

## Printing and variables

C# programs live inside a class or top-level statements, declare variables with an explicit type or `var`, and print
with `Console.WriteLine`. Carrot programs have a top-level `fn main`, use `let` with inference (or an explicit type
after `:`), and print with `println`. C# lets any local be reassigned; Carrot requires `let mut` before a binding changes.
Both languages support string interpolation, though Carrot uses `{...}` inside any string literal instead of a `$` prefix.

### C#

The C# program uses a `Program` class, `var`, and an interpolated string.

```csharp
using System;

class Program {
    static void Main() {
        string name = "Carrot";
        var count = 0;
        count += 1;
        Console.WriteLine($"{name}: {count}");
    }
}
```

### Carrot

Carrot has no class wrapper or `using` preamble for the prelude. `count` is `mut` because it changes, and the
interpolation is checked by the compiler.

```carrot
fn main() {
    let name = String.from("Carrot")
    let mut count = 0
    count += 1
    println("{name}: {count}")
}
```

`var` becomes plain `let`, with the type inferred from the initializer (`i32` for integers, `f64` for decimals). Write
`let count: i64 = 0` when a specific width matters, or `const MAX: i32 = 10` for a compile-time constant. There are no
implicit numeric conversions; `as` converts explicitly, and `T.try_from(value)` returns a `Result` for conversions that
can fail.

## Classes, fields, and methods

A C# class holds fields, properties, constructors, and methods. Carrot uses a `struct` for the data and a separate block
named after the type for methods; constructors become associated functions such as `Account.new`. Properties disappear:
fields are public by default (use `priv` to hide an item from other packages), and a computed value is an `&self`
method. Mutation is explicit through `&mut self` and requires a `mut` caller binding. There is no inheritance, `virtual`,
`abstract`, or `partial`; compose structs or program against interfaces.

### C#

The C# class has an auto-property for `Owner`, a private setter for `Balance`, and methods.

```csharp
class Account {
    public string Owner { get; }
    public int Balance { get; private set; }

    public Account(string owner) {
        Owner = owner;
        Balance = 0;
    }

    public void Deposit(int amount) {
        Balance += amount;
    }
}
```

### Carrot

The Carrot `Account` declares plain fields, a `new` function, a mutating `deposit`, and a reading `report`.

```carrot
struct Account {
    owner: String
    balance: i32
}

Account {
    fn new(owner: String): Account {
        Account { owner, balance: 0 }
    }

    fn deposit(&mut self, amount: i32) {
        self.balance += amount
    }

    fn report(&self): String {
        "{self.owner}: {self.balance}"
    }
}

fn main() {
    let mut a = Account.new(String.from("ana"))
    a.deposit(50)
    println(a.report())
}
```

A method taking a bare `self` consumes the value, so the caller cannot use it afterwards unless the type derives `Copy`.
Structs are value types in both languages, but Carrot has no hidden heap allocation behind a class reference: a struct
value lives inline in its owner, and `Heap<T>` or `Shared<T>` opts into heap allocation explicitly. `static` classes
become modules (files) with free functions or associated functions on a type.

## Interfaces and generics

C# interfaces are named `I...` by convention and a class lists them in its declaration; generic constraints use
`where T : ISpeaker`. Carrot interfaces drop the `I` prefix, and a type implements one in a separate `Dog: Speaker { ... }`
block. Generic bounds use `<T: Speaker>`. A runtime-polymorphic value uses `any Speaker`, which is the safe equivalent of
an interface-typed reference. Default interface methods do not exist; use a generic free function over the interface.

### C#

`Dog` implements `ISpeaker`, and `Announce` accepts the interface type.

```csharp
interface ISpeaker {
    string Speak();
}

class Dog : ISpeaker {
    public string Name { get; set; } = "";
    public string Speak() => $"{Name} says woof";
}

void Announce(ISpeaker s) => Console.WriteLine(s.Speak());
```

### Carrot

The Carrot interface declares a method with `&self`, and the `Dog: Speaker` block provides the body.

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

A generic function borrows `&T` when it only reads; a generic value that takes ownership uses `T` by value. `List<any
Speaker>` holds different implementations together. There are no `where` clauses on separate lines; bounds go directly on
the type parameter, as in `fn announce<T: Speaker + Display>(...)`.

## Strings and interpolation

C# strings are immutable UTF-16 objects, with verbatim `@"..."` and raw string forms, and interpolation is marked by
`$` before the literal. Carrot strings are UTF-8: `String` owns and grows its characters, while `str` is a read-only
view. Any string literal containing `{...}` holes is an owned `String`; one without holes is a `str`. There is no `$`
prefix, and the compiler type-checks every hole. Write `{{` and `}}` for literal braces.

### C#

The `$` prefix enables interpolation, and `ToUpper()` returns a new string.

```csharp
string name = "Carrot";
int count = 3;
string message = $"{name} has {count} items";
Console.WriteLine(message.ToUpper());
```

### Carrot

The Carrot literal needs no prefix, and `to_uppercase()` returns an owned `String`.

```carrot
fn main() {
    let name = "Carrot"
    let count = 3
    let message = "{name} has {count} items"
    println(message.to_uppercase())
}
```

`String.from(text)` creates an owned copy of a `str`, `s.as_str()` views an owned string as `str`, and `push_str`/`push`
grow a `String` in place. `String + str` joins two values into a new `String` without consuming either operand. Format
specifiers are written after a colon inside the hole: `{price:.2}` for two decimals, `{n:>6}`, `{n:<6}`, or `{n:^6}`
for right, left, or center alignment, and `{n:06}` for zero padding. A string slice that falls inside a multi-byte
character panics; `s.get(a, b)` returns an `Option` instead.

## Collections and LINQ

C# uses `List<T>`, `Dictionary<K, V>`, and `HashSet<T>`, and LINQ extension methods `Where`, `Select`, `Aggregate`, and
`ToList` for pipelines. Carrot has `List<T>`, `Map<K, V>`, `Set<T>`, and `Deque<T>` in the prelude. LINQ operators map
to iterator adapters: `Where` is `filter`, `Select` is `map`, `Aggregate` is `fold`, and `ToList` is `collect` (or
`to_list`). Chains are lazy — nothing runs until a consumer such as `collect`, `fold`, or `sum` is reached. One sign
difference: Carrot's `filter` receives a reference (`&i32`), so dereference with `*x`, and closures must annotate their
parameter types.

### C#

The C# version builds a `List<int>`, filters and maps with lambdas, and calls `ToList`.

```csharp
using System.Collections.Generic;
using System.Linq;

var xs = new List<int> { 1, 2, 3, 4 };
var doubled = xs.Where(x => x % 2 == 0).Select(x => x * 2).ToList();
Console.WriteLine(string.Join(",", doubled));
```

### Carrot

The Carrot version binds the array first, then chains `iter`, `filter`, `map`, and `collect` into a `List<i32>`.

```carrot
fn main() {
    let xs = [1, 2, 3, 4]
    let doubled: List<i32> = xs
        .iter()
        .filter(|x: &i32|: bool { *x % 2 == 0 })
        .map(|x: i32|: i32 { x * 2 })
        .collect()
    println("{doubled:?}")
}
```

| C# | Carrot | Notes |
| --- | --- | --- |
| `List<T>` | `List<T>` | `List<T>.new()`, `push`, `pop`, `insert`, `remove`, `len`. |
| `Dictionary<K, V>` | `Map<K, V>` | Unordered; lookup returns `Option<&V>`. |
| `HashSet<T>` | `Set<T>` | |
| `Queue<T>` / `Stack<T>` | `Deque<T>` | Double-ended: `push_front`, `push_back`, `pop_front`, `pop_back`. |
| `T[]` | `[T; N]` or `[T]` | Fixed array or borrowed slice view. |
| `xs.Where(p)` | `xs.iter().filter(p)` | Lazy; predicate gets `&T`. |
| `xs.Select(f)` | `xs.iter().map(f)` | Lazy; copyable items arrive by value. |
| `xs.Aggregate(seed, f)` | `xs.iter().fold(seed, f)` | |
| `xs.ToList()` | `.collect()` or `.to_list()` | The target type comes from an annotation. |

A `for x in xs` loop borrows the collection so it stays usable after the loop; changing the collection inside the loop
is rejected. `for x in xs.into_iter()` consumes the collection and yields owned values. `Map` iteration order is
unspecified; sort the keys into a `List` if you need deterministic output. `"{value:?}"` is the debug print format, not
a nullable marker.

## Null, nullable reference types, and Option

C# has nullable value types (`int?`), nullable reference type annotations (`string?`), and `??` for a fallback, but
`null` still exists at run time and checks are advisory. Carrot has no `null` in ordinary code. A value that may be
missing has type `Option<T>` — `Option.Some(v)` or `Option.None` — so absence is part of the function's return type and
`match` forces both cases to be handled. `orelse` is the equivalent of `??`, and `unwrap()` panics on `None` when absence
is a bug. `?.` chains become a `match` or an explicit helper.

### C#

`FindName` returns `string?`, and `??` supplies the fallback.

```csharp
string? FindName(int id) {
    return id == 1 ? "ana" : null;
}

string name = FindName(2) ?? "guest";
Console.WriteLine(name);
```

### Carrot

`find_name` returns `Option<String>`; `orelse` supplies the default and `match` prints both possibilities.

```carrot
fn find_name(id: i32): Option<String> {
    if id == 1 {
        return Option.Some(String.from("ana"))
    }
    Option.None
}

fn main() {
    let name = find_name(2) orelse String.from("guest")
    println(name)
    match find_name(1) {
        Option.Some(v) => println("found {v}"),
        Option.None => println("missing"),
    }
}
```

Function results that may return nothing use `?` to return `Option.None` early (inside a function returning `Option`).
`is_some()` and `is_none()` test without extracting; `unwrap_or_default()` supplies a default value; `unwrap_or(fallback)`
takes an explicit one. There is no `!` null-forgiving operator and no `NullReferenceException`.

## Exceptions and errors

C# uses exceptions for failures, with `try`/`catch`/`finally`, and methods such as `TryParse` for expected failures.
Carrot has no exceptions. A function that can fail returns `Result<T, E>`, with `Result.Ok(v)` for success and
`Result.Err(e)` for failure. The caller handles it with `match` or propagates it with `?`. An `error enum` gives each
variant a printable message, like a typed exception, and `from` lets `?` convert a callee's error automatically. A C#
record hierarchy of exception types becomes one enum with message-carrying variants; cleanup in `finally` becomes `Drop`.

### C#

The C# version throws an `ArgumentException` for invalid input and catches it in `main`.

```csharp
int ParsePort(string text) {
    if (!int.TryParse(text, out int n) || n <= 0) {
        throw new ArgumentException($"bad port: {text}");
    }
    return n;
}

try {
    Console.WriteLine(ParsePort("80"));
} catch (ArgumentException e) {
    Console.WriteLine($"error: {e.Message}");
}
```

### Carrot

The Carrot `parse_port` returns `Result<i32, PortError>`, `?` converts the `ParseIntError` through `from`, and `main`
matches both outcomes.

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

Printing an error value prints its message, so `println("{e}")` writes `bad port: -1` or `not a number: abc`.
`Result<T>` means `Result<T, AnyError>`, which catches any error type while keeping it in the type; `.context("...")`
adds text as it bubbles up. `?` works only in functions returning `Result` or `Option`, and `main` may return
`Result<()>`. Use `panic(msg)` for unrecoverable bugs; cleanup runs in `Drop`, which the compiler calls at scope exit.

## Enums and pattern matching

C# enums are sets of named constants, while records and sealed type hierarchies with `switch` expressions model
data-carrying variants. Carrot's `enum` merges the two: each variant can carry no data, a tuple of values, or named
fields, and `match` must cover every variant. Adding a new variant causes a compile error at each match that needs
updating, just as a C# `switch` expression reports non-exhaustive cases. Structs in Carrot are value types by default,
matching C# `struct`/`record struct` rather than `class`/`record`.

### C#

The C# record hierarchy has two shapes and a `switch` expression with a default arm.

```csharp
abstract record Shape;
record Circle(double R) : Shape;
record Rect(double W, double H) : Shape;

double Area(Shape s) => s switch {
    Circle c => 3.14 * c.R * c.R,
    Rect r => r.W * r.H,
    _ => 0.0,
};
```

### Carrot

The Carrot `Shape` enum declares all variants in one place, and `match` binds the fields of each.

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

Variants are named through the enum (`Shape.Circle`), and patterns can match literals, tuples, bindings, and `if`
guards. `Option` and `Result` are ordinary enums, so `match` works on them the same way. Generic enums accept type
parameters, and recursive enums put the recursive field behind `Heap<T>`. A C# type test `is Circle c` becomes a match
arm; there is no inheritance-based casting.

## Async and tasks

C# uses `async`/`await` and `Task<T>` with the thread pool, and `Channel<T>` from `System.Threading.Channels` for
pipelining. Carrot has no `async`/`await` state machine. Concurrency is explicit: `task.spawn(|| ...)` runs a closure on
a pool of worker threads and returns a `JoinHandle`, whose `join()` waits for the result. `Channel<T>.unbounded()` never
blocks a sender, while `bounded(n)` applies backpressure. Shared state uses `Mutex<T>` (whose `lock(|v| ...)` runs a
closure under the lock), `RwLock<T>`, atomics, or `Shared<T>`. For blocking calls, `thread.spawn` starts a dedicated OS
thread.

### C#

The C# method delays, computes a value, and returns it asynchronously; the caller awaits it.

```csharp
async Task<int> ComputeAsync() {
    await Task.Delay(10);
    return 6 * 7;
}

int answer = await ComputeAsync();
Console.WriteLine(answer);
```

### Carrot

The Carrot version clones a channel for the task, sends a value, receives it, and joins the handle.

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

A task's closure takes captured variables by move, because the task can outlive its caller; a borrowed value cannot be
moved into a task. `join()` waits for completion and returns the closure's value. Errors inside tasks use ordinary
`Result` values rather than faulted tasks. Cancellation tokens, timers, and scoped groups are provided by the concurrency
utilities; see the [concurrency guide](/guide/concurrency/).

## Modules, packages, and tooling

C# organizes code with `namespace` and `using` statements, assembles code into projects (`.csproj`), and pulls packages
from NuGet. Carrot has no namespaces or project files per library: each `.ct` file under `src/` is a module named by its
path, `use util.{helper}` imports names, items are public across the package by default, and `priv` hides an item from
other packages. A package is a folder with `carrot.toml` and `src/`; official packages (`json`, `http`, `regex`, ...)
ship with the compiler and need no manifest entry.

| C# / .NET | Carrot | Notes |
| --- | --- | --- |
| `namespace` + `using` | each `.ct` file is a module; `use util.{helper}` | No `using static`; prelude is always available. |
| `public` / `private` modifiers | public by default; `priv` hides from other packages | No `internal`/`protected`. |
| `.csproj`, `dotnet add package` | `carrot.toml`, `carrot.lock`, path/git dependencies | |
| NuGet package | official packages ship with the compiler | `use json`, `use http`, ... |
| `dotnet build`, `dotnet run` | `carrot build`, `carrot run` | Native executable, no CLR. |
| `dotnet test` / xUnit | `carrot test` with `test "name" { ... }` blocks | Fresh temp directory per test. |
| `dotnet format`, Roslyn analyzers | `carrot fmt`, `carrot lint` | One canonical format. |
| `dotnet doc` / XML docs | `carrot doc` | Doc comments with runnable examples. |

A test is a top-level block in Carrot:

```carrot
fn square(n: i32): i32 {
    n * n
}

test "squares numbers" {
    assert_eq(square(6), 36)?
}

fn main() {
    println("{square(6)}")
}
```

Carrot builds native executables with no CLR or garbage collector. `carrot new app` creates a package with `carrot.toml`
and `src/main.ct`; `carrot add --path ../lib` records a local dependency. `carrot doc` generates API pages from doc
comments. See the [packages guide](/guide/packages-and-modules/) and the [testing guide](/guide/testing/).
