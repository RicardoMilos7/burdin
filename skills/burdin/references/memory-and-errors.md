# Memory, Borrowing, and Errors

## Owned and Reference Parameters

```burdin
struct Counter {
    value: i32
}

fn read_only(c: &Counter): i32 {
    c.value
}

fn increment(c: &mut Counter, delta: i32) {
    c.value = c.value + delta
}

fn consume(c: Counter): i32 {
    c.value * 2
}

fn main() {
    let mut c = Counter { value: 10 }
    println("peek: {read_only(&c)}")
    increment(&mut c, 5)
    println("after mut: {c.value}")
    println("consumed: {consume(c)}")
}
```

- **`c: &Counter`**: shared borrow; caller retains ownership and passes `&c`.
- **`c: &mut Counter`**: exclusive mutable borrow; caller must declare
  `let mut` and pass `&mut c`.
- **`c: Counter`**: moves ownership into the callee (a `Copy` value is copied).
- **Generics** follow the same rules: `fn first<T>(xs: &List<T>): &T` borrows,
  `fn keep<T>(x: T)` owns. A type parameter is never assumed `Copy`.
- **Closures and function types** spell parameters as written: `|x: &T|`,
  `Fn(&T): U`, `FnMut(&mut T)`.
- Older editions: `burdin fix --migrate .` moves a package from 2026 to 2027.

## References and Views

- `&x` creates a read-only reference; `&mut x` creates a mutable reference.
  Dereference with `*r`.
- Borrows are lexical and end at their **last use** in the function.
- `str` and `[T]` are second-class views:
  - Cannot be stored in struct fields, enum variants, or `List`/`Map` (`E0120`).
  - Cannot be returned if derived from more than one borrowed parameter
    (`E0121`), or from a local or an owned parameter (`E0122`).
- References (`&T`, `&mut T`) follow the same rules as these views.
  - Fix `E0121` / `E0122` by returning an owned `String` or `List<T>`.

```burdin
fn first_or_empty(s: str): str {
    if s.len() > 0 { s[0..1] } else { "" }
}

fn combine(a: str, b: str): String {
    "{a}-{b}"
}

fn main() {
    let text = String.from("burdin")
    println("{first_or_empty(text.as_str())}")
    println(combine("a", "b"))
}
```

## Heap and Shared Ownership

```burdin
enum Tree {
    Leaf(i32)
    Node { left: Heap<Tree>, right: Heap<Tree> }
}

fn sum(t: &Tree): i32 {
    match *t {
        Tree.Leaf(v) => v,
        Tree.Node { left, right } => sum(&*left) + sum(&*right),
    }
}

fn main() {
    let t = Tree.Node {
        left: Heap.new(Tree.Leaf(2)),
        right: Heap.new(Tree.Leaf(3)),
    }
    println("sum: {sum(&t)}")

    let shared = Shared.new(String.from("hello"))
    let alias = shared.clone()
    println("{alias.get()} (refs: {shared.strong_count()})")
}
```

## Common Borrow & Move Diagnostics

| Code | Meaning | Idiomatic Fix |
| --- | --- | --- |
| `E0003` | A `&` is missing or extra at a call site (one of many type mismatches) | Write the argument as the parameter takes it: `x`, `&x`, or `&mut x` |
| `E0100` | Use of moved value | `.clone()` before the move, or have the callee take `&T` |
| `E0101` | Move out of borrowed content | Return `.clone()`, or take the parameter by value (`x: T`) |
| `E0103` | Partial move out of a `Drop` type | Move the whole value or `.clone()` the field |
| `E0104` | Value moved in a previous loop iteration | Borrow instead of moving, or `.clone()` inside the loop |
| `E0110` | Exclusivity violation (a `&mut` arg aliases another arg) | Copy/clone one argument or split into separate steps |
| `E0111` | Conflicting borrow while a reference is still live | Finish reading the reference before mutating/moving |
| `E0113` | Mutable use of an immutable binding | Change `let x` to `let mut x` |
| `E0120` | View (`str`, `[T]`, `&T`) stored in struct/enum/collection | Store owned `String`, `List<T>`, or `Heap<T>` |
| `E0121` | Returned view derives from multiple parameters | Return owned `String` / `List<T>`, or split the function |
| `E0122` | Returned view points to a local or an owned parameter | Return an owned value, or borrow the parameter (`&T`) |

Run `burdin explain <CODE>` for the full specification of any diagnostic.

## Error Handling (`Option`, `Result`, `error enum`, `AnyError`)

- **No null, no exceptions.** Use `Option<T>` (`Option.Some(v)`, `Option.None`)
  and `Result<T, E>` (`Result.Ok(v)`, `Result.Err(e)`).
- **`Result<T>`** (one type argument) is shorthand for `Result<T, AnyError>`.
- **`?`** propagates `Option.None` or `Result.Err` (and converts errors via
  `From`).
- **`.context("msg")`** wraps an error into `AnyError` with a context message.
- **`orelse`** provides a fallback value for `Option` or `Result`.

```burdin
error enum AppError {
    Missing(String) "missing key: {0}"
    Parse(ParseIntError) from "invalid integer: {0}"
}

fn parse_port(raw: str): Result<i32, AppError> {
    if raw.len() == 0 {
        return Result.Err(AppError.Missing(String.from("port")))
    }
    let port = i32.parse(raw)?
    Result.Ok(port)
}

fn load_port(raw: str): Result<i32> {
    let port = parse_port(raw).context("reading server config")?
    Result.Ok(port)
}

fn main() {
    let fallback = i32.parse("bad") orelse 8080
    println("fallback: {fallback}")
    match load_port("abc") {
        Result.Ok(p) => println("port: {p}"),
        Result.Err(e) => println("error: {e}"),
    }
}
```
