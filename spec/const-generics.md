# Const generics

Milestone 21 adds const generics: values that a generic declaration takes next to its types, and array lengths
computed from them. This page is the exact behavior; the tests are `tests/m21_reflect/` (`const_*`). Rule IDs are
CG1-CG11.

```
struct Matrix<T, const R: usize, const C: usize> {
    data: [T; R * C]
}
```

## CG1. Const parameters

`const NAME: Type` in a generic parameter list declares a const parameter, on a struct, an enum, a function, and an
impl block (through the type's own parameters). The type is an integer type, `bool`, `char`, or `str` (CG10); any
other type is E0250. A const parameter has no bounds; a function can test its const parameters with a `where`
predicate instead (CG11). Its name lives in the same namespace as the type parameters of the
declaration, so repeating a name is E0007.

## CG2. Const arguments

An argument for a const parameter is one of:

- an integer, `true`/`false`, or character literal, with an optional leading `-`: `Matrix<f64, 2, 3>`,
- a string literal, for a `str` parameter (CG10): `route<"/users">()`,
- a const parameter or constant in scope: `Matrix<T, R, C>`, `Buffer<SIZE>`, `route<HOME>()`,
- an expression in braces: `Matrix<T, { R + 1 }, C>`.

A type where a value is expected, or a value where a type is expected, is E0250, and so is a value that does not fit
the parameter's type (`Grid<-1>` for a `usize`, a string for an integer, a number for a `str`). A local variable is
not a const argument, even when it holds a literal: `route<name>()` is E0250. The wrong number of arguments is E0003, as for type arguments.

Two instances are the same type exactly when every argument is equal: `Matrix<i32, 2, 3>` and `Matrix<i32, 3, 2>`
are different types, and `Matrix<i32, 2, 3>` is the type of every `Matrix` made for those numbers.

## CG3. Const expressions

Array lengths and `{ ... }` arguments are const expressions: integer, `bool`, and `char` literals, const
parameters, constants (`const SIZE: usize = 4`, including constants built from constants), built-in integer sizes such as
`usize.size()`, unary `-`, and the binary
operators `+ - * / % << >> & | ^`. They are computed by the compiler, in 128-bit arithmetic, before type checking
continues. A name that is none of those, an ordinary function call, an overflow, a division by zero, or an out-of-range
shift is E0251. Built-in integer sizes follow the compilation target, so `[u8; usize.size()]` has four elements on
wasm32 and eight on the native 64-bit targets.
A constant that refers to itself is E0251 as well. A string is a const expression only on its own (a string literal,
a `str` constant, or a `str` const parameter): an operator applied to one is E0251. The predicates of CG11 are not
const expressions in this sense; they run on the const evaluator (`const-eval.md`).

## CG4. Array lengths

`[T; len]` and `[value; len]` take a const expression. A length is from 0 to 4294967295; anything else is E0251.
This replaces the integer-literal-only rule of stage 0.

## CG5. Using a const parameter as a value

Inside the declaration, the name of a const parameter is an expression with the parameter's type, so
`fn rows(self): usize { R }` returns the number. The value is known per instance: the function body is checked once
symbolically, where the parameter stands for an unknown number, and once for each instance, where it is the number.
The symbolic check treats an array length that mentions a parameter (`R * C`) as the written expression: two lengths
are the same type there only when they are written the same way, so `[T; R * C]` does not match `[T; C * R]`.
Rewrite the code or give the type a name.

## CG6. Inference

A call to a generic function infers a const parameter the way it infers a type parameter: from an array argument
(`fn sum<const N: usize>(a: [i32; N])` called with `[1, 2, 3]` gives `N = 3`), from the arguments of a generic type
(`m: Matrix<T, R, C>`), or from the expected type. A const parameter that nothing determines is E0252. A const
argument can also be written in a call's explicit list, like a type argument: `len_of<3>([1, 2, 3])`
(`arguments.md`, TA1; `tests/m07_generics/unit/src/explicit_type_args.ct`). A struct literal takes its arguments from its
annotation.

Inside a generic caller the argument's length may itself be symbolic. A parameter
`[T; N]` can infer `N` from an argument of type `[T; M]` or `[T; R * C]`:
the caller's expression is preserved until instantiation. This does not solve
equations for a computed parameter length such as `[T; N + 1]` (CG5, CG8).

A `str` const parameter is never inferred from a value argument: `route("/users")` does not give `PATH = "/users"`.
That would make a string literal in a parameter position a compile-time value, which is the `comptime` parameter that
decision 26 (`tests/README.md`) leaves out. The argument is written in the explicit list: `route<"/users">()`.

## CG7. Derives

A derive on a type with a const parameter skips it: `Clone, Debug, Eq` on `Tagged<T, const N: usize>`
requires `T: Clone`, `T: Debug`, and `T: Eq`, and nothing for `N`. A user derive (`spec/reflection.md` RFL9) does the
same.

## CG8. What does not exist yet

Const parameters on interfaces, default values for const parameters, a function call in a const expression (a
call of a function is not an array length; only a `where` predicate calls functions, CG11), predicates on a type's or
a method's const parameters (CG11 covers generic free functions), and unifying two different spellings of the same
length (CG5) are not part of this milestone. An `impl` for one
specific const value is part of it: `Grid<3> { ... }` covers the instances whose argument is 3, as `Stack<i32>`
does for a type (`impls.md`, IM1-IM2; `tests/m21_reflect/const_impl_specific.ct`).

## CG9. Errors

| Code | Meaning |
| --- | --- |
| E0250 | A const parameter of a type that is not an integer, `bool`, `char`, or `str`; a type given where a value is expected or the reverse; a value that does not fit; a local variable as a const argument; a `where` predicate on a function with no const parameters or on a method |
| E0251 | A const expression that cannot be computed: an unknown name, overflow, a division by zero, a length out of range, a constant that depends on itself, an operator on a string |
| E0252 | A const argument of a call that nothing determines |
| E0253 | A `where` predicate that is false for a call's arguments (CG11) |
| E0222 | A `where` predicate that panics for a call's arguments (CG11, `const-eval.md` CE7); E0225 when it exceeds the step budget (CE8) |
| E0003 | The wrong number of arguments, two different types (as always), or a `where` predicate that is not a `bool` |

## CG10. `str` const parameters

`const NAME: str` declares a parameter whose argument is a string known while compiling: a string literal, a `const`
of type `str`, or another `str` const parameter. In the body the name is a `str` value, as an integer parameter is a
number (CG5), so `format("{} -> {}", PATH, handler)` and `PATH.len()` work. The string is part of the instance: two
instances are the same exactly when their strings are equal, so `Tag<"b">` from a literal and `Tag<B>` from a
`const B: str = "b"` are one type, and `Tag<"b">` and `Tag<"i">` are two. A type shows its string quoted:
`Tag<"b">`. A string interpolation (`"{x}"`) is not a const argument: `route<"{x}">()` does not read as an argument
list, so the `<` is a comparison and the line is a syntax error (E0001).

A `str` parameter also names a field: `x.{F}`, `T.field<F>`, and `T.field_index<F>` (`reflection.md`, RFL15).

## CG11. `where` predicates

A `where` clause of a generic free function may hold predicates next to its bounds: `bool` expressions over the
function's const parameters, which may call functions.

```
fn route<const PATH: str>(handler: Handler): Route where valid_route(PATH) { ... }
fn pair<const A: str, const B: str>(): (usize, usize) where A.len() > B.len(), valid(A) { ... }
```

An entry is a predicate when it starts with `{` or `!`, or is a path followed by `(`; any other entry is a bound
(`T: Display`), so a comparison is written with a call first (`A.len() > 0`) or in braces (`{ N > 0 }`). Each
predicate is type-checked in the symbolic check of the function like a body that returns `bool`; another type is
E0003. A predicate on a function with no const parameters, or on a method, is E0250. A predicate in the `where`
clause of a type or an impl block is a syntax error (E0001).

Each call that makes an instance evaluates the predicates of that instance at compile time, in order, on the const
evaluator (`const-eval.md`, CE1-CE6): the same engine, rules, and step budget as a `const` initializer. A predicate
that gives `false` is E0253 at the call, with a note at the predicate. A predicate that panics is E0222 at the call,
with the panic's message and the frames that led to it, so a validator can say why the argument is wrong
(`panic("unclosed bracket at offset 4")`). A predicate that exceeds the step budget is E0225 at the call (CE8). A call inside another
generic body (`route<P>()` in `wrap<const P: str>`) is checked for each instance of that body, and reported at that
call. A predicate only validates: its result is a `bool`, and it declares nothing.

## Tests

`const_matrix` (the matrix of the design document, methods that read `R` and `C`, inference from an array),
`const_params` (`bool` parameters, constants as lengths, inference from a generic type, derives), `const_invalid`
(E0250), `const_eval_errors` (E0251), and `const_infer` (E0252). `str` parameters and predicates are `const_str`
(values, constants, one instance per string, accepted predicates), `const_str_invalid` (E0250 for a local variable,
a number, a `char`, and a misplaced predicate; E0003 for a non-`bool` predicate), and `const_str_predicates` (E0253
and E0222 at the call). An impl for one const value is `const_impl_specific`,
with its wrong-instance call in `const_impl_specific_invalid` (E0002).
