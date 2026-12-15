//! Extension methods: `fn Type.name(self, ...)` (`spec/extensions.md`).
//!
//! An extension is an ordinary function whose first parameter is `self`, registered under the receiver type it
//! names instead of under the type's method table. It is visible in its declaring module and in modules that
//! import it by name (EX2), and a call falls back to it only when the receiver type has no method of that name
//! (EX3). An extension whose name a method of the receiver type shadows gets E0215 at its declaration (EX4).

use crate::builtins::{builtin_type, method as builtin_method};
use crate::generics::{Bound, GenericFn, param_ty};
use crate::globals::{ExtensionInfo, Globals, adt_key};
use crate::session::{FnItem, Sema};
use carrot_diag::{Code, Diagnostics};
use carrot_syntax::ast;
use carrot_tir::Ty;

impl<'t> Sema<'t> {
    /// Registers the function of every extension declaration. This runs after imports (`use ext.shout` names the
    /// extension) and after the impl blocks, so the shadowing check can see the receiver type's methods.
    pub(crate) fn register_extensions(&mut self, diags: &mut Diagnostics) {
        for id in self.start.extension..self.extension_srcs.len() {
            self.register_extension(id, diags);
        }
    }

    fn register_extension(&mut self, id: usize, diags: &mut Diagnostics) {
        let src = &self.extension_srcs[id];
        let (recv_ast, f, module, from_impl) = (src.recv, src.func, src.module, src.from_impl);
        let name = f.name.name.clone();
        let recv_src = match receiver_params(&self.globals, module, recv_ast, from_impl.is_some()) {
            Ok(params) => params,
            Err(message) => {
                diags.error(Code::INVALID_EXTENSION, recv_ast.span, message);
                return;
            }
        };
        // A method of an impl block may be an associated function, without `self` (`String.from_iter(it)`).
        if from_impl.is_none() && !matches!(f.params.first().map(|p| &p.kind), Some(ast::ParamKind::SelfParam)) {
            diags.error(
                Code::INVALID_EXTENSION,
                f.name.span,
                format!("an extension method needs `self` as its first parameter, as in `fn Type.{name}(self, ...)`"),
            );
            return;
        }
        // The receiver's type arguments that are names declare the extension's type parameters; the method's
        // own `<...>` list follows them. Bounds come from the method's inline bounds and its `where` clause.
        let mut params: Vec<String> = Vec::new();
        let mut recv_params: Vec<String> = Vec::new();
        let mut const_params: Vec<String> = Vec::new();
        for (param, span, is_const) in recv_src {
            if params.contains(&param) {
                diags.error(Code::DUPLICATE_NAME, span, format!("type parameter `{param}` is declared twice"));
                continue;
            }
            if is_const {
                const_params.push(param.clone());
            }
            params.push(param.clone());
            recv_params.push(param);
        }
        // The free parameters of the impl block a method comes from (`spec/impls.md`, IM11): a call infers them.
        if let Some(index) = from_impl {
            for name in self.globals.impls[index].free.clone() {
                if !params.contains(&name) {
                    params.push(name);
                }
            }
        }
        for g in &f.generics {
            if params.contains(&g.name.name) {
                diags.error(
                    Code::DUPLICATE_NAME,
                    g.name.span,
                    format!("type parameter `{}` is declared twice", g.name.name),
                );
                continue;
            }
            params.push(g.name.name.clone());
        }
        let subst: Vec<(String, Ty)> = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
        let bounds = self.extension_param_bounds(id, &params, &const_params, &subst, diags);
        let recv = self.globals.resolve_type_in(recv_ast, None, &subst, module, diags);
        let kind = if from_impl.is_some() { "impl" } else { "ext" };
        let internal = self.globals.qualified(module, &format!("{kind}.{}.{name}", receiver_text(recv_ast)));
        let (func, generic) = if params.is_empty() {
            let func = self.push_fn(FnItem::plain(f, internal, module, Some(recv.clone())));
            (Some(func), None)
        } else {
            let env: Vec<(String, Vec<Bound>)> = params.iter().cloned().zip(bounds.iter().cloned()).collect();
            let identity = self.push_fn(FnItem {
                decl: f,
                name: internal.clone(),
                module,
                self_ty: Some(recv.clone()),
                subst: subst.clone(),
                bounds: env,
                symbolic: true,
                check_body: true,
                is_unsafe: f.is_unsafe,
                is_exported: false,
            });
            let index = self.globals.generic_fns.len();
            self.globals.generic_fns.push(GenericFn {
                name: internal,
                module,
                is_unsafe: f.is_unsafe,
                params: params.clone(),
                bounds: bounds.clone(),
                decl: self.tpl.fns.len(),
                identity,
                recv: Some(recv.clone()),
                hidden: f.generics.iter().any(|g| g.hidden),
                preds: Vec::new(),
            });
            self.tpl.fns.push(f);
            (Some(identity), Some(index))
        };
        let info = &mut self.globals.extensions[id];
        info.recv = recv;
        info.params = params;
        info.recv_params = recv_params;
        info.bounds = bounds;
        info.generic = generic;
        info.func = func;
    }

    /// The bounds of an extension's parameters, in the order of `params`: the method's own, the impl block's `where`
    /// clause for a method of an impl on a built-in type, and `usize` for a const parameter that names an array's
    /// length (`[T; N]`, `spec/const-generics.md`, CG4).
    pub(crate) fn extension_param_bounds(
        &self,
        id: usize,
        params: &[String],
        const_params: &[String],
        subst: &[(String, Ty)],
        diags: &mut Diagnostics,
    ) -> Vec<Vec<Bound>> {
        let src = &self.extension_srcs[id];
        let mut bounds = extension_bounds(src.func, src.wheres, params, subst, src.module, &self.globals, diags);
        for (p, bs) in params.iter().zip(bounds.iter_mut()) {
            if const_params.contains(p) {
                bs.insert(0, Bound::ConstOf(Ty::Int(carrot_tir::IntTy::Usize)));
            }
        }
        bounds
    }

    /// The const parameters an extension's receiver declares (`N` in `[T; N]`).
    pub(crate) fn extension_const_params(&self, id: usize) -> Vec<String> {
        let src = &self.extension_srcs[id];
        match receiver_params(&self.globals, src.module, src.recv, src.from_impl.is_some()) {
            Ok(params) => params.into_iter().filter(|(_, _, c)| *c).map(|(p, ..)| p).collect(),
            Err(_) => Vec::new(),
        }
    }

    /// Resolves each extension's receiver again, after instances were allocated. A receiver that names a generic
    /// type is an instance, which may not exist in the first pass; `resolve_all` repeats until it does.
    pub(crate) fn refresh_extensions(&mut self, diags: &mut Diagnostics) {
        self.extension_clean.resize(self.globals.extensions.len(), false);
        while self.first_dirty_extension < self.extension_clean.len()
            && self.extension_clean[self.first_dirty_extension]
        {
            self.first_dirty_extension += 1;
        }
        for id in self.first_dirty_extension..self.globals.extensions.len() {
            if self.extension_clean[id] {
                continue;
            }
            let Some(func) = self.globals.extensions[id].func else { continue };
            let diags_before = diags.len();
            let reqs_before = self.globals.requests.borrow().len();
            let recv_ast = self.extension_srcs[id].recv;
            let module = self.extension_srcs[id].module;
            let params = self.globals.extensions[id].params.clone();
            let subst: Vec<(String, Ty)> = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
            let recv = self.globals.resolve_type_in(recv_ast, None, &subst, module, diags);
            let clean = diags.len() == diags_before
                && self.globals.requests.borrow().len() == reqs_before
                && !crate::resolve::ty_has_error(&recv);
            self.globals.extensions[id].recv = recv.clone();
            self.fn_items[func.0].self_ty = Some(recv.clone());
            if let Some(g) = self.globals.extensions[id].generic {
                self.globals.generic_fns[g].recv = Some(recv);
            }
            self.extension_clean[id] = clean;
        }
    }

    /// The two whole-program diagnostics of extension methods: a second declaration for the same receiver type
    /// in one module (E0007), and an extension a method of its receiver type shadows (E0215, a warning). A call
    /// uses the name the extension is visible under, so an extension imported under another name (`use text.shout
    /// as len`) is checked under that name, at its declaration.
    pub(crate) fn check_extension_problems(&self, diags: &mut Diagnostics) {
        let mut warned_aliases = std::collections::HashSet::new();
        // The modules of a library were checked with it.
        for module in self.start.module..self.globals.modules.len() {
            for (method, ids) in &self.globals.modules[module].extensions {
                for (k, &id) in ids.iter().enumerate() {
                    let ext = &self.globals.extensions[id];
                    if ext.func.is_none() || ext.recv == Ty::Error {
                        continue;
                    }
                    if ext.module != module {
                        if *method != ext.name
                            && warned_aliases.insert((id, method.clone()))
                            && self.receiver_has_method(&ext.recv, method, true)
                        {
                            let d = diags.warning(
                                Code::EXTENSION_SHADOWED,
                                ext.span,
                                format!(
                                    "the extension method `{method}` is shadowed by a method of `{}`; calls use the method",
                                    ext.recv
                                ),
                            );
                            d.label(ext.span, "extension method shadowed here");
                            if let Some(key) = adt_key(&ext.recv)
                                && let Some(mspan) = self.globals.methods.get(key, method).map(|m| m.span)
                            {
                                d.label(mspan, format!("method `{method}` on `{}` declared here", ext.recv));
                            }
                        }
                        continue;
                    }
                    let duplicate = ids[..k].iter().any(|&other| {
                        let other = &self.globals.extensions[other];
                        other.module == module
                            && other.func.is_some()
                            && same_receiver_shape(&self.globals, &other.recv, &ext.recv)
                    });
                    if duplicate {
                        diags.error(
                            Code::DUPLICATE_NAME,
                            ext.span,
                            format!(
                                "`{}` is declared for the same receiver type more than once in this module",
                                ext.name
                            ),
                        );
                        continue;
                    }
                    let is_std = self.globals.std_modules.contains(&module);
                    if self.receiver_has_method(&ext.recv, &ext.name, !is_std) {
                        let d = diags.warning(
                            Code::EXTENSION_SHADOWED,
                            ext.span,
                            format!(
                                "the extension method `{}` is shadowed by a method of `{}`; calls use the method",
                                ext.name, ext.recv
                            ),
                        );
                        d.label(ext.span, "extension method shadowed here");
                        if let Some(key) = adt_key(&ext.recv)
                            && let Some(mspan) = self.globals.methods.get(key, &ext.name).map(|m| m.span)
                        {
                            d.label(mspan, format!("method `{}` on `{}` declared here", ext.name, ext.recv));
                        }
                    }
                }
            }
        }
    }

    /// Whether `recv` has a method named `name` without looking at extensions: one the type declares, one an
    /// interface implementation provides, or one the compiler provides for it.
    fn receiver_has_method(&self, recv: &Ty, name: &str, include_iterator: bool) -> bool {
        if let Some(key) = adt_key(recv)
            && self.globals.has_method(key, name)
        {
            return true;
        }
        if builtin_method(&self.globals, name, recv).is_some() {
            return true;
        }
        match name {
            "clone" => self.globals.is_clone(recv),
            "hash" | "hash_from" => self.globals.has_hash_in(recv, &[]),
            "cmp" => self.globals.has_ord_in(recv, &[]),
            "to_string" => self.to_string_is_provided(recv),
            _ => include_iterator && self.iterator_name(recv, name),
        }
    }

    fn to_string_is_provided(&self, recv: &Ty) -> bool {
        match recv {
            Ty::Float(_) => true,
            Ty::Struct(_) | Ty::Enum(_) | Ty::Param(_) | Ty::Any(_) => self
                .globals
                .display_iface
                .is_some_and(|iface| self.globals.satisfies(recv, &Bound::User(iface, Vec::new()), &[])),
            _ => false,
        }
    }

    /// The names the iteration protocol provides for `recv`: `next`, `sum`, the `Iterator` defaults, and (for any
    /// `Iterable`, IT10) every lazy adapter and consumer except `next`.
    fn iterator_name(&self, recv: &Ty, name: &str) -> bool {
        let iterator = self.globals.iterator_item(recv, &[]).is_some();
        let iterable = self.globals.iterable_item(recv, &[]).is_some();
        if iterator && name == "next" {
            return true;
        }
        if (iterator || iterable)
            && (crate::globals::ITERATOR_NUMBER_FNS.contains(&name)
                || self.globals.iterator_item_fn(name).is_some()
                || self.globals.iterator_adapter_fn(name).is_some())
        {
            return true;
        }
        if let Some(iface) = self.globals.iterator_iface
            && self.globals.interfaces[iface]
                .methods
                .iter()
                .any(|m| m.name == name && (iterator || (iterable && m.has_default)))
        {
            return true;
        }
        if iterable
            && let Some(iface) = self.globals.iterable_iface
            && self.globals.interfaces[iface].methods.iter().any(|m| m.name == name)
        {
            return true;
        }
        false
    }
}

/// Whether a visible extension applies to a receiver of type `recv_ty`: its receiver pattern matches, and every
/// type parameter that occurs in the pattern is bound by the match.
pub(crate) fn extension_applies(globals: &Globals, ext: &ExtensionInfo, recv_ty: &Ty) -> bool {
    if ext.func.is_none() || *recv_ty == Ty::Error || ext.recv == Ty::Error {
        return false;
    }
    if ext.recv_params.is_empty() {
        return ext.recv == *recv_ty;
    }
    let mut bindings = Vec::new();
    globals.unify(&ext.recv, recv_ty, &mut bindings);
    if !ext.recv_params.iter().all(|p| bindings.iter().any(|(n, t)| n == p && *t != Ty::Error)) {
        return false;
    }
    // `unify` ignores a concrete part that differs, so the pattern, with its parameters replaced, must equal the
    // receiver: `Result<T, i32>` does not cover `Result<String, String>`, and `List<T>` is `List<T, Global>`.
    globals.subst_ty(&ext.recv, &bindings) == *recv_ty
}

/// The type parameters an extension receiver declares, with the span of each. A receiver is a type path
/// (`String`, `List<T>`, `sh.Square`) or a slice (`[T]`, `[[T]]`, `[List<T>]`). The type arguments written on it
/// that are ordinary names not bound to a type are its parameters. The error message explains a receiver shape
/// the grammar accepts but an extension cannot use.
pub(crate) fn receiver_params(
    globals: &Globals,
    module: usize,
    ty: &ast::Type,
    impl_head: bool,
) -> Result<Vec<(String, carrot_diag::Span, bool)>, &'static str> {
    let mut out = Vec::new();
    match &ty.kind {
        // The head of an impl block on a built-in type may also be an array or a tuple
        // (`spec/impls.md`, IM10).
        ast::TypeKind::Array(..) | ast::TypeKind::Tuple(_) if impl_head => {
            collect_receiver_params(globals, module, ty, &mut out)
        }
        ast::TypeKind::Path(segments) if !segments.is_empty() => {
            if segments[..segments.len() - 1].iter().any(|s| !s.args.is_empty()) {
                return Err("type arguments belong on the type name at the end of an extension method's receiver path");
            }
            let last = segments.last().expect("a receiver path has a segment");
            for arg in &last.args {
                collect_receiver_params(globals, module, arg, &mut out);
            }
        }
        ast::TypeKind::Slice(_) => collect_receiver_params(globals, module, ty, &mut out),
        _ => {
            return Err(
                "the receiver of an extension method must be a type name or a slice, as in `fn String.shout(self)` \
                 or `fn [T].first(self)`",
            );
        }
    }
    Ok(out)
}

/// Collects the type parameters inside a receiver type: every ordinary name that no type in scope binds.
fn collect_receiver_params(
    globals: &Globals,
    module: usize,
    ty: &ast::Type,
    out: &mut Vec<(String, carrot_diag::Span, bool)>,
) {
    match &ty.kind {
        ast::TypeKind::Path(segments) if !segments.is_empty() => {
            let last = segments.last().expect("a path has a segment");
            if segments.len() == 1 && last.args.is_empty() {
                if receiver_param(globals, module, ty).is_some() {
                    out.push((last.name.name.clone(), last.name.span, false));
                }
                return;
            }
            for arg in &last.args {
                collect_receiver_params(globals, module, arg, out);
            }
        }
        ast::TypeKind::Slice(inner)
        | ast::TypeKind::Any(inner)
        | ast::TypeKind::Impl(inner)
        | ast::TypeKind::Ref { ty: inner, .. } => collect_receiver_params(globals, module, inner, out),
        ast::TypeKind::Array(elem, len) => {
            collect_receiver_params(globals, module, elem, out);
            // A length that is a name no constant in scope binds is a const parameter: `N` in `[T; N]`.
            if let ast::ExprKind::Name { name, args } = &len.kind
                && args.is_empty()
                && !globals.modules[module].values.contains_key(&name.name)
            {
                out.push((name.name.clone(), name.span, true));
            }
        }
        ast::TypeKind::Tuple(elems) => {
            for elem in elems {
                collect_receiver_params(globals, module, elem, out);
            }
        }
        ast::TypeKind::Fn { params, ret, .. } => {
            for param in params {
                collect_receiver_params(globals, module, param, out);
            }
            if let Some(ret) = ret {
                collect_receiver_params(globals, module, ret, out);
            }
        }
        _ => {}
    }
}

/// A receiver type argument that is an ordinary name not bound to a type: a type parameter of the extension.
fn receiver_param(globals: &Globals, module: usize, arg: &ast::Type) -> Option<String> {
    match &arg.kind {
        ast::TypeKind::Path(segments)
            if segments.len() == 1
                && segments[0].args.is_empty()
                && globals.type_name(module, &segments[0].name.name).is_none()
                && builtin_type(&segments[0].name.name).is_none() =>
        {
            Some(segments[0].name.name.clone())
        }
        _ => None,
    }
}

/// The bounds of every parameter of an extension, in the order of `params`: the method's own inline bounds, and
/// each `where` predicate on one of the parameters (`where T: Ord`).
pub(crate) fn extension_bounds(
    f: &ast::FnDecl,
    impl_wheres: &[ast::WherePred],
    params: &[String],
    subst: &[(String, Ty)],
    module: usize,
    globals: &Globals,
    diags: &mut Diagnostics,
) -> Vec<Vec<Bound>> {
    let mut all: Vec<Vec<Bound>> = vec![Vec::new(); params.len()];
    for g in &f.generics {
        let Some(index) = params.iter().position(|p| *p == g.name.name) else { continue };
        for bound in &g.bounds {
            if let Some(bound) = globals.resolve_bound(bound, subst, module, diags) {
                all[index].push(bound);
            }
        }
    }
    for pred in impl_wheres.iter().chain(&f.where_clause) {
        let index = match &pred.ty.kind {
            ast::TypeKind::Path(segments) if segments.len() == 1 && segments[0].args.is_empty() => {
                params.iter().position(|p| *p == segments[0].name.name)
            }
            _ => None,
        };
        let Some(index) = index else {
            diags.error(
                Code::INVALID_EXTENSION,
                pred.ty.span,
                "a `where` clause of an extension method must name one of its type parameters",
            );
            continue;
        };
        for bound in &pred.bounds {
            if let Some(bound) = globals.resolve_bound(bound, subst, module, diags) {
                all[index].push(bound);
            }
        }
    }
    all
}

/// The text of a receiver type, for the internal function name. Only the shapes the grammar allows in a receiver
/// path occur here, plus the arguments in them.
fn receiver_text(ty: &ast::Type) -> String {
    match &ty.kind {
        ast::TypeKind::Path(segments) => segments
            .iter()
            .map(|segment| {
                if segment.args.is_empty() {
                    segment.name.name.clone()
                } else {
                    let args: Vec<String> = segment.args.iter().map(receiver_text).collect();
                    format!("{}<{}>", segment.name.name, args.join(", "))
                }
            })
            .collect::<Vec<_>>()
            .join("."),
        ast::TypeKind::Ref { ty, .. } => format!("&{}", receiver_text(ty)),
        ast::TypeKind::Slice(ty) => format!("[{}]", receiver_text(ty)),
        ast::TypeKind::Array(ty, len) => format!("[{}; {len:?}]", receiver_text(ty)),
        _ => "_".to_string(),
    }
}

/// Whether two receiver types name the same type, treating every type parameter as the same placeholder. This is
/// what makes `fn Foo<T>.m` and `fn Foo<U>.m` the same declaration.
fn same_receiver_shape(globals: &Globals, a: &Ty, b: &Ty) -> bool {
    let pair = |x: &Ty, y: &Ty| same_receiver_shape(globals, x, y);
    match (a, b) {
        (Ty::Param(_), Ty::Param(_)) => true,
        (Ty::Ref { mutable: m, inner: i }, Ty::Ref { mutable: n, inner: j }) => m == n && pair(i, j),
        (Ty::Slice(i), Ty::Slice(j)) | (Ty::Heap(i, _), Ty::Heap(j, _)) | (Ty::CPtr(i), Ty::CPtr(j)) => pair(i, j),
        (Ty::Array(i, m), Ty::Array(j, n)) => m == n && pair(i, j),
        (Ty::Tuple(i), Ty::Tuple(j)) => i.len() == j.len() && i.iter().zip(j).all(|(x, y)| pair(x, y)),
        (Ty::Struct(_), Ty::Struct(_)) | (Ty::Enum(_), Ty::Enum(_)) => {
            match (globals.origin_of(a), globals.origin_of(b)) {
                (Some((ta, aa)), Some((tb, ab))) => {
                    ta == tb && aa.len() == ab.len() && aa.iter().zip(ab).all(|(x, y)| pair(x, y))
                }
                _ => a == b,
            }
        }
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use carrot_tir::{FuncId, IntTy};

    fn extension(recv: Ty, params: &[&str], recv_params: &[&str]) -> ExtensionInfo {
        ExtensionInfo {
            name: "m".into(),
            recv,
            module: 0,
            params: params.iter().map(|p| p.to_string()).collect(),
            recv_params: recv_params.iter().map(|p| p.to_string()).collect(),
            bounds: vec![Vec::new(); params.len()],
            generic: None,
            func: Some(FuncId(0)),
            span: carrot_diag::Span::new(carrot_diag::FileId(0), 0, 0),
            from_impl: None,
        }
    }

    #[test]
    fn an_extension_applies_only_to_its_receiver_shape() {
        let globals = Globals::default();
        let generic = extension(Ty::Heap(Box::new(Ty::Param("T".into())), carrot_tir::Alloc::Global), &["T"], &["T"]);
        assert!(extension_applies(
            &globals,
            &generic,
            &Ty::Heap(Box::new(Ty::Int(IntTy::I32)), carrot_tir::Alloc::Global)
        ));
        assert!(!extension_applies(&globals, &generic, &Ty::CPtr(Box::new(Ty::Int(IntTy::I32)))));
        assert!(!extension_applies(&globals, &generic, &Ty::Error));

        // A concrete part of the pattern must match too.
        let string = Ty::String;
        let i32_ty = Ty::Int(IntTy::I32);
        let mut globals = crate::testutil::lang_globals();
        let pattern = globals.test_result(Ty::Param("T".into()), i32_ty.clone());
        let ok_string = globals.test_result(string.clone(), i32_ty.clone());
        let err_string = globals.test_result(string.clone(), string);
        let result_pat = extension(pattern, &["T"], &["T"]);
        assert!(extension_applies(&globals, &result_pat, &ok_string));
        assert!(!extension_applies(&globals, &result_pat, &err_string));

        let concrete = extension(Ty::String, &[], &[]);
        assert!(extension_applies(&globals, &concrete, &Ty::String));
        assert!(!extension_applies(&globals, &concrete, &Ty::Str));
    }

    #[test]
    fn receiver_shapes_ignore_parameter_names() {
        let globals = Globals::default();
        let left = Ty::Heap(Box::new(Ty::Param("T".into())), carrot_tir::Alloc::Global);
        let right = Ty::Heap(Box::new(Ty::Param("U".into())), carrot_tir::Alloc::Global);
        assert!(same_receiver_shape(&globals, &left, &right));
        assert!(same_receiver_shape(&globals, &Ty::Int(IntTy::I32), &Ty::Int(IntTy::I32)));
        assert!(!same_receiver_shape(&globals, &Ty::Int(IntTy::I32), &Ty::Int(IntTy::I64)));
        assert!(!same_receiver_shape(
            &globals,
            &Ty::Heap(Box::new(Ty::Int(IntTy::I32)), carrot_tir::Alloc::Global),
            &Ty::Heap(Box::new(Ty::String), carrot_tir::Alloc::Global)
        ));
    }
}
