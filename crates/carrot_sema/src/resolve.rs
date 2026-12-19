//! Resolving every written type: aliases, fields, variants, signatures, constants, and extern declarations.

use crate::derives::parse_derives;
use crate::generics::{Bound, param_ty};
use crate::globals::{Globals, TypeName};
use crate::session::{NamedSrc, Sema};
use crate::types::check_storable;
use crate::validate::check_infinite_size;
use carrot_diag::{Code, Diagnostics, Span};
use carrot_syntax::ast;
use carrot_tir::{self as tir, ParamSig, Signature, Ty};

impl Sema<'_> {
    /// Resolves the bounds of generic functions, extensions, and methods again: a bound that names an instance of
    /// a generic type in its arguments (`I: Iterator<Option<T>>`) held `Error` before the instance existed, and
    /// inference reads those arguments. Errors were reported by the first resolution.
    fn refresh_generic_bounds(&mut self) {
        self.generic_fn_bounds_clean.resize(self.globals.generic_fns.len(), false);
        self.method_bounds_clean.resize(self.tpl.methods.len(), false);
        while self.first_dirty_generic_fn_bound < self.generic_fn_bounds_clean.len()
            && self.generic_fn_bounds_clean[self.first_dirty_generic_fn_bound]
        {
            self.first_dirty_generic_fn_bound += 1;
        }
        while self.first_dirty_method_bound < self.method_bounds_clean.len()
            && self.method_bounds_clean[self.first_dirty_method_bound]
        {
            self.first_dirty_method_bound += 1;
        }
        let mut quiet = Diagnostics::default();
        for g in self.first_dirty_generic_fn_bound..self.globals.generic_fns.len() {
            if self.generic_fn_bounds_clean[g] {
                continue;
            }
            let info = &self.globals.generic_fns[g];
            let (decl, module, identity) = (self.tpl.fns[info.decl], info.module, info.identity);
            let params = info.params.clone();
            let bounds = if info.recv.is_none() {
                crate::declare::fn_bounds(decl, &self.globals, module, &mut quiet)
            } else {
                let Some(ext) = self.globals.extensions.iter().position(|e| e.generic == Some(g)) else { continue };
                let subst: Vec<(String, Ty)> = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
                let consts = self.extension_const_params(ext);
                let bounds = self.extension_param_bounds(ext, &params, &consts, &subst, &mut quiet);
                self.globals.extensions[ext].bounds = bounds.clone();
                bounds
            };
            self.generic_fn_bounds_clean[g] = !bounds_have_error(&bounds);
            self.fn_items[identity.0].bounds = params.iter().cloned().zip(bounds.iter().cloned()).collect();
            self.globals.generic_fns[g].bounds = bounds;
        }
        for t in self.first_dirty_method_bound..self.tpl.methods.len() {
            if self.method_bounds_clean[t] {
                continue;
            }
            let template = &self.tpl.methods[t];
            // The impl's free parameters (IM11) lead the method's own and keep the bounds they were given.
            let free = &template.params[..template.free_bounds.len()];
            let mut base = template.base_subst.clone();
            base.extend(free.iter().map(|p| (p.clone(), param_ty(p))));
            let mut bounds = template.free_bounds.clone();
            bounds.extend(crate::declare::method_bounds(
                template.decl,
                &base,
                &self.globals,
                template.module,
                &mut quiet,
            ));
            let identity = template.identity;
            let Some(entry) = self.globals.method_templates.get_mut(&identity).filter(|m| m.template == t) else {
                continue;
            };
            self.method_bounds_clean[t] = !bounds_have_error(&bounds);
            entry.bounds = bounds.clone();
            let template = &mut self.tpl.methods[t];
            let mut env: Vec<(String, Vec<Bound>)> =
                template.params.iter().cloned().zip(bounds.iter().cloned()).collect();
            env.extend(template.base_bounds.iter().cloned());
            template.bounds = bounds;
            self.fn_items[identity.0].bounds = env;
        }
    }

    /// Resolves the `Fn(...)` bounds that named an instance of a generic type again (`F: FnOnce(T): Option<U>`):
    /// they resolved to `Error` before the instance existed. Errors were reported by the first resolution.
    fn refresh_fn_bounds(&mut self) {
        let mut quiet = Diagnostics::default();
        let pending = std::mem::take(&mut *self.globals.fn_bound_srcs.borrow_mut());
        let mut still = Vec::new();
        for (index, ty, subst, module) in pending {
            let ast::TypeKind::Fn { params, ret, .. } = &ty.kind else { continue };
            let params: Vec<Ty> =
                params.iter().map(|p| self.globals.resolve_type_in(p, None, &subst, module, &mut quiet)).collect();
            let ret = ret
                .as_ref()
                .map(|r| self.globals.resolve_type_in(r, None, &subst, module, &mut quiet))
                .unwrap_or(Ty::Unit);
            let sig = tir::FnSig { variadic: false, params, ret: Box::new(ret) };
            let unresolved = format!("{sig:?}").contains("Error");
            self.globals.fn_bounds.borrow_mut()[index] = sig;
            if unresolved {
                still.push((index, ty, subst, module));
            }
        }
        self.globals.fn_bound_srcs.borrow_mut().extend(still);
    }

    /// Resolves every written type: aliases, fields, variants, signatures, extern declarations, and constants. It
    /// runs again after each round of instances, because a type that mentioned an instance that did not exist yet
    /// resolved to `Error`.
    pub(crate) fn resolve_all(&mut self, diags: &mut Diagnostics) {
        self.struct_clean.resize(self.globals.structs.len(), false);
        self.enum_clean.resize(self.globals.enums.len(), false);
        self.struct_cycle_free.resize(self.globals.structs.len(), false);
        self.enum_cycle_free.resize(self.globals.enums.len(), false);
        self.iface_clean.resize(self.globals.interfaces.len(), false);
        self.const_clean.resize(self.const_decls.len(), false);
        self.default_sig_clean.resize(self.fn_items.len(), false);
        self.pending_assoc_clean.resize(self.pending_assoc.len(), false);
        self.impl_methods_clean.resize(self.globals.impls.len(), false);
        self.impl_reqs_clean.resize(self.globals.impls.len(), false);
        self.impl_sigs_clean.resize(self.globals.impls.len(), false);

        if !self.aliases_clean {
            let diags_before = diags.len();
            let reqs_before = self.globals.requests.borrow().len();
            let mut state = vec![0u8; self.alias_decls.len()];
            state[..self.start.alias].fill(2);
            for i in self.start.alias..self.alias_decls.len() {
                resolve_alias(i, &self.alias_decls, &mut self.globals, &mut state, diags);
            }
            self.aliases_clean = diags.len() == diags_before
                && self.globals.requests.borrow().len() == reqs_before
                && self.globals.aliases.iter().all(|t| !ty_has_error(t));
        }
        // A generic impl's bindings are resolved again once the instance they write against exists, so a binding
        // may use `Self` (`spec/associated-types.md`, AT2).
        self.re_resolve_pending_assoc(diags);
        // An extension's receiver may name a generic type, whose instance appears only after the previous pass's
        // requests were allocated; resolve it before the signatures that use it (`spec/extensions.md`).
        self.refresh_extensions(diags);
        self.refresh_fn_bounds();
        if self.resolve_passes > 0 {
            self.refresh_generic_bounds();
        }
        while self.first_dirty_struct < self.struct_clean.len() && self.struct_clean[self.first_dirty_struct] {
            self.first_dirty_struct += 1;
        }
        let mut any_adt_resolved = false;
        for id in self.first_dirty_struct..self.globals.structs.len() {
            if self.struct_clean[id] {
                continue;
            }
            any_adt_resolved = true;
            // An `impl Interface` wrapper has no declaration: its field is set when its concrete type is known.
            let Some(entry) = &self.src.structs[id] else {
                self.struct_clean[id] = true;
                continue;
            };
            let diags_before = diags.len();
            let reqs_before = self.globals.requests.borrow().len();
            let module = entry.module;
            let is_annotation = self.globals.annotations.iter().any(|a| a.value == id);
            let fields: Vec<tir::FieldDef> = entry
                .decl
                .fields
                .iter()
                .map(|f| {
                    let ty = self.globals.resolve_type_bounded(&f.ty, None, &entry.subst, &entry.bounds, module, diags);
                    // An instance of a generic type is second-class when an argument is (SC3), so its own field
                    // may hold the view; the check applies where the instance is stored instead. An annotation's
                    // value struct may hold `str` (its values are compile-time constants, RFL16).
                    if entry.subst.is_empty() && !is_annotation {
                        check_storable(&ty, f.ty.span, "a struct field", diags);
                    }
                    tir::FieldDef { name: f.name.name.clone(), ty, span: f.name.span, is_priv: f.is_priv }
                })
                .collect();
            check_unique_fields(entry.decl.fields.iter().map(|f| &f.name), diags);
            if entry.decl.is_union {
                for field in &fields {
                    if field.ty != Ty::Error && !self.globals.is_copy(&field.ty) {
                        diags
                            .error(Code::C_ABI, field.span, "a union field must be Copy (CU1)")
                            .label(field.span, "non-Copy union field");
                    }
                }
            }
            let clean = diags.len() == diags_before
                && self.globals.requests.borrow().len() == reqs_before
                && fields.iter().all(|f| !ty_has_error(&f.ty));
            let mut derives = parse_derives(&entry.decl.derives);
            if entry.decl.is_union && fields.iter().all(|f| self.globals.is_copy(&f.ty)) {
                derives.copy = true;
                derives.clone = true;
            }
            let s = &mut self.globals.structs[id];
            s.fields = fields;
            // A hand-written `clone` is registered with the type's methods, not read from the declaration.
            let clone_method = s.derives.clone_method;
            s.derives = derives;
            s.derives.clone_method = clone_method;
            self.struct_clean[id] = clean;
        }
        while self.first_dirty_enum < self.enum_clean.len() && self.enum_clean[self.first_dirty_enum] {
            self.first_dirty_enum += 1;
        }
        for id in self.first_dirty_enum..self.globals.enums.len() {
            if self.enum_clean[id] {
                continue;
            }
            any_adt_resolved = true;
            let diags_before = diags.len();
            let reqs_before = self.globals.requests.borrow().len();
            let entry = &self.src.enums[id];
            let module = entry.module;
            let mut variants: Vec<tir::VariantDef> = Vec::new();
            for v in &entry.decl.variants {
                if crate::fncx::RESERVED_MEMBERS.contains(&v.name.name.as_str()) {
                    diags.error(
                        Code::RESERVED_MEMBER,
                        v.name.span,
                        format!(
                            "`{}` is reserved for reflection, so `{}.{}` cannot be a variant; give it another name",
                            v.name.name, entry.decl.name.name, v.name.name
                        ),
                    );
                }
                if variants.iter().any(|o| o.name == v.name.name) {
                    diags.error(
                        Code::DUPLICATE_NAME,
                        v.name.span,
                        format!("variant `{}` is defined more than once", v.name.name),
                    );
                }
                let field = |ty: &ast::Type, name: String, span: Span, is_priv: bool, diags: &mut Diagnostics| {
                    let resolved =
                        self.globals.resolve_type_bounded(ty, None, &entry.subst, &entry.bounds, module, diags);
                    // See the struct field case above (SC3).
                    if entry.subst.is_empty() {
                        check_storable(&resolved, ty.span, "an enum variant field", diags);
                    }
                    tir::FieldDef { name, ty: resolved, span, is_priv }
                };
                let (shape, fields) = match &v.kind {
                    ast::VariantKind::Unit => (tir::VariantShape::Unit, Vec::new()),
                    ast::VariantKind::Tuple(tys) => {
                        let fields = tys
                            .iter()
                            .enumerate()
                            .map(|(i, t)| field(t, i.to_string(), t.span, false, diags))
                            .collect();
                        (tir::VariantShape::Tuple, fields)
                    }
                    ast::VariantKind::Struct(fs) => {
                        check_unique_fields(fs.iter().map(|f| &f.name), diags);
                        let fields = fs
                            .iter()
                            .map(|f| field(&f.ty, f.name.name.clone(), f.name.span, f.is_priv, diags))
                            .collect();
                        (tir::VariantShape::Struct, fields)
                    }
                };
                variants.push(tir::VariantDef {
                    default_span: v.default_span,
                    name: v.name.name.clone(),
                    shape,
                    fields,
                });
            }
            let clean = diags.len() == diags_before
                && self.globals.requests.borrow().len() == reqs_before
                && variants.iter().all(|v| v.fields.iter().all(|f| !ty_has_error(&f.ty)));
            let derives = parse_derives(&entry.decl.derives);
            let e = &mut self.globals.enums[id];
            e.variants = variants;
            let clone_method = e.derives.clone_method;
            e.derives = derives;
            e.derives.clone_method = clone_method;
            self.enum_clean[id] = clean;
        }
        for ann in 0..self.globals.annotations.len() {
            if self.globals.annotations[ann].fields_checked {
                continue;
            }
            let value_id = self.globals.annotations[ann].value;
            if !self.struct_clean.get(value_id).copied().unwrap_or(false) {
                continue;
            }
            let ready = self.globals.structs[value_id]
                .fields
                .iter()
                .all(|f| all_enums_clean(&self.globals, &self.enum_clean, &f.ty));
            if !ready {
                continue;
            }
            let mut ok = true;
            if let Some(entry) = &self.src.structs[value_id] {
                for (i, f) in self.globals.structs[value_id].fields.iter().enumerate() {
                    if !self.globals.is_annotation_field_ty(&f.ty) {
                        ok = false;
                        diags.error(
                            Code::INVALID_ANNOTATION_DECL,
                            entry.decl.fields[i].ty.span,
                            format!(
                                "`{}` cannot be an annotation field: use an integer, float, `bool`, `char`, `str`, an enum without payloads, or an array or `Option` of those",
                                f.ty
                            ),
                        );
                    }
                }
            }
            self.globals.annotations[ann].fields_checked = ok;
        }
        if any_adt_resolved || self.struct_cycle_free.iter().any(|c| !*c) || self.enum_cycle_free.iter().any(|c| !*c) {
            check_infinite_size(
                &self.globals,
                &self.src,
                &mut self.struct_cycle_free,
                &mut self.enum_cycle_free,
                diags,
            );
        }
        if !self.all_ifaces_clean {
            let mut all_clean = true;
            for i in 0..self.globals.interfaces.len() {
                if self.iface_clean[i] {
                    continue;
                }
                let diags_before = diags.len();
                let reqs_before = self.globals.requests.borrow().len();
                let module = self.globals.interfaces[i].module;
                let params = self.globals.interfaces[i].params.clone();
                let iface_bounds = self.globals.interfaces[i].bounds.clone();
                let subst: Vec<(String, Ty)> = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
                // An interface's own signatures see `Self` as a parameter bound by the interface, so `Self.Item`
                // resolves through the interface's associated types; the interface's parameters keep their bounds
                // (`spec/associated-types.md`, AT3).
                let self_args: Vec<Ty> = params.iter().map(|p| param_ty(p)).collect();
                let mut bounds: Vec<(String, Vec<Bound>)> = vec![("Self".to_string(), vec![Bound::User(i, self_args)])];
                bounds.extend(params.iter().cloned().zip(iface_bounds));
                let mut any_err = false;
                for k in 0..self.globals.interfaces[i].methods.len() {
                    let decl = &self.tpl.ifaces[i].methods[k].decl;
                    // A method-level type parameter is opaque in the interface's own signature.
                    let mut method_subst = subst.clone();
                    for g in &decl.generics {
                        method_subst.push((g.name.name.clone(), param_ty(&g.name.name)));
                    }
                    let sig = fn_signature(
                        decl,
                        Some(&param_ty("Self")),
                        &method_subst,
                        &bounds,
                        module,
                        &self.globals,
                        false,
                        false,
                        diags,
                    );
                    // A default argument is a call-site convenience of one concrete function; an interface's
                    // signature is shared by every implementation, so it cannot declare one
                    // (spec/arguments.md, AG5).
                    for p in &decl.params {
                        if let Some(default) = &p.default {
                            diags.error(
                                Code::INVALID_DEFAULT,
                                default.span,
                                "an interface method cannot declare a default argument; only a function or method with one implementation can",
                            );
                        }
                    }
                    let mut quiet = Diagnostics::default();
                    let refreshed = crate::declare::method_bounds(decl, &subst, &self.globals, module, &mut quiet);
                    if sig_has_error(&sig) || bounds_have_error(&refreshed) {
                        any_err = true;
                    }
                    self.globals.interfaces[i].methods[k].sig = sig;
                    self.globals.interfaces[i].methods[k].bounds = refreshed;
                }
                let clean =
                    !any_err && diags.len() == diags_before && self.globals.requests.borrow().len() == reqs_before;
                self.iface_clean[i] = clean;
                all_clean &= clean;
            }
            self.all_ifaces_clean = all_clean;
        }
        while self.first_dirty_sig < self.sig_clean.len() && self.sig_clean[self.first_dirty_sig] {
            self.first_dirty_sig += 1;
        }
        for i in self.first_dirty_sig..self.fn_items.len() {
            if self.sig_clean[i] {
                continue;
            }
            let diags_before = diags.len();
            let reqs_before = self.globals.requests.borrow().len();
            let opaque = crate::opaque::impl_return(self.fn_items[i].decl);
            let mut sig = fn_signature(
                self.fn_items[i].decl,
                self.fn_items[i].self_ty.as_ref(),
                &self.fn_items[i].subst,
                &self.fn_items[i].bounds,
                self.fn_items[i].module,
                &self.globals,
                self.fn_items[i].is_exported || self.globals.c_functions.contains(&tir::FuncId(i)),
                opaque.is_some(),
                diags,
            );
            if let Some(ty) = opaque {
                sig.ret = crate::opaque::return_type(
                    &mut self.globals,
                    &mut self.src.structs,
                    i,
                    ty,
                    self.fn_items[i].self_ty.as_ref(),
                    &self.fn_items[i].subst,
                    self.fn_items[i].module,
                    diags,
                );
            }
            // An instance's signature may name a field through a `str` const argument (`T.field<F>`, RFL15).
            if let Some(&call) = self.globals.instance_origins.get(&self.fn_items[i].name) {
                crate::types::move_to_calls(diags, diags_before, call);
                // The template reported what is deprecated in this signature; its instances would say it again,
                // naming their own types.
                let kept: Vec<carrot_diag::Diagnostic> =
                    diags.iter().skip(diags_before).filter(|d| d.code != Code::DEPRECATED).cloned().collect();
                diags.truncate(diags_before);
                for d in kept {
                    diags.push(d);
                }
            }
            if self.globals.from_methods.contains(&tir::FuncId(i))
                && let Some(p) = sig.params.first_mut()
            {
                p.by_ref = false;
                p.own = true;
                p.exclusive = true;
                p.call_form = tir::ArgForm::Value;
                // The parameter takes its value at every edition, so it is already written as edition 2027 writes
                // it: the deprecation that would make it a reference does not apply (BP13).
                if let Some(param) =
                    self.fn_items[i].decl.params.iter().find(|p| !matches!(p.kind, ast::ParamKind::SelfParam))
                {
                    let at = param.span;
                    let kept: Vec<carrot_diag::Diagnostic> = diags
                        .iter()
                        .skip(diags_before)
                        .filter(|d| {
                            !(d.code == Code::DEPRECATED
                                && d.span.file == at.file
                                && d.span.lo >= at.lo
                                && d.span.hi <= at.hi)
                        })
                        .cloned()
                        .collect();
                    diags.truncate(diags_before);
                    for d in kept {
                        diags.push(d);
                    }
                }
            }
            let clean = opaque.is_none()
                && diags.len() == diags_before
                && self.globals.requests.borrow().len() == reqs_before
                && !sig_has_error(&sig);
            self.globals.sigs.set(i, sig);
            self.sig_clean[i] = clean;
        }
        self.resolve_passes += 1;
        if !self.all_consts_clean {
            let mut all_clean = true;
            for i in 0..self.const_decls.len() {
                if self.const_clean[i] {
                    continue;
                }
                let c = &self.const_decls[i];
                let diags_before = diags.len();
                let reqs_before = self.globals.requests.borrow().len();
                let ty = self.globals.resolve_type(&c.decl.ty, None, c.module, diags);
                let clean = diags.len() == diags_before
                    && self.globals.requests.borrow().len() == reqs_before
                    && !ty_has_error(&ty);
                self.const_clean[i] = clean;
                all_clean &= clean;
                self.globals.const_tys[i] = ty;
            }
            self.all_consts_clean = all_clean;
        }
        let const_base = self.const_decls.len();
        while self.first_dirty_default_sig < self.default_sig_clean.len()
            && self.default_sig_clean[self.first_dirty_default_sig]
        {
            self.first_dirty_default_sig += 1;
        }
        for i in self.first_dirty_default_sig..self.fn_items.len() {
            // A clean one is skipped before its item is read: reading an item decodes it from its library.
            if self.default_sig_clean[i] {
                continue;
            }
            let item = &self.fn_items[i];
            let diags_before = diags.len();
            let reqs_before = self.globals.requests.borrow().len();
            let mut sig = std::mem::replace(&mut self.globals.sigs[i], Signature::placeholder());
            crate::fncx::check_default_signatures(
                &self.globals,
                item,
                &mut sig,
                |param_idx, param_name, default| {
                    *self.default_const_ids.entry((i, param_idx)).or_insert_with(|| {
                        let id = tir::ConstId(const_base + self.default_consts.len());
                        self.default_consts.push(crate::session::DefaultConst {
                            func_id: i,
                            param_idx,
                            param_name: param_name.to_string(),
                            default,
                        });
                        id
                    })
                },
                diags,
            );
            let clean = self.sig_clean[i]
                && diags.len() == diags_before
                && self.globals.requests.borrow().len() == reqs_before
                && !sig_has_error(&sig);
            self.globals.sigs[i] = sig;
            self.default_sig_clean[i] = clean;
        }
        if !self.externs_clean {
            let diags_before = diags.len();
            let reqs_before = self.globals.requests.borrow().len();
            let first = self.start.extern_src;
            let externs: Vec<(usize, &ast::FnDecl, usize, String)> = (first..self.extern_srcs.len())
                .map(|i| &self.extern_srcs[i])
                .map(|s| (s.extern_id, s.decl, s.module, self.globals.externs[s.extern_id].symbol.clone()))
                .collect();
            let mut signatures: Vec<(usize, String, Signature)> = Vec::new();
            for (id, decl, module, symbol) in externs {
                let sig = extern_signature(decl, module, &self.globals, diags);
                // One symbol has one declaration; the second must agree with the first about `blocking` too, because
                // it decides how every call in the program is made (`spec/io.md`, IO4).
                if self.globals.externs[id].blocking != decl.is_blocking {
                    diags.error(
                        Code::INVALID_BLOCKING,
                        decl.name.span,
                        format!("the C function `{symbol}` is declared both with and without `blocking`"),
                    );
                }
                // A symbol an earlier round declared has its signature already.
                let declared = || (id < self.start.extern_id).then_some(&self.globals.externs[id].sig);
                let first = signatures.iter().find(|(other, _, _)| *other == id).map(|(_, _, sig)| sig);
                match first.or_else(declared) {
                    Some(first) if !same_signature(first, &sig) => {
                        diags.error(
                            Code::INVALID_EXTERN,
                            decl.name.span,
                            format!("the C function `{symbol}` is declared with a different signature here"),
                        );
                    }
                    Some(_) => {}
                    None => signatures.push((id, symbol, sig)),
                }
            }
            let all_ok = signatures.iter().all(|(_, _, sig)| !sig_has_error(sig));
            for (id, _, sig) in signatures {
                self.globals.externs[id].sig = sig;
            }
            self.externs_clean =
                all_ok && diags.len() == diags_before && self.globals.requests.borrow().len() == reqs_before;
        }
        // Object safety is checked once every interface signature is resolved, so the reasons are final
        // (spec/existentials.md, AN2).
        let any_uses_len = self.globals.any.borrow().uses.len();
        if !(self.all_ifaces_clean && self.any_uses_clean == Some(any_uses_len)) {
            let diags_before = diags.len();
            self.globals.check_any_uses(diags);
            if self.all_ifaces_clean && diags.len() == diags_before {
                self.any_uses_clean = Some(any_uses_len);
            }
        }
        // Duplicate declarations and shadowed extensions need the resolved receiver and every method in place
        // (`spec/extensions.md`, EX4 and EX5).
        let all_ext_clean = self.first_dirty_extension >= self.extension_clean.len();
        let methods_len = self.globals.methods.created;
        if !(all_ext_clean && self.ext_problems_clean == Some(methods_len)) {
            let diags_before = diags.len();
            self.check_extension_problems(diags);
            if all_ext_clean && diags.len() == diags_before {
                self.ext_problems_clean = Some(methods_len);
            }
        }
        if !self.conversions_clean {
            let diags_before = diags.len();
            check_conversion_signatures(&self.globals, diags);
            let convs_resolved = self
                .globals
                .from_impls
                .iter()
                .chain(&self.globals.try_from_impls)
                .all(|c| self.sig_clean.get(c.func.0).copied().unwrap_or(false));
            if convs_resolved && diags.len() == diags_before {
                self.conversions_clean = true;
            }
        }
    }

    /// Re-resolves the associated bindings of a generic impl now that its instance exists, so a binding may name
    /// `Self` (`spec/associated-types.md`, AT2). The names and errors were settled when the impl was registered.
    fn re_resolve_pending_assoc(&mut self, diags: &mut Diagnostics) {
        while self.first_dirty_pending_assoc < self.pending_assoc_clean.len()
            && self.pending_assoc_clean[self.first_dirty_pending_assoc]
        {
            self.first_dirty_pending_assoc += 1;
        }
        for idx in self.first_dirty_pending_assoc..self.pending_assoc.len() {
            if self.pending_assoc_clean[idx] {
                continue;
            }
            let p = &self.pending_assoc[idx];
            let diags_before = diags.len();
            let reqs_before = self.globals.requests.borrow().len();
            let self_ty = match &p.generic {
                Some((template, pattern)) => self.globals.adt_instance_ty(*template, pattern.clone()),
                None => p.self_ty.clone().unwrap_or(Ty::Error),
            };
            let Some(info) = self.globals.impls.get(p.index) else { continue };
            let mut resolved: Vec<(String, Ty)> = Vec::new();
            for (name, _) in &info.assoc {
                let ty = match p.decl.assoc.iter().find(|b| &b.name.name == name) {
                    Some(b) => {
                        self.globals.resolve_type_bounded(&b.ty, Some(&self_ty), &p.subst, &p.bounds, p.module, diags)
                    }
                    None => Ty::Error,
                };
                resolved.push((name.clone(), ty));
            }
            let iface_args = p.iface.map(|(i, seg)| {
                let mut quiet = Diagnostics::default();
                self.resolve_iface_args(i, seg, &p.subst, &p.bounds, p.module, p.decl.span, &mut quiet)
            });
            let clean = diags.len() == diags_before
                && self.globals.requests.borrow().len() == reqs_before
                && !ty_has_error(&self_ty)
                && resolved.iter().all(|(_, t)| !ty_has_error(t))
                && iface_args.as_ref().is_none_or(|args| args.iter().all(|t| !ty_has_error(t)));
            if let Some(info) = self.globals.impls.get_mut(p.index) {
                info.assoc = resolved;
                if let Some(args) = &iface_args {
                    info.iface_args = args.clone();
                }
            }
            if let (Some(args), Some(t)) = (iface_args, p.template) {
                self.tpl.impls[t].iface_args = args;
            }
            self.pending_assoc_clean[idx] = clean;
        }
    }
}

pub(crate) fn resolve_alias(
    i: usize,
    decls: &tir::LazyVec<'_, NamedSrc<'_, ast::TypeAliasDecl>>,
    globals: &mut Globals,
    state: &mut [u8],
    diags: &mut Diagnostics,
) {
    let module = decls[i].module;
    let decl = decls[i].decl;
    match state[i] {
        2 => return,
        1 => {
            diags.error(
                Code::CYCLIC_DECLARATION,
                decl.name.span,
                format!("type alias `{}` refers to itself", decl.name.name),
            );
            state[i] = 3;
            return;
        }
        3 => return,
        _ => {}
    }
    state[i] = 1;
    // Resolve the aliases this alias names first, including the ones reached through a module path: aliases are
    // values of their own and would otherwise be read before they are resolved (in module order).
    let mut refs = Vec::new();
    alias_refs(&decl.ty, module, globals, 0, &mut refs);
    for j in refs {
        resolve_alias(j, decls, globals, state, diags);
    }
    if state[i] == 1 {
        globals.aliases[i] = globals.resolve_type(&decl.ty, None, module, diags);
    }
    state[i] = 2;
}

/// The type aliases a written type mentions, whether by a plain name or through a module path. A generic alias is
/// expanded where it is used, so the aliases its definition mentions count too (`depth` stops an alias that names
/// itself; the expansion reports that).
fn alias_refs(ty: &ast::Type, module: usize, globals: &Globals, depth: usize, out: &mut Vec<usize>) {
    match &ty.kind {
        ast::TypeKind::Path(segments) if segments.len() == 1 => {
            let seg = &segments[0];
            match globals.type_name(module, &seg.name.name) {
                Some(TypeName::Alias(j)) => out.push(j),
                Some(TypeName::GenericAlias(g)) if depth < 8 => {
                    let alias = &globals.generic_aliases[g];
                    alias_refs(&alias.decl.ty, alias.module, globals, depth + 1, out);
                }
                _ => {}
            }
            for arg in &seg.args {
                alias_refs(arg, module, globals, depth, out);
            }
        }
        ast::TypeKind::Path(segments) => {
            let names: Vec<String> = segments[..segments.len() - 1].iter().map(|s| s.name.name.clone()).collect();
            if let Some(target) = globals.resolve_module_path(module, &names) {
                let last = segments.last().expect("the path has a last segment");
                match globals.exported_type(target, &last.name.name) {
                    Some(TypeName::Alias(j)) => out.push(j),
                    Some(TypeName::GenericAlias(g)) if depth < 8 => {
                        let alias = &globals.generic_aliases[g];
                        alias_refs(&alias.decl.ty, alias.module, globals, depth + 1, out);
                    }
                    _ => {}
                }
                for arg in &last.args {
                    alias_refs(arg, module, globals, depth, out);
                }
            }
        }
        ast::TypeKind::Tuple(elems) => elems.iter().for_each(|e| alias_refs(e, module, globals, depth, out)),
        ast::TypeKind::Fn { params, ret, .. } => {
            params.iter().for_each(|e| alias_refs(e, module, globals, depth, out));
            if let Some(ret) = ret {
                alias_refs(ret, module, globals, depth, out);
            }
        }
        ast::TypeKind::Array(e, _) | ast::TypeKind::Slice(e) | ast::TypeKind::Ref { ty: e, .. } => {
            alias_refs(e, module, globals, depth, out)
        }
        // `any I` and a parameter `impl I` name an interface, not a type alias, but their arguments may name one.
        ast::TypeKind::Any(e) | ast::TypeKind::Impl(e) => alias_refs(e, module, globals, depth, out),
        ast::TypeKind::Projection(p) => {
            alias_refs(&p.self_ty, module, globals, depth, out);
            if let Some(iface) = &p.iface {
                alias_refs(iface, module, globals, depth, out);
            }
        }
        ast::TypeKind::SelfType
        | ast::TypeKind::Unit
        | ast::TypeKind::Never
        | ast::TypeKind::Infer
        | ast::TypeKind::Const(_) => {}
    }
}

pub(crate) fn check_unique_fields<'a>(names: impl Iterator<Item = &'a ast::Ident>, diags: &mut Diagnostics) {
    let mut seen: Vec<&str> = Vec::new();
    for n in names {
        if seen.contains(&n.name.as_str()) {
            diags.error(Code::DUPLICATE_NAME, n.span, format!("field `{}` is declared more than once", n.name));
        }
        seen.push(&n.name);
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn fn_signature(
    f: &ast::FnDecl,
    self_ty: Option<&Ty>,
    subst: &[(String, Ty)],
    bounds: &[(String, Vec<Bound>)],
    module: usize,
    globals: &Globals,
    is_exported: bool,
    // The return type is `impl Interface`, which the caller fills in (`crate::opaque`).
    opaque_ret: bool,
    diags: &mut Diagnostics,
) -> Signature {
    // An exported function is checked against the C ABI by `check_export_signatures`, which rejects `...`.
    if f.is_vararg && !is_exported {
        diags.error(Code::SYNTAX, f.name.span, "variadic parameters are only allowed in `extern` declarations");
    }
    let mut params = Vec::new();
    let mut has_self = false;
    // A generated function is written in the pre-2027 forms whatever the package's edition (BP12), and what is wrong
    // with it is not the program's to fix, so it is read as edition 2026 and never deprecated.
    let generated = f.is_generated();
    let edition = globals.edition_of(module);
    let rep = Reporting { edition: if generated { edition.min(crate::Edition::E2026) } else { edition }, generated };
    for (i, p) in f.params.iter().enumerate() {
        match &p.kind {
            ast::ParamKind::SelfParam => {
                let Some(st) = self_ty.filter(|_| i == 0) else {
                    diags.error(Code::SYNTAX, p.span, "`self` can only be the first parameter of a method");
                    continue;
                };
                has_self = true;
                // A method's own type parameters do not make `Self` generic: only the impl's do (BP14).
                let impl_generic = subst.iter().any(|(name, _)| !f.generics.iter().any(|g| g.name.name == *name));
                let by_value_copy =
                    is_view(st) || (!impl_generic && globals.is_copy(st) && !matches!(st, Ty::Param(_)));
                params.push(receiver_sig(p, st, by_value_copy, rep, diags));
            }
            ast::ParamKind::Named { name, ty } => {
                params.push(named_param_sig(
                    p,
                    name,
                    ty,
                    self_ty,
                    subst,
                    bounds,
                    module,
                    rep,
                    is_exported,
                    globals,
                    diags,
                ));
            }
        }
    }
    let ret = match f.ret.as_ref() {
        Some(_) if opaque_ret => Ty::Unit,
        Some(t) => globals.resolve_type_bounded(t, self_ty, subst, bounds, module, diags),
        None => Ty::Unit,
    };
    let mut sig = Signature::new(params, ret, has_self);
    // `next` and `next_back` of an `unsafe` impl of `Iterator` or `DoubleEndedIterator` promise distinct items
    // (`spec/memory-rules.md`, RT6).
    sig.distinct_items = globals.distinct_item_fns.contains(&(f.name.span.file, f.name.span.lo));
    if f.annotations.iter().any(|a| a.name.name == "track_caller") {
        sig.params.push(ParamSig::plain(Ty::Str));
        sig.track_caller = true;
    }
    sig
}

/// What a call of the signature of one function reports about its parameters: whether the function is one the
/// compiler wrote (its deprecations are not the program's to fix), and the edition's name for the report.
#[derive(Clone, Copy)]
struct Reporting {
    edition: crate::Edition,
    /// A function generated from a declaration (`derives (Debug)` gives every token one span): what is wrong with it is
    /// reported where it is declared, and a fix could not name its text.
    generated: bool,
}

impl Reporting {
    /// Whether the edition deprecates the pre-2027 parameter forms with a fix (`spec/reference-parameters.md`, BP12).
    fn deprecates(self) -> bool {
        self.edition == crate::Edition::E2026 && !self.generated
    }
}

/// The note every deprecation of the parameter conventions carries.
const MIGRATE_NOTE: &str = "`carrot fix --migrate` applies the fix and moves the package to the next edition";

/// The internal signature of a receiver (`spec/reference-parameters.md`, BP14). Before edition 2027 `self` is
/// read-only, `mut self` exclusive, and `own self` owned (CV4); from edition 2027 on `self` owns the receiver unless
/// the type is `Copy`, `&self` borrows it, and `&mut self` borrows it exclusively (BP4). A form the edition does not
/// have is reported and still gets the meaning it names, so the rest of the function is checked. Edition 2026
/// deprecates the forms 2027 changes, with the fix that writes the 2027 spelling (BP12, BP13).
fn receiver_sig(p: &ast::Param, st: &Ty, by_value_copy: bool, rep: Reporting, diags: &mut Diagnostics) -> ParamSig {
    use ast::Convention as C;
    use tir::ParamSurface as S;
    let modern = rep.edition >= crate::Edition::E2027;
    let self_lo = p.span.hi - 4;
    let file = p.span.file;
    match p.convention {
        C::Ref | C::RefMut if !modern => {
            let text = if p.convention == C::Ref { "&self" } else { "&mut self" };
            diags
                .error(
                    Code::SYNTAX,
                    p.span,
                    format!("`{text}` needs edition 2027 (`spec/reference-parameters.md`, BP4)"),
                )
                .label(p.span, "this receiver is spelled with the edition 2027 syntax")
                .help(
                    "before edition 2027 a receiver is `self` (read-only), `mut self` (exclusive), or `own self` (moved)",
                );
        }
        C::Mut if modern => {
            diags
                .error(
                    Code::SYNTAX,
                    p.span,
                    "edition 2027 removed the `mut self` receiver: write `&mut self` (`spec/reference-parameters.md`, BP4)",
                )
                .label(p.span, "a `mut` receiver is not accepted here")
                .suggest_safe(p.convention_span, "borrow the receiver exclusively with `&mut self`", "&mut");
        }
        C::Own if modern => {
            diags
                .error(
                    Code::UNKNOWN_NAME,
                    p.span,
                    "edition 2027 removed `own`: a `self` receiver owns its argument (`spec/reference-parameters.md`, BP1)",
                )
                .label(p.span, "`own` is not accepted here")
                .suggest_safe(Span::new(file, p.convention_span.lo, self_lo), "delete `own`", "");
        }
        C::Read if rep.deprecates() && !by_value_copy => {
            diags
                .warning(
                    Code::DEPRECATED,
                    p.span,
                    "a bare `self` borrows its receiver, but edition 2027 makes it move the receiver: write `&self`",
                )
                .label(p.span, "borrows the receiver here")
                .suggest_safe(Span::new(file, p.span.lo, p.span.lo), "borrow the receiver with `&self`", "&")
                .note_without_span(MIGRATE_NOTE);
        }
        C::Mut if rep.deprecates() => {
            diags
                .warning(
                    Code::DEPRECATED,
                    p.span,
                    "`mut self` is deprecated and edition 2027 removes it: write `&mut self`",
                )
                .label(p.span, "a `mut` receiver")
                .suggest_safe(p.convention_span, "borrow the receiver exclusively with `&mut self`", "&mut")
                .note_without_span(MIGRATE_NOTE);
        }
        C::Own if rep.deprecates() => {
            diags
                .warning(
                    Code::DEPRECATED,
                    p.span,
                    "`own` is deprecated and edition 2027 removes it: a bare `self` moves its receiver",
                )
                .label(p.span, "an `own` receiver")
                .suggest_safe(Span::new(file, p.convention_span.lo, self_lo), "delete `own`", "")
                .note_without_span(MIGRATE_NOTE);
        }
        _ => {}
    }
    let mut sig = ParamSig {
        ty: st.clone(),
        by_ref: true,
        mut_param: false,
        own: false,
        exclusive: false,
        name: None,
        default: None,
        written: S::Legacy,
        call_form: tir::ArgForm::Ref,
    };
    // A receiver of a `Copy` type or a view is read in either edition, so a bare `self` is no borrow at a call.
    if by_value_copy {
        sig.call_form = tir::ArgForm::Value;
    }
    match p.convention {
        C::Read if modern => {
            sig.written = S::Value;
            if !by_value_copy {
                sig.by_ref = false;
                sig.own = true;
                sig.exclusive = true;
                sig.call_form = tir::ArgForm::Value;
            }
        }
        C::Read => {}
        C::Mut => {
            sig.exclusive = true;
            sig.call_form = tir::ArgForm::RefMut;
        }
        C::Own => {
            sig.by_ref = false;
            sig.own = true;
            sig.exclusive = true;
            sig.call_form = tir::ArgForm::Value;
        }
        C::Ref => {
            sig.written = if modern { S::Ref } else { S::Legacy };
            sig.call_form = tir::ArgForm::Ref;
        }
        C::RefMut => {
            sig.exclusive = true;
            sig.written = if modern { S::RefMut } else { S::Legacy };
            sig.call_form = tir::ArgForm::RefMut;
        }
    }
    sig
}

/// Whether a written type names a type parameter in scope or `Self` of a generic impl, or is a projection. Such a
/// parameter is owned even where the type it stands for is `Copy` (BP14), so one signature serves every instance.
fn mentions_type_param(ty: &ast::Type, subst: &[(String, Ty)]) -> bool {
    match &ty.kind {
        ast::TypeKind::Path(segments) => segments.iter().any(|seg| {
            subst.iter().any(|(name, _)| *name == seg.name.name)
                || seg.args.iter().any(|a| mentions_type_param(a, subst))
        }),
        ast::TypeKind::SelfType => !subst.is_empty(),
        ast::TypeKind::Projection(_) | ast::TypeKind::Any(_) | ast::TypeKind::Impl(_) => true,
        ast::TypeKind::Tuple(elems) => elems.iter().any(|e| mentions_type_param(e, subst)),
        ast::TypeKind::Fn { .. } => false,
        ast::TypeKind::Array(e, _) | ast::TypeKind::Slice(e) | ast::TypeKind::Ref { ty: e, .. } => {
            mentions_type_param(e, subst)
        }
        ast::TypeKind::Unit | ast::TypeKind::Never | ast::TypeKind::Infer | ast::TypeKind::Const(_) => false,
    }
}

/// Whether a type is a view: `str`, a slice, or a reference. A view is read where it is written (BP6, BP13), whatever
/// edition writes it. An aggregate that holds a view is not one: it may own a closure or a list, so it is owned or
/// borrowed like any other value.
fn is_view(ty: &Ty) -> bool {
    matches!(ty, Ty::Str | Ty::Slice(_) | Ty::Ref { .. })
}

/// Whether a parameter written `x: T` (edition 2027) is read-only internally: `T` is `Copy` and neither a type
/// parameter nor a projection (BP14).
pub(crate) fn copies_by_value(globals: &Globals, resolved: &Ty, written: &ast::Type, subst: &[(String, Ty)]) -> bool {
    !matches!(resolved, Ty::Param(_) | Ty::Projection { .. } | Ty::Error)
        && (!mentions_type_param(written, subst) || is_pointer_written_out(resolved, written, subst))
        && globals.is_copy(resolved)
}

/// Whether the written type is a raw pointer spelled out (`CPtr<Option<T>>`, not a `T` that stands for one): a pointer
/// is `Copy` whatever it points to, so a parameter of that type is read-only in every instance and edition 2026's
/// `p: CPtr<T>` stays `p: CPtr<T>` (BP13), not `&CPtr<T>`, which would be the address of the pointer.
fn is_pointer_written_out(resolved: &Ty, written: &ast::Type, subst: &[(String, Ty)]) -> bool {
    matches!(resolved, Ty::CPtr(_))
        && matches!(&written.kind, ast::TypeKind::Path(segments)
            if segments.first().is_some_and(|seg| !subst.iter().any(|(name, _)| *name == seg.name.name)))
}

/// The internal signature of a named parameter (`spec/reference-parameters.md`, BP14). Before edition 2027 the
/// convention decides (CV1-CV3); from edition 2027 on the written type does: `x: &T` and `x: &mut T` borrow, and
/// `x: T` owns the argument, or reads a copy of it when `T` is `Copy`. Edition 2027 has no `mut` or `own`
/// parameter: each is reported with the rewrite, and still gets the meaning it names. Edition 2026 deprecates the
/// forms 2027 changes, with the fix that writes the 2027 spelling (BP12, BP13).
#[allow(clippy::too_many_arguments)]
fn named_param_sig(
    p: &ast::Param,
    name: &ast::Ident,
    written: &ast::Type,
    self_ty: Option<&Ty>,
    subst: &[(String, Ty)],
    bounds: &[(String, Vec<Bound>)],
    module: usize,
    rep: Reporting,
    is_exported: bool,
    globals: &Globals,
    diags: &mut Diagnostics,
) -> ParamSig {
    use ast::Convention as C;
    use tir::ParamSurface as S;
    let modern = rep.edition >= crate::Edition::E2027;
    let name_lo = name.span.lo;
    let name = Some(name.name.clone());
    let file = p.span.file;
    // `mut x: T` is `x: &mut T` in edition 2027: the `mut` goes and the type gains `&mut`.
    let mut_fix = || {
        vec![
            carrot_diag::Edit { span: Span::new(file, p.convention_span.lo, name_lo), replacement: String::new() },
            carrot_diag::Edit {
                span: Span::new(file, written.span.lo, written.span.lo),
                replacement: "&mut ".to_string(),
            },
        ]
    };
    let delete_convention = Span::new(file, p.convention_span.lo, name_lo);
    if modern {
        let reference = match (&p.convention, &written.kind) {
            (C::Read, ast::TypeKind::Ref { mutable, ty }) => Some((*mutable, &**ty)),
            _ => None,
        };
        let value_ty = reference.map_or(written, |(_, inner)| inner);
        let ty = globals.resolve_type_bounded(value_ty, self_ty, subst, bounds, module, diags);
        let mut sig = ParamSig {
            ty,
            by_ref: true,
            mut_param: false,
            own: false,
            exclusive: false,
            name,
            default: None,
            written: S::Value,
            call_form: tir::ArgForm::Value,
        };
        match p.convention {
            C::Mut => {
                diags
                    .error(
                        Code::SYNTAX,
                        p.span,
                        "edition 2027 removed the `mut` parameter: write the borrow in the type, `&mut T` (`spec/reference-parameters.md`, BP1)",
                    )
                    .label(p.span, "a `mut` parameter is not accepted here")
                    .suggest_edits(
                        "borrow the argument exclusively with `&mut`",
                        mut_fix(),
                        carrot_diag::Applicability::MachineApplicable,
                    );
                sig.mut_param = true;
                sig.exclusive = true;
                sig.written = S::RefMut;
                sig.call_form = tir::ArgForm::RefMut;
            }
            C::Own => {
                diags
                    .error(
                        Code::UNKNOWN_NAME,
                        p.span,
                        "edition 2027 removed `own`: a parameter owns its argument (`spec/reference-parameters.md`, BP1)",
                    )
                    .label(p.span, "`own` is not accepted here")
                    .suggest_safe(delete_convention, "delete `own`", "");
                sig.by_ref = false;
                sig.own = true;
                sig.exclusive = true;
            }
            C::Ref | C::RefMut => {}
            C::Read => match reference {
                Some((true, _)) => {
                    sig.mut_param = true;
                    sig.exclusive = true;
                    sig.written = S::RefMut;
                    sig.call_form = tir::ArgForm::RefMut;
                }
                Some((false, _)) => {
                    sig.written = S::Ref;
                    sig.call_form = tir::ArgForm::Ref;
                }
                None => {
                    // An exported function takes its arguments by value, as C does, so its parameters own them.
                    if is_exported || !copies_by_value(globals, &sig.ty, written, subst) {
                        sig.by_ref = false;
                        sig.own = true;
                        sig.exclusive = true;
                    }
                }
            },
        }
        return sig;
    }
    let ty = globals.resolve_type_bounded(written, self_ty, subst, bounds, module, diags);
    // A read-only parameter of a type that is `Copy` or a view reads the same in edition 2027; any other borrows,
    // which edition 2027 writes `&T` (BP13).
    let plain = ty == Ty::Error || is_view(&ty) || copies_by_value(globals, &ty, written, subst);
    let mut sig = ParamSig {
        ty,
        by_ref: true,
        mut_param: false,
        own: false,
        exclusive: false,
        name,
        default: None,
        written: S::Legacy,
        call_form: if plain { tir::ArgForm::Value } else { tir::ArgForm::Ref },
    };
    match p.convention {
        // A read-only parameter borrows the caller's place, so a view derived from it can be returned (RT1).
        C::Read | C::Ref | C::RefMut => {
            if p.convention == C::Read && !plain && rep.deprecates() {
                diags
                    .warning(
                        Code::DEPRECATED,
                        p.span,
                        format!(
                            "a bare `{}: {}` borrows its argument, but edition 2027 makes it own it: write `&{}`",
                            sig.name.as_deref().unwrap_or("x"),
                            sig.ty,
                            sig.ty
                        ),
                    )
                    .label(written.span, "borrows the argument here")
                    .suggest_safe(
                        Span::new(file, written.span.lo, written.span.lo),
                        "borrow the argument with `&`",
                        "&",
                    )
                    .note_without_span(MIGRATE_NOTE);
            }
        }
        // The callee sees the caller's place, so it is passed by address and the call site marks it `mut` (CV2).
        C::Mut => {
            if rep.deprecates() {
                diags
                    .warning(
                        Code::DEPRECATED,
                        p.span,
                        "a `mut` parameter is deprecated and edition 2027 removes it: write the borrow in the type, `&mut T`",
                    )
                    .label(p.span, "a `mut` parameter")
                    .suggest_edits(
                        "borrow the argument exclusively with `&mut`",
                        mut_fix(),
                        carrot_diag::Applicability::MachineApplicable,
                    )
                    .note_without_span(MIGRATE_NOTE);
            }
            sig.mut_param = true;
            sig.exclusive = true;
            sig.call_form = tir::ArgForm::RefMut;
        }
        C::Own => {
            if rep.deprecates() {
                diags
                    .warning(
                        Code::DEPRECATED,
                        p.span,
                        "`own` is deprecated and edition 2027 removes it: a bare parameter owns its argument",
                    )
                    .label(p.span, "an `own` parameter")
                    .suggest_safe(delete_convention, "delete `own`", "")
                    .note_without_span(MIGRATE_NOTE);
            }
            sig.by_ref = false;
            sig.own = true;
            sig.exclusive = true;
            sig.call_form = tir::ArgForm::Value;
        }
    }
    sig
}

/// The signature of an `extern "C"` function: every parameter is passed by value, and only C-compatible types may
/// cross the boundary.
fn extern_signature(f: &ast::FnDecl, module: usize, globals: &Globals, diags: &mut Diagnostics) -> Signature {
    if f.is_blocking && f.is_vararg {
        diags.error(
            Code::INVALID_BLOCKING,
            f.name.span,
            "a `blocking` extern cannot be variadic; the thunk of a blocking call marshals a fixed parameter list",
        );
    }
    let mut params = Vec::new();
    for p in &f.params {
        if matches!(p.kind, ast::ParamKind::SelfParam) {
            diags.error(Code::C_ABI, p.span, "an `extern` function cannot take `self`");
            continue;
        }
        if p.convention != ast::Convention::Read {
            diags.error(
                Code::C_ABI,
                p.span,
                "an `extern` function parameter is always passed by value; `mut` and `own` do not apply",
            );
        }
        let ast::ParamKind::Named { ty, .. } = &p.kind else { continue };
        if let Some(default) = &p.default {
            diags.error(
                Code::INVALID_DEFAULT,
                default.span,
                "an `extern` declaration takes no default arguments; the C function always receives every parameter",
            );
        }
        let resolved = globals.resolve_type_in(ty, None, &[], module, diags);
        if resolved != Ty::Error && !globals.is_c_abi_value(&resolved) {
            diags
                .error(Code::C_ABI, ty.span, c_abi_rejection(&resolved, "passed to a C function"))
                .label(ty.span, "not a C-compatible parameter");
        }
        // The parameter stays in the signature so that calls are still checked for arity, even though this
        // declaration already failed.
        params.push(ParamSig {
            ty: resolved,
            by_ref: false,
            mut_param: false,
            own: false,
            exclusive: false,
            name: None,
            default: None,
            written: tir::ParamSurface::Legacy,
            call_form: tir::ArgForm::Value,
        });
    }
    let ret = f.ret.as_ref().map(|t| globals.resolve_type_in(t, None, &[], module, diags)).unwrap_or(Ty::Unit);
    if ret != Ty::Unit && ret != Ty::Error && !globals.is_c_abi_value(&ret) {
        diags
            .error(Code::C_ABI, f.name.span, c_abi_rejection(&ret, "returned by a C function"))
            .label(f.name.span, "not a C-compatible result");
    }
    Signature::new(params, ret, false)
}

/// Whether a type has the same representation in Carrot and in C: integers, floats, and raw pointers. A Carrot
/// `bool` is a one-bit value, while C `_Bool` is a one-byte integer, so it is passed as `u8` instead.
/// `Globals::is_c_abi_value` additionally validates by-value records (CA1). A 128-bit integer does not cross: C
/// has no 128-bit integer type that every platform declares (`spec/int128.md`, I128-9).
pub(crate) fn is_c_abi_value(ty: &Ty) -> bool {
    match ty {
        Ty::Int(i) => i.bits() <= 64,
        _ => matches!(ty, Ty::Float(_) | Ty::CPtr(_) | Ty::Unit | Ty::Never | Ty::Error),
    }
}

impl Globals {
    pub(crate) fn is_c_abi_field(&self, ty: &Ty) -> bool {
        fn field(g: &Globals, ty: &Ty, seen: &mut Vec<usize>) -> bool {
            match ty {
                Ty::Struct(a) => {
                    if seen.contains(&a.id) {
                        return false;
                    }
                    let record = &g.structs[a.id];
                    if !record.repr_c || record.drop_method.is_some() {
                        return false;
                    }
                    seen.push(a.id);
                    let ok = record.fields.iter().all(|f| field(g, &f.ty, seen));
                    seen.pop();
                    ok
                }
                Ty::Array(t, _) => field(g, t, seen),
                Ty::Bool | Ty::Char => true,
                _ => is_c_abi_value(ty),
            }
        }
        field(self, ty, &mut Vec::new())
    }
    pub(crate) fn is_c_abi_value(&self, ty: &Ty) -> bool {
        if matches!(ty, Ty::Struct(_)) { self.is_c_abi_field(ty) } else { is_c_abi_value(ty) }
    }
}

/// The E0162 text for a type that cannot cross the C ABI.
pub(crate) fn c_abi_rejection(ty: &Ty, direction: &str) -> String {
    match ty {
        Ty::Bool => {
            format!("`bool` cannot be {direction}; C `_Bool` is a one-byte integer, so declare it `u8` (0 or 1)")
        }
        Ty::Int(_) => format!(
            "`{ty}` cannot be {direction}; C has no 128-bit integer type that every platform declares, so pass it through `CPtr<{ty}>`"
        ),
        Ty::Struct(_) | Ty::Enum(_) | Ty::Tuple(_) | Ty::Array(..) => {
            format!(
                "`{ty}` cannot be {direction} by value; use a `repr(C)` record with C-compatible fields and no Drop (CA1), or pass `CPtr<{ty}>`"
            )
        }
        _ => format!("`{ty}` cannot be {direction}; only integers, floats, and `CPtr` can"),
    }
}

/// Whether two `extern` declarations describe the same C function.
/// The signatures of the conversion blocks (`spec/stdlib.md`, "Conversions"). A `From` block's `from` takes one
/// parameter of the source type and returns the target; a `TryFrom` block's `try_from` returns `Result<target, E>`.
/// The callers (`?`, `Type.from`, `Type.try_from`) rely on this shape, so a block that differs is reported here.
fn check_conversion_signatures(globals: &Globals, diags: &mut Diagnostics) {
    for (conversions, method) in [(&globals.from_impls, "from"), (&globals.try_from_impls, "try_from")] {
        let iface = if method == "from" { "From" } else { "TryFrom" };
        for conv in conversions {
            let sig = &globals.sigs[conv.func.0];
            if sig.has_self || sig.params.len() != 1 {
                diags.error(
                    Code::ARG_COUNT,
                    conv.span,
                    format!(
                        "`{method}` in a `{iface}` block takes exactly one argument, of the source type `{}`",
                        conv.source
                    ),
                );
                continue;
            }
            let param = &sig.params[0].ty;
            if *param != conv.source && *param != Ty::Error {
                diags.error(
                    Code::TYPE_MISMATCH,
                    conv.span,
                    format!("`{method}` takes `{param}`, but this block converts from `{}`", conv.source),
                );
                continue;
            }
            let returns_target = match method {
                "from" => sig.ret == conv.target,
                _ => globals.result_parts(&sig.ret).is_some_and(|(ok, _)| ok == conv.target),
            };
            if !returns_target && sig.ret != Ty::Error {
                let expected =
                    if method == "from" { conv.target.to_string() } else { format!("Result<{}, _>", conv.target) };
                diags.error(
                    Code::TYPE_MISMATCH,
                    conv.span,
                    format!("`{method}` in a `{iface}` block returns `{expected}`, not `{}`", sig.ret),
                );
            }
        }
    }
}

fn same_signature(a: &Signature, b: &Signature) -> bool {
    a.ret == b.ret && a.params.len() == b.params.len() && a.params.iter().zip(&b.params).all(|(x, y)| x.ty == y.ty)
}

pub(crate) fn sig_has_error(sig: &Signature) -> bool {
    ty_has_error(&sig.ret) || sig.params.iter().any(|p| ty_has_error(&p.ty))
}

pub(crate) fn bounds_have_error(bounds: &[Vec<Bound>]) -> bool {
    bounds.iter().any(|bs| {
        bs.iter().any(|b| match b {
            Bound::User(_, args) => args.iter().any(ty_has_error),
            Bound::From(t) | Bound::TryFrom(t) | Bound::ConstOf(t) => ty_has_error(t),
            Bound::Projected(t, inner) => ty_has_error(t) || bounds_have_error(&[vec![(**inner).clone()]]),
            _ => false,
        })
    })
}

fn all_enums_clean(globals: &Globals, enum_clean: &[bool], ty: &Ty) -> bool {
    match ty {
        Ty::Enum(a) => {
            enum_clean.get(a.id).copied().unwrap_or(false)
                && globals.option_payload(ty).is_none_or(|inner| all_enums_clean(globals, enum_clean, &inner))
        }
        Ty::Array(elem, _) => all_enums_clean(globals, enum_clean, elem),
        _ => true,
    }
}

pub(crate) fn ty_has_error(ty: &Ty) -> bool {
    match ty {
        Ty::Error => true,
        Ty::Ref { inner, .. } | Ty::Slice(inner) | Ty::Array(inner, _) | Ty::CPtr(inner) => ty_has_error(inner),
        Ty::Heap(inner, alloc) => ty_has_error(inner) || alloc.allocator_ty().is_some_and(ty_has_error),
        Ty::Tuple(ts) => ts.iter().any(ty_has_error),
        Ty::Fn { sig, .. } => ty_has_error(&sig.ret) || sig.params.iter().any(ty_has_error),
        Ty::Any(a) => a.args.iter().any(ty_has_error),
        Ty::Projection { self_ty, args, .. } => ty_has_error(self_ty) || args.iter().any(ty_has_error),
        Ty::TryFromError { self_ty: a, source: b } | Ty::FieldOf { base: a, name: b } => {
            ty_has_error(a) || ty_has_error(b)
        }
        _ => false,
    }
}

#[cfg(test)]
mod c_abi_tests {
    use super::*;

    #[test]
    fn record_abi_checks_fields_recursively_and_rejects_drop() {
        let mut g = Globals::default();
        let span = Span::new(carrot_diag::FileId(0), 0, 0);
        let ty = Ty::Struct(tir::AdtRef { id: 0, name: "Record".into(), second_class: false });
        g.structs.push(tir::StructDef {
            name: "Record".into(),
            repr_c: true,
            is_union: false,
            packed: None,
            fields: vec![tir::FieldDef {
                name: "values".into(),
                ty: Ty::Array(Box::new(Ty::Int(tir::IntTy::I32)), 3),
                span,
                is_priv: false,
            }],
            derives: Default::default(),
            drop_method: None,
            lang: None,
        });
        assert!(g.is_c_abi_value(&ty));
        g.structs[0].fields[0].ty = Ty::String;
        assert!(!g.is_c_abi_value(&ty));
        g.structs[0].fields[0].ty = Ty::CPtr(Box::new(Ty::Unit));
        assert!(g.is_c_abi_value(&ty));
        g.structs[0].drop_method = Some(tir::FuncId(0));
        assert!(!g.is_c_abi_value(&ty));
        g.structs[0].drop_method = None;
        g.structs[0].repr_c = false;
        assert!(!g.is_c_abi_value(&ty));
    }
}
