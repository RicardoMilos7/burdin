//! The declaration phases: collect the names of types, interfaces, functions, constants, and extern functions,
//! then everything that needs those names (imports, interface requirements, bounds, impl blocks, the identity
//! instances of generic types).

use crate::builtins::{builtin, builtin_type};
use crate::generics::{
    BUILTIN_INTERFACES, Bound, GenericAdt, GenericFn, IfaceMethod, InterfaceInfo, param_ty, projection_owner,
};
use crate::globals::{ExternInfo, Global, Globals, TypeName};
use crate::session::{FnItem, NamedSrc, Sema};
use carrot_diag::{Code, Diagnostics, Span};
use carrot_syntax::ast;
use carrot_tir::{self as tir, AdtRef, ConstId, Signature, Ty};

/// E0007: a generic parameter list may not repeat a name (`spec/grammar.md`, section 4). A function and a
/// method are checked once, where they are declared; a type and an impl block have their own checks.
pub(crate) fn check_duplicate_generics(generics: &[ast::GenericParam], diags: &mut Diagnostics) {
    for (k, g) in generics.iter().enumerate() {
        if generics[..k].iter().any(|other| other.name.name == g.name.name) {
            diags.error(
                Code::DUPLICATE_NAME,
                g.name.span,
                format!("type parameter `{}` is declared twice", g.name.name),
            );
        }
    }
}

/// An `extern` declaration whose signature is still to be resolved.
pub(crate) struct ExternSrc<'t> {
    pub(crate) decl: &'t ast::FnDecl,
    pub(crate) module: usize,
    pub(crate) extern_id: usize,
}

impl<'t> Sema<'t> {
    /// The module's name and the package it belongs to.
    fn package(&self, module: usize) -> usize {
        self.globals.package_of(module)
    }

    /// Type and interface names first, so that every signature and field can refer to every type.
    pub(crate) fn declare_types(&mut self, diags: &mut Diagnostics) {
        for module in self.start.module..self.module_asts.len() {
            for item in &self.module_asts[module].items {
                self.declare_type_item(module, item, diags);
            }
        }
    }

    fn declare_type_item(&mut self, module: usize, item: &'t ast::Item, diags: &mut Diagnostics) {
        if let ast::Item::Annotation(a) = item {
            self.declare_annotation(module, a, diags);
            return;
        }
        if let ast::Item::Interface(i) = item {
            let name = &i.name.name;
            let module_info = &self.globals.modules[module];
            // Types and interfaces are separate namespaces, so one name may be both. A repeated name inside one
            // namespace is still E0007.
            if module_info.ifaces.contains_key(name)
                || builtin_type(name).is_some()
                || (BUILTIN_INTERFACES.contains(&name.as_str())
                    && !(matches!(name.as_str(), "Eq" | "Ord" | "Clone" | "Default" | "Hash") && {
                        let pkg = &self.globals.packages[self.globals.modules[module].package];
                        pkg.name == "std"
                    }))
            {
                diags.error(Code::DUPLICATE_NAME, i.name.span, format!("`{name}` is defined more than once"));
                return;
            }
            let params: Vec<String> = i.generics.iter().map(|g| g.name.name.clone()).collect();
            for (k, p) in params.iter().enumerate() {
                if params[..k].contains(p) {
                    diags.error(
                        Code::DUPLICATE_NAME,
                        i.generics[k].name.span,
                        format!("type parameter `{p}` is declared twice"),
                    );
                }
            }
            for method in &i.methods {
                check_duplicate_generics(&method.decl.generics, diags);
            }
            let full = self.globals.qualified(module, name);
            let index = self.globals.interfaces.len();
            self.globals.modules[module].ifaces.insert(name.clone(), index);
            self.globals.modules[module].iface_priv.insert(name.clone(), i.is_priv);
            self.globals.interfaces.push(InterfaceInfo {
                name: full,
                module,
                params,
                bounds: Vec::new(),
                requires: Vec::new(),
                assoc: Vec::new(),
                assoc_bounds: Vec::new(),
                methods: Vec::new(),
            });
            self.tpl.ifaces.push(i);
            return;
        }
        let (name, generics, is_priv) = match item {
            ast::Item::Struct(s) => (&s.name, &s.generics, s.is_priv),
            ast::Item::Enum(e) => (&e.name, &e.generics, e.is_priv),
            ast::Item::TypeAlias(a) => (&a.name, &a.generics, a.is_priv),
            _ => return,
        };
        let module_info = &self.globals.modules[module];
        // The interface namespace is separate (see above): a type may share a name with an interface.
        if module_info.types.contains_key(&name.name) || builtin_type(&name.name).is_some() {
            diags.error(Code::DUPLICATE_NAME, name.span, format!("type `{}` is defined more than once", name.name));
            return;
        }
        let full = self.globals.qualified(module, &name.name);
        let adt = |id| AdtRef { id, name: std::sync::Arc::from(full.as_str()), second_class: false };
        let params: Vec<String> = generics.iter().map(|g| g.name.name.clone()).collect();
        for (i, p) in params.iter().enumerate() {
            if params[..i].contains(p) {
                diags.error(
                    Code::DUPLICATE_NAME,
                    generics[i].name.span,
                    format!("type parameter `{p}` is declared twice"),
                );
            }
        }
        let mut defaults: Vec<Option<ast::Type>> = generics.iter().map(|g| g.default.clone()).collect();
        // Only a struct's or enum's type parameters take a default, and once one is left out every later one
        // must have a default too (`spec/allocators.md`, AL5).
        let mut default_seen = false;
        for i in 0..defaults.len() {
            if defaults[i].is_none() {
                if default_seen {
                    diags.error(
                        Code::INVALID_TYPE_DEFAULT,
                        generics[i].name.span,
                        "a parameter without a default cannot follow one with, because a use fills the trailing ones",
                    );
                }
                continue;
            }
            default_seen = true;
            if matches!(item, ast::Item::TypeAlias(_)) {
                diags.error(
                    Code::INVALID_TYPE_DEFAULT,
                    generics[i].name.span,
                    "only a struct's or enum's type parameters take a default",
                );
            }
            if generics[i].const_ty.is_some() {
                diags.error(Code::INVALID_TYPE_DEFAULT, generics[i].name.span, "a const parameter takes no default");
                // The default is dropped after the diagnostic, so no use can take a type for a const argument.
                defaults[i] = None;
            }
        }
        self.globals.modules[module].type_priv.insert(name.name.clone(), is_priv);
        let package = self.package(module);
        match item {
            ast::Item::Struct(s) if generics.is_empty() => {
                let id = self.globals.structs.len();
                self.globals.modules[module].types.insert(name.name.clone(), TypeName::Struct(id));
                self.globals.structs.push(tir::StructDef {
                    name: full.clone(),
                    fields: Vec::new(),
                    repr_c: s.repr_c,
                    is_union: s.is_union,
                    packed: s.packed,
                    derives: tir::Derives::default(),
                    drop_method: None,
                    lang: None,
                });
                self.globals.struct_refs.push(adt(id));
                self.globals.struct_pkg.push(package);
                self.globals.adt_priv.insert((false, id), is_priv);
                self.src.structs.push(Some(crate::session::AdtSrcEntry {
                    decl: s,
                    subst: Vec::new(),
                    bounds: Vec::new(),
                    module,
                }));
            }
            ast::Item::Enum(e) if generics.is_empty() => {
                let id = self.globals.enums.len();
                self.globals.modules[module].types.insert(name.name.clone(), TypeName::Enum(id));
                self.globals.enums.push(tir::EnumDef {
                    lang: None,
                    name: full.clone(),
                    variants: Vec::new(),
                    derives: tir::Derives::default(),
                    drop_method: None,
                });
                self.globals.enum_refs.push(adt(id));
                self.globals.enum_pkg.push(package);
                self.globals.adt_priv.insert((true, id), is_priv);
                self.src.enums.push(crate::session::AdtSrcEntry {
                    decl: e,
                    subst: Vec::new(),
                    bounds: Vec::new(),
                    module,
                });
            }
            ast::Item::Struct(s) => {
                let g = self.globals.generic_adts.len();
                self.globals.modules[module].types.insert(name.name.clone(), TypeName::GenericAdt(g));
                self.globals.generic_adts.push(GenericAdt {
                    name: full,
                    module,
                    is_priv,
                    is_enum: false,
                    params,
                    bounds: Vec::new(),
                    defaults: defaults.clone(),
                    decl: self.tpl.structs.len(),
                    decl_span: name.span,
                    identity: (false, 0),
                });
                self.tpl.structs.push(s);
            }
            ast::Item::Enum(e) => {
                let g = self.globals.generic_adts.len();
                self.globals.modules[module].types.insert(name.name.clone(), TypeName::GenericAdt(g));
                self.globals.generic_adts.push(GenericAdt {
                    name: full,
                    module,
                    is_priv,
                    is_enum: true,
                    params,
                    bounds: Vec::new(),
                    defaults: defaults.clone(),
                    decl: self.tpl.enums.len(),
                    decl_span: name.span,
                    identity: (false, 0),
                });
                self.tpl.enums.push(e);
            }
            ast::Item::TypeAlias(a) if !generics.is_empty() => {
                let index = self.globals.generic_aliases.len();
                self.globals.modules[module].types.insert(name.name.clone(), TypeName::GenericAlias(index));
                // A copy that lives as long as the compilation: every use of the alias expands it again.
                let decl: &'static ast::TypeAliasDecl = Box::leak(Box::new(a.clone()));
                self.globals.generic_aliases.push(crate::aliases::GenericAlias { module, decl });
            }
            ast::Item::TypeAlias(a) => {
                let index = self.alias_decls.len();
                self.globals.modules[module].types.insert(name.name.clone(), TypeName::Alias(index));
                self.globals.aliases.push(Ty::Error);
                self.alias_decls.push(NamedSrc { decl: a, module });
            }
            _ => unreachable!(),
        }
    }

    /// What interfaces require, and the bounds of generic types.
    pub(crate) fn declare_bounds(&mut self, diags: &mut Diagnostics) {
        for i in self.start.iface..self.tpl.ifaces.len() {
            let decl = self.tpl.ifaces[i];
            for p in &decl.generics {
                if p.default.is_some() {
                    diags.error(
                        Code::INVALID_TYPE_DEFAULT,
                        p.name.span,
                        "an interface's type parameters take no default",
                    );
                }
            }
            let module = self.globals.interfaces[i].module;
            let params = self.globals.interfaces[i].params.clone();
            let subst: Vec<(String, Ty)> = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
            let bounds: Vec<Vec<Bound>> =
                decl.generics.iter().map(|p| self.globals.generic_param_bounds(p, &subst, module, diags)).collect();
            let requires =
                decl.requires.iter().filter_map(|t| self.globals.resolve_bound(t, &subst, module, diags)).collect();
            let methods = decl
                .methods
                .iter()
                .map(|m| IfaceMethod {
                    name: m.decl.name.name.clone(),
                    sig: Signature::placeholder(),
                    has_default: m.has_body,
                    is_const: m.decl.is_const,
                    is_unsafe: m.decl.is_unsafe,
                    generic: !m.decl.generics.is_empty(),
                    params: m.decl.generics.iter().map(|g| g.name.name.clone()).collect(),
                    // The method's own bounds see the interface's parameters and the method's own (`F: FnMut(T): U`).
                    bounds: method_bounds(&m.decl, &subst, &self.globals, module, diags),
                })
                .collect();
            // An associated type is a member of the interface: it may not repeat another member's name, whether
            // that member is a method or another associated type (`spec/associated-types.md`, AT1). Report the
            // later occurrence.
            let mut members: Vec<(&str, carrot_diag::Span)> = decl
                .associated
                .iter()
                .map(|a| (a.name.name.as_str(), a.name.span))
                .chain(decl.methods.iter().map(|m| (m.decl.name.name.as_str(), m.decl.name.span)))
                .collect();
            members.sort_by_key(|(_, span)| span.lo);
            let mut seen: Vec<&str> = Vec::new();
            for (name, span) in &members {
                if seen.contains(name) {
                    diags.error(
                        Code::DUPLICATE_NAME,
                        *span,
                        format!("`{name}` is declared more than once in interface `{}`", decl.name.name),
                    );
                } else {
                    seen.push(name);
                }
            }
            let mut assoc: Vec<String> = Vec::new();
            let mut assoc_bounds: Vec<Vec<Bound>> = Vec::new();
            for a in &decl.associated {
                if !assoc.contains(&a.name.name) {
                    assoc.push(a.name.name.clone());
                    // A bound sees the interface's parameters (`type Iter: Iterator<T>`).
                    assoc_bounds.push(
                        a.bounds.iter().filter_map(|t| self.globals.resolve_bound(t, &subst, module, diags)).collect(),
                    );
                }
            }
            self.globals.interfaces[i].bounds = bounds;
            self.globals.interfaces[i].requires = requires;
            self.globals.interfaces[i].assoc = assoc;
            self.globals.interfaces[i].assoc_bounds = assoc_bounds;
            self.globals.interfaces[i].methods = methods;
        }
        // Generic functions were named before imports; their bounds may name imported interfaces.
        let pending = std::mem::take(&mut self.generic_fn_bounds);
        for (index, decl, module) in pending {
            let bounds = fn_bounds(decl, &self.globals, module, diags);
            let identity = self.globals.generic_fns[index].identity;
            self.fn_items[identity.0].bounds =
                self.globals.generic_fns[index].params.iter().cloned().zip(bounds.iter().cloned()).collect();
            self.globals.generic_fns[index].bounds = bounds;
        }
        for g in self.start.generic_adt..self.globals.generic_adts.len() {
            let info = &self.globals.generic_adts[g];
            let module = info.module;
            let generics =
                if info.is_enum { &self.tpl.enums[info.decl].generics } else { &self.tpl.structs[info.decl].generics };
            let subst: Vec<(String, Ty)> =
                generics.iter().map(|g| (g.name.name.clone(), crate::generics::param_ty(&g.name.name))).collect();
            let bounds = generics.iter().map(|p| self.globals.generic_param_bounds(p, &subst, module, diags)).collect();
            self.globals.generic_adts[g].bounds = bounds;
        }
    }

    /// `fn f<...>(): bool { <pred> }` for the `index`th `where` predicate of the generic function `f`: the same
    /// parameters and bounds, no value parameters, and the predicate as the body (CG11). Its name has a `#`, so no
    /// program can name it.
    fn predicate_fn(&self, f: &ast::FnDecl, pred: &ast::Expr, index: usize) -> &'t ast::FnDecl {
        let bool_ty = ast::Type {
            kind: ast::TypeKind::Path(vec![ast::PathSegment {
                name: ast::Ident { name: "bool".to_string(), span: pred.span },
                args: Vec::new(),
            }]),
            span: pred.span,
        };
        Box::leak(Box::new(ast::FnDecl {
            is_priv: true,
            is_unsafe: false,
            is_blocking: false,
            name: ast::Ident { name: format!("{}#where{index}", f.name.name), span: pred.span },
            generics: f.generics.clone(),
            params: Vec::new(),
            is_vararg: false,
            ret: Some(bool_ty),
            where_clause: f.where_clause.clone(),
            body: ast::Block { stmts: vec![ast::Stmt::Expr(pred.clone())], span: pred.span }.into(),
            has_body: true,
            is_const: false,
            preds: Vec::new(),
            annotations: Vec::new(),
            span: pred.span,
        }))
    }

    /// Registers a generic function the compiler made, which no name in the program reaches, and returns its index.
    fn declare_hidden_generic(&mut self, f: &'t ast::FnDecl, module: usize) -> usize {
        let params: Vec<String> = f.generics.iter().map(|g| g.name.name.clone()).collect();
        let bounds: Vec<Vec<Bound>> = vec![Vec::new(); params.len()];
        let env = params.iter().cloned().zip(bounds.iter().cloned()).collect();
        let subst = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
        let full = self.globals.qualified(module, &f.name.name);
        let identity = self.push_fn(FnItem {
            decl: f,
            name: full.clone(),
            module,
            self_ty: None,
            subst,
            bounds: env,
            symbolic: true,
            check_body: true,
            is_unsafe: false,
            is_exported: false,
        });
        let index = self.globals.generic_fns.len();
        self.globals.generic_fns.push(GenericFn {
            name: full,
            module,
            is_unsafe: false,
            params,
            bounds,
            decl: self.tpl.fns.len(),
            identity,
            recv: None,
            hidden: false,
            preds: Vec::new(),
        });
        self.generic_fn_bounds.push((index, f, module));
        self.tpl.fns.push(f);
        index
    }

    /// E0250 for a `where` predicate anywhere but on a generic free function, the one place a call gives it const
    /// arguments to test (CG11).
    fn check_predicate_places(&self, module: usize, diags: &mut Diagnostics) {
        let file = self.module_asts[module];
        carrot_syntax::walk::for_each_fn(file, &|_| false, &mut |origin, f| {
            let Some(first) = f.preds.first() else { return };
            let what = match origin {
                carrot_syntax::walk::FnOrigin::Free if f.generics.is_empty() => {
                    "a `where` predicate tests the const parameters of its function, and this one has none"
                }
                carrot_syntax::walk::FnOrigin::Free => return,
                _ => "a `where` predicate is allowed only on a generic free function, not on a method",
            };
            diags.error(Code::INVALID_CONST_GENERIC, first.span, what);
        });
    }

    /// Functions, constants, extern functions, and the names of generic functions. Impl blocks are registered
    /// after imports resolve, by [`Sema::register_impls`].
    pub(crate) fn declare_values(&mut self, diags: &mut Diagnostics) {
        for module in self.start.module..self.module_asts.len() {
            self.check_predicate_places(module, diags);
            for item in &self.module_asts[module].items {
                match item {
                    ast::Item::Fn(f) => {
                        let name = &f.name.name;
                        if !f.has_body {
                            diags.error(Code::SYNTAX, f.name.span, format!("the function `{name}` has no body"));
                        }
                        if self.globals.modules[module].values.contains_key(name) || builtin(name).is_some() {
                            diags.error(
                                Code::DUPLICATE_NAME,
                                f.name.span,
                                format!("`{name}` is defined more than once"),
                            );
                            continue;
                        }
                        let full = self.globals.qualified(module, name);
                        check_duplicate_generics(&f.generics, diags);
                        if f.generics.is_empty() && f.where_clause.is_empty() {
                            let id = self.push_fn(FnItem::plain(f, full, module, None));
                            self.globals.modules[module].values.insert(name.clone(), Global::Func(id));
                        } else {
                            let params: Vec<String> = f.generics.iter().map(|g| g.name.name.clone()).collect();
                            // The bounds are resolved after imports, which `declare_values` runs before.
                            let bounds: Vec<Vec<Bound>> = vec![Vec::new(); params.len()];
                            let env = params.iter().cloned().zip(bounds.iter().cloned()).collect();
                            let subst = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
                            let identity = self.push_fn(FnItem {
                                decl: f,
                                name: full,
                                module,
                                self_ty: None,
                                subst,
                                bounds: env,
                                symbolic: true,
                                check_body: true,
                                is_unsafe: f.is_unsafe,
                                is_exported: false,
                            });
                            for p in &f.generics {
                                if p.default.is_some() {
                                    diags.error(
                                        Code::INVALID_TYPE_DEFAULT,
                                        p.name.span,
                                        "a function's type parameters take no default; a call infers them",
                                    );
                                }
                            }
                            let index = self.globals.generic_fns.len();
                            self.globals.modules[module].values.insert(name.clone(), Global::Generic(index));
                            self.globals.generic_fns.push(GenericFn {
                                name: self.globals.qualified(module, name),
                                module,
                                is_unsafe: f.is_unsafe,
                                params,
                                bounds,
                                decl: self.tpl.fns.len(),
                                identity,
                                recv: None,
                                hidden: f.generics.iter().any(|g| g.hidden),
                                preds: Vec::new(),
                            });
                            self.generic_fn_bounds.push((index, f, module));
                            self.tpl.fns.push(f);
                            // Each `where` predicate is a hidden generic function of the same parameters that
                            // returns the predicate, instantiated and evaluated at each call (CG11).
                            for (i, pred) in f.preds.iter().enumerate() {
                                let pred_fn = self.predicate_fn(f, pred, i);
                                let p = self.declare_hidden_generic(pred_fn, module);
                                self.globals.generic_fns[index].preds.push((p, pred.span));
                            }
                        }
                        self.globals.modules[module].value_priv.insert(name.clone(), f.is_priv);
                    }
                    ast::Item::Const(c) => {
                        let name = &c.name.name;
                        if self.globals.modules[module].values.contains_key(name) || builtin(name).is_some() {
                            diags.error(
                                Code::DUPLICATE_NAME,
                                c.name.span,
                                format!("`{name}` is defined more than once"),
                            );
                            continue;
                        }
                        let id = ConstId(self.const_decls.len());
                        let global = match c.kind {
                            ast::ConstKind::Const => Global::Const(id),
                            ast::ConstKind::Static | ast::ConstKind::StaticMut => Global::Static(id),
                        };
                        self.globals.modules[module].values.insert(name.clone(), global);
                        self.globals.modules[module].value_priv.insert(name.clone(), c.is_priv);
                        self.globals.const_tys.push(Ty::Error);
                        self.globals.const_kinds.push(match c.kind {
                            ast::ConstKind::Const => tir::ConstKind::Const,
                            ast::ConstKind::Static => tir::ConstKind::Static,
                            ast::ConstKind::StaticMut => tir::ConstKind::StaticMut,
                        });
                        self.globals.const_names.push(name.clone());
                        // A copy that lives as long as the compilation: array lengths and const arguments read
                        // the initializers of the constants they name (`crate::consteval`).
                        let init: &'static ast::Expr = Box::leak(Box::new(c.value.clone()));
                        self.globals.const_inits.push((module, init));
                        self.const_decls.push(NamedSrc { decl: c, module });
                    }
                    // A module-level `const assert` is a hidden constant of type `()` whose initializer is the
                    // assertion, so it is evaluated with the other constants (`spec/const-eval.md`, CE13). Its name
                    // is no identifier, so nothing can name it.
                    ast::Item::ConstAssert(a) => {
                        let name = format!("const assert@{}", a.span.lo);
                        let decl: &'static ast::ConstDecl = Box::leak(Box::new(ast::ConstDecl {
                            is_priv: true,
                            kind: ast::ConstKind::Const,
                            name: ast::Ident { name: name.clone(), span: a.span },
                            ty: ast::Type { kind: ast::TypeKind::Unit, span: a.span },
                            value: ast::Expr { kind: ast::ExprKind::ConstAssert(Box::new(a.clone())), span: a.span },
                            span: a.span,
                        }));
                        self.globals.const_tys.push(Ty::Error);
                        self.globals.const_kinds.push(tir::ConstKind::Const);
                        self.globals.const_names.push(name);
                        self.globals.const_inits.push((module, &decl.value));
                        self.const_decls.push(NamedSrc { decl, module });
                    }
                    ast::Item::Extension(e) => self.declare_extension_name(module, e, diags),
                    ast::Item::Extern(block) => self.declare_extern(module, block, diags),
                    ast::Item::ExternFn(e) => {
                        let name = &e.decl.name.name;
                        if self.globals.modules[module].values.contains_key(name) || builtin(name).is_some() {
                            diags.error(
                                Code::DUPLICATE_NAME,
                                e.decl.name.span,
                                format!("`{name}` is defined more than once"),
                            );
                            continue;
                        }
                        // This internal symbol is not expressible as a source identifier. Native C linkage
                        // never acquires the WebAssembly export attribute, including in dependencies.
                        let symbol = if e.abi == "js" {
                            format!("{}{name}", tir::BROWSER_EXPORT_PREFIX)
                        } else {
                            name.clone()
                        };
                        let id = self.push_fn(FnItem::plain(&e.decl, symbol, module, None));
                        // A `priv` one has no C symbol: `priv` hides it from C as from other packages (`spec/library.md`, LB5).
                        self.fn_items[id.0].is_exported = !e.decl.is_priv;
                        self.globals.modules[module].values.insert(name.clone(), Global::Func(id));
                        self.globals.modules[module].value_priv.insert(name.clone(), e.decl.is_priv);
                        if e.abi != "js" {
                            self.globals.c_functions.insert(id);
                        }
                        self.export_srcs.push((id, e));
                    }
                    ast::Item::Annotation(a) => self.declare_annotation_defaults(module, a),
                    ast::Item::Struct(_)
                    | ast::Item::Enum(_)
                    | ast::Item::ErrorEnum(_)
                    | ast::Item::TypeAlias(_)
                    | ast::Item::Interface(_)
                    | ast::Item::Impl(_) => {}
                }
            }
        }
        match self.mode {
            crate::EntryMode::Build => {}
            crate::EntryMode::Test | crate::EntryMode::Lint => {
                let first = self.fn_items.len();
                self.declare_tests(diags);
                self.test_functions = first..self.fn_items.len();
                self.declare_fuzzes(diags);
            }
            crate::EntryMode::Bench => self.declare_benches(diags),
            crate::EntryMode::Fuzz => self.declare_fuzzes(diags),
        }
    }

    /// Declares the `fuzz` targets of the entry package as ordinary functions, `__carrot_fuzz_<name>`, after
    /// checking the signature: one read-only `[u8]` parameter, no result, no type parameters, and a name no other
    /// target of the package has (`spec/fuzz.md`, FZ1-FZ2). `carrot fuzz` builds one of them; `carrot test`
    /// checks them all and, with `--fuzz-replay`, runs them on saved inputs. Every other build ignores them.
    fn declare_fuzzes(&mut self, diags: &mut Diagnostics) {
        let root = self.globals.modules[self.entry].package;
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for module in 0..self.module_asts.len() {
            if self.globals.modules[module].package != root {
                continue;
            }
            let ast = self.module_asts[module];
            for fuzz in &ast.fuzzes {
                if let Some(problem) = fuzz_signature_problem(&fuzz.func) {
                    let at = match problem.1 {
                        Some(span) => span,
                        None => fuzz.name_span,
                    };
                    diags.error(Code::INVALID_FUZZ, at, problem.0);
                    continue;
                }
                if !seen.insert(fuzz.name.clone()) {
                    diags.error(
                        Code::INVALID_FUZZ,
                        fuzz.name_span,
                        format!("the fuzz target `{}` is defined more than once in this package", fuzz.name),
                    );
                    continue;
                }
                let name = fuzz.func.name.name.clone();
                if self.globals.modules[module].values.contains_key(&name) || builtin(&name).is_some() {
                    diags.error(Code::DUPLICATE_NAME, fuzz.name_span, format!("`{name}` is defined more than once"));
                    continue;
                }
                let full = self.globals.qualified(module, &name);
                let id = self.push_fn(FnItem::plain(&fuzz.func, full, module, None));
                self.globals.modules[module].values.insert(name.clone(), Global::Func(id));
                self.globals.modules[module].value_priv.insert(name, true);
                let module_path = test_module_path(&self.globals.modules[module].path);
                self.fuzzes.push(tir::FuzzEntry {
                    name: fuzz.name.clone(),
                    module: module_path,
                    span: fuzz.name_span,
                    func: id,
                });
            }
        }
    }

    /// Declares the `bench` blocks of the entry package as ordinary functions: the parser names each one
    /// `__carrot_bench_N`, with no parameters and no result (`spec/bench.md`, BN1). One call of the function is one
    /// iteration of the measurement, so the harness times the whole body. Benches of dependency packages are not
    /// measured, so they are not declared; every other build ignores them entirely.
    fn declare_benches(&mut self, diags: &mut Diagnostics) {
        let root = self.globals.modules[self.entry].package;
        for module in 0..self.module_asts.len() {
            if self.globals.modules[module].package != root {
                continue;
            }
            let ast = self.module_asts[module];
            for bench in &ast.benches {
                let name = bench.func.name.name.clone();
                if self.globals.modules[module].values.contains_key(&name) || builtin(&name).is_some() {
                    diags.error(Code::DUPLICATE_NAME, bench.name_span, format!("`{name}` is defined more than once"));
                    continue;
                }
                let full = self.globals.qualified(module, &name);
                let id = self.push_fn(FnItem::plain(&bench.func, full, module, None));
                self.globals.modules[module].values.insert(name.clone(), Global::Func(id));
                self.globals.modules[module].value_priv.insert(name, true);
                let module_path = test_module_path(&self.globals.modules[module].path);
                self.benches.push(tir::BenchEntry {
                    name: bench.name.clone(),
                    module: module_path,
                    span: bench.name_span,
                    func: id,
                });
            }
        }
    }

    /// Declares the `test` blocks of the entry package as ordinary functions: the parser names the wrapper
    /// `__carrot_test_N` and its body `__carrot_test_N_body`, both returning `Result<()>` (the dynamic error, so
    /// `?` accepts an assertion failure and any other error type). Tests of
    /// dependency packages are not run, so they are not declared. A normal build ignores them entirely: they are
    /// stripped from the program. The attributes are validated here, before the bodies, so a bad attribute is
    /// reported even if the body is fine.
    fn declare_tests(&mut self, diags: &mut Diagnostics) {
        let root = self.globals.modules[self.entry].package;
        let enabled_features = self.collect_enabled_features(root);
        for module in 0..self.module_asts.len() {
            if self.globals.modules[module].package != root {
                continue;
            }
            let ast = self.module_asts[module];
            let module_path = test_module_path(&self.globals.modules[module].path);
            let mut module_attrs = tir::TestAttrs::default();
            apply_test_annotations(&ast.annotations, "module", &enabled_features, &mut module_attrs, diags);
            let mut module_hooks = crate::test_expand::HookScope::default();
            crate::test_expand::collect_scope_hooks(&ast.items, &mut module_hooks);
            // Record module-level `#[before_all]` / `#[after_all]` hooks and `#[no_mutate]` functions.
            let module_no_mutate = ast.annotations.iter().any(|a| a.name.name == "no_mutate");
            for item in &ast.items {
                if let ast::Item::Fn(f) = item
                    && let Some(&Global::Func(id)) = self.globals.modules[module].values.get(&f.name.name)
                {
                    if module_no_mutate || f.annotations.iter().any(|a| a.name.name == "no_mutate") {
                        self.no_mutate_funcs.push(id);
                    }
                    if f.annotations.iter().any(|a| a.name.name == "before_all") {
                        self.test_hooks.push(tir::TestHookEntry {
                            kind: tir::TestHookKind::BeforeAll,
                            module: module_path.clone(),
                            name: f.name.name.clone(),
                            span: f.name.span,
                            func: id,
                        });
                    }
                    if f.annotations.iter().any(|a| a.name.name == "after_all") {
                        self.test_hooks.push(tir::TestHookEntry {
                            kind: tir::TestHookKind::AfterAll,
                            module: module_path.clone(),
                            name: f.name.name.clone(),
                            span: f.name.span,
                            func: id,
                        });
                    }
                }
            }
            for test in &ast.tests {
                self.declare_one_test(
                    module,
                    &module_path,
                    &[],
                    &module_hooks,
                    &module_attrs,
                    &enabled_features,
                    test,
                    diags,
                );
            }
            for group in &ast.groups {
                self.declare_test_group(
                    module,
                    &module_path,
                    &[],
                    &module_hooks,
                    &module_attrs,
                    &enabled_features,
                    group,
                    diags,
                );
            }
        }
    }

    /// Collects the enabled feature names from the generated `features` module of `package` (#1230).
    fn collect_enabled_features(&self, package: usize) -> Vec<String> {
        let mut out = Vec::new();
        for (m, ast) in self.module_asts.iter().enumerate() {
            if self.globals.modules[m].package == package
                && self.globals.modules[m].path.len() == 1
                && self.globals.modules[m].path[0] == "features"
            {
                for item in &ast.items {
                    if let ast::Item::Const(c) = item
                        && matches!(c.value.kind, ast::ExprKind::Bool(true))
                    {
                        out.push(c.name.name.clone());
                    }
                }
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn declare_test_group(
        &mut self,
        module: usize,
        module_path: &str,
        parent_groups: &[String],
        parent_hooks: &crate::test_expand::HookScope,
        inherited: &tir::TestAttrs,
        enabled_features: &[String],
        group: &'t ast::TestGroupDecl,
        diags: &mut Diagnostics,
    ) {
        // `use` is not allowed inside a `group` block (issue #1228).
        for u in &group.uses {
            diags.error(
                Code::TEST_ATTRIBUTE,
                u.span,
                "`use` declarations are not allowed inside a `group` block; move the `use` to module scope",
            );
        }
        let mut group_attrs = inherited.clone();
        apply_test_annotations(&group.annotations, "group", enabled_features, &mut group_attrs, diags);
        let mut group_hooks = parent_hooks.clone();
        crate::test_expand::collect_scope_hooks(&group.items, &mut group_hooks);
        let mut groups = parent_groups.to_vec();
        groups.push(group.name.clone());
        // Declare helper functions, fixtures, and hooks inside the group.
        for item in &group.items {
            if let ast::Item::Fn(f) = item {
                let name = f.name.name.clone();
                if !self.globals.modules[module].values.contains_key(&name) && builtin(&name).is_none() {
                    let full = self.globals.qualified(module, &name);
                    let id = self.push_fn(FnItem::plain(f, full, module, None));
                    self.globals.modules[module].values.insert(name.clone(), Global::Func(id));
                    self.globals.modules[module].value_priv.insert(name, true);
                }
            }
        }
        // Check for duplicate test names within this group (issue #1228).
        let mut seen_names: std::collections::HashSet<&str> = std::collections::HashSet::new();
        for test in &group.tests {
            if !seen_names.insert(test.name.as_str()) {
                diags.error(
                    Code::DUPLICATE_NAME,
                    test.name_span,
                    format!("duplicate test `{}` in group `{}`", test.name, group.name),
                );
            }
            self.declare_one_test(
                module,
                module_path,
                &groups,
                &group_hooks,
                &group_attrs,
                enabled_features,
                test,
                diags,
            );
        }
        for child in &group.groups {
            self.declare_test_group(
                module,
                module_path,
                &groups,
                &group_hooks,
                &group_attrs,
                enabled_features,
                child,
                diags,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn declare_one_test(
        &mut self,
        module: usize,
        module_path: &str,
        groups: &[String],
        hooks: &crate::test_expand::HookScope,
        inherited: &tir::TestAttrs,
        enabled_features: &[String],
        test: &'t ast::TestDecl,
        diags: &mut Diagnostics,
    ) {
        let mut attrs = inherited.clone();
        // Legacy `[...]` attributes after the test name: keep supporting with deprecation warning + `carrot fix` edit (#1217).
        if !test.attrs.is_empty() {
            let legacy = check_test_attrs(test, diags);
            if legacy.ignore {
                attrs.ignore = true;
            }
            if legacy.timeout_ms.is_some() {
                attrs.timeout_ms = legacy.timeout_ms;
            }
            if legacy.should_panic {
                attrs.should_panic = true;
                attrs.should_panic_message = legacy.should_panic_message;
            }
            if legacy.should_fail {
                attrs.should_fail = true;
            }
            if let Some(bracket_span) = test.legacy_attrs_span {
                let replacement_attrs = format_legacy_attrs_as_annotations(&test.attrs);
                let test_start = Span::new(test.span.file, test.span.lo, test.span.lo);
                // Remove ` [...]` (including the preceding space if present).
                let remove_lo = bracket_span.lo.saturating_sub(1);
                let remove_span = Span::new(bracket_span.file, remove_lo, bracket_span.hi);
                let d = diags.warning(
                    Code::TEST_ATTRIBUTE,
                    bracket_span,
                    "test attributes after the name (`[...]`) are deprecated; write them as `#[...]` annotations before `test`",
                );
                d.label(bracket_span, "deprecated test attribute syntax");
                d.suggest_edits(
                    "move test attributes to `#[...]` before `test`",
                    vec![
                        carrot_diag::Edit { span: test_start, replacement: format!("{replacement_attrs}\n") },
                        carrot_diag::Edit { span: remove_span, replacement: String::new() },
                    ],
                    carrot_diag::Applicability::MachineApplicable,
                );
            }
        }
        apply_test_annotations(&test.annotations, "test", enabled_features, &mut attrs, diags);
        if attrs.should_panic && attrs.should_fail && test.attrs.is_empty() {
            // Also handled by `conflicts should_panic` in `annotations.rs`, no duplicate error needed.
        }
        // Check compile-time `#[only_if(os/arch/feature)]` / `#[skip_if(...)]` (#1230) and `#[should_not_compile]` (#1225).
        if let Some(snc) = &mut attrs.should_not_compile {
            let file = self.sources.get(test.body_func.body.span.file);
            let lo = (test.body_func.body.span.lo as usize).min(file.text.len());
            let hi = (test.body_func.body.span.hi as usize).min(file.text.len());
            if lo < hi {
                snc.body_source = file.text[lo..hi].to_string();
            }
            snc.module_file = file.path.clone();
        }
        if attrs.compile_skip_reason.is_some() || attrs.should_not_compile.is_some() {
            // For compile-time skipped or `#[should_not_compile]` tests, synthesize a dummy no-op function so the
            // body is never compiled into the binary (and compile-fail errors never break other tests).
            let dummy = Box::leak(Box::new(dummy_ok_test_fn(&test.func.name.name, test.name_span)));
            let full = self.globals.qualified(module, &dummy.name.name);
            let id = self.push_fn(FnItem::plain(dummy, full, module, None));
            self.globals.modules[module].values.insert(dummy.name.name.clone(), Global::Func(id));
            self.globals.modules[module].value_priv.insert(dummy.name.name.clone(), true);
            self.tests.push(tir::TestEntry {
                name: test.name.clone(),
                module: module_path.to_string(),
                groups: groups.to_vec(),
                span: test.name_span,
                func: id,
                body: id,
                attrs,
            });
            return;
        }
        if self.declare_expanded_test(module, module_path, groups, hooks, &attrs, test, diags) {
            return;
        }
        // The parser leaves the test as two functions: the wrapper named `__carrot_test_N` (which prints
        // an error before returning it) and the renamed body `__carrot_test_N_body`. Both are declared
        // package-private; the runner calls the wrapper.
        let mut declared = [None, None];
        for (slot, func) in declared.iter_mut().zip([&test.func, &test.body_func]) {
            let name = func.name.name.clone();
            if self.globals.modules[module].values.contains_key(&name) || builtin(&name).is_some() {
                diags.error(Code::DUPLICATE_NAME, test.name_span, format!("`{name}` is defined more than once"));
                continue;
            }
            let full = self.globals.qualified(module, &name);
            let id = self.push_fn(FnItem::plain(func, full, module, None));
            self.globals.modules[module].values.insert(name.clone(), Global::Func(id));
            self.globals.modules[module].value_priv.insert(name, true);
            *slot = Some(id);
        }
        if let [Some(func), Some(body)] = declared {
            self.tests.push(tir::TestEntry {
                name: test.name.clone(),
                module: module_path.to_string(),
                groups: groups.to_vec(),
                span: test.name_span,
                func,
                body,
                attrs,
            });
        }
    }

    /// An extension method's name joins the module's extension namespace (`spec/extensions.md`, EX1). Several
    /// declarations may share a name when their receiver types differ; the receiver and the function itself are
    /// resolved by [`Sema::register_extensions`] once imports are known.
    fn declare_extension_name(&mut self, module: usize, e: &'t ast::ExtensionDecl, diags: &mut Diagnostics) {
        let name = e.func.name.name.clone();
        if !e.func.has_body {
            diags.error(Code::SYNTAX, e.func.name.span, format!("the extension method `{name}` has no body"));
        }
        let is_priv = e.func.is_priv;
        if let Some(&previous) = self.globals.modules[module].extension_priv.get(&name)
            && previous != is_priv
        {
            diags.error(
                Code::DUPLICATE_NAME,
                e.func.name.span,
                format!("the extension method `{name}` is declared both `priv` and public in this module"),
            );
        }
        self.globals.modules[module].extension_priv.entry(name.clone()).or_insert(is_priv);
        let id = self.globals.extensions.len();
        self.globals.extensions.push(crate::globals::ExtensionInfo {
            name: name.clone(),
            recv: Ty::Error,
            module,
            params: Vec::new(),
            recv_params: Vec::new(),
            bounds: Vec::new(),
            generic: None,
            func: None,
            span: e.func.name.span,
            from_impl: None,
        });
        self.globals.modules[module].extensions.entry(name).or_default().push(id);
        self.extension_srcs.push(crate::session::ExtensionSrc {
            recv: &e.recv,
            func: &e.func,
            wheres: &[],
            module,
            from_impl: None,
        });
    }

    /// Registers the functions of an `extern "C"` block. A symbol is declared once: a second declaration with the
    /// same name and signature reuses it (and is what a second module binds its own name to).
    fn declare_extern(&mut self, module: usize, block: &'t ast::ExternBlock, diags: &mut Diagnostics) {
        if block.abi != "C" {
            diags.error(
                Code::C_ABI,
                block.abi_span,
                format!("the `{}` ABI is not supported; only \"C\" is", block.abi),
            );
        }
        for decl in &block.decls {
            let symbol = decl.name.name.clone();
            let is_priv = block.is_priv || decl.is_priv;
            if self.globals.modules[module].values.contains_key(&symbol) || builtin(&symbol).is_some() {
                diags.error(Code::DUPLICATE_NAME, decl.name.span, format!("`{symbol}` is defined more than once"));
                continue;
            }
            if symbol == "main" || symbol.starts_with("carrot_rt_") || symbol.starts_with("carrot.") {
                diags.error(
                    Code::INVALID_EXTERN,
                    decl.name.span,
                    format!("`{symbol}` is reserved by the runtime and cannot be declared as an `extern` function"),
                );
                continue;
            }
            if !decl.generics.is_empty() || !decl.where_clause.is_empty() {
                diags.error(Code::INVALID_EXTERN, decl.name.span, "an `extern` function cannot be generic");
                continue;
            }
            let pkg = self.globals.package_of(module);
            let id = match self.globals.extern_symbols.get(&(pkg, symbol.clone())).copied() {
                Some(id) => id,
                None => {
                    let id = self.globals.externs.len();
                    self.globals.externs.push(ExternInfo {
                        symbol: symbol.clone(),
                        sig: Signature::placeholder(),
                        vararg: decl.is_vararg,
                        blocking: decl.is_blocking,
                    });
                    self.globals.extern_symbols.insert((pkg, symbol.clone()), id);
                    id
                }
            };
            // Every declaration is resolved, so a second one with a different signature is reported instead of
            // silently linking to the wrong ABI.
            self.extern_srcs.push(ExternSrc { decl, module, extern_id: id });
            self.globals.modules[module].values.insert(symbol.clone(), Global::Extern(id));
            self.globals.modules[module].value_priv.insert(symbol, is_priv);
        }
    }

    /// The identity instance of every generic type (its arguments are its own parameters) is what struct literals
    /// and variant constructors are matched against, and its methods are checked against the declared bounds.
    /// Default methods of interfaces are checked once with `Self` as a type parameter.
    pub(crate) fn declare_identities(&mut self, diags: &mut Diagnostics) {
        for g in self.start.generic_adt..self.globals.generic_adts.len() {
            let args: Vec<Ty> = self.globals.generic_adts[g].params.iter().map(|p| param_ty(p)).collect();
            // An impl head may already have needed it (`IterMut<&mut List<T, A>>` names the identity of `List`), and a
            // second instance of the same arguments would be a different type with the same spelling.
            if !self.globals.adt_instances.contains_key(&(g, args.clone())) {
                self.allocate_adt(g, args.clone(), diags);
            }
            self.globals.generic_adts[g].identity = self.globals.adt_instances[&(g, args)];
        }
        // Default methods of interfaces are checked once with `Self` as a type parameter and the interface's own
        // parameters as opaque types.
        for i in self.start.iface..self.tpl.ifaces.len() {
            let decl = self.tpl.ifaces[i];
            let module = self.globals.interfaces[i].module;
            let iface_name = self.globals.interfaces[i].name.clone();
            let params = self.globals.interfaces[i].params.clone();
            let iface_bounds = self.globals.interfaces[i].bounds.clone();
            let subst: Vec<(String, Ty)> = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
            let self_args: Vec<Ty> = params.iter().map(|p| param_ty(p)).collect();
            let mut base_bounds: Vec<(String, Vec<Bound>)> =
                vec![("Self".to_string(), vec![Bound::User(i, self_args)])];
            base_bounds.extend(params.iter().cloned().zip(iface_bounds));
            for m in decl.methods.iter().filter(|m| m.has_body && !uses_self_reflection(&m.decl)) {
                let mut item_subst: Vec<(String, Ty)> = Vec::new();
                let mut item_bounds: Vec<(String, Vec<Bound>)> = Vec::new();
                for g in &m.decl.generics {
                    item_subst.push((g.name.name.clone(), param_ty(&g.name.name)));
                }
                item_subst.extend(subst.iter().cloned());
                for (g, bounds) in
                    m.decl.generics.iter().zip(method_bounds(&m.decl, &subst, &self.globals, module, diags))
                {
                    item_bounds.push((g.name.name.clone(), bounds));
                }
                item_bounds.extend(base_bounds.iter().cloned());
                let item = FnItem {
                    decl: &m.decl,
                    name: format!("{iface_name}.{}", m.decl.name.name),
                    module,
                    self_ty: Some(param_ty("Self")),
                    subst: item_subst,
                    bounds: item_bounds,
                    symbolic: true,
                    check_body: true,
                    is_unsafe: m.decl.is_unsafe,
                    is_exported: false,
                };
                self.push_fn(item);
            }
        }
    }
}

/// The bounds of each method-level type parameter, resolved with the declaration's enclosing substitution
/// (`base`) and the method's own parameters as opaque types.
pub(crate) fn method_bounds(
    f: &ast::FnDecl,
    base: &[(String, Ty)],
    globals: &Globals,
    module: usize,
    diags: &mut Diagnostics,
) -> Vec<Vec<Bound>> {
    let mut subst: Vec<(String, Ty)> =
        f.generics.iter().map(|g| (g.name.name.clone(), param_ty(&g.name.name))).collect();
    subst.extend(base.iter().cloned());
    let mut all: Vec<Vec<Bound>> =
        f.generics.iter().map(|p| globals.generic_param_bounds(p, &subst, module, diags)).collect();
    let mut projections = Vec::new();
    for pred in &f.where_clause {
        let index = match &pred.ty.kind {
            ast::TypeKind::Path(segs) if segs.len() == 1 && segs[0].args.is_empty() => {
                f.generics.iter().position(|g| g.name.name == segs[0].name.name)
            }
            _ => None,
        };
        match index {
            Some(i) => {
                let extra: Vec<Bound> =
                    pred.bounds.iter().filter_map(|b| globals.resolve_bound(b, &subst, module, diags)).collect();
                all[i].extend(extra);
            }
            None => projections.push(pred),
        }
    }
    // A predicate on an associated-type projection of a parameter (`where I.Item: Eq`, AT7) comes after the parameter
    // predicates, so the projection resolves with every bound its parameter has.
    for pred in projections {
        let bounds_so_far: Vec<(String, Vec<Bound>)> =
            f.generics.iter().map(|g| g.name.name.clone()).zip(all.iter().cloned()).collect();
        let subject = globals.resolve_type_bounded(&pred.ty, None, &subst, &bounds_so_far, module, diags);
        let param_names: Vec<&str> = f.generics.iter().map(|g| g.name.name.as_str()).collect();
        match projection_owner(&subject, &param_names) {
            Some(i) => {
                let extra: Vec<Bound> = pred
                    .bounds
                    .iter()
                    .filter_map(|b| globals.resolve_bound(b, &subst, module, diags))
                    .map(|b| Bound::Projected(subject.clone(), Box::new(b)))
                    .collect();
                all[i].extend(extra);
            }
            None if subject != Ty::Error => {
                diags.error(
                    Code::UNSUPPORTED, // e9000: declare-where-non-param
                    pred.ty.span,
                    "a `where` clause on something other than a type parameter or its associated type is not implemented in this compiler yet",
                );
            }
            None => {}
        }
    }
    all
}

/// Validates the attributes of a `test` item and returns the runner-visible form. The accepted attributes are
/// `ignore`, `timeout(ms)`, `should_panic`, `should_panic("text")`, and `should_fail`
/// (spec/test-runner.md). An unknown name, a repeated attribute, a value an attribute does not take, or `should_panic`
/// together with `should_fail` is E0170. A bad attribute never removes the test from the program, so one report does not turn into follow-on diagnostics.
/// The module part of a test's full path: the file's path inside the package's `src`, dotted. The entry files
/// `src/main.ct` and `src/lib.ct` (a one-segment `main` or `lib`) and a single-file target contribute nothing, so
/// a test in the package's entry file is named by its own name alone (spec/test-runner.md).
fn test_module_path(path: &[String]) -> String {
    match path {
        [only] if only == "main" || only == "lib" => String::new(),
        _ => path.join("."),
    }
}

/// What is wrong with a fuzz target's signature, and where, if anything (`spec/fuzz.md`, FZ1). The only accepted
/// shape is `fuzz name(data: [u8]) { ... }`: one read-only byte-slice parameter of any name, no result, no type
/// parameters. The input is libFuzzer's buffer, which the target only reads.
fn fuzz_signature_problem(func: &ast::FnDecl) -> Option<(String, Option<carrot_diag::Span>)> {
    const SHAPE: &str = "a fuzz target takes one parameter, `data: [u8]`";
    if let Some(generic) = func.generics.first() {
        return Some(("a fuzz target cannot have type parameters".to_string(), Some(generic.name.span)));
    }
    if func.is_vararg {
        return Some((SHAPE.to_string(), None));
    }
    let [param] = func.params.as_slice() else {
        let at = func.params.get(1).map(|p| p.span);
        return Some((format!("{SHAPE}, found {}", func.params.len()), at));
    };
    let ast::ParamKind::Named { ty, .. } = &param.kind else {
        return Some((SHAPE.to_string(), Some(param.span)));
    };
    let is_bytes = matches!(&ty.kind, ast::TypeKind::Slice(elem)
        if matches!(&elem.kind, ast::TypeKind::Path(segments)
            if matches!(segments.as_slice(), [only] if only.name.name == "u8" && only.args.is_empty())));
    if !is_bytes {
        return Some((format!("{SHAPE}; this parameter is not a `[u8]`"), Some(ty.span)));
    }
    if param.convention != ast::Convention::Read || param.default.is_some() {
        return Some((format!("{SHAPE}, read-only and without a default"), Some(param.span)));
    }
    if let Some(ret) = &func.ret {
        return Some(("a fuzz target returns nothing".to_string(), Some(ret.span)));
    }
    None
}

fn check_test_attrs(test: &ast::TestDecl, diags: &mut Diagnostics) -> tir::TestAttrs {
    let mut attrs = tir::TestAttrs::default();
    let mut seen: Vec<&str> = Vec::new();
    let mut should_fail_span = None;
    let mut should_panic_span = None;
    for attr in &test.attrs {
        let name = attr.name.name.as_str();
        if seen.contains(&name) {
            diags.error(Code::TEST_ATTRIBUTE, attr.name.span, format!("the test attribute `{name}` is repeated"));
            continue;
        }
        seen.push(name);
        let error = |diags: &mut Diagnostics, message: String| {
            diags.error(Code::TEST_ATTRIBUTE, attr.name.span, message);
        };
        match name {
            "ignore" => match attr.value {
                None => attrs.ignore = true,
                Some(_) => error(diags, "`ignore` takes no value; write `ignore`".to_string()),
            },
            "should_fail" => {
                should_fail_span = Some(attr.name.span);
                match attr.value {
                    None => attrs.should_fail = true,
                    Some(_) => error(diags, "`should_fail` takes no value; write `should_fail`".to_string()),
                }
            }
            "timeout" => match &attr.value {
                Some(ast::TestAttrValue::Int(ms)) if *ms > u64::MAX as u128 => error(
                    diags,
                    "the `timeout` value is too large; it is a number of milliseconds that must fit in 64 bits"
                        .to_string(),
                ),
                Some(ast::TestAttrValue::Int(ms)) => attrs.timeout_ms = Some(*ms as u64),
                Some(ast::TestAttrValue::Str(_)) => {
                    error(diags, "`timeout` takes a number of milliseconds, as in `timeout(500)`".to_string())
                }
                None => error(diags, "`timeout` needs a number of milliseconds, as in `timeout(500)`".to_string()),
            },
            "should_panic" => {
                should_panic_span = Some(attr.name.span);
                match &attr.value {
                    None => attrs.should_panic = true,
                    Some(ast::TestAttrValue::Str(text)) => {
                        attrs.should_panic = true;
                        attrs.should_panic_message = Some(text.clone());
                    }
                    Some(ast::TestAttrValue::Int(_)) => error(
                        diags,
                        "`should_panic` takes an optional message string, as in `should_panic(\"boom\")`".to_string(),
                    ),
                }
            }
            _ => error(
                diags,
                format!(
                    "unknown test attribute `{name}`; expected `ignore`, `timeout`, `should_panic`, or `should_fail`"
                ),
            ),
        }
    }
    if attrs.should_panic && attrs.should_fail {
        let span = match (should_panic_span, should_fail_span) {
            (Some(p), Some(f)) if p.lo > f.lo => p,
            (_, Some(f)) => f,
            (Some(p), None) => p,
            (None, None) => test.name_span,
        };
        diags.error(Code::TEST_ATTRIBUTE, span, "`should_panic` and `should_fail` cannot be combined");
    }
    attrs
}

/// Formats legacy `[ignore, timeout(500)]` test attributes as `#[ignore, timeout(500)]` for `carrot fix` (#1217).
fn format_legacy_attrs_as_annotations(attrs: &[ast::TestAttr]) -> String {
    let mut parts = Vec::with_capacity(attrs.len());
    for a in attrs {
        match &a.value {
            None => parts.push(a.name.name.clone()),
            Some(ast::TestAttrValue::Int(n)) => parts.push(format!("{}({n})", a.name.name)),
            Some(ast::TestAttrValue::Str(s)) => {
                let escaped = s.replace('\\', "\\\\").replace('"', "\\\"");
                parts.push(format!("{}(\"{escaped}\")", a.name.name));
            }
        }
    }
    format!("#[{}]", parts.join(", "))
}

/// Extracts literal string from an annotation argument expression.
fn arg_str(expr: &ast::Expr) -> Option<String> {
    match &expr.kind {
        ast::ExprKind::Str(s) => Some(s.clone()),
        _ => None,
    }
}

/// Extracts literal integer from an annotation argument expression.
fn arg_u64(expr: &ast::Expr) -> Option<u64> {
    match &expr.kind {
        ast::ExprKind::Int(n) => u64::try_from(*n).ok(),
        _ => None,
    }
}

/// Extracts literal bool from an annotation argument expression.
fn arg_bool(expr: &ast::Expr) -> Option<bool> {
    match &expr.kind {
        ast::ExprKind::Bool(b) => Some(*b),
        _ => None,
    }
}

/// Applies `#[...]` annotations from a module, group, or test onto `attrs` (#1217, #1221-#1234).
fn apply_test_annotations(
    annotations: &[ast::Annotation],
    scope_kind: &str,
    enabled_features: &[String],
    attrs: &mut tir::TestAttrs,
    _diags: &mut Diagnostics,
) {
    for a in annotations {
        match a.name.name.as_str() {
            "ignore" => {
                attrs.ignore = true;
                if let Some(arg) = a.args.first()
                    && let Some(reason) = arg_str(&arg.expr)
                {
                    attrs.ignore_reason = Some(reason);
                }
            }
            "timeout" => {
                if let Some(arg) = a.args.first()
                    && let Some(ms) = arg_u64(&arg.expr)
                {
                    attrs.timeout_ms = Some(ms);
                }
            }
            "should_panic" => {
                attrs.should_panic = true;
                if let Some(arg) = a.args.first()
                    && let Some(msg) = arg_str(&arg.expr)
                {
                    attrs.should_panic_message = Some(msg);
                }
            }
            "should_fail" => {
                attrs.should_fail = true;
            }
            "tag" => {
                for arg in &a.args {
                    if let Some(tag) = arg_str(&arg.expr)
                        && !attrs.tags.contains(&tag)
                    {
                        attrs.tags.push(tag);
                    }
                }
            }
            "resource" => {
                let mut name = None;
                let mut read = false;
                for arg in &a.args {
                    match arg.name.as_ref().map(|n| n.name.as_str()) {
                        Some("read") => {
                            if let Some(b) = arg_bool(&arg.expr) {
                                read = b;
                            }
                        }
                        Some("name") | None => {
                            if let Some(s) = arg_str(&arg.expr) {
                                name = Some(s);
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(name) = name {
                    attrs.resources.push(tir::ResourceLock { name, read });
                }
            }
            "serial" => {
                let within_module = a.args.first().is_some_and(|arg| match &arg.expr.kind {
                    ast::ExprKind::Name { name, .. } => name.name == "within_module",
                    ast::ExprKind::Str(s) => s == "within_module",
                    _ => false,
                });
                attrs.serial = Some(tir::SerialMode { within_module, reason: scope_kind.to_string() });
            }
            "only" => {
                attrs.only = true;
            }
            "retries" => {
                if let Some(arg) = a.args.first()
                    && let Some(n) = arg_u64(&arg.expr)
                {
                    attrs.retries = n;
                }
            }
            "long" => {
                attrs.long = true;
            }
            "pass_env" => {
                for arg in &a.args {
                    if let Some(var) = arg_str(&arg.expr)
                        && !attrs.pass_env.contains(&var)
                    {
                        attrs.pass_env.push(var);
                    }
                }
            }
            "only_if" => {
                for arg in &a.args {
                    let key = arg.name.as_ref().map(|n| n.name.as_str()).unwrap_or("");
                    let Some(val) = arg_str(&arg.expr) else { continue };
                    match key {
                        "os" => {
                            if !val.eq_ignore_ascii_case(tir::target_os()) {
                                attrs.compile_skip_reason = Some(format!("only_if(os: \"{val}\")"));
                            }
                        }
                        "arch" => {
                            if !val.eq_ignore_ascii_case(tir::target_arch()) {
                                attrs.compile_skip_reason = Some(format!("only_if(arch: \"{val}\")"));
                            }
                        }
                        "feature" => {
                            if !enabled_features.iter().any(|f| f == &val) {
                                attrs.compile_skip_reason = Some(format!("only_if(feature: \"{val}\")"));
                            }
                        }
                        "env" => attrs.only_if_env.push(val),
                        "command" => attrs.only_if_command.push(val),
                        _ => {}
                    }
                }
            }
            "skip_if" => {
                for arg in &a.args {
                    let key = arg.name.as_ref().map(|n| n.name.as_str()).unwrap_or("");
                    let Some(val) = arg_str(&arg.expr) else { continue };
                    match key {
                        "os" => {
                            if val.eq_ignore_ascii_case(tir::target_os()) {
                                attrs.compile_skip_reason = Some(format!("skip_if(os: \"{val}\")"));
                            }
                        }
                        "arch" => {
                            if val.eq_ignore_ascii_case(tir::target_arch()) {
                                attrs.compile_skip_reason = Some(format!("skip_if(arch: \"{val}\")"));
                            }
                        }
                        "feature" => {
                            if enabled_features.iter().any(|f| f == &val) {
                                attrs.compile_skip_reason = Some(format!("skip_if(feature: \"{val}\")"));
                            }
                        }
                        "env" => attrs.skip_if_env.push(val),
                        "command" => attrs.skip_if_command.push(val),
                        _ => {}
                    }
                }
            }
            "should_not_compile" => {
                let mut code = None;
                let mut message = None;
                for arg in &a.args {
                    match arg.name.as_ref().map(|n| n.name.as_str()) {
                        Some("code") | None if code.is_none() => code = arg_str(&arg.expr),
                        Some("message") => message = arg_str(&arg.expr),
                        _ => {}
                    }
                }
                attrs.should_not_compile = Some(tir::ShouldNotCompile {
                    code,
                    message,
                    body_source: String::new(),
                    module_file: String::new(),
                });
            }
            "virtual_time" => {
                attrs.virtual_time = true;
            }
            "deterministic" => {
                let seed = a.args.first().and_then(|arg| arg_u64(&arg.expr)).unwrap_or(0);
                attrs.deterministic_seed = Some(seed);
            }
            "property" => {
                let cases = a.args.first().and_then(|arg| arg_u64(&arg.expr)).unwrap_or(100);
                attrs.property_cases = Some(cases);
            }
            _ => {}
        }
    }
}

/// Builds a no-op `priv fn name(): Result<()> { Result.Ok(()) }` for compile-time skipped or `#[should_not_compile]` tests.
fn dummy_ok_test_fn(name: &str, span: Span) -> ast::FnDecl {
    let ret = ast::Type {
        kind: ast::TypeKind::Path(vec![ast::PathSegment {
            name: ast::Ident { name: "Result".to_string(), span },
            args: vec![ast::Type { kind: ast::TypeKind::Unit, span }],
        }]),
        span,
    };
    let result = ast::Expr {
        kind: ast::ExprKind::Name { name: ast::Ident { name: "Result".to_string(), span }, args: Vec::new() },
        span,
    };
    let ok =
        ast::Expr { kind: ast::ExprKind::Field(Box::new(result), ast::Ident { name: "Ok".to_string(), span }), span };
    let tail = ast::Expr {
        kind: ast::ExprKind::Call(
            Box::new(ok),
            vec![ast::Arg {
                name: None,
                mut_marker: false,
                synthetic: true,
                mut_span: None,
                expr: ast::Expr { kind: ast::ExprKind::Unit, span },
            }],
        ),
        span,
    };
    ast::FnDecl {
        is_priv: true,
        is_unsafe: false,
        is_blocking: false,
        name: ast::Ident { name: name.to_string(), span },
        generics: Vec::new(),
        params: Vec::new(),
        is_vararg: false,
        ret: Some(ret),
        where_clause: Vec::new(),
        body: ast::Block { stmts: vec![ast::Stmt::Expr(tail)], span }.into(),
        has_body: true,
        is_const: false,
        preds: Vec::new(),
        annotations: Vec::new(),
        span,
    }
}

/// The bounds of each type parameter of a function: from the parameter list and from `where` clauses.
pub(crate) fn fn_bounds(f: &ast::FnDecl, globals: &Globals, module: usize, diags: &mut Diagnostics) -> Vec<Vec<Bound>> {
    method_bounds(f, &[], globals, module, diags)
}

/// Whether an interface default method body uses compile-time reflection on `Self` (`Self.fields`, `Self.variants`,
/// `Self { ... }`, `Self.{...}`, `recv.{...}`), which can only be checked against a concrete implementing type.
fn uses_self_reflection(f: &ast::FnDecl) -> bool {
    struct Finder(bool);
    impl carrot_syntax::walk::Visit for Finder {
        fn expr(&mut self, e: &ast::Expr) {
            if self.0 {
                return;
            }
            match &e.kind {
                ast::ExprKind::StructLit(path, _, _, _) if path.first().is_some_and(|id| id.name == "Self") => {
                    self.0 = true;
                    return;
                }
                ast::ExprKind::ReflectLit { .. } | ast::ExprKind::DynField(_, _) => {
                    self.0 = true;
                    return;
                }
                ast::ExprKind::Field(base, member)
                    if matches!(member.name.as_str(), "fields" | "variants")
                        && matches!(&base.kind, ast::ExprKind::Name { name, args } if name.name == "Self" && args.is_empty()) =>
                {
                    self.0 = true;
                    return;
                }
                _ => {}
            }
            carrot_syntax::walk::walk_expr(self, e);
        }

        fn pattern(&mut self, p: &ast::Pattern) {
            if self.0 {
                return;
            }
            if matches!(p.kind, ast::PatternKind::ReflectVariant { .. }) {
                self.0 = true;
                return;
            }
            carrot_syntax::walk::walk_pattern(self, p);
        }
    }
    let mut finder = Finder(false);
    carrot_syntax::walk::walk_block(&mut finder, &f.body);
    finder.0
}
