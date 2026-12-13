# Standard Library, Official Packages, and C FFI

Look up exact signatures in the [standard library API](https://ricardomilos7.github.io/carrot/api/)
(or offline with `carrot std`) instead of guessing them.

## Prelude and Core Types

Available everywhere without imports:
- `Option<T>`, `Result<T, E>`, `Result<T>` (`AnyError`)
- `String`, `str`, `List<T>`, `Map<K, V>`, `Set<T>`, `Deque<T>`
- `Heap<T>`, `Shared<T>`
- `Ordering`, `Reverse<T>`
- `print`, `println`, `eprint`, `eprintln`, `format`, `panic`
- `assert`, `assert_eq`, `assert_ne`

## Standard Library Modules

Reach `std` modules by name (no `carrot.toml` entry required):

| Module | Key Items |
| --- | --- |
| `io` | `read_to_string(path)`, `write_file(path, text)`, `stdin()` (`read_to_string()`, `read_line()`, `is_terminal()`), `stdout()`, `stderr()` |
| `rw` | `Read`, `Write`, `Seek`, `BufRead`, `BufReader`, `BufWriter`, `Cursor`, `copy` |
| `fs` | `File`, `OpenOptions`, `read`, `write`, `append`, `exists`, `read_dir`, `read_dir_entries` (`DirEntry`), `create_dir_all`, `walk`, `metadata` |
| `time` | `Duration`, `Instant`, `SystemTime`, `DateTime`, `sleep` |
| `random` | `Random.seeded(seed)`, `Random.from_entropy()` |
| `env` | `args()` (program name first), `get(name)` (an `Option<String>`), `set`, `remove`, `current_dir`, `set_current_dir` |
| `process` | `exit`, `run`, `Command`, `Stdio`, `Output` |
| `mem` | `swap`, `replace` |
| `iter` | `Iterator<T>`, `Iterable<T>`, `FromIterator<T>`, `collect` |
| `task` | `spawn`, `scope`, `yield`, `JoinHandle`, `Scope` |
| `thread` | `thread.spawn`, `Thread` |
| `channel` | `Channel<T>` (`send`, `recv`, `try_send`, `try_recv`, `close`), `select` |
| `sync` | `Mutex<T>`, `RwLock<T>` |
| `parallel` | `par_iter`, `par_iter_mut`, `par_into_iter`, `par_range` |
| `alloc` | `Allocator`, `Global`, `Arena` |
| `serialize` | `Serialize`, `Deserialize`, `DeError` |

See [Parallel Execution and Blocking I/O](./parallel-execution.md) for when to
use `parallel`, `task`, or `thread` and how to batch file work.

## Closures, Iterators, and Existentials

- A closure passed where a function type is expected (an adapter, `sort_by`,
  a `Fn` parameter) infers its parameter and result types: `|x| x * 2`. A
  closure stored in a plain `let` needs them written: `|x: i32| x * 2`, or
  `|x: i32|: i32 { x * 2 }`. See
  [Collections, Iteration, and Sorting](./collections-and-iteration.md) for
  the item types an adapter passes.
- `Iterable` collections (`List`, slices, arrays, `Map`, ranges) support lazy
  adapters directly (`map`, `filter`, `take`, `enumerate`, `rev`, `fold`,
  `sum`, `any`, `all`) and materialize with `.to_list()` or `.collect<List<T>>()`.

```carrot
interface Describable {
    fn describe(&self): String
}

struct Item {
    label: String
}

Item: Describable {
    fn describe(&self): String { self.label.clone() }
}

fn make_item(label: String): impl Describable {
    Item { label: label }
}

fn main() {
    let nums = [1, 2, 3, 4, 5]
    let evens = nums.iter()
        .filter(|x: &i32|: bool { *x % 2 == 0 })
        .map(|x: i32|: i32 { x * 10 })
        .collect<List<i32>>()
    println("{evens:?}")

    let one = make_item(String.from("one"))
    println(one.describe())

    let mut items = List<any Describable>.new()
    items.push(Item { label: String.from("alpha") })
    for it in items {
        println(it.describe())
    }
}
```

- Use generics (`fn f<T: I>(x: &T)`) or `impl I` for static dispatch (one
  concrete type).
- Many `std` and package readers borrow: `map.get(&key)`, `list.contains(&x)`,
  `json.to_string(&value)`.
- Use `any I` for heterogeneous collections or branches returning different
  concrete types.

## Official Packages

Load any bundled official package with `use <name>`—do **not** add it to
`carrot.toml`:

- `json` — JSON parsing and serialization (`json.to_string`, `json.to_string_pretty`, `json.from_str`)
- `toml` — TOML 1.0.0 parsing and serialization
- `csv`, `yaml`, `xml` — structured data formats
- `http`, `tls` — HTTP/1.1 client (`http`) and TLS 1.2/1.3 over OpenSSL 3 (`tls`)
- `regex` — linear-time Pike VM regular expressions
- `crypto` — hashes, HMAC, HKDF, PBKDF2, ChaCha20-Poly1305, AES-GCM, X25519, Ed25519
- `math` — numeric utilities, statistics, `Vector<N>`, matrices
- `args` — command-line parsing: `derive Args`, flags, options, positionals,
  subcommands, help, completions (see [Command-Line Programs](./cli-programs.md))

## C FFI (`extern "C"`)

- Declare C functions inside `extern "C" { ... }`. Allowed types: integers,
  floats, and `CPtr<T>`.
- Calls to `extern "C"` functions must be inside `unsafe { ... }`.
- Gate OS-specific symbols with `if target.os == target.Os.Linux` (a compile-time condition) (only the
  matching branch is codegen'd).

```carrot
extern "C" {
    fn abs(n: i32): i32
}

fn main() {
    let v = unsafe { abs(-42) }
    println("{v}")
}
```
