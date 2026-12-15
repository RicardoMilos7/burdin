//! Checks that look at the whole set of declarations once everything is resolved.

use crate::generics::Head;
use crate::globals::Globals;
use crate::session::AdtSrc;
use carrot_diag::{Code, Diagnostics};
use carrot_tir::Ty;

/// The struct or enum an impl's own methods are registered on: the type itself, the instance whose arguments are
/// the impl's pattern (the identity instance for an impl that names the type's parameters), or `None` when no such
/// instance exists.
fn impl_instance(globals: &Globals, info: &crate::generics::ImplInfo) -> Option<(bool, usize)> {
    match info.head {
        Head::Plain(key) => Some(key),
        Head::Builtin => None,
        Head::Generic(template) => {
            let identity = globals.generic_adts[template].identity;
            let own = globals.adt_instances.get(&(template, info.args.clone())).copied();
            own.or_else(|| crate::impl_match::is_plain_pattern(&info.args).then_some(identity))
        }
    }
}

/// An impl block's methods by name, with their functions and the spans they are declared at.
type ImplMethods = Vec<(String, carrot_tir::FuncId, carrot_diag::Span)>;

/// The type an impl block's methods take as `Self`, and those methods by name with their functions and spans:
/// the struct or enum instance's methods table, or the methods of an impl on a built-in type
/// (`spec/impls.md`, IM10), whose `Self` is the head with the impl's parameters in it.
fn impl_self_and_methods(
    globals: &Globals,
    index: usize,
    info: &crate::generics::ImplInfo,
) -> Option<(Ty, ImplMethods)> {
    if info.head == Head::Builtin {
        let methods = globals
            .extensions
            .iter()
            .filter(|e| e.from_impl == Some(index))
            .filter_map(|e| Some((e.name.clone(), e.func?, e.span)))
            .collect();
        return Some((info.args.first()?.clone(), methods));
    }
    let key = impl_instance(globals, info)?;
    let (is_enum, id) = key;
    let ty =
        if is_enum { Ty::Enum(globals.enum_refs[id].clone()) } else { Ty::Struct(globals.struct_refs[id].clone()) };
    let methods = globals.interfaces[info.iface]
        .methods
        .iter()
        .filter_map(|m| {
            let method = globals.methods.get(key, &m.name)?;
            Some((m.name.clone(), method.created()?, method.span))
        })
        .collect();
    Some((ty, methods))
}

/// E0140: the implementing type must have every method of the interface that has no default, either in the impl block
/// or as its own method (`spec/impls.md`, IM12). It runs once every signature is resolved, so the type's own methods
/// are known whichever block comes first. A built-in head's methods are the block's own, which
/// `check_missing_methods` already checked.
pub(crate) fn check_impl_methods(
    globals: &Globals,
    clean: &mut [bool],
    first_dirty: &mut usize,
    diags: &mut Diagnostics,
) {
    while *first_dirty < clean.len() && clean[*first_dirty] {
        *first_dirty += 1;
    }
    for (index, info) in globals.impls.iter().enumerate().skip(*first_dirty) {
        if clean.get(index).copied().unwrap_or(false) {
            continue;
        }
        if info.head == Head::Builtin {
            if let Some(slot) = clean.get_mut(index) {
                *slot = true;
            }
            continue;
        }
        let Some((_, methods)) = impl_self_and_methods(globals, index, info) else { continue };
        let diags_before = diags.len();
        let iface = &globals.interfaces[info.iface];
        for m in iface.methods.iter().filter(|m| !m.has_default) {
            if !methods.iter().any(|(n, ..)| *n == m.name) {
                let what = if m.is_const { "associated constant" } else { "method" };
                let d = diags.error(
                    Code::MISSING_INTERFACE_METHOD,
                    info.span,
                    format!("this implementation of `{}` is missing the {what} `{}`", iface.name, m.name),
                );
                d.label(info.span, format!("missing `{}`", m.name));
            }
        }
        if diags.len() == diags_before
            && let Some(slot) = clean.get_mut(index)
        {
            *slot = true;
        }
    }
}

/// E0141: an impl of an interface must also implement everything the interface requires, and bind each associated
/// type to a type that meets its declared bounds.
pub(crate) fn check_impl_requirements(
    globals: &Globals,
    clean: &mut [bool],
    first_dirty: &mut usize,
    diags: &mut Diagnostics,
) {
    while *first_dirty < clean.len() && clean[*first_dirty] {
        *first_dirty += 1;
    }
    for (index, info) in globals.impls.iter().enumerate().skip(*first_dirty) {
        if clean.get(index).copied().unwrap_or(false) {
            continue;
        }
        let Some((ty, _)) = impl_self_and_methods(globals, index, info) else { continue };
        let diags_before = diags.len();
        let reqs_before = globals.requests.borrow().len();
        let iface = &globals.interfaces[info.iface];
        check_assoc_bounds(globals, info, &ty, diags);
        // A generic interface's `requires` bounds name its parameters; the impl's arguments replace them.
        let subst: Vec<(String, Ty)> = iface.params.iter().cloned().zip(info.iface_args.iter().cloned()).collect();
        for r in &iface.requires {
            let bound = globals.subst_bound(r, &subst);
            if !globals.satisfies(&ty, &bound, &info.wheres) {
                diags.error(
                    Code::BOUND_NOT_SATISFIED,
                    info.span,
                    format!(
                        "`{}` requires `{}`, which `{ty}` does not implement",
                        iface.name,
                        globals.bound_name(&bound)
                    ),
                );
            }
        }
        let clean_entry = diags.len() == diags_before
            && globals.requests.borrow().len() == reqs_before
            && !crate::resolve::ty_has_error(&ty)
            && info.iface_args.iter().all(|a| !crate::resolve::ty_has_error(a))
            && info.assoc.iter().all(|(_, a)| !crate::resolve::ty_has_error(a));
        if clean_entry && let Some(slot) = clean.get_mut(index) {
            *slot = true;
        }
    }
}

/// E0141: each associated type an impl binds meets the bounds its interface declares on it (`type Iter: Iterator<T>`,
/// `spec/associated-types.md`, AT2).
fn check_assoc_bounds(globals: &Globals, info: &crate::generics::ImplInfo, ty: &Ty, diags: &mut Diagnostics) {
    let iface = &globals.interfaces[info.iface];
    let mut subst: Vec<(String, Ty)> = iface.params.iter().cloned().zip(info.iface_args.iter().cloned()).collect();
    subst.push(("Self".to_string(), ty.clone()));
    for (k, name) in iface.assoc.iter().enumerate() {
        let Some((_, binding)) = info.assoc.iter().find(|(n, _)| n == name) else { continue };
        if *binding == Ty::Error {
            continue;
        }
        for b in &iface.assoc_bounds[k] {
            let bound = globals.subst_bound(b, &subst);
            if !globals.satisfies(binding, &bound, &info.wheres) {
                diags.error(
                    Code::BOUND_NOT_SATISFIED,
                    info.span,
                    format!(
                        "`{}` requires its associated type `{name}` to implement `{}`, which `{binding}` does not",
                        iface.name,
                        globals.bound_name(&bound)
                    ),
                );
            }
        }
    }
}

/// E0003: a method in a `Type: Interface` implementation must have the interface method's signature: the same
/// receiver and conventions, the same parameter types, and the same return type (issue #68).
pub(crate) fn check_impl_signatures(
    globals: &Globals,
    clean: &mut [bool],
    first_dirty: &mut usize,
    diags: &mut Diagnostics,
) {
    while *first_dirty < clean.len() && clean[*first_dirty] {
        *first_dirty += 1;
    }
    for (index, info) in globals.impls.iter().enumerate().skip(*first_dirty) {
        if clean.get(index).copied().unwrap_or(false) {
            continue;
        }
        let Some((self_ty, methods)) = impl_self_and_methods(globals, index, info) else { continue };
        let diags_before = diags.len();
        let reqs_before = globals.requests.borrow().len();
        let mut all_resolved =
            !crate::resolve::ty_has_error(&self_ty) && info.iface_args.iter().all(|a| !crate::resolve::ty_has_error(a));
        let mut env: Vec<(String, Ty)> = vec![("Self".to_string(), self_ty)];
        // A generic interface's parameters stand for the impl's arguments in every method signature.
        env.extend(globals.interfaces[info.iface].params.iter().cloned().zip(info.iface_args.iter().cloned()));
        for expected in &globals.interfaces[info.iface].methods {
            let Some(&(_, func, span)) = methods.iter().find(|(n, ..)| *n == expected.name) else { continue };
            // A method with its own type parameters (`fn map<U>`) has no single concrete signature to compare; its
            // calls are checked against the bounds instead.
            if expected.generic || globals.method_templates.contains_key(&func) {
                continue;
            }
            let got = &globals.sigs[func.0];
            let want_params: Vec<carrot_tir::ParamSig> =
                expected.sig.params.iter().map(|p| globals.subst_param(p, &env)).collect();
            let want_ret = globals.subst_ty(&expected.sig.ret, &env);
            // A generic instance the substitution needed may not exist yet; the next pass compares it.
            if want_ret == Ty::Error || want_params.iter().any(|p| p.ty == Ty::Error) {
                all_resolved = false;
                continue;
            }
            if crate::resolve::sig_has_error(got)
                || crate::resolve::ty_has_error(&want_ret)
                || want_params.iter().any(|p| crate::resolve::ty_has_error(&p.ty))
            {
                all_resolved = false;
            }
            let mut what = Vec::new();
            if got.has_self != expected.sig.has_self {
                what.push(if expected.sig.has_self { "it needs a receiver" } else { "it must not have a receiver" });
            }
            if got.params.len() != want_params.len() {
                what.push("it has a different number of parameters");
            }
            for (i, (g, w)) in got.params.iter().zip(&want_params).enumerate() {
                if g.ty != w.ty {
                    what.push(if i == 0 && got.has_self {
                        "the receiver type differs"
                    } else {
                        "a parameter type differs"
                    });
                } else if (g.by_ref != w.by_ref
                    || g.own != w.own
                    || g.mut_param != w.mut_param
                    || g.exclusive != w.exclusive)
                    && !same_by_value(g, w)
                {
                    what.push(if i == 0 && got.has_self {
                        "the receiver convention differs"
                    } else {
                        "a parameter convention differs"
                    });
                }
            }
            if got.ret != want_ret {
                what.push("the return type differs");
            }
            if globals.fn_unsafe[func.0] != expected.is_unsafe {
                what.push("`unsafe` differs");
            }
            if !what.is_empty() {
                what.dedup();
                diags.error(
                    Code::TYPE_MISMATCH,
                    span,
                    format!(
                        "method `{}` does not match the signature of `{}`: {}",
                        expected.name,
                        globals.interfaces[info.iface].name,
                        what.join(", ")
                    ),
                );
            }
        }
        if all_resolved
            && diags.len() == diags_before
            && globals.requests.borrow().len() == reqs_before
            && let Some(slot) = clean.get_mut(index)
        {
            *slot = true;
        }
    }
}

/// Two parameters written by value at edition 2027 (`self`, `x: T`) where one maps to the read-only convention, as a
/// `Copy` type's does, and the other to `own`, as a type parameter's does (BP14): a copy is a move of a `Copy` value,
/// so an impl for a `Copy` type matches an interface whose `Self` or parameter is generic.
fn same_by_value(g: &carrot_tir::ParamSig, w: &carrot_tir::ParamSig) -> bool {
    use carrot_tir::ParamSurface as S;
    let read = |p: &carrot_tir::ParamSig| p.by_ref && !p.own && !p.mut_param && !p.exclusive;
    let own = |p: &carrot_tir::ParamSig| !p.by_ref && p.own && !p.mut_param;
    g.written == S::Value && w.written == S::Value && ((read(g) && own(w)) || (own(g) && read(w)))
}

/// E0150: a public function's signature and a public struct's fields may not name a package-private type; another
/// package could otherwise be handed a value whose type it cannot name (issue #78).
pub(crate) fn check_public_signatures(
    globals: &Globals,
    items: &carrot_tir::LazyVec<'_, crate::session::FnItem<'_>>,
    start: &crate::session::Start,
    diags: &mut Diagnostics,
) {
    for i in start.func..items.len() {
        let item = &items[i];
        if item.decl.is_priv {
            continue;
        }
        // An instance of a generic function has the type arguments of its caller, which may be package-private
        // (`drop` of a `Frame`); the check belongs to the declaration, whose signature names only parameters.
        if !item.symbolic && !item.subst.is_empty() {
            continue;
        }
        // A method or associated function of a package-private type is unreachable from another package: that
        // package cannot name the type, so nothing in its signature can leak. This is what makes an impl on a
        // `priv` type (the standard library's `ContextError: Display`, or a `priv error enum`) legal.
        if item.self_ty.as_ref().is_some_and(|ty| globals.private_adt(ty).is_some()) {
            continue;
        }
        let Some(sig) = globals.sigs.get(i) else { continue };
        let private =
            sig.params.iter().find_map(|p| globals.private_adt(&p.ty)).or_else(|| globals.private_adt(&sig.ret));
        if let Some(name) = private {
            diags.error(
                Code::PRIVATE_ITEM,
                item.decl.name.span,
                format!("`{name}` is `priv`, but this public signature uses it"),
            );
        }
    }
    for (id, s) in globals.structs.iter_from(start.strukt) {
        if globals.adt_priv.get(&(false, id)).copied().unwrap_or(false) || globals.adt_origin.contains_key(&(false, id))
        {
            continue;
        }
        for f in &s.fields {
            if f.is_priv {
                continue;
            }
            if let Some(name) = globals.private_adt(&f.ty) {
                diags.error(Code::PRIVATE_ITEM, f.span, format!("`{name}` is `priv`, but this public field uses it"));
            }
        }
    }
    for (id, e) in globals.enums.iter_from(start.enumeration) {
        if globals.adt_priv.get(&(true, id)).copied().unwrap_or(false) || globals.adt_origin.contains_key(&(true, id)) {
            continue;
        }
        for v in &e.variants {
            for f in &v.fields {
                if f.is_priv {
                    continue;
                }
                if let Some(name) = globals.private_adt(&f.ty) {
                    diags.error(
                        Code::PRIVATE_ITEM,
                        f.span,
                        format!("`{name}` is `priv`, but this public variant field uses it"),
                    );
                }
            }
        }
    }
}

/// A struct or enum that contains itself by value would have infinite size.
pub(crate) fn check_infinite_size(
    globals: &Globals,
    src: &AdtSrc,
    struct_cycle_free: &mut [bool],
    enum_cycle_free: &mut [bool],
    diags: &mut Diagnostics,
) {
    fn contained(ty: &Ty, out: &mut Vec<(bool, usize)>) {
        match ty {
            Ty::Struct(a) => out.push((false, a.id)),
            Ty::Enum(a) => out.push((true, a.id)),
            Ty::Array(t, _) => contained(t, out),
            Ty::Tuple(ts) => ts.iter().for_each(|t| contained(t, out)),
            _ => {}
        }
    }
    let direct = |key: (bool, usize)| -> Vec<(bool, usize)> {
        let mut out = Vec::new();
        if key.0 {
            for v in &globals.enums[key.1].variants {
                v.fields.iter().for_each(|f| contained(&f.ty, &mut out));
            }
        } else {
            globals.structs[key.1].fields.iter().for_each(|f| contained(&f.ty, &mut out));
        }
        out
    };
    let adt_has_error = |key: (bool, usize)| -> bool {
        if key.0 {
            globals.enums[key.1].variants.iter().any(|v| v.fields.iter().any(|f| crate::resolve::ty_has_error(&f.ty)))
        } else {
            globals.structs[key.1].fields.iter().any(|f| crate::resolve::ty_has_error(&f.ty))
        }
    };
    // A wrapper of an `impl Interface` return has no declaration, so it has no source name to report.
    let keys = (0..src.structs.len()).map(|i| (false, i)).chain((0..src.enums.len()).map(|i| (true, i)));
    for key in keys {
        let already_clean = if key.0 {
            enum_cycle_free.get(key.1).copied().unwrap_or(false)
        } else {
            struct_cycle_free.get(key.1).copied().unwrap_or(false)
        };
        if already_clean || (!key.0 && src.structs[key.1].is_none()) {
            continue;
        }
        let mut seen = Vec::new();
        let mut stack = direct(key);
        let mut cyclic = false;
        while let Some(k) = stack.pop() {
            if k == key {
                cyclic = true;
                break;
            }
            if !seen.contains(&k) {
                seen.push(k);
                stack.extend(direct(k));
            }
        }
        if cyclic {
            let name = if key.0 {
                &src.enums[key.1].decl.name
            } else {
                // Only declared structs are keys (see `keys` above).
                &src.structs[key.1].as_ref().expect("a declared struct").decl.name
            };
            let d = diags.error(
                Code::CYCLIC_DECLARATION,
                name.span,
                format!(
                    "`{}` contains itself, so it would have infinite size; put the inner value in a `Heap`",
                    name.name
                ),
            );
            d.label(name.span, "recursive type has infinite size");
            d.help("wrap the recursive field in `Heap<...>` to give it finite size");
        } else if !adt_has_error(key) && seen.iter().all(|&k| !adt_has_error(k)) {
            if key.0 {
                if let Some(slot) = enum_cycle_free.get_mut(key.1) {
                    *slot = true;
                }
            } else if let Some(slot) = struct_cycle_free.get_mut(key.1) {
                *slot = true;
            }
        }
    }
}
