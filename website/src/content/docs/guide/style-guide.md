---
title: Style guide
description: Naming, package and module layout, error handling, ownership conventions, and test organization for Carrot code.
---

Carrot has one formatter and a linter, so whitespace and many mechanical choices are settled by the tools. This guide
covers the choices they do not make: what to call things, how to split a package into modules, which error and ownership
forms to prefer, and where tests belong. Run `carrot fmt .` and `carrot lint .` in a package to follow the mechanical
rules automatically.

## Naming

Names follow the same table the linter enforces (`carrot lint`):

| Kind | Convention | Examples |
| --- | --- | --- |
| Functions, methods, parameters, locals, fields, modules | `snake_case` | `parse_port`, `retry_count` |
| Structs, enums, variants, interfaces, type aliases, derives, type parameters | `PascalCase` | `RetryPolicy`, `ConfigError`, `T` |
| Constants and const generic parameters | `SCREAMING_SNAKE_CASE` | `MAX_RETRIES`, `N` |

A leading underscore marks a binding that is intentionally unused, such as `_unused` or `_`, and the linter ignores it
when checking case. Digits are allowed. An uppercase name in a pattern is a variant or a constant, not a binding.

Use names that say what a value means, not its type: `attempts` and `timeout_ms` read better than `n` and `value`. Keep
one concept under one name across a package. When a name must match an external symbol, suppress the lint at that item
with `// lint: allow(non_snake_case)` instead of disabling the lint for the whole package.

```carrot
const DEFAULT_RETRIES: usize = 3

struct RetryPolicy: Copy, Clone, Debug {
    max_retries: usize
}

enum RetryDecision {
    Done,
    TryAgain,
}

fn should_retry(policy: &RetryPolicy, attempts: usize): bool {
    attempts < policy.max_retries
}

test "a policy stops once the attempt limit is reached" {
    let policy = RetryPolicy { max_retries: DEFAULT_RETRIES }
    assert(should_retry(&policy, 2))?
    assert(!should_retry(&policy, 3))?
}
```

## Package and module layout

A package is a folder with a `carrot.toml` manifest. A binary package has `src/main.ct`; a library package has
`src/lib.ct` instead. Every `.ct` file under `src/` is a module named by its path, so `src/server/request.ct` is the
module `server.request`.

Organize modules around one cohesive responsibility and name them after that responsibility. Prefer a few focused
modules over one `utils.ct` that everything imports. A package might look like this:

```text
config/
  carrot.toml
  src/
    main.ct           the program entry point
    config.ct         reading and validating configuration
    server/
      request.ct      request parsing
      response.ct     response writing
```

Keep `src/main.ct` thin: read the arguments, call into the package's modules, and turn a failure into the program's
exit status. Library code in those modules is then easy to test and reuse.

A library's root module, `src/lib.ct`, is its public facade. Re-export the types and functions callers should use with
`use`, and mark implementation details `priv`. A `use` in the root module re-exports its names; a `priv use` keeps an
import local. Callers should import from the package root, which leaves the internal module layout free to change.

Document each public item with a `///` comment and a small runnable example. A commented example is compiled and run as
a test, so it cannot drift away from the code. The `missing_docs` lint checks for missing documentation when you turn it
on in `[lint]`.

## Error handling

Use `Option<T>` when a value may simply be absent, and `Result<T, E>` when an operation can fail in a way the caller
needs to know about. A package's fallible API should return a named `error enum`: each variant carries a plain-language
message, and a wrapper variant uses `from` to convert a lower-level error so `?` can propagate it.

Keep details the caller may inspect in fields, and put the human-readable wording in the variant's message. Add
`.context("...")` where a layer can say what it was trying to do; that turns a typed error into the dynamic `AnyError`
with the context kept alongside the original error.

Propagate errors with `?` instead of matching every `Result` by hand. Reserve `unwrap()` and `expect("...")` for
invariants that a caller cannot break, and use `expect` with a message that names the invariant. `panic` is for bugs,
not for invalid user input or expected I/O failures. A program's `main` can return `Result<()>`, letting `?` carry an
error out and letting the runtime print the message and set the exit status.

Do not drop a `Result` or `Option` silently. Handle it, propagate it, or write `let _ = value` when ignoring the result
is deliberate; the `unused_result` lint (`L0024`) reports accidental discards.

```carrot
error enum ConfigError {
    Missing(String) "missing configuration key {0}"
    NotANumber(ParseIntError) from "not a number: {0}"
}

fn parse_port(text: str): Result<i32, ConfigError> {
    if text.len() == 0 {
        return Result.Err(ConfigError.Missing(String.from("port")))
    }
    let port = i32.parse(text)?
    Result.Ok(port)
}

fn load_port(): Result<i32> {
    let port = parse_port("8080").context("reading the server configuration")?
    Result.Ok(port)
}

fn main(): Result<()> {
    let port = load_port()?
    println("listening on port {port}")
    Result.Ok(())
}
```

## Ownership conventions

Let each signature say what the function does with the caller's value. A parameter `value: T` owns its argument,
`value: &T` borrows it read-only, and `value: &mut T` borrows it exclusively; at the call site write `f(value)`,
`f(&value)`, or `f(&mut value)`. Methods use the same three forms as receivers: `&self` reads, `&mut self` changes,
and `self` consumes.

Take `&T` when a function only reads a value, `&mut T` when it changes the value in place, and `T` when it stores,
returns, or otherwise needs to own the value. For text and sequences, take the view types `str` and `[T]` when no
ownership is needed, and build an owned `String` or `List<T>` only when the value must outlive the call or be stored.

Return an owned value when the result is newly built; return a view or reference only when it comes from one borrowed
parameter or from `&self`. Structs, enums, and collections store owned values, not references. A parser or cursor keeps
its position and takes its input as a parameter rather than storing a view of it.

Use `.clone()` when two independent owners are genuinely needed, and move the original when it is the last use. Keep
borrows short, splitting a read and a later write into separate statements. The linter catches common ownership
mistakes: `redundant_clone` (`L0011`), `borrow_could_own` (`L0014`), `unused_mut` (`L0013`), and `large_copy_in_loop`
(`L0012`).

```carrot
struct Cart {
    items: List<String>
}

Cart {
    fn add(&mut self, item: String) {
        self.items.push(item)
    }

    fn count(&self): usize {
        self.items.len()
    }
}

fn summary(cart: &Cart): String {
    let count = cart.count()
    format("{count} item(s)")
}

fn main() {
    let mut cart = Cart { items: List<String>.new() }
    let item = String.from("apple")
    cart.add(item)
    println("{}", summary(&cart))
}
```

## Test organization

Put unit tests in the same file as the code they test, usually at the end of the file, so a change to a rule and its
test stay together. A `test` block has a short name describing the behavior, not the function name. Inside a test the
assertions return a `Result`, so write `assert(condition)?`, `assert_eq(left, right)?`, or `assert_ne(left, right)?`.
Mark an expected panic with `#[should_panic("message")]` and a test that needs an explicit reason to be off by default
with `#[ignore("reason")]`.

A library can put tests of its public API in integration test targets under `tests/<name>.ct` or
`tests/<name>/main.ct`. Those files import the package through its root module and run alongside unit and doc tests.
Keep fixtures next to the test target. Each test process runs in a fresh temporary working directory with a minimal
environment and may run in parallel with other tests, so tests must create their own files, avoid shared mutable state,
and not depend on one another's order or on the working directory.

A fenced code block in a `///` doc comment is compiled and run as a test too. Prefer a runnable example for each public
item, and use `// Output:` or `#[should_not_compile(...)]` when the documentation is about output or an error rather
than a value.

```carrot
fn clamp_percent(value: i32): i32 {
    if value < 0 {
        0
    } else if value > 100 {
        100
    } else {
        value
    }
}

test "clamp_percent keeps values inside the range" {
    assert_eq(clamp_percent(50), 50)?
    assert_eq(clamp_percent(-4), 0)?
    assert_eq(clamp_percent(140), 100)?
}

fn divide(a: i32, b: i32): i32 {
    if b == 0 {
        panic("division by zero")
    }
    a / b
}

#[should_panic("division by zero")]
test "division by zero panics" {
    divide(1, 0)
}
```

## Check your code

Run these commands from the package directory before committing. `carrot fmt .` rewrites files in place;
`carrot lint --fix .` applies the linter's safe fixes, and the checker prints the findings that still need a decision.

```console
$ carrot fmt --check .
$ carrot lint .
$ carrot test .
```

The linter levels can be configured per package in `[lint]`, and an individual exception can be suppressed above the
item with `// lint: allow(<lint>)`. Use a suppression for a specific external constraint, not to silence a convention
across a file.
