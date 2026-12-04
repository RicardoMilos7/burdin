//! Annotations in a body (`spec/reflection.md`, RFL17-RFL18): the value of a written annotation, which is the
//! initializer of its hidden constant, and `has<A>()` and `get<A>()` on a field, a variant, or a type.

use super::reflect::{Detail, ReflectItem};
use super::{FnCx, PathTy, error_expr, mk};
use burdin_diag::{Code, Span};
use burdin_syntax::ast;
use burdin_tir::{self as tir, IntTy, Ty};

/// What `has<A>()` or `get<A>()` asks about.
enum Subject {
    /// A declaration the checker knows: a reflection loop variable or a type path. `None` for a type that carries
    /// no annotations, or whose declaration is not known yet (a type parameter of a symbolic check).
    Known(Option<u64>),
    /// A `FieldInfo` or `VariantInfo` value, read at run time through its `decl` field (the field's index).
    Value(Box<tir::Expr>, usize),
}

impl FnCx<'_> {
    /// The value of the annotation `a` written on a declaration (RFL17): a literal of its value type, each field
    /// from its argument or its default. Arguments are written like a call's: by position in field order, then by
    /// name. A field of type `Option<T>` also takes a bare `T`, which means `Option.Some(value)`.
    pub(super) fn annotation_value(&mut self, a: &ast::Annotation) -> tir::Expr {
        let span = a.span;
        // An unknown annotation was reported where it is written, and has no constant.
        let Some(&index) = self.globals.modules[self.module].annotations.get(&a.name.name) else {
            return error_expr(span);
        };
        let info = &self.globals.annotations[index];
        let value = info.value;
        let defaults = info.defaults.clone();
        let name = info.name.clone();
        let fields: Vec<(String, Ty)> =
            self.globals.structs[value].fields.iter().map(|f| (f.name.clone(), f.ty.clone())).collect();
        let mut given: Vec<Option<&ast::Expr>> = vec![None; fields.len()];
        let mut positional = 0;
        for arg in &a.args {
            let slot = match &arg.name {
                None => {
                    if positional >= fields.len() {
                        self.diags.error(
                            Code::ARG_COUNT,
                            arg.expr.span,
                            format!(
                                "`{name}` has {} field(s), so it takes at most {} argument(s)",
                                fields.len(),
                                fields.len()
                            ),
                        );
                        self.expr(&arg.expr, None);
                        continue;
                    }
                    positional += 1;
                    positional - 1
                }
                Some(field) => match fields.iter().position(|(n, _)| *n == field.name) {
                    Some(i) => i,
                    None => {
                        self.diags.error(
                            Code::INVALID_NAMED_ARGUMENT,
                            field.span,
                            format!("`{name}` has no field `{}`", field.name),
                        );
                        self.expr(&arg.expr, None);
                        continue;
                    }
                },
            };
            if given[slot].is_some() {
                self.diags.error(
                    Code::INVALID_NAMED_ARGUMENT,
                    arg.name.as_ref().map_or(arg.expr.span, |n| n.span),
                    format!("field `{}` of `{name}` is given twice", fields[slot].0),
                );
                self.expr(&arg.expr, None);
                continue;
            }
            given[slot] = Some(&arg.expr);
        }
        let mut values = Vec::new();
        let mut ok = true;
        for (i, (field, ty)) in fields.iter().enumerate() {
            let e = match (given[i], defaults[i]) {
                (Some(arg), _) => self.annotation_arg(arg, ty),
                (None, Some(id)) => mk(tir::ExprKind::Const(id), ty.clone(), span),
                (None, None) => {
                    self.diags.error(
                        Code::ARG_COUNT,
                        a.name.span,
                        format!("`{name}` is missing its field `{field}`, which has no default"),
                    );
                    ok = false;
                    continue;
                }
            };
            values.push((i, e));
        }
        if !ok {
            return error_expr(span);
        }
        let ty = Ty::Struct(self.globals.struct_refs[value].clone());
        mk(tir::ExprKind::Struct(values), ty, span)
    }

    /// One argument of an annotation, for a field of type `ty`. For `Option<T>` a value written as an `Option`
    /// (`Option.None`, `Option.Some(x)`, `.None`, `.Some(x)`) is checked as one; anything else is checked as a `T`
    /// and wrapped, or taken as it is when it already is an `Option<T>` (a constant). The wrapping is one level
    /// deep: for `Option<Option<T>>` a bare `T` is a mismatch.
    fn annotation_arg(&mut self, arg: &ast::Expr, ty: &Ty) -> tir::Expr {
        let inner = match self.globals.origin_of(ty) {
            Some((template, args)) if Some(*template) == self.globals.lang_option && args.len() == 1 => {
                Some(args[0].clone())
            }
            _ => None,
        };
        let written_as_option = |e: &ast::Expr| {
            let head = match &e.kind {
                ast::ExprKind::Call(callee, _) => callee,
                _ => e,
            };
            match &head.kind {
                ast::ExprKind::Target(name) => matches!(name.name.as_str(), "None" | "Some"),
                ast::ExprKind::Field(base, name) => {
                    matches!(name.name.as_str(), "None" | "Some")
                        && matches!(&base.kind, ast::ExprKind::Name { name, .. } if name.name == "Option")
                }
                _ => false,
            }
        };
        let Some(inner) = inner.filter(|_| !written_as_option(arg)) else {
            let e = self.expr(arg, Some(ty));
            if !crate::types::compatible(&e.ty, ty) {
                self.report_mismatch_with(arg.span, ty, &e.ty, None);
                return error_expr(arg.span);
            }
            return e;
        };
        let e = self.expr(arg, Some(&inner));
        if crate::types::compatible(&e.ty, &inner) {
            let span = e.span;
            return mk(tir::ExprKind::Variant(1, vec![(0, e)]), ty.clone(), span);
        }
        if crate::types::compatible(&e.ty, ty) {
            return e;
        }
        self.report_mismatch_with(arg.span, &inner, &e.ty, None);
        error_expr(arg.span)
    }

    /// `x.has<A>()` or `x.get<A>()` with `A` an annotation (RFL18), as a call: on the variable of an unrolled loop
    /// or a type path a literal, on a `FieldInfo` or `VariantInfo` value a look-up of its `decl`. `None` when the
    /// call is not one, so it is checked as an ordinary method call.
    pub(super) fn annotation_query(&mut self, callee: &ast::Expr, args: &[ast::Arg], span: Span) -> Option<tir::Expr> {
        let (base, get, annotation) = self.annotation_query_parts(callee)?;
        let Some(annotation) = annotation else {
            return Some(error_expr(span));
        };
        if let Some(arg) = args.first() {
            self.diags.error(Code::ARG_COUNT, arg.expr.span, "`has` and `get` take no arguments");
            return Some(error_expr(span));
        }
        let value_ty = Ty::Struct(self.globals.struct_refs[self.globals.annotations[annotation].value].clone());
        let result_ty = if get { self.globals.option_ty(value_ty.clone()) } else { Ty::Bool };
        let literal = |found: Option<tir::ConstId>| -> tir::Expr {
            match (get, found) {
                (false, found) => mk(tir::ExprKind::Bool(found.is_some()), Ty::Bool, span),
                (true, Some(id)) => {
                    let value = mk(tir::ExprKind::Const(id), value_ty.clone(), span);
                    mk(tir::ExprKind::Variant(1, vec![(0, value)]), result_ty.clone(), span)
                }
                (true, None) => mk(tir::ExprKind::Variant(0, Vec::new()), result_ty.clone(), span),
            }
        };
        match self.annotation_subject(base, span)? {
            Subject::Known(decl) => {
                let found = decl.and_then(|d| self.annotation_on(annotation, d));
                Some(literal(found))
            }
            Subject::Value(info, decl_field) => {
                let mut arms: Vec<tir::Arm> = Vec::new();
                let mut seen = Vec::new();
                for u in self.globals.annotation_uses.iter().filter(|u| u.annotation == annotation) {
                    if seen.contains(&u.decl) {
                        continue;
                    }
                    seen.push(u.decl);
                    arms.push(tir::Arm {
                        pat: tir::Pat::Int(i128::from(u.decl)),
                        guard: None,
                        body: literal(Some(u.value)),
                    });
                }
                arms.push(tir::Arm { pat: tir::Pat::Wild, guard: None, body: literal(None) });
                let decl = mk(tir::ExprKind::Field(info, decl_field), Ty::Int(IntTy::U64), span);
                Some(mk(tir::ExprKind::Match(Box::new(decl), arms), result_ty, span))
            }
        }
    }

    /// `has<A>()` on a declaration the checker knows, for the conditions of RFL11. `None` when the call is not one,
    /// or asks about a value read at run time or a type parameter of a symbolic check.
    pub(super) fn annotation_has_known(&mut self, callee: &ast::Expr) -> Option<bool> {
        let (base, get, annotation) = self.annotation_query_parts(callee)?;
        if get {
            return None;
        }
        let annotation = annotation?;
        if let Some(item) = self.reflect_var(base) {
            let decl = item_decl(item)?;
            return Some(self.annotation_on(annotation, decl).is_some());
        }
        match self.type_path(base)? {
            PathTy::Ty(ty) if !self.globals.ty_has_param(&ty) => {
                let decl = self.type_decl(&ty);
                Some(decl.is_some_and(|d| self.annotation_on(annotation, d).is_some()))
            }
            _ => None,
        }
    }

    /// The parts of `base.has<A>` or `base.get<A>`: the base, whether it is `get`, and the annotation, or `None`
    /// inside when `A` names no annotation (reported). `None` when the callee is not of that form, or `A` is not a
    /// single name with no annotation of that name and the call can still be an ordinary method.
    fn annotation_query_parts<'e>(&mut self, callee: &'e ast::Expr) -> Option<(&'e ast::Expr, bool, Option<usize>)> {
        let ast::ExprKind::TypeArgs(inner, targs) = &callee.kind else { return None };
        let ast::ExprKind::Field(base, member) = &inner.kind else { return None };
        let get = match member.name.as_str() {
            "has" => false,
            "get" => true,
            _ => return None,
        };
        let [targ] = targs.as_slice() else { return None };
        let ast::TypeKind::Path(segments) = &targ.kind else { return None };
        let [segment] = segments.as_slice() else { return None };
        if !segment.args.is_empty() {
            return None;
        }
        match self.globals.modules[self.module].annotations.get(&segment.name.name) {
            Some(&annotation) => Some((base, get, Some(annotation))),
            // Not an annotation: an ordinary method, unless the base is something only annotations are read from.
            None if self.reflect_var(base).is_some() || self.type_path(base).is_some() => {
                self.diags.error(
                    Code::INVALID_ANNOTATION,
                    segment.name.span,
                    format!("no annotation `{}` is in scope", segment.name.name),
                );
                Some((base, get, None))
            }
            None => None,
        }
    }

    /// What a query's base stands for: a known declaration, or a `FieldInfo`/`VariantInfo` value.
    fn annotation_subject(&mut self, base: &ast::Expr, span: Span) -> Option<Subject> {
        if let Some(item) = self.reflect_var(base) {
            return match item_decl(item) {
                Some(decl) => Some(Subject::Known(Some(decl))),
                None => {
                    self.diags.error(
                        Code::INVALID_ANNOTATION,
                        span,
                        "`has` and `get` read the annotations of a field, a variant, or a type; a type argument has none",
                    );
                    Some(Subject::Known(None))
                }
            };
        }
        if let Some(path) = self.type_path(base) {
            return Some(Subject::Known(match path {
                PathTy::Ty(ty) if !self.globals.ty_has_param(&ty) => self.type_decl(&ty),
                _ => None,
            }));
        }
        let value = self.expr(base, None);
        let value = self.auto_deref(value);
        if value.ty == Ty::Error {
            return Some(Subject::Known(None));
        }
        for info in ["FieldInfo", "VariantInfo"] {
            if let Some(ty) = self.globals.std_adt_ty(info)
                && ty == value.ty
                && let Ty::Struct(adt) = &ty
            {
                let index = self.globals.structs[adt.id].fields.iter().position(|f| f.name == "decl")?;
                return Some(Subject::Value(Box::new(value), index));
            }
        }
        self.diags.error(
            Code::INVALID_ANNOTATION,
            base.span,
            format!(
                "`has` and `get` read annotations from a `FieldInfo`, a `VariantInfo`, or a type, not from a `{}`",
                value.ty
            ),
        );
        Some(Subject::Known(None))
    }

    /// The identity a struct or an enum carries its own annotations under; `None` for any other type.
    fn type_decl(&self, ty: &Ty) -> Option<u64> {
        matches!(ty, Ty::Struct(_) | Ty::Enum(_)).then(|| super::reflect::decl_key(&[&self.decl_name(ty)]))
    }

    /// The constant of the annotation `annotation` written on the declaration `decl`, if it carries it.
    fn annotation_on(&self, annotation: usize, decl: u64) -> Option<tir::ConstId> {
        self.globals.annotation_uses.iter().find(|u| u.annotation == annotation && u.decl == decl).map(|u| u.value)
    }
}

/// The declaration identity of a reflection item: a field's or a variant's. A type argument has none.
fn item_decl(item: &ReflectItem) -> Option<u64> {
    match &item.detail {
        Detail::Field { decl, .. } | Detail::Variant { decl, .. } => Some(*decl),
        Detail::Param { .. } => None,
    }
}
