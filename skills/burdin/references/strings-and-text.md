# Strings and Text

API: [`str` and `String` in the std docs](https://ricardomilos7.github.io/burdin/api/);
guide: [strings and formatting](https://ricardomilos7.github.io/burdin/guide/strings-and-formatting/).

## `String` and `str`

- `String` owns UTF-8 text and can grow. `str` is a read-only **view** of text
  stored elsewhere (a literal, or a `String`). A string literal is a `str`.
- A function that only reads text takes `s: str`. Pass a literal or a `String`
  as is (no `&`); the caller keeps its `String`.
- `len()` counts **bytes**. Offsets returned by `find`, `find_str`, and
  `match_indices` are byte offsets; `s[a..b]` slices bytes and panics off a
  character boundary (`s.get(a, b)` is the checked form).
- `str` and `String` compare with each other directly: `name == "ana"`,
  `name < "bob"`.

| To | Write |
| --- | --- |
| Make an owned string | `String.from("x")`, `"x".to_string()`, `String.new()` |
| Append | `s.push_str("x")`, `s.push('c')`, `s + "x"` (a new `String`) |
| Interpolate | `"{name} has {n} items"` (a `String`) or `format("{} {}", a, b)` |
| Split | `s.split(",")` (a `str` separator), `s.split_char(',')`, `s.split_whitespace()`, `s.lines()`; for one split point, `s.find_str("=")` then slice (there is no `split_once`) |
| Trim | `s.trim()`, `trim_start()`, `trim_end()`, `strip_prefix("x")` (an `Option<str>`), `strip_suffix("x")` |
| Search | `contains("x")`, `starts_with("x")`, `ends_with("x")`, `find('c')`, `find_str("x")` |
| Change | `replace("a", "b")`, `to_lowercase()`, `to_uppercase()`, `repeat(3)` |
| Parse a number | `i32.parse(s)`, `u16.parse(s)`, `f64.parse(s)` (each a `Result`) |
| Characters | `s.chars()` (lazy), `s.to_char_list()`, `c.is_alphabetic()`, `c.to_digit(10)` |
| Bytes | `s.as_bytes()` (a `[u8]` view), `s.into_bytes()` (a `List<u8>`), `String.from_utf8(list)` |
| Join | `parts.join(", ")` on a `List<String>` |

`split`, `lines`, and friends return lazy iterators of `str` views. Collect
owned pieces with `.collect<List<String>>()` or a typed binding; a
`List<str>` is not allowed (`E0120`):

```burdin
fn main() {
    let text = "  alpha, beta,,gamma  "
    for part in text.trim().split(",") {
        println("[{part}]")
    }
    let parts: List<String> = "a=1;b=2".split(";").collect()
    for p in parts.iter() {
        match p.find_str("=") {
            Option.Some(i) => println("key {p[0..i]} value {p[i + 1..p.len()]}"),
            Option.None => println("no value in {p}"),
        }
    }
    let words = "one two  three".split_whitespace().count()
    println("{words} words, {"a,b".split_char(',').count()} fields")
}
```

`s.split(',')` with a `char` is `E0003` ("expected `str`, found `char`"): use
`s.split(",")` or `s.split_char(',')`.

## Views of Temporaries (`E0123`)

A view (`str`, an iterator over a string, `&T`) cannot be stored in a `let`
when the value it borrows from is a temporary that dies at the end of the
statement:

```burdin fails E0123
fn make(): String {
    String.from("  hi  ")
}

fn main() {
    let t = make().trim()
    println(t)
}
```

Bind the owner first, or turn the view into an owned value in the same
statement. A `for` loop over a temporary's view (`for p in read().split(",")`)
fails the same way, so bind the text first there too:

```burdin
fn make(): String {
    String.from("  hi  ")
}

fn main() {
    let owned = make()
    let t = owned.trim()
    let first = String.from("a,b").split(",").next().map(|p: str|: String { String.from(p) })
    let trimmed = make().trim().to_string()
    println("{t} {first:?} [{trimmed}]")
}
```

## Escapes, Braces, and Control Characters

- Escapes in string literals: `\n \r \t \\ \" \0`. In char literals:
  `\n \r \t \\ \' \0`. There is **no** `\x..` or `\u{..}` escape (`E0001`).
- Every string literal may interpolate, so a literal brace is **always**
  written doubled, even in a literal with no placeholder: `"{{"` is the
  one-character text `{`. A lone `{` is `E0001` ("write `{{` for a literal
  brace").
- Build a control character from its code (`(27 as u32).to_char()`, an
  `Option<char>`), or from bytes (`String.from_utf8(bytes)`):

```burdin
fn esc(): String {
    let bytes: List<u8> = List.from([27])
    String.from_utf8(bytes).unwrap()
}

fn bold(text: str): String {
    let e = esc()
    "{e}[1m{text}{e}[0m"
}

fn main() {
    let mut s = String.new()
    s.push((27 as u32).to_char().unwrap())
    println("{bold("hi")} {s.len()}")
    println("json: {{\"k\": 1}}, set: {{a, b}}")
}
```

## Formatting

- `{name}` and `{expr}` interpolate inside any string literal; `{x:?}` uses
  `Debug` (derive it with `: Debug`).
- Specifiers follow `:`: `[[fill]align][+][#][0][width][.precision][type]`,
  such as `{name:>8}`, `{name:<8}`, `{n:04}`, `{ratio:.2}`, `{n:x}`, `{n:#b}`.
- Positional `{}` placeholders work only in format calls (`println`,
  `format`, `print`, `eprintln`): `println("{} and {}", a, b)`. In a plain
  literal a `{}` with no name is `E0191`.
- `print`/`println` write to standard output, `eprint`/`eprintln` to standard
  error. `println` takes a `str`: a `String` works, a `&String` does not
  (`println("{s}")` always works).

```burdin
fn main() {
    let name = "id"
    let count = 7
    let ratio = 2.0 / 3.0
    println("[{name:>6}] [{name:<6}] [{count:04}] [{ratio:.2}] [{count:x}]")
    println("{} of {}", count, 10)
    let line = format("{}-{}", name, count)
    eprintln("debug: {line:?}")
}
```
