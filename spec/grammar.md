# Carrot grammar (stage 0, plus stage 1 closures, iterators, formatting, and existentials)

This is the grammar the compiler accepts. It covers exactly the stage 0 subset plus milestone 12's closures,
milestone 13's member names, milestone 14's string interpolation (the details are in `format.md`), milestone 15's
`any`/`impl` existential types (the details are in `existentials.md`), milestone 16's `error` declarations
(the details are in `errors.md`), milestone 17's default and named arguments (the details are in
`arguments.md`), milestone 18's extension methods (the details are in `extensions.md`), milestone 20's constant
evaluation (the details are in `const-eval.md`; the `comptime` forms it first added were removed), and milestone 21's `derive` item, const parameters, computed field access,
generic type aliases, impl blocks for specific type arguments, and associated types (the details are in
`reflection.md`, `const-generics.md`, `type-aliases.md`, `impls.md`, and `associated-types.md`). It is derived from
the conformance tests in `tests/`, so every construct
below is used by at least one test, and every construct those tests use is here. Features deferred to later stage 1
milestones (tasks) are reserved but not parsed.

Notation: `"x"` is a token, `A B` a sequence, `A | B` a choice, `[A]` optional, `{A}` zero or more, `(A)` grouping.
`NL` means a newline between two tokens (see Newlines).

## 1. Lexical structure

Source files are UTF-8. Line endings may be `\n` or `\r\n`.

**Comments** are ignored: `// ...` to the end of the line (including `///` and the test directives `//@`, `//>`, `//~`),
and `/* ... */` (block comments do not nest).

**Shebang.** A file whose first two bytes are `#!` is a script: the whole first line is skipped like a comment, so
`#!/usr/bin/env carrot run` is not part of the program (`spec/scripts.md`, SC1). `#!` anywhere else is E0300
(SC2); `#` is not otherwise part of the language.

**Identifiers**: `[A-Za-z_][A-Za-z0-9_]*`, ASCII only. The single underscore `_` is the wildcard token, not an identifier.

**Keywords** (reserved):

```
any  as  break  const  continue  else  enum  error  extern  false  fn  for  if  impl  in  interface
let  loop  match  mut  orelse  own  priv  return  self  Self  struct  true  type  unsafe  use  where  while
```

No keyword is an identifier, except
in a member position, where it is a member name (issue #933). The member positions are a word immediately after a `.`
and the name of a method declared in an `impl` block or an `interface` (`MemberFnSig`, below). The
member names are `any`, `impl`, and `error`: the words a `.` already lets stand as names. So
`.any(...)` reaches the `Iterator` default method `any` (`iterators.md`, IT9), and `fn any(self)` declares it. The
name of an extension method follows a `.` in its declaration (`fn Type.name`), so it may be a member name too. A
keyword is still rejected as the name of a free function or a C function, since no `.` reaches those names.

`static` is not a keyword. A declaration that begins `static` followed by `mut` or a name is a `StaticItem` at module
scope (`globals.md`, GL1); in a function body it is E0302, and the rest of it is read as a `let`. Otherwise the word is
an ordinary identifier, so `static: Interface { }` is still an impl block, and `static` may name a local.

Contextual keywords, meaningful only in one position and otherwise ordinary identifiers: `c` (before a C item or function-pointer type), `test` (item start, followed
by a string), `bench` (item start, followed by a string; [`bench.md`](bench.md), BN1), `fuzz` (item start, followed
by a name and a parameter list; [`fuzz.md`](fuzz.md), FZ1),
`requires` (after an interface name), `repr` (after a struct
name), `from` (after an error variant's payload), `select` (an expression start,
followed by `{` on the same line, `channels.md` CH6), `default` (the head of a `select` arm or before an enum variant), `blocking` (before `fn`
or `unsafe fn` in a bodyless C declaration, `io.md` IO4; before a `fn` anywhere else it is reported as
E0290), and `Fn`/`FnMut`/`FnOnce` (a closure type when followed by `(`). The attribute names of a test item (`ignore`,
`timeout`, `should_panic`, `should_fail`) are contextual only inside the `[...]` after the test name; the checker rejects an
unknown name with E0170 ([`test-runner.md`](test-runner.md)). A bench item takes no attributes in this stage, so
anything after its name is a syntax error.

**Integer literals**: decimal `123`, hex `0xFF`, octal `0o17`, binary `0b1010`, with `_` allowed between digits. No suffixes;
the type comes from context, or from the other operand of a binary operator (on either side: `1 + b` and `b + 1` both
take `b`'s type), and defaults to `i32` otherwise. A leading `-` is the unary operator, not part of the literal. `/` and
`%` truncate toward zero; see `stage0-subset.md` for the rest of the numeric behavior.

**Float literals**: digits `.` digits with an optional exponent (`2.5`, `3.99`, `1.0e3`), and digits with an exponent (`1e3`).
A `.` must be followed by a digit to make a float, so `0..3` is `0`, `..`, `3`, and `t.0.1` is `t`, `.`, `0`, `.`, `1`:
immediately after a `.` token, a numeric literal is lexed as plain digits.

**Char literals**: `'x'`, with escapes `\n \r \t \\ \' \0 \xHH \u{...}`. `\xHH` takes two hex digits in `0x00..=0x7F`; `\u{...}` takes 1 to 6 hex digits forming a Unicode scalar value. One Unicode scalar value.

**Loop labels**: a quote, then an identifier, with no quote after the identifier, is a `LABEL` token (`'outer`). A quote
that closes after one character or name is a character literal instead: `'a'` and `'_'` are chars, and `'a:` is a
label (issue #275).

**String literals**: `"..."` with escapes `\n \r \t \\ \" \0 \xHH \u{...}`, and raw newlines allowed inside. There is no interpolation in
stage 0: `{` and `}` are ordinary characters. From milestone 14 a literal with a placeholder is an interpolated string
typed `String`, and one without a placeholder (`{{` and `}}` are not placeholders) is a `str`; `spec/format.md` FM1.

**Punctuation and operators**:

```
(  )  [  ]  {  }  ,  :  ;  .  ..  ..=  =>  @  ?  =
+  -  *  /  %  &  |  ^  <<  >>  !  &&  ||  ==  !=  <  >  <=  >=
```

When the parser is inside generic arguments or parameters and meets `>>`, `>=`, or `>>=`, it splits the token so the first
`>` closes the list (`CPtr<CPtr<CChar>>`, `Result<List<Token>, i32>`).

## 2. Newlines

There are no statement terminators. Each token records whether a line break comes before it.

1. **Inside `(...)` and `[...]`** newlines are ignored. A `{` that starts a block, struct body, or match turns newline
   handling back on until its matching `}`.
2. **A statement ends** where its expression cannot continue. After a complete expression, the next token continues it only
   if it is on the same line, or if it starts with one of: `.`, `?`, `else`, `orelse`, `as`, `&&`, `||`.
   So a call's `(` or an index `[` must be on the same line as the callee, and a line starting with `-`, `*`, `&`, `(` or `[`
   starts a new statement.
3. **After a binary operator, `=`, `,`, `.`, `:`, `=>`, or an opening bracket**, the expression necessarily continues on the next line.
4. **Lists inside braces** (struct fields, enum variants, struct-literal fields, match arms) are separated by `,` or
   by a line break. A trailing separator is allowed. Interface methods and C declarations follow one another
   with no separator, like top-level items. Lists inside `(...)`, `[...]` and `<...>` use commas only.
5. `return` and `break` take a value only if one starts on the same line. A label after `break` or `continue` must start
   on the same line too; a value after the label follows the same rule.

```
let total = a +
    b                    // one statement (rule 3)
let r = list
    .len()               // one statement (rule 2)
foo()
(x, y) = pair            // two statements: `(` is not a call here
```

## 3. Items

```
File          = { Item } ;

Item          = TestItem | BenchItem | FuzzItem | UseItem | ImplBlock | ConstAssert
              | [ "priv" ] ( FnItem | ExtensionItem | StructItem | EnumItem | ErrorItem | InterfaceItem | TypeAlias | ConstItem | CItem ) ;

FnSig         = [ "unsafe" ] "fn" IDENT [ GenericParams ] "(" [ ParamList ] ")" [ ":" Type ] [ WhereClause ] ;
FnItem        = FnSig Block ;
(* A method in an `impl` block or an `interface`: its name may also be a member name (issue #933). *)
MemberFnSig   = [ "unsafe" ] "fn" MemberName [ GenericParams ] "(" [ ParamList ] ")" [ ":" Type ] [ WhereClause ] ;
MemberName    = IDENT | "any" | "impl" | "error" ;
                                                        (* the words a `.` lets stand as names (Keywords) *)

(* `fn Type.name(self, ...)`: an extension method. The receiver is the type path before the last dot, including
   the type parameters it declares (`List<T>`), or a slice type (`fn [T].first(self)`, `fn [[T]].concat(self)`);
   `<...>` after the method name declares method-level parameters. `spec/extensions.md`, EX1. *)
ExtensionItem = [ "unsafe" ] "fn" ( TypePath | "[" Type "]" ) "." MemberName [ GenericParams ] "(" [ ParamList ] ")" [ ":" Type ] [ WhereClause ] ( Block | ) ;
                                                        (* without a Block, the declaration of a compiler-provided method, written for the tools in `std/src/builtins.ct`; in a program it is E0001. A free `fn` may omit its Block the same way. *)
ParamList     = Param { "," Param } [ "," ] ;
Param         = SelfParam | IDENT ":" Type [ "=" Expr ] ;  (* owns its argument; `&T`/`&mut T` borrow it *)
SelfParam     = [ "&" [ "mut" ] ] "self" ;             (* only as the first parameter, only inside impl/interface *)
(* Edition 2027, the default (issues #1250, #1273; `reference-parameters.md`, BP1-BP4, BP12): a call passes `&x` or
   `&mut x` to a reference parameter, and the `mut` argument marker of rule 8.4 does not exist. A package that names an
   earlier edition (`edition = "2024"` or `"2026"`) has the conventions instead:
     Param      = SelfParam | [ Convention ] IDENT ":" Type [ "=" Expr ] ;
     SelfParam  = [ Convention ] "self" ;
     Convention = "mut" | "own" ;                      (* no convention = read-only *)
   The parser accepts both forms in every edition; before edition 2027 `&self` and `&mut self` are E0001, and from
   edition 2027 on `mut`, `own`, and the `mut` marker are. *)

GenericParams = "<" GenericParam { "," GenericParam } [ "," ] ">" ;
GenericParam  = IDENT [ ":" Bounds ] [ "=" Type ]   (* a default: only on a struct's or enum's trailing type
                                                        parameters, `spec/allocators.md`, AL5 *)
              | "const" IDENT ":" Type ;                (* a const parameter: `spec/const-generics.md`, CG1 *)
Bounds        = TypePath { "+" TypePath } ;
WhereClause   = "where" WherePred { "," WherePred } [ "," ] ;   (* the trailing comma only before a body's `{` *)
WherePred     = Type ":" Bounds
              | Expr ;                                  (* a predicate: only on a generic free function, and only an
                                                           entry that starts with `{` or `!`, or is a path followed
                                                           by `(` (spec/const-generics.md, CG11); elsewhere E0001.
                                                           The expression takes no struct literal, so `{` after it
                                                           opens the body *)

StructItem    = { AnnotationList } [ "priv" ] "struct" IDENT [ GenericParams ] [ Derives ] [ Packing ] "{" [ FieldList ] "}" ;
FieldList     = Field { Sep Field } [ Sep ] ;
Field         = { AnnotationList } [ "priv" ] IDENT ":" Type ;
(* `: A, B` after the name: the interfaces the declaration implements by itself, each a built-in derive or an
   interface whose methods all have defaults. No trailing comma. `derives.md`, issue #825. *)
Derives       = ":" TypePath { "," TypePath } ;
Packing       = "repr" "(" "packed" [ "(" INT ")" ] ")" ;

(* `annotation Name ...`: metadata declaration (`spec/reflection.md`, RFL16-RFL17). `annotation` is contextual. *)
AnnotationItem = [ "priv" ] "annotation" IDENT { AnnotationClause } [ "{" [ AnnotationFieldList ] "}" ] ;
AnnotationClause = ( "on" | "requires" | "conflicts" ) AnnotationClauseName { "," AnnotationClauseName } ;
AnnotationClauseName = "struct" | "enum" | "fn" | "interface" | IDENT ;
AnnotationFieldList = AnnotationField { Sep AnnotationField } [ Sep ] ;
AnnotationField = IDENT ":" Type [ "=" Expr ] ;
AnnotationList = "#" "[" AnnotationEntry { "," AnnotationEntry } [ "," ] "]" ;
AnnotationEntry = IDENT [ "(" [ ArgList ] ")" ] ;

EnumItem      = { AnnotationList } [ "priv" ] "enum" IDENT [ GenericParams ] [ Derives ] "{" [ VariantList ] "}" ;
VariantList   = Variant { Sep Variant } [ Sep ] ;
Variant       = { AnnotationList } [ "default" ] IDENT [ "(" Type { "," Type } [ "," ] ")" | "{" [ FieldList ] "}" ] ;

(* An error enum is an ordinary enum whose variants also carry a required message template, and optionally a
   `from` (the variant must then be a tuple variant with exactly one field). `spec/errors.md`, ERR1-ERR3. *)
ErrorItem     = "error" "enum" IDENT [ GenericParams ] [ Derives ] "{" [ ErrorVariantList ] "}" ;
ErrorVariantList = ErrorVariant { Sep ErrorVariant } [ Sep ] ;
ErrorVariant  = Variant [ "from" ] STRING ;

InterfaceItem = "interface" IDENT [ GenericParams ] [ "requires" Bounds ] "{" { InterfaceMember } "}" ;
InterfaceMember = InterfaceFn | AssociatedType | InterfaceConst ;
(* `const NAME: Ty` is an associated constant each implementation gives; `= value` gives it a default
   (`associated-types.md`, AT8). *)
InterfaceConst = [ "priv" ] "const" IDENT ":" Type [ "=" Expr ] ;
InterfaceFn   = MemberFnSig [ Block ] ;                 (* a body makes it a default method *)
(* `type Name` declares an associated type; it may have bounds but no default (`associated-types.md`, AT1). *)
AssociatedType = "type" IDENT [ ":" Bounds ] ;

ImplBlock     = [ "unsafe" ] Type [ ":" TypePath ] [ WhereClause ] "{" { ImplItem } "}" ;
                (* `unsafe` is required for `Send` and `Sync` and allowed for nothing else (E0281); spec/shared.md SH5 *)
ImplItem      = ImplFn | AssociatedTypeBinding | AssociatedConst ;
AssociatedConst = [ "priv" ] "const" IDENT ":" Type "=" Expr ;   (* read as `Type.NAME`, `associated-types.md` AT8 *)
ImplFn        = [ "priv" ] MemberFnSig Block ;
(* In a `Type: Interface` block, every associated type of the interface is bound exactly once
   (`associated-types.md`, AT2). An impl block with no interface cannot bind one (E0144). *)
AssociatedTypeBinding = "type" IDENT "=" Type ;

TypeAlias     = "type" IDENT [ GenericParams ] "=" Type ;
ConstItem     = "const" IDENT ":" Type "=" Expr ;
ConstAssert   = "const" "assert" "(" Expr [ "," STRING ] [ "," ] ")" ;
                (* a compile-time assertion, at module level or as a statement: const-eval.md, CE13. `assert` is
                   not a keyword: `const assert(` starts one, `const assert: T = e` is a constant named `assert`.
                   It is never `priv`: it declares no name. *)
StaticItem    = "static" [ "mut" ] IDENT ":" Type "=" Expr ;   (* module scope only: a `static` in a body is E0302; `spec/globals.md`, GL1-GL2 *)

UseItem       = [ "priv" ] "use" IDENT { "." IDENT } [ "." "{" IDENT { "," IDENT } [ "," ] "}" | "as" IDENT ] ;   (* see "Re-exports" *)

CItem         = "c" ( "{" { [ "priv" ] CFnSig } "}" | [ "priv" ] CFnSig [ Block ] ) ;
CFnSig   = [ "blocking" ] [ "unsafe" ] "fn" IDENT "(" [ CParams ] ")" [ ":" Type ] ;   (* no generics, no `where` *)
CParams  = Param { "," Param } [ "," [ "..." ] ] ;   (* `...` only in a declaration *)

TestItem      = "test" STRING [ TestAttrs ] Block ;
TestAttrs     = "[" TestAttr { "," TestAttr } [ "," ] "]" ;
TestAttr      = IDENT [ "(" ( INT | STRING ) ")" ] ;   (* ignore, timeout(ms), should_panic[(message)], should_fail *)

(* `bench.md`, BN1. Only `carrot bench` declares and checks these; every other build strips them. *)
BenchItem     = "bench" STRING Block ;

(* `fuzz.md`, FZ1. Only `carrot fuzz` and `carrot test` declare these; every other build strips them. The signature
   is fixed by the checker: one read-only `[u8]` parameter and no result (E0173). *)
FuzzItem      = "fuzz" IDENT [ GenericParams ] "(" [ ParamList ] ")" [ ":" Type ] [ WhereClause ] Block ;

Sep           = "," | NL ;
```

**Declaration layout.** The lists inside braces are separated by `,` or by a line break. The tests and the
recommended style put one struct field, one enum variant, and one struct-literal field per line; the parser accepts
both forms, so `struct P { x: i32, y: i32 }` and the one-per-line version mean the same thing. Struct literals,
variant constructors, argument lists, generic arguments, tuples, and arrays also use commas. Interface methods,
C declarations, and top-level items need no separator: each one ends where the next begins.

**Default arguments.** A named parameter may end with `= Expr`, the value a call may omit. Only a function or
method with one implementation may declare one, the parameters with defaults must be the trailing ones, and the
expression must be a constant expression checked at the declaration (`arguments.md`, AG1-AG3). Interface method
signatures and C declarations cannot (E0213).

**Type parameter defaults.** A struct's or enum's type parameter may end with `= Type`, the argument a use may
omit (`struct Buffer<A: Allocator = Global>`). The parameters with defaults must be the trailing ones, a const
parameter takes no default, and functions, interfaces, and type aliases cannot declare one (`allocators.md`,
AL5; E0271). A use may stop writing arguments at the first omitted default: `Buffer` is `Buffer<Global>`.

**Unique names and cycles.** A name is unique in its namespace: a repeated type, interface, function, constant,
test, type parameter, field, variant, method, extension method for the same receiver, or import is E0007. A declaration may not depend on itself: a constant
whose value mentions it, a type alias that resolves to itself, and a struct or enum that contains itself by value
are E0009 (put a recursive value behind `Heap<T>`).

**`main`.** The entry point is an ordinary function `fn main()` that takes no parameters and returns nothing, or
`fn main(): Result<...>` (written directly, or an alias declared in the same file that expands to one, `spec/type-aliases.md`
AL7): an `Err` prints its message to standard error and exits 1 (`spec/errors.md`, ERR8). A parameter or any other return
type is E0003, and so is an alias of a `Result` imported from another module.

**`Drop`.** The only way to declare a drop method is `Type: Drop { fn drop(mut self) { ... } }`. The block has
exactly one method named `drop`; anything else is E0131. `drop` takes `mut self` and returns nothing, and any other
receiver or a return type is E0003. `Drop` is not derivable (E0002) and cannot be combined with `Copy` (E0130); the
memory rules are in `memory-rules.md` (DR8).

An item that starts with an identifier (not a keyword) is an impl block. `Type: Interface { ... }` implements an interface,
`Type { ... }` adds methods with no interface, and generics and `where` bounds go on either. The type of an impl block
is a type path, which may name the arguments of a generic type (`Stack<i32>`, `Pair<i32, B>`): the names in them that
are not types are the block's own parameters, and the block covers the instances they match (`impls.md` IM1-IM2).
An impl block may name the type through a type alias (`type-aliases.md` AL5).

**C record layout.** `struct Name: C { ... }` gives a struct the target C layout: fields in declaration order
with C padding and alignment, reported by `Type.size()` and `Type.align()`. `C` is a contextual declaration marker
in the interface list, not an interface or a generic bound; it may appear before or after actual derives, once.
Only a bare `C` names the marker (`module.C` and `C<T>` remain ordinary interface paths). It does not impose a new
field check at the declaration: passing the record by value across the C ABI still requires recursively C-compatible
fields and no `Drop`, under the existing CA/CU rules. Unions use the same marker (`union Value: C { ... }`).

Packed structs use `: C repr(packed)` or `: C repr(packed(N))`; the default packing cap is one byte and `N` is
1, 2, 4, 8, or 16. Packing without `C`, an unsupported representation, a repeated `C` marker, or the removed
`repr(C)` / `repr(C, packed...)` spelling is E0164. The old syntax is not an alias: replace natural layout with
`: C`, and packed layout with `: C repr(packed...)`. A union still has no generic parameters, derives or packing
(CU1); `C` selects its layout and is not counted as a derive.

**C items.** `c { ... }` and a bodyless `c fn` declare C functions. A top-level `c fn` with a body exports a
Carrot function under its plain C symbol. The old ABI-string syntax `extern "C"` is rejected (E0001); use `c`
instead. The signature rules are in `stdlib.md`. A generic declaration, a runtime-reserved symbol, and a second
declaration of one symbol with a different signature are E0163; a generic or variadic export is E0162.
`blocking` may precede the signature of a non-variadic declaration, but not a definition. All declarations of one
symbol must agree about it (E0290); the call parks the task and runs on the helper pool (`io.md`, IO4).

**Re-exports and module visibility.** Carrot has no `pub`: an item is public unless it is marked `priv`, and `pub`
written before an item is E0001, with an edit that deletes it. A `use` in a package's root module (`src/<package>.ct`
or `src/lib.ct`) re-exports what it imports, so another package names it through the root (`use crypto.HashAlg`);
`priv use` imports without re-exporting. A `use` in any other module is private to that module. `use <package>` names
a dependency's root module, and every other module of the dependency is reachable by its path (`use util.inner.extra`,
`util.inner.extra()`). A re-export never widens a package-private item: the root may import a `priv` item of its
package, and it is not re-exported. A public signature or field naming a package-private type is E0150.

**Extension methods.** `fn Type.name(self, ...)` declares an extension method: the receiver is the type path before
the last dot, including the type arguments that declare its type parameters (`fn List<T>.sum(self)`), and a
`<...>` list after the method name declares method-level ones (`arguments.md`, GM1-GM6). An extension is visible
in its declaring module and in modules that import it (`use text` brings every extension `text` declares or
re-exports; `use text.shout` and `use text.{shout}` bring named ones, and `use text.shout as yell` brings one under
another method name). A call tries the receiver type's methods first and a visible extension last; a shadowed
extension gets the warning E0215 at its declaration. `Type.name(recv, args)` is the associated form of a call. The
rules are in `extensions.md` EX1-EX9.

## 4. Types

```
Type          = TypePath
              | Projection                              (* an associated type, stage 1 (`associated-types.md`, AT3) *)
              | "any" TypePath                          (* stage 1, milestone 15 *)
              | "impl" TypePath                         (* stage 1, milestone 15; in a parameter list or a return type, and
                                                          nowhere else (existentials.md, AN4; the compiler still rejects a
                                                          return type until #926 lands) *)
              | ClosureType                             (* stage 1, milestone 12 *)
              | "(" ")"                                 (* unit *)
              | "(" Type "," [ Type { "," Type } [ "," ] ] ")"   (* tuple of two or more, or one with a trailing comma *)
              | "[" Type ";" Expr "]"                   (* array: [i32; 4] *)
              | "[" Type "]"                            (* slice view *)
              | "&" [ "mut" ] Type                      (* reference *)
              | "!" ;                                   (* never; written by the standard library only *)

TypePath      = IDENT [ GenericArgs ] { "." IDENT [ GenericArgs ] } ;
                (* `T.Name`, with `T` a type parameter or a type path segment, is parsed as this two-segment path and
                   reinterpreted as an unqualified associated type projection in the checker (`associated-types.md`,
                   AT3). *)
Projection    = "Self" "." IDENT
              | "<" Type "as" TypePath ">" "." IDENT ;  (* qualified: `<T as Iterator<i32>>.Item` *)
GenericArgs   = "<" GenericArg { "," GenericArg } [ "," ] ">" ;
GenericArg    = Type
              | [ "-" ] INT | "true" | "false" | CHAR   (* a const argument: spec/const-generics.md, CG2 *)
              | STRING                                  (* a `str` const argument, CG10; not an interpolation *)
              | "{" Expr "}" ;
ClosureType   = ( "Fn" | "FnMut" | "FnOnce" ) "(" [ Type { "," Type } [ "," ] ] ")" [ ":" Type ] ;
```

`Fn`, `FnMut`, and `FnOnce` are compiler-known when written with a parameter list; a bare identifier with that
spelling is still an ordinary type name. A closure type with no `: Type` returns `()`. The three names form a
capability hierarchy for calling: a value of `Fn` may be used where `FnMut` or `FnOnce` is expected, and an `FnMut`
where `FnOnce` is expected, never the other way (`memory-rules.md` CL5). A closure type written in a signature is
owned; only a type parameter's `Fn` bound keeps the closure's concrete capture mode and lets a borrowing closure cross
the call (`memory-rules.md` CL9). A non-generic function name, a built-in function name, or a tuple variant
constructor such as `Msg.Edit`, `Option.Some`, `Result.Ok`, or `Result.Err` is an expression of a closure type
when the context expects one (`memory-rules.md` CL11). So is a method value: `Type.name`
of a non-generic type, and `local.name` or `self.name` written without a call (`memory-rules.md`, CL11, method values).
`f(args)` calls any expression of a closure type, including a field, an element, or a call result.

`any I` is an owned, first-class existential: a two-word box whose data is a heap allocation and whose vtable points
at the constant table for `(T, I)`. It is stored, moved, and dropped like any other owned value, satisfies `I` and
every interface `I requires`, and is never `Copy`, `Clone`, `Eq`, `Ord`, `Hash`, or `Default`
(`existentials.md` AN1, AN8). A concrete value is boxed implicitly wherever an `any I` is the expected type (an
annotation, an argument, a return, a field, an element, a `.Some`/`.Ok`/`.Err` payload, or a match arm); the value must
implement `I` (E0141) and be first-class, so a view is E0120 (AN3). `any I` is allowed only for an object-safe
interface: no generic methods, no method without a `self` receiver, no `own self`, no `Self` outside the receiver, no
view return, and every `requires` interface object-safe (E0202; AN2). `I` may be an interface path with type
arguments (`any Store<i32>`); `any` applied to a type, a type parameter, or a built-in bound such as `Copy` is E0200,
and a primitive's or built-in container's compiler-provided `Display`/`Debug` implementation can be boxed (AN14).

`impl I` is accepted in a parameter list and as a return type (E0201 anywhere else). In a parameter list it is sugar
for one hidden type parameter with `I` as its bound, so `fn f(x: impl I)` is `fn f<T: I>(x: T)`, dispatch is static,
and `I` need not be object-safe. As a return type it is one concrete type that the body determines; callers see only
`I` (AN4). `any I` cannot appear in a C signature or as an `impl` target of a block. A `match` arm on an `any I` is
written `name: T` or `_: T`, a type pattern that moves the value out of the box when it holds a `T` (AN15); `is`/`downcast`
remain (AN6, AN10).

`i32`, `str`, `bool`, `String`, `Range<T>`, `RangeInclusive<T>`, `Self` and the other built-in names are ordinary
type paths resolved in the prelude. `Self` means the type of the enclosing impl block, there and in expressions and
patterns (`Self.new()`, `Self { ... }`, `Self.Variant`). Type arguments need a type that declares type parameters;
`Plain<i32>` where `Plain` is not generic is E0180.

## 5. Statements and blocks

```
Block         = "{" { Stmt } "}" ;
Stmt          = LetStmt | ConstAssert | ExprStmt ;

LetStmt       = "let" Pattern [ ":" Type ] "=" Expr [ "else" Block ] ;    (* else only with a refutable pattern *)
ExprStmt      = Expr ;
```

A block's value is the value of its last statement when that is an expression statement, otherwise `()`. An expression
statement in any position may produce a value of any type; the value is dropped at the end of the statement.
Nested items inside blocks are not allowed in stage 0.

## 6. Expressions

```
Expr          = AssignExpr ;
AssignExpr    = OrElseExpr [ AssignOp AssignExpr ] ;    (* right associative; the left side must be a place *)
AssignOp      = "=" | "+=" | "-=" | "*=" | "/=" | "%=" | "&=" | "|=" | "^=" | "<<=" | ">>=" ;
OrElseExpr    = RangeExpr { "orelse" RangeExpr } ;
RangeExpr     = OrExpr [ ( ".." | "..=" ) OrExpr ] ;
(* then the binary levels below, loosest to tightest *)
```

Precedence from loosest to tightest:

| Level | Operators | Notes |
| --- | --- | --- |
| 1 | `=` `+=` `-=` `*=` `/=` `%=` `&=` `\|=` `^=` `<<=` `>>=` | right associative; statement-like, result is `()`; a compound operator is `spec/compound-assignment.md` (CA1) |
| 2 | `orelse` | left associative |
| 3 | `..` `..=` | not associative |
| 4 | `\|\|` | |
| 5 | `&&` | |
| 6 | `==` `!=` `<` `>` `<=` `>=` | not associative: `a < b < c` is an error |
| 7 | `\|` | |
| 8 | `^` | |
| 9 | `&` | |
| 10 | `<<` `>>` | |
| 11 | `+` `-` | |
| 12 | `*` `/` `%` | |
| 13 | `as` | `expr as Type` |
| 14 | unary `-` `!` `*` `&` `&mut` | prefix |
| 15 | postfix `?`, `.field`, `.0`, `call(...)`, `index[...]` | tightest |

```
UnaryExpr     = ( "-" | "!" | "*" | "&" [ "mut" ] ) UnaryExpr | PostfixExpr ;
PostfixExpr   = Primary { "?" | "." IDENT [ GenericArgs ] | "." "{" Expr "}" | "." INT | "(" [ ArgList ] ")" | "[" Expr "]" } ;
                                                        (* `x.{name}`: a field chosen by a compile-time string, `spec/reflection.md` RFL5 *)
ArgList       = Arg { "," Arg } [ "," ] ;
Arg           = [ "mut" ] [ IDENT ":" ] Expr ;          (* `IDENT ":"` names the parameter; "mut" marks an argument passed to a mut parameter before edition 2027 (rule 8.4); at 2027 a borrow is the expression `&x` or `&mut x` *)

Primary       = Literal | PathExpr | "self" | "Self" | "(" ")" | "(" Expr ")" | TupleExpr
              | ArrayExpr | StructLiteral | ReflectLiteral | Block | ClosureExpr | IfExpr | MatchExpr | LoopExpr | WhileExpr
              | ForExpr | SelectExpr | "unsafe" Block | "return" [ Expr ] | "break" [ LABEL ] [ Expr ]
              | "continue" [ LABEL ] | LabeledExpr | InlineSnapshot | TargetExpr ;

Literal       = INT | FLOAT | CHAR | STRING | "true" | "false" ;
InlineSnapshot = "@" STRING ;                           (* no placeholders; only `assert_snapshot`'s second argument, E0172 (test-runner.md, SN4) *)
ClosureExpr   = "|" [ ClosureParam { "," ClosureParam } [ "," ] ] "|" [ ":" Type ] Expr
              | "||" [ ":" Type ] Expr ;                 (* zero parameters *)
ClosureParam  = ClosurePat [ ":" Type ] ;                (* no convention; the callee owns each argument *)
ClosurePat    = IDENT | "_" | "mut" IDENT
              | "(" [ ClosurePatElem { "," ClosurePatElem } [ "," ] ] ")" ;
ClosurePatElem = ClosurePat | ".." ;
PathExpr      = IDENT [ GenericArgs ] ;                 (* later segments are parsed as field accesses, see below *)
                                                         (* `Self` is a path for `Self.new()`, `Self.Variant`, and `Self { ... }` *)
TupleExpr     = "(" Expr "," [ Expr { "," Expr } [ "," ] ] ")" ;
ArrayExpr     = "[" [ Expr { "," Expr } [ "," ] ] "]" | "[" Expr ";" Expr "]" ;
StructLiteral = PathExpr { "." IDENT } "{" [ FieldInit { Sep FieldInit } [ Sep ] ] "}"
              | PathExpr { "." IDENT } "{" [ FieldInit { Sep FieldInit } Sep ] ".." Expr "}" ;   (* with a base: last, rule 8.12 *)
                                                         (* `Shape<i32>.Rect { ... }`: the arguments are the head's (`arguments.md`, SL1) *)
FieldInit     = IDENT [ ":" Expr ]                      (* `x` alone is shorthand for `x: x` *)
              | "for" IDENT "in" Expr "{" "." "{" Expr "}" ":" Expr [ "," ] "}" ;
                                                        (* one field per reflection item, `spec/reflection.md` RFL14 *)
ReflectLiteral = PathExpr { "." IDENT } "." "{" Expr "}" "{" [ FieldInit { Sep FieldInit } [ Sep ] ] "}" ;
                                                        (* a variant named while compiling, RFL14 *)
TargetExpr    = "." IDENT | "." IDENT "{" [ FieldInit { Sep FieldInit } [ Sep ] ] "}"
              | "." "{" [ FieldInit { Sep FieldInit } [ Sep ] ] "}" ;
                                                       (* `.name`, `.name(args)`, `.Variant { ... }`, `.{ ... }`: the type is the expected type of the position, spec/target-typing.md TT1, TT13 *)

IfExpr        = "if" Cond Block [ "else" ( IfExpr | Block ) ] ;
(* An `if` whose condition is a compile-time condition keeps only the taken branch: const-eval.md, CE4. No syntax marks it. *)
Cond          = Expr | "let" Pattern "=" Expr ;
MatchExpr     = "match" Expr "{" { Arm } "}" ;
Arm           = ( "else" | Pattern [ "if" Expr ] | TypePat ) "=>" ( Block | Expr ) [ Sep ] ;
TypePat       = ( IDENT | "_" ) ":" Type ;            (* only the whole pattern of a `match` arm on an `any I`, existentials.md AN15 *)
SelectExpr    = "select" "{" { SelectArm } "}" ;      (* `select` is contextual and the `{` is on the same line; the parser
                                                         rewrites it to ordinary code, `channels.md` CH6-CH8 *)
SelectArm     = [ SelectBind "=" ] Expr "." "recv" "(" ")" [ "if" Expr ] "=>" ( Block | Expr ) [ Sep ]
              | [ SelectBind "=" ] Expr "." "send" "(" Expr ")" [ "if" Expr ] "=>" ( Block | Expr ) [ Sep ]
              | "default" "=>" ( Block | Expr ) [ Sep ] ;
SelectBind    = "_" | [ "mut" ] IDENT ;
LoopExpr      = "loop" Block ;
WhileExpr     = "while" Cond Block ;                      (* a `let` condition is `while let`, rule 8.11 *)
(* `for item in Type.fields` and `for item in Type.variants` are unrolled: reflection.md, RFL4. No syntax marks them. *)
ForExpr       = "for" Pattern "in" [ "mut" ] Expr Block ;    (* `mut`: iterate `iter_mut()`, spec/iterators.md IT15 *)
LabeledExpr   = LABEL ":" ( LoopExpr | WhileExpr | ForExpr ) ;   (* the label names the loop for `break LABEL` and `continue LABEL` (rule 8.9); any other body is E0001 *)
```

A closure body is a single expression; a block is one of the expressions, so `|x| { ... }` is a closure whose body is
a block. A parameter without a type takes its type from the expected closure type (`Fn(...)`, a `Fn` bound, or a
written annotation); when neither gives one, the parameter must be annotated (E0003). The return type is written
after the closing `|` with the same `: Type` form as a function, and is inferred from the body when omitted. Newlines
are allowed inside `|...|`, between the closing `|` and `:`, and before the body.

A closure expression is a primary expression, so `|x| x + 1` captures the whole body and `(|x| x + 1)(2)` calls it.
A call whose callee is a value of a closure type is the ordinary call syntax `f(args)`; there is no separate call
operator. `||` is one token, the empty parameter list, at the start of an expression.

Arms are separated by `,` or a line break, and the separator may be left out after the last arm or after an arm whose
body is a block. `else` is the catch-all arm and must be last.

A range is `a..b` (exclusive) or `a..=b` (inclusive): an ordinary value of type `Range<T>` or `RangeInclusive<T>`.
Both are first-class, `Copy`, and iterable by `for`, and may be stored in a binding, field, or collection. The
endpoints must be integers, and both take their type from context, from the other endpoint, or default to `i32`.
The range operators bind looser than comparison, so `r == (0..4)` needs the parentheses. Both endpoints are
required: open-ended forms (`..b`, `a..`, `..`) do not exist in stage 0 and are a syntax error.
A range in an index (`s[a..b]`) is a slice view: on `str` and `String` both ends must be character boundaries, or
the slice panics (`spec/stdlib.md`, "Slicing and character boundaries").

Type arguments may follow a member name: `x.is<Circle>()` and `x.downcast<Circle>()` (AN6), a method or associated
function with type parameters of its own (`arguments.md`, TA1), and the `collect` of an iterator, `it.collect<Set<i32>>()`
(`iterators.md`, IT17). The `<` starts a type list when one parses and its
closing `>` is followed by `(`, `.`, or `{` — the same look-ahead as rule 8.2, without the uppercase-name requirement;
otherwise it is a comparison. After the member `field_index` the list is an argument list whatever follows it
(`1 << T.field_index<F>`, `reflection.md` RFL15): that member is a value, never something to compare. A list on a
callee that takes no type arguments is E0003 (`arguments.md`, TA5).

## 7. Patterns

```
Pattern       = OrPattern ;
OrPattern     = AtPattern { "|" AtPattern } ;
AtPattern     = IDENT "@" PrimaryPat | PrimaryPat ;
PrimaryPat    = "_"
              | [ "-" ] Literal [ "..=" [ "-" ] Literal ]        (* literal or inclusive range: 4..=9 *)
              | [ "mut" ] IDENT                                  (* binding, or a unit variant or constant in scope *)
              | PatPath
              | PatPath "(" [ ElemPat { "," ElemPat } [ "," ] ] ")"
              | PatPath "{" [ FieldPat { Sep FieldPat } [ Sep ] ] "}"
              | PatPath "{" [ FieldPat { Sep FieldPat } Sep ] ".." [ Sep ] "}"   (* rest: `..` last, rule 7.1 *)
              | "(" [ ElemPat { "," ElemPat } [ "," ] ] ")"    (* tuple; `(p)` is just p *)
              | "[" [ ElemPat { "," ElemPat } [ "," ] ] "]"    (* array or slice pattern, rule 7.2 *)
              | [ ( IDENT | "Self" ) { "." IDENT } ] "." "{" Expr "}" "(" ( IDENT | "_" ) ")" ;
                                                                 (* a variant named while compiling, reflection.md RFL13 *)
ElemPat       = Pattern | ".." | ".." IDENT ;                   (* `..` or `..name` is a rest element, rules 7.1, 7.2 *)
PatPath       = ( IDENT | "Self" ) { "." IDENT }
              | "." IDENT ;                                      (* Shape.Circle, Option.Some, Self.Variant, and the inferred .Circle, .Some (TT13) *)
FieldPat      = IDENT [ ":" Pattern ] ;                          (* `w` alone is shorthand for `w: w` *)
```

**Rest (`..`, rule 7.1).** `..` stands for the elements or fields a pattern does not name. In a tuple or tuple-variant
pattern it is an `ElemPat` and may stand anywhere, at most once (E0010); in a struct pattern it is the last item (E0012
for one before a field). A `..` that stands for nothing is E0011. `spec/rest-patterns.md` has the rules (RP1-RP7); the
type checker turns each `..` into wildcards, so the checks and code generation see no rest form.

**Array and slice patterns (`[...]`, rule 7.2).** `[` begins a pattern wherever a pattern is allowed. Its elements are
`ElemPat`s, and at most one is a rest element: `..`, or `..name` to bind the rest, which a tuple or tuple-variant
pattern may not use (E0016). `[]` is valid. A pattern on `[T; n]` names `n` elements (or fewer with a rest) and a pattern
on `[T]` matches its length; a pattern on any other type is E0003. `spec/array-patterns.md` has the rules (AP1-AP12).
Unlike a tuple, a `[...]` pattern is not desugared to wildcards: the slice form keeps its rest through the checks and
code generation (`Pat::Slice`).

**Or-pattern bindings (`|`, rule 7.3).** An `|` pattern may bind names in its alternatives. Every alternative must bind
the same names, with the same type and ownership mode (E0003 for a missing name, an extra name, or an incompatible
type or mode). The alternatives share one binding each: the alternative that matches binds its own payload exactly
once, and a guard that fails leaves the scrutinee intact for the next arm. Exhaustiveness and unreachable-arm checks
treat each alternative as a separate pattern. `tests/m04_data/unit/src/or_pattern_bindings`,
`tests/m05_ownership/unit/src/or_pattern_moves`, and `tests/m04_data/or_pattern_*` witness the rules.

A bare identifier pattern is a binding unless a unit variant or constant with that name is in scope. `Some`, `None`,
`Ok`, and `Err` are not such names (they are E0305; write `Option.None` or `.None`). A pattern `.Name` names a variant of
the scrutinee's enum (`target-typing.md`, TT13). The linter requires bindings to be lowercase. A string literal pattern compares a `str` scrutinee byte
for byte; the domain of `str` is open, so it never makes a `match` exhaustive without an `else` or `_` arm, and a
`String` scrutinee needs `as_str` first. `tests/m04_data/unit/src/string_patterns` and `tests/m04_data/nonexhaustive_string` witness both.

## 8. Disambiguation rules

1. **Struct literals are not allowed** directly in the head of `if`, `while`, `match`, `for`, or the right side of `let ... else`.
   Wrap them in parentheses there. Inside any `(...)`, `[...]` or block the restriction is lifted.
2. **Generic arguments in expressions.** After an identifier, a `<` starts generic arguments if a list of type syntax
   parses (types, const arguments, and the punctuation around them, so `a < b && c > (d)` is never one) and its closing
   `>` is followed by `.`, `(`, or `{` after an identifier that starts with an uppercase letter, or by `(` after one that
   starts with a lowercase letter (`f<i32>(x)`; `arguments.md`, TA1). Otherwise it is a comparison. This is why
   `List<i32>.new()` and `Stack<i32>.new().push(1)` parse, and `Level.Low < Level.High` is a comparison. The one shape
   that reads as a list by mistake is `f(a < b, c > (d))`: parenthesize the first comparison (`arguments.md`, TA6).
3. **Paths in expressions** are parsed as an identifier followed by field accesses. Whether `a.b.c` is a module path,
   an associated function, a variant, or a field access is decided during name resolution, not parsing.
4. **Call-site markers.** At edition 2027, the default, an argument is written as its parameter takes it: `x` for
   `x: T`, `&x` for `x: &T`, `&mut x` for `x: &mut T` (`reference-parameters.md`, BP3); a receiver takes no marker,
   and the `mut` marker below is E0001. Before edition 2027, a named `mut` parameter is passed with `mut` before the
   argument (`add_to(mut c, 4)`); with a named argument the marker still comes first (`add_to(mut c: value)`). An
   `own` parameter and every read-only parameter are passed plainly. Receivers of `mut self` methods are borrowed mutably implicitly
   (`c.bump()`); a `mut` marker in receiver position is a syntax error. A missing marker for a `mut` parameter is
   E0114; a `mut` marker on an argument whose parameter is not `mut` (including `own`) is E0115.
5. **Closures** (`|x| ...`) are primary expressions (§6, `ClosureExpr`). At the start of an expression `||` is the
   empty parameter list, so `|| 0` is a closure with no parameters.
6. **An item that starts with an identifier** is an impl block. The parser decides between `Type: Interface {` and
   `Type {` by the token after the type.
7. **`else` after `let`** (`let .Some(v) = e else { ... }`) is only valid when the pattern is refutable, and the block must diverge
   (`return`, `break`, `continue`, or a call that never returns). These two checks are semantic, not syntactic.
8. **Named arguments.** Inside an argument list (the `(...)` after a callee), an identifier followed by `:` names
   the parameter the argument fills: no expression of the grammar starts with `IDENT ":"`, so the look-ahead is
   unambiguous. `f(x: 1)` is a named argument, while `f(P { x: 1 })` passes a struct literal and `f(a.b)` passes
   a path. The name is matched and checked in `carrot_sema` (`arguments.md`, AG4).
9. **Loop labels** (`'outer: for ...`). `break 'outer` and `continue 'outer` name the nearest enclosing loop with that
   label in the same function body: a closure starts with no loops, so it cannot name one outside it (E0002, the label
   is not in scope there). A label no enclosing loop has is E0002, and a label that repeats the label of an enclosing
   loop is E0007. An unlabeled `break` or `continue` still names the innermost loop, whatever its label. A label goes
   only on a `while`, `loop`, or `for`; on any other expression it is E0001, and the expression is checked without it.
10. **Break values** (`let x = loop { break 42 }`). A `loop` gives back the value of its `break`s; `break` with no
    value is `break ()`. Its type is the expected type when the context gives one, otherwise the type of the first
    `break` value, and `!` when nothing breaks out of it. Every `break` of one loop must give the same type. A
    `while` or `for` can end by its condition or its items running out, so it always gives back `()` and takes no
    value: `break 1` in a `while` or `for` is E0003, while a value-less `break` there is the ordinary `break ()`.
    A labeled `break` carries its value to the loop it names, which must be a `loop` when it carries a value. A
    `break`'s value is computed before the scopes it leaves are dropped, like a `return` value
    (`spec/memory-rules.md`, DR6).
11. **`while let`** (`while let pattern = value { ... }`) runs its body for as long as the value matches the
    pattern, and it is the `while` form of `if let`. The value is evaluated again before each pass. The pattern's
    bindings are visible only in the body and are dropped at the end of each pass, and the scrutinee follows the
    `if let` rules (`spec/memory-rules.md`, MV8). The loop ends when the value does not match, so it takes no `else`
    (E0001). It is a `while` for rules 8.9 and 8.10: a label names it, and a `break` with a value is E0003. An
    pattern that always matches is E0003, because the loop would never end (`let ... else` refuses its `else` on such a
    pattern for the same reason). Witnesses: `tests/m02_basics/unit/src/while_let.ct`
    (runs), `while_let_errors.ct` and `while_let_else.ct` (codes and lines), `tests/m05_ownership/unit/src/while_let_moves.ct`
    (runs, drops per pass), and `while_let_moves_errors.ct` (a moved scrutinee is E0104).
12. **Struct update and rest.** After a struct literal's fields, `..` followed by an expression is a base
    (`Pair { left: 1, ..other }`, `spec/struct-update.md`, SU1): it is the last item, with no separator after it, at
    most one (E0013), and no field after it (E0014). In a pattern the same token is the rest (`spec/rest-patterns.md`).
    A struct literal's `..` is recognized by the token after its `{`, so `Pair { ..p }` is a literal with a base.

## 9. What the parser does not decide

Name resolution, which paths are variants versus fields, whether a pattern identifier is a binding, mutability,
conventions, exhaustiveness, and everything in `memory-rules.md` are later phases. The parser's only job is to produce a
syntax tree that keeps spans and the line-break flags above, and to report E0001 for anything outside this grammar.

**Recovery.** After E0001 the parser goes on and reports every error in the file. An item it cannot read is skipped to the
next item keyword at the start of a line (the stretch is recorded in `File::unparsed`); a statement it cannot read is
skipped to the end of its line or the block's `}`, and the statements around it are kept. Two unfinished expressions are
kept rather than skipped, so the statement keeps what was read: a dot with no member name (`p.` followed by `;`, `}`, or a
line that cannot continue it) is kept as `p`, and a call whose argument list stops at a later line that cannot start an
expression (`f(a,` and then a `let`) is kept with the arguments read. Each is still one E0001. A call cut off by the
block's own `}` is dropped with its statement. Tests: `a_dangling_dot_keeps_its_receiver` and
`an_unclosed_call_is_kept_with_the_arguments_read` (`crates/carrot_syntax/src/parser/mod.rs`). The typed program of such a
tree is never run; it only answers tool queries (`spec/query.md`, QL10).

### C function-pointer types (CF1)

`CFunctionType = "c" "fn" "(" [ Type { "," Type } [ "," "..." ] ] ")" [ ":" Type ] ;`
This form always denotes the target C ABI.

### C record layouts (CU1–CU3)

`UnionItem = [ "priv" ] "union" IDENT ":" "C" "{" { FieldDecl } "}" ;`
`union` is contextual at item start. A packed struct combines the `C` declaration marker with
`repr(packed)` or `repr(packed(N))`. The removed `repr(C...)` form is E0164.


Marker-layout witnesses: `tests/m08_modules/c_layout_marker.ct`, `c_layout_marker_invalid.ct`, and
`c_layout_removed.ct`; parser tests in `parser::c_layout_tests` and formatter test
`c_layout_markers_are_preserved_with_order_and_packing` pin lowering, diagnostics, and spelling.
