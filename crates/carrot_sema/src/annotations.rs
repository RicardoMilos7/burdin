//! Annotations (`spec/reflection.md`, RFL16-RFL18): `annotation` declarations, the annotations written on
//! declarations, and the hidden constants that hold their values.
//!
//! An annotation declares a struct, its value type, which lives in no namespace a program can name: the checker
//! reaches it as `#Name` through the module's annotations (`Globals::type_name`). Each field default is a hidden
//! constant of the declaring module, so it is checked once, where it is written. Each annotation written on a
//! declaration is a hidden constant of the module it is written in, whose initializer is the annotation itself
//! (`ast::ExprKind::AnnotationValue`); the constant is checked and evaluated like any other, so its arguments are
//! const expressions and a bad one is an ordinary error. Reflection reads the values through these constants by the
//! declaration's `decl` identity (`fncx::annotations`).

use crate::fncx::reflect::decl_key;
use crate::session::{NamedSrc, Sema};
use carrot_diag::{Code, Diagnostics, Span};
use carrot_syntax::ast;
use carrot_tir::{self as tir, AdtRef, ConstId, Ty};

/// The positions an annotation can be written on, as an `on` list names them.
pub(crate) const TARGETS: [&str; 10] =
    ["struct", "enum", "field", "variant", "fn", "interface", "test", "group", "module", "param"];

/// One `annotation` declaration.
pub(crate) struct AnnotationInfo {
    pub(crate) name: String,
    pub(crate) module: usize,
    /// The declaration's name, where its own errors point.
    pub(crate) span: Span,
    /// Whether the annotation may be written more than once on the same declaration (`annotation Name repeatable`).
    pub(crate) is_repeatable: bool,
    /// The value type: an index into `Globals::structs`.
    pub(crate) value: usize,
    /// The positions of its `on` list; empty when it has none, which allows every position.
    pub(crate) targets: Vec<String>,
    /// The annotations of its `requires` and `conflicts` lists, once resolved.
    pub(crate) requires: Vec<usize>,
    pub(crate) conflicts: Vec<usize>,
    /// The hidden constant of each field's default, parallel to the value type's fields.
    pub(crate) defaults: Vec<Option<ConstId>>,
    /// Whether the field types have been checked against the annotation field type rules (RFL16).
    pub(crate) fields_checked: bool,
}

/// One annotation written on a declaration.
pub(crate) struct AnnotationUse {
    pub(crate) annotation: usize,
    /// The identity of the declaration it is written on, as `FieldInfo.decl` and `VariantInfo.decl` carry it.
    pub(crate) decl: u64,
    /// The hidden constant that holds its value.
    pub(crate) value: ConstId,
}

/// Whether a written type mentions `str`, which makes the value type a view (a second-class struct, like an instance
/// whose argument is a view). An annotation's values are compile-time constants, so its strings are static.
fn mentions_str(ty: &ast::Type) -> bool {
    match &ty.kind {
        ast::TypeKind::Path(segments) => segments.iter().any(|s| {
            (segments.len() == 1 && s.name.name == "str" && s.args.is_empty()) || s.args.iter().any(mentions_str)
        }),
        ast::TypeKind::Array(inner, _) | ast::TypeKind::Slice(inner) => mentions_str(inner),
        ast::TypeKind::Tuple(ts) => ts.iter().any(mentions_str),
        _ => false,
    }
}

impl<'t> Sema<'t> {
    /// `annotation Name ...`: its name in the module's annotations and its value type (RFL16).
    pub(crate) fn declare_annotation(&mut self, module: usize, a: &'t ast::AnnotationDecl, diags: &mut Diagnostics) {
        let name = &a.name.name;
        if self.globals.modules[module].annotations.contains_key(name) {
            diags.error(Code::DUPLICATE_NAME, a.name.span, format!("annotation `{name}` is defined more than once"));
            return;
        }
        let mut targets = Vec::new();
        for target in &a.targets {
            if TARGETS.contains(&target.name.as_str()) {
                targets.push(target.name.clone());
            } else {
                diags.error(
                    Code::INVALID_ANNOTATION_DECL,
                    target.span,
                    format!(
                        "`{}` is not a position an annotation can be written on; the positions are {}",
                        target.name,
                        TARGETS.map(|t| format!("`{t}`")).join(", ")
                    ),
                );
            }
        }
        let full = self.globals.qualified(module, name);
        let id = self.globals.structs.len();
        self.globals.structs.push(tir::StructDef {
            name: full.clone(),
            fields: Vec::new(),
            repr_c: false,
            is_union: false,
            packed: None,
            derives: tir::Derives::default(),
            drop_method: None,
            lang: None,
        });
        let second_class = a.value.fields.iter().any(|f| mentions_str(&f.ty));
        self.globals.struct_refs.push(AdtRef { id, name: std::sync::Arc::from(full.as_str()), second_class });
        self.globals.struct_pkg.push(self.globals.package_of(module));
        self.globals.adt_priv.insert((false, id), a.is_priv);
        self.src.structs.push(Some(crate::session::AdtSrcEntry {
            decl: &a.value,
            subst: Vec::new(),
            bounds: Vec::new(),
            module,
        }));
        let index = self.globals.annotations.len();
        self.globals.annotations.push(AnnotationInfo {
            name: name.clone(),
            module,
            span: a.name.span,
            is_repeatable: a.is_repeatable,
            value: id,
            targets,
            requires: Vec::new(),
            conflicts: Vec::new(),
            defaults: vec![None; a.value.fields.len()],
            fields_checked: false,
        });
        self.annotation_srcs.push(a);
        self.globals.modules[module].annotations.insert(name.clone(), index);
        self.globals.modules[module].annotation_priv.insert(name.clone(), a.is_priv);
    }

    /// The defaults of an annotation's fields, each a hidden constant of the declaring module, so a default is a
    /// const expression checked once, where it is written (RFL16).
    pub(crate) fn declare_annotation_defaults(&mut self, module: usize, a: &'t ast::AnnotationDecl) {
        let Some(&index) = self.globals.modules[module].annotations.get(&a.name.name) else { return };
        if !std::ptr::eq(self.annotation_srcs[index], a) {
            return;
        }
        for (i, (field, default)) in a.value.fields.iter().zip(&a.defaults).enumerate() {
            let Some(default) = default else { continue };
            let name = format!("#{}.{}", a.name.name, field.name.name);
            let decl: &'static ast::ConstDecl = Box::leak(Box::new(ast::ConstDecl {
                is_priv: true,
                kind: ast::ConstKind::Const,
                name: ast::Ident { name: name.clone(), span: field.name.span },
                ty: field.ty.clone(),
                value: default.clone(),
                span: default.span,
            }));
            let id = self.push_hidden_const(decl, name, module);
            self.globals.annotations[index].defaults[i] = Some(id);
        }
    }

    /// A constant no program can name: a field default or an annotation's value.
    pub(crate) fn push_hidden_const(&mut self, decl: &'static ast::ConstDecl, name: String, module: usize) -> ConstId {
        let id = ConstId(self.const_decls.len());
        self.globals.const_tys.push(Ty::Error);
        self.globals.const_kinds.push(tir::ConstKind::Const);
        self.globals.const_names.push(name);
        self.globals.const_inits.push((module, &decl.value));
        self.const_decls.push(NamedSrc { decl, module });
        id
    }

    /// Once imports are known: resolves each annotation's `requires` and `conflicts`, then checks every annotation
    /// written on a declaration and makes the constant of its value (RFL16, RFL17).
    pub(crate) fn declare_annotation_uses(&mut self, diags: &mut Diagnostics) {
        self.resolve_annotation_rules(diags);
        for module in self.start.module..self.module_asts.len() {
            let mod_ast = self.module_asts[module];
            if !mod_ast.annotations.is_empty() {
                let mod_key = decl_key(&["module", &self.globals.modules[module].path.join(".")]);
                self.annotate(module, &mod_ast.annotations, "module", mod_key, diags);
            }
            for item in &mod_ast.items {
                self.annotate_item(module, item, diags);
            }
            if self.mode.includes_tests() {
                let root = self.globals.modules[self.entry].package;
                if self.globals.modules[module].package == root {
                    for test in &mod_ast.tests {
                        self.annotate_test(module, test, diags);
                    }
                    for group in &mod_ast.groups {
                        self.annotate_group(module, group, diags);
                    }
                }
            }
        }
    }

    fn annotate_test(&mut self, module: usize, test: &'t ast::TestDecl, diags: &mut Diagnostics) {
        let key = decl_key(&["test", &self.globals.qualified(module, &test.name)]);
        self.annotate(module, &test.annotations, "test", key, diags);
        for param in &test.params {
            if !param.annotations.is_empty() {
                let pkey = decl_key(&["param", &test.name, &param.span.lo.to_string()]);
                self.annotate(module, &param.annotations, "param", pkey, diags);
            }
        }
    }

    fn annotate_group(&mut self, module: usize, group: &'t ast::TestGroupDecl, diags: &mut Diagnostics) {
        let key = decl_key(&["group", &self.globals.qualified(module, &group.name)]);
        self.annotate(module, &group.annotations, "group", key, diags);
        for item in &group.items {
            self.annotate_item(module, item, diags);
        }
        for test in &group.tests {
            self.annotate_test(module, test, diags);
        }
        for child in &group.groups {
            self.annotate_group(module, child, diags);
        }
    }

    fn resolve_annotation_rules(&mut self, diags: &mut Diagnostics) {
        for index in self.start.annotation..self.annotation_srcs.len() {
            let a = self.annotation_srcs[index];
            let module = self.globals.annotations[index].module;
            let resolve = |names: &[ast::Ident], what: &str, diags: &mut Diagnostics| -> Vec<usize> {
                let mut out = Vec::new();
                for n in names {
                    match self.globals.modules[module].annotations.get(&n.name) {
                        Some(&other) if other == index => {
                            diags.error(
                                Code::INVALID_ANNOTATION_DECL,
                                n.span,
                                format!("annotation `{}` cannot {what} itself", a.name.name),
                            );
                        }
                        Some(&other) => out.push(other),
                        None => {
                            diags.error(
                                Code::INVALID_ANNOTATION_DECL,
                                n.span,
                                format!("`{}` in `{what}` is not an annotation in scope", n.name),
                            );
                        }
                    }
                }
                out
            };
            let requires = resolve(&a.requires, "requires", diags);
            let conflicts = resolve(&a.conflicts, "conflicts", diags);
            self.globals.annotations[index].requires = requires;
            self.globals.annotations[index].conflicts = conflicts;
        }
        // A cycle of requirements can never be met by a declaration that carries one of them... except by carrying
        // all of them, which makes the requirement say nothing; it is reported at each annotation on the cycle.
        for index in 0..self.globals.annotations.len() {
            let mut seen = vec![false; self.globals.annotations.len()];
            let mut stack = self.globals.annotations[index].requires.clone();
            let mut cyclic = false;
            while let Some(n) = stack.pop() {
                if n == index {
                    cyclic = true;
                    break;
                }
                if !std::mem::replace(&mut seen[n], true) {
                    stack.extend(self.globals.annotations[n].requires.iter().copied());
                }
            }
            if cyclic {
                let info = &self.globals.annotations[index];
                diags.error(
                    Code::INVALID_ANNOTATION_DECL,
                    info.span,
                    format!("annotation `{}` requires itself through a cycle of `requires`", info.name),
                );
            }
        }
    }

    fn annotate_item(&mut self, module: usize, item: &'t ast::Item, diags: &mut Diagnostics) {
        let owner = |name: &str| self.globals.qualified(module, name);
        match item {
            ast::Item::Struct(s) => {
                let owner = owner(&s.name.name);
                self.annotate(module, &s.annotations, "struct", decl_key(&[&owner]), diags);
                for f in &s.fields {
                    self.annotate(module, &f.annotations, "field", decl_key(&[&owner, &f.name.name]), diags);
                }
            }
            ast::Item::Enum(e) => {
                let owner = owner(&e.name.name);
                self.annotate(module, &e.annotations, "enum", decl_key(&[&owner]), diags);
                for v in &e.variants {
                    let key = decl_key(&[&owner, &v.name.name]);
                    self.annotate(module, &v.annotations, "variant", key, diags);
                    if let ast::VariantKind::Struct(fields) = &v.kind {
                        for f in fields {
                            let key = decl_key(&[&owner, &v.name.name, &f.name.name]);
                            self.annotate(module, &f.annotations, "field", key, diags);
                        }
                    }
                }
            }
            // A function's and an interface's annotations are checked and evaluated, but reflection has no member
            // that reads them yet (RFL18).
            ast::Item::Fn(f) => {
                let key = decl_key(&["fn", &owner(&f.name.name)]);
                self.annotate(module, &f.annotations, "fn", key, diags);
            }
            ast::Item::Extension(e) => {
                if !e.func.annotations.is_empty() {
                    let key = decl_key(&["fn", &owner(&e.func.name.name)]);
                    self.annotate(module, &e.func.annotations, "fn", key, diags);
                }
            }
            ast::Item::Impl(imp) => {
                for m in &imp.methods {
                    if !m.annotations.is_empty() {
                        let q = self.globals.qualified(module, &m.name.name);
                        let key = decl_key(&["fn", &q]);
                        self.annotate(module, &m.annotations, "fn", key, diags);
                    }
                }
            }
            ast::Item::Interface(i) => {
                let key = decl_key(&["interface", &owner(&i.name.name)]);
                self.annotate(module, &i.annotations, "interface", key, diags);
            }
            _ => {}
        }
    }

    /// The annotations written on one declaration: each must be an annotation in scope that allows the position and
    /// is written once, and together they must meet every `requires` and `conflicts` (RFL17).
    fn annotate(
        &mut self,
        module: usize,
        list: &'t [ast::Annotation],
        target: &str,
        decl: u64,
        diags: &mut Diagnostics,
    ) {
        let mut seen: Vec<(usize, Span)> = Vec::new();
        for a in list {
            let name = &a.name.name;
            let Some(&index) = self.globals.modules[module].annotations.get(name) else {
                let message = if self.globals.type_name(module, name).is_some() {
                    format!("`{name}` is a type, not an annotation; an annotation is declared with `annotation {name}`")
                } else {
                    format!("no annotation `{name}` is in scope")
                };
                diags.error(Code::INVALID_ANNOTATION, a.name.span, message);
                continue;
            };
            let info = &self.globals.annotations[index];
            if !info.targets.is_empty() && !info.targets.iter().any(|t| t == target) {
                let allowed: Vec<String> = info.targets.iter().map(|t| format!("`{t}`")).collect();
                diags
                    .error(
                        Code::INVALID_ANNOTATION,
                        a.name.span,
                        format!(
                            "`{name}` cannot be written on a {target}: it is declared `on {}`",
                            info.targets.join(", ")
                        ),
                    )
                    .label(info.span, format!("allowed on {}", allowed.join(", ")));
                continue;
            }
            if !info.is_repeatable
                && let Some((_, first)) = seen.iter().find(|(i, _)| *i == index)
            {
                diags
                    .error(
                        Code::INVALID_ANNOTATION,
                        a.name.span,
                        format!("`{name}` is written twice on this declaration"),
                    )
                    .label(*first, "first written here");
                continue;
            }
            seen.push((index, a.name.span));
            // Special built-in test annotations with variadic/untyped arguments (`case`, `values`, `tag` with
            // multiple strings, `serial(within_module)`, `gen(range: 0..10)`) are validated by the test/property
            // lowering pass rather than as fixed-field annotation structs.
            let skip_value_const = matches!(name.as_str(), "case" | "values" | "gen")
                || (name == "tag" && a.args.len() > 1)
                || (name == "serial" && !a.args.is_empty());
            if skip_value_const {
                continue;
            }
            let const_name = format!("#{name}@{}", a.span.lo);
            let decl_ast: &'static ast::ConstDecl = Box::leak(Box::new(ast::ConstDecl {
                is_priv: true,
                kind: ast::ConstKind::Const,
                name: ast::Ident { name: const_name.clone(), span: a.name.span },
                ty: ast::Type {
                    kind: ast::TypeKind::Path(vec![ast::PathSegment {
                        name: ast::Ident { name: format!("#{name}"), span: a.name.span },
                        args: Vec::new(),
                    }]),
                    span: a.name.span,
                },
                value: ast::Expr { kind: ast::ExprKind::AnnotationValue(Box::new(a.clone())), span: a.span },
                span: a.span,
            }));
            let value = self.push_hidden_const(decl_ast, const_name, module);
            self.globals.annotation_uses.push(AnnotationUse { annotation: index, decl, value });
        }
        for (k, &(index, span)) in seen.iter().enumerate() {
            let info = &self.globals.annotations[index];
            for &required in &info.requires {
                if !seen.iter().any(|(i, _)| *i == required) {
                    diags.error(
                        Code::ANNOTATION_RULE,
                        span,
                        format!(
                            "`{}` requires `{}`, which this declaration does not carry",
                            info.name, self.globals.annotations[required].name
                        ),
                    );
                }
            }
            // Each conflicting pair is reported once, at the annotation written second.
            for &(other, other_span) in &seen[..k] {
                let other_info = &self.globals.annotations[other];
                if info.conflicts.contains(&other) || other_info.conflicts.contains(&index) {
                    diags
                        .error(
                            Code::ANNOTATION_RULE,
                            span,
                            format!(
                                "`{}` and `{}` conflict: a declaration carries at most one of them",
                                other_info.name, info.name
                            ),
                        )
                        .label(span, format!("`{}` is written here", info.name))
                        .label(other_span, format!("`{}` is written here", other_info.name));
                }
            }
        }
    }
}

impl crate::globals::Globals {
    /// Whether `ty` is allowed as an annotation field (RFL16): integers, floats, `bool`, `char`, `str`, enums without
    /// payloads, arrays of these, and `Option` of any of these.
    pub(crate) fn is_annotation_field_ty(&self, ty: &Ty) -> bool {
        if let Some(inner) = self.option_payload(ty) {
            return self.is_annotation_field_ty(&inner);
        }
        match ty {
            Ty::Int(_) | Ty::Float(_) | Ty::Bool | Ty::Char | Ty::Str | Ty::Never | Ty::Error => true,
            Ty::Array(elem, _) => self.is_annotation_field_ty(elem),
            Ty::Enum(a) => self.enums[a.id].variants.iter().all(|v| v.fields.is_empty()),
            _ => false,
        }
    }
}
