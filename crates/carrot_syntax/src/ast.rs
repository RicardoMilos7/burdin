//! The syntax tree. It keeps spans for diagnostics and decides nothing about names or types.

use carrot_diag::Span;

#[derive(Clone, Debug)]
pub struct Ident {
    pub name: String,
    pub span: Span,
}

impl Ident {
    /// The empty first segment of an inferred variant path, `.Variant`: it stands for the leading dot, and its span
    /// is the dot's (`spec/target-typing.md`, TT13).
    pub fn inferred(span: Span) -> Ident {
        Ident { name: String::new(), span }
    }

    /// Whether this is the leading dot of an inferred variant path.
    pub fn is_inferred(&self) -> bool {
        self.name.is_empty()
    }
}

#[derive(Debug, Default, Clone)]
pub struct Tree {
    /// Module-level `#![...]` annotations written at the top of the file (e.g. `#![tag("slow")]`, `#![serial]`).
    pub annotations: Vec<Annotation>,
    pub items: Vec<Item>,
    pub uses: Vec<UseDecl>,
    /// `test` items. They are kept apart from the other items: only `carrot test` declares and checks them, so a
    /// normal build strips them from the program.
    pub tests: Vec<TestDecl>,
    /// `group "name" { ... }` nested test groups (issue #1228). Stripped from non-test builds like `tests`.
    pub groups: Vec<TestGroupDecl>,
    /// `bench` items, kept apart for the same reason: only `carrot bench` declares and checks them
    /// (`spec/bench.md`, BN1).
    pub benches: Vec<BenchDecl>,
    /// `fuzz` items (`spec/fuzz.md`, FZ1): declared by `carrot fuzz` and `carrot test` only.
    pub fuzzes: Vec<FuzzDecl>,
    /// The source of every item the parser could not read, from its first token to the token recovery stopped at.
    /// Such an item is not in the other fields, so a name it declares is missing from this tree; the query library
    /// uses these regions to keep the follow-on errors of such a name out of the report (`spec/check.md`, CK4).
    pub unparsed: Vec<Span>,
    /// The block of every function, method, and `test` body the file wrote, in source order. Code the compiler
    /// generates (derives, `error` declarations) is not listed. The query library uses these to tell a body edit,
    /// which only its own function can observe, from an edit to a declaration (`spec/query.md`, QL2).
    pub bodies: Vec<Span>,
}

/// `#[...] test "name" [(params)] { ... }` (and deprecated `test "name" [attrs] { ... }`): a test block.
#[derive(Debug, Clone)]
pub struct TestDecl {
    /// The text of the string after `test`.
    pub name: String,
    pub name_span: Span,
    /// The `#[...]` annotations written before `test` (issue #1217).
    pub annotations: Vec<Annotation>,
    /// The legacy attributes in `[...]` after the name, as written. Deprecated in favor of `#[...]`.
    pub attrs: Vec<TestAttr>,
    /// Span of the legacy `[...]` attribute list (including brackets), for deprecation warning & `carrot fix`.
    pub legacy_attrs_span: Option<Span>,
    /// Optional parameters on `test "name" (a: i32, mut t: TestContext) { ... }` (#1219, #1220, #1223, #1229, #1234).
    pub params: Vec<Param>,
    /// The function the test is compiled as.
    pub func: FnDecl,
    /// The test block itself, renamed `__carrot_test_N_body`. The wrapper in `func` calls it and prints the error
    /// before returning it (spec/errors.md, ERR9). `carrot test` declares both functions.
    pub body_func: FnDecl,
    pub span: Span,
}

/// `#[...] group "name" { ... }`: a nested test group holding tests, sub-groups, hooks, fixtures, and helpers
/// (issue #1228). `use` is disallowed inside a group and recorded in `uses` so sema reports it.
#[derive(Debug, Clone)]
pub struct TestGroupDecl {
    pub name: String,
    pub name_span: Span,
    pub annotations: Vec<Annotation>,
    pub tests: Vec<TestDecl>,
    pub groups: Vec<TestGroupDecl>,
    pub items: Vec<Item>,
    pub uses: Vec<UseDecl>,
    pub span: Span,
}

/// One attribute of a test item: `ignore`, `timeout(500)`, `should_panic`, `should_panic("text")`, `should_fail`,
/// or `differential`. The parser accepts any identifier with an optional integer or string value; names,
/// values, duplicates, and combinations are checked in `carrot_sema` (E0170).
#[derive(Debug, Clone)]
pub struct TestAttr {
    pub name: Ident,
    pub value: Option<TestAttrValue>,
}

/// `bench "name" { ... }`: one benchmark block, compiled as an ordinary function with no parameters that returns
/// nothing (`spec/bench.md`, BN1). A benchmark has no attributes in this stage.
#[derive(Debug, Clone)]
pub struct BenchDecl {
    /// The text of the string after `bench`.
    pub name: String,
    pub name_span: Span,
    /// The function the benchmark is compiled as: `__carrot_bench_N`.
    pub func: FnDecl,
    pub span: Span,
}

/// `fuzz name(data: [u8]) { ... }`: one fuzz target, compiled as the function `__carrot_fuzz_<name>` with the
/// parameters and body as written (`spec/fuzz.md`, FZ1).
#[derive(Debug, Clone)]
pub struct FuzzDecl {
    /// The target's name, as `carrot fuzz` selects it.
    pub name: String,
    pub name_span: Span,
    /// The function the target is compiled as.
    pub func: FnDecl,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum TestAttrValue {
    Int(u128),
    Str(String),
}

#[derive(Debug, Clone)]
pub enum Item {
    Fn(FnDecl),
    /// `fn Type.name(self, ...) { ... }`: an extension method (`spec/extensions.md`). The receiver type is
    /// resolved in the declaring module; the function itself is an ordinary one whose first parameter is
    /// `self`.
    Extension(ExtensionDecl),
    Const(ConstDecl),
    Struct(StructDecl),
    Enum(EnumDecl),
    /// `error enum ...`: lowered to an ordinary enum plus generated impls by `crate::error_item`, so later stages
    /// never see this variant (spec/errors.md).
    ErrorEnum(ErrorEnumDecl),
    TypeAlias(TypeAliasDecl),
    Impl(ImplBlock),
    Interface(InterfaceDecl),
    Extern(ExternBlock),
    /// `extern "C" fn ... { ... }`: a Carrot function exported with the C ABI (issue #489).
    ExternFn(ExternFnDecl),
    /// `const assert(cond, "message")` at module level (`spec/const-eval.md`, CE13).
    ConstAssert(ConstAssert),
    /// `annotation Name on field { ... }`: a declared annotation (`spec/reflection.md`, RFL16).
    Annotation(AnnotationDecl),
}

/// `annotation Name on t1, t2 requires A conflicts B { field: Ty = default }`: an annotation, the data a
/// declaration can carry and reflection reads (`spec/reflection.md`, RFL16-RFL18). `annotation`, `on`, `requires`,
/// and `conflicts` are contextual words, not keywords.
#[derive(Debug, Clone)]
pub struct AnnotationDecl {
    pub is_priv: bool,
    pub is_repeatable: bool,
    pub name: Ident,
    /// The positions it may be written on (`struct`, `enum`, `field`, `variant`, `fn`, `interface`, `test`, `group`, `module`, `param`); empty means all.
    pub targets: Vec<Ident>,
    /// The annotations a declaration that carries this one must also carry.
    pub requires: Vec<Ident>,
    /// The annotations a declaration that carries this one must not carry.
    pub conflicts: Vec<Ident>,
    /// The value type: a struct with the annotation's name and fields, which `get` returns.
    pub value: StructDecl,
    /// The default of each field, parallel to `value.fields`; a field without one must be given.
    pub defaults: Vec<Option<Expr>>,
    pub span: Span,
}

/// `#[Name]` or `#[Name(args)]`: one annotation written on a declaration (`spec/reflection.md`, RFL17). The
/// arguments are written like a call's (`spec/arguments.md`).
#[derive(Debug, Clone)]
pub struct Annotation {
    pub name: Ident,
    pub args: Vec<Arg>,
    pub span: Span,
}

/// `fn Type.name(self, ...)`: an extension method. `func` holds the signature and body exactly as an ordinary
/// function's; `recv` is the receiver type written before the method name, including the type parameters the
/// receiver declares (`fn List<T>.sum(self)`).
#[derive(Debug, Clone)]
pub struct ExtensionDecl {
    pub recv: Type,
    pub func: FnDecl,
}

#[derive(Debug, Clone)]
pub struct ExternFnDecl {
    pub abi: String,
    pub abi_span: Span,
    pub decl: FnDecl,
}

/// `use a.b.c`, `use a.b as x`, or `use a.b.{c, d}`. In a package's root module a `use` also re-exports what it
/// imports, unless it is `priv use`.
#[derive(Debug, Clone)]
pub struct UseDecl {
    pub is_priv: bool,
    /// The module or item path, without the imported names of a brace list.
    pub path: Vec<Ident>,
    /// The name after `as`.
    pub alias: Option<Ident>,
    /// The names of a `.{...}` list.
    pub items: Vec<Ident>,
    pub span: Span,
}

/// `extern "C" { fn ... }`: C functions the program calls, declared without a body.
#[derive(Debug, Clone)]
pub struct ExternBlock {
    pub abi: String,
    pub abi_span: Span,
    pub is_priv: bool,
    pub decls: Vec<FnDecl>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct FieldDecl {
    pub is_priv: bool,
    pub name: Ident,
    pub ty: Type,
    /// The `#[...]` annotations written before the field (RFL17).
    pub annotations: Vec<Annotation>,
}

#[derive(Debug, Clone)]
pub struct StructDecl {
    pub is_priv: bool,
    /// The `#[...]` annotations written before the declaration (RFL17).
    pub annotations: Vec<Annotation>,
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    /// `repr(C)`: the struct has the C layout and crosses the C ABI by value.
    pub repr_c: bool,
    /// A C union: every member starts at byte zero.
    pub is_union: bool,
    /// Maximum member alignment, for a packed C record.
    pub packed: Option<u64>,
    pub derives: Vec<Type>,
    pub fields: Vec<FieldDecl>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum VariantKind {
    Unit,
    Tuple(Vec<Type>),
    Struct(Vec<FieldDecl>),
}

#[derive(Debug, Clone)]
pub struct Variant {
    /// The `#[...]` annotations written before the variant (RFL17).
    pub annotations: Vec<Annotation>,
    pub default_span: Option<Span>,
    pub name: Ident,
    pub kind: VariantKind,
}

#[derive(Debug, Clone)]
pub struct EnumDecl {
    pub is_priv: bool,
    /// The `#[...]` annotations written before the declaration (RFL17).
    pub annotations: Vec<Annotation>,
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub derives: Vec<Type>,
    pub variants: Vec<Variant>,
    pub span: Span,
}

/// `error enum Name { Variant(payload) from "message", ... }`: an enum whose variants carry a required message
/// template and an optional `from` conversion (spec/errors.md, ERR1).
#[derive(Debug, Clone)]
pub struct ErrorEnumDecl {
    pub is_priv: bool,
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub derives: Vec<Type>,
    pub variants: Vec<ErrorVariant>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ErrorVariant {
    pub name: Ident,
    pub kind: VariantKind,
    /// The `from` marker, when written. Its span is where a diagnostic about the conversion is reported.
    pub from: Option<Span>,
    /// The message template: a string literal with `{...}` placeholders that name the payload fields.
    pub message: Vec<InterpPart>,
    /// The span of the whole message string literal.
    pub message_span: Span,
}

#[derive(Debug, Clone)]
pub struct TypeAliasDecl {
    pub is_priv: bool,
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub ty: Type,
    pub span: Span,
}

/// `interface Name requires A + B { fn ...  fn ... { default body } }`.
#[derive(Debug, Clone)]
pub struct InterfaceDecl {
    pub is_priv: bool,
    /// The `#[...]` annotations written before the declaration (RFL17).
    pub annotations: Vec<Annotation>,
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub requires: Vec<Type>,
    /// `type Name` entries: the associated types every implementation must bind
    /// (`spec/associated-types.md`, AT1).
    pub associated: Vec<AssocTypeDecl>,
    pub methods: Vec<InterfaceFn>,
    pub span: Span,
}

/// `type Name` in an interface body: the name of an associated type. Stage 1 gives it no bound and no default
/// (`spec/associated-types.md`, AT1).
#[derive(Debug, Clone)]
pub struct AssocTypeDecl {
    pub name: Ident,
    /// `type Iter: Iterator<T>`: what every binding must implement, and what a projection of it may be used as
    /// (`spec/associated-types.md`, AT1).
    pub bounds: Vec<Type>,
    pub span: Span,
}

/// `type Name = Ty` in an impl block: the type an implementation binds the interface's associated type to
/// (`spec/associated-types.md`, AT2).
#[derive(Debug, Clone)]
pub struct AssocBinding {
    pub name: Ident,
    pub ty: Type,
    pub span: Span,
}

/// A method of an interface. A method with a body is a default method; otherwise `decl.body` is empty and
/// `has_body` is false.
#[derive(Debug, Clone)]
pub struct InterfaceFn {
    pub decl: FnDecl,
    pub has_body: bool,
}

/// `Type { fn ... }` or `Type: Interface { fn ... }`.
#[derive(Debug, Clone)]
pub struct ImplBlock {
    /// Written `unsafe Type: Send { }`: the programmer promises what the compiler cannot check
    /// (`spec/shared.md`, SH5). Only the `Send` and `Sync` markers take it.
    pub is_unsafe: bool,
    pub ty: Type,
    pub interface: Option<Type>,
    pub where_clause: Vec<WherePred>,
    /// `type Name = Ty`: the associated type bindings of an interface implementation
    /// (`spec/associated-types.md`, AT2).
    pub assoc: Vec<AssocBinding>,
    pub methods: Vec<FnDecl>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct ConstDecl {
    pub is_priv: bool,
    /// Whether the declaration is a `const`, or a `static` (immutable or `static mut`), spec/globals.md.
    pub kind: ConstKind,
    pub name: Ident,
    pub ty: Type,
    pub value: Expr,
    pub span: Span,
}

/// The keyword of a module-level value declaration (`spec/globals.md`, GL1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConstKind {
    /// `const NAME: T = expr`: a value copied into each use.
    Const,
    /// `static NAME: T = expr`: one value for the whole program, read-only.
    Static,
    /// `static mut NAME: T = expr`: one value for the whole program, written in `unsafe` code.
    StaticMut,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Convention {
    /// No marker: a read-only borrow before edition 2027, and an owned (or `Copy`) value from edition 2027 on
    /// (`spec/reference-parameters.md`, BP1).
    Read,
    Mut,
    Own,
    /// `&self`: the shared-borrow receiver of edition 2027 (BP4). Only a `self` parameter carries it; a named
    /// parameter spells a borrow in its type (`x: &T`).
    Ref,
    /// `&mut self`: the exclusive-borrow receiver of edition 2027 (BP4).
    RefMut,
}

#[derive(Debug, Clone)]
pub struct FnDecl {
    pub is_priv: bool,
    pub is_unsafe: bool,
    /// `blocking fn`: an `extern` function that may block its thread, so a task's call runs it on a helper thread
    /// (`spec/io.md`, IO4). Only an `extern "C"` declaration may carry it.
    pub is_blocking: bool,
    pub name: Ident,
    pub generics: Vec<GenericParam>,
    pub params: Vec<Param>,
    /// `...` after the named parameters of an `extern` declaration.
    pub is_vararg: bool,
    pub ret: Option<Type>,
    pub where_clause: Vec<WherePred>,
    /// The body, read through [`LazyBlock`]: a tree loaded from a library decodes it the first time it is used.
    pub body: LazyBlock,
    /// `false` for a declaration without a body: an `extern` function, an interface method that is only declared,
    /// or a free function or extension method written for the tools, such as `fn List<T>.push(mut self, own x: T)`
    /// in `std/src/builtins.ct`, the signature of a compiler-provided method (`spec/stdlib.md`). In a program, the
    /// last two are an error.
    pub has_body: bool,
    /// `const NAME: Ty = expr` in an interface, an impl block, or a derive: an associated constant
    /// (`spec/associated-types.md`, AT8). It is held as a function with no parameters whose body is the initializer,
    /// and is read as `Type.NAME`, without a call.
    pub is_const: bool,
    /// `where valid_route(PATH)`: the `bool` const expressions a call's const arguments must make true, checked at
    /// each call (`spec/const-generics.md`, CG11).
    pub preds: Vec<Expr>,
    /// The `#[...]` annotations written before a free function (RFL17).
    pub annotations: Vec<Annotation>,
    pub span: Span,
}

impl FnDecl {
    /// Whether the compiler wrote this function from a declaration (`derives (Debug)`, an `error` declaration): every
    /// token of generated text carries one span. Generated text is written in the pre-2027 parameter forms whatever
    /// the edition of the package, so edition rules about those forms do not apply to it
    /// (`spec/reference-parameters.md`, BP12).
    pub fn is_generated(&self) -> bool {
        self.name.span == self.body.span() || self.params.iter().any(|p| p.span == self.name.span)
    }
}

#[derive(Debug, Clone)]
pub struct GenericParam {
    pub name: Ident,
    pub bounds: Vec<Type>,
    /// `const N: usize`: a const generic parameter and its integer type (`spec/const-generics.md`, CG1). Such a
    /// parameter has no bounds.
    pub const_ty: Option<Type>,
    /// `A: Allocator = Global`: the type a use of the type may leave out (`spec/allocators.md`, AL5). Only a
    /// struct's or enum's type parameters take one.
    pub default: Option<Type>,
    /// The hidden parameter of an `impl I` parameter (`spec/existentials.md`, AN4). Its name is not written, so a call
    /// cannot give it a type argument (`spec/arguments.md`, TA4).
    pub hidden: bool,
}

#[derive(Debug, Clone)]
pub struct WherePred {
    pub ty: Type,
    pub bounds: Vec<Type>,
}

#[derive(Debug, Clone)]
pub enum ParamKind {
    SelfParam,
    Named { name: Ident, ty: Type },
}

#[derive(Debug, Clone)]
pub struct Param {
    /// The `#[...]` annotations written before a parameter (e.g. `#[values(1, 2)]`, `#[use_fixture("db")]`, `#[gen(...)]`).
    pub annotations: Vec<Annotation>,
    pub convention: Convention,
    /// The words that spell the convention (`mut`, `own`, `&`, or `&mut` through its `self`): empty where `convention`
    /// is [`Convention::Read`] and nothing is written. A suggestion deletes or rewrites it.
    pub convention_span: Span,
    pub kind: ParamKind,
    /// `= expr` after the type: the value a call may omit (`spec/arguments.md`, AG1). The checker validates it;
    /// a `self` parameter cannot have one.
    pub default: Option<Expr>,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct PathSegment {
    pub name: Ident,
    pub args: Vec<Type>,
}

/// The capability family of a closure type (`Fn`, `FnMut`, `FnOnce`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FnKind {
    /// A nullable C ABI function pointer.
    C,
    /// A variadic C ABI function pointer.
    CVariadic,
    Fn,
    FnMut,
    FnOnce,
}

#[derive(Debug, Clone)]
pub enum TypeKind {
    Path(Vec<PathSegment>),
    /// `any Interface`: the owned boxed existential (spec/existentials.md).
    Any(Box<Type>),
    /// `impl Interface`. Only a parameter list accepts it; the parser turns it into a hidden generic parameter,
    /// so anywhere else it reaches the checker as written and is rejected (spec/existentials.md, AN4).
    Impl(Box<Type>),
    /// `Fn(A, B): R`, `FnMut(A): R`, or `FnOnce(): R`.
    Fn {
        kind: FnKind,
        params: Vec<Type>,
        ret: Option<Box<Type>>,
    },
    SelfType,
    /// `Self.Name` or `<T as Interface>.Name`: a projection onto an interface's associated type
    /// (`spec/associated-types.md`, AT3). The shorthand `T.Name`, where `T` is a type parameter or a type path,
    /// is parsed as a [`TypeKind::Path`] and reinterpreted as a projection in `carrot_sema`.
    Projection(Box<ProjectionType>),
    Unit,
    Tuple(Vec<Type>),
    Array(Box<Type>, Box<Expr>),
    /// A value written where a type argument goes: `Matrix<f64, 2, 3>` or `Matrix<f64, { N + 1 }, C>`
    /// (`spec/const-generics.md`, CG3). A bare name stays a `Path`: whether it is a type or a constant is decided
    /// by name resolution.
    Const(Box<Expr>),
    Slice(Box<Type>),
    Ref {
        mutable: bool,
        ty: Box<Type>,
    },
    Never,
    /// `_`: a type placeholder inferred from context in local annotations and explicit type arguments.
    Infer,
}

/// The payload of [`TypeKind::Projection`], boxed so a type stays small.
#[derive(Debug, Clone)]
pub struct ProjectionType {
    /// The type the projection starts from (`Self`, or the left of `as`).
    pub self_ty: Box<Type>,
    /// The interface after `as`, when the projection is qualified.
    pub iface: Option<Box<Type>>,
    pub name: Ident,
}

#[derive(Debug, Clone)]
pub struct Type {
    pub kind: TypeKind,
    pub span: Span,
}

/// One parsed file. A file of a compiled library is decoded from its encoded form the first time anything reads it
/// (`spec/ctlib.md`, CL8), so the modules a program never uses are never decoded. It reads as its [`Tree`] through
/// `Deref`.
pub struct File {
    tree: std::sync::OnceLock<Tree>,
    pending: Option<PendingFile>,
    /// The items decoded alone by [`File::item`].
    alone: std::sync::OnceLock<Box<[std::sync::OnceLock<Item>]>>,
}

/// The encoded form of a [`File`] that has not been decoded: what a [`PendingBlock`] is for a body.
#[derive(Clone, Copy)]
pub struct PendingFile {
    pub bytes: &'static [u8],
    pub file: carrot_diag::FileId,
    pub decode: fn(&'static [u8], carrot_diag::FileId) -> Tree,
    /// How many items the file has.
    pub item_count: fn(&'static [u8], carrot_diag::FileId) -> usize,
    /// Decodes one item of the file.
    pub decode_item: fn(&'static [u8], carrot_diag::FileId, usize) -> Item,
}

impl File {
    /// A file that is decoded when first read.
    pub fn pending(pending: PendingFile) -> File {
        File { tree: std::sync::OnceLock::new(), pending: Some(pending), alone: Default::default() }
    }

    /// Item `index` of the file. In a file that has not been decoded, only that item is. It is then a value of its
    /// own, apart from the one in the tree a later read of the whole file makes.
    pub fn item(&self, index: usize) -> Option<&Item> {
        let Some(pending) = self.pending.filter(|_| !self.is_decoded()) else { return self.items.get(index) };
        let alone = self.alone.get_or_init(|| {
            let count = (pending.item_count)(pending.bytes, pending.file);
            std::iter::repeat_with(Default::default).take(count).collect()
        });
        alone.get(index).map(|item| item.get_or_init(|| (pending.decode_item)(pending.bytes, pending.file, index)))
    }

    /// The items [`File::item`] decoded alone, with their numbers.
    pub fn items_alone(&self) -> impl Iterator<Item = (usize, &Item)> {
        self.alone.get().into_iter().flatten().enumerate().filter_map(|(i, item)| Some((i, item.get()?)))
    }

    /// Whether the file has been decoded (or never needed decoding).
    pub fn is_decoded(&self) -> bool {
        self.tree.get().is_some()
    }

    pub fn into_tree(mut self) -> Tree {
        std::mem::take(&mut *self)
    }

    fn get(&self) -> &Tree {
        self.tree.get_or_init(|| {
            let pending = self.pending.expect("a file without a tree has its encoded form");
            (pending.decode)(pending.bytes, pending.file)
        })
    }
}

impl From<Tree> for File {
    fn from(tree: Tree) -> File {
        File { tree: tree.into(), pending: None, alone: Default::default() }
    }
}

impl Default for File {
    fn default() -> File {
        Tree::default().into()
    }
}

impl std::ops::Deref for File {
    type Target = Tree;
    fn deref(&self) -> &Tree {
        self.get()
    }
}

impl std::ops::DerefMut for File {
    fn deref_mut(&mut self) -> &mut Tree {
        self.get();
        self.tree.get_mut().expect("decoded just above")
    }
}

impl Clone for File {
    fn clone(&self) -> File {
        File { tree: self.tree.clone(), pending: self.pending, alone: Default::default() }
    }
}

impl std::fmt::Debug for File {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.get().fmt(f)
    }
}

#[derive(Debug, Clone)]
pub struct Block {
    pub stmts: Vec<Stmt>,
    pub span: Span,
}

/// A function body that may still be encoded (`spec/ctlib.md`, CL8). A parsed body is ready; a body loaded from a
/// library is decoded by its `decode` function the first time anything reads it, so the bodies a build never checks
/// are never decoded. It reads as a [`Block`] through `Deref`, so code that uses a body does not change.
pub struct LazyBlock {
    cell: std::sync::OnceLock<Block>,
    pending: Option<PendingBlock>,
    /// The block's span, known without decoding it.
    span: Span,
}

/// The encoded form of a [`LazyBlock`] that has not been decoded: its bytes, the file its spans take, and the
/// decoder. The bytes are `'static` because only a library compiled into the compiler is read lazily.
#[derive(Clone, Copy)]
pub struct PendingBlock {
    pub bytes: &'static [u8],
    pub file: carrot_diag::FileId,
    pub decode: fn(&'static [u8], carrot_diag::FileId) -> Block,
}

impl LazyBlock {
    /// A body that is decoded when first read.
    pub fn pending(pending: PendingBlock, span: Span) -> LazyBlock {
        LazyBlock { cell: std::sync::OnceLock::new(), pending: Some(pending), span }
    }

    /// The span of the block, without decoding it.
    pub fn span(&self) -> Span {
        match self.cell.get() {
            Some(block) => block.span,
            None => self.span,
        }
    }

    /// Whether the body has been decoded (or never needed decoding).
    pub fn is_decoded(&self) -> bool {
        self.cell.get().is_some()
    }

    /// The body, decoding it on the first call.
    pub fn get(&self) -> &Block {
        self.cell.get_or_init(|| {
            let pending = self.pending.expect("a lazy block without a value has its encoded form");
            (pending.decode)(pending.bytes, pending.file)
        })
    }
}

impl From<Block> for LazyBlock {
    fn from(block: Block) -> LazyBlock {
        let span = block.span;
        let cell = std::sync::OnceLock::new();
        let _ = cell.set(block);
        LazyBlock { cell, pending: None, span }
    }
}

impl std::ops::Deref for LazyBlock {
    type Target = Block;
    fn deref(&self) -> &Block {
        self.get()
    }
}

impl std::ops::DerefMut for LazyBlock {
    fn deref_mut(&mut self) -> &mut Block {
        self.get();
        self.cell.get_mut().expect("decoded just above")
    }
}

impl Clone for LazyBlock {
    fn clone(&self) -> LazyBlock {
        match self.cell.get() {
            Some(block) => LazyBlock::from(block.clone()),
            None => LazyBlock { cell: std::sync::OnceLock::new(), pending: self.pending, span: self.span },
        }
    }
}

impl std::fmt::Debug for LazyBlock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.get().fmt(f)
    }
}

#[derive(Debug, Clone)]
// `Let` holds its whole `Pattern` inline, and a struct pattern's `..` span (spec/rest-patterns.md, RP3) made that
// pattern larger than the expression variant. Boxing every `let` pattern would cost more than the size difference.
#[allow(clippy::large_enum_variant)]
pub enum Stmt {
    Let { pattern: Pattern, ty: Option<Type>, init: Expr, else_block: Option<Block>, span: Span },
    Expr(Expr),
}

#[derive(Debug, Clone)]
pub enum PatternKind {
    Wild,
    /// A plain identifier: a binding, or a unit variant or constant in scope (decided by name resolution).
    Binding {
        name: Ident,
        mutable: bool,
    },
    Tuple(Vec<Pattern>),
    Lit(LitPat),
    /// An inclusive range `lo..=hi`.
    Range(LitPat, LitPat),
    /// A path with more than one segment, such as `Shape.Circle`. An inferred variant `.Circle` is the path whose first
    /// segment is `Ident::inferred` (the same for `TupleStruct` and `Struct`).
    Path(Vec<Ident>),
    /// `Path(p, ...)`, such as `Some(v)`.
    TupleStruct(Vec<Ident>, Vec<Pattern>),
    /// `Path { field, field: p, ... }`, with the span of its `..` when the pattern has one (`spec/rest-patterns.md`,
    /// RP3): the fields it does not name are then ignored.
    Struct(Vec<Ident>, Vec<FieldPat>, Option<Span>),
    Or(Vec<Pattern>),
    At(Ident, Box<Pattern>),
    /// `Type.{name}(p)` or `.{name}(p)`: the variant whose name is the compile-time string `name`, with its payload
    /// bound as `p`, whose fields are read with `p.{field}` (`spec/reflection.md`, RFL13). `None` for `_`.
    ReflectVariant {
        path: Vec<Ident>,
        name: Box<Expr>,
        binding: Option<Ident>,
    },
    /// A `..` rest element: an element of a tuple, tuple-variant, or array or slice pattern, which stands for the
    /// elements the pattern does not name (`spec/rest-patterns.md`). The type checker turns it into wildcards. A
    /// `..name` binds the elements it stands for, which only an array or slice pattern may do (`spec/array-patterns.md`,
    /// AP6).
    Rest(Option<Ident>),
    /// `[p, ..., q]`: an array or slice pattern (`spec/array-patterns.md`). Its elements are patterns or rest elements.
    Slice(Vec<Pattern>),
    /// `name: T` or `_: T`, the whole pattern of a `match` arm: the arm runs when the `any I` scrutinee holds exactly a
    /// `T`, and `name` owns the value moved out of the box (`spec/existentials.md`, AN15).
    Typed {
        name: Option<Ident>,
        ty: Type,
    },
}

#[derive(Clone, Debug)]
pub enum LitPat {
    Int { value: u128, negative: bool },
    Char(char),
    Str(String),
    Bool(bool),
}

#[derive(Debug, Clone)]
pub struct FieldPat {
    pub name: Ident,
    /// `None` for the shorthand `name` (meaning `name: name`).
    pub pattern: Option<Pattern>,
}

#[derive(Debug, Clone)]
pub struct Pattern {
    pub kind: PatternKind,
    pub span: Span,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BinOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    BitOr,
    BitXor,
    BitAnd,
    Shl,
    Shr,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnOp {
    Neg,
    Not,
    Deref,
    Ref,
    RefMut,
}

#[derive(Debug, Clone)]
pub struct Arg {
    /// The parameter name of a named argument (`f(name: value)`), or `None` for a positional one
    /// (`spec/arguments.md`, AG4).
    pub name: Option<Ident>,
    /// The call-site `mut` marker.
    pub mut_marker: bool,
    /// An argument the compiler wrote into a lowered call (a desugaring, an operator, a derive), not one the program
    /// wrote: the edition 2027 call-site forms of `spec/reference-parameters.md` (BP3) apply only to written ones.
    pub synthetic: bool,
    /// The `mut` token, when the marker is written; diagnostics suggest removing it (E0115).
    pub mut_span: Option<Span>,
    pub expr: Expr,
}

#[derive(Debug, Clone)]
pub enum ExprKind {
    Int(u128),
    Float(String),
    Char(char),
    Str(String),
    /// A string literal with `{...}` placeholders (spec/format.md).
    Interp(Vec<InterpPart>),
    Bool(bool),
    Unit,
    /// `name`, or a type path with generic arguments (`List<i32>`), which only means something as the left side
    /// of an associated call or a variant path (grammar rule 8.2).
    Name {
        name: Ident,
        args: Vec<Type>,
    },
    SelfValue,
    Tuple(Vec<Expr>),
    Array(Vec<Expr>),
    ArrayRepeat(Box<Expr>, Box<Expr>),
    Block(Block),
    UnsafeBlock(Block),
    If {
        cond: Box<Expr>,
        then_block: Block,
        else_expr: Option<Box<Expr>>,
    },
    While {
        cond: Box<Expr>,
        body: Block,
    },
    /// `while let pattern = scrutinee { body }`: a `while` that repeats while the scrutinee matches the pattern
    /// (`spec/grammar.md`, rule 8.11). The pattern binds in the body only, as with `if let`.
    WhileLet {
        pattern: Pattern,
        scrutinee: Box<Expr>,
        body: Block,
    },
    Loop(Block),
    For {
        pattern: Pattern,
        iter: Box<Expr>,
        /// `for x in mut xs`: iterates `xs.iter_mut()`, yielding writable element views (IT15).
        mutable: bool,
        body: Block,
    },
    Return(Option<Box<Expr>>),
    /// `'label: loop`, `'label: while`, or `'label: for`: a loop that `break 'label` and `continue 'label` name
    /// (spec/grammar.md, rule 8.9). The parser admits only a loop as the body.
    Labeled {
        label: Ident,
        body: Box<Expr>,
    },
    /// `break`, `break 'label`, or `break value`: leave the loop with that label, giving it `value`. Only a
    /// `loop` takes a value (`spec/grammar.md`, rule 8.10).
    Break {
        label: Option<Ident>,
        value: Option<Box<Expr>>,
    },
    /// `continue`, or `continue 'label` to go on with the loop with that label.
    Continue(Option<Ident>),
    Assign(Box<Expr>, Box<Expr>),
    /// `place op= value`, with the binary operator `op` (`spec/compound-assignment.md`, CA1).
    CompoundAssign(BinOp, Box<Expr>, Box<Expr>),
    Binary(BinOp, Box<Expr>, Box<Expr>),
    Unary(UnOp, Box<Expr>),
    Cast(Box<Expr>, Type),
    Range {
        lo: Box<Expr>,
        hi: Box<Expr>,
        inclusive: bool,
    },
    OrElse(Box<Expr>, Box<Expr>),
    Try(Box<Expr>),
    Field(Box<Expr>, Ident),
    /// `recv.{name}`: a field chosen by a compile-time string, for derive bodies and a `for` over
    /// `Type.fields` (`spec/reflection.md`, RFL5).
    DynField(Box<Expr>, Box<Expr>),
    /// `recv.name<T>`: type arguments on a member, as in `x.downcast<Circle>()` (spec/existentials.md, AN6).
    TypeArgs(Box<Expr>, Vec<Type>),
    TupleField(Box<Expr>, u32, Span),
    Call(Box<Expr>, Vec<Arg>),
    Index(Box<Expr>, Box<Expr>),
    Match(Box<Expr>, Vec<MatchArm>),
    /// `assert_matches(value, pattern [if guard])` (#1218).
    AssertMatches {
        value: Box<Expr>,
        pattern: Pattern,
        guard: Option<Box<Expr>>,
    },
    /// `|a, b| body`, `|a: i32|: bool body`, or `|| body`.
    Closure {
        params: Vec<ClosureParam>,
        /// The return type after the closing `|`, if written.
        ret: Option<Type>,
        body: Box<Expr>,
    },
    /// `Path { field: value, ..base }`; the path is a type name or `Enum.Variant`. The type arguments, when written, are
    /// the segment's index and its arguments: `Shape<i32>.Rect { ... }` has `(0, [i32])` and `sh.Shape<i32>.Rect`
    /// has `(1, [i32])`. The base, when there is one, takes every field the literal does not name (`spec/struct-update.md`).
    StructLit(Vec<Ident>, Option<(usize, Vec<Type>)>, Vec<FieldInit>, Option<Box<Expr>>),
    /// `.name`: a name the expected type has (`spec/target-typing.md`, TT1 and TT6): a variant, a function value,
    /// or, as the callee of a `Call`, an associated function (`.new()`).
    Target(Ident),
    /// `.{ field: value, ..base }`: a struct literal whose type is the expected type (TT1, TT7, and the base as in
    /// `StructLit`).
    TargetStruct(Vec<FieldInit>, Option<Box<Expr>>),
    IfLet {
        pattern: Pattern,
        scrutinee: Box<Expr>,
        then_block: Block,
        else_expr: Option<Box<Expr>>,
    },
    /// `Type.{name} { ... }`: a literal of the variant of `Type` whose name is the compile-time string `name`
    /// (`spec/reflection.md`, RFL13). Its fields are written like a struct literal's, usually with a reflective
    /// `for` entry, and a tuple variant's fields are named `0`, `1`, ...
    ReflectLit {
        ty: Box<Expr>,
        name: Box<Expr>,
        fields: Vec<FieldInit>,
    },
    /// `@"text"` or `@r#"text"#`: the inline snapshot of an `assert_snapshot` call, a string literal without
    /// placeholders that `carrot test --bless` rewrites in place (`spec/test-runner.md`, "Snapshot tests").
    InlineSnapshot(String),
    /// `const assert(cond)` or `const assert(cond, "message")` written as a statement of a body: a compile-time
    /// assertion, evaluated per instance (`spec/const-eval.md`, CE13).
    ConstAssert(Box<ConstAssert>),
    /// The value of one written annotation: the initializer of the hidden constant the checker makes for it
    /// (`spec/reflection.md`, RFL17). The parser never produces it.
    AnnotationValue(Box<Annotation>),
}

/// A compile-time assertion (`spec/const-eval.md`, CE13): at module level an item, in a body a statement.
#[derive(Debug, Clone)]
pub struct ConstAssert {
    pub cond: Expr,
    /// The message, a string literal.
    pub message: Option<(String, Span)>,
    pub span: Span,
}

/// One piece of an interpolated string literal.
#[derive(Debug, Clone)]
pub enum InterpPart {
    Lit(String),
    Hole(Hole),
}

/// A `{arg:spec}` placeholder.
#[derive(Debug, Clone)]
pub struct Hole {
    pub arg: HoleArg,
    pub spec: FormatSpec,
    /// The placeholder including its braces.
    pub span: Span,
}

#[derive(Debug, Clone)]
pub enum HoleArg {
    /// `{}`: the next positional argument of a format call.
    Next,
    /// `{0}`: the positional argument at this index.
    Index(usize),
    /// `{name}`, `{a + b}`: any expression, evaluated where the string is.
    Expr(Box<Expr>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    /// Not written: left for text, right for numbers.
    Default,
    Left,
    Center,
    Right,
}

/// The type letter of a specifier: which interface formats the value, and the radix for integers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecKind {
    Display,
    Debug,
    LowerHex,
    UpperHex,
    Binary,
    Octal,
}

/// The parsed specifier after the `:` of a placeholder: `[[fill]align][+][#][0][width][.precision][type]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatSpec {
    pub fill: char,
    pub align: Align,
    pub plus: bool,
    pub alt: bool,
    pub zero: bool,
    pub width: Option<usize>,
    pub precision: Option<usize>,
    pub kind: SpecKind,
    pub span: Span,
}

impl FormatSpec {
    pub fn plain(span: Span) -> FormatSpec {
        FormatSpec {
            fill: ' ',
            align: Align::Default,
            plus: false,
            alt: false,
            zero: false,
            width: None,
            precision: None,
            kind: SpecKind::Display,
            span,
        }
    }

    /// Whether nothing but the interface is chosen, so the formatter keeps its default settings.
    pub fn is_default(&self) -> bool {
        self.fill == ' '
            && self.align == Align::Default
            && !self.plus
            && !self.alt
            && !self.zero
            && self.width.is_none()
            && self.precision.is_none()
            && matches!(self.kind, SpecKind::Display | SpecKind::Debug)
    }
}

/// One parameter of a closure: a pattern (an identifier, `_`, or a tuple pattern) and an optional type
/// (`|x: i32, (a, b)|`).
#[derive(Debug, Clone)]
pub struct ClosureParam {
    pub pattern: Pattern,
    pub ty: Option<Type>,
}

#[derive(Debug, Clone)]
pub struct FieldInit {
    pub name: Ident,
    /// `None` for the shorthand `name` (meaning `name: name`).
    pub value: Option<Expr>,
    /// `for f in Type.fields { .{f.name}: value }`: one field per item of an unrolled reflection loop
    /// (`spec/reflection.md`, RFL14). `name` is then the loop variable and `value` the value written for each item.
    pub each: Option<Box<EachField>>,
}

/// The loop of a reflective field initializer: `for <var> in <iter> { .{<name>}: <value> }` (RFL14).
#[derive(Debug, Clone)]
pub struct EachField {
    /// The reflection list: `Type.fields`, or the `fields` of a variant loop variable.
    pub iter: Expr,
    /// The compile-time field name in `.{...}`.
    pub name: Expr,
    /// The whole `for ...` entry.
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct MatchArm {
    /// `None` for the catch-all `else` arm.
    pub pattern: Option<Pattern>,
    pub guard: Option<Expr>,
    pub body: Expr,
    pub span: Span,
}

#[derive(Debug, Clone)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Span,
}

impl Expr {
    /// Expressions that end with a block and can stand as a statement without a value (`if`, `while`, ...).
    pub fn is_block_like(&self) -> bool {
        matches!(
            self.kind,
            ExprKind::Block(_)
                | ExprKind::UnsafeBlock(_)
                | ExprKind::If { .. }
                | ExprKind::IfLet { .. }
                | ExprKind::While { .. }
                | ExprKind::WhileLet { .. }
                | ExprKind::Loop(_)
                | ExprKind::For { .. }
                | ExprKind::Labeled { .. }
                | ExprKind::Match(..)
        )
    }
}
