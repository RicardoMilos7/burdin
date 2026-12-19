---
title: Testing
description: test blocks, assertions, the ? operator in tests, attributes such as should_panic, and running tests with carrot test.
---

A test is a block of code that checks behavior. Tests live next to the code they check, in the same file, and `carrot test`
runs them. They are not part of a normal build, so they add nothing to the program you ship.

## Writing a test

A `test` item has a name in quotes and a body. Use an assertion to state what must hold:

```carrot
fn add(a: i32, b: i32): i32 {
    a + b
}

test "adds two numbers" {
    assert_eq(add(2, 3), 5)?
}

test "addition is commutative" {
    assert_eq(add(2, 7), add(7, 2))?
}
```

Two assertions cover most needs:

| Assertion | Passes when |
| --- | --- |
| `assert(condition)` | the condition is `true` |
| `assert_eq(a, b)` | `a` and `b` are equal |
| `assert_ne(a, b)` | `a` and `b` are different |

Each assertion inside a `test` block returns a `Result`, so it must end with `?` (discarding it is a compile error,
`E0306`). When an assertion fails, the test stops at that line and reports the values, and `?` is how that failure
reaches the test runner. Plain helper functions that do not return `Result` keep the panicking assertions of a normal
build.

In an ordinary function like `fn main(): Result<()>`, write `assert(condition)` without `?`. The language server,
`carrot lint`, `carrot fix`, and `carrot doc` keep that behavior, even in a file with tests. A test build (`carrot test` or
`carrot check --tests`) also makes assertions fallible in helpers that can propagate `AssertError`. Put helpers
that use `assert(condition)?` inside a `group` so they are test-only. In a suite with no `main`, the linter also
accepts top-level helpers that explicitly handle the result. For a shared assertion that should panic in
both builds, use a plain helper returning `()`.

`assert_eq` needs both values to have the same type. To compare a `String` with a `str`, view the `String` with `as_str()`
first, as the [quickstart](/getting-started/quickstart/) shows.

## Running tests

```console
$ carrot test .
test result: 2 passed, 0 failed
```

Pass a package directory, or a single `.ct` file. Extra words after the target filter the tests by name, so
`carrot test . adds` runs only the tests whose names contain `adds`. `carrot test . --list` prints the tests without
running them.

A failing test shows the assertion, the values that differ, and the location, and the summary counts it:

```console
$ carrot test .
---- test "adds wrongly" stderr ----
assertion failed: assert_eq(add(2, 3), 6) at src/main.ct:14:5: 5 != 6
FAIL adds wrongly
test result: 1 passed, 1 failed
```

`carrot test . --list` prints each test's name, one per line, without running anything.

Tests run in parallel by default. Use `-j 1` to run them one at a time when they share something outside the program.

## Attributes

A test can carry attributes, written as `#[...]` before the `test`:

```carrot
fn checked_divide(a: i32, b: i32): i32 {
    if b == 0 {
        panic("division by zero")
    }
    a / b
}

#[should_panic("division by zero")]
test "dividing by zero panics" {
    checked_divide(1, 0)
}

#[ignore]
test "a slow check" {
    assert(checked_divide(10, 2) == 5)?
}
```

| Attribute | Effect |
| --- | --- |
| `should_panic` | The test passes only if the body panics. `should_panic("text")` also requires the panic message to contain `text`. |
| `ignore` | The test is compiled and checked, but not run by default. `carrot test --include-ignored` runs it. |
| `timeout(ms)` | The test fails if it runs longer than `ms` milliseconds. |

A test that should fail cannot fail silently: `should_panic` turns the expected panic into the pass, and an unexpected panic
still fails the test.

## Where tests live

A test block can sit anywhere in a file, and a file can hold many tests. Tests can use private items of their own package. Keep
each test close to the function it checks, so a reader sees the rule and its check together.

Doc comments can also hold examples. A code block in a `///` comment is compiled and run as a test, so an example in the
documentation cannot go out of date. Doc tests reuse the package's pinned dependency resolution: a git dependency stays
on the commit in `carrot.lock` even if the branch moves, and `--locked`, `--offline`, and `--frozen` apply to doc tests
the same way as to ordinary tests. Under `--offline`/`--frozen`, a missing cached dependency is a setup failure rather
than a compile error that a `compile_fail` example could accept. The project's `carrot.lock` is never rewritten by a
doc test.

When testing the native `fonts`, `gpu`, or `radish` package directly, its doc examples keep the same bundled native
bridge as its test blocks. This also works for a copied source-test package: there is no need to point
`CARROT_PACKAGES` at that copy. Other dependencies are still resolved normally, and the compiler never compiles C
files from the package being tested.

```sh
carrot test --release packages/fonts
carrot test --release packages/fonts --doc
```

## Leaks and allocation counts

`carrot test` builds the tests with a checking allocator. A test that passes but leaves memory allocated fails, and the
report names the line of every allocation that leaked.

The checking allocator also counts the blocks it hands out. `__alloc_count()` returns that count, so a test can check how
many allocations a piece of code makes:

```carrot
test "a reserved string grows without allocating" {
    let mut s = String.with_capacity(16)
    let before = __alloc_count()
    s.push_str("hello")
    s.push_str(", world")
    assert_eq(__alloc_count() - before, 0)?
}
```

The count only grows: a reallocation counts as a new block, and freeing a block does not lower it. Outside `carrot test`
there is no checking allocator, so `__alloc_count()` is always 0.

## Testing with tasks

A test that starts tasks should wait for them before it ends, with `join()`, as the [concurrency](/guide/concurrency/)
chapter shows. A test that leaves tasks running may see them finish or not, depending on timing.

## Test annotations, groups, and parameterized tests

Test attributes are annotations, and a `group` takes them as well as a `test`:

```carrot fragment
#[tag("math"), timeout(500)]
group "arithmetic" {
    #[case(1, 2, 3)]
    #[case(name: "zero", 0, 0, 0)]
    test "add" (a: i32, b: i32, want: i32) {
        assert_eq(a + b, want)?
    }

    #[ignore("waiting on backend")]
    test "pending" {
        assert(false)?
    }
}
```

Use `#[values(...)]` on parameters for Cartesian matrices, `#[cases_from("cases.json")]` for JSON-driven tables,
`#[files("testdata/*.in")]` with `assert_golden` and `--update-golden` for file-driven golden tests, and
`#[fixture]` / `#[use_fixture("...")]` for dependency-injected fixtures with automatic `Drop` teardown.

## Assertions, matchers, subtests, and test doubles

- **Structural diffs & helpers:** `assert_eq` formats structural diffs for structs, lists, and multi-line strings;
  `check` / `check_eq` record soft failures and continue; `assert_approx`, `assert_contains`, and
  `assert_unordered_eq` cover floats and collections.
- **Helper locations (`#[track_caller]`):** annotate assertion helpers with `#[track_caller]` so failures report
  the caller's line, and read it with `testing.caller()`.
- **Dynamic subtests & hooks:** take `t: &mut TestContext` for `t.run(...)`, `t.skip(...)`, `t.cleanup(...)`, and
  `t.log(...)`; use `#[before_each]` / `#[after_each]` for per-test lifecycle hooks.
- **Matchers & test doubles:** `std.testing` provides fluent matcher methods (`should_be`, `should_contain`,
  `should_be_some`, `Matcher<T>`, `eventually`, `continually`) and `Calls<Args>` / `Answers<Args, Ret>` for
  hand-written fakes.

## Scheduling, skips, flaky tests, property tests, virtual time, and mutation testing

- **Selection & scheduling:** `--tag`, `--exclude-tag`, `#[only]` (rejected under `--ci`), `#[resource("name")]`,
  `#[serial]`, `--sequential`, `--fail-fast[=N]`, and `--shuffle[=seed]`.
- **Skips & conditions:** `skip("reason")`, `assume(cond)?`, `#[only_if(os/arch/env/command)]`, `#[skip_if(...)]`,
  `#[pass_env("VAR")]`, `--short` + `#[long]`, and `--fail-on-skip`.
- **Flaky & property tests:** `--repeat N`, `--repeat-until-fail`, `#[retries(n)]`, `--no-retries`,
  `--fail-on-flaky`, `--seed <n>`, and `#[property(cases: N)]` with `Arbitrary` / `Gen`.
- **Virtual time, compile-fail, doc outputs, and mutation testing:** `#[virtual_time]` + `testing.advance(...)`,
  `#[deterministic]` + `--explore N`, `#[should_not_compile(code: "...")]`, `// Output:` / `// Unordered output:`
  in doc tests, and `carrot test --mutate` (with `#[no_mutate]` and `--mutate-baseline`).

