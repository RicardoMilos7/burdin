//! The state of one run of the checker: the modules of the program, what is declared, which generic items exist,
//! and which functions are waiting to be checked. The phases that fill and use it are in `declare`, `imports`,
//! `impls`, `instances`, `resolve`, and `bodies`.

use crate::cache::CheckCache;
use crate::consts::check_const_cycles;
use crate::derives::validate_derives;
use crate::generics::Bound;
use crate::globals::{Global, Globals, ModuleInfo, PackageInfo};
use crate::validate::check_public_signatures;
use carrot_diag::{Code, Diagnostics, FileId, SourceMap, Span};
use carrot_syntax::ast;
use carrot_tir::{self as tir, FuncId, Signature, Ty};

/// A function to check: a top-level function or a method, with the type `Self` stands for.
pub(crate) struct FnItem<'a> {
    pub(crate) decl: &'a ast::FnDecl,
    pub(crate) name: String,
    /// The module whose names the body and signature resolve.
    pub(crate) module: usize,
    pub(crate) self_ty: Option<Ty>,
    /// What the type parameters stand for in this function (concrete types, or `Ty::Param` when symbolic).
    pub(crate) subst: Vec<(String, Ty)>,
    /// The bounds of the type parameters in scope, for the symbolic check.
    pub(crate) bounds: Vec<(String, Vec<Bound>)>,
    /// Checked against bounds only: it has no code, and its types may contain `Ty::Param`.
    pub(crate) symbolic: bool,
    /// Whether the body is checked. A symbolic function that exists only to be found by name is not.
    pub(crate) check_body: bool,
    /// An `unsafe fn`: calling it requires an `unsafe` context, and its body is one.
    pub(crate) is_unsafe: bool,
    /// An `extern "C" fn`: emitted with the C ABI under its plain symbol (issue #489).
    pub(crate) is_exported: bool,
}

/// A method of a concrete instance that is registered by name but created only when a lookup asks for it: what
/// [`Sema::register_methods`] would have passed to `push_method`.
pub(crate) struct DeferredMethod<'t> {
    pub(crate) self_ty: Ty,
    pub(crate) decl: &'t ast::FnDecl,
    pub(crate) module: usize,
    pub(crate) subst: Vec<(String, Ty)>,
    pub(crate) bounds: Vec<(String, Vec<Bound>)>,
    pub(crate) free: Vec<String>,
    pub(crate) check_body: bool,
}

/// The generic items of the program, by index.
#[derive(Default)]
pub(crate) struct Templates<'t> {
    pub(crate) structs: tir::LazyVec<'t, &'t ast::StructDecl>,
    pub(crate) enums: tir::LazyVec<'t, &'t ast::EnumDecl>,
    pub(crate) fns: tir::LazyVec<'t, &'t ast::FnDecl>,
    pub(crate) ifaces: tir::LazyVec<'t, &'t ast::InterfaceDecl>,
    pub(crate) impls: tir::LazyVec<'t, ImplTemplate<'t>>,
    /// The impls of each generic type, by its index: those whose [`ImplTemplate::template`] it is.
    pub(crate) impls_of: tir::FxHashMap<usize, Vec<usize>>,
    /// Every generic method, by the template index [`crate::globals::Globals::method_templates`] stores.
    pub(crate) methods: tir::LazyVec<'t, MethodTemplate<'t>>,
}

/// A method with its own type parameters. Its identity function is checked with the method's parameters as
/// opaque types; each call instantiates it for the inferred arguments.
pub(crate) struct MethodTemplate<'t> {
    pub(crate) decl: &'t ast::FnDecl,
    /// The function it is declared as, the key of its [`crate::generics::GenericMethod`].
    pub(crate) identity: FuncId,
    /// The internal name (`List<i32>.map`), for instance names and diagnostics.
    pub(crate) name: String,
    pub(crate) module: usize,
    pub(crate) self_ty: Option<Ty>,
    /// What the enclosing impl or interface stands for, method parameters excluded.
    pub(crate) base_subst: Vec<(String, Ty)>,
    pub(crate) base_bounds: Vec<(String, Vec<Bound>)>,
    /// The method's type parameters: the impl's free parameters (`spec/impls.md`, IM11), then its own.
    pub(crate) params: Vec<String>,
    pub(crate) bounds: Vec<Vec<Bound>>,
    /// The bounds of the impl's free parameters, which lead `params`; the method's own bounds are resolved from
    /// its declaration again, these are kept.
    pub(crate) free_bounds: Vec<Vec<Bound>>,
    pub(crate) is_unsafe: bool,
}

/// An impl block whose type is generic: its methods are instantiated with every instance of the type.
#[derive(Clone)]
pub(crate) struct ImplTemplate<'t> {
    pub(crate) decl: &'t ast::ImplBlock,
    pub(crate) module: usize,
    /// The generic type it is for.
    pub(crate) template: usize,
    /// The names the block gives the type's arguments.
    pub(crate) params: Vec<String>,
    /// The type's arguments as the block writes them (`[i32, B]` for `Pair<i32, B>`); the block applies to the
    /// instances these match.
    pub(crate) args: Vec<Ty>,
    pub(crate) wheres: Vec<(String, Vec<Bound>)>,
    /// The parameters that occur only in the interface's arguments and the `where` clause (IM11).
    pub(crate) free: Vec<String>,
    pub(crate) iface: Option<usize>,
    /// The interface's type arguments, resolved with the impl's parameter names.
    pub(crate) iface_args: Vec<Ty>,
    /// `Type<T>: Drop { ... }`: the block's one method is the drop glue of every instance.
    pub(crate) is_drop: bool,
}

/// A struct or enum declaration, with what its type parameters stand for and the module it was written in.
pub(crate) struct AdtSrcEntry<'t, T> {
    pub(crate) decl: &'t T,
    pub(crate) subst: Vec<(String, Ty)>,
    /// The bounds each substituted type parameter keeps, so a field may write `T.Item` (`spec/associated-types.md`,
    /// AT3).
    pub(crate) bounds: Vec<(String, Vec<Bound>)>,
    pub(crate) module: usize,
}

/// The declaration behind every struct and enum, with what its type parameters stand for.
#[derive(Default)]
pub(crate) struct AdtSrc<'t> {
    /// `None` for the wrapper struct of an `impl Interface` return (`crate::opaque`), which has no declaration.
    pub(crate) structs: tir::LazyVec<'t, Option<AdtSrcEntry<'t, ast::StructDecl>>>,
    pub(crate) enums: tir::LazyVec<'t, AdtSrcEntry<'t, ast::EnumDecl>>,
}

/// An associated type binding of a generic impl whose `Self` type was not allocated when the impl was registered.
/// The binding is resolved again once the instance exists, so a binding may name `Self`
/// (`spec/associated-types.md`, AT2).
pub(crate) struct PendingAssoc<'t> {
    /// The index of the [`crate::generics::ImplInfo`] in `Globals::impls`.
    pub(crate) index: usize,
    pub(crate) decl: &'t ast::ImplBlock,
    /// The generic type the impl is for and the instance's arguments (the impl's pattern), for a generic impl.
    pub(crate) generic: Option<(usize, Vec<Ty>)>,
    /// The target type of a plain impl.
    pub(crate) self_ty: Option<Ty>,
    pub(crate) subst: Vec<(String, Ty)>,
    pub(crate) bounds: Vec<(String, Vec<Bound>)>,
    pub(crate) module: usize,
    /// The interface the impl is for and the arguments as written, resolved again with the bindings: an argument
    /// that names an instance of a generic type resolved to `Error` before the instance existed.
    pub(crate) iface: Option<(usize, Option<&'t ast::PathSegment>)>,
    /// The impl's [`crate::session::ImplTemplate`] in `tpl.impls`, whose interface arguments follow.
    pub(crate) template: Option<usize>,
}

/// A constant or type alias, with the module whose names it uses.
pub(crate) struct NamedSrc<'t, T> {
    pub(crate) decl: &'t T,
    pub(crate) module: usize,
}

/// One extension method declaration, parallel to [`Globals::extensions`]: a `fn Type.name(...)` item, or a method
/// of an impl block on a built-in type (`spec/impls.md`, IM10), which is registered the same way.
pub(crate) struct ExtensionSrc<'t> {
    /// The receiver type as written: the extension's, or the impl block's head.
    pub(crate) recv: &'t ast::Type,
    pub(crate) func: &'t ast::FnDecl,
    /// The impl block's own `where` clause, which every one of its methods carries; empty for an extension.
    pub(crate) wheres: &'t [ast::WherePred],
    pub(crate) module: usize,
    /// The [`Globals::impls`] entry of the block a method comes from, `None` for an extension item.
    pub(crate) from_impl: Option<usize>,
}

/// One default-argument expression lowered to a compile-time constant (`spec/arguments.md`, AG2).
pub(crate) struct DefaultConst<'t> {
    pub(crate) func_id: usize,
    /// Index into `globals.sigs[func_id].params`.
    pub(crate) param_idx: usize,
    pub(crate) param_name: String,
    pub(crate) default: &'t ast::Expr,
}

/// Direct function and ADT reachability edges recorded for a cleanly checked constant.
pub(crate) type ConstDeps = (Vec<tir::FuncId>, Vec<(bool, usize)>);

/// A function body checked cleanly in an earlier `settle` pass (`0` requests, `0` diagnostics, `0` `Ty::Error`),
/// cached across passes of the same `settle` run along with its direct reachability edges for [`DemandWalker`].
pub(crate) struct CleanBody {
    pub(crate) func: tir::Function,
    /// The cache entry the body came from or went into, if any ([`crate::BodyKeys`]).
    pub(crate) key: Option<crate::cache::Fp>,
    pub(crate) closures: Vec<tir::Closure>,
    pub(crate) closure_base: usize,
    pub(crate) opaque_epoch: usize,
    pub(crate) direct_fns: Vec<tir::FuncId>,
    pub(crate) direct_adts: Vec<(bool, usize)>,
}

/// Everything the checker knows while it works on the program.
pub(crate) struct Sema<'t> {
    pub(crate) globals: Globals,
    /// The syntax tree of every module, parallel to [`Globals::modules`].
    pub(crate) module_asts: Vec<&'t ast::File>,
    /// The module that holds the program's `main`.
    pub(crate) entry: usize,
    pub(crate) tpl: Templates<'t>,
    pub(crate) src: AdtSrc<'t>,
    pub(crate) fn_items: tir::LazyVec<'t, FnItem<'t>>,
    /// Parallel to `fn_items`: whether the function is package-private.
    pub(crate) fn_private: Vec<bool>,
    /// What the program says of the first functions when it uses no more of them than their place: the functions of
    /// the libraries this run starts from. Empty when they were checked by this run.
    pub(crate) fn_headers: tir::LazyVec<'static, FnHeader>,
    /// `std.task.yield_if_needed` and `std.reactor.offload_blocking`, which code generation calls itself.
    pub(crate) task_poll: Option<FuncId>,
    pub(crate) offload_shim: Option<FuncId>,
    pub(crate) const_decls: tir::LazyVec<'t, NamedSrc<'t, ast::ConstDecl>>,
    /// Maps `(func_id, param_idx)` to the synthetic `ConstId` of its default argument (`spec/arguments.md`, AG2).
    pub(crate) default_const_ids: tir::FxHashMap<(usize, usize), tir::ConstId>,
    /// The synthetic constants for default arguments, in allocation order (starting after `const_decls.len()`).
    pub(crate) default_consts: Vec<DefaultConst<'t>>,
    pub(crate) alias_decls: tir::LazyVec<'t, NamedSrc<'t, ast::TypeAliasDecl>>,
    /// The `extern` declarations whose signatures are resolved once types and imports are known.
    pub(crate) extern_srcs: tir::LazyVec<'t, crate::declare::ExternSrc<'t>>,
    /// The extension method declarations, parallel to [`Globals::extensions`].
    pub(crate) extension_srcs: tir::LazyVec<'t, ExtensionSrc<'t>>,
    /// The `annotation` declarations, parallel to [`Globals::annotations`].
    pub(crate) annotation_srcs: tir::LazyVec<'t, &'t ast::AnnotationDecl>,
    /// The `extern "C" fn` definitions, for their C-ABI signature checks.
    pub(crate) export_srcs: Vec<(FuncId, &'t ast::ExternFnDecl)>,
    /// Generic functions whose bounds are resolved once imports are known.
    pub(crate) generic_fn_bounds: Vec<(usize, &'t ast::FnDecl, usize)>,
    /// Generic impls whose associated bindings name `Self`: resolved again after the instance exists.
    pub(crate) pending_assoc: tir::LazyVec<'t, PendingAssoc<'t>>,
    /// Inherited methods waiting for concrete interface arguments; drained by signature resolution.
    pub(crate) pending_defaults: Vec<crate::impls::PendingDefaults<'t>>,
    /// Every `Drop::drop` method and where it was declared, to check its signature once all are known.
    pub(crate) drop_checks: Vec<(FuncId, Span)>,
    /// Declare and check the entry package's `test` or `bench` items: what `carrot test` and `carrot bench` build.
    pub(crate) mode: crate::EntryMode,
    /// Functions declared only by `declare_tests`, including nested group helpers and generated wrappers.
    /// This range belongs to the entry package, never to a saved library.
    pub(crate) test_functions: std::ops::Range<usize>,
    /// The `test` blocks that were declared, in declaration order.
    pub(crate) tests: Vec<tir::TestEntry>,
    /// Process-level `#[before_all]` and `#[after_all]` lifecycle hooks (#1231).
    pub(crate) test_hooks: Vec<tir::TestHookEntry>,
    /// Functions marked `#[no_mutate]` (or inside a `#![no_mutate]` module) (#1226).
    pub(crate) no_mutate_funcs: Vec<FuncId>,
    /// The `bench` blocks that were declared, in declaration order (`spec/bench.md`).
    pub(crate) benches: Vec<tir::BenchEntry>,
    /// The `fuzz` targets that were declared, in declaration order (`spec/fuzz.md`).
    pub(crate) fuzzes: Vec<tir::FuzzEntry>,
    /// Record the source locations of dynamic-error conversions (a debug build; `spec/errors.md`, ERR7).
    pub(crate) traces: bool,
    /// Whether the generic-instance limit was already reported, so the passes after it do not repeat the error.
    pub(crate) instance_limit_reported: bool,
    /// Whether the inherent methods of a concrete `std` or official-package instance are created only when a lookup
    /// names them (`spec/query.md`, QL12).
    pub(crate) lazy_methods: bool,
    /// The methods registered but not created when they were, by the number [`crate::methods::Func::Deferred`] has.
    /// `None` once created.
    pub(crate) deferred_srcs: tir::LazyVec<'t, Option<DeferredMethod<'t>>>,
    /// The names that are never deferred: interface methods, and the members the compiler itself looks for.
    pub(crate) eager_method_names: tir::FxHashSet<String>,
    /// How many interfaces gave their methods' names to `eager_method_names`.
    pub(crate) eager_ifaces: usize,
    /// Set while impl blocks are registered, when one names a generic type whose instance does not exist yet.
    pub(crate) impl_needs_instance: bool,
    /// Where the paths, lines, and columns of trace frames come from.
    pub(crate) sources: &'t SourceMap,
    /// Number of `resolve_all` passes completed so far in this `Sema` run.
    pub(crate) resolve_passes: usize,
    /// Parallel to `fn_items`: true once `resolve_all` resolved this signature with no `Ty::Error`, no diagnostics,
    /// and no pending generic-instance requests, so subsequent `settle` passes skip re-resolving it (issue #1121).
    pub(crate) sig_clean: Vec<bool>,
    pub(crate) struct_clean: Vec<bool>,
    pub(crate) enum_clean: Vec<bool>,
    pub(crate) struct_cycle_free: Vec<bool>,
    pub(crate) enum_cycle_free: Vec<bool>,
    pub(crate) iface_clean: Vec<bool>,
    pub(crate) const_clean: Vec<bool>,
    pub(crate) default_sig_clean: Vec<bool>,
    pub(crate) pending_assoc_clean: Vec<bool>,
    pub(crate) generic_fn_bounds_clean: Vec<bool>,
    pub(crate) method_bounds_clean: Vec<bool>,
    pub(crate) extension_clean: Vec<bool>,
    pub(crate) aliases_clean: bool,
    pub(crate) externs_clean: bool,
    pub(crate) impl_methods_clean: Vec<bool>,
    pub(crate) impl_reqs_clean: Vec<bool>,
    pub(crate) impl_sigs_clean: Vec<bool>,
    pub(crate) clean_consts: Vec<Option<tir::Const>>,
    pub(crate) clean_const_deps: Vec<Option<ConstDeps>>,
    pub(crate) clean_bodies: tir::FxHashMap<usize, CleanBody>,
    pub(crate) first_dirty_impl_method: usize,
    pub(crate) first_dirty_impl_req: usize,
    pub(crate) first_dirty_impl_sig: usize,
    pub(crate) opaque_epoch: usize,
    /// The fingerprint of the files the declarations were made from ([`crate::cache::fp_of_files`]).
    pub(crate) declared_files: crate::cache::Fp,
    pub(crate) first_dirty_struct: usize,
    pub(crate) first_dirty_enum: usize,
    pub(crate) first_dirty_sig: usize,
    pub(crate) first_dirty_default_sig: usize,
    pub(crate) first_dirty_pending_assoc: usize,
    pub(crate) first_dirty_extension: usize,
    pub(crate) first_dirty_generic_fn_bound: usize,
    pub(crate) first_dirty_method_bound: usize,
    pub(crate) all_ifaces_clean: bool,
    pub(crate) all_consts_clean: bool,
    pub(crate) conversions_clean: bool,
    pub(crate) ext_problems_clean: Option<usize>,
    pub(crate) any_uses_clean: Option<usize>,
    /// Where the current round of the declaration phases starts (`spec/ctlib.md`, CL11): everything before it was
    /// declared by an earlier round, for packages checked before the ones being added now.
    pub(crate) start: Start,
    /// The round checks a library: every body with code is checked, not only what the entry package reaches.
    pub(crate) library: bool,
    /// The functions whose bodies did not check in the last pass of a library round: they are not frozen.
    pub(crate) library_failed: Vec<usize>,
    /// The keys of the checked libraries this run starts from, in the order of their chain (the first packages).
    pub(crate) library_keys: Vec<String>,
    /// How many constants those libraries declare.
    pub(crate) library_consts: usize,
    /// How many of those belong to the packages that come with the compiler, the first of the chain.
    pub(crate) bundled_consts: usize,
    /// The run makes the program of one library alone (`spec/ctlib.md`, CL14): every body that library froze is in
    /// it, and it has no `main`.
    pub(crate) library_program: Option<usize>,
    /// The functions of this round that are checked only when something uses them: the methods its impl blocks give
    /// the instances an earlier round made ([`Sema::add_impls_to_library_instances`]).
    pub(crate) on_demand_fns: tir::FxHashSet<usize>,
    /// Parallel to `frozen`: the library (its place in the chain) whose round checked the body, or [`NOT_FROZEN`].
    pub(crate) frozen_in: Vec<u32>,
    /// Parallel to the first `frozen.len()` functions: the body an earlier round checked, which later rounds reuse
    /// without checking it again (CL11). `None` for a function whose body was not checked.
    pub(crate) frozen: tir::LazyVec<'static, Option<FrozenBody>>,
    /// The closures the frozen bodies create, by the closure ids those bodies use: the first closures of every pass.
    pub(crate) frozen_closures: Vec<tir::Closure>,
    /// The declarations and encoding context of the state this Sema was read from (CL12), so the next save copies what
    /// was not made and keeps the numbering of the declarations the compiler made.
    pub(crate) snapshot_source: Option<std::rc::Rc<crate::snapshot::Named<'t>>>,
}

/// Where one round of the declaration phases starts, in each table they walk (`spec/ctlib.md`, CL11).
#[derive(Clone, Copy, Default)]
pub(crate) struct Start {
    pub(crate) module: usize,
    pub(crate) iface: usize,
    pub(crate) generic_adt: usize,
    pub(crate) extension: usize,
    pub(crate) annotation: usize,
    pub(crate) func: usize,
    pub(crate) strukt: usize,
    pub(crate) enumeration: usize,
    pub(crate) constant: usize,
    pub(crate) drop_check: usize,
    pub(crate) alias: usize,
    pub(crate) extern_src: usize,
    pub(crate) extern_id: usize,
    /// The impl blocks of generic types ([`Templates::impls`]).
    pub(crate) generic_impl: usize,
}

/// No library froze the body of a function ([`Sema::frozen_in`]).
pub(crate) const NOT_FROZEN: u32 = u32::MAX;

/// What a program says of a function it does not use.
#[derive(Clone)]
pub(crate) struct FnHeader {
    pub(crate) name: String,
    pub(crate) span: Span,
    pub(crate) symbolic: bool,
    pub(crate) exported: bool,
    pub(crate) internal: bool,
}

impl FnHeader {
    /// The function without a body.
    pub(crate) fn function(&self) -> tir::Function {
        tir::Function {
            name: self.name.clone(),
            span: self.span,
            params: Vec::new(),
            ret: Ty::Unit,
            ret_origins: Vec::new(),
            symbolic: self.symbolic,
            exported: self.exported,
            internal: self.internal,
            body_checked: false,
            memory_checked: false,
            no_const_conds: false,
            code: tir::Code::new(Vec::new(), tir::Block { stmts: Vec::new(), tail: None, close: self.span }).into(),
            memory: Default::default(),
        }
    }
}

/// A body checked in an earlier round, with the functions, types, and closures it reaches (CL11).
pub(crate) struct FrozenBody {
    pub(crate) func: Box<tir::Function>,
    pub(crate) direct_fns: Vec<tir::FuncId>,
    pub(crate) direct_adts: Vec<(bool, usize)>,
    /// The closures the body creates itself (not those its closures create).
    pub(crate) closures: Vec<usize>,
}

impl<'t> Sema<'t> {
    /// Builds the module and package tables from the parsed program. `entry_package` and `entry_module` select the
    /// file whose `main` is the program's entry point (an index into that package's modules).
    pub(crate) fn new(
        packages: &'t [crate::Package<'t>],
        entry_package: usize,
        entry_module: usize,
        mode: crate::EntryMode,
        traces: bool,
        sources: &'t SourceMap,
    ) -> Self {
        let mut sema = Sema::empty(mode, traces, sources);
        sema.add_packages(packages, 0..packages.len());
        sema.entry = sema.first_module_of(entry_package) + entry_module;
        sema
    }

    /// Every declaration phase, in order, for the modules added since the round started.
    pub(crate) fn declare_all(&mut self, diags: &mut Diagnostics) {
        self.declare_types(diags);
        self.find_lang_items();
        self.declare_values(diags);
        self.resolve_imports(diags);
        self.import_module_extensions(diags);
        self.install_prelude();
        self.declare_annotation_uses(diags);
        self.declare_bounds(diags);
        self.register_impls(diags);
        self.register_user_derives(diags);
        self.declare_identities(diags);
        self.register_extensions(diags);
    }

    /// Where a round that starts now starts: after everything declared so far.
    pub(crate) fn round_start(&self) -> Start {
        Start {
            module: self.module_asts.len(),
            iface: self.tpl.ifaces.len(),
            generic_adt: self.globals.generic_adts.len(),
            extension: self.extension_srcs.len(),
            annotation: self.annotation_srcs.len(),
            func: self.fn_items.len(),
            strukt: self.globals.structs.len(),
            enumeration: self.globals.enums.len(),
            constant: self.const_decls.len(),
            drop_check: self.drop_checks.len(),
            alias: self.alias_decls.len(),
            extern_src: self.extern_srcs.len(),
            extern_id: self.globals.externs.len(),
            generic_impl: self.tpl.impls.len(),
        }
    }

    /// Forgets the whole-table results of the passes before a new round adds declarations: what was clean for the
    /// tables an earlier round filled says nothing about what this round adds.
    pub(crate) fn reset_table_flags(&mut self) {
        self.aliases_clean = false;
        self.externs_clean = false;
        self.all_ifaces_clean = false;
        self.all_consts_clean = false;
        self.conversions_clean = false;
        self.ext_problems_clean = None;
        self.any_uses_clean = None;
    }

    /// The first module of `package`.
    pub(crate) fn first_module_of(&self, package: usize) -> usize {
        self.globals.modules.iter().position(|m| m.package == package).unwrap_or(self.globals.modules.len())
    }

    /// Adds the packages `range` of `packages` to the program: their package records and their modules, after
    /// everything already added. A package's id is its index in `packages`, so the packages before `range` must
    /// already have been added.
    pub(crate) fn add_packages(&mut self, packages: &'t [crate::Package<'t>], range: std::ops::Range<usize>) {
        debug_assert_eq!(self.globals.packages.len(), range.start);
        let globals = &mut self.globals;
        for package_id in range.clone() {
            let package = &packages[package_id];
            let first_module = globals.modules.len();
            globals.packages.push(PackageInfo {
                name: package.name.clone(),
                is_root: package.is_root,
                edition: package.edition,
                deps: package.deps.iter().cloned().collect(),
                root_module: package.root_module.map(|module| first_module + module),
                official: package.official.clone(),
            });
            for module in &package.modules {
                let id = globals.modules.len();
                globals.module_index.insert((package_id, module.path.join(".")), id);
                globals.modules.push(ModuleInfo {
                    package: package_id,
                    path: module.path.clone(),
                    file: module.file,
                    names: Default::default(),
                });
                self.module_asts.push(module.ast);
            }
        }
    }

    /// A checker with no packages yet.
    pub(crate) fn empty(mode: crate::EntryMode, traces: bool, sources: &'t SourceMap) -> Self {
        let globals = Globals::default();
        let module_asts = Vec::new();
        let entry = 0;
        Sema {
            globals,
            module_asts,
            entry,
            tpl: Templates::default(),
            src: AdtSrc::default(),
            fn_items: Default::default(),
            fn_private: Vec::new(),
            fn_headers: Default::default(),
            task_poll: None,
            offload_shim: None,
            const_decls: Default::default(),
            default_const_ids: tir::FxHashMap::default(),
            default_consts: Vec::new(),
            alias_decls: Default::default(),
            extern_srcs: Default::default(),
            extension_srcs: Default::default(),
            annotation_srcs: Default::default(),
            export_srcs: Vec::new(),
            generic_fn_bounds: Vec::new(),
            pending_assoc: Default::default(),
            pending_defaults: Vec::new(),
            drop_checks: Vec::new(),
            mode,
            test_functions: 0..0,
            tests: Vec::new(),
            test_hooks: Vec::new(),
            no_mutate_funcs: Vec::new(),
            benches: Vec::new(),
            fuzzes: Vec::new(),
            traces,
            instance_limit_reported: false,
            lazy_methods: false,
            deferred_srcs: Default::default(),
            eager_method_names: Default::default(),
            eager_ifaces: 0,
            impl_needs_instance: false,
            sources,
            resolve_passes: 0,
            sig_clean: Vec::new(),
            struct_clean: Vec::new(),
            enum_clean: Vec::new(),
            struct_cycle_free: Vec::new(),
            enum_cycle_free: Vec::new(),
            iface_clean: Vec::new(),
            const_clean: Vec::new(),
            default_sig_clean: Vec::new(),
            pending_assoc_clean: Vec::new(),
            generic_fn_bounds_clean: Vec::new(),
            method_bounds_clean: Vec::new(),
            extension_clean: Vec::new(),
            aliases_clean: false,
            externs_clean: false,
            impl_methods_clean: Vec::new(),
            impl_reqs_clean: Vec::new(),
            impl_sigs_clean: Vec::new(),
            clean_consts: Vec::new(),
            clean_const_deps: Vec::new(),
            clean_bodies: Default::default(),
            first_dirty_impl_method: 0,
            first_dirty_impl_req: 0,
            first_dirty_impl_sig: 0,
            opaque_epoch: 0,
            declared_files: Default::default(),
            first_dirty_struct: 0,
            first_dirty_enum: 0,
            first_dirty_sig: 0,
            first_dirty_default_sig: 0,
            first_dirty_pending_assoc: 0,
            first_dirty_extension: 0,
            first_dirty_generic_fn_bound: 0,
            first_dirty_method_bound: 0,
            all_ifaces_clean: false,
            all_consts_clean: false,
            conversions_clean: false,
            ext_problems_clean: None,
            any_uses_clean: None,
            start: Start::default(),
            library: false,
            library_failed: Vec::new(),
            library_keys: Vec::new(),
            library_consts: 0,
            bundled_consts: 0,
            library_program: None,
            on_demand_fns: Default::default(),
            frozen_in: Vec::new(),
            frozen: Default::default(),
            frozen_closures: Vec::new(),
            snapshot_source: None,
        }
    }

    /// Adds a function to check and gives it a placeholder signature until its types are resolved.
    pub(crate) fn push_fn(&mut self, item: FnItem<'t>) -> FuncId {
        let id = FuncId(self.fn_items.len());
        self.globals.sigs.push(Signature::placeholder());
        self.globals.fn_unsafe.push(item.is_unsafe);
        self.globals.fn_spans.push(item.decl.name.span);
        self.fn_private.push(item.decl.is_priv);
        match item.name.as_str() {
            "std.task.yield_if_needed" => self.task_poll = Some(id),
            "std.reactor.offload_blocking" => self.offload_shim = Some(id),
            _ => {}
        }
        self.fn_items.push(item);
        self.sig_clean.push(false);
        id
    }

    /// The file diagnostics with no better location point at.
    pub(crate) fn entry_file(&self) -> FileId {
        self.globals.modules[self.entry].file
    }
}

impl<'a> FnItem<'a> {
    /// A plain function or method: no type parameters, checked as written.
    pub(crate) fn plain(decl: &'a ast::FnDecl, name: String, module: usize, self_ty: Option<Ty>) -> FnItem<'a> {
        FnItem {
            decl,
            name,
            module,
            self_ty,
            subst: Vec::new(),
            bounds: Vec::new(),
            symbolic: false,
            check_body: true,
            is_unsafe: decl.is_unsafe,
            is_exported: false,
        }
    }
}

impl<'t> Sema<'t> {
    /// Signatures and bodies, until no pass asks for an instance that does not exist yet. Each pass starts from
    /// clean diagnostics, so only the last pass's errors are reported.
    pub(crate) fn settle(
        &mut self,
        diags: &mut Diagnostics,
        cache: &mut CheckCache,
    ) -> Option<(tir::LazyVec<'static, tir::Function>, Vec<tir::Const>, Vec<tir::Closure>)> {
        let file = self.entry_file();
        self.declared_files = crate::cache::fp_of_files(&self.globals.embedded.borrow());
        let mut sig_diags;
        let mut body_diags;
        // What allocating an instance reports (a duplicate method, a bound that fails) is reported once, by the
        // pass that allocated it: the passes after it start from clean diagnostics.
        let mut alloc_diags = Diagnostics::default();
        let mut bodies_time = std::time::Duration::ZERO;
        let checked = loop {
            loop {
                sig_diags = Diagnostics::default();
                self.resolve_all(&mut sig_diags);
                // A default method with a newly resolved interface argument needs its signature resolved too.
                let made_defaults = self.resolve_pending_defaults(&mut alloc_diags, &mut sig_diags);
                if !self.drain(file, &mut alloc_diags) && !made_defaults {
                    break;
                }
            }
            crate::validate::check_impl_methods(
                &self.globals,
                &mut self.impl_methods_clean,
                &mut self.first_dirty_impl_method,
                &mut sig_diags,
            );
            body_diags = Diagnostics::default();
            // The concrete types of `impl Interface` returns come first: a body that calls one is checked against it.
            self.resolve_opaque_returns(&mut body_diags);
            let bodies_start = std::time::Instant::now();
            let uses_before_bodies = self.globals.any.borrow().uses.len();
            let checked = self.check_bodies(&mut body_diags, cache)?;
            bodies_time += bodies_start.elapsed();
            // Impl signatures and requirements may substitute generic instances, so they run inside the loop:
            // what they request is allocated by the drain below and checked again on the next pass.
            crate::validate::check_impl_requirements(
                &self.globals,
                &mut self.impl_reqs_clean,
                &mut self.first_dirty_impl_req,
                &mut body_diags,
            );
            crate::validate::check_impl_signatures(
                &self.globals,
                &mut self.impl_sigs_clean,
                &mut self.first_dirty_impl_sig,
                &mut body_diags,
            );
            if !self.drain(file, &mut alloc_diags) {
                // The declarations and bodies are at a fixed point. Only failed arguments can still
                // be waiting; a later library round must not inherit those pending defaults.
                self.pending_defaults.clear();
                // The `any` types the last bodies wrote have not been checked by a pass's resolution: no pass follows.
                self.globals.check_any_uses_from(uses_before_bodies, &mut body_diags);
                break checked;
            }
        };
        cache.record_timings(std::time::Duration::ZERO, bodies_time);
        diags.absorb(alloc_diags);
        // At the instance limit the instances that were never allocated are `Error` types, and the errors the
        // passes found follow from that; the limit is the one error worth reporting.
        if !self.instance_limit_reported {
            diags.absorb(sig_diags);
            diags.absorb(body_diags);
        }
        cache.record_library_bodies(checked.used_frozen.len());
        Some(self.materialize_bodies(checked))
    }

    /// The declaration-level checks that need every body done, and the finished program.
    pub(crate) fn finish(
        mut self,
        functions: tir::LazyVec<'static, tir::Function>,
        consts: Vec<tir::Const>,
        closures: Vec<tir::Closure>,
        diags: &mut Diagnostics,
    ) -> tir::Program {
        // A test or bench build replaces the program's entry point with its dispatcher: the user's `main` is not
        // run, and a package whose items all live in other files needs none.
        let main = if self.mode.wants_main() && self.library_program.is_none() { self.find_main(diags) } else { None };
        self.check_declarations(&consts, diags);
        let mut owners: Vec<Option<u32>> =
            self.frozen_in.iter().map(|&layer| (layer != NOT_FROZEN).then_some(layer)).collect();
        for (id, _) in &self.export_srcs {
            // An exported function has a C symbol, which each program defines itself.
            if let Some(owner) = owners.get_mut(id.0) {
                *owner = None;
            }
        }
        let precompiled = (!self.library_keys.is_empty()).then(|| tir::Precompiled {
            layers: (self.library_keys.iter().zip(&self.globals.packages))
                .map(|(key, package)| tir::LibraryLayer { package: package.name.clone(), key: key.clone() })
                .collect(),
            owners,
            private: std::mem::take(&mut self.fn_private),
            consts: self.library_consts,
        });
        let extra_consts = self.extra_consts(&consts);
        let (any_ifaces, any_vtables, any_type_ids) = self.globals.any_program_ifaces();
        let allocator_fns = self.globals.allocator_fns();
        let builtin_derive_methods = self.derive_methods();
        let global_alloc_ty = self.globals.global_alloc_ty.clone();
        let Globals { structs, enums, sigs, externs, embedded, .. } = self.globals;
        let (structs, enums) = with_derive_methods(builtin_derive_methods, structs, enums);
        let externs = externs
            .into_iter()
            .map(|e| tir::ExternFn {
                symbol: e.symbol,
                params: e.sig.params.into_iter().map(|p| p.ty).collect(),
                ret: e.sig.ret,
                vararg: e.vararg,
                blocking: e.blocking,
            })
            .collect();
        tir::Program {
            functions,
            closures,
            consts,
            structs,
            enums,
            signatures: sigs,
            externs,
            main,
            tests: self.tests,
            test_hooks: self.test_hooks,
            no_mutate_funcs: self.no_mutate_funcs,
            benches: self.benches,
            fuzzes: self.fuzzes,
            fuzz_target: None,
            static_init: None,
            any_ifaces,
            any_vtables,
            any_type_ids,
            // The checker keeps portable names (CL19); a build watches the files themselves.
            build_inputs: (embedded.into_inner().iter())
                .map(|name| carrot_diag::resolve_portable(name).display().to_string())
                .collect(),
            allocator_fns,
            global_alloc_ty,
            precompiled,
            evaluated: Vec::new(),
            bundled_consts: self.bundled_consts,
            extra_consts,
        }
    }

    /// Per constant of `consts`, whether it belongs to a package no root package reaches: one the program has only
    /// because the bundle of the official packages does (`spec/ctlib.md`, CL17). Empty when there is none.
    fn extra_consts(&self, consts: &[tir::Const]) -> Vec<bool> {
        if self.library || self.library_program.is_some() {
            return Vec::new();
        }
        let reached = self.globals.reached_packages();
        if reached.iter().all(|&r| r) {
            return Vec::new();
        }
        let files: tir::FxHashSet<FileId> =
            (self.globals.modules.iter()).filter(|m| !reached[m.package]).map(|m| m.file).collect();
        consts.iter().map(|c| files.contains(&c.span.file)).collect()
    }

    /// Runs the memory checks on the bodies of a library round, so that no program on top of the library does
    /// (`spec/ctlib.md`, CL11). A body that did not check is not frozen, and neither are the closures only it makes:
    /// they are not checked here.
    pub(crate) fn check_memory(
        &mut self,
        memory: tir::MemoryCheck,
        functions: &mut tir::LazyVec<'static, tir::Function>,
        consts: &[tir::Const],
        closures: &mut [tir::Closure],
        diags: &mut Diagnostics,
    ) {
        for &i in &self.library_failed {
            functions[i].body_checked = false;
            let mut made = crate::bodies::closure_ids(&functions[i].body);
            while let Some(c) = made.pop() {
                closures[c].func.body_checked = false;
                made.extend(crate::bodies::closure_ids(&closures[c].func.body));
            }
        }
        let (any_ifaces, ..) = self.globals.any_program_ifaces();
        let (structs, enums) =
            with_derive_methods(self.derive_methods(), self.globals.structs.clone(), self.globals.enums.clone());
        let bodies = tir::Bodies {
            functions,
            closures,
            consts: &consts[self.start.constant..],
            structs: &structs,
            enums: &enums,
            signatures: &mut self.globals.sigs,
            any_ifaces: &any_ifaces,
        };
        memory(bodies, diags);
    }

    /// The declaration checks that need every body done. What an earlier round declared was checked by it: a library
    /// with a problem is not one.
    pub(crate) fn check_declarations(&self, consts: &[tir::Const], diags: &mut Diagnostics) {
        check_const_cycles(consts, &self.const_decls, self.start.constant, diags);
        let mut checks = Diagnostics::default();
        self.check_drop_signatures(&mut checks);
        self.check_export_signatures(&mut checks);
        check_public_signatures(&self.globals, &self.fn_items, &self.start, &mut checks);
        validate_derives(&self.globals, &self.start, &mut checks);
        diags.absorb(checks);
    }

    /// The hand-written interface methods of every type, [`Globals::derive_methods_from`] where this round starts.
    pub(crate) fn derive_methods(&self) -> Vec<crate::globals::BuiltinDeriveMethods> {
        self.globals.derive_methods_from(self.start.strukt, self.start.enumeration)
    }

    fn find_main(&self, diags: &mut Diagnostics) -> Option<FuncId> {
        let module = &self.globals.modules[self.entry];
        match module.values.get("main") {
            Some(&Global::Func(id)) => {
                let f = self.fn_items[id.0].decl;
                // `fn main(): Result<...>` is the other accepted form (`spec/errors.md`, ERR8), but only when the
                // `Result` is written directly. An alias declared in this file is renamed by the parser
                // (`carrot_syntax::error_item`), so `main` here is the unit wrapper and passes; an alias of a `Result`
                // imported from another module is not renamed, so it is still E0003 (`spec/type-aliases.md`, AL7).
                let result_main = f.ret.as_ref().is_some_and(|ty| {
                    matches!(&ty.kind, ast::TypeKind::Path(segs)
                        if segs.len() == 1 && segs[0].name.name == "Result")
                });
                let ret = &self.globals.sigs[id.0].ret;
                let returns_ok = *ret == Ty::Unit
                    || (result_main && (self.globals.result_parts(ret).is_some() || matches!(ret, Ty::Error)));
                if !f.params.is_empty() || !returns_ok {
                    diags.error(
                        Code::TYPE_MISMATCH,
                        f.name.span,
                        "`main` must take no parameters and return nothing, or return a `Result<...>` written directly",
                    );
                }
                Some(id)
            }
            _ => {
                diags.error(Code::UNKNOWN_NAME, Span::new(module.file, 0, 0), "the program has no `main` function");
                None
            }
        }
    }

    /// An `extern "C" fn` must use the C ABI: ABI "C", no generics or receiver, `own` parameters only (they are
    /// the by-value ones), no `...`, and only C-ABI types (issues #489 and #490).
    fn check_export_signatures(&self, diags: &mut Diagnostics) {
        for record in self.globals.structs.iter_from(self.start.strukt).map(|(_, record)| record) {
            if record.packed.is_none() {
                continue;
            }
            for field in &record.fields {
                if field.ty != Ty::Error && !self.globals.is_c_abi_field(&field.ty) {
                    diags
                        .error(
                            Code::C_ABI,
                            field.span,
                            "a packed C record requires C-compatible fields without Drop (CU2)",
                        )
                        .label(field.span, "unsupported packed field");
                }
            }
        }
        let mut js_exports = tir::FxHashMap::default();
        for &(func, e) in &self.export_srcs {
            let decl = &e.decl;
            if e.abi == "js" {
                let module = self.fn_items[func.0].module;
                let package = self.globals.modules[module].package;
                if !tir::target::current().is_browser() {
                    diags.error(
                        Code::C_ABI,
                        e.abi_span,
                        "`extern \"js\"` requires the wasm32-unknown-unknown browser target",
                    );
                    continue;
                }
                if !self.globals.packages[package].is_root {
                    diags.error(Code::C_ABI, e.abi_span, "only the entry package can define JavaScript exports");
                }
                let name = decl.name.name.as_str();
                if matches!(name, "main" | "memory" | "carrot_start" | "carrot_alloc" | "carrot_free")
                    || name.starts_with("__")
                {
                    diags.error(
                        Code::C_ABI,
                        decl.name.span,
                        "this JavaScript export name is reserved by the browser runtime",
                    );
                }
                if let Some(first) = js_exports.insert(name, decl.name.span) {
                    diags
                        .error(
                            Code::DUPLICATE_NAME,
                            decl.name.span,
                            format!("JavaScript export `{name}` is defined more than once"),
                        )
                        .label(first, "first export");
                }
                if decl.is_priv
                    || decl.is_unsafe
                    || decl.is_vararg
                    || !decl.generics.is_empty()
                    || !decl.where_clause.is_empty()
                    || !decl.preds.is_empty()
                    || !decl.annotations.is_empty()
                {
                    diags.error(
                        Code::C_ABI,
                        decl.name.span,
                        "a JavaScript export must be a public, safe, concrete function without annotations or varargs",
                    );
                }
                let scalar = |ty: &Ty| {
                    matches!(
                        ty,
                        Ty::Int(tir::IntTy::I32 | tir::IntTy::U32 | tir::IntTy::I64 | tir::IntTy::U64)
                            | Ty::Float(tir::FloatTy::F32 | tir::FloatTy::F64)
                    )
                };
                if let Some(sig) = self.globals.sigs.get(func.0) {
                    if sig.params.iter().any(|p| !scalar(&p.ty) || p.by_ref || p.mut_param)
                        || (!scalar(&sig.ret) && sig.ret != Ty::Unit)
                    {
                        diags.error(Code::C_ABI, decl.name.span, "JavaScript exports accept i32, u32, i64, u64, f32 or f64 by value and may return one scalar or unit");
                    }
                }
                continue;
            }
            let modern = self.globals.edition_of(self.fn_items[func.0].module) >= crate::Edition::E2027;
            if e.abi != "C" {
                diags.error(Code::C_ABI, e.abi_span, format!("the `{}` ABI cannot be exported; only \"C\"", e.abi));
            }
            if !decl.generics.is_empty() || !decl.where_clause.is_empty() {
                diags.error(Code::C_ABI, decl.name.span, "an exported function cannot be generic");
            }
            if decl.is_vararg {
                diags.error(Code::C_ABI, decl.name.span, "an exported function cannot take variadic arguments");
            }
            for p in &decl.params {
                match &p.kind {
                    ast::ParamKind::SelfParam => {
                        diags.error(Code::C_ABI, p.span, "an exported function cannot take `self`");
                    }
                    ast::ParamKind::Named { ty, .. } if modern => {
                        if p.convention != ast::Convention::Read || matches!(ty.kind, ast::TypeKind::Ref { .. }) {
                            diags.error(
                                Code::C_ABI,
                                p.span,
                                "an exported function parameter is passed by value in C; write it as a plain value `x: T`",
                            );
                        }
                    }
                    ast::ParamKind::Named { .. } if p.convention != ast::Convention::Own => {
                        diags.error(
                            Code::C_ABI,
                            p.span,
                            "an exported function parameter is passed by value in C; declare it `own`",
                        );
                    }
                    ast::ParamKind::Named { .. } => {}
                }
            }
            if let Some(sig) = self.globals.sigs.get(func.0) {
                let bad = sig
                    .params
                    .iter()
                    .map(|p| &p.ty)
                    .chain(std::iter::once(&sig.ret))
                    .find(|ty| **ty != Ty::Unit && **ty != Ty::Error && !self.globals.is_c_abi_value(ty));
                if let Some(ty) = bad {
                    diags.error(
                        Code::C_ABI,
                        decl.name.span,
                        crate::resolve::c_abi_rejection(ty, "the C ABI of an exported function"),
                    );
                }
            }
        }
    }

    /// `drop` must be `fn drop(mut self)` and return nothing. `mut self` is the only receiver that is
    /// passed by address and borrowed exclusively; a read-only `self` is not mutable enough, and `own self`
    /// would move the value that is being dropped.
    fn check_drop_signatures(&self, diags: &mut Diagnostics) {
        for &(id, span) in &self.drop_checks[self.start.drop_check..] {
            let sig = &self.globals.sigs[id.0];
            let receiver = sig.params.first();
            let mut_self = receiver.is_some_and(|p| p.by_ref && p.exclusive);
            if !(sig.has_self && sig.params.len() == 1 && mut_self && sig.ret == Ty::Unit) {
                // Each edition spells the exclusive receiver its own way (`spec/reference-parameters.md`, BP4).
                let modern = self.globals.edition_of(self.fn_items[id.0].module) >= crate::Edition::E2027;
                let receiver = if modern { "&mut self" } else { "mut self" };
                diags.error(
                    Code::TYPE_MISMATCH,
                    span,
                    format!("`drop` must be declared as `fn drop({receiver})` and return nothing"),
                );
            }
        }
    }
}

/// Gives each type the functions of its hand-written interface methods.
fn with_derive_methods(
    methods: Vec<crate::globals::BuiltinDeriveMethods>,
    structs: tir::LazyVec<'static, tir::StructDef>,
    enums: tir::LazyVec<'static, tir::EnumDef>,
) -> (tir::LazyVec<'static, tir::StructDef>, tir::LazyVec<'static, tir::EnumDef>) {
    let methods: tir::FxHashMap<_, _> =
        methods.into_iter().map(|(key, eq, lt, clone, hash)| (key, (eq, lt, clone, hash))).collect();
    let methods = std::rc::Rc::new(methods);
    let set = move |key: (bool, usize), derives: &mut tir::Derives| {
        let Some(&(eq, lt, clone, hash)) = methods.get(&key) else { return };
        derives.eq_method = eq;
        derives.lt_method = lt;
        derives.clone_method = clone.or(derives.clone_method);
        derives.hash_method = hash;
    };
    let of_enums = set.clone();
    (
        structs.changed(move |i, def| set((false, i), &mut def.derives)),
        enums.changed(move |i, def| of_enums((true, i), &mut def.derives)),
    )
}
