---
title: Coming from Ruby
description: "A Carrot cheat sheet for Ruby users: objects, blocks, collections, nil, exceptions, and gems mapped side by side."
---

Ruby optimizes for expression and flexibility; Carrot optimizes for predictable native code. Familiar ideas remain:
everything is an expression, methods live on values, collections have eager and lazy transforms, and code reads like
prose. Carrot adds compile-time types, explicit mutability, `Option` instead of `nil`, and `Result` instead of raised
exceptions. Each section below explains the concept first and then compares the Ruby and Carrot code.

## Printing and variables

Ruby binds variables by assignment with no declaration and lets any name be reassigned at any time; `nil` and `false`
are the only falsey values. Carrot declares every binding with `let`, adds `mut` when it changes, and requires conditions
to be `bool`. Both languages infer local types, but Carrot's inference is checked at compile time and variables cannot
appear without being declared. Output uses `puts`/`print` in Ruby and `println` with `{...}` interpolation in Carrot.

### Ruby

Ruby has no declaration keyword, and string interpolation uses `#{}` inside double quotes.

```ruby
name = "Carrot"
count = 0
count += 1
puts "#{name}: #{count}"
```

### Carrot

Carrot declares each binding: `name` is an immutable `str` view, and `count` is a mutable `i32`.

```carrot
fn main() {
    let name = "Carrot"
    let mut count = 0
    count += 1
    println("{name}: {count}")
}
```

`let x: i64 = 0` states a type explicitly when needed. There is no open class or `define_method` dynamic binding: every
name and method is resolved when the program is checked. A `const NAME: T = value` is a compile-time constant, and
global variables must be explicit `static` declarations. In conditions, only `true` and `false` are booleans — an integer
or string is not automatically truthy.

## Methods and blocks

Ruby methods are declared with `def`, return their last expression, and can yield to a block passed with `{ |x| ... }`
or `do ... end`. Carrot methods are declared with `fn`, declare parameter and return types after `:`, and return their
last expression as well. Blocks become closures written `|x: T| expr`; unlike Ruby, every closure parameter must have a
type. A closure is a value of type `Fn(T): U`, so it can be passed as a parameter, stored, or returned. Ruby's implicit
`yield` and `block_given?` become an explicit function-valued parameter.

### Ruby

The Ruby method `apply` yields to the block it is given, and the caller passes `{ |n| n * 2 }`.

```ruby
def greet(name)
  "hello, #{name}"
end

def apply(value)
  yield value
end

apply(21) { |n| n * 2 }
```

### Carrot

In Carrot `apply` takes a closure parameter `f: Fn(i32): i32` and calls `f(value)`. The caller passes `|n: i32| n * 2`.

```carrot
fn greet(name: str): String {
    "hello, {name}"
}

fn apply(f: Fn(i32): i32, value: i32): i32 {
    f(value)
}

fn main() {
    println(greet("Carrot"))
    println("{apply(|n: i32| n * 2, 21)}")
}
```

A closure with a multi-statement body uses braces and may declare its return type after the parameters:
`|n: i32|: i32 { ... }`. Methods have an explicit receiver: `&self` reads the value, `&mut self` changes it (requiring a
`mut` binding at the call site), and `self` consumes it so the caller cannot use it afterwards. There are no default
arguments via `fetch`/`dig`; default and named arguments are part of the signature syntax.

## Strings and interpolation

Ruby strings are mutable objects, and interpolation uses `#{...}` inside double-quoted strings. Carrot separates text
into `String`, an owned growable value, and `str`, a read-only view into text owned elsewhere; both are UTF-8. A string
literal with `{...}` holes is an owned `String`, and one without holes is a `str`. Interpolation is part of any literal,
no prefix needed, and the compiler checks each hole.

### Ruby

The Ruby string interpolates `name` with `#{}` and calls `upcase`, which returns a new string.

```ruby
name = "Carrot"
greeting = "hello, #{name}!"
puts greeting.upcase
```

### Carrot

Carrot writes `{name}` in the literal; `to_uppercase()` returns a new owned `String`.

```carrot
fn main() {
    let name = "Carrot"
    let greeting = "hello, {name}!"
    println(greeting.to_uppercase())
}
```

Ruby's `<<` mutation on strings becomes `push_str(text)` or `push(char)` on a `mut String`; `String.from(text)` copies a
view into an owned string, and `s.as_str()` borrows a `String` back as a `str`. `String + str` joins without consuming
either side. Methods use snake_case like Ruby: `trim`, `split`, `starts_with`, `contains`, `chars`. Write `{{` and `}}`
for literal braces. Formatting uses a colon inside the hole, such as `"{price:.2}"` or `"{n:>6}"`.

## Arrays, hashes, and symbols

Ruby arrays grow with `<<`/`push`, and hashes use any object as a key; symbols such as `:ready` are common lightweight
keys. Carrot has fixed arrays `[T; N]`, slice views `[T]`, growable `List<T>`, `Map<K, V>`, `Set<T>`, and `Deque<T>`.
`List<T>.new()` creates an empty list and `push` adds elements. `Map` keys must derive `Eq` and `Hash`; symbols do not
exist as a separate key type — use a `str`/`String` name, or an `enum` deriving `Copy, Eq, Hash` for a closed set of
tags. Hash lookup returns `Option<&V>` instead of `nil`.

### Ruby

The Ruby array is appended with `<<`, and the hash lookup returns either `31` or `nil`.

```ruby
xs = [1, 2, 3]
xs << 4

ages = { "ana" => 31 }
age = ages["ana"]
puts age if age
```

### Carrot

The Carrot version pushes onto a `List<i32>` and matches the `Option` returned by `Map.get`.

```carrot
fn main() {
    let mut xs = List<i32>.new()
    xs.push(1)
    xs.push(2)
    xs.push(3)
    xs.push(4)

    let mut ages = Map<String, i32>.new()
    ages.insert(String.from("ana"), 31)
    match ages.get(&String.from("ana")) {
        Option.Some(age) => println("{age}"),
        Option.None => println("missing"),
    }
}
```

| Ruby | Carrot | Notes |
| --- | --- | --- |
| `[1, 2, 3]` | `[1, 2, 3]` or `List<i32>` | Literal array has fixed length; `List` grows. |
| `xs << 4` | `xs.push(4)` | Needs a `mut` binding. |
| `{ "ana" => 31 }` | `Map<String, i32>.new()` | Lookup takes `&key` and returns `Option<&V>`. |
| `:symbol` | `"name"` string or a `Copy, Eq, Hash` enum | No symbol type; strings compare by content. |
| `xs.length` / `xs.size` | `xs.len()` | Returns `usize`. |
| `hash.keys` | `map.iter()` then collect keys | Iteration order is unspecified; sort for stable output. |

A `for x in xs` loop borrows the collection, leaving it usable afterwards; `for x in xs.into_iter()` consumes it and gives
owned elements. `Set<T>` removes duplicates with the same key rules, and `Deque<T>` is a double-ended queue with
`push_front`/`push_back`/`pop_front`/`pop_back`.

## Classes, modules, and interfaces

Ruby classes have instance variables, `attr_reader`/`attr_writer` for accessors, inheritance, and `module` mixins with
`include`/`extend`. Carrot has a `struct` for fields and a block named after the type for methods. Instance variables
such as `@balance` become fields accessed through `self.balance`. `attr_reader` becomes a public field or `&self`
method; `attr_writer` becomes an `&mut self` method. There is no inheritance and no mixins: shared behavior is an
`interface`, implemented explicitly with `Account: Printable { ... }`, and composition holds other data as fields. A
Ruby module that groups helper functions becomes an ordinary file (module) imported with `use`. `initialize` becomes an
associated function such as `Account.new`.

### Ruby

The Ruby class stores `@owner` and `@balance`, exposes readers, and defines a separate `Printable` mixin.

```ruby
class Account
  attr_reader :owner, :balance

  def initialize(owner)
    @owner = owner
    @balance = 0
  end

  def deposit(amount)
    @balance += amount
  end
end

module Printable
  def label
    "#{@owner}: #{@balance}"
  end
end
```

### Carrot

The Carrot `struct Account` lists the fields, `new` builds the value, `deposit` takes `&mut self`, and `label` is a
read-only `&self` method.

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

    fn label(&self): String {
        "{self.owner}: {self.balance}"
    }
}

fn main() {
    let mut a = Account.new(String.from("ana"))
    a.deposit(50)
    println(a.label())
}
```

To share behavior, declare an `interface Printable { fn label(&self): String }` and write
`Account: Printable { fn label(&self): String { ... } }`. Methods are public by default; `priv` hides an item from other
packages. Structs are values: assigning one moves it (unless it derives `Copy`), so two variables do not alias mutable
state unless you put it in `Shared<T>`. Ruby's `method_missing`, `define_method`, and monkey patching have no
counterparts; every field and method is declared.

## nil and Option

Ruby represents absence with `nil` and treats it as falsey; calling a method on `nil` raises `NoMethodError`. Carrot has
no `nil` in ordinary code. A value that may be missing has type `Option<T>`: `Option.Some(v)` or `Option.None`. `match`
forces both cases to be handled, `orelse` supplies a default, and `unwrap()` panics on `None` when absence is a bug.
`is_some()` and `is_none()` are the counterparts of `nil?`, but the compiler wants the value extracted safely, not just
tested.

### Ruby

`find` returns a matching element or `nil`; the caller checks truthiness before printing.

```ruby
def find_even(xs)
  xs.find { |x| x % 2 == 0 }
end

n = find_even([1, 3, 4])
puts n if n
puts find_even([1, 3]).nil? ? "none" : "found"
```

### Carrot

The Carrot function returns `Option<i32>`, matches both variants, and uses `orelse` for a fallback.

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
    match find_even(xs[0..3]) {
        Option.Some(n) => println("{n}"),
        Option.None => println("none"),
    }
    let fallback = find_even(xs[0..3]) orelse -1
    println("{fallback}")
}
```

A function returning `Option` can use `?` to return `Option.None` early. `unwrap_or_default()` uses the type's default
value, and since `Option` is a normal enum it can be stored, returned, and nested. Ruby's `&.` safe navigation becomes an
explicit `match` or a helper chain; there is no hidden method call that can return `nil`.

## Exceptions and errors

Ruby raises exceptions with `raise`, rescues them with `begin`/`rescue`/`ensure`, and expects callers to know which
methods can raise. Carrot has no exceptions or `raise`. A fallible function returns `Result<T, E>`, with
`Result.Ok(value)` for success and `Result.Err(error)` for failure. Callers handle it with `match` or pass it along with
`?`. An `error enum` gives each variant a printable message, and `from` on a variant converts a lower-level error into
yours automatically when `?` propagates it. Cleanup in `ensure` becomes a `Drop` implementation.

### Ruby

The Ruby method raises `ArgumentError` on negative input; `Integer` itself may raise `ArgumentError` on bad text.

```ruby
def parse_age(text)
  age = Integer(text)
  raise ArgumentError, "negative age" if age < 0
  age
end

begin
  puts parse_age("42")
rescue ArgumentError => e
  puts "error: #{e.message}"
end
```

### Carrot

The Carrot version declares `AgeError` with `Negative` and `Parse` variants; `?` after `i32.parse` forwards a parse
failure, and `main` matches both outcomes.

```carrot
error enum AgeError {
    Negative(i32) "negative age: {0}"
    Parse(ParseIntError) from "not a number: {0}"
}

fn parse_age(text: str): Result<i32, AgeError> {
    let age = i32.parse(text)?
    if age < 0 {
        return Result.Err(AgeError.Negative(age))
    }
    Result.Ok(age)
}

fn main() {
    match parse_age("42") {
        Result.Ok(age) => println("age {age}"),
        Result.Err(e) => println("not an age: {e}"),
    }
}
```

Printing an error writes its message, such as `negative age: -1` or `not a number: abc`. `Result<T>` means
`Result<T, AnyError>`, which accepts any error type while keeping it in the signature; `.context("...")` adds context as
it propagates. `?` is allowed only inside functions returning `Result` or `Option`, and `main` may return `Result<()>`.
For unrecoverable problems use `panic(msg)`; there is no `ensure` block because `Drop` runs at scope exit, including
when a panic unwinds.

## Iteration and collection helpers

Ruby chains enumerable methods — `select`, `map`, `reduce`, `each_with_index` — which run eagerly and allocate each
intermediate array. Carrot has iterator adapters with similar names (`filter`, `map`, `fold`, `enumerate`) that are lazy:
calling `filter` and `map` builds a description of the work, and nothing runs until a consumer such as `collect()`,
`to_list()`, `fold()`, or `sum()` asks for items. Closures annotate their parameter types, and `filter` receives a
reference, so its predicate dereferences the item with `*x`.

### Ruby

The Ruby pipeline selects evens, maps them, reduces the sum, and prints indexes.

```ruby
xs = [1, 2, 3, 4, 5, 6]
evens = xs.select { |x| x.even? }.map { |x| x * 10 }
total = xs.reduce(0) { |sum, x| sum + x }
xs.each_with_index { |x, i| puts "#{i}: #{x}" }
```

### Carrot

The Carrot version binds the array, builds a lazy chain and collects it, folds a total, and loops with `enumerate()`.

```carrot
fn main() {
    let xs = [1, 2, 3, 4, 6]
    let evens: List<i32> = xs
        .iter()
        .filter(|x: &i32|: bool { *x % 2 == 0 })
        .map(|x: i32|: i32 { x * 10 })
        .collect()
    println("{evens:?}")

    let total = xs.iter().fold(0, |acc: i32, x: i32|: i32 { acc + x })
    println("total {total}")

    for (i, x) in xs.iter().enumerate() {
        println("{i}: {x}")
    }
}
```

| Ruby | Carrot | Notes |
| --- | --- | --- |
| `select` | `filter` | Predicate receives `&T`; lazy. |
| `map` / `collect` | `map` | Receives `T` for copyable values; lazy. |
| `reduce` / `inject` | `fold(seed, f)` | Called on the iterator. |
| `each_with_index` | `enumerate()` | Yields `(index, item)`. |
| `any?` / `all?` | `any` / `all` | Take a predicate. |
| `to_a` | `collect()` / `to_list()` | Target type from annotation or explicit type argument. |
| `each` with side effects | `for x in xs` | Borrows the collection during the loop. |

Adapters stay lazy until a consumer runs. A chain borrows its source, so bind an array literal to a variable before
iterating it, as `xs` above. Modifying a collection while iterating is a compile error; collect additions into a new
list first. When one step both filters and transforms, use `match` inside a loop or `filter` followed by `map`.

## Threads and queues

Ruby uses `Thread.new` and `Queue`, with a global interpreter lock protecting ordinary Ruby objects. Carrot has no
interpreter or global lock. `task.spawn(|| ...)` runs a closure on a worker pool and returns a `JoinHandle`; `join()`
waits for the task and returns its result. `Channel<T>.unbounded()` is the queue and never blocks a sender;
`bounded(n)` applies backpressure. Shared mutable state must be explicit through `Mutex<T>` (whose `lock(|v| ...)` runs a
closure while holding the lock), `RwLock<T>`, atomics, or `Shared<T>`. For blocking calls such as file I/O,
`thread.spawn` starts a dedicated OS thread.

### Ruby

The Ruby thread pushes into a `Queue` and the main thread pops from it.

```ruby
queue = Queue.new
thread = Thread.new { queue << 6 * 7 }
puts queue.pop
thread.join
```

### Carrot

The Carrot task closure moves a cloned channel handle and sends the result; the main task receives it and joins the
handle.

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
what the task needs. `Channel.recv()` waits for the next value, and `try_recv` checks without blocking. `Mutex::lock`
holds the lock while a closure runs rather than returning a guard, so the protected value cannot escape the lock's
scope. Cancellation, timers, and scoped groups are provided by the concurrency utilities; see the
[concurrency guide](/guide/concurrency/).

## Modules, gems, and tooling

Ruby loads libraries with `require`, declares dependencies in a `Gemfile`, and installs them with Bundler from
RubyGems. In Carrot each `.ct` file under `src/` is a module named by its path; `use json` loads an official package
that ships with the compiler, and `use util.{helper}` imports a name from a sibling module. Items are public across the
package by default; `priv` hides an item from other packages. Path and git dependencies are declared under
`[dependencies]` in `carrot.toml`, and `carrot.lock` pins them.

| Ruby | Carrot | Notes |
| --- | --- | --- |
| `require "json"` | `use json` | Official packages need no manifest entry. |
| `require_relative "util"` | `use util.{helper}` | One module per file, named by path. |
| `Gemfile`, `bundle install` | `carrot.toml`, `carrot.lock`, `carrot add` | |
| gem from RubyGems | path or git dependency in `carrot.toml`; official packages built in | |
| `def` at top level | each `.ct` file is a module | Top-level `fn` is module-level. |
| `rspec` / Minitest | `carrot test` with `test "name" { ... }` blocks | |
| `rubocop` | `carrot lint` | |
| `puts`, `p` | `println`, `print`; use `{value:?}` for the debug form | |
| `attr_accessor` | public fields or `&self`/`&mut self` methods | |
| `module M` mixins | `interface M` implemented explicitly | No `include`/`extend`. |

A Carrot test is a top-level block:

```carrot
fn shout(text: str): String {
    let mut out = String.from(text)
    out.push_str("!")
    out
}

test "adds an exclamation mark" {
    assert_eq(shout("hi").as_str(), "hi!")?
}

fn main() {
    println(shout("hi"))
}
```

Passing a value to a function moves it unless the parameter borrows it (`&T`, `&mut T`, or a view `str`/`[T]`). Use
`.clone()` when two names need an owning copy, and remember that `a = b` on a `List` or `String` moves the value. See
the [ownership guide](/guide/ownership/), the [packages guide](/guide/packages-and-modules/), and the
[testing guide](/guide/testing/).
