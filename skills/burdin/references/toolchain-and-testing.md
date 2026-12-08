# Toolchain, Packages, and Testing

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
