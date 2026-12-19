//! Fields, struct literals, indexing, and arrays.

use super::{FnCx, PathTy, error_expr, mk};
use crate::generics::{Bound, SYMBOLIC_CALL};
use crate::globals::{Global, adt_key};
use carrot_diag::{Code, Span};
use carrot_syntax::ast;
use carrot_tir::place::{is_place_expr, place_root};
use carrot_tir::{self as tir, IntTy, Ty};

impl FnCx<'_> {
    /// `base.name`: a field, variant, method value, or constant of a module.
    pub(super) fn field(&mut self, base: &ast::Expr, name: &ast::Ident, expect: Option<&Ty>, span: Span) -> tir::Expr {
        if let Some(literal) = self.reflect_member_of_loop_variable(base, name, span) {
            return literal;
        }
        // `Option.None` and the constructors as values, `Option.Some` and `Result.Ok`.
        if let Some(owner) = self.prelude_head(base) {
            return self.prelude_member(owner, name, expect, span);
        }
        if let Some(path) = self.type_path(base) {
            let ty = match path {
                PathTy::Ty(ty) => ty,
                PathTy::Template(g) => match self.member_instance(g, name, expect, span) {
                    Some(ty) => ty,
                    None => return error_expr(span),
                },
            };
            if let Some(member) = self.reflect_member(&ty, name, span) {
                return member;
            }
            if self.is_assoc_const(&ty, &name.name) {
                return self.assoc_const_read(&ty, name, span, expect);
            }
            return self.type_member_value(ty, name, expect, span);
        }
        if let Some(ty) = self.qualified_type(base) {
            if let Some(member) = self.reflect_member(&ty, name, span) {
                return member;
            }
            if self.is_assoc_const(&ty, &name.name) {
                return self.assoc_const_read(&ty, name, span, expect);
            }
            return self.type_member_value(ty, name, expect, span);
        }
        if let Some((target, item)) = self.module_member(base, name) {
            self.check_value_visibility(target, &item.name, item.span);
            match self.globals.exported_value(target, &item.name) {
                Some(Global::Const(c)) => {
                    return mk(tir::ExprKind::Const(c), self.globals.const_tys[c.0].clone(), span);
                }
                Some(Global::Static(c)) => return self.static_place(c, span),
                Some(Global::Extern(e)) => return self.extern_value(e, span),
                Some(Global::Func(f)) => return self.function_value(f, span),
                Some(_) => {
                    self.diags.error(
                        Code::TYPE_MISMATCH,
                        item.span,
                        format!("`{}` is a function, not a value", item.name),
                    );
                    return error_expr(span);
                }
                None => {
                    self.diags.error(Code::UNKNOWN_NAME, item.span, format!("unknown name `{}`", item.name));
                    return error_expr(span);
                }
            }
        }
        // `local.name` read without a call, where `name` is a method of the local's type: a method value (CL11).
        if let Some(ty) = self.local_receiver_ty(base)
            && !self.has_field(&ty, name)
            && let Some(f) = self.user_method(&ty, name)
        {
            return self.bound_method_value(base, name, f, expect, span);
        }
        let base = self.expr(base, None);
        let base = self.auto_deref(base);
        let field = match &base.ty {
            Ty::Struct(a) => self.globals.structs[a.id]
                .fields
                .iter()
                .enumerate()
                .find(|(_, f)| f.name == name.name)
                .map(|(i, f)| (i, f.ty.clone(), f.is_priv, self.globals.struct_pkg[a.id])),
            Ty::Error => return error_expr(span),
            Ty::Param(_) => {
                self.diags.error(
                    Code::BOUND_NOT_SATISFIED,
                    name.span,
                    format!("`{}` is a type parameter, so its bounds give it no field `{}`", base.ty, name.name),
                );
                return error_expr(span);
            }
            _ => None,
        };
        let Some((index, ty, is_priv, owner)) = field else {
            if self.user_method(&base.ty, name).is_some() {
                self.diags.error(
                    Code::UNKNOWN_NAME,
                    name.span,
                    format!(
                        "`{}` is a method of `{}`, and a method value needs its receiver in a local name; bind the \
                         receiver to a name first, or write a closure",
                        name.name, base.ty
                    ),
                );
                return error_expr(span);
            }
            // `f.Type` (and a variant's `fields`) exist only on the variable of an unrolled reflection loop, which
            // stands for one known item (spec/reflection.md, RFL4).
            if self.is_reflection_info(&base.ty) && matches!(name.name.as_str(), "Type" | "fields") {
                self.diags.error(
                    Code::INVALID_COMPUTED_FIELD,
                    name.span,
                    format!(
                        "`{}` is known only for the variable of a `for` over `Type.fields`, `Type.variants`, or \
                         `Type.params`, which stands for one item while compiling; this `{}` is a value of the \
                         running program (spec/reflection.md, RFL4)",
                        name.name, base.ty
                    ),
                );
                return error_expr(span);
            }
            self.diags.error(Code::UNKNOWN_NAME, name.span, format!("no field `{}` on type `{}`", name.name, base.ty));
            return error_expr(span);
        };
        if is_priv && owner != self.package() {
            self.diags.error(
                Code::PRIVATE_ITEM,
                name.span,
                format!("field `{}` of `{}` is `priv` in another package", name.name, base.ty),
            );
        }
        mk(tir::ExprKind::Field(Box::new(base), index), ty, span)
    }

    /// `Color.Red` is a unit variant; `Msg.Edit` in a callback position is a tuple constructor (CL11).
    pub(super) fn type_member_value(
        &mut self,
        ty: Ty,
        name: &ast::Ident,
        expect: Option<&Ty>,
        span: Span,
    ) -> tir::Expr {
        // `u32.MAX`: an integer type's constants are `std` constants named `<type>_<name>`.
        if let Ty::Int(i) = &ty
            && let Some(Global::Const(c)) = self.globals.std_value(&format!("{}_{}", i.name(), name.name))
        {
            return mk(tir::ExprKind::Const(c), self.globals.const_tys[c.0].clone(), span);
        }
        // `f64.MAX`: so are a float type's constants.
        if let Ty::Float(_) = &ty
            && let Some(Global::Const(c)) = self.globals.std_value(&format!("{}_{}", ty, name.name))
        {
            return mk(tir::ExprKind::Const(c), self.globals.const_tys[c.0].clone(), span);
        }
        if let Ty::Enum(a) = &ty
            && let Some(index) = self.globals.enums[a.id].variants.iter().position(|v| v.name == name.name)
        {
            let variant = &self.globals.enums[a.id].variants[index];
            if variant.shape == tir::VariantShape::Tuple && matches!(expect, Some(Ty::Fn { .. })) {
                let params = variant.fields.iter().map(|field| field.ty.clone()).collect();
                return self.variant_constructor_value(ty, index, params, span);
            }
            if variant.shape != tir::VariantShape::Unit {
                self.diags.error(
                    Code::TYPE_MISMATCH,
                    span,
                    format!("variant `{}` has fields; give them to build a value", name.name),
                );
                return error_expr(span);
            }
            return mk(tir::ExprKind::Variant(index, Vec::new()), ty, span);
        }
        // `Point.double` or `Point.new`: a method or associated function named through its type (CL11).
        if let Some(f) = self.user_method(&ty, name) {
            return self.method_function_value(f, name, span);
        }
        self.diags.error(Code::UNKNOWN_NAME, name.span, format!("`{ty}` has no variant `{}`", name.name));
        error_expr(span)
    }

    /// `Point { x: 1, y }` or `Shape.Rect { w: 1, h: 2 }`.
    /// A shorthand field `{ value }` is the field's name and a value at once, so a fix that edits the value (`*` to
    /// read through a reference that a migrated parameter became) must keep the name: `{ value: *value }`.
    fn keep_shorthand_name(&mut self, from: usize, name: &ast::Ident) {
        let (lo, hi) = (name.span.lo, name.span.hi);
        for i in from..self.diags.len() {
            let Some(d) = self.diags.get_mut(i) else { continue };
            for s in &mut d.suggestions {
                // Only insertions keep the name in place: a replacement of it is left as it is.
                let inserts = s.edits.iter().any(|e| e.span.lo == e.span.hi && e.span.lo >= lo && e.span.hi <= hi);
                if !inserts || s.edits.iter().any(|e| e.span.lo < hi && e.span.hi > lo) {
                    continue;
                }
                match s.edits.iter_mut().find(|e| e.span.lo == lo && e.span.hi == lo) {
                    Some(e) => e.replacement = format!("{}: {}", name.name, e.replacement),
                    None => s.edits.insert(
                        0,
                        carrot_diag::Edit {
                            span: Span::new(name.span.file, lo, lo),
                            replacement: format!("{}: ", name.name),
                        },
                    ),
                }
            }
        }
    }

    pub(super) fn struct_literal(
        &mut self,
        path: &[ast::Ident],
        type_args: Option<&(usize, Vec<ast::Type>)>,
        fields: &[ast::FieldInit],
        base: Option<&ast::Expr>,
        expect: Option<&Ty>,
        span: Span,
    ) -> tir::Expr {
        let text: Vec<&str> = path.iter().map(|p| p.name.as_str()).collect();
        let text = text.join(".");
        // `.Variant { ... }`: the variant of the expected type, which must be an enum (TT13).
        if path.first().is_some_and(|first| first.is_inferred()) {
            return self.inferred_variant_literal(path, &text, fields, base, expect, span);
        }
        // A generic type written with its arguments names the instance: `Wrapper<i32> { ... }`,
        // `Shape<i32>.Rect { ... }`, and `sh.Shape<i32>.Rect { ... }` check the literal against that instance.
        let written = type_args.map(|(index, args)| self.written_instance(&path[..=*index], *index, args, span));
        if written.is_none() {
            // A generic type, plain or module-qualified: the arguments come from the field values and the expected type.
            if let Some((g, found)) = self.generic_adt_path(path) {
                if let Some(name) = path.last() {
                    self.check_type_visibility(found, &name.name, name.span);
                }
                return self.generic_struct_literal(g, fields, base, expect, span);
            }
            // A struct-like variant of a generic enum: `Shape.Rect { ... }`. The arguments come from the field values
            // and the expected type, as for a tuple variant.
            if let Some((variant, type_path)) = path.split_last()
                && let Some((g, found)) = self.generic_adt_path(type_path)
                && self.globals.generic_adts[g].is_enum
            {
                if let Some(name) = type_path.last() {
                    self.check_type_visibility(found, &name.name, name.span);
                }
                if let Some(base) = base {
                    // As for a plain variant, the base cannot update one (SU7).
                    self.diags.error(
                        Code::BASE_VARIANT,
                        span,
                        format!("`..base` cannot update the variant `{text}`: struct update is for structs only"),
                    );
                    self.expr(base, None);
                    return error_expr(span);
                }
                return self.generic_variant_literal(g, variant, fields, expect, span);
            }
        }
        // `(type, variant, package that declares the type)`.
        let mut target: Option<(Ty, Option<usize>, usize)> = None;
        match &written {
            // The instance the arguments name. An instance that failed to resolve has already been reported.
            Some(Ty::Error) => {}
            Some(instance) => match self.adt_path(path, instance) {
                Some((ty, variant, found, type_name)) => {
                    self.check_type_visibility(found, &type_name.name, type_name.span);
                    target = self.literal_target(ty, variant, span, &text);
                }
                None => {
                    self.diags.error(Code::UNKNOWN_NAME, span, format!("`{text}` is not a struct or an enum variant"));
                }
            },
            None if path.len() == 1 && path[0].name == "Self" => {
                let name = &path[0];
                match self.self_ty.clone() {
                    Some(Ty::Struct(a)) => target = Some((Ty::Struct(a.clone()), None, self.globals.struct_pkg[a.id])),
                    Some(Ty::Error) => {}
                    Some(other) => {
                        self.diags.error(Code::TYPE_MISMATCH, name.span, format!("`{other}` is not a struct"));
                    }
                    None => {
                        self.diags.error(
                            Code::UNKNOWN_NAME,
                            name.span,
                            "`Self` is only available inside a method block",
                        );
                    }
                }
            }
            None if path.len() == 1 => {
                let name = &path[0];
                match self.globals.named_type(self.module, &name.name) {
                    Some(ty) => match ty {
                        Ty::Struct(a) => {
                            target = Some((Ty::Struct(a.clone()), None, self.globals.struct_pkg[a.id]));
                        }
                        Ty::Error => {}
                        other => {
                            self.diags.error(Code::TYPE_MISMATCH, name.span, format!("`{other}` is not a struct"));
                        }
                    },
                    None => {
                        self.diags.error(Code::UNKNOWN_NAME, name.span, format!("unknown type `{}`", name.name));
                    }
                }
            }
            None => match self.adt_path(path, &Ty::Error) {
                Some((ty, variant, found, type_name)) => {
                    self.check_type_visibility(found, &type_name.name, type_name.span);
                    target = self.literal_target(ty, variant, span, &text);
                }
                None => {
                    self.diags.error(Code::UNKNOWN_NAME, span, format!("`{text}` is not a struct or an enum variant"));
                }
            },
        }
        self.struct_fields(target, &text, fields, base, span)
    }

    /// The fields of a struct literal once its type is known: each field is checked against its declaration, and
    /// a missing field is an error. `target` is the type, the variant if any, and the package that declares it;
    /// `text` names the literal in messages. The target-typed `.{ ... }` (spec/target-typing.md, TT7) shares it.
    pub(super) fn struct_fields(
        &mut self,
        target: Option<(Ty, Option<usize>, usize)>,
        text: &str,
        fields: &[ast::FieldInit],
        base: Option<&ast::Expr>,
        span: Span,
    ) -> tir::Expr {
        let defs: Vec<tir::FieldDef> = match &target {
            Some((Ty::Struct(a), _, _)) => self.globals.structs[a.id].fields.clone(),
            Some((Ty::Enum(a), Some(i), _)) => self.globals.enums[a.id].variants[*i].fields.clone(),
            _ => Vec::new(),
        };
        let mut given = vec![false; defs.len()];
        let mut checked = Vec::new();
        for f in fields {
            if let Some(each) = &f.each {
                self.each_field(&target, &defs, &mut given, &mut checked, text, f, each);
                continue;
            }
            let shorthand;
            let value = match &f.value {
                Some(v) => v,
                None => {
                    shorthand = ast::Expr {
                        kind: ast::ExprKind::Name { name: f.name.clone(), args: Vec::new() },
                        span: f.name.span,
                    };
                    &shorthand
                }
            };
            let before = self.diags.len();
            self.field_init(&target, &defs, &mut given, &mut checked, text, &f.name, value);
            if f.value.is_none() {
                self.keep_shorthand_name(before, &f.name);
            }
        }
        let Some((ty, variant, owner)) = target else {
            if let Some(base) = base {
                self.expr(base, None);
            }
            return error_expr(span);
        };
        if let Some(base) = base {
            if matches!(&ty, Ty::Struct(a) if self.globals.structs[a.id].is_union) {
                self.diags.error(Code::C_ABI, span, "a union cannot use struct update (CU1)");
                self.expr(base, None);
                return error_expr(span);
            }
            if variant.is_some() {
                // A variant's fields depend on which variant the base holds (SU7).
                self.diags.error(
                    Code::BASE_VARIANT,
                    span,
                    format!("`..base` cannot update the variant `{text}`: struct update is for structs only"),
                );
                self.expr(base, None);
                return error_expr(span);
            }
            let owner = owner != self.package();
            return self.struct_update(&ty, &defs, checked, base, owner, span);
        }
        let missing: Vec<&str> = defs.iter().zip(&given).filter(|(_, g)| !**g).map(|(d, _)| d.name.as_str()).collect();
        let union = matches!(&ty, Ty::Struct(a) if self.globals.structs[a.id].is_union);
        if union && checked.len() != 1 {
            self.diags
                .error(Code::C_ABI, span, "a union literal initializes exactly one field (CU1)")
                .label(span, "initialize one union field");
        }
        if !union && !missing.is_empty() {
            self.diags.error(
                Code::TYPE_MISMATCH,
                span,
                format!("`{text}` is missing the field(s) `{}`", missing.join("`, `")),
            );
        }
        let kind = match variant {
            Some(i) => tir::ExprKind::Variant(i, checked),
            None => tir::ExprKind::Struct(checked),
        };
        mk(kind, ty, span)
    }

    /// One `name: value` of a struct literal against the fields `defs` of `target`: the value is checked against
    /// the field's type, and `given` records the field so a second value or a missing one is reported.
    #[allow(clippy::too_many_arguments)]
    fn field_init(
        &mut self,
        target: &Option<(Ty, Option<usize>, usize)>,
        defs: &[tir::FieldDef],
        given: &mut [bool],
        checked: &mut Vec<(usize, tir::Expr)>,
        text: &str,
        name: &ast::Ident,
        value: &ast::Expr,
    ) {
        let index = defs.iter().position(|d| d.name == name.name);
        let Some(index) = index.filter(|_| target.is_some()) else {
            if target.is_some() {
                let available: Vec<&str> = defs.iter().map(|d| d.name.as_str()).collect();
                self.report_no_field(
                    format!("`{text}` has no field `{}`", name.name),
                    &name.name,
                    name.span,
                    &available,
                );
            }
            self.expr(value, None);
            return;
        };
        if std::mem::replace(&mut given[index], true) {
            self.diags.error(Code::TYPE_MISMATCH, name.span, format!("field `{}` is given twice", name.name));
        }
        if let Some((_, _, owner)) = &target
            && defs[index].is_priv
            && *owner != self.package()
        {
            self.diags.error(
                Code::PRIVATE_ITEM,
                name.span,
                format!("field `{}` of `{text}` is `priv` in another package", name.name),
            );
        }
        let fty = defs[index].ty.clone();
        let v = self.expr(value, Some(&fty));
        let v = self.coerce_arg(v, &fty);
        checked.push((index, v));
    }

    /// `for f in Type.fields { .{f.name}: value }` in a struct literal: one field per item, with `f` standing for
    /// the item while its name and value are checked (RFL14).
    #[allow(clippy::too_many_arguments)]
    fn each_field(
        &mut self,
        target: &Option<(Ty, Option<usize>, usize)>,
        defs: &[tir::FieldDef],
        given: &mut [bool],
        checked: &mut Vec<(usize, tir::Expr)>,
        text: &str,
        f: &ast::FieldInit,
        each: &ast::EachField,
    ) {
        let value = f.value.as_ref().expect("a reflective field entry has a value");
        // After an error in the entry, the fields it would have set are not reported missing as well.
        let give_all = |given: &mut [bool]| given.iter_mut().for_each(|g| *g = true);
        let items = match self.reflect_list(&each.iter) {
            Some(Some(items)) => items,
            Some(None) => return give_all(given),
            None => {
                give_all(given);
                self.diags.error(
                    Code::INVALID_COMPUTED_FIELD,
                    each.iter.span,
                    "a `for` in a struct literal goes over `Type.fields` or the `fields` of a variant loop \
                     variable (spec/reflection.md, RFL14)",
                );
                return;
            }
        };
        for item in items {
            self.with_reflect_item(Some(&f.name), item, |cx| {
                let Some(field) = cx.computed_name(&each.name) else {
                    cx.diags.error(
                        Code::INVALID_COMPUTED_FIELD,
                        each.name.span,
                        "the name in `.{...}` must be known while compiling: a string literal or the `name` of \
                         the loop variable (spec/reflection.md, RFL14)",
                    );
                    cx.expr(value, None);
                    return give_all(given);
                };
                let name = ast::Ident { name: field, span: each.name.span };
                cx.field_init(target, defs, given, checked, text, &name, value);
            });
        }
    }

    /// `Type.{v.name} { ... }`: the variant whose name is known while compiling, built from its fields (RFL14). A
    /// tuple variant's fields are named by position, `"0"`, `"1"`, and so on, and a unit variant takes `{}`.
    pub(super) fn reflect_variant_literal(
        &mut self,
        ty: &ast::Expr,
        name: &ast::Expr,
        fields: &[ast::FieldInit],
        span: Span,
    ) -> tir::Expr {
        let enum_ty = match self.type_path(ty) {
            Some(PathTy::Ty(t)) => Some(t),
            _ => self.qualified_type(ty),
        };
        let target = match (enum_ty, self.computed_name(name)) {
            (None, _) => {
                self.diags.error(Code::UNKNOWN_NAME, ty.span, "expected an enum type before `.{...}`");
                None
            }
            (Some(_), None) => {
                self.diags.error(
                    Code::INVALID_COMPUTED_FIELD,
                    name.span,
                    "the variant in `Type.{...} { ... }` must be a string literal or the `name` of a `for` \
                     variable over `Type.variants`, so that it is known while compiling (spec/reflection.md, RFL14)",
                );
                None
            }
            (Some(Ty::Error), _) => None,
            (Some(Ty::Enum(a)), Some(text)) => {
                match self.globals.enums[a.id].variants.iter().position(|v| v.name == text) {
                    Some(i) => Some((Ty::Enum(a.clone()), Some(i), self.globals.enum_pkg[a.id])),
                    None => {
                        self.diags.error(
                            Code::UNKNOWN_NAME,
                            name.span,
                            format!("`{}` has no variant `{text}`", a.name),
                        );
                        None
                    }
                }
            }
            (Some(other), Some(_)) => {
                self.diags.error(Code::TYPE_MISMATCH, ty.span, format!("`{other}` is not an enum"));
                None
            }
        };
        let text = match &target {
            Some((Ty::Enum(a), Some(i), _)) => format!("{}.{}", a.name, self.globals.enums[a.id].variants[*i].name),
            _ => "variant".to_string(),
        };
        self.struct_fields(target, &text, fields, None, span)
    }

    /// `Type { field: value, ..base }` (`spec/struct-update.md`): the literal's fields in `checked`, and every other
    /// field read from `base`. The base must have the literal's type `ty`. `defs` are the struct's fields as the
    /// literal sees them; `from_other_package` is whether the struct is declared in another package.
    ///
    /// A base that is a place is read field by field, so each taken field is a partial move out of it (SU4). A base
    /// that is anything else is held in a compiler-made local of a block, and the named values are held there too, so
    /// they are evaluated before the base as the source order says (SU3 and SU5).
    pub(super) fn struct_update(
        &mut self,
        ty: &Ty,
        defs: &[tir::FieldDef],
        checked: Vec<(usize, tir::Expr)>,
        base: &ast::Expr,
        from_other_package: bool,
        span: Span,
    ) -> tir::Expr {
        let base = self.expr(base, Some(ty));
        let base = self.expect_ty(base, ty);
        if base.ty == Ty::Error {
            return error_expr(span);
        }
        let taken: Vec<usize> = (0..defs.len()).filter(|i| !checked.iter().any(|(j, _)| j == i)).collect();
        if from_other_package && let Some(i) = taken.iter().find(|i| defs[**i].is_priv) {
            self.diags.error(
                Code::PRIVATE_ITEM,
                base.span,
                format!("field `{}` is `priv` in another package, so `..base` cannot take it", defs[*i].name),
            );
        }
        if is_place_expr(&base) {
            let mut fields = checked;
            for i in taken {
                let read =
                    tir::Expr { kind: tir::ExprKind::Field(Box::new(base.clone()), i), ty: defs[i].ty.clone(), span };
                fields.push((i, read));
            }
            return mk(tir::ExprKind::Struct(fields), ty.clone(), span);
        }
        // A temporary base: the named values become locals first, then the base, then the struct reads them.
        let mut stmts = Vec::new();
        let mut fields = Vec::new();
        for (n, (i, value)) in checked.into_iter().enumerate() {
            let name = format!("<update field {n}>");
            let value_ty = value.ty.clone();
            let mode = self.bind_mode(&value_ty, true);
            let id = self.declare(&name, value_ty.clone(), false, tir::LocalKind::Owned, span);
            stmts.push(tir::Stmt::Let(tir::Pat::Binding(id, mode), value, None));
            fields.push((i, mk(tir::ExprKind::Local(id), value_ty, span)));
        }
        let mode = self.bind_mode(ty, true);
        let base_id = self.declare("<update base>", ty.clone(), false, tir::LocalKind::Owned, span);
        stmts.push(tir::Stmt::Let(tir::Pat::Binding(base_id, mode), base, None));
        for i in taken {
            let read = tir::Expr {
                kind: tir::ExprKind::Field(Box::new(mk(tir::ExprKind::Local(base_id), ty.clone(), span)), i),
                ty: defs[i].ty.clone(),
                span,
            };
            fields.push((i, read));
        }
        let tail = mk(tir::ExprKind::Struct(fields), ty.clone(), span);
        mk(tir::ExprKind::Block(tir::Block::synthetic(stmts, Some(Box::new(tail)), span)), ty.clone(), span)
    }

    /// The instance of the generic type that a literal's head names with arguments: `path[index]` is the type, and
    /// `args` are its arguments (`spec/arguments.md`, SL1). A segment that is not a generic type (a variant, or a
    /// plain type) takes none, which is E0003 (TA5). `Ty::Error` after reporting it.
    fn written_instance(&mut self, path: &[ast::Ident], index: usize, args: &[ast::Type], span: Span) -> Ty {
        let self_ty = self.self_ty.clone();
        if index == 0 {
            return self.globals.generic_type(
                &path[0],
                args,
                self_ty.as_ref(),
                &self.subst,
                &self.bounds,
                self.module,
                self.diags,
            );
        }
        let Some((g, found)) = self.generic_adt_path(path) else {
            let text: Vec<&str> = path.iter().map(|p| p.name.as_str()).collect();
            self.diags.error(Code::TYPE_MISMATCH, span, format!("`{}` takes no type arguments", text.join(".")));
            return Ty::Error;
        };
        let name = &path[index];
        self.check_type_visibility(found, &name.name, name.span);
        self.globals.generic_adt_type(
            g,
            name.span,
            args,
            self_ty.as_ref(),
            &self.subst,
            &self.bounds,
            self.module,
            self.diags,
        )
    }

    /// The struct or the struct-like variant that a literal of `ty` (and `variant`) builds, with the package that
    /// declares it. `None` after reporting that the path names neither.
    pub(super) fn literal_target(
        &mut self,
        ty: Ty,
        variant: Option<ast::Ident>,
        span: Span,
        text: &str,
    ) -> Option<(Ty, Option<usize>, usize)> {
        match (&ty, &variant) {
            (Ty::Struct(a), None) => Some((ty.clone(), None, self.globals.struct_pkg[a.id])),
            (Ty::Enum(a), Some(v)) => match self.globals.enums[a.id].variants.iter().position(|x| x.name == v.name) {
                Some(i) if self.globals.enums[a.id].variants[i].shape == tir::VariantShape::Struct => {
                    Some((ty.clone(), Some(i), self.globals.enum_pkg[a.id]))
                }
                Some(_) => {
                    self.diags.error(Code::TYPE_MISMATCH, span, format!("variant `{text}` has no named fields"));
                    None
                }
                None => {
                    let variants: Vec<String> =
                        self.globals.enums[a.id].variants.iter().map(|x| x.name.clone()).collect();
                    let refs: Vec<&str> = variants.iter().map(String::as_str).collect();
                    self.report_no_variant(format!("unknown variant `{text}`"), &v.name, v.span, &refs);
                    None
                }
            },
            (Ty::Error, _) => None,
            _ => {
                self.diags.error(Code::UNKNOWN_NAME, span, format!("`{text}` is not a struct or an enum variant"));
                None
            }
        }
    }

    pub(super) fn index(&mut self, base: &ast::Expr, index: &ast::Expr, span: Span) -> tir::Expr {
        // The surrounding place may be written (`x[i] = v`, `&mut x[i]`, `mut x[i]`); saving the mode here lets
        // the base of a nested index keep it while the index operand is an ordinary value expression.
        let mutable = self.write_place;
        let base = self.expr(base, None);
        let base = self.auto_deref(base);
        // A `List` is indexed and sliced like an array: through its element pointer and length.
        let list_elem = self.globals.list_parts(&base.ty).map(|(elem, _)| elem);
        if let ast::ExprKind::Range { lo, hi, inclusive } = &index.kind {
            let saved = self.write_place;
            self.write_place = false;
            let usize_ty = Ty::Int(IntTy::Usize);
            let lo = self.expr(lo, Some(&usize_ty));
            let lo = self.expect_ty(lo, &usize_ty);
            let hi = self.expr(hi, Some(&usize_ty));
            let hi = self.expect_ty(hi, &usize_ty);
            self.write_place = saved;
            let ty = match &base.ty {
                _ if list_elem.is_some() => Ty::Slice(Box::new(list_elem.clone().expect("checked above"))),
                Ty::Str | Ty::String => Ty::Str,
                Ty::Slice(_) => base.ty.clone(),
                Ty::Array(elem, _) => Ty::Slice(elem.clone()),
                Ty::Error => Ty::Error,
                other => {
                    self.diags.error(
                        Code::TYPE_MISMATCH,
                        base.span,
                        format!("cannot take a slice of a value of type `{other}`"),
                    );
                    return error_expr(span);
                }
            };
            let kind = tir::ExprKind::Slice {
                base: Box::new(base),
                lo: Box::new(lo),
                hi: Box::new(hi),
                inclusive: *inclusive,
            };
            return mk(kind, ty, span);
        }
        let saved = self.write_place;
        self.write_place = false;
        let index = self.expr(index, Some(&Ty::Int(IntTy::Usize)));
        self.write_place = saved;
        let index = self.expect_ty(index, &Ty::Int(IntTy::Usize));
        let ty = match &base.ty {
            _ if list_elem.is_some() => list_elem.clone().expect("checked above"),
            Ty::Array(elem, _) | Ty::Slice(elem) => (**elem).clone(),
            Ty::Error => return error_expr(span),
            // A user type takes part through `Index`/`IndexMut` (`spec/operators.md`, OP9-OP10).
            _ => return self.overloaded_index(base, index, mutable, span),
        };
        mk(tir::ExprKind::Index(Box::new(base), Box::new(index)), ty, span)
    }

    /// Lowers `x[i]` (or `x[i] = v`, with `mutable`) on a user type to its `Index`/`IndexMut` call and the
    /// referent of the returned reference. The built-in array, slice, and `List` indexing never reaches here.
    fn overloaded_index(&mut self, base: tir::Expr, index: tir::Expr, mutable: bool, span: Span) -> tir::Expr {
        let Some(ops) = self.globals.op_ifaces else {
            return self.index_missing(base.ty, mutable, span);
        };
        let (iface, method) = if mutable { (ops.index_mut, "index_mut") } else { (ops.index, "index") };
        match base.ty.clone() {
            Ty::Param(_) => {
                let Some((sig, _, _)) = self.globals.bound_method(&base.ty, method, &self.bounds) else {
                    return self.index_missing(base.ty, mutable, span);
                };
                let Ty::Ref { mutable: through, inner } = sig.ret.clone() else {
                    return self.index_missing(base.ty, mutable, span);
                };
                if sig.params.len() != 2 || !sig.has_self || through != mutable {
                    return self.index_missing(base.ty, mutable, span);
                }
                self.check_index_receiver(&base, &sig.params[0], method);
                let call = mk(tir::ExprKind::Call(SYMBOLIC_CALL, vec![base, index], Vec::new()), sig.ret.clone(), span);
                mk(tir::ExprKind::DerefRef(Box::new(call)), (*inner).clone(), span)
            }
            ty @ (Ty::Struct(_) | Ty::Enum(_)) => {
                let key = adt_key(&ty).expect("a struct or enum has a key");
                let Some(f) = self.globals.method(key, method) else {
                    return self.index_missing(ty, mutable, span);
                };
                let sig = self.globals.sigs[f.0].clone();
                let Ty::Ref { mutable: through, inner } = sig.ret.clone() else {
                    return self.index_missing(ty, mutable, span);
                };
                if sig.params.len() != 2 || !sig.has_self || through != mutable {
                    return self.index_missing(ty, mutable, span);
                }
                if !self.globals.satisfies(&ty, &Bound::User(iface, vec![(*inner).clone()]), &self.bounds) {
                    return self.index_missing(ty, mutable, span);
                }
                self.check_index_receiver(&base, &sig.params[0], method);
                let call = mk(tir::ExprKind::Call(f, vec![base, index], Vec::new()), sig.ret.clone(), span);
                mk(tir::ExprKind::DerefRef(Box::new(call)), (*inner).clone(), span)
            }
            ty => self.index_missing(ty, mutable, span),
        }
    }

    /// `x[i]` on a type that does not implement `Index`, or `x[i] = v` without `IndexMut` (E0141); a type that
    /// has no element access at all keeps the stage 0 E0003.
    fn index_missing(&mut self, ty: Ty, mutable: bool, span: Span) -> tir::Expr {
        match ty {
            Ty::Param(_) => {
                let (what, iface) =
                    if mutable { ("assign through an index of", "IndexMut") } else { ("index into", "Index") };
                self.diags.error(
                    Code::BOUND_NOT_SATISFIED,
                    span,
                    format!("cannot {what} `{ty}`: its bounds do not provide `{iface}`"),
                );
            }
            Ty::Struct(_) | Ty::Enum(_) => {
                let (what, iface) =
                    if mutable { ("assign through an index of", "IndexMut") } else { ("index into", "Index") };
                self.diags.error(
                    Code::BOUND_NOT_SATISFIED,
                    span,
                    format!("cannot {what} `{ty}`: it does not implement `{iface}`"),
                );
            }
            other => {
                let is_map =
                    matches!(&other, Ty::Struct(adt) if adt.name.as_ref() == "Map" || adt.name.starts_with("Map<"));
                let d =
                    self.diags.error(Code::TYPE_MISMATCH, span, format!("cannot index into a value of type `{other}`"));
                if is_map {
                    d.help("`Map` does not implement `Index`; use `.get(key)` or `.get_mut(key)`");
                }
            }
        }
        error_expr(span)
    }

    /// A `mut self` receiver of `index_mut` must be a mutable place (MU3); a temporary or a place behind a
    /// mutable reference is already writable.
    fn check_index_receiver(&mut self, recv: &tir::Expr, receiver: &tir::ParamSig, method: &str) {
        if receiver.by_ref && receiver.exclusive && is_place_expr(recv) && !self.place_mutable(recv) {
            let local = place_root(recv).map(|root| self.locals[root.0].name.clone());
            let whose = local.unwrap_or_else(|| "this value".to_string());
            self.diags.error(
                Code::MUT_OF_IMMUTABLE,
                recv.span,
                format!("`{method}` changes its receiver, but `{whose}` is not mutable"),
            );
        }
    }

    /// A generic function whose type parameters occur only in its result cannot determine an array's
    /// element type by itself. Resolve the name without checking the call or evaluating any argument.
    fn context_only_call(&self, e: &ast::Expr) -> bool {
        use ast::ExprKind as K;
        let K::Call(callee, _) = &e.kind else { return false };
        let value = match &callee.kind {
            K::Name { name, args }
                if args.is_empty() && self.lookup(&name.name).is_none() && !self.captures_name(&name.name) =>
            {
                self.globals.value(self.module, &name.name)
            }
            K::Field(base, name) => self
                .module_member(base, name)
                .and_then(|(module, item)| self.globals.exported_value(module, &item.name)),
            _ => None,
        };
        let Some(Global::Generic(g)) = value else { return false };
        let sig = &self.globals.sigs[self.globals.generic_fns[g].identity.0];
        self.globals.ty_has_param(&sig.ret) && !sig.params.iter().any(|p| self.globals.ty_has_param(&p.ty))
    }

    pub(super) fn array(&mut self, elems: &[ast::Expr], expect: Option<&Ty>, span: Span) -> tir::Expr {
        // The expected element type of a generic call's parameter (`[T; N]`) can be a parameter of the callee that
        // is not bound yet; it says nothing about the elements, which then decide `T` themselves.
        let mut elem_ty = match expect {
            Some(Ty::Array(t, _)) if !self.is_foreign_param(t) => Some((**t).clone()),
            _ => None,
        };
        // With no expected type, skip a leading run of context-only calls for inference, not evaluation.
        // Check the first other sibling once, then put its checked expression back at its source position.
        let seed = if elem_ty.is_none() && elems.len() > 1 {
            elems.iter().position(|e| !self.context_only_call(e)).unwrap_or(0)
        } else {
            0
        };
        let mut inferred = (seed != 0).then(|| self.expr(&elems[seed], None));
        if let Some(value) = &inferred
            && !matches!(value.ty, Ty::Error | Ty::Never)
        {
            elem_ty = Some(value.ty.clone());
        }
        let mut checked = Vec::with_capacity(elems.len());
        for (i, e) in elems.iter().enumerate() {
            if i == seed
                && let Some(value) = inferred.take()
            {
                checked.push(value);
                continue;
            }
            let c = self.expr(e, elem_ty.as_ref());
            let c = match &elem_ty {
                Some(t) => {
                    let c = self.coerce_arg(c, t);
                    self.expect_ty(c, t)
                }
                None => {
                    elem_ty = Some(c.ty.clone());
                    c
                }
            };
            checked.push(c);
        }
        let Some(elem_ty) = elem_ty else {
            self.diags.error(Code::TYPE_MISMATCH, span, "cannot infer the element type of an empty array");
            return error_expr(span);
        };
        let ty = Ty::Array(Box::new(elem_ty), checked.len() as u64);
        mk(tir::ExprKind::Array(checked), ty, span)
    }
}

impl FnCx<'_> {
    /// Whether `ty` is a type parameter that the function being checked does not declare: one of a callee whose
    /// call is still being inferred.
    fn is_foreign_param(&self, ty: &Ty) -> bool {
        matches!(ty, Ty::Param(name) if !self.bounds.iter().any(|(n, _)| n == &**name))
    }
}

impl FnCx<'_> {
    /// A `static` or `static mut` named in an expression: a place stored once for the whole program (`spec/globals.md`,
    /// GL1, GL4). A constant or static initializer may not name one (E0220), and a `static mut` is used only in
    /// `unsafe` code (E0161).
    pub(super) fn static_place(&mut self, c: tir::ConstId, span: Span) -> tir::Expr {
        let name = self.globals.const_names[c.0].clone();
        if self.const_init {
            self.diags.error(
                Code::INVALID_CONST_EVAL,
                span,
                format!("`{name}` is a static, a run-time place, so a constant or a static initializer cannot name it (spec/globals.md, GL1)"),
            );
            return error_expr(span);
        }
        if self.globals.const_kinds[c.0] == tir::ConstKind::StaticMut && self.unsafe_depth == 0 {
            self.diags.error(
                Code::UNSAFE_REQUIRED,
                span,
                format!("`{name}` is a `static mut`, and using it requires an `unsafe` block (spec/globals.md, GL4)"),
            );
        }
        let ty = self.globals.const_tys[c.0].clone();
        mk(tir::ExprKind::Static(c), ty, span)
    }
}
