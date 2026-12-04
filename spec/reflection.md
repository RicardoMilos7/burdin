# Reflection and user derives

Milestone 21 adds reflection over types and derives written in Burdin. This page is the exact behavior; the tests are
`tests/m21_reflect/`. Rule IDs are RFL1-RFL18 and the later rules listed in the table of contents of each section.
The decisions it records (issue #167) are: the reflection API is a set of compile-time members of every type, the
access to a field by a compile-time name is `x.{name}`, and a derive is declared with the `derive` keyword. Issues
#1209 and #1213 added field types as types, `kind`, `implements`, and the rest of the metadata.

## RFL1. What reflection is

Reflection is not a library and not a macro system. It is a set of members that every type has, evaluated by the
compiler while it checks a function body, and the loop, access, and condition forms that make them useful:

- the members `Type.name`, `.path`, `.size`, `.align`, `.kind`, `.fields`, `.variants`, `.params`, and `.len`, and the
  type-valued `Type.Element` and `item.Type` (RFL2),
- `for item in Type.fields { ... }` and the same over `Type.variants` and `Type.params`, which is unrolled (RFL4),
- `x.{name}`, a field access whose name is known while compiling (RFL5),
- conditions on what the checker knows, which keep only the branch they select (RFL11), among them
  `implements<T, I>()` (RFL12).

Reflection runs when a function body is checked for a concrete type, so a derive body sees the type it is applied to
(RFL8). A generic body is checked symbolically too, where a type parameter has no members yet (RFL7).

## RFL2. The members

| Member | Type | Meaning |
| --- | --- | --- |
| `Type.name` | `str` | the type as written, without the module it lives in; a generic instance includes its arguments: `Point`, `Pair<Leaf>`, `[i32; 4]` |
| `Type.path` | `str` | the full name: the package's name, the module path, the name, and the arguments as the checker prints them (`app.geometry.Square`, `std.list.List<i32>`); a built-in type is its name (`i32`) |
| `Type.size` | `usize` | the size in bytes (the existing `size`) |
| `Type.align` | `usize` | the alignment in bytes (the existing `align`) |
| `Type.kind` | `TypeKind` | what kind of type it is (below) |
| `Type.fields` | `[FieldInfo; N]` | the fields of a struct, or the elements of a tuple, in declaration order |
| `Type.variants` | `[VariantInfo; M]` | the variants of an enum, in declaration order |
| `Type.params` | `[ParamInfo; K]` | the type arguments of a generic instance, in declaration order; a const argument is not a type and is not listed; empty for a type that is no instance |
| `Type.len` | `usize` | the length of an array type |
| `Type.Element` | a type | the element type of an array or slice type |
| `item.Type` | a type | the type of the field or the type argument an unrolled loop variable stands for (RFL4) |

`Type` is any type path: a name, a generic instance, `Self`, a type parameter, an alias, `item.Type`, or
`T.Element`. A tuple or array type is reached through an alias, a type parameter, or `item.Type`, because a type
written in brackets or parentheses is not a path. `FieldInfo`, `VariantInfo`, `ParamInfo`, and `TypeKind` are
declared in the standard library (`spec/stdlib.md`):

```
struct FieldInfo: Clone, Eq, Debug {
    name: String          // the field's name; a tuple's elements are "0", "1", ...
    type_name: String     // its type, as the checker prints it
    index: usize          // its position, from 0
    offset: usize         // its byte offset in the laid-out struct or tuple
    is_pub: bool          // false for a `priv` field
    doc: Option<String>   // its doc comment, as `burdin doc` reads it
    decl: u64             // the declaration's identity, which annotations are found by (RFL17)
}

struct VariantInfo: Clone, Eq, Debug {
    name: String          // the variant's name
    index: usize          // its position, from 0
    arity: usize          // how many fields it carries
    is_tuple: bool        // its fields are positional (`Line(i32)`); false for named fields and a unit variant
    decl: u64             // the declaration's identity (RFL17)
}

struct ParamInfo: Clone, Eq, Debug {
    name: String          // the parameter's name as the type declares it (`T`)
    type_name: String     // the argument, as the checker prints it
    index: usize          // its position among the type arguments, from 0
}

enum TypeKind: Copy, Clone, Eq, Debug {
    Struct  Enum  Int  Float  Bool  Char  Str  String  Unit  Tuple  Array  Slice  Ref  Fn  Other
}
```

The names are `String`, not `str`, because a struct field cannot be `str` (E0120). `Other` is every built-in type the
other variants do not name (`any`, `Heap`, `CPtr`, the never type). A type of the standard library is the kind it is
declared as: `List<i32>` is a `Struct` and `Option<i32>` an `Enum`. `offset` is the layout the code generator gives
the value, so it agrees with `size` and `align`.

A struct has no variants and an enum has no fields: `Enum.fields` and `Struct.variants` are empty arrays, so a derive
written for both kinds can loop over both. A tuple has fields (its elements, named by position) and no variants, and
`()` has neither. An array has a `len` and an `Element` type instead of fields. Any other type (a number, `bool`,
`char`, `str`, an array's `fields`, and the other built-in types) has no fields or variants, and asking is E0230;
`len` on a type that is not an array is E0230 too.

The members are ordinary values: `let fields = Point.fields` binds an array that can be indexed, measured, and
looped over at run time too.

## RFL3. Reserved names

`name`, `size`, `align`, `fields`, `variants`, `kind`, `path`, `params`, and `len` are reserved on every type. An
associated function without `self` named one of them, or an enum variant named one of them, would be ambiguous with the
member and is E0231. A method with `self` (`fn name(self): String`) is called on a value and does not conflict.
`Element` and `Type` are not reserved: they are capitalized like types, and they only mean the reflection member on an
array or slice type and on a loop variable.

## RFL4. `for` over fields and variants

`for item in Type.fields { body }`, and the same over `Type.variants` and `Type.params`, are unrolled while the body is
checked. The rule is syntactic: the loop is unrolled when its iterable is literally a type path (RFL2) followed by
`.fields`, `.variants`, or `.params`, or the `fields` of the variable of an unrolled loop over variants (RFL13). Any
other `for` is the ordinary run-time loop, so `Type.fields` bound first (`let fs = Point.fields; for f in fs { ... }`)
loops over the array at run time. Unrolling works like this: the body is checked once per item, in order, with `item`
standing for that item's value. The loop variable is a plain name or `_`. In each copy the members of the item's
`FieldInfo`, `VariantInfo`, or `ParamInfo` are literals, so they fold into the code, and `item` alone is the item's
value. Two more members exist only on the loop variable, because they are not values of the running program:
`item.Type`, the field's type or the type argument, usable wherever a type is (`let v: f.Type`, `walk<f.Type>()`,
`f.Type.size`, `for g in f.Type.fields`), and a variant's `fields` (RFL13). Writing `f.Type` for anything else (a
`FieldInfo` of the running program, or a local) is E0232. An empty array unrolls to nothing. `break` and `continue` cannot leave
an unrolled loop (E0220, because the unrolled body is no loop); a loop written inside the body may use them for itself.
The body is checked like a loop body, so moving an outer value in it is E0104, as in any loop.

The unrolled loop is the only `for` evaluated at compile time (`spec/const-eval.md`, CE5).

## RFL5. Computed field access

`x.{name}` reads the field whose name is the compile-time string in the braces. The name is a string literal, the
`name` of the loop variable of a `for` over `Type.fields`, or a `str` const parameter (RFL15); the access then means
exactly `x.that_name`, with
the same rules (a missing field is E0002, a private field E0150, the borrow and move rules of a field). A name that is
a number names a tuple element: `t.{"0"}` is `t.0`, so a loop over a tuple's `fields` reads each element. It can be
assigned (`x.{field.name} = v`) and borrowed like any field. A name that is not a compile-time string is E0232.

## RFL6. Where the members are legal

The members are expressions of the checked body, so they work anywhere an expression does, including in `const`
initializers. `Type.size` and `Type.align` keep their existing rules. Reading `Type.fields`
costs nothing at run time beyond building the array it is bound to.

## RFL7. Reflection in generic code

A generic function or impl is checked once symbolically, against its bounds, and once per instance. In the symbolic
check a type parameter has no members yet: `T.fields`, `T.variants`, and `T.params` are empty arrays, `T.name` is the
parameter's name, `T.len` is 0, and `T.Element` is an opaque type of its own, only equal to itself. In an instance the
members are the concrete type's, so `Self.fields` of `Pair<Leaf>` lists `first` and `second`. A field named by a `str`
const parameter (`x.{F}`, `T.field<F>`) is opaque in the same way in the symbolic check, and is the real field in each
instance (RFL15).

## RFL8. Derive declarations

```
derive Describe {
    fn describe(self): String { ... }
}
```

A `derive Name { ... }` item declares the members a derive generates: methods, associated constants
(`const NAME: Ty = value`), and associated type bindings (`type Name = Ty`, `associated-types.md` AT2 and AT8). It is
syntax for the body of an impl block: applying the derive to `Type` (RFL9) registers the impl block
`Type: Name { <the members> }` and checks the members as for a hand-written one, so every error in them is an ordinary
error. Reflection works in all of them, so `const FIELD_COUNT: usize = Self.fields.len()` counts the fields of each
type the derive is applied to. Rules:

- `Name` must name an interface in scope where the derive is applied, and the methods must match it (the usual impl
  rules). A derive with no interface is E0233 at the use.
- The name of a derive cannot be the name of a built-in derive (`Copy`, `Clone`, `Eq`, `Ord`, `Hash`, `Default`,
  `Debug`); declaring one is E0233. The built-in derives keep working as before.
- Derives and interfaces are separate namespaces, so a derive and its interface have the same name. `use m.Name`
  imports the interface and the derive that have that name; `priv derive` is package-private like any item.
- The names in the body resolve where the derive is applied, not where it is declared, so a derive that calls a
  helper needs the helper imported in the module of the type (derives are not hygienic).
- Methods may be `priv`.

## RFL9. Applying a derive

`struct T: Name` (or `enum T: Name`) applies a user derive, alongside the built-in ones (`derives.md`). For a
generic type the generated impl is `Type<A, B>: Name where A: Name, B: Name` (one bound per type parameter; a const parameter takes
none), the rule of the built-in derives: `Pair<Leaf>` works when `Leaf` has the derive too. A derive whose generated
impl does not check is reported at the derive's own lines, once, with the type's name in the message. A member the
interface requires and the derive does not give (a method or an associated constant without a default, or an
associated type) is reported at the name in the type's `:` list (E0140, E0144).

The bound stays one per type parameter (issue #1208 decided it). The other choice, a bound on each field's type
(`where List<A>: Name`, `where i32: Name`), was set aside for three reasons:

- It is the rule of every built-in derive (`derives.md`): `Eq`, `Clone`, `Debug`, and the rest put `A: Eq` on the
  parameters, and a user derive that behaved differently would surprise the reader of `struct T: Eq, Name`.
- A bound on a type that is not a parameter (`where List<A>: Name`) is not part of the language yet (`spec/e9000-audit.md`,
  issue #394), so the generated impl could not be written by hand either.
- A field whose type mentions no parameter needs no bound: the body is checked for each concrete type, so a field
  whose type does not implement what the body uses is reported then. A field such as `List<A>` meets the derive's
  requirements through `A: Name` whenever `List<T>` implements `Name` for `T: Name`, which is how the built-in
  interfaces are implemented for the standard library's containers.

The cost is the one the built-in derives have: a parameter used only in a field that does not need the bound
(`marker: Phantom<A>`) still requires `A: Name` at each use.

## RFL10. Errors

| Code | Meaning |
| --- | --- |
| E0230 | `Type.fields` or `Type.variants` on a type that is not a struct, an enum, or a tuple, or `Type.len` on a type that is not an array |
| E0231 | An associated function or enum variant named `name`, `size`, `align`, `fields`, `variants`, `kind`, `path`, `params`, or `len` |
| E0232 | A computed field access, variant pattern, or variant literal whose name is not a compile-time string, a `for` entry of a struct literal over something other than a reflection list, or `item.Type` (or a variant's `fields`) on something other than the variable of an unrolled loop |
| E0233 | A derive named like a built-in derive, or `struct T: Name` with a user derive and no interface `Name` in scope |

An unknown name after `:` is E0002 (as before), a missing field in `x.{"z"}` is E0002, and E0220 and E0003 apply as
everywhere.

## RFL11. Conditions the checker decides

An `if` whose condition is built only from facts the checker knows while it checks the body is decided then, and only
the branch it selects is checked; the other one is not checked at all and generates nothing. The facts are:

- `bool`, integer, and string literals;
- the members of the variable of an unrolled loop (`f.name`, `f.index`, `f.type_name`, `f.is_pub`, `v.arity`,
  `v.is_tuple`);
- `Type.kind`, `Type.name`, `Type.path`, and `Type.len` of a type path (RFL2), and the variants of `TypeKind`;
- `implements<T, I>()` (RFL12) and `has<A>()` (RFL19);
- `!`, `&&`, `||`, `==`, `!=`, and the integer comparisons over these.

A condition that mentions anything else, or asks about a type parameter of a symbolic check (whose facts are not known
until the instance), is an ordinary condition: both branches are checked, and a compile-time condition (`spec/const-
eval.md`, CE4) still keeps only one branch in the generated code. This is what lets a derive branch on what a field is:

```
for f in Self.fields {
    if f.Type.kind == TypeKind.Struct {
        out.push_str(walk<f.Type>())          // checked only for a field whose type is a struct
    } else if implements<f.Type, Display>() {
        out.push_str(format("{}", self.{f.name}))  // checked only for a field whose type is Display
    }
}
```

It is the one place where code that is not checked can be written, and the reason is that the code is not wrong, only
meant for other types: the same body is checked again for each type the derive is applied to, and every branch some
type selects is checked for that type.

## RFL12. `implements<T, I>()`

`implements<T, I>()` is a compile-time `bool`: whether the type `T` implements the interface `I` (an interface in
scope, possibly with arguments, or a built-in one such as `Clone` or `Eq`). It is an expression like any other,
written as a call with two type arguments and no value arguments, and it means this query unless a local or a function
named `implements` is in scope.

- With a concrete `T` the answer is known, so a condition made of it is decided (RFL11).
- In the symbolic check of a generic body, a type parameter implements `I` when its bounds say so. When they do not, the
  answer is not known yet: the condition is checked as an ordinary one, and the branch it selects is checked with
  `T: I` known, as if the bound were written. The other branch is checked without it, so calling a method of `I` there
  is the error it would be anywhere. A conjunction `implements<T, I>() && implements<U, J>()` gives both facts to its
  branch. The answer in each instance is a literal.
- The check stays local: it reads the signature's bounds and the interface implementations, never another body.

## RFL13. Variant payloads

A variant loop variable `v` (from `for v in Type.variants`) has `fields`: the payload's fields, as `FieldInfo` items,
in declaration order. A tuple variant's fields are named by position, `"0"`, `"1"`, and so on, and a unit variant has
none. `for f in v.fields` is unrolled like a loop over a struct's fields (RFL4), and `f.Type` is the field's type.
`v.fields` exists only on the loop variable: a `VariantInfo` value read at run time has no list of fields (E0232).

A pattern can name the variant by a compile-time string and bind the whole payload to one name:

```
if let Self.{v.name}(p) = self {
    for f in v.fields {
        out.push_str(format(" {}: {:?}", f.name, p.{f.name}))
    }
}
```

- `Type.{name}(p)` matches the variant of `Type` named `name`; `.{name}(p)` takes the enum from the scrutinee, as
  `.Variant` does (`target-typing.md`, TT13). `name` is what RFL5 accepts: a string literal, the `name` of a loop
  variable, or a `str` const parameter.
- The pattern matches every shape: a struct variant, a tuple variant, and a unit variant (whose payload has no
  fields). `_` in place of `p` binds nothing.
- `p` is not a value: it is the name through which the payload's fields are read, `p.{f.name}` or `p.{"radius"}`.
  Each field is bound as an ordinary pattern binds it: a view when the scrutinee is borrowed, a move or a copy when it
  is owned (`memory-rules.md`).
- A scrutinee that is not an enum is E0003, a name that is not a variant of the enum is E0002, and a name that is not
  known while compiling is E0232.

## RFL14. Building values from reflection

A struct literal may set fields from an unrolled loop. The entry `for f in LIST { .{NAME}: VALUE }` stands for one
`NAME: VALUE` per item of `LIST`, with `f` standing for the item while `NAME` and `VALUE` are checked:

```
derive Zero {
    fn zero(): Self {
        Self { for f in Self.fields { .{f.name}: f.Type.default() } }
    }
}
```

- `LIST` is `Type.fields` or the `fields` of a variant loop variable (RFL13); anything else is E0232. `NAME` must be
  known while compiling (RFL5).
- The entry may be mixed with written fields. The fields it gives are checked as written ones would be: a field set
  twice or left out is E0003, a value of the wrong type is E0003, and a `priv` field of a type declared in another
  package is E0150.
- `Type.{name} { ... }` builds the variant of the enum `Type` named `name`, with the same entries. A tuple variant's
  fields are written by position (`.{"0"}: x`, or from its `v.fields`), and a unit variant takes `{}`. An unknown
  variant is E0002.

Together with RFL13 this writes a derive that rebuilds any enum:

```
for v in Self.variants {
    if let Self.{v.name}(p) = self {
        return Self.{v.name} { for f in v.fields { .{f.name}: p.{f.name}.clone() } }
    }
}
```

## RFL15. Fields named by a `str` const parameter (issue #1215)

A generic method can take a field's name as a `str` const parameter (`const-generics.md`, CG10) and be checked where
it is called, which gives checked setters, getters, and builders without generated code:

```
struct Builder<T: Default> {
    value: T
    set: u64
}

Builder<T> {
    fn set<const F: str>(own self, own v: T.field<F>): Builder<T> {
        let mut b = self
        b.value.{F} = v
        b.set |= 1 << T.field_index<F>
        b
    }
}

let b = Builder<Config>.new().set<"port">(8080)
```

- **`x.{F}`** is the field named by the parameter's string, with every rule of RFL5: a private field is E0150, and it
  can be read, assigned, borrowed, and moved like a written field.
- **`T.field<F>`** is the type of that field, usable wherever a type is: a parameter, a return type, an annotation.
  `T` is any type path and `F` a `str` const parameter or a string literal; any other argument is E0232. A tuple's
  elements are named by position: with `T = (i32, bool)`, `T.field<"1">` is `bool`.
- **`T.field_index<F>`** is the field's position in declaration order, a `usize` known while compiling. After
  `field_index` a `<` always opens the argument, so `1 << T.field_index<F>` reads as written.
- **Symbolic check.** In the symbolic check of the generic body the name is unknown, so `x.{F}` and `T.field<F>` have
  an opaque type, `T.field<F>`, equal only to itself: the body can store the value into the field, return it, borrow
  it, and pass it on, but using it as any other type (`let n: u16 = v`, `v + 1`) is E0003. `T.field_index<F>` is
  some `usize` there.
- **Each instance** resolves the field. At a call the parameter types are the instance's, so in
  `set<"port">(8080)` the literal is checked against `u16`, and a value of another type is E0003 at the argument.
- **A missing field** (`set<"prot">(8080)`) is E0002 **at the call** that made the instance, with a note at the
  `x.{F}`, `T.field<F>`, or `T.field_index<F>` that asked for it; so is a private field (E0150). When the signature
  and the body ask for the same missing field, the call gets one error. A call inside another generic body is
  reported at that call, for each instance of the body.

## Tests

`tests/m21_reflect/` covers RFL2-RFL5, RFL8-RFL9, and RFL11-RFL15: `reflect_construct` (derives that build a struct from its fields, rebuild and compare any enum through `Self.{v.name}(p)` and `Self.{v.name} { ... }`, and describe tuple and unit variants), `reflect_construct_invalid` (a field set twice or left out, a value of the wrong type, names not known while compiling, an unknown variant, a pattern on a struct), `reflect_construct_moves` (moving a field out of a borrowed payload), `reflect_construct_packages` (a `priv` field of another package, E0150), `reflect_metadata` (offsets, visibility, doc
comments, `path`, `params`, tuple fields, an array's `len` and `Element`), `reflect_metadata_invalid` (E0230 for an
array's fields and a non-array's `len`, E0231 for the new reserved names), `reflect_type_queries` (a derive that
recurses through `f.Type.fields`, branches on `kind`, and formats only `Display` fields), `reflect_type_queries_invalid`
(E0232 for `f.Type` outside a loop, and a `Display` use in the branch `implements` does not guard),
`reflect_members` (the members on a struct and an enum),
`reflect_invalid` (E0230), `reserved_members` (E0231), `computed_field_invalid` (E0232), `derive_describe` (a derive
that formats any struct), `derive_generic` (a derive on a generic struct and an enum), `derive_associated` (associated constants and types in a derive, read through a bound), `derive_associated_invalid` (missing members, a bad initializer, `Type.NAME()`), `derive_modules` (a derive
imported with its interface), and `derive_invalid` (E0233). RFL15 is `field_param` (a builder, a getter, a borrowing
accessor, assignment through `x.{F}`, `field_index`, tuple elements), `field_param_invalid` (missing fields at the
caller's line, a value of the wrong type, the opaque type used as `u16` and in arithmetic), and `field_param_packages`
(a `priv` field of another package, E0150 at the call).

## RFL16. Annotation declarations (issue #1214)

An `annotation` item declares metadata that can be attached to declarations and read through reflection:

```burdin
annotation Rename on struct, enum, field, variant { name: str }
annotation Skip on field
annotation Arg on field {
    short: Option<char> = Option.None
    long: Option<str> = Option.None
    help: str = ""
}
annotation Count on field requires Arg
annotation Positional on field conflicts Arg, Count
```

- **Namespace and visibility.** Annotations live in their own namespace, so an annotation never collides with a type,
  function, or local of the same name. Both `PascalCase` and `lowercase` names are allowed. `priv annotation` keeps it
  package-private; `use m.Name` imports it like any other item.
- **Targets (`on`).** `on struct, enum, field, variant, fn, interface` lists the declaration kinds the annotation may be
  written on. An annotation without `on` is allowed in every position. An unknown target name is E0235.
- **Rules (`requires` and `conflicts`).** `requires A, B` means every declaration carrying this annotation must also
  carry `A` and `B`. `conflicts A, B` means it cannot appear together with `A` or `B`. Every name in `requires` and
  `conflicts` must be an annotation in scope, may not be the annotation itself, and `requires` may not form a cycle;
  violations are E0235.
- **Fields and defaults.** An annotation without `{ ... }` is a marker (empty struct). Each field must have a plain
  compile-time type: an integer, float, `bool`, `char`, `str`, an enum without payloads, or an array or `Option` of
  those (E0235 otherwise). A field with `= expr` takes that const expression as its default; a field without `=` is
  required.

## RFL17. Annotating declarations (issue #1214)

Annotations are written before a declaration in `#[...]` lists (`#[A, B]` and `#[A] #[B]` are equivalent):

- Allowed positions are structs, enums, fields, variants, functions, and interfaces; writing `#[...]` on any other item
  is E0236.
- Every name must resolve to an annotation in scope (not an ordinary struct or enum, E0236), allow the declaration's
  kind in its `on` list (E0236), and appear at most once on one declaration (E0236).
- All `requires` and `conflicts` rules of the annotations on a declaration must be satisfied; otherwise E0237.
- **Arguments.** Arguments are const expressions checked like a call's: by position for a single-field annotation, by
  name otherwise, and omitted for a marker or when every field has a default. Missing a required field, giving an
  unknown name, or giving the wrong type reports the ordinary argument errors (E0003, E0004, E0214).
- **Bare `Option<T>` values.** For a field of type `Option<T>`, an argument of type `T` is accepted and wrapped as
  `Option.Some(value)`, alongside `Option.Some(...)` and `Option.None`. This wrapping is one level deep: for
  `Option<Option<T>>`, a bare `T` is a type mismatch (E0003).

## RFL18. Reading annotations: `has<A>()` and `get<A>()` (issue #1214)

- `item.has<A>(): bool` and `item.get<A>(): Option<A>` work on `FieldInfo` and `VariantInfo` values, as well as on
  `Type.has<A>()` and `Type.get<A>()` for a struct or enum type `Type`. `A` must name an annotation in scope (E0236
  otherwise).
- Inside an unrolled reflection loop (`for f in Type.fields`) or on a concrete `Type`, `has<A>()` and `get<A>()` evaluate
  at compile time, so `if f.has<A>()` is a compile-time condition (RFL11).
- On a `FieldInfo` or `VariantInfo` value read at run time (for example `let fields = User.fields`), `has<A>()` and
  `get<A>()` look up the annotation by the item's `decl` identity. Annotation values are stored as constant data only for
  declarations whose annotations are queried.
