//! The whole program, and the signatures the memory checks read.

use crate::defs::{EnumDef, StructDef};
use crate::lazy::LazyVec;
use crate::ops::FuncId;
use crate::tree::{Closure, Const, Expr, Function};
use crate::ty::Ty;
use carrot_diag::Span;

/// A type-checked program: the input of the memory checks and then of code generation.
#[derive(Debug)]
pub struct Program {
    /// What the program takes from a library is made when something reads it ([`LazyVec`]): the functions that are
    /// made are the ones the program can use, and only they have a checked body.
    pub functions: LazyVec<'static, Function>,
    /// The closure bodies, indexed by [`crate::tree::ExprKind::Closure`].
    pub closures: Vec<Closure>,
    pub consts: Vec<Const>,
    pub structs: LazyVec<'static, StructDef>,
    pub enums: LazyVec<'static, EnumDef>,
    /// One signature per function, in the same order as [`Program::functions`].
    pub signatures: LazyVec<'static, Signature>,
    /// The C functions the program calls, in the order of its `extern "C"` declarations.
    pub externs: Vec<ExternFn>,
    /// `None` when the program has no `main` (already reported).
    pub main: Option<FuncId>,
    /// The program's `test` blocks, in declaration order. Only `carrot test` fills this in; a normal build has
    /// none, because test items are stripped before checking.
    pub tests: Vec<TestEntry>,
    /// Process-level `#[before_all]` and `#[after_all]` lifecycle hooks (issue #1231).
    pub test_hooks: Vec<TestHookEntry>,
    /// Functions marked `#[no_mutate]` (or inside a `#![no_mutate]` module) for `carrot test --mutate` (#1226).
    pub no_mutate_funcs: Vec<FuncId>,
    /// The program's `bench` blocks, in declaration order. Only `carrot bench` fills this in; every other build
    /// has none, because bench items are stripped before checking (`spec/bench.md`, BN1).
    pub benches: Vec<BenchEntry>,
    /// The program's `fuzz` targets, in declaration order. `carrot fuzz` and `carrot test` fill this in; every
    /// other build strips them (`spec/fuzz.md`, FZ1).
    pub fuzzes: Vec<FuzzEntry>,
    /// The fuzz target a `carrot fuzz` build is for, an index into [`Program::fuzzes`]. Code generation gives it
    /// libFuzzer's entry point, `LLVMFuzzerTestOneInput`, instead of a `main` (FZ3).
    pub fuzz_target: Option<usize>,
    /// The function that stores every static's initial value, before `main` runs (`spec/globals.md`, GL1). `None`
    /// when the program declares no static. Code generation calls it from every entry point.
    pub static_init: Option<FuncId>,
    /// The interface instances an `any` type names, indexed by [`AnyRef::id`].
    pub any_ifaces: Vec<AnyIface>,
    /// One vtable per (concrete type, interface instance) the program boxes, indexed by `ExprKind::BoxAny`.
    pub any_vtables: Vec<AnyVTable>,
    /// The types with a runtime identity (boxed concrete types and downcast targets), indexed by their id.
    pub any_type_ids: Vec<Ty>,
    /// The files the compilation read besides the sources: what `embed` embedded, in the order they were first
    /// read. `--emit-deps` lists them.
    pub build_inputs: Vec<String>,
    /// One entry per concrete allocator type a container in the program stores, with the functions of its
    /// `Allocator` implementation (`spec/allocators.md`, AL4). Code generation allocates and frees a container's
    /// buffer through these.
    pub allocator_fns: Vec<AllocatorFns>,
    /// The standard library's default allocator type `Global`, when it declares one. A container value whose
    /// allocator became `Global` after substituting a type parameter stores nothing.
    pub global_alloc_ty: Option<Ty>,
    /// The functions whose compiled code the library archive holds (`spec/ctlib.md`, CL14), when the program was
    /// checked on top of a checked library.
    pub precompiled: Option<Precompiled>,
    /// The functions compile-time evaluation ran: their bodies, not only their signatures, are in what the program
    /// compiles to (`spec/ctlib.md`, CL16).
    pub evaluated: Vec<FuncId>,
    /// How many of the first constants belong to the packages that come with the compiler (`std` and the official
    /// ones).
    pub bundled_consts: usize,
    /// Per constant, whether it belongs to a package the program has only because the bundle of the official packages
    /// does (`spec/ctlib.md`, CL17): nothing the program uses can read it, so nothing evaluates it. Empty when there
    /// is none.
    pub extra_consts: Vec<bool>,
}

/// Which functions and statics of a [`Program`] belong to its checked libraries: the same ones, under the same names,
/// in every program with the same `layers` (`spec/ctlib.md`, CL14).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Precompiled {
    /// The libraries, in the order they were checked, each on top of the ones before it.
    pub layers: Vec<LibraryLayer>,
    /// The library each function belongs to (an index into `layers`), in the order of [`Program::functions`]: the one
    /// whose round checked its body, which for an instance of a generic function is the first that used it. Functions
    /// added later (the static initializer) are past its end and belong to the program.
    pub owners: Vec<Option<u32>>,
    /// Which of them are `priv`: a library may have one that nothing calls on this platform.
    pub private: Vec<bool>,
    /// The first `consts` entries of [`Program::consts`] are the libraries'.
    pub consts: usize,
}

impl Precompiled {
    /// The library function `index` belongs to.
    pub fn owner(&self, index: usize) -> Option<usize> {
        self.owners.get(index).copied().flatten().map(|layer| layer as usize)
    }
}

/// One library a program is checked on top of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LibraryLayer {
    pub package: String,
    /// The key its `.ctlib` file is stored under.
    pub key: String,
}

impl Program {
    /// The functions of `vtable` (an index into `any_vtables`): its own entries and those of the interfaces it can be
    /// converted to. They are called through the table, so a body that makes one reaches them all.
    pub fn vtable_functions(&self, vtable: usize) -> Vec<FuncId> {
        let table = &self.any_vtables[vtable];
        let mut out = table.entries.clone();
        for &sup in &table.supers {
            out.extend(self.vtable_functions(sup));
        }
        out
    }

    /// The functions of the `Allocator` implementation of `ty`, when a container stores an allocator of that type.
    /// No expression calls them: the container's own operations do (`spec/allocators.md`, AL4).
    pub fn allocator_functions(&self, ty: &Ty) -> Option<[FuncId; 3]> {
        let fns = self.allocator_fns.iter().find(|f| &f.ty == ty)?;
        Some([fns.allocate, fns.reallocate, fns.deallocate])
    }
}

/// The three functions of one type's `Allocator` implementation.
#[derive(Clone, Debug)]
pub struct AllocatorFns {
    pub ty: Ty,
    pub allocate: FuncId,
    pub reallocate: FuncId,
    pub deallocate: FuncId,
}

/// The vtable layout of one interface instance (`any I`), in the order of `spec/existentials.md`, AN2/AN11.
#[derive(Debug)]
pub struct AnyIface {
    /// The display name, such as `Shape` or `Store<i32>`.
    pub name: String,
    /// One slot per method, in vtable order. The receiver is `sig.params[0]`.
    pub methods: Vec<AnyMethod>,
    /// The interface instances this one requires, transitively (indexes of `any_ifaces`): the `any` it can be
    /// converted to (AN13). Each vtable of this interface ends with one pointer per entry.
    pub supers: Vec<usize>,
}

/// One vtable slot: the interface method's substituted signature. Every object-safe implementation matches it, so
/// one signature describes the slot for every boxed type.
#[derive(Clone, Debug)]
pub struct AnyMethod {
    pub name: String,
    pub sig: Signature,
    pub is_unsafe: bool,
}

/// One `(T, I)` vtable: the concrete type, its identity, and one function per interface method.
#[derive(Clone, Debug)]
pub struct AnyVTable {
    pub concrete: Ty,
    /// The concrete type's identity: an index into [`Program::any_type_ids`], shared by every interface.
    pub type_id: usize,
    /// The interface instance (an index into [`Program::any_ifaces`]).
    pub iface: usize,
    /// The concrete implementation of each slot of `iface`, in order.
    pub entries: Vec<FuncId>,
    /// The `(T, J)` vtable (an index into `any_vtables`) for each entry of the interface's `supers` (AN13).
    pub supers: Vec<usize>,
}

/// One `test "name" { ... }` block, compiled as the function `func`.
#[derive(Debug)]
pub struct TestEntry {
    pub name: String,
    /// The dotted path of the module the test is declared in, relative to its package (`geometry.shapes`). It is
    /// empty for the package's entry file (`src/main.ct`, `src/lib.ct`) and for a single-file target, so the full
    /// path of a test is `<module>.<name>`, or just `<name>` when the module is empty (spec/test-runner.md).
    pub module: String,
    /// The enclosing `group "name"` chain from outermost to innermost (issue #1228); empty for top-level tests.
    pub groups: Vec<String>,
    /// Where the test is declared: the span of its name, for `carrot test --list` and the reports.
    pub span: Span,
    /// The function the runner calls: the test body plus the wrapper that prints an `Err` before returning it.
    pub func: FuncId,
    /// The test's own body, `__carrot_test_N_body`: the function without the wrapper's output, which
    /// `carrot test --interpret` runs (spec/test-runner.md).
    pub body: FuncId,
    /// The validated attributes of the test item (spec/test-runner.md).
    pub attrs: TestAttrs,
}

/// Process-level `#[before_all]` or `#[after_all]` hook (issue #1231).
#[derive(Clone, Debug)]
pub struct TestHookEntry {
    pub kind: TestHookKind,
    /// Dotted module path of the scope (empty for package root).
    pub module: String,
    pub name: String,
    pub span: Span,
    pub func: FuncId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TestHookKind {
    BeforeAll,
    AfterAll,
}

/// A shared resource lock declared with `#[resource("name")]` or `#[resource("name", read: true)]` (#1221).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResourceLock {
    pub name: String,
    pub read: bool,
}

/// Serialization mode declared with `#[serial]` or `#[serial(within_module)]` (#1221, #1227).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SerialMode {
    pub within_module: bool,
    /// Where the serial requirement came from: `"test"`, `"group"`, `"module"`, or `"manifest"`.
    pub reason: String,
}

/// `#[should_not_compile(code: "...", message: "...")]` metadata (#1225).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShouldNotCompile {
    pub code: Option<String>,
    pub message: Option<String>,
    /// The source text of the test body to check independently.
    pub body_source: String,
    /// The enclosing module's source text (imports & declarations) needed to check the body.
    pub module_file: String,
}

/// One `bench "name" { ... }` block, compiled as the function `func` (`spec/bench.md`, BN1). One call of `func`
/// is one iteration of the measurement.
#[derive(Debug)]
pub struct BenchEntry {
    pub name: String,
    /// The dotted path of the module the bench is declared in, relative to its package, like a test's
    /// (`spec/test-runner.md`, "The full path").
    pub module: String,
    /// Where the bench is declared: the span of its name, for `carrot bench --list` and the reports.
    pub span: Span,
    /// The function the harness calls: the bench body, with no parameters and no result.
    pub func: FuncId,
}

/// One `fuzz` target (`spec/fuzz.md`).
#[derive(Debug)]
pub struct FuzzEntry {
    pub name: String,
    /// The dotted path of the module the target is declared in, relative to its package, like a test's.
    pub module: String,
    /// The span of the target's name.
    pub span: Span,
    /// The function `__carrot_fuzz_<name>(data: [u8])`.
    pub func: FuncId,
}

/// The runner-visible attributes of a test item. `carrot_sema` validates them; the driver reads them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestAttrs {
    /// `ignore`: do not run the test unless `--ignored` or `--include-ignored` is passed.
    pub ignore: bool,
    /// Optional reason from `#[ignore("reason")]` (issue #1217).
    pub ignore_reason: Option<String>,
    /// `timeout(ms)`: override the runner's per-test timeout; `0` means no limit.
    pub timeout_ms: Option<u64>,
    /// `should_panic[(message)]`: the test must abort with a panic, and `message` must appear on stderr.
    pub should_panic: bool,
    pub should_panic_message: Option<String>,
    /// `should_fail`: the test must return an error instead of passing.
    pub should_fail: bool,
    /// `#[tag("...")]` tags accumulated from module, enclosing groups, and the test itself (#1221).
    pub tags: Vec<String>,
    /// `#[resource("...")]` shared resource locks (#1221).
    pub resources: Vec<ResourceLock>,
    /// `#[serial]` or `#[serial(within_module)]` (#1221, #1227).
    pub serial: Option<SerialMode>,
    /// `#[only]` focus marker (#1221).
    pub only: bool,
    /// `#[retries(n)]` retry budget (#1222).
    pub retries: u64,
    /// `#[long]` skipped under `--short` (#1230).
    pub long: bool,
    /// `#[pass_env("VAR")]` variables forwarded into the test process (#1230).
    pub pass_env: Vec<String>,
    /// Runtime `#[only_if(env: ...)]` / `#[only_if(command: ...)]` (#1230).
    pub only_if_env: Vec<String>,
    pub only_if_command: Vec<String>,
    /// Runtime `#[skip_if(env: ...)]` / `#[skip_if(command: ...)]` (#1230).
    pub skip_if_env: Vec<String>,
    pub skip_if_command: Vec<String>,
    /// Compile-time `#[only_if(os/arch/feature)]` / `#[skip_if(...)]` skip reason (#1230).
    pub compile_skip_reason: Option<String>,
    /// `#[should_not_compile(...)]` (#1225).
    pub should_not_compile: Option<ShouldNotCompile>,
    /// `#[virtual_time]` (#1224).
    pub virtual_time: bool,
    /// `#[deterministic(seed: n)]` (#1224).
    pub deterministic_seed: Option<u64>,
    /// `#[property(cases: n)]` (#1223).
    pub property_cases: Option<u64>,
}

/// One `extern "C"` declaration. Its parameters are passed by value, as the C ABI expects.
#[derive(Debug)]
pub struct ExternFn {
    /// The symbol to link against: the name as written in the `extern` block.
    pub symbol: String,
    pub params: Vec<Ty>,
    pub ret: Ty,
    /// A C variadic function (`...` after the named parameters): a call may pass extra C-ABI values.
    pub vararg: bool,
    /// `blocking fn`: inside a task the call runs on a helper thread, so it does not stall a worker
    /// (`spec/io.md`, IO4).
    pub blocking: bool,
}

/// The checked bodies the memory checks read and annotate: a program's, or those of one library round
/// (`spec/ctlib.md`, CL11), whose signatures are the program's to come.
pub struct Bodies<'a> {
    pub functions: &'a mut LazyVec<'static, Function>,
    pub closures: &'a mut [Closure],
    pub consts: &'a [Const],
    pub structs: &'a LazyVec<'static, StructDef>,
    pub enums: &'a LazyVec<'static, EnumDef>,
    pub signatures: &'a mut LazyVec<'static, Signature>,
    pub any_ifaces: &'a [AnyIface],
}

/// The memory checks, for a stage that cannot call them by name: `carrot_check` comes after the one that checks the
/// libraries (`spec/ctlib.md`, CL11).
pub type MemoryCheck = fn(Bodies<'_>, &mut carrot_diag::Diagnostics);

#[derive(Clone, Debug)]
pub struct ParamSig {
    pub ty: Ty,
    /// The callee sees the caller's place: every parameter except an `own` one (a read-only or `mut` parameter,
    /// and every receiver except `own self`). Passed by address.
    pub by_ref: bool,
    /// A named `mut` parameter, which the call site writes as `f(mut x)`. (`mut self` needs no marker.)
    pub mut_param: bool,
    /// An `own` parameter (including `own self`): the callee takes ownership and drops the value.
    pub own: bool,
    /// Borrowed exclusively for the duration of the call (`mut` and `own` parameters, `mut self`), so no other
    /// argument of the same call may touch an overlapping place (EX1).
    pub exclusive: bool,
    /// The parameter's name as written, for named arguments (`spec/arguments.md`, AG4). `None` for `self` and
    /// for built-in functions and methods, which take no named arguments.
    pub name: Option<String>,
    /// The checked default value of a parameter written `name: Type = expr` (`spec/arguments.md`, AG1-AG3).
    /// `None` when the parameter is required. A default is a constant expression, so a call may insert it
    /// directly, and it may not mention a type parameter.
    pub default: Option<Expr>,
    /// How an edition 2027 parameter was written (`spec/reference-parameters.md`, BP14). The conventions above are
    /// the one internal meaning of every edition, so this field is ignored wherever signatures are compared; it
    /// only tells a call site written in edition 2027 which spelling the argument takes (BP3), and the origin check
    /// that a by-value parameter is owned (BP7).
    pub written: ParamSurface,
    /// How a call site of edition 2027 writes the argument (BP3), whatever edition declared the parameter: `&place` for
    /// a parameter that borrows shared (a read-only parameter whose type is not `Copy` and not a view, and every
    /// `&T`), `&mut place` for one that borrows exclusively (a `mut` parameter, and every `&mut T`), and the plain
    /// value otherwise (BP14).
    pub call_form: ArgForm,
}

/// How a call site of edition 2027 writes an argument (`spec/reference-parameters.md`, BP3).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArgForm {
    /// A plain argument: the value moves or is copied.
    #[default]
    Value,
    /// `&place`, or a `&T` value, which is reborrowed.
    Ref,
    /// `&mut place`, or a `&mut T` value, which is reborrowed.
    RefMut,
}

/// How a parameter was written (`spec/reference-parameters.md`, BP14).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ParamSurface {
    /// Declared before edition 2027, or built in: the conventions say all there is.
    #[default]
    Legacy,
    /// `x: &T` or `&self` (edition 2027): read-only, passed by address, a `&T` in the body.
    Ref,
    /// `x: &mut T` or `&mut self` (edition 2027): `mut`, passed by address, a `&mut T` in the body.
    RefMut,
    /// `x: T` or `self` (edition 2027): owned, or a copy when `T` is `Copy`.
    Value,
}

impl ParamSig {
    /// A plain read-only parameter: borrowed for the call, never dropped by the callee. Used for built-in
    /// functions and methods, whose arguments code generation evaluates directly.
    pub fn plain(ty: Ty) -> ParamSig {
        ParamSig {
            ty,
            by_ref: false,
            mut_param: false,
            own: false,
            exclusive: false,
            name: None,
            default: None,
            written: ParamSurface::Legacy,
            call_form: ArgForm::Value,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Signature {
    pub params: Vec<ParamSig>,
    pub ret: Ty,
    /// The first parameter is `self`.
    pub has_self: bool,
    /// The parameters a second-class return value derives from (memory-rules.md, RT1, RT3): empty when the result
    /// is static, one parameter for a view, and possibly several for a struct, enum, or tuple that holds views of
    /// more than one (RT3a). Inferred from the body by the return-origin check.
    pub ret_origins: Vec<usize>,
    /// Every returned view reaches its origin parameters only through views they hold, never their own storage, so
    /// a call borrows what the arguments' views borrow, not the arguments (memory-rules.md, RT6). Inferred from the
    /// body by the return-origin check, with `ret_origins`.
    pub ret_through: bool,
    /// `next` or `next_back` of an `unsafe` impl of `Iterator` or `DoubleEndedIterator`: the impl promises distinct
    /// items, so a mutable item returned through the iterator's view borrows the collection (RT6).
    pub distinct_items: bool,
    /// `#[track_caller]` (issue #1233): the caller passes a hidden caller-location string as an extra argument so
    /// assertions, `panic`, `unwrap`, and `expect` inside this function report the caller's source location.
    pub track_caller: bool,
}

impl Signature {
    /// What a signature is before its types are resolved.
    pub fn placeholder() -> Signature {
        Signature::new(Vec::new(), Ty::Error, false)
    }

    /// A signature whose return origins are still to be inferred.
    pub fn new(params: Vec<ParamSig>, ret: Ty, has_self: bool) -> Signature {
        Signature {
            params,
            ret,
            has_self,
            ret_origins: Vec::new(),
            ret_through: false,
            distinct_items: false,
            track_caller: false,
        }
    }
}
