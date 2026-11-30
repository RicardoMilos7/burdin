# Impl blocks for generic types

An impl block on a generic type can name specific arguments, and `Drop` can be implemented for a generic type.
Milestone 21 settles both, together with the rules for the built-in interfaces on generic types. This page is the
exact behavior; the tests are `tests/m21_reflect/impl_*.bd`, `impl_modules/`, and `derive_conditional.bd`, and the
Rust unit tests in `crates/burdin_sema/src/impl_match.rs` and `impl_tests.rs`. Rule IDs are IM1-IM12; IM10, impls on built-in types, is tested by `tests/m21_reflect/impl_builtin*.bd`, IM11,
free parameters, by `tests/m21_reflect/impl_free_params*.bd`, and IM12, an interface method that is the type's own,
by `tests/m21_reflect/impl_own_method*.bd`.

```
Stack<T> { fn push(mut self, value: T) }       // every instance
Stack<i32> { fn sum(self): i32 }               // that instance
Pair<i32, B> { fn double_first(self): i32 }    // every instance whose first argument is i32
Holder<List<T>>: Describe { ... }              // every instance whose argument is a list
Guard<T>: Drop { fn drop(mut self) { ... } }   // every instance
```

## IM1. The arguments of an impl are a pattern

The type in an impl header is written with the arguments of the type. Every name in them that is not a type is a
parameter of the impl, and it stands for whatever the argument is: in `Pair<i32, B>`, `B` is any type. A name may
appear nested (`Holder<List<T>>`), and a const argument may be a literal (`Grid<T, 3>`) or a name. A name stands for one
argument only, so a name written twice in one header is E0007 (`Pair<T, T>`); an impl for two equal arguments is not
expressible. A header that names every argument with its own name (`Stack<T>`, `Pair<A, B>`) covers every instance,
as it did before this milestone. The wrong number of arguments is E0003.

## IM2. Which instances an impl covers

An impl covers the instances whose arguments match its pattern: a concrete part of the pattern must be equal and a name
binds to what it matches. `Stack<i32>` covers `Stack<i32>` only, `Pair<i32, B>` covers `Pair<i32, bool>` and
`Pair<i32, i32>`, and `Holder<List<T>>` covers `Holder<List<i32>>`. Inside the impl, each name stands for the type it
matched, as the parameters of `Stack<T>` do, with the bounds the type declares for the argument it was written for.
`where` clauses (`Pair<i32, B> where B: Eq`) restrict the instances further, as for a generic impl: the impl covers
the instance only when the bounds hold.

## IM3. The arguments meet the type's bounds

The arguments of the pattern meet the bounds of the type's parameters, as at any use of the type: `Sorted<Plain>` is
E0141 when `Sorted<T: Ord>` and `Plain` has no `Ord`.

## IM4. Coherence

Two impls of one interface for one generic type overlap when some instance matches both patterns and both
interface arguments (`Stack<T>: Describe` and `Stack<i32>: Describe`; `Pair<i32, B>: Describe` and
`Pair<A, i32>: Describe`). The later one is E0143 and is left out. `where` clauses do not make two impls apart: the
compiler does not decide whether two bounds can hold together. Inherent methods have no such rule of their own: two
impls that define a method of one name for one instance are E0007 at the second method, the rule that two methods of a
type cannot share a name (`m07_generics/duplicate_member.bd`). There is no specialization: an impl on specific
arguments adds methods, it never replaces another impl's.

## IM5. Method resolution

A method call finds the methods of the instance's type: the methods of every impl that covers it. A method added by
`Stack<i32>` is not found on `Stack<bool>` (E0002), and it is not found in a generic body whose `T` is only known to be
`Copy`, since the body is checked once for every `T`. A bound `T: Describe` is met by an instance when an impl of
`Describe` covers it.

## IM6. The body is checked wherever it is used or not

The body of an impl for specific arguments is checked even when no value of the instance exists, as the bodies of
a generic impl are: the instance the pattern names is checked on its own. With names left in the pattern
(`Pair<i32, B>`), the names are opaque there, so a body can use only what the bounds of `B` promise.

## IM7. `Drop` for a generic type

`Type<T>: Drop { fn drop(mut self) { ... } }` implements `Drop` for every instance of the type, a struct or an enum,
and the drop glue of each instance calls it. The block is the usual `Drop` block of stage 0 (`spec/memory-rules.md`,
exactly one method `drop(mut self)`) and a second block for the same type is E0007. Because the glue of an instance
cannot differ from the type's others, the header names every argument with its own name and has no `where` clause:
`Guard<i32>: Drop` and `Guard<T>: Drop where T: Copy` are E0131. The body sees the type's parameters with the bounds
the type declares.

## IM8. Built-in interfaces on a generic type

A derive on a generic type holds for the instances whose parts allow it: `Wrapper<T>: Eq, Clone` makes
`Wrapper<i32>` `Eq` and `Clone` because `i32` is, and `Wrapper<NoEq>` neither, so `==`, `.clone()`, or a bound that
needs them is an error at the use (E0003, E0002, E0141). A requirement that mentions no parameter is checked once, at the
derive (E0130). The rule for `Debug`, `Hash`, `Ord`, and `Default` is the same (`spec/derives.md`).

The built-in derive-only interfaces are `Copy`, `Clone`, `Eq`, `Ord`, `Hash`, and `Default` (`spec/derives.md`). `Eq` and `Ord` are also ordinary interfaces: a block `Wrapper<T>: Eq where T: Eq { fn eq(...) }` is a
hand-written comparison, and next to a derive of the same name it is E0007 (`spec/derives.md`, issue #918). Writing
`Copy`, `Clone`, `Hash`, or `Default` by hand (`Wrapper<T>: Clone where T: Clone { ... }`) is not implemented, for a generic type or a plain one: it is E9000 under
issue #402, whose rule applies to both. The other interfaces are written by hand as ordinary interfaces: `Debug`,
`Display`, `From`, `TryFrom`, `Drop` (IM7), and `Serialize`/`Deserialize`, which a program writes by hand as
`serialization.md` describes. When #402 lands, the `where` clauses
of such a block follow IM2: the block covers an instance when the bounds hold, which is the conditional rule (`T: Eq`).

## IM10. Interfaces on built-in types

A built-in type can implement an interface: a slice, an array, a tuple, or a built-in type's name (`String`, `str`,
`i32`, `bool`, and the others), written as the head of an ordinary impl block.

```
[T]: Describe { fn describe(self): String { ... } }          // every slice
[T; N]: Make where T: Make { fn make(): [T; N] { ... } }     // every array; `N` is a usize const parameter
i32: Describe { ... }
String: FromIterator<char> { fn from_iter<I: Iterator<char>>(own iter: I): String { ... } }
```

- **The head is a pattern.** The names in it that no type goes by are the impl's parameters, as in IM1, and a name
  written as an array's length is a `usize` const parameter (`spec/const-generics.md`, CG4). The block covers the
  types the head matches, when its `where` clause holds (IM2). A name written twice in the head is E0007, as in IM1.
- **Only interfaces, and only this package's.** A built-in type belongs to no package, so a block on one implements
  an interface the same package declares: a package writes `[T]: Describe` for its own `Describe`, and the standard
  library writes the blocks for its own interfaces. Implementing another package's interface for a built-in type is
  E0142. Inherent methods (`i32 { ... }`) and `Drop` are E0003, since a built-in type cannot have methods of its own
  (an extension method, `spec/extensions.md`, adds one to a module instead), and the built-in interfaces of IM8,
  `From`, and `TryFrom` keep their rules (E0142). `Send` and `Sync` follow from the type's parts (`spec/shared.md`), so
  a block for either is E0281.
- **Coherence.** Two blocks of one interface whose heads and interface arguments unify are E0143 (IM4), and two blocks
  whose heads unify cannot both define a method of one name (E0007).
- **Method resolution.** The block's methods are the type's: every module sees them, without a `use`, and a call
  finds them before the compiler's own methods and before any extension method. Where two blocks of one interface
  apply to one type through their `where` clauses (`List<T>: Iterable<T> where T: Copy` beside
  `List<T>: Iterable<&T>`), the block whose clause holds is the one called. An array receiver also finds the
  methods of a block on its slice, through the same view it takes for the slice methods. The interface's default
  methods apply to a covered type unless the block defines them. A function without `self` is called on the type:
  `String.from_iter(it)`, or `T.make()` in a generic body whose `T` becomes `i32`.
- **Bounds.** A bound `T: Describe` is met by a covered type (IM5), in a generic call and as a `where` clause alike.

## IM11. Free parameters

An impl may name a parameter that its head does not: one written only in the interface's arguments, which the `where`
clause may bound.

```
Option<C>: FromIterator<Option<T>> where C: FromIterator<T> { ... }   // `T` is free
String: FromIterator<T> where T: TextPiece { ... }
```

- **Conformance.** The block covers a type when its head matches (IM2) and the interface's arguments a bound asks for
  match the block's, which says what each free parameter stands for; then the `where` clause must hold with every
  parameter known. `Option<List<i32>>` meets `FromIterator<Option<i32>>`, with `T = i32` and `List<i32>:
  FromIterator<i32>`, and does not meet `FromIterator<Option<String>>`.
- **Methods.** Each method of the block takes the free parameters as type parameters of its own, before the ones it
  declares, so a call infers them from its arguments (IT13's inference from an `Iterator` bound included). The
  clauses on a free parameter are its bounds, and a clause on another name that mentions one (`where C:
  FromIterator<T>`) is checked at the call too, once the parameter is known (E0141). The body is checked against the
  clauses on the type's symbolic instance, where `C` is still a name, and again in each instance a call makes.
- **Coherence.** One block with a free parameter is one member per method on each type it covers, so a type can
  collect several kinds of items with one `from_iter` (two blocks would be E0007, IM4).
- **Names.** A free parameter may have the name of one of the type's own parameters (`T` in `Option<C>:
  FromIterator<Option<T>>`, where `Option` declares `T`). The type's identity instance would map `C` to `T` and
  capture it, so such a block's bodies are checked on the instance whose arguments are its pattern (`Option<C>`).
- A plain type (a struct or enum without parameters) cannot have a free parameter yet (E9000), and its impl takes no `where`
  clause (E9000).

## IM12. The type's own method

An interface method with no default may be the implementing type's own method instead of a method of the impl block:
a method of the same name declared in an inherent block of the type (or of the instances the impl covers), with the
interface method's signature under the impl's arguments.

```
List<T, A> { fn iter(self): [T] { ... } }
List<T, A>: Iterable<T> where T: Copy, A: Allocator { type Iter = [T] }      // `iter` is the list's own
List<T, A>: Iterable<&T> where A: Allocator { type Iter = [T] }
```

This is what lets two impls of one interface on one type share a method: a type has one member of each name (IM4),
so the two `Iterable` blocks of `List` cannot each define `iter`. The method is checked like one written in the
block: a different signature is E0003 at the method, as the signature check of every impl method. A type with no
method of that name at all is E0140 at the impl block. The check runs once every method of the type is known, so the
inherent block may come before or after the impl. An impl on a built-in type (IM10) still defines its methods in the
block.

## IM9. Errors

| Code | Meaning |
| --- | --- |
| E0003 | The wrong number of arguments, or an impl on a type (or alias of one) that cannot have methods (`spec/type-aliases.md` AL5) |
| E0007 | A name repeated in an impl header, or two methods of one name on one instance |
| E0131 | A `Drop` impl for specific arguments or with a `where` clause, or one that is not exactly one `drop` |
| E0141 | An argument that does not meet a bound of the type |
| E0142 | An impl of another package's interface for a built-in type (IM10) |
| E0281 | `Send` or `Sync` implemented for a built-in type (IM10) |
| E0143 | An impl that overlaps an earlier impl of the same interface |

## Tests

`impl_specific` (specific methods, an interface for specific instances, mixed and nested patterns), `impl_modules`
(the type in another module, named through a module path), `impl_specific_drop` (`Drop` for a generic struct and
enum), `impl_specific_invalid` (E0003, E0007, E0141, E0143, bodies of unused impls), `impl_drop_invalid` (E0007,
E0131), `derive_conditional` (IM8), `impl_builtin` (IM10: slices, arrays with a const length, scalars,
`String`, default methods, associated functions, bounds, and the array view), and `impl_builtin_invalid` (IM10's
E0003, E0007, E0140, E0142, E0143), `impl_free_params` (IM11: a generic struct and a built-in type with a free
parameter, inference at the call, and a nested bound), and `impl_free_params_invalid` (IM11's E0141 at the call), `impl_free_params_captured` (IM11: a free parameter
named like the type's own), `impl_own_method` (IM12: an inherent method that is the
interface method, through a bound), and `impl_own_method_missing` (IM12's E0003 and E0140).
