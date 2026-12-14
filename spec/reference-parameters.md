# Reference parameters and owned-by-default (issue #1250)

**Status: decided; the compiler part (#1268), the migration (#1269), `std` (#1270), the official packages (#1271),
the tools (#1272), the default edition and the conformance suite (#1273), and the website and the guides (#1274) are
implemented; the next edition (#1275) is the one step left.** This file records the decision of issue #1250 and the plan that carries it out.
Edition `2027` is the default (BP12): a one-file program, a script, and a package whose manifest names no edition
follow the rules below, and `carrot new` writes `edition = "2027"`. A package at an earlier edition keeps the rules in
`memory-rules.md` (CV1-CV4, RF6) and `grammar.md` (`Convention`): a parameter without a convention is a read-only
borrow, `mut` is an exclusive borrow passed with the `mut` marker, and `own` moves. `std`, the official packages, and
the conformance suite are written at edition 2027, except the tests whose subject is a rule before 2027 (the
conventions as such, the `mut` marker, the deprecations, and the edition bridge), which name their edition in a
`carrot.toml`; `carrot fix --migrate` (#1269) rewrites a package from 2026 to 2027.

## Why

Carrot today has two ways to borrow in a signature: the parameter conventions (read-only by default, `mut`, `own`)
and reference types (`&T`, `&mut T`, RF6), which are allowed as parameters but used almost nowhere. Two spellings for
one idea cost every reader: a signature has to be read twice (convention and type), a returned view's origin rule
(RT2) lists both, and the closure, `any`, and interface rules each repeat the convention table. The decision is to
keep one spelling, the reference type, and make the bare parameter mean what a bare `let` means: the value is owned.
This is the model a Rust reader already knows, minus lifetime annotations: references stay second-class, so the
checker stays local to one function body (no lifetimes, no references in struct or enum fields).

## The rules

**BP1 Owned parameters.** A parameter `x: T` owns its argument: the caller moves the value in (a `Copy` value is
copied), and the callee drops it at the end of the call unless it moves it on (DR3). This is today's `own` parameter,
and the binding is immutable as today (MU2): rebind it (`let mut x = x`) to change it. A `mut` before a parameter's
name is not accepted (E0001 with a machine-applicable suggestion, BP12); there is no mutable parameter binding, so
the spelling `mut x: T` can never mean two things across editions.

**BP2 Borrowed parameters.** A parameter `x: &T` borrows its argument shared, and `x: &mut T` borrows it exclusively,
for the duration of the call (RF5). They are the only ways to borrow through a parameter. Inside the callee the
parameter is a reference like any other: fields and methods auto-dereference (RF1), built-in operators read through a
reference to a scalar (`operators.md`, OP15), and a write is spelled `*x = v`.

**BP3 Call sites.** An argument is written as its parameter takes it: `f(x)` moves or copies, `f(&x)` borrows shared,
`f(&mut x)` borrows exclusively (MU3: `x` must be a mutable place, E0113). The `mut` argument marker is removed, and
E0114 and E0115 are not reported at edition 2027: a plain place where `&T` is expected, or a `&x` where `T` is
expected, is a type mismatch (E0003) with a machine-applicable suggestion that adds or removes the `&`. The exclusivity
rule (EX1-EX3) is unchanged and applies to `&mut` arguments where it applied to `mut` ones: `f(&mut c, c.n)` is E0110.
A borrow of a value that is not a place (`f(&String.from("x"))`) borrows a temporary for the call, which is dropped at
the end of the statement; this holds for a function value or closure whose parameter type is a reference
(`Fn(&String): usize`) as for a declared function. `&place` passed to a `&any I` parameter views the place instead of
boxing it, so it is not moved (`existentials.md`, AN3).

**BP4 Receivers.** A method declares its receiver as `self` (owned, moves the receiver: today's `own self`), `&self`
(shared borrow: today's `self`), or `&mut self` (exclusive borrow: today's `mut self`). A method call auto-borrows its
receiver as the method declares, with no marker, as today (CV4): `c.bump()` borrows `c` mutably and needs a mutable
place, `c.len()` borrows it shared, and `c.into_iter()` moves it. A receiver that is already a reference is reborrowed.
An extension method (`fn List<T>.first(&self)`) and an interface method spell their receivers the same way.

**BP5 No reference fields.** References stay second-class (SC1-SC3): a struct field, an enum payload, an array or
collection element of a concrete type, and a `static` may not be a reference or a view (E0120), exactly as today. A
generic type instantiated with a view (`Option<&T>`, `Chars<str>`) keeps the rules of SC3 and RT6. Nothing in this
decision adds lifetime annotations, and the checker stays local to one function body.

This is final for cursor-shaped code too (issue #1413): a lexer, a parser, or a pass over a table gets no lifetimes,
no reference fields, and no new view type. It takes its input as a parameter and records positions as ids and spans.
The generic instance of SC3 (`Cursor<str>`) stays as it is, a second-class value that cannot be stored.

**BP6 `str` and `[T]`.** `str` and `[T]` are already borrowed view types: second-class, `Copy`, and written without
`&` (RF4); `String` and `List<T>` (or an array) are the owned forms. They keep their spelling: `s: str` is a borrowed
string slice, the counterpart of Rust's `&str`, and `xs: [T]` of `&[T]`. A `&str` is a reference to a view and is never
needed; the migration never writes one. IC1 is unchanged: a `String` at a `str` position is borrowed as a `str`, so
`greet(name)` with `name: String` and `fn greet(n: str)` does not move `name`. It is the one place where a plain
argument does not move, and it stays the only implicit conversion. `std` APIs that read text take `str`, and APIs that
read a sequence take `[T]`, as today; the migration rewrites a read-only `String` or `List<T>` parameter to `&String`
or `&List<T>` mechanically, and narrowing such a signature to `str` or `[T]` is a separate, reviewed change.

**BP7 Returned references.** The origin rule keeps its shape: a returned view must derive from exactly one parameter
whose type is a reference or a view, or from `&self`/`&mut self` (RT1-RT6). An owned parameter (`x: T`, `self`) is
dropped at return, so a view derived from one is E0122, as `own` is today.

**BP8 Generic code.** A type parameter follows the same rules: `fn first<T>(xs: &List<T>): &T` borrows,
`fn keep<T>(x: T)` owns. A bound's methods are called with the receivers BP4 gives them.

**BP9 Interfaces whose methods borrow.** The operator interfaces and the derives keep their current behavior, which
is to borrow their operands (OP8, `derives.md`): their methods are spelled with references, `fn add(&self, other:
&Self): Self`, `fn eq(&self, other: &Self): bool`, `fn clone(&self): Self`, `fn hash(&self): u64`, and an operator
expression `a + b` still borrows both operands and moves neither. `Drop` is `fn drop(&mut self)`. The iteration
interfaces are `fn next(&mut self): Option<T>` and `fn iter(&self)`/`fn iter_mut(&mut self)`/`fn into_iter(self)`,
so `for x in xs` and `for x in mut xs` keep IT1-IT15.

**BP10 Closures and function values.** A closure's parameters are already owned (CL rules); a closure that borrows
declares `|x: &T|`. A function value's type spells its parameters as written: `Fn(&T): U`, `FnMut(&mut T)`. The method
value `Point.double` has type `Fn(&Point): i32` when `double` takes `&self`. A `&mut T` place (a `&mut` parameter, or a
local or other place that holds a `&mut T`) used where a value of type `&mut T` is expected, as the argument of a
closure or function value whose parameter is `&mut T` or the initializer of a `let` annotated `&mut T`, is reborrowed
as `&mut *p` for that use instead of being moved, so `f(p)` with `f: FnMut(&mut T)` leaves `p` usable after the call
(issue #1277). The reborrow is an ordinary exclusive borrow: the place is unusable while it is live, so another
argument of the same call that reaches it is a conflict (`f(c, c.n)`). A temporary `&mut T` still moves, and a `&T`
is `Copy`.

**BP11 C and Rust interop.** An `extern` function's parameters are by value as in C; pointers stay `CPtr<T>`.
`carrot bindgen` output does not change, and the Rust interop shim maps a Rust `&T`/`&mut T` parameter to a Carrot
`&T`/`&mut T` parameter one for one.

**BP12 Edition 2027.** The change reaches code through an edition (`fix.md`, FX11), not a flag day:

1. Edition `2027` is added. In a package at edition 2027 the rules above hold; `own`, the `mut` parameter and
   receiver conventions, and the `mut` argument marker are errors (E0002 for `own`, E0001 for a `mut` convention,
   each with the machine-applicable rewrite), and a bare `self` moves.
2. In edition 2026, the same forms are deprecated (E0301) with the same suggestions. Because a bare `x: T` and a bare
   `self` change meaning between the two editions, the deprecation warns on the read-only forms too: a bare
   parameter or receiver whose meaning is a read-only borrow gets the suggestion `&T`/`&self` (or no change for a
   `Copy` type that is not a view, BP13).
3. `carrot fix --migrate` rewrites a package from 2026 to 2027 with those suggestions: signatures, receivers, and
   call sites (BP13), then checks the result under 2027 and writes nothing if it does not compile.
4. Packages at different editions call each other. A call is checked against the callee's signature in the
   compiler's internal form, which has one meaning whatever edition wrote it, and the call site is written in the
   caller's edition: a 2026 caller passes a plain place to a 2027 `&T` parameter and a `mut x` to a 2027 `&mut T`
   parameter, and a 2027 caller writes `&x` and `&mut x` for a 2026 read-only or `mut` parameter. So `std` and the
   official packages can migrate before user code, and a user package can migrate on its own schedule.
5. The edition after 2027 removes the 2026 call-site bridge of item 4 and the `own` keyword's reservation.

**BP13 The mechanical rewrite.** Per parameter: read-only `x: T` becomes `x: &T`, except when `T` is `Copy` and not
a view (then `x: T`, since copying is equivalent) or when `T` is a view (`str`, `[T]`, `&T`, which stay as written);
`mut x: T` becomes `x: &mut T`; `own x: T` becomes `x: T`. Per receiver: `self` becomes `&self`, `mut self` becomes
`&mut self`, `own self` becomes `self`. Per call: an argument for a parameter that became `&T` gets `&` unless it is
already a reference, a view, a `Copy` value passed to a parameter that became by-value, or a `String` at a `str`
parameter (IC1); a `mut x` argument becomes `&mut x`. Inside a migrated body, a read of a parameter that became `&T`
needs no change for field access, method calls, and operators on scalars (RF1, OP15); a place where the old
read-only parameter was used as a value of type `T` (passed on to a `T` parameter, compared with a user type's `==`)
gets `*` or `&` as the type checker's suggestion says.

**BP14 One internal signature.** Every edition's parameters map to the same internal conventions, so a signature
has one meaning whatever edition wrote it, and interface matching, `any` vtables, and code generation are unchanged:

| Edition 2027 | Internal convention | The binding in the body |
| --- | --- | --- |
| `x: &T`, `&self` | read-only `T` (passed by address) | `x: &T`, holding that address |
| `x: &mut T`, `&mut self` | `mut` `T` (passed by address, exclusive) | `x: &mut T`, holding that address |
| `x: T`, `self`, where `T` is `Copy` and not a type parameter | read-only `T` | `x: T`, an immutable copy |
| `x: T`, `self`, any other `T` | `own` `T` | `x: T`, owned |

The third row is why a `Copy` parameter's signature is the same in both editions (`n: i32` is read-only in 2026 and
by-value in 2027), so an interface declared in one edition matches an impl written in the other. A by-value parameter
is still owned for the origin rule (BP7): a view of it cannot be returned (E0122), whatever it maps to. The signature
records how the parameter was written (a reference or a value) so a 2027 call site is checked as written (BP3): a
`&T` parameter takes `&place` or a `&T` value (passed as `*value`), a `&mut T` parameter takes `&mut place` or a `&mut T`
value, and a by-value parameter takes a plain argument. A 2027 call of a 2026 read-only parameter whose type is not
`Copy` takes `&place`, and of a 2026 `mut` parameter `&mut place`. A 2026 call site follows its own rules against the
internal convention, which is the bridge of BP12 item 4.

## Tests

`tests/edition2027/` is the conformance folder of this file. Each case is a package, because an edition is a manifest
setting, and the folder is registered in `tests/README.md` (the folder list, the unit packages, and the suggestion
registry) and in the conformance steps of `.github/workflows/ci.yml`.

| Rules | Tests |
| --- | --- |
| BP1 owned parameters, BP2 borrowed parameters | `unit/src/owned_params.ct`, `unit/src/borrowed_params.ct`; `reference_bodies` (E0005: writing through `&T`, assigning a parameter binding) |
| BP3 call sites | `unit/src/call_sites.ct`; `call_site_errors` (E0003 and E0001 with their suggestions, each applied and the result checked); `exclusive_args` (E0113, E0110); `unit/src/generics_and_closures.ct` (a temporary borrowed through a function value and a closure); `unit/src/any_views.ct` and `any_view_errors` (a borrowed place viewed as an `any`) |
| BP4 receivers | `unit/src/receivers.ct` (`self`, `&self`, `&mut self`, extension and interface methods, reborrowed receivers); `receiver_before_2027` (`&self` before 2027 is E0001) |
| BP7 returned references | `unit/src/returned_refs.ct`; `owned_view` (E0122) |
| BP8 generic code, BP10 closures and function values | `unit/src/generics_and_closures.ct` (`|x: &T|`, `Fn(&T): U`, the method value `Point.sum`, a `&mut` parameter or local reborrowed by a closure call, a function-value call, and an annotated `let`); `reborrow_errors` (another argument of the call reaching the reborrowed place) |
| BP12 the `own`, `mut`, and marker errors | `convention_errors` (E0001 and E0002 with their suggestions) |
| BP12 item 2, the 2026 deprecations | `deprecated_2026` (parameters and call sites, every suggestion applied and the result checked), `deprecated_2026_receivers` |
| BP12 item 4, the bridge | `bridge/old_calls_new` (a 2026 package calls a 2027 one), `bridge/new_calls_old` (a 2027 package calls a 2026 one); each also implements the other edition's interface |
| BP12 item 3, BP13 the mechanical rewrite | `tests/fix/migrate_2027` and `carrot_test_driver check_fix`: the migrated package equals `after`, checks cleanly under 2027, and prints what the 2026 package printed; it covers a derive, `clone`, `==`, `match`, an assignment through a `&mut` parameter, `mem.swap`, a formatter, a `Heap` parameter, a raw pointer, an owned chain over a view, and a generic call that borrows |
| BP13, BP14 as `std` needs them | `unit/src/std_conventions.ct`: a generic call that borrows reaches a `Copy` impl, an owned chain over a view is moved once (`collect` into a `Set` and a `Map`), a `Heap` parameter is read through its reference |

The official packages in `packages/` are at edition 2027 (#1271); the fixture copies in
`tests/packages/official` stay at their editions and reach `std` through the bridge.

**What the move of `std` (#1270) settled.** `std` is at edition 2027 (`std/carrot.toml`, `std_package()` in
`carrot_query`), and a package at an older edition calls it through the bridge (BP12, item 4). The migration of `std`
was `carrot fix --migrate` twice (2024 to 2026, 2026 to 2027) plus four one-line edits the compiler cannot make: a
function used as a value (`or_else(length_error)`), a copy out of a `&mut` (`let mut z = *state`), a view out of a
`&mut [T]` (`xs: *self`), and a generic helper that returns a read-only `T` (`least<T: Ord + Copy>`). The interface
declarations of `std` (`ops.ct`, `fmt.ct`, `iter.ct`, `rw.ct`, `serialize.ct`, `alloc.ct`, and the rest of BP9) are
the migrated ones, and `std/src/builtins.ct`, which only the tools read, is written by hand in the same spelling. What
the migration of `std` added to the rules above:

- A view is `str`, a slice, or a reference, and only a view is read where it is written. An aggregate that holds a view
  (`MapIter` over a list's `[T]`) may own a closure or a list, so a bare `self` or `x: I` of one owns it, and the
  rewrite of its read-only parameter is `&T` like any other (BP13).
- A raw pointer is a value whatever it points to: `p: CPtr<Option<T>>` stays `p: CPtr<Option<T>>` (BP14, third row),
  because `&CPtr<...>` would be the address of the pointer.
- `*x` of a `Heap<T>` parameter that becomes `&Heap<T>` is the `Heap`, not its value, so the rewrite is `**x`; `x.clone()`
  of a parameter that becomes a reference is `(*x).clone()`; `&x` of one is `&*x`; and `match x`, `if let`, `while let`,
  `for ... in x`, and `==` on one read through it with `*` (all E0301 at 2026, each with its suggestion).
- An instance of generic code that borrows (`a.plus(b)` with `b: &T`) may reach an impl whose parameter is a `Copy`
  value (`fn plus(self, other: i32)`), which is the same internal convention (BP14); the instance reads the value
  through the reference, and the template, checked against the bound, is where the written form is judged.
- Code the compiler generates for a derive, an `error` declaration, or a `derives` clause is written in the forms
  before 2027 whatever the package's edition and is never deprecated (BP12).
- The examples in the doc comments of `std` and the official packages are written at edition 2027: a doc test is a
  one-file program with no manifest, so it follows the default edition (#1273), and `carrot doc` shows the signature
  as written at 2027.

## Diagnostics

No new codes. At edition 2027: E0001 (a `mut` parameter or receiver convention), E0002 (`own`), E0003 (a borrow
written or missing at a call site, with the `&` suggestion), E0113 (`&mut` of an immutable place), E0122 (a view
returned from an owned parameter). E0114 and E0115 are reported only at editions before 2027. At edition 2026, E0301
for every deprecated form. The registry in `tests/README.md` gains the suggestions when they land.

## Plan

Each step is one issue, with a `## Verification` section, and they land in this order:

1. **Compiler: edition 2027 and the new conventions.** (#1268) The parser accepts `&self`/`&mut self` receivers; the
   checker gives a bare parameter and receiver their edition's meaning (BP1-BP4, BP7-BP10); the cross-edition call
   bridge (BP12, item 4); the 2026 deprecations and 2027 errors with suggestions. Conformance tests in a new
   `tests/edition2027/` folder; the existing suite stays at its editions and keeps passing.
2. **`carrot fix --migrate` 2026 to 2027** (#1269) (BP13), tested on fixtures and on a copy of `std`.
3. **`std` to edition 2027** (#1270), by the migration plus review of the interface signatures (BP9); the derives and the
   compiler-generated glue (`Drop`, `Clone`, iteration) follow.
4. **The official packages to edition 2027** (#1271): done, every package by `carrot fix --migrate` alone; the one
   gap it found (`let t = s` of a `mut` parameter of a `Copy` type, now rewritten to `let t = *s`) is fixed in the
   migration and covered by `tests/fix/migrate_2027`.
5. **The tools** (#1272): `carrot fmt`, `carrot lint` (its lints that talk about conventions), the language server's hover and
   signature help, `carrot doc`, `carrot refactor` (change signature), the REPL, and the Rust interop shim (BP11).
   Done where a tool writes code: `carrot lint`'s L0014 sees a `&T` parameter that is only cloned and says to take it
   as `x: T` (`spec/lint.md`, LN24); `carrot refactor extract-function` writes `&T`/`&mut T` parameters and `&x`/
   `&mut x` arguments (`spec/refactor.md`, RF10); the language server offers `&self`, `&mut self`, and `self`, writes
   a created function's parameters from the `&x`/`&mut x` its call passes and a created method's receiver as
   `&self` (`spec/lsp.md`), and shows `std`'s iterator methods with `self`. Each follows the edition of the package it
   writes into (`Db::edition_of`). The formatter, hover, signature help, `carrot doc`, `carrot expand`, and change
   signature print the declarations as they are written, and the Rust interop module passes Rust references as
   `CPtr<T>`, so none of them depends on the edition. The REPL runs at the default edition and moves with it (#1273).
6. **The conformance suite and the default edition.** (#1273): done. Edition 2027 is the default, `carrot new` writes
   it, and the suite is migrated by `carrot fix --migrate` and by hand where the tool stops (a function value whose
   annotated type names the old spelling, a test runner's fixture parameter); the tests that pin the edition bridge,
   the conventions before 2027, and the deprecations name edition 2026 or 2024. The gaps the suite found are fixed in
   the compiler: a `str` argument made from a parameter that becomes `&String` is deprecated with the fix `*x` (IC1
   converts only a `String`), a `match` on a slice parameter binds views (AP9), `From.from`'s parameter is the
   interface's and is not deprecated in an impl, `assert_eq`/`assert_ne` compare values at every edition, an impl for a
   `Copy` type matches an interface whose `self` or `Self` parameter is by value (BP14), and a compile-time
   `drop(&mut self)` runs through its reference.
7. **The website and the guides** (#1274) (`website/`, `bun run check:examples`), `README.md`, and the carrot skill:
   done, every guide, example, and snippet is written at edition 2027.
8. **The next edition** (#1275) removes the bridge and the reservation (BP12, item 5).

The decision of `str` (BP6) needs no step of its own: `str` already is the borrowed string type.
