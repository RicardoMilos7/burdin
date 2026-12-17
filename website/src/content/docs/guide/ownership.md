---
title: Ownership and references
description: Moves, copies, owned and borrowed parameters, references, exclusive borrows, views, and drops.
---

Carrot manages memory without a garbage collector, and it does so with rules that the compiler checks before the program
runs. This chapter is the most important one in the guide. Once the rules make sense, most compiler errors will read as
plain statements about the code.

There are three ideas:

1. **Every value has one owner.** When the owner goes out of scope, the value is dropped (its memory and its resources are
   released).
2. **Using a value moves it or copies it.** Non-`Copy` values move: after the move, the old name is no longer usable.
3. **Other code can look at a value without owning it.** Those are *borrows*, and while a borrow is in use the value cannot
   be changed out from under it.

## Moves

Assigning a `String` to another name moves it. The first name no longer refers to anything:

```carrot fragment
fn main() {
    let a = String.from("hello")
    let b = a
    println(b)
    println(a)
}
```

The compiler stops with this error:

```text
main.ct:5:13: error[E0100]: use of moved value `a`
  = note: main.ct:2:9: `a` is declared here
  = note: main.ct:3:13: value moved here
  = help: run `carrot check --explain` to trace the path to this error
  = help: clone `a` where it is moved, so this use has its own value
          - let b = a
          + let b = a.clone()
error: could not compile main.ct (1 error)
note: for an explanation of an error code, run `carrot explain <code>`
```

The fix depends on what you meant. If both names need the value, make a copy with `.clone()`: `let b = a.clone()`. If
`b` should be the only owner, use `b` and forget `a`.

You can assign a new value to a moved `let mut` binding. Assignment drops only what the binding still owns: nothing
if the old value moved out, or the remaining fields if only part of it moved. Moving the replacement later does not
change which values the assignment drops.

## Copy types

Some types are copied instead of moved, so the old name keeps working. Integers, floats, `bool`, `char`, tuples and arrays
of copied types, and references are all `Copy`. A struct or enum becomes `Copy` when it derives it, and when all of its
fields are `Copy`:

```carrot
struct Point: Copy, Clone {
    x: i32
    y: i32
}

fn main() {
    let p = Point { x: 1, y: 2 }
    let q = p
    println("{p.x} {q.x}")
}
```

A type that owns heap memory, such as `String`, `List<T>`, or a struct with a `String` field, is never `Copy`.

## Parameters own or borrow

A parameter's type says what the function does with the caller's value. A reference type, `&T`, *borrows* it: the
function can read it, and the caller can use the value again afterwards. The call writes the same `&`:

```carrot
struct Counter {
    n: i32
}

fn peek(c: &Counter): i32 {
    c.n
}

fn main() {
    let c = Counter { n: 1 }
    println("{peek(&c)}")
    println("{peek(&c)}")
}
```

There are three forms, and each is visible both in the signature and at the call site:

| Parameter | Call | Meaning |
| --- | --- | --- |
| `c: &Counter` | `peek(&c)` | A shared borrow. The function reads `c`, and the caller keeps it. |
| `c: &mut Counter` | `add_to(&mut c, 4)` | An exclusive borrow. The function may change `c`, and the variable must be declared `let mut`. |
| `c: Counter` | `consume(c)` | The function takes ownership. The caller's name is moved into the call. A `Copy` value is copied instead. |

```carrot
struct Counter {
    n: i32
}

fn add_to(c: &mut Counter, amount: i32) {
    c.n = c.n + amount
}

fn consume(c: Counter): i32 {
    c.n * 10
}

fn main() {
    let mut c = Counter { n: 1 }
    add_to(&mut c, 4)
    println("{c.n}")
    println("{consume(c)}")
}
```

Inside the function, fields and methods work through a reference without any extra syntax, as `c.n` does above. Where the
value itself is needed, write `*c`: `*c = Counter { n: 0 }` replaces the caller's value, and `match *c` matches it.

The `&mut` at the call site is not decoration. It tells a reader that this call may change `c`, so the code is easy to
audit. Forgetting the `&` or `&mut` is an error with a suggestion.

If a function takes ownership of a value and you use that value again, the compiler reports it as a move:

```text
main.ct:12:15: error[E0100]: use of moved value `c`
  = note: main.ct:10:9: `c` is declared here
  = note: main.ct:11:23: value moved here
  = help: run `carrot check --explain` to trace the path to this error
error: could not compile main.ct (1 error)
note: for an explanation of an error code, run `carrot explain <code>`
```

The same three forms apply to methods: `&self` reads, `&mut self` can change the value, and `self` consumes it. A method
call borrows its receiver as the method declares, so you write `c.show()`, with no `&`. See
[structs and methods](/guide/structs-and-methods/).

A `str` or `[T]` parameter is already a borrowed view, so it is written without `&`, in the signature and at the call.

> **Note**
> These are the rules of edition 2027, which is the default. A package whose `carrot.toml` names an earlier edition writes
> its parameters differently. `carrot fix --migrate` rewrites a package from edition 2026 to 2027.

## References

A reference is a name for a value that someone else owns. `&x` is a read-only reference, and `&mut x` is a mutable one.
Read through a reference with `*`, and write through a mutable one the same way:

```carrot
fn main() {
    let mut x = 10
    let r = &x
    println("{*r}")
    let m = &mut x
    *m = *m + 5
    println("{x}")
}
```

A reference lasts only as long as it is used. Once `r` has been read for the last time, `&mut x` may follow. That is
why the example above compiles.

A temporary view used only by a built-in boolean condition can end before either arm of an `if` runs:

```carrot
fn main() {
    let mut entries = List<String>.new()
    entries.push("left".to_string())
    if entries[0].as_str().starts_with("le") {
        let removed = entries.remove(0)
        println(removed)
    }
}
```

The temporary `str` does not keep the list borrowed after the condition. A named view used later, or a view bound
by `if let`, still keeps its source borrowed.

## One writer or many readers

While a borrow is live, the value it refers to cannot be changed in a way that would invalidate the borrow. A read-only
borrow allows other reads. A mutable borrow allows no other access until it ends:

```carrot fragment
fn main() {
    let mut v = [1, 2, 3]
    let first = &v[0]
    v[1] = 9
    println("{*first}")
}
```

```text
main.ct:4:5: error[E0111]: this access conflicts with a borrow that is still
    live
  = note: main.ct:3:18: the borrow is created here
  = help: run `carrot check --explain` to trace the path to this error
error: could not compile main.ct (1 error)
note: for an explanation of an error code, run `carrot explain <code>`
```

The borrow `first` is used after the write, so it is still live at the write. Move the read above the write, or read the
value into a plain `let` and use that.

## Views: str and slices

`str` and `[T]` are views. They look at text or elements owned somewhere else, and they cannot be written as the type of
a struct field or an enum payload, or returned from a function that has no owner for them. References follow the same rule. A function may return a view or a
reference derived from one of its borrowed parameters:

```carrot
fn first(xs: [i32]): &i32 {
    &xs[0]
}

fn main() {
    let v = [4, 5]
    println("{*first(v[0..2])}")
}
```

A function that returns a view must take it from exactly one borrowed parameter. Carrot has no lifetime annotations, so the
checker reads one function at a time, from its signature alone. If the result could come from two parameters, the
compiler does not know which one, and it refuses:

```carrot fragment
fn pick(a: str, b: str): str {
    if a.len() > b.len() {
        a
    } else {
        b
    }
}
```

```text
main.ct:1:1: error[E0121]: this returns views of more than one parameter (`a`,
    `b`); a second-class result must derive from exactly one parameter
  = note: main.ct:1:9: `a` is one of the sources of this result
  = note: main.ct:1:17: `b` is one of the sources of this result
  = help: run `carrot check --explain` to trace the path to this error
error: could not compile main.ct (1 error)
note: for an explanation of an error code, run `carrot explain <code>`
```

The fix is to return an owned `String`, which you build from the two inputs, or to take the inputs one at a time. A
reference to a local variable, or to a parameter the function owns, cannot be returned at all, because the value is
dropped when the function returns. The compiler reports that as E0122.

## Cursors over borrowed input

Carrot has no lifetimes, so a struct or an enum has no reference fields: `text: str` or `tokens: &List<Token>` in a
declaration is error E0120. A lexer, a parser, or any other cursor keeps its *position*, takes the input as a parameter,
and describes what it found with a span, a pair of offsets into that input:

```carrot
struct Span: Copy, Clone {
    start: usize
    end: usize
}

struct Lexer {
    pos: usize
}

fn Lexer.next_word(&mut self, src: str): Option<Span> {
    let bytes = src.as_bytes()
    while self.pos < bytes.len() && bytes[self.pos] == 32 {
        self.pos = self.pos + 1
    }
    if self.pos == bytes.len() {
        return Option.None
    }
    let start = self.pos
    while self.pos < bytes.len() && bytes[self.pos] != 32 {
        self.pos = self.pos + 1
    }
    Option.Some(Span { start: start, end: self.pos })
}

fn main() {
    let src = String.from("let x = 1")
    let mut lexer = Lexer { pos: 0 }
    let mut words: List<Span> = List.new()
    while let Option.Some(span) = lexer.next_word(src) {
        words.push(span)
    }
    for w in words {
        println(src[w.start..w.end])
    }
}
```

Spans and ids (an index into a `List`) are plain values: they can be stored, returned, and collected, and they do not
keep the input borrowed.

A generic struct can hold a view for a shorter job. `Cursor<str>` is then a view itself: it works as a local, a parameter,
or a return value, but it cannot be stored in a field with that type or in a collection.

```carrot
struct Cursor<S> {
    src: S
    pos: usize
}

fn start(src: str): Cursor<str> {
    Cursor { src: src, pos: 0 }
}

fn main() {
    let text = String.from("abc")
    let c = start(text)
    println("{c.pos} {c.src}")
}
```

## Drops

When a value goes out of scope, its drop runs. A type that owns memory or a resource gets that cleanup automatically. A
type can also define its own `Drop` implementation, which runs when a value of that type is dropped:

```carrot
struct Noisy {
    name: String
}

Noisy: Drop {
    fn drop(&mut self) {
        println("drop {self.name}")
    }
}

fn consume(n: Noisy) {
    println("consuming {n.name}")
}

fn main() {
    let a = Noisy { name: String.from("a") }
    let b = Noisy { name: String.from("b") }
    {
        let c = Noisy { name: String.from("c") }
        println("inner {c.name}")
    }
    consume(b)
    println("end of main ({a.name})")
}
```

The program prints each drop as it happens: `c` at the end of its block, `b` when `consume` finishes, and `a` last, when
`main` returns. Values are dropped in the reverse of the order they were created. A moved value is not dropped by the
name it was moved from; it is dropped by its new owner.

A short circuit can skip a move. In `ready && send(message)`, if `send` takes ownership, it receives the message only
when `ready` is true. Otherwise the original owner drops the message at scope exit. After that expression you cannot
read `message` because it may have moved (E0100). The same rule applies to the right side of `||`, which runs only
when the left side is false.

## Heap memory

Heap memory is spelled `Heap<T>`. `Heap.new(value)` moves the value onto the heap and returns a box, and `*box` reads the
value out. The box is dropped with its owner, so memory is never freed twice and never leaked by accident:

```carrot
fn main() {
    let b = Heap.new(41)
    println("{*b + 1}")
}
```

Recursive types such as trees need a `Heap` for the recursive part. See [enums and match](/guide/enums-and-match/).

## Shared ownership

Sometimes several owners need one value. `Shared<T>` is a reference-counted handle. Each `clone()` makes another handle to
the same value, and the value is dropped when the last handle goes:

```carrot
fn main() {
    let a = Shared.new(String.from("shared"))
    let b = a.clone()
    println("count {a.strong_count()} value {b.get()}")
}
```

Use `get()` to borrow the value. A shared value cannot be changed through `get()`. To change a value that several tasks
share, put a `Mutex<T>` inside the `Shared`, as the [concurrency](/guide/concurrency/) chapter shows.

## The short version

- Assigning or passing a non-`Copy` value moves it. Use `.clone()` to keep both.
- A parameter `x: T` takes the value. `x: &T` borrows it, `x: &mut T` borrows it to change it, and the call writes the
  same `&` or `&mut`.
- `&` and `&mut` borrow. A borrow is live until its last use, and a live borrow blocks conflicting access.
- A function can return a view only of one borrowed parameter, and never of a local.
