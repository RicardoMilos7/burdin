---
title: Coming from Python
description: "A Carrot cheat sheet for Python users: types, collections, classes, errors, and iteration mapped side by side."
---

Carrot keeps the readable parts of Python: interpolated strings, loops over collections, small functions, and little
assembler in the way. What changes is that every value has a compile-time type, numbers have fixed widths, and failures
are returned as values instead of raised as exceptions. This page explains each idea with a short comparison so you can
see both what stays the same and where the rules differ.

## Printing and variables

Python creates variables on first assignment and lets a name change freely. Carrot also infers types inside a function
body, but bindings are immutable unless declared `mut`. That means the compiler can tell when a value changes and when it
is only read. `print`/`f"..."` become `println` with interpolation inside the string.

### Python

Python has no declaration keyword; `name` and `count` are bound by assignment and `count` can change at any time.

```python
name = "Carrot"
count = 0
count += 1
print(f"{name}: {count}")
```

### Carrot

Carrot writes `let` for an immutable binding and `let mut` for one that changes. The `{name}` hole inside the string is
checked by the compiler, so a typo is an error rather than a runtime `NameError`.

```carrot
fn main() {
    let name = "Carrot"
    let mut count = 0
    count += 1
    println("{name}: {count}")
}
```

Write a type after the name when a width or type matters: `let port: u16 = 8080`. Otherwise inference gives integers
`i32` and decimals `f64`. There are explicit types for other widths (`i64`, `u8`, `usize`, ...), and `const NAME: T = ...`
declares a compile-time constant. Conditions must be real `bool` values; unlike Python, `if 0:` or `if []:` is a type
error, not a false branch.

## Functions

A Python function is declared with `def`, needs no type annotations, and returns with `return`. Carrot functions are
declared with `fn` and declare their parameter types and return type with `:`. The body is the same indentation-free style
of statements, and the last expression is the return value without needing `return`.

### Python

Python accepts any iterable here and uses dynamic truthiness for the condition.

```python
def count_evens(numbers):
    total = 0
    for n in numbers:
        if n % 2 == 0:
            total += 1
    return total
```

### Carrot

The Carrot signature says `[i32]`: a slice view of integers. Passing an array requires a range (`numbers[0..4]`) or a
list requires `.as_slice()`, and the return type `i32` is enforced at every return path.

```carrot
fn count_evens(numbers: [i32]): i32 {
    let mut total = 0
    for n in numbers {
        if n % 2 == 0 {
            total += 1
        }
    }
    total
}

fn main() {
    let numbers = [1, 2, 3, 4]
    println("{count_evens(numbers[0..4])}")
}
```

A function that only reads text takes `str` and accepts both a string literal and an owned `String`. Default arguments
and keyword arguments from Python are written with Carrot's default/named parameter syntax where needed; see the
functions guide. Closures use the same `fn` keyword without a name, or the `|x: T| ...` form, and always annotate their
parameters.

## Strings

Python's `str` is immutable; building text means creating new strings. Carrot has two text types: `String`, which owns
its characters and can grow, and `str`, a read-only view into text owned somewhere else. String literals with holes are
`String`; literals without holes are `str`. Both are UTF-8.

### Python

The f-string prefix marks an interpolated string, and `.upper()` returns a new string.

```python
name = "Carrot"
greeting = f"hello, {name}!"
print(greeting.upper())
```

### Carrot

No prefix is needed: any string literal with `{...}` holes is interpolated. `to_uppercase()` returns an owned `String`.

```carrot
fn main() {
    let name = "Carrot"
    let greeting = "hello, {name}!"
    println(greeting.to_uppercase())
}
```

Use `String.from(text)` to make an owned copy from a `str`, `s.push_str(text)` or `s.push(c)` to grow a `String`, and
`s.as_str()` to get a view back for reading. Format specifiers live inside the hole after a colon, as in `"{price:.2}"`.
Write `{{` and `}}` for literal braces. Slicing a multi-byte character panics; `s.get(a, b)` returns an `Option` instead
of panicking.

## Lists, dicts, and sets

Python's `list`, `dict`, and `set` are the go-to collections. Carrot has the same idea as `List<T>`, `Map<K, V>`, and
`Set<T>`, plus fixed arrays `[T; N]` and slice views `[T]`. Every collection is generic: the element type is written
once, as in `List<i32>`, and every element is checked to have that type. `append` becomes `push`, and lookups return an
`Option` instead of raising or returning a default.

### Python

Python lists and dicts are created with literals, mutate in place, and `dict.get` returns `None` for a missing key.

```python
xs = [1, 2, 3]
xs.append(4)
xs[0] = 10

ages = {"ana": 31}
age = ages.get("ana")
if age is not None:
    print(age)
```

### Carrot

In Carrot `List<i32>.new()` creates an empty list, `push` adds to the end, and `xs[0] = 10` needs the `mut` binding.
`ages.get(&key)` returns `Option<&V>`, which `match` handles without a separate `is not None` check.

```carrot
fn main() {
    let mut xs = List<i32>.new()
    xs.push(1)
    xs.push(2)
    xs.push(3)
    xs.push(4)
    xs[0] = 10

    let mut ages = Map<String, i32>.new()
    ages.insert(String.from("ana"), 31)
    match ages.get(&String.from("ana")) {
        Option.Some(age) => println("{age}"),
        Option.None => println("missing"),
    }
}
```

Why a separate `List<T>` and array? An array literal `[1, 2, 3]` has a fixed length in its type (`[i32; 3]`); it is
cheap and cannot resize. `List<T>` grows and shrinks. Both can be viewed as `[T]` and passed to functions that only
read. Maps and sets require keys that derive `Eq` and `Hash`; iteration order of a `Map` is unspecified, so sort the keys
if you need stable output. `xs.len()` replaces `len(xs)` and returns a `usize`.

## Conditionals, loops, and iteration

Python has `if`/`elif`/`else`, `for x in ...`, `range`, and comprehensions. Carrot uses braces instead of indentation,
`else if` instead of `elif`, and ranges `0..n` instead of `range(n)`. Comprehensions become chains of iterator adapters
such as `filter` and `map` finished with `collect()`. Boolean operators are `&&`, `||`, and `!`.

### Python

A mix of statements, `enumerate`, and a list comprehension.

```python
if x > 10 and not done:
    print("big")

for i in range(5):
    print(i)

for i, value in enumerate(items):
    print(i, value)

evens = [n * 2 for n in items if n % 2 == 0]
```

### Carrot

The Carrot version matches each loop directly or with an iterator chain. Closures annotate their parameters, and `filter`
receives a reference, so the condition dereferences it with `*n`.

```carrot
fn main() {
    let x = 12
    let done = false
    if x > 10 && !done {
        println("big")
    }

    for i in 0..5 {
        println("{i}")
    }

    let items = [1, 2, 3, 4]
    for (i, value) in items.iter().enumerate() {
        println("{i} {value}")
    }

    let evens: List<i32> = items
        .iter()
        .filter(|n: &i32|: bool { *n % 2 == 0 })
        .map(|n: i32|: i32 { n * 2 })
        .collect()
    println("{evens:?}")
}
```

| Python | Carrot | Notes |
| --- | --- | --- |
| `and`, `or`, `not` | `&&`, `\|\|`, `!` | Operands must be `bool`. |
| `elif` | `else if` | Braces replace indentation. |
| `while cond:` | `while cond { }` | |
| `for i in range(n)` | `for i in 0..n` | `0..=n` includes the end. |
| `for i, x in enumerate(xs)` | `for (i, x) in xs.iter().enumerate()` | |
| `[f(x) for x in xs if p(x)]` | `xs.iter().filter(...).map(...).collect()` | Bind the collection first; the chain borrows it. |
| `x is None` | `Option.None` via `match` or `orelse` | There is no `None` literal in ordinary code. |
| `try` / `except` | `match` on `Result` or `?` | See [Errors](#errors). |

Adapters are lazy: nothing runs until `collect()`, `to_list()`, `fold()`, `sum()`, or a loop asks for items. `map`
receives copyable numbers by value, while `filter` always receives a reference. `if` is an expression in Carrot, so
`let label = if ok { "yes" } else { "no" }` works.

## Classes and interfaces

A Python class holds attributes and methods, with `__init__` as constructor and `self` passed explicitly. Carrot splits
the data from the methods: a `struct` declares fields, and a block named after the type holds the methods. `self` is
spelled `&self` to read, `&mut self` to change, or `self` to consume; the caller still writes `obj.method()`.
`__init__` becomes an associated function such as `Account.new`. There is no inheritance or duck typing — shared
behavior is an `interface`, and a type implements it explicitly.

### Python

Python's constructor sets two attributes; methods can change `self` without declaring mutability.

```python
class Account:
    def __init__(self, owner, balance=0):
        self.owner = owner
        self.balance = balance

    def deposit(self, amount):
        self.balance += amount
```

### Carrot

The Carrot `new` function returns a value, `deposit` takes `&mut self` and requires a `mut` binding at the call site, and
`report` takes `&self` to borrow for reading.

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

A method that consumes `self` is the counterpart of a builder that finishes a value. Fields are public by default; use
`priv` to hide an item from other packages. An `interface` declares method signatures and a type states
`Account: Display { ... }` to implement it; a single list can hold different implementations using `List<any Display>`.
Generic functions use bounds like `<T: Display>`.

## None and Option

Python uses `None` for "no value" and checks it with `is None`; forgetting the check raises `AttributeError` later.
Carrot has no `None` or `null` in ordinary code. A value that may be missing has type `Option<T>`, either `Option.Some(v)`
or `Option.None`. The compiler forces you to handle both cases with `match`, and `orelse` supplies a default without a
branch. `unwrap()` panics if the value is `None` — use it only when absence is a bug.

### Python

The Python function returns either an int or `None`, and the caller checks before using it.

```python
def find_even(xs):
    for x in xs:
        if x % 2 == 0:
            return x
    return None

n = find_even([1, 3, 4])
if n is not None:
    print(n)
```

### Carrot

The return type `Option<i32>` makes the possibility explicit in the signature. The `match` covers both variants, and
`orelse -1` is the one-line fallback.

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
        Option.None => println("no even number"),
    }
    let fallback = find_even(xs[0..3]) orelse -1
    println("{fallback}")
}
```

`is_some()` and `is_none()` ask without taking the value; `unwrap_or_default()` handles a missing value with the type's
default; `?` inside a function returning `Option` returns `Option.None` early. Since `Option` is an ordinary enum, you
can also store it, put it in a collection, or return it from a helper.

## Errors

Python signals failures by raising exceptions and catching them with `try`/`except`; any call can raise without its
signature saying so. Carrot makes failure part of the return type: a fallible function returns `Result<T, E>`, with
`Result.Ok(v)` for success and `Result.Err(e)` for failure. The caller handles it with `match`, or writes `?` to return
the failure immediately. `error enum` variants carry printable messages, and `from` converts a callee's error into your
error type automatically.

### Python

Python raises `ValueError` for both the parse failure and the business rule, and catches them in one `except`.

```python
def parse_age(text):
    age = int(text)
    if age < 0:
        raise ValueError("negative age")
    return age

try:
    print(parse_age("42"))
except ValueError as e:
    print("error:", e)
```

### Carrot

The Carrot version has two error variants, one for each failure, and `?` after `i32.parse(text)` returns the converted
`Parse` error without a `try` block.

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

`?` works only in a function whose return type is `Result` or `Option`; it converts the error through `from` when the
types differ. `Result<T>` means `Result<T, AnyError>`, which accepts any error type, and `.context("message")` adds
context as the error propagates. Printing an error value prints its message, so `println("{e}")` writes
`negative age: -1` or `not a number: abc`. `main` can return `Result<()>` so `?` works at the top level too. For
unrecoverable bugs use `panic(msg)`; cleanup that Python would put in `finally` belongs in a `Drop` implementation.

## Integers, division, and indexing

Python integers have arbitrary precision and `/` always produces a float; `//` floors toward negative infinity and `%`
takes the sign of the divisor. Carrot integers are fixed-width two's-complement values (`i32` by default), `/` on
integers truncates toward zero, and `%` takes the sign of the dividend. Overflow panics in a debug build and wraps in a
release build; use `wrapping_add`, `checked_add`, or `saturating_add` for an explicit rule.

### Python

The same expression produces `-4` and `2` in Python because `//` floors and `%` follows the divisor.

```python
print(-7 // 2, -7 % 3)
```

### Carrot

In Carrot the same operands produce `-3` and `-1`, matching C-style truncation.

```carrot
fn main() {
    println("{-7 / 2} {-7 % 3}")
}
```

Indexes are `usize`, so negative indexes do not compile: the last element is `xs[xs.len() - 1]`. An index past the end is
a checked panic with the index and length, not a silent read of garbage. Converting between number types uses `as` when
the conversion cannot fail, or `T.try_from(value)` which returns a `Result` when it can (for example a float to an
integer or an out-of-range narrowing cast).

## Modules, packages, and tooling

A Python module is a `.py` file imported with `import`, and third-party packages come from PyPI via pip. A Carrot module
is a `.ct` file under a package's `src/` directory, named by its path, and imported with `use`. There is no `__init__.py`
or `if __name__ == "__main__"` guard: a package with `src/main.ct` builds a program, and a library has `src/lib.ct`.
Items are public across the package by default; `priv` hides them from other packages.

| Python | Carrot |
| --- | --- |
| `import json` | `use json` (official packages need no entry in `carrot.toml`) |
| `from util import helper` | `use util.{helper}` |
| `pip install requests` | official packages ship with the compiler; path/git dependencies go in `carrot.toml` |
| `virtualenv`, `requirements.txt` | `carrot.toml` and `carrot.lock` |
| `with open(...) as f:` | a scope with a value that implements `Drop` |
| `pytest` | `carrot test` with `test "name" { ... }` blocks |
| `flake8` / `black` | `carrot lint` / `carrot fmt` |
| REPL experiments | `carrot repl` |

A test is a top-level block, not a function decorated with a marker:

```carrot
fn greeting(name: str): String {
    "hello, {name}"
}

test "greets by name" {
    assert_eq(greeting("Ana").as_str(), "hello, Ana")?
}

fn main() {
    println(greeting("Carrot"))
}
```

Two habits to adjust early: passing a value to a function moves it unless the parameter is `&T`, `&mut T`, or a view
(`str`, `[T]`), and assigning a list or other owning value to a second name moves it — call `.clone()` when both names
need a value. See the [ownership guide](/guide/ownership/) and the [testing guide](/guide/testing/).
