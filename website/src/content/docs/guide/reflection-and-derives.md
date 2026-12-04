---
title: Reflection, derives, and annotations
description: Type metadata, compile-time type queries, user derive declarations, str const parameters, and annotations.
---

Burdin's reflection system lets you inspect a type's layout, fields, variants, and annotations while compiling, and write
your own `derive` implementations in ordinary Burdin code.

## Type metadata

Every type provides compile-time reflection members:

- **`Type.name`** and **`Type.path`**: the short name (`"Point"`, `"Pair<i32>"`) and the full module-qualified path.
- **`Type.size`** and **`Type.align`**: size and alignment in bytes (`usize`).
- **`Type.kind`**: a `TypeKind` value (`Struct`, `Enum`, `Tuple`, `Array`, `Slice`, `Int`, `Float`, `Bool`, `Char`, `Str`, `Fn`, `Ref`, `Other`).
- **`Type.fields`**: for structs and tuples, an array of `FieldInfo` (`name`, `type_name`, `index`, `offset`, `is_priv`, `doc`, `decl`).
- **`Type.variants`**: for enums, an array of `VariantInfo` (`name`, `index`, `arity`, `doc`, `decl`).
- **`Type.params`**: for generic instances, an array of `TypeParamInfo` (`name`, `type_name`).
- **`Type.len`** and **`Type.Element`**: for fixed-size arrays `[T; N]`, the length `N` and element type `T`.

```burdin
struct Point {
    /// Horizontal coordinate.
    x: i32
    y: i32
}

fn main() {
    println("{} ({} bytes, align {})", Point.name, Point.size, Point.align)
    for f in Point.fields {
        println("  {}: {} at offset {}", f.name, f.type_name, f.offset)
    }
}
```

## Field types and compile-time queries

Inside an unrolled `for` over `Type.fields` (or `v.fields` for a variant of `Type.variants`), `f.Type` is the field's
actual type—usable in bindings, generic calls, and recursive reflection.

Combined with `implements<T, I>()` and `if` on compile-time conditions, a generic function or `derive` can branch on
the interfaces a field implements. Only the taken branch is generated:

```burdin
fn show<T>(x: T) {
    for f in T.fields {
        if implements<f.Type, Display>() {
            println("{} = {}", f.name, x.{f.name})
        } else {
            println("{} = <non-Display>", f.name)
        }
    }
}

struct Entry {
    id: i32
    label: String
}

fn main() {
    show(Entry { id: 1, label: String.from("ok") })
}
```

## Building values from reflection

You can construct a struct or enum from reflected fields and variants:

- **Structs**: `Self { for f in Self.fields { .{f.name}: ... } }` initializes every field in an unrolled loop.
- **Enums**: in a `for v in Self.variants` loop, `v.fields` gives the variant's `FieldInfo` entries, and
  `Self.{v.name}(...)` or `Self.{v.name} { for f in v.fields { .{f.name}: ... } }` builds or matches that variant.

```burdin
interface Zero {
    fn zero(): Self
}

derive Zero {
    fn zero(): Self {
        Self {
            for f in Self.fields {
                .{f.name}: 0
            }
        }
    }
}

struct Vec2: Zero {
    x: i32
    y: i32
}

fn main() {
    let v = Vec2.zero()
    println("{} {}", v.x, v.y)
}
```

## User `derive` declarations

A `derive Name { ... }` block implements an interface for any `struct` or `enum` that lists `: Name`. Inside the
derive's methods, `Self` is the concrete type being derived, and the body can use reflection, associated constants, and
associated types:

```burdin
interface FieldCount {
    const COUNT: usize
    fn count(): usize
}

derive FieldCount {
    const COUNT: usize = Self.fields.len()
    fn count(): usize { Self.COUNT }
}

struct Triple: FieldCount {
    a: i32
    b: i32
    c: i32
}

fn main() {
    println("fields: {}", Triple.count())
}
```

## `str` const parameters and `T.field<F>`

A generic function or method can take a `const F: str` parameter to access a field by name, refer to its type as
`T.field<F>`, and get its position with `T.field_index<F>`. Calls are checked per instance at the call site:

```burdin
struct Config {
    host: String
    port: u16
}

fn read_field<T, const F: str>(x: T): &T.field<F> {
    &x.{F}
}

fn main() {
    let cfg = Config { host: String.from("localhost"), port: 8080 }
    println("{} at index {}", read_field<Config, "host">(cfg), Config.field_index<"host">)
}
```

Generic free functions with const parameters also support `where` predicates evaluated at compile time (for example
`where N > 0`).

## Annotations

An `annotation` declares typed compile-time metadata that can be attached to structs, enums, fields, variants,
functions, and interfaces with `#[Name(...)]`:

- **Targets (`on`)**: restrict which declaration kinds can carry the annotation (`on struct, enum, field, variant, fn, interface`).
- **Rules (`requires`, `conflicts`)**: enforce that an annotation only appears alongside required annotations, or never
  alongside conflicting ones.
- **Fields and defaults**: fields can be integers, floats, `bool`, `char`, `str`, payloadless enums, or arrays/`Option`
  of those. Fields with `= expr` have defaults; fields without `=` are required. An `Option<T>` field accepts a bare `T`
  value as `Option.Some(value)`.
- **Reading annotations**: `item.has<A>(): bool` and `item.get<A>(): Option<A>` work on `FieldInfo`, `VariantInfo`, and
  `Type` (`Type.has<A>()`, `Type.get<A>()`)—both at compile time inside unrolled loops (where `has<A>()` can drive a
  compile-time `if`) and at run time on `Type.fields` / `Type.variants`.

```burdin
annotation Rename on struct, field, variant {
    name: str
}

annotation Skip on field

annotation Range on field {
    min: i64 = 0
    max: i64
}

struct User {
    #[Rename("user_id")] id: u64
    #[Range(max: 150)] age: i64
    #[Skip] cache: i64
}

fn main() {
    for f in User.fields {
        if !f.has<Skip>() {
            let key = match f.get<Rename>() {
                Option.Some(r) => String.from(r.name)
                Option.None => String.from(f.name)
            }
            println("{key}")
        }
    }

    // Run-time lookup on `User.fields` bound to a local:
    let fields = User.fields
    for f in fields {
        if let Option.Some(r) = f.get<Range>() {
            println("{} in {}..{}", f.name, r.min, r.max)
        }
    }
}
```
