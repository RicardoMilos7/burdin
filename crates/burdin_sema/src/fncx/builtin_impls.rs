//! Calls to the methods of impl blocks on built-in types (`spec/impls.md`, IM10): `xs.describe()` for an
//! `[T]: Describe` block, the interface's default methods on such a type, and associated functions such as
//! `String.from_iter(it)`. The methods are registered as extension methods on the block's head, but every module
//! sees them, and they come before the compiler's own methods, as a struct's methods do.

use super::{FnCx, error_expr};
use crate::generics::{Head, Request};
use burdin_diag::Span;
use burdin_syntax::ast;
use burdin_tir::{self as tir, Ty};

impl FnCx<'_> {
    /// The impl-block methods named `name` whose head covers `ty`, those with their `where` clause met first. A
    /// method whose `where` clause fails is still a candidate, so the call reports the unmet bound (E0141) rather
    /// than a missing method; with two blocks (`List<T>: Iterable<T> where T: Copy` and `List<T>: Iterable<&T>`),
    /// the one whose clause holds wins.
    fn builtin_impl_candidates(&self, ty: &Ty, name: &str, with_self: bool) -> Vec<usize> {
        let Some(ids) = self.globals.builtin_impl_methods.get(name) else { return Vec::new() };
        let mut met = Vec::new();
        let mut unmet = Vec::new();
        for &id in ids {
            let ext = &self.globals.extensions[id];
            let Some(func) = ext.func else { continue };
            if self.globals.sigs[func.0].has_self != with_self {
                continue;
            }
            if !crate::extensions::extension_applies(self.globals, ext, ty) {
                continue;
            }
            let Some(index) = ext.from_impl else { continue };
            let info = &self.globals.impls[index];
            let holds = self
                .globals
                .builtin_impl_match(info, ty)
                .is_some_and(|subst| self.globals.impl_wheres_met(info, &subst, &self.bounds));
            if holds { met.push(id) } else { unmet.push(id) }
        }
        met.extend(unmet);
        met
    }

    /// `x.name(args)` through a method of an impl block on `x`'s built-in type, or through a default method of the
    /// interface such a block implements. `None` when no block applies.
    pub(super) fn builtin_impl_method_call(
        &mut self,
        recv: tir::Expr,
        name: &ast::Ident,
        explicit: &[ast::Type],
        args: &[ast::Arg],
        span: Span,
        expect: Option<&Ty>,
    ) -> Option<tir::Expr> {
        if self.globals.impls.iter().all(|info| info.head != Head::Builtin) || recv.ty == Ty::Error {
            return None;
        }
        if let Some(&id) = self.builtin_impl_candidates(&recv.ty, &name.name, true).first() {
            let ext = self.globals.extensions[id].clone();
            return Some(self.extension_call_inner(&ext, recv, name, args, span));
        }
        // A default method of the interface, for a block that does not define it: the interface's template is
        // instantiated for this receiver on demand, as for an iterator's defaults.
        let found = self.globals.impls.iter().enumerate().find_map(|(index, info)| {
            if info.head != Head::Builtin {
                return None;
            }
            let method = self.globals.interfaces[info.iface]
                .methods
                .iter()
                .position(|m| m.name == name.name && m.has_default && m.sig.has_self)?;
            let defined = self.globals.extensions.iter().any(|e| e.from_impl == Some(index) && e.name == name.name);
            if defined {
                return None;
            }
            let subst = self.globals.builtin_impl_match(info, &recv.ty)?;
            if !self.globals.impl_wheres_met(info, &subst, &self.bounds) {
                return None;
            }
            let iface_args: Vec<Ty> = info.iface_args.iter().map(|a| self.globals.subst_ty(a, &subst)).collect();
            Some((info.iface, method, iface_args))
        });
        let (iface, method, iface_args) = found?;
        let key = (iface, method, recv.ty.clone(), iface_args.clone());
        if let Some(info) = self.globals.builtin_method_templates.get(&key).cloned() {
            return Some(self.generic_method_call(info, recv, &name.name, explicit, args, span, expect));
        }
        // The template is created on the next pass; still check the arguments so their own errors show now.
        for a in args {
            self.expr(&a.expr, None);
        }
        if self.check_instantiation_depth(&iface_args, Some(&recv.ty), span, "method", &name.name, None) {
            self.globals.requests.borrow_mut().push(Request::BuiltinMethodTemplate {
                iface,
                method,
                self_ty: recv.ty,
                iface_args,
            });
        }
        Some(error_expr(span))
    }

    /// `Type.name(args)` through an associated function (one without `self`) of an impl block on the built-in
    /// `Type`: `String.from_iter(it)`. The impl's names are bound from `Type`. `None` when no block applies.
    pub(super) fn builtin_impl_assoc_call(
        &mut self,
        ty: &Ty,
        name: &ast::Ident,
        args: &[ast::Arg],
        span: Span,
        expect: Option<&Ty>,
    ) -> Option<tir::Expr> {
        let id = *self.builtin_impl_candidates(ty, &name.name, false).first()?;
        let ext = self.globals.extensions[id].clone();
        let Some(g) = ext.generic else {
            let f = ext.func?;
            self.check_unsafe_call(f, &name.name, name.span);
            let sig = self.globals.sigs[f.0].clone();
            let Some(checked) = self.args(&name.name, &sig.params, args, None, span) else {
                return Some(error_expr(span));
            };
            return Some(super::mk(tir::ExprKind::Call(f, checked, Vec::new()), sig.ret, span));
        };
        let mut seed = Vec::new();
        self.globals.unify(&ext.recv, ty, &mut seed);
        Some(self.generic_call_seeded(g, name, args, &seed, span, expect))
    }
}
