# `carrot lint`

The built-in linter (stage 3; issues #230, #231, #232, #233, #464, #465, #466, and #661). It reports code that compiles
and is probably not what was meant, and it can fix some of it. This file is the exact behavior, with a rule ID for each
point and the tests that cover it. The user-facing reference, one entry per lint with a checked example, is
[`docs/lints.md`](../docs/lints.md).

The lints and the machinery around them live in the `carrot_lint` crate. It reads what the compiler already built: the
syntax tree for the lints about how code is written, the typed tree for the lints about what it means. It does not
change either, and it is not part of `carrot build` or `carrot test`: a build never prints a lint.

Every behavior below is covered by `carrot_test_driver check_lint`, which runs the fixtures under `tests/lint/` and the examples
in `docs/lints.md`. A fixture is a `.ct` file (or a package directory) whose `//~ L0000` markers name the exact
diagnostics, by line, that the linter must report; a fixture with no markers proves that nothing is reported. The
`//% args:`, `//% exit:`, and `//% stderr:` header lines (or an `expect.txt` next to a package's `carrot.toml`) set the
command line, the exit status, and the text the output must contain. The Rust unit tests of the crate (`registry.rs`,
`suppress.rs`, `naming.rs`, `fix.rs`) cover the pieces that are easier to check in isolation.

## The command

```
carrot lint <file.ct | package directory> [-A <lint>]... [-W <lint>]... [-D <lint>]... [--deny-warnings]
            [--fix [--dry-run]] [--const-steps <n>] [diagnostics]
carrot lint --list
carrot lint --explain <lint>
```

**LN1. What is linted.** `carrot lint` loads the target like `carrot build` does, with the same front end: parsing,
name resolution, type checking, the memory checks, and compile-time evaluation. Only a program with no errors is linted;
when the front end reports an error, the linter prints it and exits with status 1 without running a lint. Only the
entry package is linted: its modules and its `test` blocks, not its dependencies and not the standard library.
In `lint` and `fix`, ordinary functions (including `main`, methods and their closures) have the panicking
assertions of a normal build, even when returning `Result`. Test bodies and declarations inside a `group` use
test assertions when they can propagate `AssertError` (ERR9). In a test suite with no `main`, a top-level
helper may also explicitly use the result by propagating it, binding it, matching on it, calling a method on it,
or supplying an expected `Result<(), AssertError>` type. The linter must not insert `?` after a build
assertion. Discarding a real `Result<(), AssertError>` remains E0306. `carrot test` and `check --tests` retain
their test-build handling of top-level `Result` helpers.
Names in nested test groups (including hooks and helpers), `fuzz` targets and `bench` blocks count as uses for LN14
and LN19. Benchmark bodies are type-checked only by `carrot bench`; counting their references keeps `lint --fix`
from removing imports required for a benchmark.
Tests: `carrot_test_driver check_lint` (`compile errors stop the linter`), `unused/runner_references.ct`,
`correctness/ordinary_assertions.ct`, `correctness/ordinary_with_tests.ct`, `correctness/test_assertion_helpers.ct`,
`fix/assertion_context.ct`, every fixture.

**LN2. Lints and levels.** A lint has a name (`unused_variables`) and a code (`L0007`), and one of three levels:
`allow` (it does not run), `warn` (a finding is a warning), and `deny` (a finding is an error). Every lint is at `warn` by
default except `missing_docs`, which is at `allow` (LN33). A command line option names a lint by name or by code, in any case. `all` names every lint; `warnings` names the
lints that are at `warn` when the option is read. An unknown name is a usage error (status 2).
Tests: `config/deny_by_name.ct`, `config/deny_by_code.ct`, `config/allow_all.ct`, `config/allow_and_warn.ct`, the
`registry.rs` unit tests.

**LN3. Where levels come from.** In increasing priority: the default; the `[lint]` table of the entry package's
`carrot.toml` (`name = "level"`, one lint per line, level one of `allow`, `warn`, `deny`); then `-A`/`--allow`,
`-W`/`--warn`, and `-D`/`--deny` in the order written, so the last option for a lint wins. A name that is not a lint, a
level that is not one of the three, or the group name `warnings` in the manifest is an error that names the manifest
line, and the exit status is 2.
Tests: `config/manifest_levels`, `config/manifest_cli_override`, `config/manifest_bad_name`, `config/manifest_bad_level`,
`config/manifest_warnings_group`, `config/allow_and_warn.ct`, and `check_lint.py` (`[lint]` cases).

**LN4. Deny.** A finding of a lint at `deny` is printed as an error, and the command exits with status 1 when at least
one is reported. `--deny-warnings` is `-D warnings`: every lint at `warn` at that point becomes `deny`, and a lint
allowed before it stays allowed. Warnings alone do not change the exit status.
Tests: `config/deny_by_name.ct`, `config/deny_warnings.ct`, `check_lint.py` (`--deny-warnings`).

**LN5. Output and status.** A diagnostic has the lint's code (`L0007`), a primary span, a message, and notes. The
diagnostic formats and the color and width options are the compiler's (`--diagnostic-format human|short|json|sarif`,
`spec/diagnostics.md`). After the diagnostics the command prints `lint: N warnings, M errors`, or `lint: no warnings in
<target>` when there is nothing to report; in `json` format the last line is
`{"type":"lint-summary","version":1,"warnings":N,"errors":M}`, and in `sarif` format the whole output is one SARIF log
(written even when nothing was found) with no line after it. The exit status
is 0 when no error was reported, 1 for a lint at `deny` or a compile error (or a source file that cannot be read), and 2
for a usage error, an invalid manifest `[lint]` table, or a failed write.
Tests: `check_lint.py` (summary line, json output, usage errors, `a missing file`).

**LN6. Suppression comments.** A comment `// lint: allow(<lint>, ...)` on its own line suppresses the named lints for
the next item, statement, or `match` arm: a finding anywhere inside that source range is not reported. A comment that
follows code on a line suppresses the findings that start on that line. A suppressed finding is not reported and is not
fixed (LN31). Suppression applies on top of the levels: a lint at `allow` does not run at all.
Tests: `config/suppress_forms.ct`, `naming/allow_comments.ct`, `else_enum/negatives.ct`,
`unused/dead_code.ct`, the `suppress.rs` unit tests, the `docs/lints.md` suppression example.

**LN7. File-wide suppression.** `// lint: allow-file(<lint>, ...)` anywhere in a file suppresses the named lints for the
whole file. `all` stands for every lint in either form.
Tests: `config/suppress_file.ct`, `config/suppress_forms.ct` (`allow(all)`).

**LN8. Unknown names.** A suppression comment that names something that is not a lint is reported as `L0000` (a warning)
at the comment, so a typo cannot silently hide a finding. The comment suppresses nothing for that name; the real lints
named in it still apply. `L0000` has no level and cannot be allowed.
Tests: `config/unknown_lint_comment.ct`, the `L0000` example in `docs/lints.md`, the `suppress.rs` unit tests.

**LN9. `--list`.** Prints one line per lint: code, name, default level, and a one-line summary, then `L0000`. Exit 0.
Tests: `check_lint.py` (the table is what `docs/lints.md` is compared against).

**LN10. `--explain`.** `carrot lint --explain <lint>` takes a name or a code and prints the section of
`docs/lints.md` for that lint, which is embedded in the driver. An unknown lint exits with status 2. The page has exactly
one section for each lint in `--list`, each with a `**How to fix:**` paragraph and a checked example.
Tests: `check_lint.py` (documentation checks, `--explain`).

**LN11. Generated code.** Code the compiler or the parser makes up is never linted: derived impls, the impls of an `error
enum`, the type parameter of an `impl` argument, `main`, and the wrapper of a `test` body. A name
or an item whose source text is not what the compiler recorded for it is generated.
Tests: `generated/no_findings.ct`.

**LN12. Machine-applicable fixes.** A fix is a suggestion of the diagnostic with `machine_applicable` set; in `json`
output it carries `"applicability":"machine"`. A suggestion without it is advice that needs a human (a rename, a rewrite
that changes meaning). Only a machine-applicable suggestion is ever applied (LN28-LN32). The compiler's own E0114 and
E0115 suggestions are machine-applicable too.
Tests: `check_lint.py` (json output), every `fix/` fixture.

## The lints

Each lint's fixtures are the files named in its entry; the positive cases carry `//~` markers and the negative cases are
in the same files without one.

**LN13. Naming (`non_snake_case` L0001, `non_pascal_case` L0002, `non_screaming_case` L0003).** Functions, methods,
parameters, local bindings (`let`, patterns, `for`, closure parameters), struct and enum-variant fields, and modules are
`snake_case`; structs, enums, enum variants, interfaces, type aliases, derives, and type parameters are `PascalCase`;
constants and const generic parameters are `SCREAMING_SNAKE_CASE`. A name with a leading underscore is checked without
it, digits are allowed, and an uppercase name in a pattern is a variant or a constant, not a binding. The note names the
corrected spelling. There is no fix: a rename touches every use.
Tests: `naming/bad_names.ct`, `naming/good_names.ct`, `naming/allow_comments.ct`, the `naming.rs` unit tests.

**LN14. `unused_imports` (L0006).** A name brought in with `use` that the file never mentions is reported at the name
(or at the `use` for a module import or alias). A `use` in a library's root module re-exports its names, so it is
never reported; a `priv use` there is. A derive's body resolves its names where the derive is applied
(`reflection.md`, RFL8), so a name that the body of a derive the file applies mentions is used. Fix: remove the name
from the list, or the whole `use` line when no name is left.
Tests: `unused/imports`, `unused/derive_imports`, `unused/bench_only.ct`, `fix/bench_imports.ct`, `fix_packages/imports`,
the `L0006` example in `docs/lints.md`.

**LN15. `unused_variables` (L0007).** A local that is never read: a `let` binding, a pattern binding (`match`, `if let`,
`for`), or a closure parameter. Writing to a variable is not reading it; a name with a leading underscore is exempt. Names
are resolved lexically, so a shadowing binding is its own variable, and an interpolation (`"{name}"`) is a read. Fix:
prefix the name with `_`. A binding written as a struct-pattern shorthand has no fix, only a note, because a prefix would
rename the field.
Tests: `unused/variables.ct`, `fix/unused_variables.ct`.

**LN16. `unused_parameters` (L0008).** A parameter of a function or method with a body that is never read. Parameters of
interface method declarations and `extern` functions are exempt, and so are names with a leading underscore. No fix, since
a parameter is part of the signature; the note says how to rename it.
Tests: `unused/parameters.ct`.

**LN17. `else_on_local_enum` (L0004).** A `match` with an `else` arm whose other arms name variants of an enum declared in
the entry package is reported at the `else`, and the note lists the variants it catches. Enums from the standard library
or a dependency, matches on other types, matches that name every variant, and `if let ... else` are not reported. An
inferred variant (`.Circle(r)`, `target-typing.md` TT13) names the enum its sibling arms name, or else the one local enum
that declares every inferred variant; with no such enum the match is not reported. No lint writes a bare `Some`, `None`,
`Ok`, or `Err` in a fix (TT15).
Tests: `else_enum/hides_variants.ct`, `else_enum/inferred_variants.ct`, `else_enum/negatives.ct`.

**LN18. `unreachable_code` (L0009).** The statement after one that never completes. A statement never completes when it
is `return`, `break`, or `continue`; a call to `panic`, `unreachable`, `todo`, `unimplemented`, `process.exit`, or a
function declared `: !`; a `loop` without a `break`; or a block, `if`/`else`, or `match` whose every path does so. Only the
first unreachable statement of a block is reported.
Tests: `unused/unreachable.ct`.

**LN19. `dead_code` (L0010).** A `priv` function, method, extension method, struct, enum, constant, type alias, or
interface that nothing outside itself mentions in the package. Items used only by themselves (recursion, a type's own
methods) are unused; `main`, names with a leading underscore, and public items are exempt. A mention is by name, so the
lint never reports an item that is used and may miss one that shares a name with something used.
Tests: `unused/dead_code.ct`, `unused/bench_only.ct`.

**LN20. `eager_chain` (L0005, removed).** Removed in issue #1082 when `Iterable` adapters became lazy directly on
collections (no eager `List` methods remain; `needless_to_list` L0016 catches unnecessary intermediate `to_list()`
calls).

**LN21. `redundant_clone` (L0011).** `x.clone()` where `x` is a local of a type that is `Clone` and not `Copy`, the clone is
the last use of `x`, no loop brings the clone around again, and the type has no user `Drop` (dropping the original would
be observable). A borrowed parameter is never reported (it cannot be moved out). Fix: replace the call with the receiver.
Tests: `ownership/redundant_clone.ct`, `fix/redundant_clone.ct`.

**LN22. `large_copy_in_loop` (L0012).** Inside a loop, an argument of a `Copy` type that is 64 bytes or larger passed to a
parameter that owns a copy of it: an `own` parameter before edition 2027, and from 2027 a by-value parameter whose type
is a type parameter (`x: T`). A by-value parameter of a concrete `Copy` type (`b: Big`) is passed by address
(`spec/reference-parameters.md`, BP14), so it copies nothing and is not reported. No fix: the choices (a borrow,
hoisting) change the signature or the structure.
Tests: `ownership/large_copy` (a package at edition 2024).

**LN23. `unused_mut` (L0013).** A `mut` local that is never assigned, never borrowed mutably, never passed to a `mut`
parameter or called with a `mut self` method, and not written by a closure or through a slice. Where the analysis cannot
see what a construct does (a slice, a closure that owns its capture), the binding counts as mutated, so the lint prefers
silence. Fix: remove `mut` and the space after it.
Tests: `ownership/unused_mut.ct`, `fix/unused_mut.ct`.

**LN24. `borrow_could_own` (L0014).** A `priv` function or method whose borrowed parameter is cloned inside the body while
every call in the package passes a temporary or the last use of a local. Reported at the parameter. No fix: it changes a
signature and its callers. At edition 2027 the borrowed parameter is a `&T` cloned as `(*x).clone()`, and the note
says to take it by value, `x: T` (`reference-parameters.md`, BP1-BP2); before 2027 it says `own x`.
Tests: `ownership/borrow_could_own` (a package at edition 2024), `ownership_2027` (a package at edition 2027).

**LN25. `loop_invariant_alloc` (L0015).** An immutable local initialized inside a loop with an allocation (`String.from`,
`Heap.new`, `to_string`, ...) built only from literals and constants, so every iteration makes the same value. No fix.
Tests: `ownership/loop_alloc.ct`.

**LN26. `needless_to_list` (L0016).** `to_list()` whose result is iterated at once, by a `for` loop or by `.iter()` or
`.into_iter()`. No fix: the iterator type differs.
Tests: `ownership/needless_to_list.ct`.

**LN33. `missing_docs` (L0017).** A public item that has no `///` comment, at its name: a function, struct, enum, error
enum, interface (and each method of it), type alias, constant, derive, `extern` function, extension method, or method of an
inherent `impl` block. The list is `carrot_syntax::docs::public_items`, which `carrot doc --coverage` counts too
(`spec/doc.md`, DC19), so the lint and the report agree. A `priv` item, a member of a `priv` type, generated code, `main`,
a field, a variant, and a method that implements an interface are never reported. The default level is `allow`, the only
lint with one, so it runs when the manifest or the command line turns it on; `-D warnings` leaves it alone, and `-D all` or
`-W all` turns it on. No fix.
Tests: `docs/missing_docs.ct`, `docs/missing_docs_default_off.ct`, `docs/missing_docs_suppress.ct`,
`docs/missing_docs_file.ct`.

**LN34. `needless_return` (L0018).** A `return` that is the last statement of a function body, or the last statement of
a branch of a tail `if`/`else`, `if let`, `match` arm, or block. A `return` of any other kind, a closure's `return`, and
a `return` inside a loop are not reported. Fix: replace `return value` with `value` (and drop parentheses that surround
the whole value); `return` without a value has no fix, because removing it would make the statement before it the block's
value.
Tests: `style/needless_return.ct`, `fix/style.ct`.

**LN35. `bool_comparison` (L0019).** `==` or `!=` with a `true` or `false` literal on either side. Fix: the other operand,
negated with `!` when the comparison asks for `false`; an operand that is not an atom is put in parentheses first.
Tests: `style/bool_comparison.ct`, `fix/style.ct`.

**LN36. `needless_bool` (L0020).** An `if`/`else` whose branches are each one statement, `true` or `false` (or `return`
of one), and opposite. Fix: the condition, negated when the first branch is `false`, with `return` in front when the
branches returned. `else if` and `if let` are not reported.
Tests: `style/needless_bool.ct`, `fix/style.ct`.

**LN37. `empty_else` (L0021).** An `else` whose block has no statements, on an `if` or an `if let`. Reported at the block.
Fix: delete from the end of the `if` block through the `else` block.
Tests: `style/empty_else.ct`, `fix/style.ct`.

**LN38. `redundant_parens` (L0022).** A parenthesized expression (not a tuple, not `()`) that is the value of a `let`, a
`return`, a `break`, or an assignment, an argument of a call, or the head of an `if`, `while`, `match`, or `for`. In a head
the parentheses stay when what they hold has a `{`, since a struct literal needs them there. Fix: the text inside, when it
is on one line.
Tests: `style/redundant_parens.ct`, `fix/style.ct`.

**LN39. `let_and_return` (L0023).** A block whose last two statements are `let name = value` (a plain binding, no `else`)
and `name`. Reported at the `let`. Fix: `value` in place of both, unless the `let` has a written type (it steers
inference) or a comment sits inside.
Tests: `style/let_and_return.ct`, `fix/style.ct`.

**LN40. The style lints and `--fix`.** The six style lints above are syntax-tree lints; they read no types. A fix is
offered only when applying it cannot change the program, so a comment inside the text or a line break inside parentheses
makes the finding report-only. `unused_mut` (LN23) is the seventh style lint the issue (#779) asks for, and already exists.
Tests: `fix/style.ct`, `fix/style.fixed.ct`.

**LN41. `unused_result` (L0024).** An expression statement whose type is `Result` or `Option`. The value is dropped on the
spot, so the failure or the answer is never looked at. A value that is bound, returned, passed as an argument, tested, ends
in `?`, or is written `let _ = value` is used. Only statements are reported, never a block's final value. No fix: handling
the value or ignoring it on purpose is the author's choice (`let _ =` is the note's advice).
Tests: `correctness/unused_result.ct`, the `L0024` example in `docs/lints.md`.

**LN42. `unused_must_use` (L0025).** An expression statement whose type is a lazy iterator: the standard library's iterator
types (a list's, an array's, a map's, and a range's owning iterator) and its adapters (`MapIter`, `FilterIter`, and every
other struct of the standard library named `...Iter`). Building such a value runs nothing, so the statement does nothing.
A struct the package declares itself is never reported, whatever its name. There is no way to mark a user type; the
language has no attributes on declarations. No fix.
Tests: `correctness/unused_must_use.ct`, the `L0025` example in `docs/lints.md`.

**LN43. `constant_loop_condition` (L0026).** A `while` loop whose condition cannot change and whose body cannot leave. The
condition is made only of literals, names, fields, indexing, tuples, casts, and operators (a call may read anything, and a
dereference may read memory another thread writes); a name that starts with a capital letter may be a `static mut`, so it
ends the check. Every name in the condition must be left alone by the body: not the target of an assignment or compound
assignment, not borrowed with `&mut`, not marked `mut` at a call, not the receiver of a method call, not mentioned in a
closure, not bound again by a pattern. A body with a `break`, `return`, `?`, or a call to `panic`, `unreachable`, `todo`,
`unimplemented`, or `exit` can leave the loop, so the loop is not reported. `while let` and `for` are not checked. No fix.
Tests: `correctness/constant_loop.ct`, the `L0026` example in `docs/lints.md`.

**LN44. `unreachable_pattern` (L0027).** A `match` arm that matches no value the arms before it leave out. The check is
the usefulness test of the exhaustiveness algorithm (`carrot_tir::exhaust::useful`, over the typed tree): an arm with an
`if` guard does not count as covering anything for the arms after it, though the guarded arm itself is reported when the
earlier arms cover it. Reported at the arm's pattern (the `else` keyword for an `else` arm). A `match` on an array or a
slice, and one that tests types of an `any` value, is not checked, and a pattern the algorithm cannot judge counts as
reachable. `if let`, `while let`, `let ... else`, and `for` patterns are not checked. No fix.
Tests: `correctness/unreachable_pattern.ct`, the `L0027` example in `docs/lints.md`.

**LN27. Generic functions.** A generic function is checked once per instance, and the instances give the same finding
the same span. A finding is reported once, at its place in the source; a finding that depends on the type
(`redundant_clone`, `borrow_could_own`, `unused_mut`) is reported only when every instance agrees.
What the generic body itself requires counts even when no instance does: calling a type parameter bounded by `FnMut`
needs a mutable place (E0113), so `unused_mut` never reports the binding called, nor one a closure in that function
captures and calls, even when every instance is given a closure that changes nothing.
Tests: `generic/instances.ct`, `generic/fnmut_param.ct`.

## `--fix`

**LN28. Fixes of `unused_imports` and `unused_variables`.** `--fix` removes an unused import (a name out of the list, or the
whole line) and prefixes an unused variable with `_`.
Tests: `fix/unused_variables.ct`, `fix_packages/imports`.

**LN29. Fix of `unused_mut`.** `--fix` removes `mut` from a binding that is never mutated. A binding that is both unused and
`mut` gets both edits (`let mut x` becomes `let _x`).
Tests: `fix/unused_mut.ct`, `fix/mixed.ct`.

**LN30. Fix of `redundant_clone`.** `--fix` replaces `x.clone()` by `x`.
Tests: `fix/redundant_clone.ct`, `fix/mixed.ct`.

**LN31. What is never fixed.** A finding that is at `allow`, one that a suppression comment covers, and one whose
suggestion is not machine-applicable are left as they are. The lints without a fix still report.
Tests: `fix/allowed_is_not_fixed.ct`, `fix/mixed.ct`.

**LN32. The procedure.** `--fix` lints the package, applies the machine-applicable fixes of every finding that is
reported, and lints again, until a round changes nothing (at most a fixed number of rounds), because one fix can expose
another. It then compiles the changed package in memory: if the fixed package would not compile, no file is changed, the
errors are printed, and the exit status is 1. The change is printed to stdout as a unified diff per file (`a/<path>`,
`b/<path>`, three lines of context), and the files are written all or none: each is written beside its target and renamed
into place, and if one write fails the files already replaced get their old text back, nothing is changed, and the exit
status is 2. `--dry-run` does everything but write, and prints `fix: would apply N edits to M files`; a real run prints
`fix: applied N edits to M files`; with nothing to fix it prints `fix: nothing to fix` and changes nothing. Edits that
overlap are not both applied: the later one is dropped and found again in the next round. The findings that remain after
the fixes are reported as usual.
Tests: every `fix/` and `fix_packages/` fixture (dry run leaves the file unchanged and prints the expected diff; `--fix`
writes the golden file; a second `--fix` finds nothing), the all-or-nothing check in `check_lint.py`, the `fix.rs` unit
tests.

## Choices that are not obvious

- **The linter does not run on a program with errors.** The checks it relies on (types, conventions, moves) are only
  trustworthy on a program that compiles, and a half-checked program would produce findings that are really errors.
- **Syntax lints and type lints are separate passes.** A name, an import, or an `else` is a question about what was
  written, so those lints read the syntax tree; a clone, a copy, or a `mut` is a question about types and conventions, so
  those lints read the typed tree. Neither pass depends on the other.
- **Silence is preferred to a wrong finding.** Wherever the analysis cannot tell (a name shared by two items, a slice, a
  capture, a mention it cannot place), it reports nothing. The false-positive rate was measured by running the linter over
  the conformance programs that compile (665 single-file programs); the findings were reviewed by lint, and each false
  positive that turned up (generated names, `test` bodies, writes inside closures, slices) was fixed
  and now has a fixture.
- **Lint codes are not error codes.** `L0000`-`L0027` are not in the `E` registry of `tests/README.md`, so
  `carrot_test_driver check_tests` and `docs/error-codes.md` do not know them; `docs/lints.md` is their registry.
- **Not part of this issue.** Editor integration of the suggestions (the LSP) is stage 3 work of its own. `missing_docs`
  (L0017, LN33) came with `carrot doc` (issue #657); it shares the machinery here.
