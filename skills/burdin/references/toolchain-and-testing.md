# Toolchain, Packages, and Testing

Docs: the [CLI reference](https://ricardomilos7.github.io/burdin/reference/cli/) and the
[testing guide](https://ricardomilos7.github.io/burdin/guide/testing/); `burdin help <command>` lists every flag.

## Package Layout and Modules

```text
my_app/
  burdin.toml
  burdin.lock          (created when dependencies or official packages are used)
  src/
    main.bd            (binary entry point; or lib.bd for a library)
    util.bd            (module `util`)
    net/
      client.bd        (module `net.client`)
```

- Every `.bd` file under `src/` is a module; its path from `src/` is its
  module name (`src/net/client.bd` -> `net.client`).
- `use util` imports the module (`util.helper()`); `use util.{helper}` imports
  the symbol directly; `use net.client as c` aliases it.
- Items are public within their package by default; `priv` hides an item from
  other packages.
- There is no `pub`. A library's modules are reachable by path
  (`use mylib.net.client.Client`), and a `use` in `src/lib.bd` re-exports what it
  imports (`use net.client.{Client}` makes `use mylib.Client` work); `priv use`
  there does not re-export.

### `burdin.toml`

```toml
[package]
name = "my_app"
version = "0.1.0"
edition = "2027"            # the default; `burdin new` writes it

[dependencies]
geo = { path = "../geo" }
```

- Add dependencies with `burdin add <name> --path <path>` or
  `burdin add <name> --git <url>`.
- **Never** add official packages (`json`, `toml`, `csv`, `yaml`, `xml`, `http`,
  `tls`, `regex`, `crypto`, `math`) to `burdin.toml`; just write `use json`.

## Essential CLI Commands

| Command | Alias | Purpose |
| --- | --- | --- |
| `burdin check .` | `c` | Type-check and memory-check without codegen (fastest) |
| `burdin build .` | `b` | Compile executable (`-o <out>`, `--release`, `--target <triple>`) |
| `burdin run .` | `r` | Build and run (`burdin run file.bd -- arg1`) |
| `burdin test .` | `t` | Compile and run `test` blocks (`--list`, `-j 1`, filter arg) |
| `burdin bench .` | `bn` | Run `bench` blocks (`--save-baseline`, `--baseline`) |
| `burdin fmt .` | `f` | Format code in Burdin's single canonical style (`--check`) |
| `burdin lint .` | `l` | Run lints (`--fix` to apply safe fixes, `--explain <lint>`) |
| `burdin fix .` | `fx` | Apply machine-applicable compiler + linter fixes |
| `burdin doc .` | `d` | Generate HTML + JSON documentation site (`--serve [--port <n>]` to serve it on localhost) |
| `burdin std` | — | Serve the standard library docs on `127.0.0.1` (a free port unless `--port`), offline; also `burdin doc --std --output-format json` for machine-readable API |
| `burdin expand .` | `xp` | Show source after comptime, derives, defaults, and operators |
| `burdin explain <code>` | `ex` | Print reference entry for an error code (e.g. `E0100`) |
| `burdin lsp` | — | Start the Language Server Protocol server on stdio |

Use `burdin help <command>` for full flags.

## Testing and Leak Checking

- `burdin test` compiles tests with a **checking allocator**: any memory leaked
  during a passing test fails the test and reports the allocation site.
- Doc comments (`///`) containing ` ```burdin ` blocks are compiled and run as
  doctests.

```burdin
fn add(a: i32, b: i32): i32 {
    a + b
}

fn fail_now() {
    panic("boom")
}

test "addition works" {
    assert_eq(add(2, 3), 5)?
    assert_ne(add(2, 3), 6)?
    assert(add(0, 0) == 0)?
}

#[should_panic("boom")]
test "expected panic" {
    fail_now()
}

test "zero extra allocations after reserve" {
    let mut s = String.with_capacity(16)
    let before = __alloc_count()
    s.push_str("burdin")
    assert_eq(__alloc_count() - before, 0)?
}
```

Test attributes go before the test, as `#[...]`:
- `#[should_panic]` or `#[should_panic("substring")]`
- `#[ignore]` (run with `burdin test --include-ignored`)
- `#[timeout(ms)]`

`burdin check . --tests` type-checks the `test` blocks without running them; a
plain `burdin check .` or `burdin build .` skips them.

## Testing and Fixtures

Each test runs in **its own process, in a fresh, empty temporary directory**
that is removed afterwards. It is **not** the package root, so a test cannot
read `burdin.toml`, `src/`, or a `testdata/` folder by a relative path, and two
tests never see each other's files. `TMPDIR`, `TMP`, and `TEMP` point at the
same directory, and `env.args()` belongs to the runner.

Build the files a test needs inside the test:

```burdin
fn count_lines(path: str): Result<usize> {
    let text = io.read_to_string(path)?
    Result.Ok(text.lines().count())
}

fn main() {
    println("ok")
}

test "counts the lines of a fixture" {
    fs.create_dir_all("fixture/sub")?
    io.write_file("fixture/sub/a.txt", "one\ntwo\n")?
    fs.write("fixture/raw.bin", "x".as_bytes())?
    assert_eq(count_lines("fixture/sub/a.txt")?, 2)?
    fs.remove_dir_all("fixture")?
}

test "each test starts empty" {
    assert(!fs.exists("fixture"))?
}
```

- Cleaning up (`fs.remove_dir_all`) is optional, since the runner removes the
  directory, but it keeps a test honest when it is run another way.
- For fixed input data, keep it in the test as a string literal, or `embed` it
  from a file beside the source file (`const INPUT: str = embed("input.txt")`
  in `src/`); `embed` reads at compile time, so the working directory does not
  matter.
- Test the logic, not the process: have `main` call a function that takes the
  arguments and the input text (`fn run(args: &List<String>, input: str):
  Result<String>`), and test that function. For `args`, use
  `Cli.try_parse(&split_args("..."))` (see [Command-Line Programs](./cli-programs.md)).

## Formatting Workflow

`burdin fmt` has one style and no options. It writes `struct P : Copy {`,
puts each field on its own line ending in `,`, sorts `use` lists, and expands
one-line `if`/`else` bodies, so code that compiles is often not yet formatted.

1. After editing, run `burdin fmt .` (or `burdin fmt <file.bd>`). It rewrites
   files in place.
2. Then `burdin fmt --check .` writes nothing, prints each file that is not
   formatted, and exits non-zero when there is one. Use it in CI, not as the
   first step: running `--check` right after an edit reports the edited files
   even when they are correct. `burdin fmt --diff .` shows what would change.
3. Run `burdin check .` (or `burdin test .`) after formatting; the formatter
   never changes meaning, but a syntax error stops it.

## Build Scripts (`build.bd`)

A `build.bd` next to `burdin.toml` is a separate program run before the
package compiles, with the package directory as `env.args()[1]` and the output
directory as `env.args()[2]`. Every `.bd` file it writes under
`<out>/src/` becomes a module of the package. Use it to turn manifest data or
other files outside `src/` into constants (`embed` cannot reach `..`):

```burdin fragment
// build.bd
fn main(): Result<()> {
    let args = env.args()
    let manifest = io.read_to_string("{args[1]}/burdin.toml")?
    let mut version = String.from("0.0.0")
    for line in manifest.lines() {
        if let Option.Some(rest) = line.trim().strip_prefix("version = ") {
            version = rest.replace("\"", "")
        }
    }
    io.write_file("{args[2]}/src/manifest.bd", "const VERSION: str = \"{version}\"\n")?
    Result.Ok(())
}
```

```burdin fragment
// src/main.bd
use manifest.VERSION

fn main() {
    println("lines {VERSION}")
}
```

The driver reruns the script only when `build.bd`, `burdin.toml`, the
compiler, or an input listed in `<out>/inputs` changes. A dependency's build
script runs only when the entry package grants it (`[build] allow = ["dep"]`).
