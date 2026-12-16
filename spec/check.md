# `carrot check`

The type-check-only command (stage 3; issue #237). It runs the compiler's front end and every memory check and stops
before code generation, so it is fast enough for CI gates and editor feedback and needs neither LLVM work nor a linker.
This file is the exact behavior, with a rule ID for each point and the tests that cover it.

Every behavior below is covered by `carrot_test_driver check_check`, which runs the fixtures under `tests/check/` and checks the
command against the whole conformance suite. A fixture is a `.ct` file (or a package under `tests/check/packages/`)
whose `//~ E0000` markers name the exact diagnostics, by file and line, that the command must report; a fixture with no
markers proves that nothing is reported. The `//% args:`, `//% exit:`, and `//% stderr:` header lines set the command
line, the exit status, and the text the output must contain. The golden files in `tests/check/golden/` hold the whole
output of every failing fixture. The Rust unit tests in `crates/carrot_driver/src/check.rs` cover the command line.

## The command

```
carrot check <file.ct | package directory> [--release | --profile <name>] [--tests] [--const-steps <n>] [diagnostics]
      [--explain-ownership [--fn <name>] [--format <text|json>]] [--explain]
carrot check <workspace root or member> -p <member>... | --workspace [--exclude <member>]... [--tests] [options]
```

`diagnostics` is the group of options every command shares (`--diagnostic-format`, `--color`, `--no-color`, `--width`,
`--error-limit`; the driver contract in `README.md`).

**CK1. The same front end as a build.** `carrot check` loads the target like `carrot build` does and runs the same
stages in the same order: build scripts, parsing, name resolution and type checking (including monomorphization), the
return-origin, move, and borrow checks, and compile-time evaluation (constants, compile-time conditions, `embed`). It is one function,
`front_end` in `crates/carrot_driver/src/main.rs`, which `build`, `run`, `test`, and `lint` call too, so a diagnostic
cannot be reported by one command and missed by another. The command exits 0 exactly when `carrot build` would reach code
generation, and 1 when the front end reports an error. A `main` is required (E0002, "the program has no `main`
function"), as it is for a build.
Tests: every fixture; every conformance test (`compile-fail` programs report exactly their markers, every other program
is accepted); `err_*` fixtures against `carrot build` line for line.

**CK2. Nothing is generated.** The command runs no code generation and no linker: it succeeds without `cc`, writes no
executable, object, or IR, and has no option for one. The only file it writes is what it checked of a package, under
`target/carrot/incremental/`, which the next command reuses (`spec/query.md`, QL13). The options of a build that only matter for its output
(`-o`, `--emit-ir`, `-g`, `--strip`, `--lto`, the PGO options, `--link-lib`, `--emit-deps`) are usage errors. A package
with a `build.ct` still runs its script, because a generated module has to exist before the modules are read (see
`spec/build-scripts.md`, BS3-BS4), and a script is built and run, so that one needs the linker.
Tests: `a clean check with no linker`, `checking a package wrote files or needed a linker`, the rejected options.

**CK3. Output.** The diagnostics are printed to standard error in the chosen format, exactly as `carrot build` prints
them (`--diagnostic-format`, `--color`, `--width`, `--error-limit`), and a failed check ends with `error: could not check
<target> (N errors)` (and, in the human format, the note about `carrot explain`); the JSON format ends with the check
summary of CK12 instead of the build's `summary` object. Warnings are printed too and do not fail the check. In the
human and short formats, a check with no errors and no warnings prints nothing at all, on either stream (in the JSON
format it prints its check summary alone, CK12). The SARIF format follows `spec/diagnostics.md` (DG11): a check is a CI gate like a
build, so it writes one log even when the package is clean, and the log is the only thing on standard error. Standard
output is never used.
Tests: the goldens, `ok_program.ct` (silent), `ok_warning.ct`, the JSON (CK12), `--error-limit`, the human-format and
SARIF checks.

**CK4. Every error is reported.** Like a build, a check reports every error of the front end, not the first. A file
with a syntax error is not type checked: its own checks are not reported, but every other module is, and the other
modules are checked against the declarations the broken file did read (its `ast::File` keeps every item it parsed). A
declaration the parser could not read (`ast::File::unparsed`, the source of each item the parser recovered from) is
missing from that tree, so a diagnostic in another module is a follow-on of it, and is not reported, when its span or
a backticked name in its message mentions a name the unreadable declaration declares: an item's name, the method
names of a `fn`, the interface and type of an `impl` header, the variants of an `enum`, and the leaf names of a
`use`. Parameter names, fields, payload types, and module paths are not declared names. A name that only parsed
declarations declare is never a follow-on, so an error that names it is reported. When in doubt the follow-on is dropped: a diagnostic in a
file with a syntax error never survives, and a missing `main` is not reported when the unreadable declarations declare
`main`. The syntax errors themselves are always reported. With syntax errors the program is not returned (the
language server keeps its last good one), and compile-time evaluation never runs (`spec/const-eval.md`, CE1).
The rule lives in `crates/carrot_query/src/follow_on.rs`, so a build, a check, and a language server report the same.
Tests: `err_syntax_declared.ct` (a broken function is not reported, and neither is a mismatch in the broken file),
`packages/syntax_neighbors` (a broken module's neighbors are checked against what it parsed), `packages/syntax_no_main`
(a `main` that did not parse), `err_types.ct` and `err_syntax.ct` (one file, unchanged), and the unit tests of
`follow_on.rs`.

**CK5. `test` blocks: `--tests`.** A plain check does not declare or check `test` blocks, and neither does a build. With
`--tests` the package is loaded the way `carrot test` loads it: the `test` blocks and their attributes are checked, and a
package without `src/main.ct` is accepted (a library package; its entry module is the one other packages import, or its
first module), so `--tests` is also how a library is checked. In this mode `main` is not looked up, so a wrong
signature of `main` is not reported; check without `--tests` for that.
Tests: `lib_tests` and `tests_error` packages, the `test-compile-fail` and `carrot-test` conformance tests.

**CK6. The profile.** The profile changes what the front end does in two places: error trace frames are recorded only
when the profile's `debug-assertions` is on (`spec/errors.md`, ERR7), and compile-time evaluation follows its
`overflow-checks` and `debug-assertions` (`spec/const-eval.md`). `--profile <name>` selects one
(`spec/profiles.md`); `--release` is `--profile release`, and the default is `dev`. `-O<n>` is accepted
for the same reason, and changes nothing: a check generates no code, so no optimization level applies (BP4).
Tests: `--release on a clean program`, the `release-only` conformance tests.

**CK7. `--const-steps <n>`.** Sets the step budget of each compile-time evaluation, as for a build
(`spec/const-eval.md`, CE8). `0` and non-numbers are usage errors.
Tests: `budget.ct` (fine with the default budget, E0225 with 1000 steps), the usage-error checks.

**CK8. Exit statuses.** 0: no errors (warnings allowed). 1: the front end reported errors, or the package could not be
loaded or read (a missing target, an unreadable file, a missing `main.ct`, a failing build script). 2: a usage error (a
missing target, an unknown option, a bad value); the usage is printed after the message. `--help` prints the command's
help (usage, options, and notes) to standard output and exits 0.
Tests: the exit status of every fixture, the missing target, the usage-error checks, `--help`.

**CK9. `--print-instances`.** After a clean check the command prints the monomorphization report (`spec/inspect.md`,
INS12-INS15) to standard output; `--format json` makes it one JSON object. A check with errors prints the diagnostics and
no report, and `--format` without `--print-instances` is a usage error.
Tests: `carrot_test_driver check_inspect` (`check_print_instances`).

## Ownership events and annotations

**CK10. `--explain-ownership`: the ownership lens on the command line.** The memory checks already record every move,
copy, borrow, drop, drop flag, argument convention, and derived clone of a body. `carrot check --explain-ownership`
adds a stable event list to that output (no new analysis) and prints each source function of the entry package with
margin annotations, in source order:

```
fn main (ownership/moves.ct:12):
  12 | fn main() {
  13 |     let a = Point { x: 1, y: 2 }
  14 |     let b = a
     | move a -> b
  15 |     take(b)
     | call arg `p`: own
     | move b
  19 |     let q = p.clone()
     | call arg `self`: read
     | clone p (derived)
     | drop q
  21 | }
```

The event kinds (`carrot_tir::OwnershipEvent`, exposed as `carrot_query::OwnershipEventInfo`) are `declare`, `move`
(with the destination when there is one), `copy`, `borrow` (shared or mutable), `drop` (with whether a runtime flag
guards it), `drop_flag`, `call_arg` (the parameter's name and `read`/`mut`/`own` convention), and `clone` (with
whether `Clone` is derived). A drop is anchored at the closing brace of the scope that drops it; a move or borrow, at
the expression that performs it. A move whose value is left behind as a statement temporary is a `drop temporary`.
The compiler's own generated code — an interpolated string's hidden formatter, a desugared loop counter — is left out
of the list, because it is not source the user wrote.

`--fn <name>` prints only the function with that name, its qualified name (`geometry.Rect.area`), or its last
component (`area`). `--format json` prints the same functions and events as one JSON array, one function per line,
each with the event's `kind`, its span in the JSON location shape of `spec/diagnostics.md` (DG2), and the kind's
fields (`local`, `path`, `target`, `mutable`, `conditional`, `parameter`, `convention`, `derived`). The generic
standard library, generic instantiations, and compiler-generated items are not printed. The command prints the
annotations on standard output; diagnostics still go to standard error, and the exit status is the usual one. The
`--fn` and `--format` options need `--explain-ownership`; anything else is a usage error (exit 2).
Tests: `tests/check/ownership/` (one fixture per rule family: moves and copies, borrows, drops and reassignment,
partial moves and `Heap`, temporaries), `ownership_*` goldens, and the `--fn`/`--format json` checks in
`carrot_test_driver check_check`.

**CK11. `--explain`: the path to a memory error.** For each diagnostic of a memory code (E0100, E0101, E0103, E0104,
E0110, E0111, E0121, E0122, E0123), the command prints a trace after the diagnostics, on standard error:

```
trace for explain/E0111.ct:13:5: error[E0111]: this access conflicts with a borrow that is still live
  rule: spec/memory-rules.md RF3
  note at explain/E0111.ct:12:22: the borrow is created here
  fails here: explain/E0111.ct:13:5
  fix: finish using the reference before changing the place, ...
```

The steps are the events for the value the diagnostic names (from its backticked name, or from the event at the
failing span), in source order: `created`, `moved`, `copied`, `borrowed`, or `cloned`, each with its location. The
rule ID is the one from `spec/memory-rules.md`. The suggested fix is the reference's `**How to fix:**` paragraph
(`carrot_diag::explain_fix`). Every memory diagnostic also carries one `help` line pointing at the mode, and its
`notes` (which the JSON format publishes as `related` information) point at the declaration and each move or borrow
on the way. The plain diagnostic line — and therefore every conformance test's `//~` markers and the short format —
does not change. The trace is text, so it is printed in the human and short formats only: with `--diagnostic-format json`
it is skipped, which keeps the check summary (CK12) the last line on standard error, and the JSON diagnostics carry the
same rule ID, help line, and related locations.
Tests: `tests/check/explain/` (one fixture per code) and its goldens, the JSON/SARIF goldens in
`tests/diagnostics/`, and `carrot_test_driver check_check`.

**CK12. The machine-readable result.** With `--diagnostic-format json` a check is read line by line by an editor's
problem list or a CI annotation step, so it has a contract of its own:

- Each diagnostic is one line of the diagnostic object (`spec/diagnostics.md`, DG3), in the order DG1 gives. Warnings
  are included.
- The last line on standard error is the check summary, on every run that reaches the checks and whatever it found:
  `{"type":"check-summary","version":1,"errors":E,"warnings":W,"shown":S,"limit":L|null,"files":F,"elapsed_ms":T}`.
  `errors` and `warnings` count every diagnostic of each severity, whatever `--error-limit` shows; `shown` is the number
  of diagnostic lines printed; `limit` is the limit or `null`.
- `files` is the number of source files the check read from disk: every module of every package that is neither
  embedded (the standard library) nor generated by a build script. `elapsed_ms` is the whole milliseconds from the start
  of the command to the summary, so it differs between runs and no golden may contain it.
- A run that stops before the checks (a usage error, a missing target, a package that cannot be loaded, a failing
  build script) prints its plain `error:` line and no summary. Its exit status is the one CK8 gives.
- The exit status does not depend on the format: 0 when there are no errors, 1 when there are errors or the package
  cannot be read, 2 for a usage error.
- The human and short formats are unchanged by this rule.

**CK13. On-demand checking of dependency bodies.** Declarations, types, signatures, and impls are resolved for every
loaded package, so name, type, and trait errors in the entry package are always reported. Every function body (plain
and generic) in the entry package (`is_root`) is checked eagerly. Function bodies in dependency packages (the embedded
standard library, official packages, and path or git dependencies) are checked on demand when reachable from the entry
package — through calls, method calls, function values, constants, default arguments, exported functions, `any`
vtables, allocator hooks, `Drop`/`Eq`/`Ord`/`Clone` methods of types mentioned in checked bodies, or `blocking` extern
shims. Checking or testing a package directly makes it the entry package, so all of its bodies are checked eagerly.
Code generation asserts that every reachable function it emits was body-checked (issue #1119).
This says what a run reports. A dependency is first checked whole, once, as a library (`spec/ctlib.md`, CL11), and later
runs reuse that; when the check reports anything, the dependency is checked on demand with the program, as above.

Tests: `carrot_test_driver check_check` (the `machine-readable result` section): a clean program prints only the summary, a
warning-only program prints its warning and a summary with `warnings` 1, a failing program's summary counts four errors
with `--error-limit 2` showing two, a package reports one file per module, `--explain` adds no trace in JSON, the
summary matches the schema in `docs/diagnostic.schema.json`, and the golden of the whole JSON output with `elapsed_ms`
masked.

**CK14. Workspaces: `-p`, `--workspace`, `--exclude`.** The selection flags of `carrot build` (`spec/workspaces.md`,
WS6-WS7) select the members to check, with the same rules and the same usage errors: the target only locates the
workspace, so a virtual root is a valid target with a flag, `-p` and `--workspace` do not combine, `--exclude` needs
`--workspace`, an unknown name is a usage error (exit 2), and outside a workspace `--workspace` is the one package and
`-p` takes only its own name. Without a flag the command checks the one package its target is, as before, and a virtual
root is rejected (WS8).

- **What is checked.** Without `--tests`, a selected member is checked when `carrot build` would build it: it has an
  entry point (`src/main.ct`, `src/bin/*.ct`, `[[bin]]`) or a static or shared `[lib]` (WS9). Another member is skipped
  with `note: skipped <name>: it has no src/main.ct (`--tests` checks it)` when the default or `--workspace` selected
  it, and is an error (exit 1) when `-p` named it; if nothing selected can be checked, the command fails (exit 1) and
  says so. The note is printed in the human and short formats only, and not with `-q`. With `--tests` every selected
  member is loaded the way `carrot test` loads it (CK5), so libraries and their `test` blocks are checked too.
- **One report.** Every selected member is checked, in workspace order, even after one fails: a member's errors never
  hide another's. The diagnostics of all of them are printed together, in the one order DG1 gives (by file in the order
  the members first report them, then by position), and a diagnostic two members both report (an error in a library
  that a checked member reaches, CK13, and that is checked itself) is printed once. A failed run ends with one line,
  `error: could not check <members> (N errors)`, naming the members whose checks found errors; the JSON format ends
  with one check summary for the whole run (CK12), whose `files` counts each file once. A member that cannot be loaded
  prints its `error:` line and makes the exit status 1, and the others are still checked.
- **One program.** `--print-instances`, `--explain-ownership`, and `--explain` look at one checked program, so with
  more than one member to check they are a usage error that asks for `-p`. When the selection leaves one member, the
  command is exactly the check of that member, and its closing line names it.

Tests: `carrot_test_driver check_check` (the `workspaces` section, over `tests/check/workspace/` copied to a temporary
directory): `--workspace` with and without `--tests` (goldens `workspace.txt`, `workspace.tests.txt`), the shared
error printed once, `-p` of a clean member (silent), of a library (the error, and with `--tests` the golden
`workspace_kit.tests.txt`), `--exclude`, a member's directory as the target, the JSON summary, the usage errors, and
the parser test in `crates/carrot_driver/src/check.rs` (`workspace_selection_flags_are_read`); the virtual root without
a flag in `carrot_test_driver check_workspace`.

## Choices that are not obvious

- **There is no separate "check" implementation.** The issue asks to reuse the query-based library. That library is a
  later stage 3 item and does not exist yet; `front_end` is the one shared entry point today, and the day the
  query-based library lands it replaces `front_end` for every command at once, `check` included. Nothing in
  `check.rs` would change but the call.
- **A workspace check merges its members' reports.** Checking each member and printing each report in turn would
  repeat a library's errors for every member that uses it and end with several closing lines (and several JSON
  summaries, which breaks CK12's last line). One merged report, deduplicated by file and span, is what a CI gate or a
  problem list wants. Unlike `carrot build`, the run does not stop at the first failing member: a check produces only
  diagnostics, so there is nothing later members depend on.
- **`--tests` is explicit.** Checking `test` blocks needs the test-mode front end, which changes how the entry package
  is loaded and drops the `main` lookup. Doing it silently would hide errors of `main`; doing it only for a package
  without `main.ct` would make the same command check different things in a library and a program. One flag says what
  is checked.
- **Silence on success.** A build prints nothing when it succeeds, and a check is the part of a build that needs no
  output at all. A summary line would only be noise in a CI log and in an editor's problem list. The JSON format is the exception: a
tool reads it line by line and needs the counts on every run, so it always ends with the check summary (CK12).
- **The conformance suite is the equivalence test.** CK1 is a claim about every program, so the check script runs the
  command on every conformance test and compares it with that test's markers, instead of on a few hand-picked programs.
