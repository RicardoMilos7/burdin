# Error code reference

Every Carrot diagnostic carries a code from the registry in [`tests/README.md`](../tests/README.md#error-codes).
This page explains each code, shows a program that triggers it, and says how to fix it. Errors stop compilation;
E0215 is a warning and does not.

The page and its examples are checked by `carrot_test_driver check_error_docs` in CI: the codes must match the registry
exactly, every `carrot` snippet below is a complete program that the check compiles and expects to fail with
exactly the marked diagnostics, and `carrot explain <code>` (which reads this page) must print every entry. The
`//~ E0000` comment at the end of a line marks the line the diagnostic is reported on. An example marked
`mode=test` is compiled with `carrot test`, because a test attribute is checked only in test mode; `mode=export`
runs `carrot bindgen --export` on the package, because that check runs after compilation and only for that command. An example in a
`warning-example` block must compile and emit exactly the marked warnings.

Run `carrot explain E0003` to print one entry in the terminal, or `carrot explain` to list the codes.

Every entry also has a stable address on the hosted copy of this page: `https://ricardomilos7.github.io/carrot/errors/E0003`
for E0003, and in general the root, `/errors/`, and the code. The address ends in the code, and the scheme does not
change between versions, so a link in a log, a bug report, or a code-scanning alert keeps working. Every diagnostic
carries its link: the `url` field of the JSON format, the `helpUri` of a SARIF rule, and a terminal hyperlink on the
code in colored output when the terminal supports it (see [diagnostics.md](diagnostics.md)). `carrot explain` prints it
under the entry.

## E0001: Syntax error

The lexer or the parser could not build a syntax tree from the source: a token, statement, expression, or item
is incomplete or out of place. The message names what was expected or what was not allowed.

<!-- error-example: E0001 -->
```carrot
fn main() {
    let = 5 //~ E0001
}
```
<!-- /error-example -->

**How to fix:** correct the shape of the construct the message names. For a missing name, write it before the `=`;
for an unexpected token, remove it or finish the construct it belongs to.

## E0002: Unknown name

A name does not resolve: no local, parameter, constant, function, type, module, or imported item has that
spelling in the current module and package. The message says which namespace was searched.

<!-- error-example: E0002 -->
```carrot
fn main() {
    println(missing) //~ E0002
}
```
<!-- /error-example -->

**How to fix:** declare the name, import it with a `use` item, or fix the spelling. A `priv` item in another
package is E0150 instead, because the name exists but is not visible; an item that only exists in a later stage is
E9000.

## E0003: Type mismatch

The type of a value is not the type its context requires: a `let` annotation, a parameter, a return type, an
operand, an array element, or a `match` arm. Integer and float literals take their type from context, so a literal
is only mismatched when no annotation can satisfy it.

<!-- error-example: E0003 -->
```carrot
fn main() {
    let n: i32 = "text" //~ E0003
}
```
<!-- /error-example -->

A generic type named without the type arguments it needs is also E0003: `Map.new()` for `Map<K, V>`, or `let xs: List`
in a type position. The message names the missing parameters and the form to write.

<!-- error-example: E0003 -->
```carrot
fn main() {
    let m = Map.new() //~ E0003
}
```
<!-- /error-example -->

**How to fix:** make the two types agree. Convert explicitly, for example with `to_string`, `parse`, or `as` for a
numeric conversion. The one implicit conversion in the language is `String` to `str` at a position that has a `str` type. For
a generic type, write its type arguments, as in `Map<String, i32>.new()`, or give the context that determines them.

## E0004: Wrong number of arguments

A call passes a different number of arguments than the function, method, or built-in declares. The message gives
both counts.

<!-- error-example: E0004 -->
```carrot
fn add(a: i32, b: i32): i32 {
    a + b
}

fn main() {
    let n = add(1) //~ E0004
}
```
<!-- /error-example -->

**How to fix:** pass exactly one argument for each parameter, or change the function's signature to match the call.

## E0005: Assignment to an immutable binding

The left side of an assignment is not mutable: the binding was declared with plain `let`, or it is a read-only
parameter, or it is a binding made by a pattern from a borrowed value. The same rule covers writing through a
read-only parameter.

<!-- error-example: E0005 -->
```carrot
fn main() {
    let x = 1
    x = 2 //~ E0005
}
```
<!-- /error-example -->

**How to fix:** declare the binding with `let mut`, and take the value as a `mut` parameter when a function must
change its caller's place. Read-only parameters are immutable on purpose.

## E0006: Non-exhaustive `match`

The patterns of a `match` do not cover every value the scrutinee can have. The diagnostic is reported at the
`match` line and names the first missing case.

<!-- error-example: E0006 -->
```carrot
enum Color {
    Red
    Green
    Blue
}

fn name(c: Color): str {
    match c { //~ E0006
        Color.Red => "red",
        Color.Green => "green",
    }
}

fn main() {
    println(name(Color.Red))
}
```
<!-- /error-example -->

**How to fix:** add the missing variant, literal, or range patterns, or add an `else` arm to cover everything
that is left.

## E0007: A name is declared more than once

A type, interface, function, constant, test, type parameter, field, enum variant, method, or import repeats a name
that is already declared in the same namespace. The diagnostic points at the second declaration.

<!-- error-example: E0007 -->
```carrot
fn value(): i32 {
    1
}

fn value(): i32 { //~ E0007
    2
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** rename one of the two declarations, or remove it. Types and values have separate namespaces, so a
type and a function may share a spelling; two items in the same namespace may not.

## E0008: Literal out of range for its type

The value of an integer or float literal does not fit the type the context gives it.

<!-- error-example: E0008 -->
```carrot
fn main() {
    let x: u8 = 300 //~ E0008
}
```
<!-- /error-example -->

**How to fix:** use a wider type for the binding or the expression, or write a value the type can represent.

## E0009: A declaration depends on itself

A constant's initializer depends on the constant itself (directly, through other constants, or through the
functions it calls while it is evaluated at compile time), a type alias refers to itself (directly or through other
aliases), or a struct or enum contains itself by value, which would need infinite size.

<!-- error-example: E0009 -->
```carrot
const LIMIT: i32 = LIMIT //~ E0009

fn main() {}
```
<!-- /error-example -->

**How to fix:** break the cycle: give the constant a value that does not mention it, point the alias at a concrete
type, or put the recursive value behind a `Heap<T>` (or a `List<T>`, which allocates).

## E0010: A second `..` in one pattern

A tuple, tuple-variant, or struct pattern has more than one `..`. A pattern stands for the elements it does not
name with one `..`, so a second one has no meaning (`spec/rest-patterns.md`, RP3).

<!-- error-example: E0010 -->
```carrot
fn main() {
    let (a, .., b, ..) = (1, 2, 3) //~ E0010
}
```
<!-- /error-example -->

**How to fix:** keep one `..` and name the parts on the other side of it explicitly.

## E0011: A `..` that stands for nothing

A `..` in a pattern stands for at least one element or field of the matched type. When the pattern already names all of
them, the `..` ignores nothing and is an error (`spec/rest-patterns.md`, RP4). The check uses the type of the value
being matched.

<!-- error-example: E0011 -->
```carrot
struct Pair {
    left: i32
    right: i32
}

fn main() {
    let p = Pair { left: 1, right: 2 }
    let Pair { left, right, .. } = p //~ E0011
    let (a, b, ..) = (1, 2) //~ E0011
}
```
<!-- /error-example -->

**How to fix:** remove the `..`; the pattern already matches the whole value.

## E0012: A `..` in the wrong place in a struct pattern

In a struct pattern, `..` must come after every named field: a `..` before a field, or a field after a `..`, is an
error (`spec/rest-patterns.md`, RP3). A tuple pattern may put its `..` anywhere.

<!-- error-example: E0012 -->
```carrot
struct Pair {
    left: i32
    right: i32
}

fn main() {
    let p = Pair { left: 1, right: 2 }
    let Pair { .., left } = p //~ E0012
}
```
<!-- /error-example -->

**How to fix:** write the `..` last, after the fields you name.

## E0013: A second `..base` in a struct literal

A struct literal has at most one base after `..` (`spec/struct-update.md`, SU1). The second base is an error; the
first one is the base.

<!-- error-example: E0013 -->
```carrot
struct Pair {
    left: i32
    right: i32
}

fn main() {
    let p = Pair { left: 1, right: 2 }
    let q = Pair { ..p, ..p } //~ E0013
}
```
<!-- /error-example -->

**How to fix:** keep one base; name the fields that come from the other value.

## E0014: A struct literal base that is not last

The base of a struct literal, `..base`, is the last item and has no separator after it (`spec/struct-update.md`, SU1).
A field after it, or a comma after it, is an error.

<!-- error-example: E0014 -->
```carrot
struct Pair {
    left: i32
    right: i32
}

fn main() {
    let p = Pair { left: 1, right: 2 }
    let q = Pair { ..p, left: 3 } //~ E0014
}
```
<!-- /error-example -->

**How to fix:** move the `..base` after the named fields, with no comma after it.

## E0015: Struct update on an enum variant

`..base` takes the fields of a struct. An enum variant's fields exist only in the variants the enum has, and a base
of the enum type may hold any of them, so a variant with named fields cannot be updated (`spec/struct-update.md`, SU7).

<!-- error-example: E0015 -->
```carrot
enum Shape {
    Rect { w: i32, h: i32 }
    Dot
}

fn main() {
    let r = Shape.Rect { w: 2, h: 3 }
    let s = Shape.Rect { w: 4, ..r } //~ E0015
}
```
<!-- /error-example -->

**How to fix:** write every field of the variant, or keep the values in a struct and update that.

## E0016: A named rest in a tuple pattern

`..name` binds the elements a rest stands for, and only an array or slice pattern has elements to bind that way. A
tuple pattern takes a plain `..` (`spec/array-patterns.md`, AP6).

<!-- error-example: E0016 -->
```carrot
fn main() {
    let (a, ..rest) = (1, 2, 3) //~ E0016
    println("{a}")
}
```
<!-- /error-example -->

**How to fix:** write `..` without a name in a tuple, or destructure an array with `[a, ..rest]`.

## E0100: Use of a moved value

The value was moved earlier, so this use would read storage that no longer owns anything. The diagnostic carries
a note pointing at the move, and the same code covers a value that is only possibly moved after a branch and one
that is partially moved.

<!-- error-example: E0100 -->
```carrot
struct Thing {
    id: i32
}

fn take(t: Thing) {}

fn main() {
    let t = Thing { id: 1 }
    take(t)
    let u = t //~ E0100
}
```
<!-- /error-example -->

**How to fix:** do not use the value after moving it. Pass it by reference (a `&T` or `&mut T` parameter) if the
callee only needs to look at it, clone it first, or reorder the statements so the move is the last use.

## E0101: Move out of borrowed content

The value is only borrowed here: a `&T` or `&mut T` parameter, a `&self` receiver, a binding from a
borrowed `match` scrutinee, a view, or an element read through a user type's `Index` implementation (which returns
a borrowed reference). The callee does not own it, so it cannot give it away.

<!-- error-example: E0101 -->
```carrot
fn eat(s: String) {}

fn touch(s: &String) {
    eat(*s) //~ E0101
}

fn main() {
    touch(&String.from("x"))
}
```
<!-- /error-example -->

**How to fix:** take the parameter by value (`s: String`) if the function is supposed to consume it, or clone the
value before moving the clone.

## E0103: Partial move out of a type that implements `Drop`

A field may not be moved out of a value whose type has a user `Drop` implementation: the destructor must always
see the whole value. The type may be moved as a whole.

<!-- error-example: E0103 -->
```carrot
struct Inner {
    n: i32
}

struct Outer {
    inner: Inner
}

Outer: Drop {
    fn drop(&mut self) {}
}

fn main() {
    let o = Outer { inner: Inner { n: 1 } }
    let i = o.inner //~ E0103
}
```
<!-- /error-example -->

**How to fix:** move the whole value, or restructure so the field that must move out is not stored in a type with
a destructor.

## E0104: Value moved in a previous loop iteration

A value declared outside a loop is moved inside its body. The first iteration succeeds; the next one would use the
same, already moved value.

<!-- error-example: E0104 -->
```carrot
struct Thing {
    id: i32
}

fn take(t: Thing) {}

fn main() {
    let t = Thing { id: 1 }
    for i in 0..3 {
        take(t) //~ E0104
    }
}
```
<!-- /error-example -->

**How to fix:** create the value inside the loop, clone it for each iteration, or move it before or after the loop
instead of inside it.

## E0110: Exclusivity violation in a call

Two arguments of the same call mention overlapping places, and one of them is moved or borrowed exclusively (`&mut`
or a `&mut self` receiver). The other argument's span is attached as a note.

<!-- error-example: E0110 -->
```carrot
struct Counter {
    n: i32
}

fn add_to(c: &mut Counter, amount: i32) {
    c.n = c.n + amount
}

fn main() {
    let mut c = Counter { n: 1 }
    add_to(&mut c, c.n) //~ E0110
}
```
<!-- /error-example -->

**How to fix:** pass distinct places. Compute the overlapping value into a local before the call, or split the
receiver so one argument uses a field the other does not mention.

## E0111: Conflicting borrow

A write, a `&mut`, or a move happens while a borrow of the same place is still live (its last use is later).

<!-- error-example: E0111 -->
```carrot
struct Pair {
    a: i32
    b: i32
}

fn first_of(p: &Pair): &i32 {
    &p.a
}

fn main() {
    let mut p = Pair { a: 1, b: 2 }
    let r = first_of(&p)
    p.a = 5 //~ E0111
    println((*r).to_string())
}
```
<!-- /error-example -->

The same code reports the conflicts between the tasks of a `task.scope`: what a task started with `Scope.spawn`
borrows stays borrowed until the scope body ends, so the body (or another task) cannot write a place a task borrows,
two tasks cannot both write one place, and a task started in a loop cannot borrow a place mutably, because every
iteration would start another task that writes it (`spec/tasks.md`, TK7).

**How to fix:** finish using the reference before changing the place, for example by moving the last read of `r`
above the assignment, or by copying the value out instead of holding a view.

## E0113: Mutable use of an immutable place

An operation needs to mutate a place, but the place cannot be mutated: the binding is not `mut`, the place is a
`&T` parameter or a read-only pattern binding, a `&mut` is taken from an immutable place, or an index assignment
needs the user type's `IndexMut` implementation and the receiver is not mutable.

<!-- error-example: E0113 -->
```carrot
struct Counter {
    n: i32
}

fn bump(c: &mut Counter) {
    c.n = c.n + 1
}

fn main() {
    let c = Counter { n: 0 }
    bump(&mut c) //~ E0113
}
```
<!-- /error-example -->

**How to fix:** declare the binding with `let mut`, or make the root of the place mutable. A `&mut` argument at the
call site only says the callee may mutate; the binding itself must still be mutable.

## E0114: Missing `mut` marker

The parameter is declared `mut`, so every call must mark the argument with `mut` as well (CV2). The call is passed
plainly here. Only editions before 2027 have the marker: edition 2027 writes the borrow, `bump(&mut c)`, and a plain
argument there is E0003.

<!-- error-example: E0114 target=. -->
```carrot
// --- carrot.toml ---
[package]
name = "app"
edition = "2024"

// --- src/main.ct ---
struct Counter {
    n: i32
}

fn bump(mut c: Counter) {
    c.n = c.n + 1
}

fn main() {
    let mut c = Counter { n: 0 }
    bump(c) //~ E0114
}
```
<!-- /error-example -->

**How to fix:** write `mut` before the argument: `bump(mut c)`. The diagnostic's JSON suggestion is the insertion
of `mut ` at the argument's position.

## E0115: `mut` marker on a non-`mut` parameter

The argument is marked `mut`, but the parameter is read-only or `own`, and only a named `mut` parameter takes the
marker at the call site (CV3). Only editions before 2027 have the marker: at edition 2027 it is E0001.

<!-- error-example: E0115 target=. -->
```carrot
// --- carrot.toml ---
[package]
name = "app"
edition = "2024"

// --- src/main.ct ---
struct P {
    id: i32
}

fn eat(own p: P): i32 {
    p.id
}

fn main() {
    let p = P { id: 1 }
    println(eat(mut p).to_string()) //~ E0115
}
```
<!-- /error-example -->

**How to fix:** remove the `mut` marker. The diagnostic's JSON suggestion is the deletion of the marker and the
whitespace after it.

## E0120: Reference or view in a struct field, enum variant, or collection

References and views are second-class: they may live in a local, a parameter, a return value, and a pattern
binding, but not inside a struct field, an enum variant, a collection element, or a type stored in one.

<!-- error-example: E0120 -->
```carrot
struct Holder {
    o: Option<&i32> //~ E0120
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** store the value itself and own it, or pass the reference as a function parameter instead of
packing it into a data type.

## E0121: Returned reference derives from more than one parameter

A second-class result must derive from exactly one parameter (RT1). This function returns a reference that can
come from either of two parameters, so the caller cannot tell which one stays borrowed.

<!-- error-example: E0121 -->
```carrot
struct Counter {
    n: i32
}

fn pick(a: &Counter, b: &Counter, first: bool): &i32 { //~ E0121
    if first { &a.n } else { &b.n }
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** return a reference derived from one parameter only, or return an owned value instead. A static
string literal is the one result that needs no parameter.

## E0122: Returned reference points to a local

A returned reference or view points at storage that dies when the function returns: a local, a by-value parameter
(which is dropped), or a temporary.

<!-- error-example: E0122 -->
```carrot
struct Counter {
    n: i32
}

fn make(c: Counter): &i32 { &c.n } //~ E0122

fn main() {}
```
<!-- /error-example -->

**How to fix:** return an owned value, or return a view derived from a `&T` or `&mut T` parameter, whose storage
belongs to the caller.

## E0123: View outlives the storage it borrows from

A view stored in a local borrows from storage that dies before the binding: a temporary, which is dropped at the
end of its statement, or a local of an inner block, which is dropped before the binding escapes it.

<!-- error-example: E0123 -->
```carrot
struct Pair {
    a: i32
    b: i32
}

fn first_of(p: &Pair): &i32 {
    &p.a
}

fn main() {
    let r = first_of(&Pair { a: 1, b: 2 }) //~ E0123
}
```
<!-- /error-example -->

**How to fix:** keep the source in a local that outlives the view (`let pair = Pair { a: 1, b: 2 }` and then
`first_of(&pair)`), or store an owned value instead of a view.

## E0130: Derive requirement not met

A field's type does not satisfy the trait being derived, or the type combines derives or interfaces that cannot
coexist (`Drop` with `Copy`). The diagnostic points at the offending field or derive clause.

<!-- error-example: E0130 -->
```carrot
struct Bad: Copy, Clone { //~ E0130
    n: i32
}

Bad: Drop {
    fn drop(&mut self) {}
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** give the field type the derive it needs, stop deriving the member, or remove one of the conflicting
declarations. A type with a destructor is never `Copy`.

## E0131: Invalid `Drop` implementation

A `Drop` block is exactly one method named `drop`. The diagnostic is reported at the block when it has more than
one method, or at the method name when the one method is named something else.

<!-- error-example: E0131 -->
```carrot
struct Widget {
    id: i32
}

Widget: Drop { //~ E0131
    fn drop(&mut self) {}
    fn extra(self) {}
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** write `Type: Drop { fn drop(&mut self) { ... } }` with no other methods. Put any other cleanup in an
ordinary method or in the `drop` body.

## E0140: Interface implementation is missing a method

The `Type: Interface` block does not implement every method that has no default. The diagnostic is reported at the
implementation line.

<!-- error-example: E0140 -->
```carrot
interface Shape {
    fn area(self): i32
    fn name(self): str
}

struct Sq {
    n: i32
}

Sq: Shape { //~ E0140
    fn area(self): i32 { self.n }
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** implement the missing method in the block, or give the interface method a default body that the
implementation can inherit.

## E0141: Interface bound or `requires` not satisfied

A generic call passes a type argument that does not meet the bound, an `impl` does not satisfy the interface's
`requires`, a generic body uses an operation its bounds do not provide, or a user type has no implementation of an
operator interface (`Add`, `Neg`, `Eq`, `Ord`, `Index`, `IndexMut`, ...) that the expression needs. The
message names the missing interface or bound.

<!-- error-example: E0141 -->
```carrot
interface Shape {
    fn area(self): i32
}

struct Plain {
    n: i32
}

fn report<T: Shape>(s: T) {
    println(s.area().to_string())
}

fn main() {
    report(Plain { n: 1 }) //~ E0141
}
```
<!-- /error-example -->

**How to fix:** implement the interface (or add the derive) for the type argument, or pass a type that already has
it. Inside a generic body, only the operations the bounds promise are available.

## E0142: Orphan rule violation

An `impl` block adds inherent methods or a `Drop` implementation to a type the current package does not declare,
or implements a foreign interface for a foreign type. An implementation needs a local type or a local interface
(EX2/coherence).

<!-- error-example: E0142 -->
```carrot
String: From<i32> { //~ E0142
    fn from(n: i32): String { n.to_string() }
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** move the implementation to the package that declares the type, or implement a local interface for
the foreign type instead.

## E0143: Overlapping implementations

Two impl blocks of one interface for one generic type apply to a common instance: `Stack<T>: Describe` covers every
instance, so `Stack<i32>: Describe` covers an instance the first one already has. The compiler reports the later block
and leaves it out. `where` clauses do not tell two impls apart, because the compiler does not decide whether two
bounds can hold together.

<!-- error-example: E0143 -->
```carrot
interface Describe {
    fn describe(self): String
}

struct Stack<T> {
    items: List<T>
}

Stack<T>: Describe {
    fn describe(self): String { String.from("any") }
}

Stack<i32>: Describe { //~ E0143
    fn describe(self): String { String.from("ints") }
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** keep one impl that covers the instances you mean, or give the two impls patterns that do not
overlap (`Stack<i32>` and `Stack<bool>`). An inherent impl on `Stack<i32>` cannot repeat a method the general impl
already gives that instance (E0007): give it another name.

## E0144: Interface implementation's associated type bindings are wrong

An interface may declare associated types with `type Name`, and a `Type: Interface` block must bind each of them
exactly once with `type Name = Type`. The diagnostic covers a missing binding (reported at the impl line), a binding
of a name the interface does not declare (reported at the binding), and a `type` entry in an impl block that names
no interface at all, such as an inherent or `Drop` block (reported at each entry).

<!-- error-example: E0144 -->
```carrot
interface Shape {
    type Item
    fn area(self): i32
}

struct Sq {
    n: i32
}

Sq: Shape { //~ E0144
    fn area(self): i32 { self.n }
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** bind every associated type the interface declares (`type Item = i32`), remove bindings for names
the interface does not declare, and keep `type` entries only in `Type: Interface` blocks.

## E0145: An associated type projection that cannot be resolved

A projection (`Self.Item`, `T.Item`, or `<T as Interface>.Item`) needs exactly one interface to answer it. The
shorthand `T.Item` is ambiguous when more than one interface gives `T` that associated type, and a projection on a
type no interface gives that associated type has no answer. When more than one interface applies, name the one you
mean.

<!-- error-example: E0145 -->
```carrot
struct Sq {
    n: i32
}

fn f(a: Sq): Sq.Missing { 0 } //~ E0145

fn main() {}
```
<!-- /error-example -->

**How to fix:** write `<Sq as Interface>.Item` to name the interface, or use a type (or a bound) that an interface
implements with that associated type. An interface's own method can use `Self.Item` freely.

## E0150: Use of a `priv` item from another package

The item exists but is package-private: another package may not import it, read or write a private field,
construct a struct with a private field, or call a private method. The bundle below is two packages; the app
imports a private function from the dependency.

<!-- error-example: E0150 target=app -->
```carrot
// --- app/carrot.toml ---
[package]
name = "app"

[dependencies]
lib = { path = "../lib" }

// --- app/src/main.ct ---
use lib.secret //~ E0150

fn main() {
    secret()
}

// --- lib/carrot.toml ---
[package]
name = "lib"

// --- lib/src/lib.ct ---
priv fn secret() {}
```
<!-- /error-example -->

**How to fix:** make the item visible in the package that declares it (remove `priv`), or stop using it from the
other package and rely on the public surface instead.

## E0160: `?` outside a function returning `Option` or `Result`

The `?` operator can only return early from a function (or test block) that returns `Option` or `Result`, with an
error type the value can convert into.

<!-- error-example: E0160 -->
```carrot
fn get(): Result<i32, i32> {
    Result.Ok(1)
}

fn f(): i32 {
    let x = get()? //~ E0160
    x
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** change the function's return type to a matching `Result`/`Option`, or handle the value with
`match`, `orelse`, or `unwrap` instead of `?`.

## E0161: Operation that requires `unsafe` outside `unsafe`

Calling an `extern "C"` function, an `unsafe fn`, or an `unsafe` interface method needs an `unsafe` block (or an
`unsafe fn` body). So does any raw-pointer operation: creating, holding, passing, moving, dereferencing, testing
(`.is_null()`), comparing, offsetting, or casting a `CPtr` value.

<!-- error-example: E0161 -->
```carrot
extern "C" {
    fn abs(x: i32): i32
}

fn main() {
    let n = abs(-5) //~ E0161
}
```
<!-- /error-example -->

**How to fix:** wrap the call in `unsafe { ... }`, or mark the enclosing function `unsafe` if the whole body
should carry the requirement.

## E0162: Type or convention not allowed in an `extern "C"` declaration

Parameters and results may be integers up to 64 bits, floats, raw or C function pointers, and
`repr(C)` records whose fields are recursively C-compatible and have no destructor. Non-C records,
Carrot owning types, and root `bool` values are rejected. C `_Bool` uses `u8`.
Declarations have no generics, receiver, or `mut`/`own` convention markers. Exported definitions
follow the same type rules and reject `...`. This code also reports non-Copy union fields,
union destructors, invalid union literals, and references into packed records or union members.

On `wasm32-unknown-unknown`, the same ABI diagnostic also covers
invalid `extern "js"` definitions. These must be ordinary scalar functions
with non-reserved export names and no C, unsafe or variadic convention.
They are only available on the browser target (WB4).

<!-- error-example: E0162 -->
```carrot
extern "C" {
    fn takes_string(s: String): usize //~ E0162
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** use an integer, float, or `CPtr<T>` in the declaration; pass strings as a `CString`/`CStr` pointer,
and declare a plain C signature without conventions or receivers.

## E0163: Invalid `extern` declaration

An `extern` declaration names a symbol the runtime reserves (`main`, `carrot_rt_*`, `carrot.*`), declares a generic
function, or gives a second declaration of one symbol a different signature than the first. The diagnostic points
at the offending name.

<!-- error-example: E0163 -->
```carrot
extern "C" {
    fn carrot_rt_panic(): i32 //~ E0163
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** choose a symbol the runtime does not own, remove the type parameters from the declaration, or make
every declaration of one symbol use the same signature. The first declaration defines the ABI.

## E0164: Unsupported `repr`

Supported layouts are `repr(C)`, `repr(C, packed)`, and `repr(C, packed(N))`.
The packing cap must be 1, 2, 4, 8, or 16. A union requires plain `repr(C)`.

<!-- error-example: E0164 -->
```carrot
struct Packed repr(packed) { //~ E0164
    x: i32
    y: i32
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** write `repr(C)`, or remove the marker to keep the default layout.

## E0170: Invalid test attribute

A `test` item's attribute list is checked when the test is compiled. The list may name `ignore`, `timeout`,
`should_panic`, or `should_fail`, each once. The message names the unknown or repeated attribute,
the value the attribute does not take, or an incompatible combination: `should_panic` with `should_fail`.

<!-- error-example: E0170 mode=test -->
```carrot
test "repeated" [ignore, ignore] { //~ E0170
    assert(true)?
}
```
<!-- /error-example -->

**How to fix:** write each attribute once, with the value it takes: `ignore`, `timeout(500)`, `should_panic`,
`should_panic("message")`, or `should_fail`. Use `should_fail` on its own rather than together with
`should_panic`; the first expects a returned error and the second a panic abort.

## E0171: A second-class closure escapes

A closure that borrows its captures is a second-class value: it may be called in place, kept in a local, or passed
to a generic parameter, but it cannot be returned or stored where an owned closure type (`Fn(...)`, `FnMut(...)`,
`FnOnce(...)`) is expected, because the borrow would outlive the storage it points at. A closure that moves a view
(`str`, `&T`, `[T]`, or an aggregate containing one) into its record is second-class for the same reason: the record
holds a pointer to storage it does not own. The same code reports a closure whose declared return type is a view
(`str`, `&T`, `[T]`): the result would point into the closure's capture record, which is gone once the call returns.

<!-- error-example: E0171 -->
```carrot
fn main() {
    let n = 1
    let f = || n
    let g: Fn(): i32 = f //~ E0171
}
```
<!-- /error-example -->

Tasks of a scope have two more cases (`spec/tasks.md`, TK7). A closure given to `Scope.spawn` that borrows must be
written at the call; passing a closure variable that borrows hides the borrow from the checker. And a task may borrow
only places that outlive the scope body, so borrowing a local of the body is rejected: the local is gone before the
scope waits for the task. Declare the variable before the `scope` call, give the task a copy of the value it needs, or return the
result through a task handle (`task.spawn`).

**How to fix:** make the closure own its captures by writing it where an owned closure type is expected (the
compiler then captures by move), or move the captured value into a local first and capture that. A captured view
counts as borrowed even when its bits are copied into the record, so convert it to an owned value (for example,
`String.from(s)`) before capturing it. A closure passed through a generic `F` with an `Fn` bound keeps its borrow
and needs no change.

## E0172: Invalid snapshot assertion

`assert_snapshot(value)` compares the `Debug` text of `value` with a snapshot `carrot test` keeps, and
`assert_snapshot(value, @"...")` keeps the snapshot in the source instead. The inline snapshot `@"..."` is only
meaningful there: anywhere else it is this error. So are an `assert_snapshot` call without a value, with more than
the value and one inline snapshot, with a named argument other than `display`, or with a `display:` that is not
`true` or `false` written out.

<!-- error-example: E0172 mode=test -->
```carrot
test "stray" {
    let text = @"hello" //~ E0172
}
```
<!-- /error-example -->

**How to fix:** pass the inline snapshot as the second argument of `assert_snapshot`, and give `display:` a literal:
`assert_snapshot(value, @"hello", display: true)`.

## E0173: Invalid fuzz block

A `fuzz name(data: [u8]) { ... }` block takes exactly one parameter, a `[u8]` view of the input `carrot fuzz` feeds
it, and returns nothing: a crash (a panic, or a failed assertion that panics) is how it reports a bug. Another
parameter list, a result type, or a second fuzz block of the same name in one package is this error.

<!-- error-example: E0173 mode=test -->
```carrot
fuzz parse(data: [u8], extra: i32) { //~ E0173
}
```
<!-- /error-example -->

**How to fix:** take one `[u8]` parameter and decode what the block needs from it, and give each fuzz block of a
package its own name.

## E0180: Type arguments on a non-generic type

A type path supplies type arguments to a type that declares no type parameters, such as a plain struct or a
built-in like `i32`.

<!-- error-example: E0180 -->
```carrot
struct Pair {
    a: i32
}

fn main() {
    let p: Pair<i32> = Pair { a: 1 } //~ E0180
}
```
<!-- /error-example -->

**How to fix:** remove the type arguments, or declare the type with the parameters the program needs
(`struct Pair<T> { ... }`).

## E0181: Generic instantiation recursion limit

Instantiating a generic function, method, or type produced type arguments nested deeper than the compiler's recursion
limit (`128`), or exceeded the instantiation budget (`50000` items). This happens when a generic function calls itself
with an ever larger type (such as `W<T>`) or a generic type expands without end during monomorphization.

<!-- error-example: E0181 -->
```carrot
struct W<T> {
    v: T,
}

fn deep<T>(x: T, n: i32): i32 {
    if n == 0 {
        0
    } else {
        deep(W { v: x }, n - 1) //~ E0181
    }
}

fn main() {
    println("{deep(1, 3)}")
}
```
<!-- /error-example -->

**How to fix:** break the type-level recursion so each recursive call uses the same concrete type instead of wrapping
its type parameter further—for example, box the recursive layer behind `any` or an enum so the static type stays
fixed across calls.

## E0190: Format specifier that is malformed or does not apply

The text after the `:` of a placeholder (`{value:spec}`) follows the grammar
`[[fill]align][+][#][0][width][.precision][type]`. The diagnostic is reported for a character that does not fit
that grammar (an unknown type letter, a `.` with no digits, a width over 4096), and for a specifier the value
cannot take: `x`, `X`, `b`, and `o` format integers only, a precision formats floats, text, and user types, and
`+`, `#`, and `0` format numbers. `spec/format.md` has the table of what each value type accepts.

<!-- error-example: E0190 -->
```carrot
fn main() {
    let n = 5
    let s = "text"
    println("{s:x}") //~ E0190
    println("{n:.2}") //~ E0190
}
```
<!-- /error-example -->

**How to fix:** use a specifier the value's type accepts. Integers take a width, fill and alignment, `+`, `0`, and
a radix; floats and text take a width, fill, alignment, and a precision; `{:?}` takes a width, fill, and
alignment. A user type chooses what to honor in its `fmt` body (through `f.pad`).

## E0191: Placeholder naming an argument the call does not have

A `{}` or `{n}` placeholder uses an argument of the enclosing `println`, `print`, `format`, or `eprint` call. The
diagnostic is reported when there are fewer arguments than the placeholder needs (in a bare string literal outside
a format call, every `{}` and `{n}` is such a placeholder).

<!-- error-example: E0191 -->
```carrot
fn main() {
    let name = "ana"
    println("{} {}", 1) //~ E0191
    println("{1}") //~ E0191
    println("{name} {name}")
}
```
<!-- /error-example -->

**How to fix:** add the argument the placeholder needs, or use the placeholder name syntax for a value in scope
(`{name}`).

## E0192: Argument of a format call that the format string does not use

Every argument after the format string must be used by a placeholder. The diagnostic is reported at the unused
argument, so an argument left over from an edit is easy to spot.

<!-- error-example: E0192 -->
```carrot
fn main() {
    println("hello {}", "ana", 7) //~ E0192
    println("{} {}", 1, "x", 2) //~ E0192
}
```
<!-- /error-example -->

**How to fix:** use the argument with `{}` or `{n}`, or remove it from the call.

## E0193: Value that does not implement `Display` or `Debug`

`{}` needs the value's type to implement `Display`, and `{:?}` needs `Debug`. Integers, floats, `bool`, `char`,
`str`, and `String` implement both; `()` and the compound types (tuples of 2 to 4, `Option`, `Result`, `List`,
`Heap`) implement `Debug` when their parts do; a struct or enum implements them with an impl block or, for `Debug`
only, with `struct T: Debug`. A type parameter needs the interface as a bound (`fn show<T: Display>(value: &T)`).

<!-- error-example: E0193 -->
```carrot
struct Plain {
    id: i32
}

struct Shown {
    id: i32
}

Shown: Display {
    fn fmt(&self, f: &mut Formatter) {
        self.id.fmt(f)
    }
}

fn main() {
    let plain = Plain { id: 1 }
    let shown = Shown { id: 2 }
    println("{plain}") //~ E0193
    println("{plain:?}") //~ E0193
    println("{shown:?}") //~ E0193
    println("{shown}")
}
```
<!-- /error-example -->

**How to fix:** write `Type: Display { fn fmt(&self, f: &mut Formatter) { ... } }`, or add `Debug` to the
interfaces after the type's name, or use `{:?}` when the type only implements `Debug`. A generic function adds the bound
(`<T: Display>`). When the message says the type implements `Debug`, `{:?}` formats it.

## E0194: Format string that is not a string literal

A call with more than one argument builds its text from the first argument, which must be a string literal (with
or without placeholders), because its placeholders are checked against the rest of the call at compile time. A
plain call with one argument is unchanged: `println(text)` writes any `str` value, literal or not.

<!-- error-example: E0194 -->
```carrot
fn main() {
    let template = "n is"
    let n = 3
    println(template, n) //~ E0194
}
```
<!-- /error-example -->

**How to fix:** write the format string out at the call (`println("n = {n}")`), or format into a `String` first
(`let text = format("n = {n}")`) and print the value.

## E0195: Argument used twice that cannot be evaluated once

A format call evaluates each argument once, even when several placeholders use it. A place is borrowed, and a `Copy`
value is copied, so both can be used again. Any other value, such as a call that returns a `String`, has no name to
reuse, and a placeholder that uses it a second time is this error. The argument exists, so E0191 does not apply.

<!-- error-example: E0195 -->
```carrot
fn made(): String {
    String.from("made")
}

fn main() {
    println("{0} {0}", made()) //~ E0195
}
```
<!-- /error-example -->

**How to fix:** bind the value to a `let` first and pass the name, so both placeholders use a place
(`let text = made()` then `println("{0} {0}", text)`).

## E0200: `any` or `impl` applied to something that is not an interface

`any` and `impl` take an interface name (with optional type arguments), because the value is reached through a
vtable and implemented by types that satisfy that interface. A type (`any P`), a type parameter, or a built-in bound
(`any Copy`) cannot be used this way.

<!-- error-example: E0200 -->
```carrot
struct P {
    x: i32
}

fn main() {
    let p: any P = P { x: 1 } //~ E0200
}
```
<!-- /error-example -->

**How to fix:** name an interface after `any` or `impl`, or use the type directly if no dynamic dispatch is wanted.
A stored boxed value is `any Interface`; a parameter that accepts any implementation statically is `impl Interface`.

## E0201: `impl Interface` outside a parameter list or a return type

`impl Interface` is sugar for one hidden generic parameter with that interface as its bound, so it needs a call site
to infer the concrete type from. A local annotation, a field, a container element, a bound, or an `extern` signature has
no such parameter. A return type is accepted by the language (`spec/existentials.md`, AN4), but the compiler reports
E0201 for it until issue #926 lands.

<!-- error-example: E0201 -->
```carrot
interface Shape {
    fn area(self): f64
}

struct C {
    r: f64
}

fn main() {
    let s: impl Shape = C { r: 1.0 } //~ E0201
}
```
<!-- /error-example -->

**How to fix:** write `impl Interface` in a parameter list (`fn draw(shape: impl Shape)`) or as a return type
(`fn make(): impl Shape`). For a value that is stored in a local, a field, or a container and still needs dynamic
dispatch, use `any Interface`; otherwise name the concrete type.

## E0202: An interface that cannot be used as `any`

An interface used as `any Interface` must be object-safe, because its methods are reached through a fixed vtable:
no method may have its own type parameters, every method needs a `self` receiver, `own self` is not allowed (the
boxed value is reached through a pointer), no method may mention `Self` outside its receiver, no method may return
a view, no interface may declare an associated type (a vtable cannot answer `Self.Item` for a value whose concrete
type it does not name), and every interface it `requires` must itself be object-safe.

<!-- error-example: E0202 -->
```carrot
interface Bad {
    fn map<U>(self, value: U)
}

fn take(x: any Bad) {} //~ E0202

fn main() {}
```
<!-- /error-example -->

**How to fix:** make the interface object-safe: remove the type parameters from the method or move the operation to
a `where`-bounded generic function, give every method a `self` or `mut self` receiver, return an owned value instead
of a view, remove or move out its associated types, and make the `requires` interfaces object-safe too. When a vtable is not needed, `impl Interface` or a
generic bound dispatches statically and does not require object safety.

## E0205: The concrete type of an `impl` return cannot be found

A function declared `-> impl Interface` returns one concrete type, which the compiler finds from its body. The type
cannot be found when the body's returns depend on the function itself, as a recursive call's result does, or when
the body never returns a value. Nothing fixes the type then.

<!-- error-example: E0205 -->
```carrot
interface Shape {
    fn area(self): i32
}

struct Rect {
    w: i32
}

Rect: Shape {
    fn area(self): i32 {
        self.w
    }
}

fn rec(n: i32): impl Shape { //~ E0205
    if n == 0 {
        return Rect { w: 1 }
    }
    rec(n - 1)
}

fn main() {
    println("{rec(2).area()}")
}
```
<!-- /error-example -->

**How to fix:** return a concrete value on every path that the recursive call can reach, so the type is one the body
names directly, or make the function return a named type (`struct`), or box the value with `any Interface` when the
callers only need the interface.

## E0210: Invalid error declaration

An `error enum` variant's message template names its payload fields, and a `from` variant must be a tuple variant
with exactly one field (that field's type is the conversion's source). A placeholder that names no payload field
(an index out of range, a name that is not a field, a placeholder on a unit variant, or an expression), a `from` on
a variant with zero or several fields, or a `from` on a generic error enum is this error. The message's fill
character may not be `{`, `}`, `"`, or `\`, because the message is written back as a string literal.

<!-- error-example: E0210 -->
```carrot
error enum Bad {
    Pair(i32, i32) from "pair {0}" //~ E0210
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** give a `from` variant exactly one tuple field, use only payload field names or positions in the
message, and write no `from` on a generic error enum. `spec/errors.md` ERR1-ERR3.

## E0211: Duplicate conversion source

A type may convert from a given source type only once, whether the conversion is a `From` or a `TryFrom` block or a
`from` variant of an error enum: the blocks would collide, and `?` and `Type.from(v)` would not know which one to
call.

<!-- error-example: E0211 -->
```carrot
error enum Twice {
    First(IoError) from "first: {0}"
    Second(IoError) from "second: {0}" //~ E0211
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** keep one conversion per source type. Convert the other source types with a `From` or `TryFrom`
block for a different source, or with a hand-written `Type: From<Source>` block if they must map to a different
variant.

## E0212: Missing error conversion

`?` converts the error of a `Result` into the enclosing function's error type through a `Type: From<Source>` block,
or into the dynamic `AnyError` when the function returns `Result<...>` and the value's type is an error type (a type
implementing `Error`, which requires `Display`). An integer, a `String`, or any other non-error type cannot be
converted this way, and `.context(...)` needs an error type too.

<!-- error-example: E0212 -->
```carrot
fn load(): Result<i32, i32> {
    Result.Ok(1)
}

fn run(): Result<i32, AnyError> {
    let n = load()? //~ E0212
    Result.Ok(n)
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** give the inner function an error type (use an `error enum` or `Error`), or add a
`Type: From<Source> { fn from(value: Source): Type { ... } }` block that converts it.

## E0213: Invalid default argument

A parameter written `name: Type = expr` declares a value the call may omit. The default is checked and evaluated once
at compile time at the declaration against the parameter's type, with the same rules as `const`, and the function's
parameters and `self` are not in scope in it. A default may not depend on a type parameter, may not be declared on a
`&mut` parameter (which is the caller's place, not a value), may not appear in an interface method signature (shared by
every implementation), and may not appear in an `extern "C"` declaration. The parameters with defaults must be the
trailing ones: a default before a required parameter would make a positional call ambiguous. `spec/arguments.md`
AG1-AG3 and AG5.

<!-- error-example: E0213 -->
```carrot
fn update(total: &mut i32 = 0) { //~ E0213
    *total = *total + 1
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** write the value at the call site, declare the parameter without `&mut` if it does not need to
write back, move the parameters with defaults to the end of the list, and use only constants from the enclosing
module in the default.

## E0214: Invalid named argument

A call may write `name: value` to fill a parameter by name. The name must be one of the callee's parameters, may
be given only once, and once one argument is named every later argument must be named too. A callee without
parameter names takes no named arguments: a built-in function or method, `Some`/`Ok`/`Err`, a variant
constructor, a closure value, and an `extern` declaration. `spec/arguments.md` AG4.

<!-- error-example: E0214 -->
```carrot
fn move_to(x: i32, y: i32) {}

fn main() {
    move_to(y: 1, z: 2) //~ E0214
}
```
<!-- /error-example -->

**How to fix:** use the parameter's spelling from the declaration, remove the duplicate argument, move every
positional argument before the named ones, or pass the arguments positionally to a callee that has no parameter
names.

## E0215: Shadowed extension method

An extension method `fn Type.name(self, ...)` is visible in its module and in modules that import it by name.
When the receiver type already has a method of that name — declared by an impl block, provided by an interface
implementation, or provided by the compiler for a built-in type — the method is called at every use and the
extension is unreachable through dot syntax. The compiler warns at the extension's declaration so the dead
extension is not a surprise. The program still compiles and runs. `spec/extensions.md` EX3, EX4.

<!-- warning-example: E0215 -->
```carrot
struct Gadget { n: i32 }

Gadget {
    fn label(self): String {
        String.from("method")
    }
}

fn Gadget.label(self): String { //~ E0215
    String.from("extension")
}

fn main() {
    let g = Gadget { n: 1 }
    println(g.label())
}
```
<!-- /warning-example -->

**How to fix:** rename the extension, or delete it if the type's method now does the work. If the extension is
meant to replace the method, remove the method or call a differently named extension.

## E0216: Invalid extension method declaration

An extension method is `fn Type.name(self, ...)`: the receiver is a type path in scope and `self` is its first
parameter. This error reports a declaration without `self` first, type arguments on a segment of the receiver path
other than the type itself, a `where` predicate naming something that is not one of the extension's type
parameters. `spec/extensions.md` EX1, EX5.

<!-- error-example: E0216 -->
```carrot
fn String.bad(): String { //~ E0216
    String.from("x")
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** write `self` as the first parameter (`fn String.bad(self)`), put the type arguments on the type name
at the end of the receiver (`fn List<T>.bad(self)`, not `fn List<i32>.Inner.bad(self)`), move the `where` predicate
to an extension type parameter, or import the extension by its declared method name.

## E0220: Invalid compile-time construct

A `for` over `Type.fields` or `Type.variants` is unrolled while the program is compiled: its body is repeated once per
item, so there is no loop for `break` or `continue` to leave. Using either to leave such a loop is this error (a loop
written inside the body may use them for itself). A `static` named in a `const` initializer is this error too, because
a static is a run-time global. `spec/const-eval.md` CE5, `spec/reflection.md` RFL4, `spec/globals.md` GL1.

<!-- error-example: E0220 -->
```carrot
struct Point {
    x: i32
    y: i32
}

fn main() {
    for field in Point.fields {
        break //~ E0220
    }
}
```
<!-- /error-example -->

**How to fix:** remove the `break` or `continue`, guard the code with an `if` on `field.name` or `field.index`, or bind
the array first (`let fields = Point.fields`) to get an ordinary run-time loop.

## E0221: Value that cannot be materialized

The value of a `const` is copied into the program, so its type must be one the compiler can write down as a literal:
a scalar, `str`, `String`, or a tuple, array, struct, enum, `Option`, `Result`, or range of those. A `List`, `Map`,
`Heap`, `any` value, closure, reference, slice, C type, or iterator can be created and used inside a `const` initializer,
but not be the value of a `const`.
`spec/const-eval.md` CE3.

<!-- error-example: E0221 -->
```carrot
const EMPTY: List<i32> = List<i32>.new() //~ E0221

fn main() {}
```
<!-- /error-example -->

**How to fix:** materialize a fixed-size form instead (an array, or a `String` built from the values), or build the
collection at run time.

## E0222: Compile-time evaluation panicked

Evaluating a constant (or a compile-time condition, a `const assert`, or a `where` predicate of a call) panicked: an
explicit `panic`, `unreachable`, a failed `assert`, `unwrap` on an empty value, an index out of bounds, a division by
zero, or an integer overflow in a debug build. The message is the panic message, with a note at the operation that
panicked. `spec/const-eval.md` CE7.

<!-- error-example: E0222 -->
```carrot
fn pick(i: usize): i32 {
    let xs = [1, 2, 3]
    xs[i]
}

const BAD: i32 = pick(5) //~ E0222

fn main() {}
```
<!-- /error-example -->

**How to fix:** correct the computation, or check the condition the panic reports before the operation runs.

## E0224: Impure operation at compile time

Compile-time evaluation is pure: it cannot print, read or write files, read the process arguments, end the process,
run a command, call a C function, or use C pointers and C strings. The check is dynamic, so a function that could do
one of these may still run at compile time when the path it takes does not. The same code reports an internal error
of the compile-time interpreter. `spec/const-eval.md` CE6.

<!-- error-example: E0224 -->
```carrot
fn noisy(): i32 {
    println("hello")
    7
}

const N: i32 = noisy() //~ E0224

fn main() {}
```
<!-- /error-example -->

**How to fix:** keep the input and output at run time and pass the computed values in, or split the pure part of
the computation into a function the constant can call.

## E0225: Compile-time budget exceeded

A compile-time evaluation ran for more steps than its budget (10,000,000 by default), or nested more than 512 calls.
The usual cause is a loop or a recursion that does not end. `spec/const-eval.md` CE8.

<!-- error-example: E0225 -->
```carrot
fn spin(): i32 {
    let mut i = 0
    loop {
        i = (i + 1) % 10
    }
}

const STUCK: i32 = spin() //~ E0225

fn main() {}
```
<!-- /error-example -->

**How to fix:** make the computation end. If it is meant to be long, raise the budget with
`carrot build --const-steps <n>`.

## E0226: Compile-time assertion failed

A `const assert(cond)` or `const assert(cond, "message")` found its condition false while compiling. A module-level
assertion is evaluated with the constants; one in a generic body is evaluated once for each instance, and the message
names the instance. `spec/const-eval.md` CE13.

<!-- error-example: E0226 -->
```carrot
struct Header {
    magic: u32
    length: u64
}

const assert(Header.size == 12, "a header is twelve bytes") //~ E0226

fn main() {}
```
<!-- /error-example -->

**How to fix:** change the code so the condition holds (here, the layout of `Header`), or correct the assertion if
the assumption it states is out of date.

## E0230: Invalid reflection

`Type.fields` lists the fields of a struct or the elements of a tuple, and `Type.variants` the variants of an enum;
any other type (a number, `bool`, `str`, an array) has neither. A struct has no variants and an enum no fields, so a
derive written for both kinds can ask for either one and get an empty array. An array has `Type.len` and
`Type.Element` instead, and `len` on a type that is not an array is this error too. `spec/reflection.md` RFL2.

<!-- error-example: E0230 -->
```carrot
fn main() {
    let fields = i32.fields //~ E0230
}
```
<!-- /error-example -->

**How to fix:** ask for the members of a struct or an enum, or do not reflect on a type that has none.

## E0231: Name reserved for reflection

Every type has the compile-time members `name`, `size`, `align`, `fields`, `variants`, `kind`, `path`, `params`, and
`len`. A function with no
`self` called one of those names, or an enum variant called one of them, would be ambiguous with the member, so it
is an error. A method with `self` is called on a value and is not affected. `spec/reflection.md` RFL3.

<!-- error-example: E0231 -->
```carrot
enum Mode {
    name //~ E0231
    Fast
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** give the variant or the function another name.

## E0232: Invalid computed field access

`x.{name}` reads the field whose name is the compile-time string in the braces: a string literal, the `name` of
the loop variable of a `for` over `Type.fields`, or a `str` const parameter. A name that is only known while the
program runs cannot choose a field, and the type must have a field of that name. The same holds for the variant
named in a pattern `Type.{name}(p)` or a literal `Type.{name} { ... }`, and for the field named by a struct literal's
`for f in Type.fields { .{f.name}: value }`, whose list must be `Type.fields` or a variant's `fields`. In the same
way, `f.Type` names a type only for the variable of an unrolled loop, which stands for one known field while
compiling; a `FieldInfo` of the running program has no type to name. `spec/reflection.md` RFL4, RFL5, RFL13, RFL14.

<!-- error-example: E0232 -->
```carrot
struct Point {
    x: i32
}

fn main() {
    let p = Point { x: 1 }
    let name = "x"
    println("{}", p.{name}) //~ E0232
}
```
<!-- /error-example -->

**How to fix:** write the name as a string literal, or loop over `Type.fields` with `for` and use
`field.name`.

## E0234: Interface cannot be derived

The interfaces after a struct's or enum's name (`struct Point: Copy, Eq { ... }`) are implemented by the declaration
itself: a built-in derive, or an interface whose methods all have default bodies. An interface
with a method that has no default, such as `Drop`, `From`, or `Display`, needs that method written, so the
declaration cannot implement it. `spec/derives.md`.

<!-- error-example: E0234 -->
```carrot
struct Handle: Drop { //~ E0234
    id: i32
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** remove the interface from the list and write an impl block with the method,
`Handle: Drop { fn drop(&mut self) { ... } }`.

## E0235: Invalid annotation declaration

An `annotation` declaration has an invalid target in its `on` list (the valid targets are `struct`, `enum`, `field`,
`variant`, `fn`, and `interface`), names something that is not an annotation in scope (or itself) in `requires` or
`conflicts`, forms a cycle of `requires`, or declares a field whose type is not an integer, float, `bool`, `char`, `str`,
an enum without payloads, or an array or `Option` of those. `spec/reflection.md`.

<!-- error-example: E0235 -->
```carrot
annotation Bad on field {
    data: String //~ E0235
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** use only allowed annotation targets, non-cyclic annotation names in `requires`/`conflicts`, and plain
compile-time field types such as `str`, integers, `bool`, `char`, floats, payloadless enums, arrays, or `Option`.

## E0236: Invalid annotation

An annotation written as `#[Name(...)]` is not an annotation in scope (or names an ordinary struct or enum), is written
on a declaration kind excluded by its `on` list, or is repeated on the same declaration; or a reflection query
`has<A>()` / `get<A>()` names something that is not an annotation. `spec/reflection.md`.

<!-- error-example: E0236 -->
```carrot
annotation FieldOnly on field

#[FieldOnly] //~ E0236
struct Item {
    x: i32
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** import or declare the annotation, write it only on a target its `on` list allows, and write each
annotation at most once per declaration.

## E0237: Annotation rule violated

An annotation's `requires` or `conflicts` rule is not satisfied on a declaration: either a required annotation is missing,
or two annotations that conflict are written together. `spec/reflection.md`.

<!-- error-example: E0237 -->
```carrot
annotation Base on field
annotation Extra on field requires Base

struct Item {
    #[Extra] x: i32 //~ E0237
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** add the annotations listed in `requires`, or remove one of the conflicting annotations.

## E0240: `embed` could not read its file

`embed("path")` reads a file while compiling. The file is missing or cannot be read, or, for `str`, it is not valid
UTF-8 text. The path is relative to the source file that writes the call. `spec/const-eval.md` CE12.

<!-- error-example: E0240 -->
```carrot
fn main() {
    let text = embed("no_such_file.txt") //~ E0240
    println(text)
}
```
<!-- /error-example -->

**How to fix:** correct the path, or embed a binary file as bytes with an expected type of `[u8]` or `[u8; N]`.

## E0241: Invalid `embed`

The path of `embed` must be a string literal, so that the file is known while compiling, and it must be relative and
stay inside the directory of the source file (no `..`). When the expected type is `[u8; N]`, `N` must be the length
of the file. An expected type of `[u8]` needs no length. `spec/const-eval.md` CE12.

<!-- error-example: E0241 -->
```carrot
fn main() {
    let name = "data.txt"
    let text = embed(name) //~ E0241
    println(text)
}
```
<!-- /error-example -->

**How to fix:** write the path as a string literal inside the source directory, and give `[u8; N]` the file's
length, or use `[u8]` to take the bytes without writing a length.

## E0250: Invalid const generic parameter or argument

A const parameter (`const N: usize`) takes a value of its own type, which is an integer type, `bool`, `char`, or
`str`; a type parameter takes a type. Giving a type where a value is expected, a value where a type is expected, a
value that does not fit the parameter's type, a local variable as the value, or declaring a const parameter of another
type are all errors. So is a `where` predicate on a function with no const parameters or on a method.
`spec/const-generics.md` CG2, CG3, CG10, CG11.

<!-- error-example: E0250 -->
```carrot
struct Grid<const W: usize> {
    cells: [i32; W]
}

fn main() {
    let g: Grid<i32> = Grid { cells: [0; 4] } //~ E0250
}
```
<!-- /error-example -->

**How to fix:** write a number (or a constant, or `{ expression }`) for a const parameter, and a type for a type
parameter.

## E0251: Const expression that cannot be evaluated

An array length or a const argument is computed while compiling. It can use numbers, const parameters, constants,
and `+ - * / % << >> & | ^`; a name that is none of those, an overflow, a division by zero, or an array length
outside 0 to 4294967295 cannot be computed. `spec/const-generics.md` CG4.

<!-- error-example: E0251 -->
```carrot
fn takes(values: [i32; 1 / 0]) {} //~ E0251

fn main() {}
```
<!-- /error-example -->

**How to fix:** use only numbers and constants, and keep the value in range.

## E0252: Const argument that cannot be inferred

A call to a generic function infers its const arguments from the argument types (`[T; N]` gives `N`) or from the
expected type. When nothing determines one, the call cannot be compiled. `spec/const-generics.md` CG6.

<!-- error-example: E0252 -->
```carrot
fn make<const N: usize>(): usize { N }

fn main() {
    let n = make() //~ E0252
    println("{}", n)
}
```
<!-- /error-example -->

**How to fix:** pass an argument or write a type annotation that fixes the value, for example an array of the
wanted length.

## E0253: `where` predicate is false

A generic function's `where` clause can test its const parameters with a `bool` expression, such as
`where valid_route(PATH)`. Each call that makes an instance evaluates the predicate at compile time for that call's
arguments, and this call's arguments make it `false`. The error is at the call, with a note at the predicate. A
predicate that panics is E0222 instead, with the panic's message. `spec/const-generics.md` CG11.

<!-- error-example: E0253 -->
```carrot
fn valid_route(path: str): bool { path.starts_with("/") }

fn route<const PATH: str>(): str where valid_route(PATH) { PATH }

fn main() {
    let r = route<"users">() //~ E0253
    println("{}", r)
}
```
<!-- /error-example -->

**How to fix:** pass arguments the predicate accepts (here a path that starts with `/`), or read the predicate's
function to see what it checks.

## E0260: Invalid build configuration

A package with a `build.ct` is a dependency of the entry package, but the entry package's manifest does not grant
it. Running a dependency's script is arbitrary code execution, so the entry package must name every dependency
script it trusts in `[build] allow`; an entry that names no dependency in the build is rejected too.
`spec/build-scripts.md` BS2.

<!-- error-example: E0260 target=app -->
```carrot
// --- app/carrot.toml ---
[package]
name = "app"

[dependencies]
lib = { path = "../lib" }

// --- app/src/main.ct ---
use lib.VALUE //~ E0260

fn main() {
    println("{}", VALUE)
}

// --- lib/carrot.toml ---
[package]
name = "lib"

// --- lib/build.ct ---
fn main() {
    let args = env.args()
    let out = args[2]
    match write_file("{out}/src/generated.ct", "const VALUE: i32 = 1\n") {
        Result.Ok(_) => {}
        Result.Err(_) => panic("cannot write the generated module"),
    }
}

// --- lib/src/lib.ct ---
use generated.VALUE
```
<!-- /error-example -->

**How to fix:** add the dependency's package name to the entry package's manifest, under `[build]`:
`allow = ["lib"]`. Grant only the scripts you are willing to run; the line is the whole permission.

## E0261: Build script failed

`build.ct` did not compile, could not be started, ended with a non-zero status, or declared an input that does not
exist. The script's working directory is its package, so a relative path in the script resolves there. The script's
own diagnostics come first, and E0261 names the package at the entry source. `spec/build-scripts.md` BS3 and BS5.

<!-- error-example: E0261 target=. -->
```carrot
// --- carrot.toml ---
[package]
name = "app"

// --- build.ct ---
fn main() {
    process.exit(3)
}

// --- src/main.ct ---
fn main() {} //~ E0261
```
<!-- /error-example -->

**How to fix:** make the script compile and finish successfully. A script that discovers an unusable environment
should print why and exit non-zero, which reports this error with its output above it.

## E0262: Invalid generated modules

A build script's generated files are modules of the package under `<out>/src/`. A generated path that is not a
Carrot identifier, or a module whose path repeats one of the package's source modules, cannot be loaded. Replacing a
source module with generated code is not allowed; a script only adds module names. `spec/build-scripts.md` BS4.

<!-- error-example: E0262 target=. -->
```carrot
// --- carrot.toml ---
[package]
name = "app"

// --- build.ct ---
fn main() {
    let args = env.args()
    let out = args[2]
    match write_file("{out}/src/main.ct", "fn main() {{}}\n") {
        Result.Ok(_) => {}
        Result.Err(_) => panic("cannot write the generated module"),
    }
}

// --- src/main.ct ---
fn main() {} //~ E0262
```
<!-- /error-example -->

**How to fix:** give the generated module a name the package does not already use, for example
`<out>/src/generated.ct`, and import it with that name.

## E0263: A declaration that cannot be exported to a C header

`carrot bindgen --export` writes a C header for the `extern "C" fn`s of a package, the `repr(C)` structs they reach,
and the constants those modules declare. Some declarations have no C form: a name C reserves (`int`, `double`) or
one that is not a C identifier, two declarations that would share a C name, a generic struct, a struct held by value
that is not `repr(C)`, or a field whose name C cannot declare. Every offending declaration is reported, and no header
is written. `spec/bindgen.md` BG10 and BG11.

<!-- error-example: E0263 target=. mode=export -->
```carrot
// --- carrot.toml ---
[package]
name = "app"

// --- src/main.ct ---
struct Loose {
    a: i32
}

struct Holder repr(C) {
    loose: Loose
}

extern "C" fn holder_value(h: CPtr<Holder>): i32 { //~ E0263
    0
}

extern "C" fn int(x: i32): i32 { //~ E0263
    x
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** rename the declaration to a C identifier C does not reserve (and keep C names unique across the
package), use a concrete struct instead of a generic one, mark a struct that C holds by value `repr(C)`, and rename
any field that is not a C identifier.

## E0264: Rust interop failed

A package binds a Rust crate through `[rust.crates]`: the driver reads the crate's API from rustdoc JSON, generates a
C-ABI shim and its Carrot module, builds the shim with the Rust toolchain the manifest pins, and links it. The step
stops with this error when the `[rust]` table is invalid (no `toolchain`, or one that is not an exact version), a
crate path holds no `Cargo.toml`, the installed toolchain is not the pinned one, `cargo` or rustdoc fails on the
crate, or the shim does not build. A shim also fails to build when the size, alignment, or field offset of an
exposed `repr(C)` type differs from the one the Carrot module declares, so a layout mismatch is an error and never
undefined behavior. The message names the crate and carries the tool's output. `spec/rust-interop.md` RI5-RI9.

<!-- error-example: E0264 target=. -->
```carrot
// --- carrot.toml ---
[package]
name = "app"

[rust]
toolchain = "1.100.0"

[rust.crates]
nowhere = { path = "no_such_crate" }

// --- src/main.ct ---
fn main() {} //~ E0264
```
<!-- /error-example -->

**How to fix:** point the crate's `path` at a directory with a `Cargo.toml`, pin an exact toolchain such as
`toolchain = "1.100.0"` and install it with `rustup toolchain install`, and fix the crate so `cargo doc` and
`cargo build` succeed. A layout failure means the crate changed a `repr(C)` type: rebuild so the module is generated
again.

## E0265: Invalid library configuration

A package's `[lib]` table says what its build writes (`spec/library.md`). The step stops with this error when the table
has a key other than `kind` and `c-header`, a `kind` that is not `source`, `static`, or `shared` (or is not a string),
a `c-header` that is not a relative path or that a `source` library has, or a static or shared library with a
`src/main.ct`, since a library has no entry point. The message names the manifest line.

<!-- error-example: E0265 target=. -->
```carrot
// --- carrot.toml ---
[package]
name = "greet"

[lib]
kind = "static"

// --- src/main.ct ---
fn main() {} //~ E0265
```
<!-- /error-example -->

**How to fix:** delete `src/main.ct` from a library, or give the package no `[lib]` table (or `kind = "source"`) if it is
a program. Use `kind = "static"` or `"shared"` with a `c-header` that is a relative path, such as `include/greet.h`.

## E0270: Not an allocator

The last type argument of `List<T, A>`, `Map<K, V, A>`, and `Heap<T, A>` is the allocator the container
allocates through, and the value passed to `new_in` is stored as that allocator. Both must implement the
`Allocator` interface from `std.alloc`; a type that does not, such as `i32`, cannot supply or store memory.
`spec/allocators.md` AL2-AL4.

<!-- error-example: E0270 -->
```carrot
fn takes(xs: List<i32, i32>) {} //~ E0270

fn main() {}
```
<!-- /error-example -->

**How to fix:** use `Global` (the default, written by leaving the argument out) or `Arena`, or implement
`Allocator` for your type with an `impl` block that provides `allocate`, `reallocate`, and `deallocate`.

## E0271: Invalid default type parameter

A struct's or enum's type parameter may end with a default (`struct Buffer<A: Allocator = Global>`), which a use
may omit. The defaulted parameters must be the trailing ones, because a use fills the trailing arguments; a
const parameter takes a value rather than a type; and a function's, an interface's, and a type alias's type
parameters take no default at all. Each of those is this error. `spec/allocators.md` AL5.

<!-- error-example: E0271 -->
```carrot
struct Bad<A = i32, B> { //~ E0271
    a: A
    b: B
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** move every parameter with a default to the end of the list (`struct Pair<A, B = i32>`), and
declare defaults only on a struct or enum. A function's type arguments are inferred at each call, an impl writes
an interface's arguments, and an alias is expanded where it is used.

## E0272: Missing allocator

A container stores its allocator value when its allocator type is not `Global` (`List<i32, Arena>`,
`Heap<i32, Arena>`). The `new` constructor has no allocator value to store, so it exists only for the default
allocator; calling it for such a container is this error, and so is `from_iter` or `from`, which build a `List` or a
`Map` with the default allocator (`List<i32, Arena>.from_iter(it)`). `spec/allocators.md` AL4,
`spec/iterators.md` IT22.

<!-- error-example: E0272 -->
```carrot
fn main() {
    let xs: List<i32, Arena> = List<i32, Arena>.new() //~ E0272
}
```
<!-- /error-example -->

**How to fix:** construct the container with the `new_in` form and pass the allocator:
`List.new_in(arena)`, `Map.new_in(arena)`, or `Heap.new_in(arena, value)`. `new()` remains the constructor for
`List<T>`, `Map<K, V>`, and `Heap.new(value)`, which use `Global`. To fill such a container from an iterator, make it with
`new_in` and call `extend_iter`.

## E0280: Not `Send` or not `Sync`

A value crosses to another task or thread only when it is `Send`, and several tasks use one value at the same time
only when it is `Sync`. The compiler works both out from a type's parts: a record is `Send` when each field is, a raw
`CPtr<T>` is never either, and a `Shared<T>` is `Send` when `T` is both. A task or thread that moves a value which is
not `Send`, a scoped task that borrows one which is not `Sync`, a `Channel<T>` of a type that is not `Send`, and a call
whose type argument misses a `Send` or `Sync` bound are each this error. The message follows the chain of types down to
the field that decides it. `spec/shared.md` SH4-SH6.

<!-- error-example: E0280 -->
```carrot
struct Cursor {
    ptr: CPtr<u8>
}

fn main() {
    let c = Cursor { ptr: unsafe { CPtr.null() } }
    let t = task.spawn(|| unsafe { c.ptr.is_null() }) //~ E0280
}
```
<!-- /error-example -->

**How to fix:** keep the value on one task, or send plain data instead of the pointer. When the type really is safe
to move or share (it only reads what the pointer holds, say), say so with an `unsafe` impl block: `unsafe Cursor: Send { }`.
A generic function that passes its parameter to a task asks for it with a bound: `fn run<T: Send>(value: T)`.

## E0281: Invalid `Send` or `Sync` implementation

`Send` and `Sync` are promises the compiler cannot check, so an implementation of either is written `unsafe` and
has an empty body. An implementation that is not marked `unsafe`, an `unsafe` implementation of any other interface,
and one with methods in its body are this error. `spec/shared.md` SH5.

<!-- error-example: E0281 -->
```carrot
struct Handle {
    cell: CPtr<i32>
}

Handle: Send { } //~ E0281

fn main() {}
```
<!-- /error-example -->

**How to fix:** write `unsafe Handle: Send { }` when the promise holds, or remove the implementation and let the
compiler derive the interface from the fields.

## E0290: Invalid `blocking` marker

`blocking` marks an `extern "C"` function declaration as one that may block its thread, so a call to it runs on the
helper pool and parks the calling task (`spec/io.md`, IO4). The marker is allowed only there, only on a declaration
whose parameters are fixed, and every declaration of one C symbol must agree about it.

<!-- error-example: E0290 -->
```carrot
blocking fn slow(): i32 { 0 } //~ E0290

fn main() {}
```
<!-- /error-example -->

**How to fix:** write a helper with an ordinary body when the call does not block, or declare the C function inside
an `extern "C" { ... }` block and mark the declaration there. A variadic declaration cannot be `blocking`, because
the thunk marshals a fixed argument list, and every declaration of one C symbol must agree about the marker.

## E0291: Invalid serialization derive annotation

A `Serialize` or `Deserialize` derive reads the serialization annotations from `std.serialize` (`spec/serialization.md`,
SER17). E0291 is reported when an annotation has an unknown `rename_all` / `rename_all_fields` case convention, produces
duplicate serialized or deserialized field or variant names, applies `#[transparent]` to a struct that does not have
exactly one non-skipped field, combines conflicting enum representations (`#[tag]` with `#[untagged]`, or `#[content]`
without `#[tag]`), misuses `#[other]`, or gives an empty function or type path.

<!-- error-example: E0291 -->
```carrot
use std.serialize.{Serialize, Deserialize, rename_all}

#[rename_all("not_a_case")] //~ E0291
struct Bad: Serialize, Deserialize {
    value: i32
}

fn main() {}
```
<!-- /error-example -->

**How to fix:** use one of the eight supported case conventions (`lowercase`, `UPPERCASE`, `PascalCase`, `camelCase`,
`snake_case`, `SCREAMING_SNAKE_CASE`, `kebab-case`, `SCREAMING-KEBAB-CASE`), ensure every field or variant has a unique
serialized and deserialized name, and check that representation annotations match the declaration shape.

## E0300: Misplaced shebang line

A `#!` line makes a `.ct` file a script: the first line `#!/usr/bin/env carrot run` tells the operating system which
program runs the file, and the compiler skips it (`spec/scripts.md`, SC2). The line is recognized only as the
file's very first line, byte zero, so a file that starts with anything else and later holds `#!` is E0300.

<!-- error-example: E0300 -->
```carrot
//! A helper with a stray shebang.
#!/usr/bin/env carrot run //~ E0300
fn main() {}
```
<!-- /error-example -->

**How to fix:** move the `#!` line to the very top of the file, or delete it. Carrot has no other use for `#`, so
the line is never a comment: a shebang below the first line is almost always a paste that landed one line too low.

## E0301: Deprecated form

A warning. The package's edition still accepts the form, but the next edition removes it (`spec/fix.md`, FX11). A
package names its edition in `carrot.toml` (`[package] edition = "2024"`; a package that names none, and a one-file
target, is edition 2027). The warning carries a machine-applicable fix that writes the form every edition accepts,
with the same behavior. Edition 2024 deprecates `unimplemented()`; edition 2026 removes it, and a call there is
E0002 with the same fix. Edition 2026 deprecates the parameter forms edition 2027 replaces with reference parameters
(`own`, `mut` parameters and receivers, the `mut` argument marker, and a bare parameter or receiver that edition 2027
makes owned); edition 2027 removes them (`spec/reference-parameters.md`), and `carrot fix --migrate` rewrites a package.

<!-- warning-example: E0301 target=. -->
```carrot
// --- carrot.toml ---
[package]
name = "app"
edition = "2024"

// --- src/main.ct ---
fn later(): i32 {
    unimplemented() //~ E0301
}

fn main() {
    println("not called")
}
```
<!-- /warning-example -->

**How to fix:** `carrot fix` applies the fix (`unimplemented()` becomes `panic("not implemented")`), and
`carrot fix --migrate` applies it and moves the package to the next edition, after checking that the package compiles
there. Write `todo()` instead when the function is still to be written.

## E0302: `static` in a function body

A `static` is a module item: it is declared at module scope, where its value is stored once before `main` runs and
lives for the whole program (`spec/globals.md`, GL1). A `static` or `static mut` declaration in a function body is
this error, and it is reported at the `static` keyword. The rest of the declaration is read as a `let`, so the body is
still checked.

<!-- error-example: E0302 -->
```carrot
fn main() {
    static LIMIT: i32 = 3 //~ E0302
    println(LIMIT.to_string())
}
```
<!-- /error-example -->

**How to fix:** move the declaration to module scope. A value that is computed inside one function is a `let` binding
there.

## E0303: `static` of a type that is not plain data

A `static` is never dropped (`spec/globals.md`, GL5), so its type must own no memory and have no destructor. The plain
types are the scalars, `bool`, `char`, `str`, and tuples, arrays, `Option`, `Result`, ranges, and structs and enums
whose fields are plain. A `String`, a `List`, a `Map`, a `Heap`, a `Shared`, an `Arena`, a closure, an `any`, or a type
with a `Drop` implementation is E0303, at the type.

<!-- error-example: E0303 -->
```carrot
static NAME: String = String.from("carrot") //~ E0303

fn main() {
    println(NAME)
}
```
<!-- /error-example -->

**How to fix:** write `const` when the value is known at compile time, which copies it into each use and accepts a
`String` (`spec/const-eval.md`, CE3). A value that a function owns and changes belongs in a `let` or a `mut` parameter.

## E0304: borrow of a `static mut`

A `static mut` may be read and written only in `unsafe` code (E0161), and its value may not be borrowed: no reference
can alias it, so a read or a write never conflicts with another (`spec/globals.md`, GL4). A borrow of it, `&NAME`,
`&mut NAME`, or a method call that takes `self` by reference, is E0304 at the borrow.

<!-- error-example: E0304 -->
```carrot
static mut COUNT: i32 = 0

fn main() {
    unsafe {
        let shared = &COUNT //~ E0304
        println((*shared).to_string())
    }
}
```
<!-- /error-example -->

**How to fix:** read the value into a local with a copy, `let count = COUNT`, and borrow the local. An immutable
`static` may be borrowed freely, since it is never written (`spec/globals.md`, GL3).

## E0305: a bare `Some`, `None`, `Ok`, or `Err`

`Option` and `Result` are ordinary enums, so their variants are written like any variant's: with the enum's name, as in
`Option.Some(x)`, `Option.None`, `Result.Ok(v)`, and `Result.Err(e)`, or with a leading dot where the type is known,
as in `.Some(x)` (`spec/target-typing.md`, TT14). The names `Some`, `None`, `Ok`, and `Err` alone are not names, in an
expression or in a pattern (TT15).

<!-- error-example: E0305 -->
```carrot
fn first(xs: [i32; 2]): Option<i32> {
    if xs.len() == 0 {
        return None //~ E0305
    }
    return Some(xs[0]) //~ E0305
}

fn main() {
    println("{first([1, 2]):?}")
}
```
<!-- /error-example -->

**How to fix:** write the enum's name, `Option.None` and `Option.Some(xs[0])`, or `.None` and `.Some(xs[0])` where the
return type, the annotation, or the parameter gives the type. `carrot fix` applies the first spelling.

## E0306: discarded assertion `Result`

Inside a `test` block or a `Result`-returning helper that can propagate `AssertError`, `assert`, `assert_eq`, and
`assert_ne` return `Result<(), AssertError>` (`spec/errors.md`, ERR9). If that `Result` is discarded in a statement,
an `if` without `else`, or a loop body, a failing assertion would never fail the test. Calling such a test assertion
(or a helper returning `Result<(), AssertError>`) without using its value is E0306.

<!-- error-example: E0306 mode=test -->
```carrot
fn main() {}

test "mid body" {
    assert(1 == 2) //~ E0306
    println("reached")
}
```
<!-- /error-example -->

**How to fix:** add `?` to propagate the failure to the test runner (`assert(1 == 2)?`), handle it with `match` or
`.unwrap()`, or bind `let _ = assert(...)` to ignore the result explicitly. `carrot fix` adds `?` automatically when
the enclosing body can propagate `AssertError`.

## E0310: native concurrency on WebAssembly

The WASI target runs on one thread without Carrot's native scheduler. Native tasks, threads, channels, parallel
iteration, and operations that need the scheduler's waits are not available (WA6).

<!-- error-example: E0310 mode=wasm-wasi -->
```carrot
use std.thread

fn main() {
    let _ = thread.spawn(|| 42) //~ E0310
}
```
<!-- /error-example -->

**How to fix:** use a sequential implementation on this target, or put the native operation in a
compile-time branch that is not selected on WebAssembly.

## E0311: socket networking on WebAssembly

Carrot's WASI Preview 1 target does not provide the native socket or name lookup APIs used by `std.net` (WA6).

<!-- error-example: E0311 mode=wasm-wasi -->
```carrot
use std.net

fn main() {
    let _ = net.lookup_host("example.invalid", 80) //~ E0311
}
```
<!-- /error-example -->

**How to fix:** do networking in the host and pass the program data through its supported inputs, or
keep the networking code in a native-target branch.

## E0312: child processes and pipes on WebAssembly

The WASI target can exit the current program but cannot launch a shell, spawn a child process, or use its pipes (WA6).

<!-- error-example: E0312 mode=wasm-wasi -->
```carrot
use std.process

fn main() {
    let _ = process.run("echo hello") //~ E0312
}
```
<!-- /error-example -->

**How to fix:** call the operation as an ordinary library function instead of spawning a child, or move
process management into the host.

## E0313: native services on WebAssembly

The WASI target does not load native dynamic libraries, control a native terminal, or map files into memory (WA6).

<!-- error-example: E0313 mode=wasm-wasi -->
```carrot
use std.dylib.Library

fn main() {
    let _ = Library.open("libdemo.so") //~ E0313
}
```
<!-- /error-example -->

**How to fix:** use ordinary WASI file reads where appropriate, or move the native operation into the host.

## E0314: native C interop on WebAssembly

A native C ABI declaration or call, or a request to link a native library, cannot be used with the WASI target.
The compiler's own WASI runtime uses its WASI libc, not native libraries from the host (WA6).

<!-- error-example: E0314 mode=wasm-wasi -->
```carrot
extern "C" { fn example_native(): i32 } //~ E0314

fn main() {}
```
<!-- /error-example -->

**How to fix:** replace the native binding with Carrot code or use a package selected only for a native target.

## E0315: synchronous OS services on browser WebAssembly

A browser module cannot open OS files, read or modify the environment or
working directory, read standard input, or put the browser thread to sleep
(WB6). It can receive data from JavaScript and use a host timer asynchronously.
WASI is a different target and can use those services when its runner grants
the relevant capabilities.

<!-- error-example: E0315 mode=wasm-browser -->
```carrot
use std.fs

fn main() {
    let _ = fs.read("settings.txt") //~ E0315
}
```
<!-- /error-example -->

**How to fix:** have the JavaScript host pass bytes, settings, or an
asynchronous timer result through the browser bridge.
