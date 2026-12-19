//! What the checker knows about the program's declarations: modules, packages, names, types, signatures, and
//! generics.
//!
//! Every file is a module. Names are resolved in the module that writes them, so two modules may declare the same
//! simple name; internally every item is displayed with a qualified name (`math.add`, `lib.Gadget`) so that
//! instances and LLVM symbols stay unique. Imports are copied into the importing module's maps by `imports.rs`.

use crate::generics::{Bound, GenericAdt, GenericFn, ImplInfo, InterfaceInfo, Request};
use carrot_diag::{FileId, Span};
use carrot_tir::{
    self as tir, AdtRef, Builtin, ConstId, FuncId, FxHashMap as HashMap, FxHashSet as HashSet, Signature, Ty,
};
use std::cell::RefCell;

/// The iterator adapters and consumers that need a particular shape of source or item, each a generic function
/// `iter_<name>` in `std` that takes the iterator first (`spec/iterators.md`, IT13).
pub const ITERATOR_ADAPTER_FNS: &[&str] = &[
    "flatten",
    "cloned",
    "copied",
    "cycle",
    "rev",
    "unzip",
    "multiunzip",
    "into_group_map",
    "into_grouping_map",
    "filter_ok",
    "filter_map_ok",
    "map_ok",
    "fold_ok",
    "process_results",
    "try_collect",
    "while_some",
    "fold_options",
    "concat",
    "kmerge",
    "kmerge_by",
    "multi_cartesian_product",
];

/// The iterator adapters and consumers that need a bound on the item type or on `Self`, each a generic function
/// `iter_<name>` in `std` the compiler hands the item type.
pub const ITERATOR_ITEM_FNS: &[&str] = &[
    "min",
    "max",
    "eq",
    "ne",
    "cmp",
    "partial_cmp",
    "lt",
    "le",
    "gt",
    "ge",
    "is_sorted",
    "rfold",
    "try_rfold",
    "rfind",
    "rposition",
    "nth_back",
    "advance_back_by",
    "dropping_back",
    "unique",
    "duplicates",
    "dedup",
    "dedup_with_count",
    "intersperse",
    "cartesian_product",
    "merge",
    "combinations",
    "combinations_with_replacement",
    "permutations",
    "powerset",
    "tuple_windows",
    "circular_tuple_windows",
    "tuple_combinations",
    "sorted",
    "sorted_unstable",
    "minmax",
    "position_min",
    "position_max",
    "k_smallest",
    "k_largest",
    "counts",
    "join",
    "format",
    "all_equal",
    "all_equal_value",
    "all_unique",
    "contains",
    "tee",
    "batching",
];

/// `sum` and `product`: the generic functions `iter_sum` and `iter_product` in `std` (and their `_views` forms for
/// an iterator of `&T`), on an iterator of integers or floats (`spec/iterators.md`, IT9).
pub const ITERATOR_NUMBER_FNS: &[&str] = &["sum", "product"];

pub(crate) enum Callee {
    User(FuncId),
    Builtin(Builtin),
}

#[derive(Clone, Copy)]
pub(crate) enum Global {
    Func(FuncId),
    Const(ConstId),
    /// A `static` or `static mut`: a constant index whose declaration is a place (`spec/globals.md`, GL1).
    Static(ConstId),
    /// A generic function: an index into [`Globals::generic_fns`].
    Generic(usize),
    /// An `extern "C"` declaration: an index into [`Globals::externs`].
    Extern(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum TypeName {
    Struct(usize),
    Enum(usize),
    Alias(usize),
    /// A generic struct or enum: an index into [`Globals::generic_adts`]. It is not a type until it has arguments.
    GenericAdt(usize),
    /// A type alias with parameters: an index into [`Globals::generic_aliases`]. It is expanded where it is used.
    GenericAlias(usize),
}

/// One file of a package, and everything its items bind in its own namespace.
pub(crate) struct ModuleInfo {
    pub(crate) package: usize,
    /// The file's path inside the package's `src` (for example `["geometry", "shapes"]`). A single-file target
    /// has an empty path.
    pub(crate) path: Vec<String>,
    pub(crate) file: FileId,
    /// What its items bind. A library's module is read when something looks a name up in it.
    pub(crate) names: tir::Lazy<ModuleNames>,
}

impl std::ops::Deref for ModuleInfo {
    type Target = ModuleNames;
    fn deref(&self) -> &ModuleNames {
        &self.names
    }
}

impl std::ops::DerefMut for ModuleInfo {
    fn deref_mut(&mut self) -> &mut ModuleNames {
        &mut self.names
    }
}

/// The names one module sees, by namespace.
#[derive(Clone, Default)]
pub(crate) struct ModuleNames {
    pub(crate) values: HashMap<String, Global>,
    pub(crate) types: HashMap<String, TypeName>,
    pub(crate) ifaces: HashMap<String, usize>,
    /// Modules imported with `use`, by the name they are used with.
    pub(crate) modules: HashMap<String, usize>,
    /// Extension methods visible in this module, by method name. Several entries under one name apply to
    /// different receiver types (`spec/extensions.md`).
    pub(crate) extensions: HashMap<String, Vec<usize>>,
    /// Package-private declarations, for E0150 when another package imports them.
    pub(crate) value_priv: HashMap<String, bool>,
    pub(crate) type_priv: HashMap<String, bool>,
    pub(crate) iface_priv: HashMap<String, bool>,
    /// The extension names this module declares, with the `priv` flag. An imported extension is in
    /// `extensions` but not here: like every other item, an import is not re-exported.
    pub(crate) extension_priv: HashMap<String, bool>,
    /// The annotations visible in this module, by name: its own `annotation` declarations and the ones it imported
    /// (`spec/reflection.md`, RFL16). A value indexes [`Globals::annotations`]. Annotations are a namespace of their
    /// own, so an annotation never collides with a type, a function, or a local of the same name.
    pub(crate) annotations: HashMap<String, usize>,
    /// The annotation names this module declares, with the `priv` flag.
    pub(crate) annotation_priv: HashMap<String, bool>,
    /// Names a package's root module re-exports with its `use` declarations (not `priv use`), in each namespace, and
    /// the module aliases it re-exports. Every other module's imports are private to it.
    pub(crate) reexported_values: HashSet<String>,
    pub(crate) reexported_types: HashSet<String>,
    pub(crate) reexported_ifaces: HashSet<String>,
    pub(crate) reexported_modules: HashSet<String>,
    pub(crate) reexported_extensions: HashSet<String>,
    pub(crate) reexported_annotations: HashSet<String>,
    /// The modules this module imports whole (`use text`, `use text as t`), with the span of the `use`. Their
    /// extensions are brought in by `Sema::import_module_extensions`, after every `use` is resolved (EX2).
    pub(crate) module_imports: Vec<(usize, Span)>,
}

/// The public names one module of `std` gives every other package: values, types, interfaces, extensions by name, and
/// annotations.
pub(crate) type Exports = (
    Vec<(String, Global)>,
    Vec<(String, TypeName)>,
    Vec<(String, usize)>,
    Vec<(String, Vec<usize>)>,
    Vec<(String, usize)>,
);

/// What every module outside `std` sees without a `use` (`crate::prelude`).
#[derive(Clone, Default)]
pub(crate) struct Prelude {
    /// The one-segment modules of `std`, by name.
    pub(crate) aliases: Vec<(String, usize)>,
    /// The exports of each module of `std`.
    pub(crate) exports: Vec<Exports>,
}

/// One extension method declaration: `fn Type.name(self, ...)`.
#[derive(Clone)]
pub(crate) struct ExtensionInfo {
    /// The method name after the receiver type.
    pub(crate) name: String,
    /// The receiver type as written, with the declaration's type parameters as `Ty::Param`.
    pub(crate) recv: Ty,
    /// The module that declares the extension, whose names its receiver and body use.
    pub(crate) module: usize,
    /// Every type parameter of the declaration: the receiver's, then the method's own.
    pub(crate) params: Vec<String>,
    /// The parameters that occur in `recv`, in order. A call binds all of them from the receiver.
    pub(crate) recv_params: Vec<String>,
    /// The bounds of each parameter in `params`.
    pub(crate) bounds: Vec<Vec<crate::generics::Bound>>,
    /// The [`Globals::generic_fns`] template when the declaration has type parameters, and therefore is
    /// instantiated per call like a generic function.
    pub(crate) generic: Option<usize>,
    /// The one function of a non-generic extension, or the identity function of a generic one. `None` when the
    /// declaration is invalid and was reported.
    pub(crate) func: Option<FuncId>,
    /// The method name, where diagnostics point.
    pub(crate) span: carrot_diag::Span,
    /// The [`Globals::impls`] entry of the impl block on a built-in type this method belongs to; `None` for an
    /// extension method.
    pub(crate) from_impl: Option<usize>,
}

/// One package of the compilation: the package being built and its dependencies.
pub(crate) struct PackageInfo {
    pub(crate) name: String,
    pub(crate) is_root: bool,
    pub(crate) edition: crate::Edition,
    /// The packages this one may import from, by the name it uses for them.
    pub(crate) deps: HashMap<String, usize>,
    /// The module other packages reach as `use <package>` (the package's `src/<name>.ct` or `src/lib.ct`).
    pub(crate) root_module: Option<usize>,
    /// The official packages this package does not declare (`spec/packages.md`, PKG18).
    pub(crate) official: Vec<String>,
}

/// One `extern "C"` function. Its parameters are always passed by value.
pub(crate) struct ExternInfo {
    pub(crate) symbol: String,
    pub(crate) sig: Signature,
    /// A C variadic function: a call may pass extra C-ABI arguments.
    pub(crate) vararg: bool,
    /// `blocking fn`: a call runs on a helper thread inside a task (`spec/io.md`, IO4).
    pub(crate) blocking: bool,
}

/// A function whose return type is `impl I` (spec/existentials.md, AN4). The function returns a struct with one
/// field, the value of the concrete type its body determines; the struct has no name callers can write and no
/// methods, so a caller reaches the value only through `I` (`crate::opaque`).
pub(crate) struct OpaqueRet {
    /// The function (an index into `Sema::fn_items`).
    pub(crate) fn_index: usize,
    /// The interface the return type names, as a bound (`Bound::User`).
    pub(crate) bound: Bound,
    /// The `impl I` type in the signature, for diagnostics.
    pub(crate) span: Span,
    /// The wrapper struct, an index into `Globals::structs`.
    pub(crate) struct_id: usize,
    /// The concrete type the body returns, once the body has been checked far enough to tell.
    pub(crate) concrete: Option<Ty>,
}

/// One `Type: From<Source>` or `Type: TryFrom<Source>` block: the `from` or `try_from` method that converts a `Source`
/// into the target. `?` calls a `From` one to convert an error (`spec/errors.md`, ERR3); `Type.from(v)` and
/// `Type.try_from(v)` pick one by the type of their argument (`spec/stdlib.md`, "Conversions").
pub(crate) struct FromImpl {
    pub(crate) target: Ty,
    pub(crate) source: Ty,
    pub(crate) func: FuncId,
    /// Where the method is declared, for the diagnostics about its signature.
    pub(crate) span: Span,
}

/// The standard library's operator interfaces (`spec/operators.md`, OP2). The compiler resolves an operator on a
/// user type to one of these; it never looks the name up in the program, so a module that declares its own `Add`
/// does not change what `+` means.
#[derive(Clone, Copy)]
pub(crate) struct OpIfaces {
    pub(crate) add: usize,
    pub(crate) sub: usize,
    pub(crate) mul: usize,
    pub(crate) div: usize,
    pub(crate) rem: usize,
    pub(crate) bitand: usize,
    pub(crate) bitor: usize,
    pub(crate) bitxor: usize,
    pub(crate) neg: usize,
    pub(crate) not: usize,
    pub(crate) eq: usize,
    pub(crate) ord: usize,
    pub(crate) index: usize,
    pub(crate) index_mut: usize,
}

/// The written form of a `Fn(...)` bound: the index into `Globals::fn_bounds`, the type, its substitution, and its
/// module.
pub(crate) type FnBoundSrc = (usize, carrot_syntax::ast::Type, Vec<(String, Ty)>, usize);

/// A function (`false`) or method (`true`) instance: the template's index and its arguments.
pub(crate) type InstanceKey = (bool, usize, Vec<Ty>);

#[derive(Default)]
pub(crate) struct Globals {
    /// How many instances of each spelled name were made. Two instances can spell alike and still differ (a borrowing
    /// closure and an owning one are both `Fn(i64): i64`), and code generation names a function or type by its
    /// name, so the later one gets a suffix.
    pub(crate) instance_name_counts: tir::LazyMap<String, usize>,
    pub(crate) modules: Vec<ModuleInfo>,
    pub(crate) prelude: tir::Lazy<Prelude>,
    pub(crate) packages: Vec<PackageInfo>,
    /// `(package, module path joined with '.')` to the module index.
    pub(crate) module_index: HashMap<(usize, String), usize>,
    pub(crate) aliases: Vec<Ty>,
    pub(crate) structs: tir::LazyVec<'static, tir::StructDef>,
    pub(crate) enums: tir::LazyVec<'static, tir::EnumDef>,
    pub(crate) struct_refs: tir::LazyVec<'static, AdtRef>,
    pub(crate) enum_refs: tir::LazyVec<'static, AdtRef>,
    /// The package that declares each struct or enum, for field visibility (E0150).
    pub(crate) struct_pkg: Vec<usize>,
    pub(crate) enum_pkg: Vec<usize>,
    /// Whether each struct or enum (an instance included) is package-private.
    pub(crate) adt_priv: HashMap<(bool, usize), bool>,
    /// Every extension method declaration of the program, in declaration order, followed by the methods of impl
    /// blocks on built-in types.
    pub(crate) extensions: tir::LazyVec<'static, ExtensionInfo>,
    /// The methods of impl blocks on built-in types (`[T]: Describe { ... }`), by name: [`Globals::extensions`]
    /// entries that every module sees, because a method belongs to its type (`spec/impls.md`, IM10). An entry
    /// whose function takes no `self` is an associated function (`String.from_iter(it)`).
    pub(crate) builtin_impl_methods: HashMap<String, Vec<usize>>,
    /// The methods of every struct and enum. Ask for one through [`Globals::method`], which makes a deferred method
    /// exist for the next pass.
    pub(crate) methods: crate::methods::MethodTable,
    /// The hand-written interface methods of the types an earlier round declared ([`Globals::derive_methods_from`]).
    pub(crate) derive_methods: Vec<BuiltinDeriveMethods>,
    /// The types an earlier round declared that got a method in this one.
    pub(crate) extended_types: Vec<(bool, usize)>,
    /// The `Drop::drop` method of a type that has a `Type: Drop` block.
    pub(crate) drop_methods: HashMap<(bool, usize), FuncId>,
    pub(crate) sigs: tir::LazyVec<'static, Signature>,
    /// The functions whose return type is `impl I`, in the order they were resolved (`crate::opaque`).
    pub(crate) opaques: Vec<OpaqueRet>,
    pub(crate) const_tys: Vec<Ty>,
    /// Whether each constant or static is a `const`, a `static`, or a `static mut`, by constant index.
    pub(crate) const_kinds: Vec<carrot_tir::ConstKind>,
    /// The name of each constant or static, by constant index, for diagnostics.
    pub(crate) const_names: Vec<String>,
    /// Whether each function is `unsafe` (`unsafe fn`), by function index.
    pub(crate) fn_unsafe: Vec<bool>,
    pub(crate) c_functions: HashSet<FuncId>,
    /// Where each function's name is declared, for diagnostics.
    pub(crate) fn_spans: Vec<Span>,
    // Interfaces and generics (see `generics.rs`).
    pub(crate) interfaces: tir::LazyVec<'static, InterfaceInfo>,
    pub(crate) generic_adts: tir::LazyVec<'static, GenericAdt>,
    pub(crate) generic_fns: tir::LazyVec<'static, GenericFn>,
    pub(crate) impls: Vec<ImplInfo>,
    /// The struct or enum for a generic type and its arguments.
    pub(crate) adt_instances: tir::LazyMap<(usize, Vec<Ty>), (bool, usize)>,
    /// The other way around: the generic type and arguments of an instance.
    pub(crate) adt_origin: tir::LazyMap<(bool, usize), (usize, Vec<Ty>)>,
    pub(crate) fn_instances: tir::LazyMap<(usize, Vec<Ty>), FuncId>,
    /// `extern "C"` declarations, by symbol (a symbol is declared once).
    pub(crate) externs: Vec<ExternInfo>,
    pub(crate) extern_symbols: HashMap<(usize, String), usize>,
    /// `Type: From<Source>` conversions, for `?` and `Type.from(v)`.
    pub(crate) from_impls: Vec<FromImpl>,
    /// `Type: TryFrom<Source>` conversions, for `Type.try_from(v)`.
    pub(crate) try_from_impls: Vec<FromImpl>,
    /// The signatures of `Fn(...)` bounds, by the index a [`crate::generics::Bound::Fn`] carries.
    pub(crate) fn_bounds: RefCell<Vec<tir::FnSig>>,
    /// The written form of each `Fn(...)` bound whose signature holds `Error` for an instance not allocated yet:
    /// the index into `fn_bounds`, the type, its substitution, and its module.
    pub(crate) fn_bound_srcs: RefCell<Vec<FnBoundSrc>>,
    /// The type aliases that have parameters (`crate::aliases`) and how deeply their expansions nest right now.
    pub(crate) generic_aliases: Vec<crate::aliases::GenericAlias>,
    pub(crate) alias_depth: std::cell::Cell<usize>,
    /// The const expressions over const parameters that an array length or a const argument stands for while a
    /// generic body is checked, by the index `SYM_LEN`/`SYM_CONST` plus it (`crate::consteval`).
    pub(crate) sym_exprs: RefCell<Vec<crate::consteval::ConstExpr>>,
    /// The initializer of each constant and the module it is written in, by constant index: an array length may
    /// name a constant.
    pub(crate) const_inits: tir::LazyVec<'static, (usize, &'static carrot_syntax::ast::Expr)>,
    /// The files `embed` read, in the order they were first read: inputs of the build (`spec/const-eval.md`, CE12).
    pub(crate) embedded: RefCell<Vec<String>>,
    /// The methods of `Type: From<..>` and `Type: TryFrom<..>` blocks: their one parameter is taken by ownership
    /// even though the declaration does not write `own`, because a conversion consumes its input.
    pub(crate) from_methods: Vec<FuncId>,
    /// Instances asked for while resolving types and checking calls, to be allocated before the next pass.
    pub(crate) requests: RefCell<Vec<Request>>,
    /// The call that first asked for each function (`false`) or method (`true`) instance, by template and
    /// arguments. An error a `str` const argument causes in the instance is reported there (`spec/reflection.md`,
    /// RFL15).
    pub(crate) call_origins: RefCell<tir::LazyMap<InstanceKey, carrot_diag::Span>>,
    /// The same calls by the name of the instance they made.
    pub(crate) instance_origins: tir::LazyMap<String, carrot_diag::Span>,
    /// Every `annotation` declaration of the program (`spec/reflection.md`, RFL16).
    pub(crate) annotations: Vec<crate::annotations::AnnotationInfo>,
    /// Every annotation written on a declaration, with the hidden constant that holds its value (RFL17).
    pub(crate) annotation_uses: Vec<crate::annotations::AnnotationUse>,
    /// Every module of the embedded `std` package, where the compiler finds the iterator protocol's names.
    pub(crate) std_modules: Vec<usize>,
    /// The `std.Iterator<T>` and `std.Iterable<T>` interfaces, when the standard library declares them.
    pub(crate) iterator_iface: Option<usize>,
    /// The `next` and `next_back` methods of `unsafe` impls of `Iterator` and `DoubleEndedIterator`, by the file and
    /// offset of their names: their mutable items borrow the collection, not the iterator (`spec/memory-rules.md`,
    /// RT6).
    pub(crate) distinct_item_fns: HashSet<(FileId, u32)>,
    pub(crate) iterable_iface: Option<usize>,
    /// The `std` parallel-iteration interfaces whose default methods are instantiated on demand (spec/parallel.md,
    /// PR13), not registered on every impl block.
    pub(crate) parallel_ifaces: Vec<usize>,
    /// The `std.FromIterator<T>` interface: what `Iterator.collect` builds its target through (`spec/iterators.md`, IT16).
    pub(crate) from_iterator_iface: Option<usize>,
    /// The `std.DoubleEndedIterator<T>` interface: an iterator that can also take items from its back (IT14).
    pub(crate) double_ended_iface: Option<usize>,
    /// The `std.Display` and `std.Debug` interfaces: what `{}` and `{:?}` need (spec/format.md).
    pub(crate) display_iface: Option<usize>,
    pub(crate) debug_iface: Option<usize>,
    /// The `std.ops.Clone`, `std.ops.Default`, and `std.hash.Hash` interfaces, for hand-written implementations
    /// (`spec/derives.md`, issue #1191).
    pub(crate) clone_iface: Option<usize>,
    pub(crate) default_iface: Option<usize>,
    pub(crate) hash_iface: Option<usize>,
    /// The `std.Serialize` and `std.Deserialize` interfaces, which the built-in types implement without a block
    /// (spec/serialization.md, SER14), and the standard library's `DeError` that they return.
    pub(crate) serialize_iface: Option<usize>,
    pub(crate) deserialize_iface: Option<usize>,
    pub(crate) de_error_ty: Option<Ty>,
    /// The `std.Send` and `std.Sync` marker interfaces (`spec/shared.md`, SH4).
    pub(crate) send_iface: Option<usize>,
    pub(crate) sync_iface: Option<usize>,
    /// The standard library's operator interfaces (`spec/operators.md`, OP2), when it declares them.
    pub(crate) op_ifaces: Option<OpIfaces>,
    /// The standard library's `Allocator` interface and its default allocator type `Global`
    /// (`spec/allocators.md`, AL2-AL3). A standard library that does not declare them leaves the built-in
    /// containers on the C heap only.
    pub(crate) allocator_iface: Option<usize>,
    pub(crate) global_alloc_ty: Option<Ty>,
    /// The `std.anyerror.Error` interface (the marker that makes a type an error type) and the `std.anyerror.AnyError` struct (the
    /// dynamic error value). Both are `None` when the standard library does not declare them (`spec/errors.md`,
    /// ERR4).
    pub(crate) error_iface: Option<usize>,
    pub(crate) error_ty: Option<Ty>,
    /// The templates of `std`'s `Option` and `Result` enums, which the language itself knows (`tir::LangItem`).
    pub(crate) lang_option: Option<usize>,
    /// `std`'s `List` and its owning iterator: templates the compiler knows by name (issue #1017).
    pub(crate) lang_list: Option<usize>,
    pub(crate) lang_list_into_iter: Option<usize>,
    pub(crate) lang_map: Option<usize>,
    pub(crate) lang_map_into_iter: Option<usize>,
    /// `std`'s `ManuallyDrop`: a wrapper whose value is never dropped by glue.
    pub(crate) lang_manually_drop: Option<usize>,
    pub(crate) lang_array_into_iter: Option<usize>,
    /// `std`'s `IterMut<S>`, which an array's `iter_mut()` builds (`spec/iterators.md`, IT15).
    pub(crate) lang_iter_mut: Option<usize>,
    /// `std`'s ranges and their iterators, by `Range`, `RangeInclusive`, `RangeIter`, `RangeIterInclusive`.
    pub(crate) lang_range: [Option<usize>; 4],
    pub(crate) lang_result: Option<usize>,
    /// The standard library's dynamic-error constructors (`spec/errors.md`, ERR4 and ERR7).
    pub(crate) error_plain: Option<FuncId>,
    pub(crate) error_at: Option<FuncId>,
    pub(crate) error_frame: Option<FuncId>,
    pub(crate) error_context: Option<FuncId>,
    /// The standard library's assertion declarations (`spec/stdlib.md`, "Memory helpers and assertions"). A call
    /// that resolves to one of these is lowered to `Builtin::Assertion`, which is where the message form and the
    /// release removal of `debug_assert*` live. `None` when the standard library does not declare the name.
    pub(crate) assert_fn: Option<FuncId>,
    pub(crate) assert_eq_gen: Option<usize>,
    pub(crate) assert_ne_gen: Option<usize>,
    pub(crate) debug_assert_fn: Option<FuncId>,
    pub(crate) debug_assert_eq_gen: Option<usize>,
    pub(crate) debug_assert_ne_gen: Option<usize>,
    /// The typed `assert`, `assert_eq`, and `assert_ne` of a `carrot test` build (`spec/errors.md`, ERR9).
    pub(crate) test_assert: Option<FuncId>,
    pub(crate) test_assert_eq: Option<usize>,
    pub(crate) test_assert_ne: Option<usize>,
    /// `testing.caller` and `testing.location_from_str` for `#[track_caller]` (#1233).
    pub(crate) testing_caller_fn: Option<FuncId>,
    pub(crate) location_from_str_fn: Option<FuncId>,
    /// `std.assert.AssertError`, the typed error of test-mode assertions (`spec/errors.md`, ERR9).
    pub(crate) assert_error_ty: Option<Ty>,
    /// `assert_snapshot` and the two helpers a call is routed to, by `display:` (`spec/test-runner.md`, "Snapshot
    /// tests"). Present in every build: outside `carrot test` a snapshot is formatted and not recorded.
    pub(crate) snapshot_gen: Option<usize>,
    pub(crate) snapshot_debug_gen: Option<usize>,
    pub(crate) snapshot_display_gen: Option<usize>,
    /// The standard library's error types for its own primitives (`spec/errors.md`, ERR10-ERR11).
    pub(crate) io_error_kind_ty: Option<Ty>,
    pub(crate) parse_int_error_ty: Option<Ty>,
    /// `std.alloc.AllocError`, the error of a fallible allocation (`spec/allocators.md`, AL11).
    pub(crate) alloc_error_ty: Option<Ty>,
    /// `std.int.TryFromIntError`, the error of `T.try_from(v)` for an integer `T` (spec/stdlib.md, "Conversions").
    pub(crate) try_from_int_error_ty: Option<Ty>,
    /// The generic method template each registered generic method stands for.
    pub(crate) method_templates: tir::LazyMap<FuncId, crate::generics::GenericMethod>,
    /// The instance of each generic method for its method-level type arguments.
    pub(crate) method_instances: tir::LazyMap<(usize, Vec<Ty>), FuncId>,
    /// The lazily created default-method templates of interface methods for built-in receiver types.
    pub(crate) builtin_method_templates: tir::LazyMap<(usize, usize, Ty, Vec<Ty>), crate::generics::GenericMethod>,
    /// The `any Interface` instances, vtables, and type identities (`any.rs`).
    pub(crate) any: RefCell<crate::any::AnyState>,
    /// The concrete allocator types a container in the program stores (`spec/allocators.md`, AL4), collected as
    /// types are resolved; `finish` turns them into `Program::allocator_fns`.
    pub(crate) allocator_requests: RefCell<Vec<Ty>>,
    /// The types whose `Send`/`Sync` is being decided right now. A recursive type reached again through an impl
    /// block's `where` clause (`List<Value>: Send where Value: Send`) is assumed to hold, as in the field walk.
    pub(crate) marker_active: RefCell<Vec<(Ty, bool)>>,
    /// The types whose derived `Eq`/`Ord`/`Hash`/`Default` property is being decided right now, so a recursive type
    /// (`Node` holding `List<Node>`) reached again through a field or a `where` clause terminates (issue #1190).
    pub(crate) derive_active: RefCell<Vec<(Ty, DeriveQuery)>>,
    /// The files `embed` read while a body is checked, with the fingerprints of their contents: the body cache uses
    /// the result again only while they are the same (`crate::cache`).
    pub(crate) embeds: RefCell<Vec<(String, crate::cache::Fp)>>,
    /// The instances a body asked for while it is checked, with the calls, so that the body cache can ask again
    /// ([`Globals::request_at`]).
    pub(crate) asked: RefCell<Vec<(InstanceKey, carrot_diag::Span)>>,
    /// Set while a body is checked when its result must not be cached: `embed` could not read a file, or an error of the
    /// body is reported at a call in another one.
    pub(crate) impure: std::cell::Cell<bool>,
    /// Set while a body is checked when it records a source line or column (a trace frame or a typed
    /// assertion): the body's result changes when lines are renumbered above it (`crate::cache`).
    pub(crate) located: std::cell::Cell<bool>,
}

/// Which derived-property check is in flight (`Globals::derive_active`, issue #1190).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DeriveQuery {
    Clone,
    Eq,
    Ord,
    Hash,
    Default,
    KeyHash,
}

/// `(type key, eq, lt, clone, hash_from)` of a type with hand-written built-in derive interface methods.
pub(crate) type BuiltinDeriveMethods = ((bool, usize), Option<FuncId>, Option<FuncId>, Option<FuncId>, Option<FuncId>);

impl Globals {
    /// Asks for an instance of a generic function or method, which the call at `call` needs.
    pub(crate) fn request_at(&self, request: Request, call: carrot_diag::Span) {
        if let Request::Func(template, args) | Request::Method(template, args) = &request {
            let key = (matches!(request, Request::Method(..)), *template, args.clone());
            self.note_call(key.clone(), call);
            self.asked.borrow_mut().push((key, call));
        }
        self.requests.borrow_mut().push(request);
    }

    /// Records the call that asked for an instance, when it is the first.
    pub(crate) fn note_call(&self, key: InstanceKey, call: carrot_diag::Span) {
        self.call_origins.borrow_mut().or_insert(key, call);
    }

    /// Records that the file at `path` is an input of the build.
    pub(crate) fn note_embedded(&self, path: &str) {
        let mut embedded = self.embedded.borrow_mut();
        if !embedded.iter().any(|known| known == path) {
            embedded.push(path.to_string());
        }
    }

    /// The method `name` of the struct or enum `key`. A deferred method is requested by the lookup and is `None` in
    /// this pass, so the pass that asked is followed by one in which it exists (`spec/query.md`, QL12).
    pub(crate) fn method(&self, key: (bool, usize), name: &str) -> Option<FuncId> {
        let method = self.methods.get(key, name)?;
        if method.created().is_none() {
            self.requests.borrow_mut().push(crate::generics::Request::DeferredMethod(key, name.to_string()));
        }
        method.created()
    }

    /// Whether the struct or enum `key` has a method `name`, created or deferred.
    pub(crate) fn has_method(&self, key: (bool, usize), name: &str) -> bool {
        self.methods.get(key, name).is_some()
    }
}

pub(crate) fn adt_key(ty: &Ty) -> Option<(bool, usize)> {
    match ty {
        Ty::Struct(a) => Some((false, a.id)),
        Ty::Enum(a) => Some((true, a.id)),
        _ => None,
    }
}

impl Globals {
    /// Runs `f` while marking `(ty, query)` active in `derive_active`. A recursive type reached again through a field
    /// or `where` clause is assumed to hold so the walk terminates (issue #1190).
    pub(crate) fn with_derive_guard(&self, ty: &Ty, query: DeriveQuery, f: impl FnOnce() -> bool) -> bool {
        let key = (ty.clone(), query);
        if self.derive_active.borrow().contains(&key) {
            return true;
        }
        self.derive_active.borrow_mut().push(key);
        let ok = f();
        self.derive_active.borrow_mut().pop();
        ok
    }

    /// The allocator a container stores (`spec/allocators.md`, AL3). `Global` and the absence of a standard
    /// library's default allocator both mean the default: no value is stored.
    pub(crate) fn alloc_of(&self, ty: Ty) -> carrot_tir::Alloc {
        match &self.global_alloc_ty {
            Some(default) if *default == ty => carrot_tir::Alloc::Global,
            _ => {
                if !self.ty_has_param(&ty) {
                    let mut requests = self.allocator_requests.borrow_mut();
                    if !requests.contains(&ty) {
                        requests.push(ty.clone());
                    }
                }
                carrot_tir::Alloc::Value(Box::new(ty))
            }
        }
    }

    /// The `Allocator` functions of every stored allocator type the program uses, for code generation.
    pub(crate) fn allocator_fns(&self) -> Vec<carrot_tir::AllocatorFns> {
        let mut out = Vec::new();
        for ty in self.allocator_requests.borrow().iter() {
            let Some(key) = adt_key(ty) else { continue };
            let method = |name: &str| self.methods.func(key, name);
            if let (Some(allocate), Some(reallocate), Some(deallocate)) =
                (method("allocate"), method("reallocate"), method("deallocate"))
            {
                out.push(carrot_tir::AllocatorFns { ty: ty.clone(), allocate, reallocate, deallocate });
            }
        }
        out
    }

    /// The hand-written `eq`, `lt`, `clone`, and `hash_from` of every concrete struct and enum that implements
    /// `Eq`, `Ord`, `Clone`, or `Hash` by hand instead of deriving it. The built-in operations of code generation
    /// call them (`spec/derives.md`, issues #918 and #1191). An earlier round left those of the first `structs` and
    /// `enums` in [`Globals::derive_methods`].
    pub(crate) fn derive_methods_from(&self, structs: usize, enums: usize) -> Vec<BuiltinDeriveMethods> {
        let new = (structs..self.structs.len()).map(|i| (false, i)).chain((enums..self.enums.len()).map(|i| (true, i)));
        let mut out: Vec<BuiltinDeriveMethods> =
            self.derive_methods.iter().filter(|m| !self.extended_types.contains(&m.0)).copied().collect();
        out.extend(self.extended_types.iter().copied().chain(new).filter_map(|key| self.derive_methods_of(key)));
        out
    }

    fn derive_methods_of(&self, key: (bool, usize)) -> Option<BuiltinDeriveMethods> {
        let named = |name: &str| self.methods.func(key, name);
        let derives = if key.0 { &self.enums[key.1].derives } else { &self.structs[key.1].derives };
        let eq = named("eq").filter(|_| !derives.eq);
        let lt = named("lt").filter(|_| !derives.ord);
        let clone = named("clone").filter(|_| !derives.clone);
        let hash = named("hash_from").filter(|_| !derives.hash);
        if eq.is_none() && lt.is_none() && clone.is_none() && hash.is_none() {
            return None;
        }
        let ty =
            if key.0 { Ty::Enum(self.enum_refs[key.1].clone()) } else { Ty::Struct(self.struct_refs[key.1].clone()) };
        if self.ty_has_param(&ty) {
            return None;
        }
        let eq = eq.filter(|_| self.implements_eq_iface(&ty, &[]));
        let lt = lt.filter(|_| self.implements_ord_iface(&ty, &[]));
        let clone = clone.filter(|_| self.implements_clone_iface(&ty, &[]));
        let hash = hash.filter(|_| self.implements_hash_iface(&ty, &[]));
        (eq.is_some() || lt.is_some() || clone.is_some() || hash.is_some()).then_some((key, eq, lt, clone, hash))
    }

    /// The allocator of a container after substituting type parameters. The result is canonicalized, so a
    /// parameter that becomes `Global` turns back into the default allocator.
    pub(crate) fn subst_alloc(&self, alloc: &carrot_tir::Alloc, env: &[(String, Ty)]) -> carrot_tir::Alloc {
        match alloc {
            carrot_tir::Alloc::Global => carrot_tir::Alloc::Global,
            carrot_tir::Alloc::Value(t) => self.alloc_of(self.subst_ty(t, env)),
        }
    }

    /// Whether `ty` implements `Allocator`, with the bounds of the type parameters in `env`. A type parameter
    /// needs the bound; concrete types need a visible impl block.
    pub(crate) fn is_allocator(&self, ty: &Ty, env: &[(String, Vec<crate::generics::Bound>)]) -> bool {
        let Some(iface) = self.allocator_iface else { return true };
        self.satisfies_with(ty, &crate::generics::Bound::User(iface, Vec::new()), env, &[])
    }
}

impl Globals {
    pub(crate) fn package_of(&self, module: usize) -> usize {
        self.modules[module].package
    }

    /// For each package, whether a root package reaches it through its dependencies. One that none reaches is in the
    /// program only because the bundle of the official packages has it (`spec/ctlib.md`, CL17).
    pub(crate) fn reached_packages(&self) -> Vec<bool> {
        let mut reached: Vec<bool> = self.packages.iter().map(|p| p.is_root).collect();
        let mut pending: Vec<usize> = (0..self.packages.len()).filter(|&i| reached[i]).collect();
        while let Some(package) = pending.pop() {
            for &dep in self.packages[package].deps.values() {
                if !reached[dep] {
                    reached[dep] = true;
                    pending.push(dep);
                }
            }
        }
        reached
    }

    /// The edition of the package a module belongs to.
    pub(crate) fn edition_of(&self, module: usize) -> crate::Edition {
        self.packages[self.package_of(module)].edition
    }

    /// The value name `name` as seen from `module`, after imports.
    pub(crate) fn value(&self, module: usize, name: &str) -> Option<Global> {
        self.modules[module].values.get(name).copied()
    }

    /// The type name `name` as seen from `module`, after imports.
    pub(crate) fn type_name(&self, module: usize, name: &str) -> Option<TypeName> {
        self.modules[module].types.get(name).copied().or_else(|| self.lang_type_name(name)).or_else(|| {
            // `#Name` is the value type of the annotation `Name` in scope: the type of the hidden constant an
            // annotation's value is held in. No source can spell it (RFL17).
            let annotation = self.modules[module].annotations.get(name.strip_prefix('#')?)?;
            Some(TypeName::Struct(self.annotations[*annotation].value))
        })
    }

    /// `Option` and `Result` mean `std`'s enums wherever nothing else is declared or imported under the name, which
    /// includes the signatures that are resolved before the prelude is installed.
    pub(crate) fn lang_type_name(&self, name: &str) -> Option<TypeName> {
        match name {
            "Option" => self.lang_option.map(TypeName::GenericAdt),
            "Result" => self.lang_result.map(TypeName::GenericAdt),
            "List" => self.lang_list.map(TypeName::GenericAdt),
            "ListIntoIter" => self.lang_list_into_iter.map(TypeName::GenericAdt),
            "Map" => self.lang_map.map(TypeName::GenericAdt),
            "MapIntoIter" => self.lang_map_into_iter.map(TypeName::GenericAdt),
            "ManuallyDrop" => self.lang_manually_drop.map(TypeName::GenericAdt),
            "ArrayIntoIter" => self.lang_array_into_iter.map(TypeName::GenericAdt),
            "Range" => self.lang_range[0].map(TypeName::GenericAdt),
            "RangeInclusive" => self.lang_range[1].map(TypeName::GenericAdt),
            "RangeIter" => self.lang_range[2].map(TypeName::GenericAdt),
            "RangeIterInclusive" => self.lang_range[3].map(TypeName::GenericAdt),
            _ => None,
        }
    }

    /// The interface name `name` as seen from `module`, after imports.
    pub(crate) fn iface_name(&self, module: usize, name: &str) -> Option<usize> {
        self.modules[module].ifaces.get(name).copied()
    }

    /// Whether a module alias `name` is in scope in `module`.
    pub(crate) fn module_alias(&self, module: usize, name: &str) -> Option<usize> {
        self.modules[module].modules.get(name).copied()
    }

    /// The value `name` if the module declares it or re-exports it: only a package's root module re-exports its
    /// imports.
    pub(crate) fn exported_value(&self, module: usize, name: &str) -> Option<Global> {
        let info = &self.modules[module];
        if !info.value_priv.contains_key(name) && !info.reexported_values.contains(name) {
            return None;
        }
        self.value(module, name)
    }

    /// The type `name` if the module declares or re-exports it.
    pub(crate) fn exported_type(&self, module: usize, name: &str) -> Option<TypeName> {
        let info = &self.modules[module];
        if !info.type_priv.contains_key(name) && !info.reexported_types.contains(name) {
            return None;
        }
        self.type_name(module, name)
    }

    /// The interface `name` if the module declares or re-exports it.
    pub(crate) fn exported_iface(&self, module: usize, name: &str) -> Option<usize> {
        let info = &self.modules[module];
        if !info.iface_priv.contains_key(name) && !info.reexported_ifaces.contains(name) {
            return None;
        }
        self.iface_name(module, name)
    }

    /// The extensions named `name` if the module declares or re-exports them. A name may have several
    /// declarations, one per receiver type.
    pub(crate) fn exported_extension(&self, module: usize, name: &str) -> Option<Vec<usize>> {
        let info = &self.modules[module];
        if !info.extension_priv.contains_key(name) && !info.reexported_extensions.contains(name) {
            return None;
        }
        info.extensions.get(name).cloned()
    }

    /// The annotation `name` if the module declares or re-exports it.
    pub(crate) fn exported_annotation(&self, module: usize, name: &str) -> Option<usize> {
        let info = &self.modules[module];
        if !info.annotation_priv.contains_key(name) && !info.reexported_annotations.contains(name) {
            return None;
        }
        info.annotations.get(name).copied()
    }

    /// The struct `name` of the standard library, as a type.
    pub(crate) fn std_struct_ty(&self, name: &str) -> Option<Ty> {
        self.std_modules.iter().find_map(|&module| match self.type_name(module, name)? {
            TypeName::Struct(i) => Some(Ty::Struct(self.struct_refs[i].clone())),
            _ => None,
        })
    }

    /// The struct or enum `name` of the standard library, as a type.
    pub(crate) fn std_adt_ty(&self, name: &str) -> Option<Ty> {
        self.std_modules.iter().find_map(|&module| match self.type_name(module, name)? {
            TypeName::Struct(i) => Some(Ty::Struct(self.struct_refs[i].clone())),
            TypeName::Enum(i) => Some(Ty::Enum(self.enum_refs[i].clone())),
            _ => None,
        })
    }

    /// Whether `ty` is the dynamic error value `std.anyerror.AnyError` (`spec/errors.md`, ERR4).
    pub(crate) fn is_error_ty(&self, ty: &Ty) -> bool {
        self.error_ty.as_ref().is_some_and(|error| error == ty)
    }

    /// Whether `ty` is an error type: it implements the standard library's `Error` interface, which requires
    /// `Display` (`spec/errors.md`, ERR4).
    pub(crate) fn implements_error(&self, ty: &Ty, env: &crate::generics::Env) -> bool {
        match self.error_iface {
            Some(iface) => self.satisfies(ty, &crate::generics::Bound::User(iface, Vec::new()), env),
            None => false,
        }
    }

    /// The non-generic function `name` of the standard library (the formatting helpers are `priv`, so the
    /// compiler finds them here rather than through the prelude).
    pub(crate) fn std_func(&self, name: &str) -> Option<FuncId> {
        self.std_modules.iter().find_map(|&module| match self.value(module, name)? {
            Global::Func(f) => Some(f),
            _ => None,
        })
    }

    /// The generic function `name` of the standard library.
    pub(crate) fn std_value(&self, name: &str) -> Option<Global> {
        self.std_modules.iter().find_map(|&module| self.value(module, name))
    }

    /// The generic function `name` declared in the standard library, if any.
    pub(crate) fn std_generic(&self, name: &str) -> Option<usize> {
        self.std_modules.iter().find_map(|&module| match self.value(module, name)? {
            Global::Generic(g) => Some(g),
            _ => None,
        })
    }

    /// The generic function behind an iterator adapter or consumer that needs a particular shape of source or item
    /// (`it.flatten()`, `it.cloned()`, `it.copied()`, `it.cycle()`, `it.rev()`, `it.unzip()`, `it.filter_ok(...)`,
    /// ...), where type parameters are inferred from `I`'s `Iterator<...>` bound (`spec/iterators.md`, IT13).
    pub(crate) fn iterator_adapter_fn(&self, name: &str) -> Option<usize> {
        if !ITERATOR_ADAPTER_FNS.contains(&name) {
            return None;
        }
        self.std_generic(&format!("iter_{name}"))
    }

    /// The generic function in `std` behind an iterator adapter or consumer that needs a bound on the item type `T`
    /// (`Ord`, `Eq`, `Clone`, `Display`) or on `Self` (`DoubleEndedIterator<T>`), which an interface default method
    /// cannot state.
    pub(crate) fn iterator_item_fn(&self, name: &str) -> Option<usize> {
        if !ITERATOR_ITEM_FNS.contains(&name) {
            return None;
        }
        let name = format!("iter_{name}");
        self.std_modules.iter().find_map(|&module| match self.value(module, &name)? {
            Global::Generic(g) => Some(g),
            _ => None,
        })
    }

    /// The name of the first package-private struct or enum a type mentions, for the public-signature rule (E0150).
    pub(crate) fn private_adt(&self, ty: &Ty) -> Option<String> {
        let (is_enum, id) = self.private_adt_key(ty)?;
        let refs = if is_enum { &self.enum_refs } else { &self.struct_refs };
        Some(refs[id].name.to_string())
    }

    /// The first package-private struct or enum a type mentions.
    pub(crate) fn private_adt_key(&self, ty: &Ty) -> Option<(bool, usize)> {
        match ty {
            Ty::Struct(_) | Ty::Enum(_) => {
                let key = adt_key(ty)?;
                if self.adt_priv.get(&key).copied().unwrap_or(false) {
                    return Some(key);
                }
                // An instance of a generic type mentions its arguments too (`Option<Hidden>`).
                self.origin_of(ty).and_then(|(_, args)| args.iter().find_map(|t| self.private_adt_key(t)))
            }
            Ty::Ref { inner, .. } | Ty::Slice(inner) | Ty::Array(inner, _) | Ty::Heap(inner, _) | Ty::CPtr(inner) => {
                self.private_adt_key(inner)
            }
            Ty::Fn { sig, .. } => {
                sig.params.iter().find_map(|t| self.private_adt_key(t)).or_else(|| self.private_adt_key(&sig.ret))
            }
            Ty::Tuple(ts) => ts.iter().find_map(|t| self.private_adt_key(t)),
            _ => None,
        }
    }

    /// Whether a value name is package-private where it is declared.
    pub(crate) fn value_is_private(&self, module: usize, name: &str) -> bool {
        self.modules[module].value_priv.get(name).copied().unwrap_or(false)
    }

    /// Whether a type name is package-private where it is declared.
    pub(crate) fn type_is_private(&self, module: usize, name: &str) -> bool {
        self.modules[module].type_priv.get(name).copied().unwrap_or(false)
    }

    /// How a module is written in qualified names and diagnostics.
    pub(crate) fn module_display(&self, module: usize) -> String {
        let info = &self.modules[module];
        let pkg = &self.packages[info.package];
        let path = info.path.join(".");
        if pkg.is_root && pkg.name == "std" && path != "std" {
            // The standard library opened as the package being built (`carrot doc --std`, a tool on `std/`) names
            // its items as it does when it is a dependency (`std.list.List`), which is what the compiler's checks
            // of the standard library's own types read.
            format!("std.{path}")
        } else if pkg.is_root {
            // A module of the program named as a package it uses: its items need a name of their own.
            let first = self.modules[module].path.first();
            if self.packages.iter().any(|p| !p.is_root && Some(&p.name) == first) {
                return format!("{}.{path}", pkg.name);
            }
            path
        } else if pkg.root_module == Some(module) || path.is_empty() {
            pkg.name.clone()
        } else {
            format!("{}.{path}", pkg.name)
        }
    }

    /// The internally unique name of an item: `add` in a single-file target, `math.add`, `lib.Gadget`.
    pub(crate) fn qualified(&self, module: usize, name: &str) -> String {
        match self.module_display(module) {
            s if s.is_empty() => name.to_string(),
            s => format!("{s}.{name}"),
        }
    }

    /// The user's `Type: From<Source>` conversion from `source` into `target`, if there is one.
    pub(crate) fn conversion(&self, source: &Ty, target: &Ty) -> Option<FuncId> {
        self.from_impls.iter().find(|f| &f.source == source && &f.target == target).map(|f| f.func)
    }

    /// The conversion blocks of `target` for `method` (`from` or `try_from`), in declaration order.
    pub(crate) fn conversions_into(&self, target: &Ty, method: &str) -> Vec<&FromImpl> {
        let table = if method == "try_from" { &self.try_from_impls } else { &self.from_impls };
        table.iter().filter(|f| &f.target == target).collect()
    }

    /// The module of `package` whose path is exactly `path`.
    pub(crate) fn find_module_in_package(&self, package: usize, path: &[String]) -> Option<usize> {
        self.module_index.get(&(package, path.join("."))).copied()
    }

    /// Resolves a dotted module path from `from`, trying its own package first and then the package names it
    /// depends on. A module imported with `use` may start the path.
    pub(crate) fn resolve_module_path(&self, from: usize, path: &[String]) -> Option<usize> {
        let Some(first) = path.first() else { return self.find_module_in_package(self.package_of(from), path) };
        if let Some(module) = self.module_alias(from, first) {
            let module_package = self.modules[module].package;
            let mut full = self.modules[module].path.clone();
            full.extend_from_slice(&path[1..]);
            if let Some(found) = self.find_module_in_package(module_package, &full) {
                return Some(found);
            }
            // Another package's module alias, re-exported by the module the path went through.
            if module_package != self.package_of(from) && path.len() > 1 {
                return self.reexported_module(module, &path[1], &path[2..]);
            }
            return None;
        }
        let package = self.package_of(from);
        if let Some(module) = self.find_module_in_package(package, path) {
            return Some(module);
        }
        let dep = *self.packages[package].deps.get(first)?;
        if path.len() == 1 {
            return self.packages[dep].root_module;
        }
        // Every module of a dependency is reachable by its path: `std.io.IoError`, `util.inner.extra`.
        if let Some(found) = self.find_module_in_package(dep, &path[1..]) {
            return Some(found);
        }
        // Or through a module alias its root module re-exports (`use inner as i` in the root: `util.i.extra`).
        let root = self.packages[dep].root_module?;
        self.reexported_module(root, &path[1], &path[2..])
    }

    /// The module `rest` inside the module alias `name` that `module` re-exports.
    fn reexported_module(&self, module: usize, name: &str, rest: &[String]) -> Option<usize> {
        if !self.modules[module].reexported_modules.contains(name) {
            return None;
        }
        let target = *self.modules[module].modules.get(name)?;
        let mut full = self.modules[target].path.clone();
        full.extend_from_slice(rest);
        self.find_module_in_package(self.modules[target].package, &full)
    }
}
