---
title: Coming from Java
description: "A Carrot cheat sheet for Java users: classes, interfaces, collections, null, exceptions, and threads mapped side by side."
---

Java separates the language from a large runtime: classes, interfaces, collections, exceptions, and a garbage collector
do most of the work. Carrot keeps the familiar object-and-method shape, but values are recorded with no collector,
missing values use `Option<T>` instead of `null`, failures use `Result<T, E>` instead of exceptions, and the JVM is
replaced by native compilation. Each section below explains one idea and compares the Java and Carrot code.

## Printing and variables

Java requires every variable to have a declared type and every program to live inside a class with a `static void main`
method. `System.out.println` is a static call on a platform class. Carrot infers local types, allows mutation only on
`let mut` bindings, and puts `println` in the prelude. Its `main` is a plain function.

### Java

The Java program wraps `main` in a public class and uses string concatenation for output.

```java
public class Main {
    public static void main(String[] args) {
        String name = "Carrot";
        int count = 0;
        count += 1;
        System.out.println(name + ": " + count);
    }
}
```

### Carrot

The Carrot program uses `String.from` for an owned string and interpolation inside `"..."` for the message.

```carrot
fn main() {
    let name = String.from("Carrot")
    let mut count = 0
    count += 1
    println("{name}: {count}")
}
```

Types are inferred unless written: `let count: i64 = 0` selects a 64-bit integer. Carrot has `i8` through `i128`,
unsigned counterparts, `usize`, `f32`/`f64`, `bool`, and `char`; there are no boxed primitive wrapper types. A `const
NAME: T = ...` declaration is a compile-time constant. Conditions must be `bool`; unlike Java, there is no implicit
conversion between numbers or between values and booleans.

## Classes, fields, and methods

A Java class bundles fields, constructors, and methods, and controls access with `private`/`public` modifiers. Carrot
splits the declaration: a `struct` lists the fields, and a block named after the type holds the methods. The constructor
becomes an associated function such as `Account.new`, and `this` becomes a receiver: `&self` to read, `&mut self` to
change, or `self` to consume. Fields are public by default; `priv` hides an item from other packages. There is no
inheritance — share behavior through interfaces or composition.

### Java

The Java constructor initializes `owner` and `balance`; `deposit` mutates the object and `balance()` reads it.

```java
class Account {
    private String owner;
    private int balance;

    Account(String owner) {
        this.owner = owner;
        this.balance = 0;
    }

    void deposit(int amount) {
        balance += amount;
    }

    int balance() {
        return balance;
    }
}
```

### Carrot

The Carrot `new` function builds the struct value, `deposit` takes `&mut self` and needs a `mut` binding at the call
site, and `balance` takes `&self` for read-only access.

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

    fn balance(&self): i32 {
        self.balance
    }
}

fn main() {
    let mut a = Account.new(String.from("ana"))
    a.deposit(50)
    println("{a.balance()}")
}
```

A method taking `self` consumes the value, so the caller cannot use it afterwards unless the type is `Copy`. Setters are
just `&mut self` methods; there is no bean convention or property syntax. Static methods are associated functions
without a receiver, called on the type as `Account.new(...)`.

## Strings and interpolation

Java strings are immutable UTF-16 text, built with concatenation or `String.format`, and compared with `.equals` rather
than `==`. Carrot has owned `String` (UTF-8, growable) and read-only views `str`; two values compare by content with
`==` and `!=` directly. Interpolation uses `{...}` holes inside any string literal instead of a format call, and the
holes are type-checked.

### Java

`String.format` uses positional `%s`/`%d` specifiers, and `toUpperCase` returns a new string.

```java
String name = "Carrot";
int count = 3;
String message = String.format("%s has %d items", name, count);
System.out.println(message.toUpperCase());
```

### Carrot

The Carrot string literal with holes is an owned `String`; `to_uppercase()` returns a new `String`.

```carrot
fn main() {
    let name = "Carrot"
    let count = 3
    let message = "{name} has {count} items"
    println(message.to_uppercase())
}
```

A literal with no holes is a `str` view. `String.from(text)` copies a view into an owned string, `push_str`/`push` grow
one in place, and `String + str` joins into a new `String`. Formatting options go after a colon inside a hole, such as
`"{price:.2}"`, `"{n:>6}"`, or `"{n:06}"`. Write `{{` and `}}` for literal braces. `s.len()` counts UTF-8 bytes, and
iterating characters uses `s.chars()`.

## Interfaces and polymorphism

Both languages declare interfaces and require a class to state that it implements one. Java writes
`class Dog implements Speaker` and puts `@Override` methods inside the class. Carrot writes the methods in a separate
`Dog: Speaker { ... }` block, one block per type/interface pair. For generic code, Carrot uses bounds like
`<T: Speaker>`; for a runtime-polymorphic value whose concrete type is unknown, use `any Speaker`, the safe counterpart
of an interface-typed reference.

### Java

Java's `Dog` implements `Speaker` inline, and `announce` accepts any `Speaker`.

```java
interface Speaker {
    String speak();
}

class Dog implements Speaker {
    String name;

    Dog(String name) { this.name = name; }

    public String speak() {
        return name + " says woof";
    }
}

void announce(Speaker s) {
    System.out.println(s.speak());
}
```

### Carrot

The Carrot interface declares `speak(&self): String`, the `Dog: Speaker` block contains the body, and the generic
`announce` borrows any implementing value.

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

Interfaces cannot provide default method bodies; shared code becomes a free function generic over the interface, or a
field composed into each type. There is no multiple class inheritance or abstract class hierarchy. `any Speaker` is
used for heterogeneous collections such as `List<any Speaker>`.

## Collections and loops

Java's collections (`ArrayList`, `HashMap`, `HashSet`, `ArrayDeque`) are generic classes from `java.util`, and
boxing/unboxing converts between `int` and `Integer` in collections. Carrot's `List<T>`, `Map<K, V>`, `Set<T>`, and
`Deque<T>` are built into the prelude and store values directly — there is no `Integer` vs `int` split. `List<T>.new()`
creates an empty list, `push` adds to the end, and map lookup returns an `Option` reference instead of `null`.
Streams correspond to iterator adapter chains.

### Java

The Java version adds to an `ArrayList`, puts into a `HashMap`, and checks `containsKey` before `get`.

```java
import java.util.ArrayList;
import java.util.HashMap;
import java.util.Map;

List<Integer> xs = new ArrayList<>();
xs.add(1);
xs.add(2);

Map<String, Integer> ages = new HashMap<>();
ages.put("ana", 31);
if (ages.containsKey("ana")) {
    System.out.println(ages.get("ana"));
}
```

### Carrot

The Carrot version pushes into a `List<i32>` and matches on the `Option` returned by `Map.get`.

```carrot
fn main() {
    let mut xs = List<i32>.new()
    xs.push(1)
    xs.push(2)

    let mut ages = Map<String, i32>.new()
    ages.insert(String.from("ana"), 31)
    match ages.get(&String.from("ana")) {
        Option.Some(age) => println("{age}"),
        Option.None => println("missing"),
    }
}
```

| Java | Carrot | Notes |
| --- | --- | --- |
| `ArrayList<T>` | `List<T>` | `List<T>.new()`, `push`, `pop`, `insert`, `remove`. |
| `T[]` / varargs | `[T; N]` / `[T]` | Fixed array or borrowed slice view. |
| `HashMap<K, V>` | `Map<K, V>` | Unordered; lookup returns `Option<&V>`. |
| `HashSet<T>` | `Set<T>` | |
| `ArrayDeque<T>` | `Deque<T>` | Double-ended queue. |
| `for (int x : xs)` | `for x in xs` | Borrows the collection; still usable after the loop. |
| `for (int i = 0; i < n; i++)` | `for i in 0..n` | No `++`; use `+= 1`. |
| `xs.stream().filter(...).map(...).toList()` | `xs.iter().filter(...).map(...).collect()` | Adapters are lazy until a consumer runs. |

A loop over a collection borrows it, so the collection cannot be changed inside the loop. To move elements out instead,
use `into_iter()`, which consumes the collection. `filter` receives a reference (`&i32`), so predicates dereference with
`*x`; `map` receives copyable numbers by value. Closures annotate parameter types, as in `|x: i32| x * 2`. `Map` has no
stable order; collect and sort keys when output order matters.

## Null and Optional

Java represents absence with `null` (for references) or `Optional<T>`, and a missed null check throws
`NullPointerException` at run time. Carrot has no `null` in ordinary code. A value that may be missing has type
`Option<T>`, either `Option.Some(v)` or `Option.None`; the compiler forces handling both cases with `match`, while
`orelse` supplies a default (`Optional.orElse`) and `unwrap()` panics on `None`. This makes absence visible in every
function signature.

### Java

`findName` returns `Optional<String>`, and `orElse` provides a fallback.

```java
Optional<String> findName(int id) {
    if (id == 1) return Optional.of("ana");
    return Optional.empty();
}

String name = findName(2).orElse("guest");
System.out.println(name);
```

### Carrot

`find_name` returns `Option<String>`, `orelse` supplies `"guest"`, and `match` prints either case.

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

Functions that return `Option` can use `?` to return `Option.None` early, just as `Result` functions use `?` for
errors. `is_some()` and `is_none()` test presence without extracting the value, and `unwrap_or_default()` supplies the
type's default. There is no `Objects.requireNonNull` helper: a non-optional parameter simply cannot be null.

## Exceptions and errors

Java distinguishes checked and unchecked exceptions, declares `throws` on methods, and uses `try`/`catch`/`finally`.
Carrot has no exceptions at all. A function that can fail returns `Result<T, E>`, with `Result.Ok(value)` or
`Result.Err(error)`. Callers handle it with `match` or pass it along with `?`. An `error enum` gives each failure variant
a printable message; `from` on a variant converts a callee's error automatically when `?` propagates it. Cleanup that
Java would put in `finally` belongs in a `Drop` implementation.

### Java

The Java version defines a checked exception subclass, parses with `Integer.parseInt`, and rethrows a `PortException`.

```java
class PortException extends Exception {
    PortException(String message) { super(message); }
}

int parsePort(String text) throws PortException {
    try {
        int n = Integer.parseInt(text);
        if (n <= 0) throw new PortException("bad port: " + text);
        return n;
    } catch (NumberFormatException e) {
        throw new PortException("not a number: " + text);
    }
}
```

### Carrot

The Carrot version declares `PortError` with two message-carrying variants and uses `?` after `i32.parse`.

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

Printing an error value writes its message (`bad port: -1` or `not a number: abc`). `Result<T>` means
`Result<T, AnyError>`, which accepts any error type like an unchecked exception without losing it; `.context("...")` adds
a message. `?` only works in functions returning `Result` or `Option`; `main` itself can return `Result<()>`. For
unrecoverable bugs use `panic(msg)`; there is no `finally` because cleanup runs through `Drop` at scope exit.

## Enums and switch

Java enums are types with a fixed set of constants, and Java 17+ allows data-carrying sealed interfaces/records with
pattern `switch`. Carrot's `enum` combines both in one declaration: each variant may carry no data, a tuple of values, or
named fields. `match` must be exhaustive, so adding a variant to a Carrot enum makes every missing match a compile
error, unlike a Java `switch` that silently falls through or returns a default.

### Java

The Java enum is a set of constants, and `switch` maps each to a label.

```java
enum Color { RED, GREEN, BLUE }

String label(Color c) {
    switch (c) {
        case RED: return "red";
        case GREEN: return "green";
        case BLUE: return "blue";
    }
    return "";
}
```

### Carrot

The Carrot `Shape` enum stores data in `Circle` and `Rect`; `match` binds the fields and covers every variant.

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

Variants are named through the enum (`Shape.Rect`), patterns can bind values or match literals and tuples, and `if`
guards add conditions to arms. `Option` and `Result` are ordinary enums, so `match` handles them the same way. Generic
enums use type parameters (`enum Tree<T>`), and recursive enums put the recursive part behind `Heap<T>`.

## Threads and channels

Java starts work with `new Thread(...)`, `ExecutorService`, `Future`, and concurrent collections such as
`ConcurrentLinkedQueue`. Carrot uses *tasks*: `task.spawn(|| ...)` runs a closure on a pool of worker threads and returns
a `JoinHandle`; `join()` waits for the task and returns its result. Tasks communicate through `Channel<T>` —
`unbounded()` never blocks a sender, `bounded(n)` applies backpressure — and share state through `Mutex<T>` (whose
`lock(|v| ...)` runs a closure under the lock), `RwLock<T>`, atomics, or `Shared<T>`. There are no virtual threads or
`async` methods. `thread.spawn` starts a dedicated OS thread for blocking work.

### Java

The Java version submits a lambda to a fixed thread pool and waits on the `Future`.

```java
ExecutorService pool = Executors.newFixedThreadPool(2);
Future<Integer> f = pool.submit(() -> 6 * 7);
System.out.println(f.get());
pool.shutdown();
```

### Carrot

The Carrot version clones the channel for the spawned task, receives the result, and joins the handle.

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

A task closure takes its variables by move, because the task may outlive the function that spawned it; clone or share
what it needs. `Shared<T>` is reference-counted and needs `Mutex`/`RwLock` for mutation, while `Mutex::lock` holds the
lock during a closure instead of returning a guard like `ReentrantLock`. `Channel.recv()` waits for the next value and
`try_recv` checks without blocking. Cancellation, timers, and scoped concurrency are available in the concurrency
utilities; see the [concurrency guide](/guide/concurrency/).

## Modules, packages, and tooling

Java organizes classes into packages with `package` and `import` statements, controls access with modifiers, and builds
with Maven or Gradle. Carrot has no packages-of-classes and no access modifiers on each item: a `.ct` file under `src/`
is a module named by its path, items are public across the package by default, and `priv` hides an item from other
packages. `use util.{helper}` imports a name from a sibling module. The manifest is `carrot.toml`, and official packages
such as `json`, `http`, and `regex` ship with the compiler (no manifest entry).

| Java | Carrot | Notes |
| --- | --- | --- |
| `package com.example.util;`, `import` | one `.ct` file per module; `use util.{helper}` | No `package` declaration. |
| `public` / `private` / `protected` | public by default; `priv` hides from other packages | No `protected`; composition and interfaces replace inheritance. |
| `Maven` / `Gradle` | `carrot.toml` and `carrot.lock` | Path and git dependencies; official packages need none. |
| dependency from Maven Central | path or git dependency in `carrot.toml` | No central registry dependency fetch yet. |
| `javac`, `java -jar app.jar` | `carrot check`, `carrot build`, `carrot run` | Native executables, no JVM or jar. |
| `JUnit` | `carrot test` with `test "name" { ... }` blocks | Each test runs in a fresh temporary directory. |
| `javadoc` | `carrot doc` | Doc comments with runnable examples. |
| `final` / `try`-with-resources | `let` bindings / `Drop` impls | The compiler inserts cleanup at scope exit. |

A Carrot test is a top-level block:

```carrot
fn twice(n: i32): i32 {
    n * 2
}

test "doubles" {
    assert_eq(twice(4), 8)?
}

fn main() {
    println("{twice(4)}")
}
```

`carrot new app` creates a package with `carrot.toml` and `src/main.ct`; `carrot add --path ../lib` records a local
dependency. `carrot fmt` and `carrot lint` keep code consistent, and `carrot doc` generates API pages from doc comments.
See the [packages guide](/guide/packages-and-modules/) and the [testing guide](/guide/testing/).
