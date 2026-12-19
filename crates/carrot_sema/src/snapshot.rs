//! The state of a checked library, written to bytes and read back (`spec/ctlib.md`, CL12): what a library round
//! leaves in [`Sema`], so a later run starts its own round from it instead of checking the library again.
//!
//! Most of the state is plain data, written with the codec macros of `carrot_ctlib` in the order of each type's
//! fields; a field added to one of these types without its entry here is a compile error. What refers to the
//! library's syntax trees is written as a position: the declarations are numbered by a walk of the library's
//! modules that both sides make, so a reference is the declaration's kind and number. A declaration the compiler
//! made itself (a lowered `error enum`, a derived impl) is not in any file: it is written out in full in a table of
//! its own, and its number follows those of the files' declarations.
//!
//! The big tables (functions, signatures, checked bodies, the methods of each type) are lists of parts that can each be
//! read alone, so a program reads the entries it uses.

use crate::aliases::GenericAlias;
use crate::annotations::{AnnotationInfo, AnnotationUse};
use crate::any::AnyState;
use crate::consteval::ConstExpr;
use crate::declare::ExternSrc;
use crate::generics::{
    Bound, GenericAdt, GenericFn, GenericMethod, Head, IfaceMethod, ImplInfo, InterfaceInfo, Request,
};
use crate::globals::{
    DeriveQuery, ExtensionInfo, ExternInfo, FromImpl, Global, Globals, ModuleInfo, ModuleNames, OpIfaces, OpaqueRet,
    PackageInfo, Prelude, TypeName,
};
use crate::methods::{Func, MethodInfo, MethodTable};
use crate::session::{
    AdtSrc, AdtSrcEntry, DefaultConst, DeferredMethod, ExtensionSrc, FnHeader, FnItem, FrozenBody, ImplTemplate,
    MethodTemplate, NamedSrc, PendingAssoc, Sema, Start, Templates,
};
use crate::{Edition, EntryMode};
use carrot_ctlib::codec::{Context, DResult, Decode, Decoder, Encode, EncodedParts, Encoder, Leaked, Parts};
use carrot_ctlib::format::Error;
use carrot_diag::{FileId, SourceMap};
use carrot_syntax::ast;
use carrot_tir::LazyVec;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

carrot_ctlib::codec_struct!(AnnotationInfo {
    name,
    module,
    span,
    is_repeatable,
    value,
    targets,
    requires,
    conflicts,
    defaults,
    fields_checked
});
carrot_ctlib::codec_struct!(AnnotationUse { annotation, decl, value });
carrot_ctlib::codec_struct!(AnyState {
    ifaces,
    iface_index,
    names,
    methods,
    supers,
    uses,
    type_ids,
    type_id_index,
    vtables,
    vtable_index
});
carrot_ctlib::codec_enum!(ConstExpr {
    0 => Lit(f0),
    1 => Param(f0),
    2 => Neg(f0),
    3 => Bin(f0, f1, f2),
});
carrot_ctlib::codec_enum!(Bound {
    0 => User(f0, f1),
    1 => Copy,
    2 => Clone,
    3 => Eq,
    4 => Ord,
    5 => Hash,
    6 => Default,
    7 => From(f0),
    8 => TryFrom(f0),
    9 => Fn(f0, f1),
    10 => ConstOf(f0),
    11 => Projected(f0, f1),
});
carrot_ctlib::codec_struct!(IfaceMethod { name, sig, has_default, is_const, is_unsafe, generic, params, bounds });
carrot_ctlib::codec_struct!(InterfaceInfo { name, module, params, bounds, requires, assoc, assoc_bounds, methods });
carrot_ctlib::codec_struct!(GenericAdt {
    name,
    module,
    is_priv,
    is_enum,
    params,
    bounds,
    defaults,
    decl,
    decl_span,
    identity
});
carrot_ctlib::codec_struct!(GenericFn { name, module, is_unsafe, params, bounds, decl, identity, recv, hidden, preds });
carrot_ctlib::codec_enum!(Head {
    0 => Plain(f0),
    1 => Generic(f0),
    2 => Builtin,
});
carrot_ctlib::codec_struct!(ImplInfo { head, iface, iface_args, params, args, wheres, free, assoc, span });
carrot_ctlib::codec_struct!(GenericMethod { template, identity, params, bounds, hidden });
carrot_ctlib::codec_enum!(Request {
    0 => Adt(f0, f1),
    1 => Func(f0, f1),
    2 => Method(f0, f1),
    3 => DeferredMethod(f0, f1),
    4 => BuiltinMethodTemplate { iface, method, self_ty, iface_args },
});
carrot_ctlib::codec_enum!(Global {
    0 => Func(f0),
    1 => Const(f0),
    2 => Static(f0),
    3 => Generic(f0),
    4 => Extern(f0),
});
carrot_ctlib::codec_enum!(TypeName {
    0 => Struct(f0),
    1 => Enum(f0),
    2 => Alias(f0),
    3 => GenericAdt(f0),
    4 => GenericAlias(f0),
});
carrot_ctlib::codec_struct!(ModuleInfo { package, path, file, names });
carrot_ctlib::codec_struct!(ModuleNames {
    values,
    types,
    ifaces,
    modules,
    extensions,
    value_priv,
    type_priv,
    iface_priv,
    extension_priv,
    annotations,
    annotation_priv,
    reexported_values,
    reexported_types,
    reexported_ifaces,
    reexported_modules,
    reexported_extensions,
    reexported_annotations,
    module_imports
});
carrot_ctlib::codec_struct!(ExtensionInfo {
    name,
    recv,
    module,
    params,
    recv_params,
    bounds,
    generic,
    func,
    span,
    from_impl
});
carrot_ctlib::codec_struct!(Prelude { aliases, exports });
carrot_ctlib::codec_struct!(PackageInfo { name, is_root, edition, deps, root_module, official });
carrot_ctlib::codec_struct!(ExternInfo { symbol, sig, vararg, blocking });
carrot_ctlib::codec_struct!(OpaqueRet { fn_index, bound, span, struct_id, concrete });
carrot_ctlib::codec_struct!(FromImpl { target, source, func, span });
carrot_ctlib::codec_struct!(OpIfaces {
    add,
    sub,
    mul,
    div,
    rem,
    bitand,
    bitor,
    bitxor,
    neg,
    not,
    eq,
    ord,
    index,
    index_mut
});
carrot_ctlib::codec_struct!(Globals {
    instance_name_counts,
    modules,
    prelude,
    packages,
    module_index,
    aliases,
    structs,
    enums,
    struct_refs,
    enum_refs,
    struct_pkg,
    enum_pkg,
    adt_priv,
    extensions,
    builtin_impl_methods,
    methods,
    derive_methods,
    extended_types,
    drop_methods,
    sigs,
    opaques,
    const_tys,
    const_kinds,
    const_names,
    fn_unsafe,
    c_functions,
    fn_spans,
    interfaces,
    generic_adts,
    generic_fns,
    impls,
    adt_instances,
    adt_origin,
    fn_instances,
    externs,
    extern_symbols,
    from_impls,
    try_from_impls,
    fn_bounds,
    fn_bound_srcs,
    generic_aliases,
    alias_depth,
    sym_exprs,
    const_inits,
    embedded,
    from_methods,
    requests,
    call_origins,
    instance_origins,
    annotations,
    annotation_uses,
    std_modules,
    iterator_iface,
    distinct_item_fns,
    iterable_iface,
    parallel_ifaces,
    from_iterator_iface,
    double_ended_iface,
    display_iface,
    debug_iface,
    clone_iface,
    default_iface,
    hash_iface,
    serialize_iface,
    deserialize_iface,
    de_error_ty,
    send_iface,
    sync_iface,
    op_ifaces,
    allocator_iface,
    global_alloc_ty,
    error_iface,
    error_ty,
    lang_option,
    lang_list,
    lang_list_into_iter,
    lang_map,
    lang_map_into_iter,
    lang_manually_drop,
    lang_array_into_iter,
    lang_iter_mut,
    lang_range,
    lang_result,
    error_plain,
    error_at,
    error_frame,
    error_context,
    assert_fn,
    assert_eq_gen,
    assert_ne_gen,
    debug_assert_fn,
    debug_assert_eq_gen,
    debug_assert_ne_gen,
    test_assert,
    test_assert_eq,
    test_assert_ne,
    testing_caller_fn,
    location_from_str_fn,
    assert_error_ty,
    snapshot_gen,
    snapshot_debug_gen,
    snapshot_display_gen,
    io_error_kind_ty,
    parse_int_error_ty,
    alloc_error_ty,
    try_from_int_error_ty,
    method_templates,
    method_instances,
    builtin_method_templates,
    any,
    allocator_requests,
    marker_active,
    derive_active,
    embeds,
    asked,
    impure,
    located,
});

carrot_ctlib::codec_struct!(MethodInfo { func, is_priv, is_const, span, package });
carrot_ctlib::codec_enum!(Func {
    0 => Created(f0),
    1 => Deferred(f0),
});
carrot_ctlib::codec_struct!(MethodTable { types, tables, created });
carrot_ctlib::codec_struct!(FnHeader { name, span, symbolic, exported, internal });
carrot_ctlib::codec_struct!(FrozenBody { func, direct_fns, direct_adts, closures });
carrot_ctlib::codec_enum!(DeriveQuery {
    0 => Clone,
    1 => Eq,
    2 => Ord,
    3 => Hash,
    4 => Default,
    5 => KeyHash,
});
carrot_ctlib::codec_enum!(Edition {
    0 => E2024,
    1 => E2026,
    2 => E2027,
});
carrot_ctlib::codec_enum!(EntryMode {
    0 => Build,
    1 => Test,
    2 => Bench,
    3 => Fuzz,
    4 => Lint,
});
carrot_ctlib::codec_struct!(Start {
    module,
    iface,
    generic_adt,
    extension,
    annotation,
    func,
    strukt,
    enumeration,
    constant,
    drop_check,
    alias,
    extern_src,
    extern_id,
    generic_impl,
});

carrot_ctlib::codec_struct!(GenericAlias { module, decl });

/// A declaration of a library's file, named by its item and its number among the item's declarations of its kind.
trait Declaration: Sized {
    /// The kind's number in [`Out::numbers`].
    const KIND: usize;
    fn find(item: &ast::Item, n: usize) -> Option<&Self>;
}

/// The declarations an item holds one of at most.
macro_rules! declaration {
    ($($kind:literal => $t:ident: $($item:ident($v:ident) => $decl:expr),+;)*) => {$(
        impl Declaration for ast::$t {
            const KIND: usize = $kind;
            fn find(item: &ast::Item, n: usize) -> Option<&Self> {
                match item {
                    $(ast::Item::$item($v) if n == 0 => Some($decl),)+
                    _ => None,
                }
            }
        }
    )*};
}

declaration! {
    1 => StructDecl: Struct(s) => s, Annotation(a) => &a.value;
    2 => EnumDecl: Enum(e) => e;
    3 => InterfaceDecl: Interface(i) => i;
    4 => ImplBlock: Impl(b) => b;
    5 => ConstDecl: Const(c) => c;
    6 => TypeAliasDecl: TypeAlias(a) => a;
    7 => AnnotationDecl: Annotation(a) => a;
    8 => ExternFnDecl: ExternFn(x) => x;
}

impl Declaration for ast::FnDecl {
    const KIND: usize = 0;
    fn find(item: &ast::Item, n: usize) -> Option<&Self> {
        match item {
            ast::Item::Impl(b) => b.methods.get(n),
            ast::Item::Interface(i) => i.methods.get(n).map(|m| &m.decl),
            ast::Item::Extern(b) => b.decls.get(n),
            ast::Item::Fn(f) if n == 0 => Some(f),
            ast::Item::Extension(x) if n == 0 => Some(&x.func),
            ast::Item::ExternFn(x) if n == 0 => Some(&x.decl),
            _ => None,
        }
    }
}

/// How many kinds of declaration there are.
const KINDS: usize = 9;

/// The number a declaration reference names: a declaration of a file, or one the compiler made.
#[derive(Clone, Copy)]
enum DeclNum {
    /// The module, the item, and the number in it ([`Declaration`]).
    File(usize, usize, usize),
    /// Its place in the kind's table of declarations in no file.
    Made(usize),
}

/// The writing side: the bytes, the number of every declaration a reference can name, and the declarations that are in
/// no file, written out.
pub(crate) struct Out {
    e: Encoder,
    /// By kind and address: the number of the declaration.
    numbers: HashMap<(usize, usize), DeclNum>,
    made: [Vec<Vec<u8>>; KINDS],
}

/// The reading side: the bytes, and the declarations the numbers name.
pub(crate) struct In<'a, 't> {
    d: &'a mut Decoder<'static>,
    decls: &'a Rc<Named<'t>>,
}

/// The declarations of the library's files, and the ones that are in none. Kept with the state read, so the next save
/// can copy the parts that were not made and keep the numbering of the declarations that are in no file.
pub(crate) struct Named<'t> {
    asts: Vec<&'t ast::File>,
    made: [Parts; KINDS],
    context: Context,
    /// The declarations in no file that this run has decoded so far, by kind and address, and their place in `made`.
    made_ptrs: RefCell<HashMap<(usize, usize), usize>>,
}

/// A value that refers to the library's syntax trees, or holds one that does.
trait Snap<'t>: Sized {
    fn put(&self, out: &mut Out);
    fn get(input: &mut In<'_, 't>) -> DResult<Self>;
}

impl<'t, T: Declaration + Encode + Decode + 'static> Snap<'t> for &'t T {
    fn put(&self, out: &mut Out) {
        let key = (T::KIND, *self as *const T as usize);
        let n = match out.numbers.get(&key) {
            Some(&n) => n,
            None => {
                let item = out.made[T::KIND].len();
                let n = DeclNum::Made(item);
                out.numbers.insert(key, n);
                let decl = out.e.apart(|e| (**self).encode(e));
                out.made[T::KIND].push(decl);
                n
            }
        };
        match n {
            DeclNum::File(module, item, inner) => {
                out.e.uint(0);
                module.encode(&mut out.e);
                item.encode(&mut out.e);
                inner.encode(&mut out.e);
            }
            DeclNum::Made(item) => {
                out.e.uint(1);
                item.encode(&mut out.e);
            }
        }
    }
    fn get(input: &mut In<'_, 't>) -> DResult<Self> {
        match input.d.tag()? {
            0 => {
                let (module, item, n) = <(usize, usize, usize)>::decode(input.d)?;
                input
                    .decls
                    .asts
                    .get(module)
                    .and_then(|file| file.item(item))
                    .and_then(|item| T::find(item, n))
                    .ok_or(Error::Malformed("a declaration number is out of range"))
            }
            1 => {
                let index = usize::decode(input.d)?;
                if index >= input.decls.made[T::KIND].len() {
                    return Err(Error::Malformed("a declaration number is out of range"));
                }
                let decl: &'static T = input.decls.context.leak::<T>(input.decls.made[T::KIND].get(index));
                input.decls.made_ptrs.borrow_mut().entry((T::KIND, decl as *const T as usize)).or_insert(index);
                Ok(decl)
            }
            _ => Err(Error::Malformed("a declaration mark is neither 0 nor 1")),
        }
    }
}

/// A table whose entries are read one by one.
impl<'t, T: Snap<'t> + 't> Snap<'t> for LazyVec<'t, T> {
    fn put(&self, out: &mut Out) {
        let origin = self.origin().and_then(|origin| origin.downcast_ref::<EncodedParts>());
        let copy = origin.filter(|source| out.e.can_copy(source.context()));
        let parts: Vec<Vec<u8>> = (0..self.len())
            .map(|i| {
                if !self.is_made(i)
                    && let Some(source) = copy
                    && let Some(bytes) = source.get(i)
                {
                    return bytes.to_vec();
                }
                let outer = out.e.begin_apart();
                self[i].put(out);
                out.e.end_apart(outer)
            })
            .collect();
        out.e.list(parts.len(), |e, i| e.buf.extend_from_slice(&parts[i]));
    }
    fn get(input: &mut In<'_, 't>) -> DResult<Self> {
        let parts = input.d.parts()?;
        let (context, decls) = (input.d.context(), input.decls.clone());
        let origin = Rc::new(EncodedParts::new(parts, context.clone()));
        let load = move |i| context.read(parts.get(i), |d| T::get(&mut In { d, decls: &decls }));
        Ok(LazyVec::new(parts.len(), Rc::new(load)).with_origin(origin))
    }
}

/// A part of a declaration (a type, a path segment, an expression) is written out in full: it is small, and
/// nothing compares it by address.
macro_rules! snap_part {
    ($($t:ty),*) => {$(
        impl<'t> Snap<'t> for &'t $t {
            fn put(&self, out: &mut Out) {
                self.encode(&mut out.e);
            }
            fn get(input: &mut In<'_, 't>) -> DResult<Self> {
                <&'static $t>::decode(input.d)
            }
        }
    )*};
}

snap_part!(ast::Type, ast::PathSegment, ast::Expr);

impl<'t> Snap<'t> for &'t [ast::WherePred] {
    fn put(&self, out: &mut Out) {
        self.encode(&mut out.e);
    }
    fn get(input: &mut In<'_, 't>) -> DResult<Self> {
        Ok(<&'static Vec<ast::WherePred>>::decode(input.d)?.as_slice())
    }
}

/// Plain data inside a value that also holds references.
macro_rules! snap_plain {
    ($($t:ty),*) => {$(
        impl<'t> Snap<'t> for $t {
            fn put(&self, out: &mut Out) {
                self.encode(&mut out.e);
            }
            fn get(input: &mut In<'_, 't>) -> DResult<Self> {
                <$t>::decode(input.d)
            }
        }
    )*};
}

snap_plain!(usize, carrot_tir::FuncId);

impl<'t, T: Snap<'t>> Snap<'t> for Vec<T> {
    fn put(&self, out: &mut Out) {
        out.e.uint(self.len() as u128);
        for v in self {
            v.put(out);
        }
    }
    fn get(input: &mut In<'_, 't>) -> DResult<Self> {
        let n = input.d.count()?;
        let mut items = Vec::with_capacity(n);
        for _ in 0..n {
            items.push(T::get(input)?);
        }
        Ok(items)
    }
}

impl<'t, T: Snap<'t>> Snap<'t> for Option<T> {
    fn put(&self, out: &mut Out) {
        match self {
            None => out.e.buf.push(0),
            Some(v) => {
                out.e.buf.push(1);
                v.put(out);
            }
        }
    }
    fn get(input: &mut In<'_, 't>) -> DResult<Self> {
        match input.d.tag()? {
            0 => Ok(None),
            1 => Ok(Some(T::get(input)?)),
            _ => Err(Error::Malformed("an option tag is neither 0 nor 1")),
        }
    }
}

impl<'t, A: Snap<'t>, B: Snap<'t>> Snap<'t> for (A, B) {
    fn put(&self, out: &mut Out) {
        self.0.put(out);
        self.1.put(out);
    }
    fn get(input: &mut In<'_, 't>) -> DResult<Self> {
        let a = A::get(input)?;
        Ok((a, B::get(input)?))
    }
}

impl<'t, A: Snap<'t>, B: Snap<'t>, C: Snap<'t>> Snap<'t> for (A, B, C) {
    fn put(&self, out: &mut Out) {
        self.0.put(out);
        self.1.put(out);
        self.2.put(out);
    }
    fn get(input: &mut In<'_, 't>) -> DResult<Self> {
        let a = A::get(input)?;
        let b = B::get(input)?;
        Ok((a, b, C::get(input)?))
    }
}

/// A struct whose fields mix references (`ref`) and plain data, in field order.
macro_rules! snap_struct {
    ($t:ident $(<$p:ty>)? { $($f:ident $(: $r:ident)?),* $(,)? }) => {
        impl<'t> Snap<'t> for $t<'t $(, $p)?> {
            fn put(&self, out: &mut Out) {
                $( snap_struct!(@put self, out, $f $(: $r)?); )*
            }
            fn get(input: &mut In<'_, 't>) -> DResult<Self> {
                Ok($t { $( $f: snap_struct!(@get input $(: $r)?) ),* })
            }
        }
    };
    (@put $s:ident, $out:ident, $f:ident: ref) => { Snap::put(&$s.$f, $out) };
    (@put $s:ident, $out:ident, $f:ident) => { Encode::encode(&$s.$f, &mut $out.e) };
    (@get $input:ident: ref) => { Snap::get($input)? };
    (@get $input:ident) => { Decode::decode($input.d)? };
}

snap_struct!(FnItem { decl: ref, name, module, self_ty, subst, bounds, symbolic, check_body, is_unsafe, is_exported });
snap_struct!(DeferredMethod { self_ty, decl: ref, module, subst, bounds, free, check_body });
snap_struct!(Templates { structs: ref, enums: ref, fns: ref, ifaces: ref, impls: ref, impls_of, methods: ref });
snap_struct!(MethodTemplate {
    decl: ref,
    identity,
    name,
    module,
    self_ty,
    base_subst,
    base_bounds,
    params,
    bounds,
    free_bounds,
    is_unsafe,
});
snap_struct!(ImplTemplate { decl: ref, module, template, params, args, wheres, free, iface, iface_args, is_drop });
snap_struct!(AdtSrcEntry<ast::StructDecl> { decl: ref, subst, bounds, module });
snap_struct!(AdtSrcEntry<ast::EnumDecl> { decl: ref, subst, bounds, module });
snap_struct!(AdtSrc { structs: ref, enums: ref });
snap_struct!(PendingAssoc { index, decl: ref, generic, self_ty, subst, bounds, module, iface: ref, template });
snap_struct!(NamedSrc<ast::ConstDecl> { decl: ref, module });
snap_struct!(NamedSrc<ast::TypeAliasDecl> { decl: ref, module });
snap_struct!(ExtensionSrc { recv: ref, func: ref, wheres: ref, module, from_impl });
snap_struct!(DefaultConst { func_id, param_idx, param_name, default: ref });
snap_struct!(ExternSrc { decl: ref, module, extern_id });

/// A file that is not the library's is written by its id; the library's files by their position among its modules.
const NO_FILE: FileId = FileId(u32::MAX);

/// Writes the state a library round left in `sema`. Its modules are `sema.module_asts`; a run that reads the bytes
/// back passes the same modules, parsed from the same text (the cache key makes sure of it).
pub(crate) fn save(sema: &Sema) -> Vec<u8> {
    let Sema {
        globals,
        tpl,
        src,
        fn_items,
        fn_private,
        fn_headers,
        task_poll,
        offload_shim,
        const_decls,
        default_consts,
        alias_decls,
        extern_srcs,
        extension_srcs,
        annotation_srcs,
        export_srcs,
        generic_fn_bounds,
        pending_assoc,
        pending_defaults,
        default_const_ids,
        drop_checks,
        tests,
        test_hooks,
        no_mutate_funcs,
        benches,
        fuzzes,
        instance_limit_reported,
        lazy_methods,
        eager_method_names,
        eager_ifaces,
        impl_needs_instance,
        resolve_passes,
        sig_clean,
        struct_clean,
        enum_clean,
        struct_cycle_free,
        enum_cycle_free,
        iface_clean,
        const_clean,
        default_sig_clean,
        pending_assoc_clean,
        generic_fn_bounds_clean,
        method_bounds_clean,
        extension_clean,
        aliases_clean,
        externs_clean,
        impl_methods_clean,
        impl_reqs_clean,
        impl_sigs_clean,
        clean_consts,
        clean_const_deps,
        clean_bodies: _,
        first_dirty_impl_method,
        first_dirty_impl_req,
        first_dirty_impl_sig,
        opaque_epoch,
        first_dirty_struct,
        first_dirty_enum,
        first_dirty_sig,
        first_dirty_default_sig,
        first_dirty_pending_assoc,
        first_dirty_extension,
        first_dirty_generic_fn_bound,
        first_dirty_method_bound,
        all_ifaces_clean,
        all_consts_clean,
        conversions_clean,
        ext_problems_clean,
        any_uses_clean,
        start,
        library,
        library_failed,
        library_keys: _,
        library_consts: _,
        bundled_consts,
        library_program: _,
        on_demand_fns: _,
        frozen_in,
        frozen,
        frozen_closures,
        deferred_srcs,
        module_asts,
        entry: _,
        mode: _,
        test_functions: _,
        traces: _,
        sources: _,
        // A program on top of the library reads its own ([`Sema::settle`]).
        declared_files: _,
        snapshot_source,
    } = sema;
    debug_assert!(pending_defaults.is_empty(), "a checked library has resolved its inherited methods");
    let mut numbers: HashMap<(usize, usize), DeclNum> = HashMap::new();
    for (m, ast) in module_asts.iter().enumerate() {
        // An item decoded alone is a value of its own, so both are named.
        for (i, item) in ast.items.iter().enumerate().chain(ast.items_alone()) {
            macro_rules! number {
                ($($t:ident)*) => {$(
                    for (n, d) in (0..).map_while(|n| ast::$t::find(item, n)).enumerate() {
                        numbers.insert((ast::$t::KIND, d as *const _ as usize), DeclNum::File(m, i, n));
                    }
                )*};
            }
            number!(FnDecl StructDecl EnumDecl InterfaceDecl ImplBlock ConstDecl TypeAliasDecl AnnotationDecl ExternFnDecl);
        }
    }
    let source = snapshot_source.as_ref();
    let mut e = match source {
        Some(source) => Encoder::with_table_of(NO_FILE, &source.context),
        None => Encoder::with_table(NO_FILE),
    };
    e.files = Some(globals.modules.iter().enumerate().map(|(i, m)| (m.file.0, i as u32)).collect());
    // The declarations the compiler made keep their place, and their numbering starts after them.
    let mut made: [Vec<Vec<u8>>; KINDS] = Default::default();
    if let Some(source) = source.filter(|source| e.can_copy(&source.context)) {
        for (kind, decls) in made.iter_mut().enumerate() {
            for i in 0..source.made[kind].len() {
                decls.push(source.made[kind].get(i).to_vec());
            }
        }
        for (&(kind, ptr), &item) in source.made_ptrs.borrow().iter() {
            numbers.insert((kind, ptr), DeclNum::Made(item));
        }
    }
    let mut out = Out { e, numbers, made };
    globals.encode(&mut out.e);
    tpl.put(&mut out);
    src.put(&mut out);
    fn_items.put(&mut out);
    fn_private.encode(&mut out.e);
    fn_headers.encode(&mut out.e);
    task_poll.encode(&mut out.e);
    offload_shim.encode(&mut out.e);
    const_decls.put(&mut out);
    default_consts.put(&mut out);
    alias_decls.put(&mut out);
    extern_srcs.put(&mut out);
    extension_srcs.put(&mut out);
    annotation_srcs.put(&mut out);
    export_srcs.put(&mut out);
    generic_fn_bounds.put(&mut out);
    pending_assoc.put(&mut out);
    default_const_ids.encode(&mut out.e);
    drop_checks.encode(&mut out.e);
    tests.encode(&mut out.e);
    test_hooks.encode(&mut out.e);
    no_mutate_funcs.encode(&mut out.e);
    benches.encode(&mut out.e);
    fuzzes.encode(&mut out.e);
    instance_limit_reported.encode(&mut out.e);
    lazy_methods.encode(&mut out.e);
    eager_method_names.encode(&mut out.e);
    eager_ifaces.encode(&mut out.e);
    impl_needs_instance.encode(&mut out.e);
    resolve_passes.encode(&mut out.e);
    sig_clean.encode(&mut out.e);
    struct_clean.encode(&mut out.e);
    enum_clean.encode(&mut out.e);
    struct_cycle_free.encode(&mut out.e);
    enum_cycle_free.encode(&mut out.e);
    iface_clean.encode(&mut out.e);
    const_clean.encode(&mut out.e);
    default_sig_clean.encode(&mut out.e);
    pending_assoc_clean.encode(&mut out.e);
    generic_fn_bounds_clean.encode(&mut out.e);
    method_bounds_clean.encode(&mut out.e);
    extension_clean.encode(&mut out.e);
    aliases_clean.encode(&mut out.e);
    externs_clean.encode(&mut out.e);
    impl_methods_clean.encode(&mut out.e);
    impl_reqs_clean.encode(&mut out.e);
    impl_sigs_clean.encode(&mut out.e);
    clean_consts.encode(&mut out.e);
    clean_const_deps.encode(&mut out.e);
    first_dirty_impl_method.encode(&mut out.e);
    first_dirty_impl_req.encode(&mut out.e);
    first_dirty_impl_sig.encode(&mut out.e);
    opaque_epoch.encode(&mut out.e);
    first_dirty_struct.encode(&mut out.e);
    first_dirty_enum.encode(&mut out.e);
    first_dirty_sig.encode(&mut out.e);
    first_dirty_default_sig.encode(&mut out.e);
    first_dirty_pending_assoc.encode(&mut out.e);
    first_dirty_extension.encode(&mut out.e);
    first_dirty_generic_fn_bound.encode(&mut out.e);
    first_dirty_method_bound.encode(&mut out.e);
    all_ifaces_clean.encode(&mut out.e);
    all_consts_clean.encode(&mut out.e);
    conversions_clean.encode(&mut out.e);
    ext_problems_clean.encode(&mut out.e);
    any_uses_clean.encode(&mut out.e);
    start.encode(&mut out.e);
    library.encode(&mut out.e);
    library_failed.encode(&mut out.e);
    bundled_consts.encode(&mut out.e);
    frozen_in.encode(&mut out.e);
    frozen.encode(&mut out.e);
    frozen_closures.encode(&mut out.e);
    deferred_srcs.put(&mut out);
    // The declarations made by the compiler come before everything that may name them.
    let Out { mut e, made, .. } = out;
    let state = std::mem::take(&mut e.buf);
    for decls in &made {
        e.list(decls.len(), |e, i| e.buf.extend_from_slice(&decls[i]));
    }
    e.buf.extend_from_slice(&state);
    e.finish_table()
}

/// Reads back what [`save`] wrote, for the library whose modules are `module_asts` (their files are `files`, in the
/// order of the modules). `None` if the bytes are damaged.
pub(crate) fn load<'t>(
    bytes: &'static [u8],
    module_asts: Vec<&'t ast::File>,
    files: Vec<FileId>,
    mode: EntryMode,
    traces: bool,
    sources: &'t SourceMap,
) -> Option<Sema<'t>> {
    let mut d = Decoder::with_table(bytes, NO_FILE, files.clone().into(), leaked(bytes, files)).ok()?;
    let mut made = Vec::with_capacity(KINDS);
    for _ in 0..KINDS {
        made.push(d.parts().ok()?);
    }
    let decls = Rc::new(Named {
        asts: module_asts.clone(),
        made: made.try_into().ok()?,
        context: d.context(),
        made_ptrs: Default::default(),
    });
    let mut input = In { d: &mut d, decls: &decls };
    let sema = read(&mut input, module_asts, mode, traces, sources, decls.clone()).ok()?;
    d.at_end().then_some(sema)
}

/// What the reads of `bytes` with these `files` kept, so a process that checks many times keeps it once.
fn leaked(bytes: &'static [u8], files: Vec<FileId>) -> Leaked {
    type Reads = HashMap<(usize, Vec<FileId>), Leaked>;
    thread_local!(static READS: RefCell<Reads> = RefCell::default());
    READS.with(|reads| reads.borrow_mut().entry((bytes.as_ptr() as usize, files)).or_default().clone())
}

fn read<'t>(
    input: &mut In<'_, 't>,
    module_asts: Vec<&'t ast::File>,
    mode: EntryMode,
    traces: bool,
    sources: &'t SourceMap,
    source: Rc<Named<'t>>,
) -> DResult<Sema<'t>> {
    let globals = Decode::decode(input.d)?;
    let tpl = Snap::get(input)?;
    let src = Snap::get(input)?;
    let fn_items = Snap::get(input)?;
    let fn_private = Decode::decode(input.d)?;
    let fn_headers = Decode::decode(input.d)?;
    let task_poll = Decode::decode(input.d)?;
    let offload_shim = Decode::decode(input.d)?;
    let const_decls = Snap::get(input)?;
    let default_consts = Snap::get(input)?;
    let alias_decls = Snap::get(input)?;
    let extern_srcs = Snap::get(input)?;
    let extension_srcs = Snap::get(input)?;
    let annotation_srcs = Snap::get(input)?;
    let export_srcs = Snap::get(input)?;
    let generic_fn_bounds = Snap::get(input)?;
    let pending_assoc = Snap::get(input)?;
    let default_const_ids = Decode::decode(input.d)?;
    let drop_checks = Decode::decode(input.d)?;
    let tests = Decode::decode(input.d)?;
    let test_hooks = Decode::decode(input.d)?;
    let no_mutate_funcs = Decode::decode(input.d)?;
    let benches = Decode::decode(input.d)?;
    let fuzzes = Decode::decode(input.d)?;
    let instance_limit_reported = Decode::decode(input.d)?;
    let lazy_methods = Decode::decode(input.d)?;
    let eager_method_names = Decode::decode(input.d)?;
    let eager_ifaces = Decode::decode(input.d)?;
    let impl_needs_instance = Decode::decode(input.d)?;
    let resolve_passes = Decode::decode(input.d)?;
    let sig_clean = Decode::decode(input.d)?;
    let struct_clean = Decode::decode(input.d)?;
    let enum_clean = Decode::decode(input.d)?;
    let struct_cycle_free = Decode::decode(input.d)?;
    let enum_cycle_free = Decode::decode(input.d)?;
    let iface_clean = Decode::decode(input.d)?;
    let const_clean = Decode::decode(input.d)?;
    let default_sig_clean = Decode::decode(input.d)?;
    let pending_assoc_clean = Decode::decode(input.d)?;
    let generic_fn_bounds_clean = Decode::decode(input.d)?;
    let method_bounds_clean = Decode::decode(input.d)?;
    let extension_clean = Decode::decode(input.d)?;
    let aliases_clean = Decode::decode(input.d)?;
    let externs_clean = Decode::decode(input.d)?;
    let impl_methods_clean = Decode::decode(input.d)?;
    let impl_reqs_clean = Decode::decode(input.d)?;
    let impl_sigs_clean = Decode::decode(input.d)?;
    let clean_consts = Decode::decode(input.d)?;
    let clean_const_deps = Decode::decode(input.d)?;
    let first_dirty_impl_method = Decode::decode(input.d)?;
    let first_dirty_impl_req = Decode::decode(input.d)?;
    let first_dirty_impl_sig = Decode::decode(input.d)?;
    let opaque_epoch = Decode::decode(input.d)?;
    let first_dirty_struct = Decode::decode(input.d)?;
    let first_dirty_enum = Decode::decode(input.d)?;
    let first_dirty_sig = Decode::decode(input.d)?;
    let first_dirty_default_sig = Decode::decode(input.d)?;
    let first_dirty_pending_assoc = Decode::decode(input.d)?;
    let first_dirty_extension = Decode::decode(input.d)?;
    let first_dirty_generic_fn_bound = Decode::decode(input.d)?;
    let first_dirty_method_bound = Decode::decode(input.d)?;
    let all_ifaces_clean = Decode::decode(input.d)?;
    let all_consts_clean = Decode::decode(input.d)?;
    let conversions_clean = Decode::decode(input.d)?;
    let ext_problems_clean = Decode::decode(input.d)?;
    let any_uses_clean = Decode::decode(input.d)?;
    let start = Decode::decode(input.d)?;
    let library = Decode::decode(input.d)?;
    let library_failed = Decode::decode(input.d)?;
    let bundled_consts = Decode::decode(input.d)?;
    let frozen_in = Decode::decode(input.d)?;
    let frozen = Decode::decode(input.d)?;
    let frozen_closures = Decode::decode(input.d)?;
    let deferred_srcs = Snap::get(input)?;
    Ok(Sema {
        globals,
        tpl,
        src,
        fn_items,
        fn_private,
        fn_headers,
        task_poll,
        offload_shim,
        const_decls,
        default_consts,
        alias_decls,
        extern_srcs,
        extension_srcs,
        annotation_srcs,
        export_srcs,
        generic_fn_bounds,
        pending_assoc,
        pending_defaults: Vec::new(),
        default_const_ids,
        drop_checks,
        tests,
        test_hooks,
        no_mutate_funcs,
        benches,
        fuzzes,
        instance_limit_reported,
        lazy_methods,
        eager_method_names,
        eager_ifaces,
        impl_needs_instance,
        resolve_passes,
        sig_clean,
        struct_clean,
        enum_clean,
        struct_cycle_free,
        enum_cycle_free,
        iface_clean,
        const_clean,
        default_sig_clean,
        pending_assoc_clean,
        generic_fn_bounds_clean,
        method_bounds_clean,
        extension_clean,
        aliases_clean,
        externs_clean,
        impl_methods_clean,
        impl_reqs_clean,
        impl_sigs_clean,
        clean_consts,
        clean_const_deps,
        clean_bodies: Default::default(),
        first_dirty_impl_method,
        first_dirty_impl_req,
        first_dirty_impl_sig,
        opaque_epoch,
        declared_files: Default::default(),
        first_dirty_struct,
        first_dirty_enum,
        first_dirty_sig,
        first_dirty_default_sig,
        first_dirty_pending_assoc,
        first_dirty_extension,
        first_dirty_generic_fn_bound,
        first_dirty_method_bound,
        all_ifaces_clean,
        all_consts_clean,
        conversions_clean,
        ext_problems_clean,
        any_uses_clean,
        start,
        library,
        library_failed,
        library_keys: Vec::new(),
        library_consts: 0,
        bundled_consts,
        library_program: None,
        on_demand_fns: Default::default(),
        frozen_in,
        frozen,
        frozen_closures,
        deferred_srcs,
        module_asts,
        entry: 0,
        test_functions: 0..0,
        mode,
        traces,
        sources,
        snapshot_source: Some(source),
    })
}
