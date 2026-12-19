# Carrot derives (stage 0)

A struct, enum, or error enum lists the interfaces it implements by itself after its name and generic parameters,
the way an impl block names its interface (`grammar.md`, issue #825):

```
struct Point: Copy, Clone, Eq { x: i32, y: i32 }
struct Pair<T>: Clone, Debug { a: T, b: T }
struct Rgb: C, Copy, Clone { r: u8, g: u8, b: u8 }
enum Color: Copy, Eq { Red, Green }
error enum ParseError: Eq { Empty "empty input" }
struct Config: Default {}
```

`: Iface` on a declaration means "implement this interface with its derived or default implementation". Each name
is one of:

- a built-in derive: the compiler knows exactly nine, `Copy`, `Clone`, `Eq`, `Ord`, `Hash`, `Default`, `Debug`,
  `Serialize`, and `Deserialize`, described below;
- an interface in scope (by name or by a module path) whose methods all have default bodies (`reflection.md`, RFL8-RFL9). The declaration
  implements it exactly as the empty impl block `Type: Iface {}` would, so the usual impl rules apply (`Send` and
  `Sync` still need an `unsafe` block, E0281). To override a default, write the impl block by hand instead.

An interface with a method that has no default (`Drop`, `From`, `TryFrom`, `Display`, or a user interface) cannot be listed:
that is E0234 at the name, because the method has to be written in an impl block. A name that is neither a built-in derive nor an interface in scope
is E0002. The names are separated by `,`, with no trailing comma. On a generic
type, each type parameter needs the interface as well (`Pair<T>: Describe` holds for `Pair<A>` when `A: Describe`),
the rule of every derive; a const parameter needs nothing.

A struct or union may also list the contextual marker `C` once, in any position among the names. It selects
target C layout and does not derive or implement an interface, create a type named `C`, or add bounds to generic
parameters. All other names keep the rules above. Only an unqualified `C` without type arguments is the marker.
C ABI eligibility still uses the existing field-type and no-`Drop` checks; the marker adds no stricter declaration-time
validation. Natural records use `: C`; packed structs use `: C repr(packed)` / `: C repr(packed(N))` after the list.
The old `repr(C...)` forms are rejected (E0164), not compatibility aliases.

The old `derives (...)` clause is gone, and `derives` is an ordinary identifier, so `struct P derives (Eq) { ... }`
is a syntax error (E0001).

Each built-in derive is independent: deriving `Copy` does not provide `clone()`, and deriving `Ord` does not provide
`==`; list every one a program uses. A derive whose requirement is not met is E0130, reported at the offending field
(or at the name in the list for `Copy` on a type that implements `Drop`).

`Drop` is not derivable (E0234). It is declared only as `Type: Drop { fn drop(mut self) { ... } }`
(`memory-rules.md`, DR8). A type that implements `Drop` cannot be `Copy` (E0130).

## `Copy`

A `Copy` value is copied by assignment, by `let`, by passing, and by returning; the source stays usable. The derive
requires every field to be `Copy` and the type not to implement `Drop`. Integers, floats, `bool`, `char`, `()`,
tuples and arrays of `Copy` types, `&T`, `str`, `[T]`, and `CPtr<T>` are `Copy` without a derive. `Copy` is a
compiler-verified bitwise-copy marker with no methods, so it can only be derived: writing `Type: Copy { ... }` is
rejected with `E0130` (issue #1191).

## `Clone`

`x.clone()` produces an independent deep copy and leaves `x` usable. The derive requires every field to be
`Clone`. `Copy` types clone by copying; `String` copies its buffer; `Heap<T>` allocates and clones the pointee; a
`List` clones its elements; structs, tuples, arrays, and enums clone field by field.

A type can also implement `Clone` by hand (`Type: Clone { fn clone(self): Type { ... } }`, `std.ops.Clone`, issue
#1191). The hand-written method satisfies `T: Clone` bounds and is called by `x.clone()` and by containing types'
derived `Clone`, `List.clone()`, `Map.clone()`, and `Heap.clone()`. Deriving `Clone` and also writing `Type: Clone`
is rejected with `E0007`.

## `Eq`, `Ord`, and the comparison interfaces (issue #918)

`Eq` and `Ord` are each one thing with two spellings: a derive (`struct P: Eq, Ord`) installs the structural
`==` and `<`, and an impl block (`P: Eq { fn eq(self, other: P): bool { ... } }`, `P: Ord { fn lt(...) }`) writes
them by hand. There is no separate "partial" interface: the interfaces are `Eq { eq, ne }` and
`Ord { lt, le, gt, ge }` in `std.ops` (`spec/operators.md`). A type that derives `Eq` or `Ord` (or derives `Ord`,
which brings `Eq`) and also writes the interface block has two implementations of it and is rejected with E0007;
remove the derive to write the comparison by hand. Nothing is silently ignored.

Both bounds are satisfied by the derive or by the hand-written interface, and the compiler's built-in comparisons
call whichever the type has. `T: Eq` and `T: Ord` accept the derive or the impl block. A type with an `Ord` block and
no `Eq` of its own has `==` from its order (equal when neither is less), because `Ord` brings `Eq`. `Map`, `Set`, `List.contains`,
slice `contains`, `dedup`, `sort`, `PriorityHeap`, `cmp.min`, `assert_eq`, and `==`/`<` on a list, tuple, array,
`Option`, `Result`, or field that holds such a type then call the type's `eq` and `lt` (for sorting, `a` before `b` when
`a.lt(b)`, equal when neither is less). Two limits:

- A `Map` key or `Set` element whose `==` is hand-written must also derive or implement `Hash` (E0141 otherwise),
  promising that values equal by `eq` hash alike; a hand-written `eq` coarser than the structure needs a matching
  hand-written `Hash` so lookups agree.
- The compile-time interpreter compares structurally inside a list, tuple, or field, so a hand-written `eq` there
  is not called in a compile-time evaluation (a direct `a == b` on the type is).

`Clone`, `Default`, `Hash`, and `Debug` can also be implemented by hand (issue #1191), with `E0007` when a type both
derives and writes one. `Copy` is derive-only (`E0130`).

## `Eq`

`==` and `!=` compare values. The derive requires every field to support `==`. Structs and tuples compare fields in
declaration order and are equal when every field is equal. Enums are equal only in the same variant with equal
payload fields. `Option` and `Result` support `==` when their parts do. A fixed-size array `[T; N]` supports `==` when
`T` does, comparing element by element (milestone 24, issue #484), and a `Map` supports `==` when its keys and values
do, comparing its entries whatever the iteration order. A `List` supports `==` when its elements do: two lists are
equal when they have the same length and equal elements in the same order (issue #928). Slices, references, and `Heap`
do not support `==`. `PriorityHeap` and `Deque` implement `==` by hand in the standard library, since
two heaps with the same elements can store them in different orders and two deques can split them differently between
their ends (`stdlib.md`).

## `Ord`

`<`, `<=`, `>`, and `>=` compare values by the order below. The derive requires every field to support `<`.
Comparison is lexicographic:

- a struct or tuple compares its fields in declaration order, the first unequal field deciding;
- a fixed-size array `[T; N]` compares its elements in index order, the first unequal element deciding;
- an enum compares variant declaration index first (`0` is the first variant written), then, for the same variant,
  its payload fields in declaration order;
- integers compare numerically (signed or unsigned as written), `bool` as `false < true`, `char` by scalar value,
  `String` and `str` byte by byte.

`Ord` implies `Eq`, in the derive and in the bound alike (issue #918): a type that derives `Ord` also has `==` and
`!=`, and the body of `fn f<T: Ord>(a: T, b: T)` may use `a == b` (`bound_closure`). Deriving both is allowed and
means the same as deriving `Ord`. A float field has no derived ordering, so a struct with
an `f64` field cannot derive `Ord` (E0130), even though `<` compares two floats directly. `Option` orders `Option.None`
before `Option.Some` and then by payload; `Result` orders `Result.Ok` before `Result.Err` (its declared variant order) and then by the
payload of the same variant. References and `List` do not support `<`.

## `Hash`

`x.hash()` returns `u64` with the FNV-1a mixing function. Start with the offset basis

```
acc = 0xcbf29ce484222325
```

and fold the value's scalar parts in order. For each part `x` (an integer, `bool`, or `char`), let `w` be its value as
a 64-bit word: signed integers are sign-extended, unsigned integers, `bool` (`0`/`1`), and `char` (its scalar value)
are zero-extended. Then

```
acc = (acc XOR w) * 0x00000100000001b3        (mod 2^64)
```

The parts are: a struct's or tuple's fields in declaration order; an array's elements in index order; a list's length
and then its elements in order; a map's entry count and then each entry, where each entry folds its key and value from
the offset basis and the entries are combined with XOR (so insertion order does not matter); an enum's variant
declaration index (as an `i32` word) followed by the active variant's payload fields in declaration order; an
`Option`'s tag (`false` = `Option.None`, `true` = `Option.Some`) followed by the payload when `Option.Some`; a `Result`'s tag (`true` =
`Result.Ok`) followed by the payload of the active variant. `str` and `String` fold their bytes in order. The derive requires
every field to be `Hash`. Equal values hash equally; the values themselves are pinned by
`m07_generics/unit/src/derive_values`. `x.hash_from(state)` runs the same fold from `state` instead of the offset basis, and
`std.hash` builds `Hasher` on it (`stdlib.md`, "Hashing").

Worked examples (these are the expected values in that test):

| Value | `hash()` |
| --- | --- |
| `Pair { a: 0, b: 0 }` | `590684067820433389` |
| `Pair { a: 1, b: 2 }` | `589729691727335466` |
| `Pair { a: -1, b: 2 }` | `17855101231749507460` |
| `E.A` (first variant) | `12638153115695167455` |
| `E.B(2)` (second variant) | `589729691727335466` |

`Pair` has two `i32` fields; `E` is `enum E { A, B(i32) }`.

A type can also implement `Hash` by hand (`Type: Hash { fn hash_from(self, state: u64): u64 { ... } }`, `std.hash.Hash`,
issue #1191; `hash(self): u64` defaults to `self.hash_from(0xcbf29ce484222325)`). `x.hash()`, `x.hash_from(state)`,
`Hasher.write`, `Map`, `Set`, and derived `Hash` on containing types call `hash_from`. Deriving `Hash` and also
writing `Type: Hash` is rejected with `E0007`.

## `Default`

`Type.default()` is the associated function that returns the type's default value. On a struct, the derive requires
every field to have a default. On an enum, exactly one variant must be marked `default` (e.g. `default Idle` or
`default Value(i32)`), and every field of that variant must have a default (other variants' fields need not have a
default). Deriving `Default` on an enum with no `default` variant, marking more than one variant `default`, or
marking a variant `default` on an enum that does not derive `Default` is `E0130`. The derive requires each
checked field to have a default:

- integers and floats: `0` / `0.0`; `bool`: `false`; `char`: `'\0'`; `()`: `()`;
- a nested struct that derives `Default`: its `default()`;
- a tuple whose parts all have a default: elementwise;
- `String`: an empty string; `Option`: `Option.None`;
- `List` and `Map`: the empty container, when they use the default allocator `Global` (a stored allocator has no value
  to build a default from); `Deque` and `PriorityHeap` derive `Default` from their empty list;
- arrays, `Heap`, and references do not have a default (E0130).

A default value is built as an ordinary value at the use site; there is no hidden storage.

A type can also implement `Default` by hand (`Type: Default { fn default(): Type { ... } }`, `std.ops.Default`, issue
#1191). The hand-written method satisfies `T: Default` bounds and is called by `Type.default()` and by containing
types' derived `Default`. Deriving `Default` and also writing `Type: Default` is rejected with `E0007`.

## `Debug`

`: Debug` implements `Debug`, the interface `{:?}` needs (`format.md`, FM4). The derive requires every
field to implement `Debug` (E0130 at the field) and needs the same bound on a generic type's parameters. The
compiler writes the impl block as ordinary Carrot source (`crates/carrot_syntax/src/derive.rs`) and parses it
with the same parser as a hand-written block, so a derived `Debug` and a written one behave identically:

- a struct writes `Name { field: value, ... }`, every field in declaration order, or `Name` for a struct with no
  fields;
- an enum writes the active variant's name: `Variant` with no payload, `Variant(a, b)`, or
  `Variant { field: value }`;
- each value is written with its own `Debug`, so a nested derived type nests its braces the same way;
- every token of the generated block carries the span of the `Debug` in the derive clause, and the checker does not
  report diagnostics of its own inside it: a field that is not `Debug` is already E0130 at the field.

`Display` is not derived; write `Type: Display { fn fmt(self, mut f: Formatter) { ... } }`.

## `Serialize` and `Deserialize`

`: Serialize, Deserialize` generates the two serialization impl blocks in the standard representation: a struct
writes its fields by name, and an enum writes an externally tagged variant with a positional payload. The generated
impls call the per-shape helpers, write the built-in container shapes out themselves, and name their format parameter
`__S`/`__D`. The exact generated code, the container handling, and the field requirement still to come are in
[`serialization.md`](serialization.md), SER12. The derive is separate from the representation: a type can implement
either interface by hand instead (SER3).

## Tests

| Derive | Tests |
| --- | --- |
| `Copy`, `Clone` | `m05_ownership/unit/src/copy_and_clone`, `m07_generics/unit/src/derives` |
| `Eq`, `Ord` | `m07_generics/unit/src/derives`, `m07_generics/unit/src/derive_values` |
| `Eq` on `List` | `std/src/list.ct`, `m24_stdlib/list_equality_needs_eq` |
| `Hash` | `m07_generics/unit/src/derives`, `m07_generics/unit/src/derive_values` |
| `Default` | `m07_generics/unit/src/derives`, `m07_generics/unit/src/derive_values`, `m07_generics/unit/src/derive_enum_default`, `derive_enum_default_errors` (E0130) |
| Requirement failures | `m07_generics/derive_field_not_eq` (E0130), `m05_ownership/copy_with_drop` (E0130) |
| Interface coverage | `std/src/text.ct`, `std/src/list.ct`, `std/src/map.ct`, `std/src/option.ct`, `std/src/array.ct`, `std/src/range.ct`, `std/src/set.ct`, `std/src/time.ct`, `std/src/iter.ct`, `m24_stdlib/interfaces_missing` |
| `Debug` | `m14_format/unit/src/debug_derive`, `m14_format/unit/src/debug_manual` |
| Hand-written `Clone`, `Debug`, `Default`, `Hash`, and `Copy` rejected | `m07_generics/unit/src/builtin_impl_hand`, `m07_generics/builtin_impl_hand_errors` (E0007, E0130) |
| Recursive types with derives | `m07_generics/unit/src/recursive_types`, `m07_generics/recursive_infinite` (E0009) |
| `Serialize`, `Deserialize` | `std/src/serialize.ct` (`derive errors`) |
| `Drop` not derivable | `m05_ownership/drop_derive` (E0234) |
| Interfaces with default methods | `m07_generics/unit/src/derive_default_interface`, `m07_generics/derive_default_bound` (E0141) |
| Not derivable, unknown name | `m07_generics/derive_not_derivable` (E0234, E0002) |
| The old `derives (...)` clause | `m07_generics/derives_old_syntax` (E0001) |
