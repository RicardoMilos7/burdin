# Memory, Borrowing, and Errors

## Owned and Reference Parameters

```carrot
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
- Older editions: `carrot fix --migrate .` moves a package from 2026 to 2027.

### Which Parameter Form to Write

| The function... | Parameter | Call site |
| --- | --- | --- |
| only reads text | `s: str` | `f("lit")`, `f(owned)`, `f(owned.as_str())` (the caller keeps a `String`) |
| only reads a list or array | `xs: [T]` | `f(list.as_slice())`, `f(array)` |
| only reads any other value | `x: &T` | `f(&x)` |
| changes the caller's value | `x: &mut T` | `f(&mut x)` (`x` bound with `let mut`) |
| keeps, stores, returns, or consumes the value | `x: T` | `f(x)` (moves; `f(x.clone())` to keep a copy) |
| takes a small `Copy` value (`i32`, `bool`, a `Copy` enum) | `x: T` | `f(x)` (copied) |

```carrot
struct Config {
    name: String,
    verbose: bool,
}

fn describe(cfg: &Config): String {
    "{cfg.name} verbose={cfg.verbose}"
}

fn enable(cfg: &mut Config) {
    cfg.verbose = true
}

fn shout(text: str): String {
    text.to_uppercase()
}

fn total(xs: [i32]): i32 {
    let mut t = 0
    for x in xs {
        t = t + x
    }
    t
}

fn into_name(cfg: Config): String {
    cfg.name
}

fn main() {
    let mut cfg = Config { name: String.from("app"), verbose: false }
    enable(&mut cfg)
    println(describe(&cfg))
    println(shout(cfg.name))
    let nums = List.from([1, 2, 3])
    println("{total(nums.as_slice())}")
    println(into_name(cfg))
}
```

`own` and the `mut` parameter marker belong to edition 2026. At edition 2027
(the default) `own x: T` is `E0002` and `mut x: T` is `E0001`, each with a fix
that deletes the word, because a plain `x: T` already owns its argument:

```carrot fails E0002
fn length(own s: String): usize {
    s.len()
}
```

## References and Views

- `&x` creates a read-only reference; `&mut x` creates a mutable reference.
  Dereference with `*r`.
- Borrows are lexical and end at their **last use** in the function.
- `str` and `[T]` are second-class views:
  - Cannot be stored in struct fields, enum variants, or `List`/`Map` (`E0120`).
  - Cannot be returned if derived from more than one borrowed parameter
    (`E0121`), or from a local or an owned parameter (`E0122`).
  - Cannot outlive a temporary they were taken from (`E0123`): bind the owner
    with `let` first (see [Strings and Text](./strings-and-text.md)).
- References (`&T`, `&mut T`) follow the same rules as these views.
  - Fix `E0121` / `E0122` by returning an owned `String` or `List<T>`.
- Through a reference, fields and methods auto-dereference, but a whole value
  needs `*`: `(*r).clone()` copies the referenced value, while `r.clone()` on a
  `&String` only copies the reference.

```carrot
fn first_or_empty(s: str): str {
    if s.len() > 0 { s[0..1] } else { "" }
}

fn combine(a: str, b: str): String {
    "{a}-{b}"
}

fn main() {
    let text = String.from("carrot")
    println("{first_or_empty(text.as_str())}")
    println(combine("a", "b"))
}
```

## Lexers, Parsers, and Other Cursors

There are no lifetimes and no reference fields. Store the position, pass the
input to each method, and record results as spans or `List` indices:

```carrot
struct Span: Copy, Clone {
    start: usize
    end: usize
}

struct Lexer {
    pos: usize
}

fn Lexer.next_byte(&mut self, src: str): Option<Span> {
    if self.pos == src.len() {
        return Option.None
    }
    self.pos = self.pos + 1
    Option.Some(Span { start: self.pos - 1, end: self.pos })
}

fn main() {
    let src = String.from("ab")
    let mut lexer = Lexer { pos: 0 }
    while let Option.Some(span) = lexer.next_byte(src) {
        println(src[span.start..span.end])
    }
}
```

## Generic Structs with String Views

Use the same pattern as `Cursor<str>` for specs built from literals. Declare
the fields as `S` so `LangSpec<str>` can carry literal views without allocating
a `String` per field. Convert only the fields you need to keep in an owned
result.

```carrot
struct LangSpec<S> {
    name: S,
    line_comment: S,
}

fn detect(extension: str): Option<LangSpec<str>> {
    match extension {
        "ct" => Option.Some(LangSpec { name: "Carrot", line_comment: "//" }),
        "py" => Option.Some(LangSpec { name: "Python", line_comment: "#" }),
        _ => Option.None,
    }
}

struct ReportRow {
    language: String,
}

test "literal-backed spec and owned report row" {
    let spec = detect("ct").unwrap()
    assert_eq(spec.line_comment, "//")?
    let row = ReportRow { language: spec.name.to_string() }
    assert_eq(row.language.as_str(), "Carrot")?
    assert(detect("txt").is_none())?
}
```

`LangSpec<str>` and `Option<LangSpec<str>>` are second-class. They can be
locals, parameters, or return values under the usual view lifetime rules.
`detect` returns literal views. When returning views into caller-owned text,
derive them from at most one borrowed parameter. A view-bearing spec cannot
go into a stored field, an enum payload, a `const`, or a container such as
`List`, `Map`, `Heap`, or `Shared` (E0120). Use `LangSpec<String>` when you need
to store the whole spec, or when it must outlive the text it came from.

## Heap and Shared Ownership

```carrot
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

## Sharing Immutable Config and Rule Sets

Give each worker an owned clone of a `Shared<List<IgnoreRule>>` handle. Cloning
the handle increments an atomic reference count and reuses the list and its
strings. The payload must implement both `Send` and `Sync` to share a
`Shared<T>` across tasks or threads.

For directory-local additions, copy on write explicitly. Clone the list with
`(*shared.get()).clone()`, append the new rules, then wrap the new list in `Shared`.
Jobs that inherit their parent's rules only need the handle clone.

```carrot
struct IgnoreRule : Clone {
    pattern: String,
}

fn with_rule(parent: &Shared<List<IgnoreRule>>, pattern: str): Shared<List<IgnoreRule>> {
    let mut rules = (*parent.get()).clone()
    rules.push(IgnoreRule { pattern: pattern.to_string() })
    Shared.new(rules)
}

test "workers share inherited rules and can extend them locally" {
    let defaults = Shared.new(List<IgnoreRule>.new())
    let parent = with_rule(&defaults, "target")

    let inherited = parent.clone()
    let worker = thread.spawn(|| {
        let child = with_rule(&inherited, "build")
        child.get().len()
    })

    assert_eq(worker.join(), 2)?
    assert_eq(parent.get().len(), 1)?
    assert(defaults.get().is_empty())?
}
```

## Common Borrow & Move Diagnostics

| Code | Meaning | Idiomatic Fix |
| --- | --- | --- |
| `E0001` | Syntax error; at edition 2027 also a `mut` parameter | Delete `mut`; rebind with `let mut x = x` |
| `E0002` | Unknown name; at edition 2027 also `own` on a parameter | Delete `own`: `x: T` already owns its argument |
| `E0003` | A `&` is missing or extra at a call site (one of many type mismatches) | Write the argument as the parameter takes it: `x`, `&x`, or `&mut x`; a loop variable over `.iter()` usually needs `&x` |
| `E0100` | Use of moved value | `.clone()` before the move, or have the callee take `&T` |
| `E0101` | Move out of borrowed content (also a non-`Copy` enum used inside a closure) | Return `.clone()`, take the parameter by value (`x: T`), or derive `Copy` on a small enum |
| `E0103` | Partial move out of a `Drop` type | Move the whole value or `.clone()` the field |
| `E0104` | Value moved in a previous loop iteration | Borrow instead of moving, or `.clone()` inside the loop |
| `E0110` | Exclusivity violation (a `&mut` arg aliases another arg) | Copy/clone one argument or split into separate steps |
| `E0111` | Conflicting borrow while a reference is still live | Finish reading the reference before mutating/moving |
| `E0113` | Mutable use of an immutable binding | Change `let x` to `let mut x` |
| `E0120` | View (`str`, `[T]`, `&T`) stored in struct/enum/collection | Store owned `String`, `List<T>`, or `Heap<T>` |
| `E0121` | Returned view derives from multiple parameters | Return owned `String` / `List<T>`, or split the function |
| `E0122` | Returned view points to a local or an owned parameter | Return an owned value, or borrow the parameter (`&T`) |
| `E0123` | A view bound with `let` outlives the temporary it borrows from (`let t = make().trim()`) | Bind the owner first (`let s = make()`, then `s.trim()`), or own the result (`.to_string()`) |

Run `carrot explain <CODE>` for the full specification of any diagnostic.

## Error Handling (`Option`, `Result`, `error enum`, `AnyError`)

- **No null, no exceptions.** Use `Option<T>` (`Option.Some(v)`, `Option.None`)
  and `Result<T, E>` (`Result.Ok(v)`, `Result.Err(e)`).
- **`Result<T>`** (one type argument) is shorthand for `Result<T, AnyError>`.
- **`?`** propagates `Option.None` or `Result.Err` (and converts errors via
  `From`).
- **`.context("msg")`** wraps an error into `AnyError` with a context message.
- **`orelse`** provides a fallback value for `Option` or `Result`.

```carrot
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

### `main` Returning `Result`, and the Combinators

`main(): Result<()>` lets `?` propagate to the top: the error (with every
`.context(...)` layer, outermost first) goes to standard error and the program
exits with a failure status. `ok_or` turns a missing `Option` into an error:

```carrot
error enum ConfigError {
    Missing(String) "missing setting: {0}",
    BadPort(ParseIntError) from "bad port: {0}",
}

fn port_from(raw: Option<String>): Result<u16, ConfigError> {
    let text = raw.ok_or(ConfigError.Missing(String.from("PORT")))?
    let port = u16.parse(text.as_str())?
    Result.Ok(port)
}

fn main(): Result<()> {
    let port = port_from(env.get("APP_PORT")).context("reading the configuration")
    match port {
        Result.Ok(p) => println("port {p}"),
        Result.Err(e) => eprintln("error: {e}"),
    }
    let fallback = port_from(Option.Some(String.from("8080")))?
    println("fallback {fallback}")
    Result.Ok(())
}
```

`Option` has `map`, `and_then`, `filter`, `unwrap_or`, `unwrap_or_else`,
`map_or`, `ok_or`, `is_some_and`, and `take`; `Result` has `map`, `map_err`,
`and_then`, `unwrap_or`, `ok`, and `err`. These consume the value, so a closure
over `Option<&T>` (from `list.first()` or `map.get(&k)`) receives `&T`: write
`.map(|s: &String|: String { (*s).clone() })`. There is no `Option.as_ref` or
`Option.copied`; use `match` or a `map` that dereferences (`*x`).
