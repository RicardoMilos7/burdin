//! Impl blocks: `Type { ... }`, `Type: Drop { ... }`, and `Type: Interface { ... }`.

use crate::builtins::builtin_type;
use crate::generics::{BUILTIN_INTERFACES, Bound, Head, ImplInfo, param_ty, projection_owner};
use crate::globals::{FromImpl, Globals, TypeName, adt_key};
use crate::methods::{Func, MethodInfo};
use crate::session::{FnItem, ImplTemplate, Sema};
use carrot_diag::{Code, Diagnostics, Span};
use carrot_syntax::ast;
use carrot_tir::{FuncId, Ty};

impl<'t> Sema<'t> {
    /// Registers the impl blocks of every module. This runs after imports, because the type and the interface it
    /// names may be imported.
    pub(crate) fn register_impls(&mut self, diags: &mut Diagnostics) {
        // An impl whose pattern nests a generic type (`Holder<List<T>>`) needs that type's instance, which can be
        // allocated only once the other impls exist. Such an impl is registered again after them.
        let mut deferred: Vec<(&'t ast::ImplBlock, usize)> = Vec::new();
        for module in self.start.module..self.module_asts.len() {
            let ast = self.module_asts[module];
            for item in &ast.items {
                if let ast::Item::Impl(imp) = item {
                    self.impl_needs_instance = false;
                    let mut attempt = Diagnostics::default();
                    self.register_impl(imp, module, &mut attempt);
                    if self.impl_needs_instance {
                        deferred.push((imp, module));
                    } else {
                        diags.absorb(attempt);
                    }
                }
            }
        }
        self.impl_needs_instance = false;
        let first = self.start.generic_impl;
        self.add_impls_to_library_instances(first, diags);
        if deferred.is_empty() {
            return;
        }
        let first = self.tpl.impls.len();
        // The first attempt only queued the instances it needed; allocate them, then register the impls for real.
        let file = self.entry_file();
        self.drain(file, diags);
        for (imp, module) in deferred {
            self.register_impl(imp, module, diags);
        }
        self.add_impls_to_library_instances(first, diags);
    }

    /// Registers an impl block. Methods of an impl on a generic type are registered when each instance of the
    /// type is allocated.
    pub(crate) fn register_impl(&mut self, imp: &'t ast::ImplBlock, module: usize, diags: &mut Diagnostics) {
        for method in &imp.methods {
            crate::declare::check_duplicate_generics(&method.generics, diags);
        }
        let Some((kind, iface_seg)) = self.impl_kind(imp, module, diags) else { return };
        // `Send` and `Sync` are promises the compiler cannot check, so their impl blocks are `unsafe` (`spec/shared.md`,
        // SH5). An `unsafe` impl of `Iterator` or `DoubleEndedIterator` promises that its `next` and `next_back` never
        // yield one element twice (`spec/memory-rules.md`, RT6). Nothing else is `unsafe`.
        let marker = matches!(&kind, ImplKind::User(i) if self.globals.marker_kind(*i).is_some());
        let iterator = matches!(&kind, ImplKind::User(i)
            if Some(*i) == self.globals.iterator_iface || Some(*i) == self.globals.double_ended_iface);
        if iterator && imp.is_unsafe {
            for method in imp.methods.iter().filter(|m| matches!(m.name.name.as_str(), "next" | "next_back")) {
                self.globals.distinct_item_fns.insert((method.name.span.file, method.name.span.lo));
            }
        }
        if marker && !imp.is_unsafe {
            diags.error(
                Code::INVALID_MARKER_IMPL,
                imp.span,
                "an implementation of `Send` or `Sync` promises what the compiler cannot check, so it is written `unsafe`",
            );
        } else if !marker && !iterator && imp.is_unsafe {
            diags.error(
                Code::INVALID_MARKER_IMPL,
                imp.span,
                "only an implementation of `Send`, `Sync`, `Iterator`, or `DoubleEndedIterator` can be `unsafe`",
            );
            return;
        }

        // A built-in type (`[T]`, `String`, `i32`) has no package of its own here: an impl of an interface this
        // package declares adds methods to it everywhere (`spec/impls.md`, IM10).
        if self.is_builtin_head(&imp.ty, module) {
            self.register_builtin_impl(imp, module, &kind, iface_seg, diags);
            return;
        }

        // The type the block names, with every alias in its head expanded: an alias is the type it names, so its
        // methods and implementations are that type's (`spec/type-aliases.md`, AL5).
        let Some((params, head)) = self.impl_head(imp, module, diags) else { return };
        let self_ty = match head {
            // An impl on a generic type, written plainly, through a module, or through an alias: `Stack<T> { ... }`,
            // `sh.Stack<T>: Describe where T: Describe { ... }`, `Stacked<i32> { ... }`.
            ImplHead::Generic(head) => {
                let type_pkg = self.globals.package_of(self.globals.generic_adts[head.g].module);
                if !self.check_impl_coherence(&kind, type_pkg, imp, module, diags) {
                    return;
                }
                self.register_generic_impl(imp, module, params, head, kind, iface_seg, diags);
                return;
            }
            ImplHead::Plain(ty) => ty,
        };

        if !imp.where_clause.is_empty() {
            diags.error(Code::UNSUPPORTED, imp.span, "`where` clauses are not implemented in this compiler yet"); // e9000: impl-where-concrete
        }
        // A free parameter (IM11) needs a generic head or a built-in one: on a plain type it is not implemented yet.
        if let Some(name) = self.free_impl_params(iface_seg, &[], module).first() {
            let message = format!(
                "a free parameter (`{name}`) on an impl of a plain type is not implemented in this compiler yet"
            );
            diags.error(Code::UNSUPPORTED, imp.span, message); // e9000: impl-free-plain
            return;
        }
        let Some(key) = adt_key(&self_ty) else {
            if matches!(kind, ImplKind::Builtin | ImplKind::From | ImplKind::TryFrom) && self_ty != Ty::Error {
                diags.error(
                    Code::ORPHAN_RULE,
                    imp.span,
                    format!("`{self_ty}` and the interface both come from the standard library, so this package cannot implement one for the other"),
                );
            } else if self_ty != Ty::Error {
                diags.error(
                    Code::TYPE_MISMATCH,
                    imp.ty.span,
                    format!("methods can only be added to structs and enums declared here, not to `{self_ty}`"),
                );
            }
            return;
        };
        let type_pkg = if key.0 { self.globals.enum_pkg[key.1] } else { self.globals.struct_pkg[key.1] };
        if !self.check_impl_coherence(&kind, type_pkg, imp, module, diags) {
            return;
        }
        let iface = match &kind {
            ImplKind::User(i) => Some((*i, self.resolve_iface_args(*i, iface_seg, &[], &[], module, imp.span, diags))),
            _ => None,
        };
        // Only `Type: Interface` has associated types to bind (`spec/associated-types.md`, AT2).
        if !matches!(&kind, ImplKind::Inherent | ImplKind::User(_)) {
            reject_assoc_bindings(imp, diags);
        }
        match kind {
            ImplKind::Builtin => copy_by_hand(imp.span, diags),
            ImplKind::From => self.register_conversion_impl(imp, module, &self_ty, key, iface_seg, "from", diags),
            ImplKind::TryFrom => {
                self.register_conversion_impl(imp, module, &self_ty, key, iface_seg, "try_from", diags)
            }
            ImplKind::Drop => self.register_drop_impl(imp, module, &self_ty, key, &MethodScope::plain(), diags),
            ImplKind::Inherent | ImplKind::User(_) => {
                let iface_args = iface.as_ref().map(|(_, args)| args.clone()).unwrap_or_default();
                if let Some((i, args)) = iface {
                    let list = if key.0 {
                        Some(&self.src.enums[key.1].decl.derives)
                    } else {
                        self.src.structs[key.1].as_ref().map(|entry| &entry.decl.derives)
                    };
                    if let Some(list) = list
                        && self.reject_derived_comparison(imp, i, list, &self_ty, diags)
                    {
                        return;
                    }
                    // The methods are checked once the type's own are known (`validate::check_impl_methods`).
                    let assoc = self.resolve_assoc_bindings(imp, Some(i), diags);
                    let impl_index = self.globals.impls.len();
                    self.globals.impls.push(ImplInfo {
                        head: Head::Plain(key),
                        iface: i,
                        iface_args: args,
                        params: Vec::new(),
                        args: Vec::new(),
                        wheres: Vec::new(),
                        free: Vec::new(),
                        assoc,
                        span: imp.span,
                    });
                    self.pending_assoc.push(crate::session::PendingAssoc {
                        index: impl_index,
                        decl: imp,
                        generic: None,
                        self_ty: Some(self_ty.clone()),
                        subst: Vec::new(),
                        bounds: Vec::new(),
                        module,
                        iface: Some((i, iface_seg)),
                        template: None,
                    });
                } else {
                    // An inherent impl has no interface to bind associated types for.
                    reject_assoc_bindings(imp, diags);
                }
                let iface = kind.user_interface().map(|i| (i, iface_args));
                self.register_methods(imp, module, iface, &self_ty, MethodScope::plain(), false, diags);
            }
        }
    }

    /// The names an impl writes in its interface's arguments that are neither types nor the names its head
    /// declares: the impl's free parameters (`T` in `Option<C>: FromIterator<Option<T>>`, `spec/impls.md`, IM11).
    fn free_impl_params(&self, iface_seg: Option<&ast::PathSegment>, head: &[String], module: usize) -> Vec<String> {
        let mut found = Vec::new();
        let mut quiet = Diagnostics::default();
        for arg in iface_seg.map(|s| s.args.as_slice()).unwrap_or(&[]) {
            let mut names = Vec::new();
            self.collect_impl_params(arg, module, &mut names, &mut quiet);
            for name in names {
                if !head.contains(&name) && !found.contains(&name) {
                    found.push(name);
                }
            }
        }
        found
    }

    /// Whether an impl block's head is a built-in type: a slice, an array, a tuple, or a built-in type's name that
    /// no type of the module shadows (`String`, `str`, `i32`).
    fn is_builtin_head(&self, ty: &ast::Type, module: usize) -> bool {
        match &ty.kind {
            ast::TypeKind::Slice(_) | ast::TypeKind::Array(..) | ast::TypeKind::Tuple(_) => true,
            ast::TypeKind::Path(segs) => {
                segs.len() == 1
                    && segs[0].args.is_empty()
                    && self.globals.type_name(module, &segs[0].name.name).is_none()
                    && builtin_type(&segs[0].name.name).is_some()
            }
            _ => false,
        }
    }

    /// `[T]: Interface { ... }`: an impl of an interface for a built-in type (`spec/impls.md`, IM10). The names in
    /// the head that no type goes by are the impl's parameters, and a name written as an array's length is a
    /// `usize` const parameter. Only the package that declares the interface may write one (E0142), since the
    /// type belongs to no package. Its methods are registered like extension methods on the head, but every module
    /// sees them, as it sees any type's methods.
    fn register_builtin_impl(
        &mut self,
        imp: &'t ast::ImplBlock,
        module: usize,
        kind: &ImplKind,
        iface_seg: Option<&'t ast::PathSegment>,
        diags: &mut Diagnostics,
    ) {
        let found = match crate::extensions::receiver_params(&self.globals, module, &imp.ty, true) {
            Ok(found) => found,
            Err(message) => {
                diags.error(Code::INVALID_EXTENSION, imp.ty.span, message);
                return;
            }
        };
        let mut params: Vec<String> = Vec::new();
        for (p, span, _) in &found {
            // A name stands for one type, so it is declared once (IM1).
            if params.contains(p) {
                diags.error(Code::DUPLICATE_NAME, *span, format!("type parameter `{p}` is declared twice"));
                return;
            }
            params.push(p.clone());
        }
        // The names written only in the interface's arguments are the impl's free parameters (IM11).
        let free = self.free_impl_params(iface_seg, &params, module);
        params.extend(free.iter().cloned());
        let base: Vec<(String, Vec<Bound>)> = found
            .iter()
            .filter(|(_, _, is_const)| *is_const)
            .map(|(p, ..)| (p.clone(), vec![Bound::ConstOf(Ty::Int(carrot_tir::IntTy::Usize))]))
            .collect();
        let subst: Vec<(String, Ty)> = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
        let mut attempt = Diagnostics::default();
        let pattern = self.globals.resolve_type_bounded(&imp.ty, None, &subst, &base, module, &mut attempt);
        if mentions_error(&pattern) {
            // A nested generic type whose instance is still to be allocated: try again after the other impls.
            if !self.globals.requests.borrow().is_empty() {
                self.impl_needs_instance = true;
                return;
            }
            diags.absorb(attempt);
            return;
        }
        diags.absorb(attempt);
        let iface = match *kind {
            ImplKind::User(iface) => iface,
            ImplKind::Builtin | ImplKind::From | ImplKind::TryFrom => {
                diags.error(
                    Code::ORPHAN_RULE,
                    imp.span,
                    format!("`{pattern}` and the interface both come from the standard library, so this package cannot implement one for the other"),
                );
                return;
            }
            ImplKind::Inherent | ImplKind::Drop => {
                let d = diags.error(
                    Code::TYPE_MISMATCH,
                    imp.ty.span,
                    format!("methods can only be added to structs and enums declared here, not to `{pattern}`"),
                );
                d.help("implement an interface for it, or declare an extension method (`fn Type.name(self)`)");
                return;
            }
        };
        if self.globals.marker_kind(iface).is_some() {
            diags.error(
                Code::INVALID_MARKER_IMPL,
                imp.span,
                "whether a built-in type is `Send` or `Sync` follows from its parts, so it has no implementation",
            );
            return;
        }
        let package = self.globals.package_of(module);
        if self.globals.package_of(self.globals.interfaces[iface].module) != package {
            let d = diags.error(
                Code::ORPHAN_RULE,
                imp.span,
                "a built-in type can only implement an interface declared in this package",
            );
            d.label(imp.span, "orphan implementation");
            d.help("wrap the value in a local struct (newtype pattern) to implement a foreign interface for it");
            return;
        }
        let mut wheres = base.clone();
        for (name, bounds) in self.impl_wheres(imp, module, &params, &base, diags) {
            match wheres.iter_mut().find(|(n, _)| *n == name) {
                Some((_, existing)) => existing.extend(bounds),
                None => wheres.push((name, bounds)),
            }
        }
        check_missing_methods(&self.globals, imp, iface, diags);
        let args = self.resolve_iface_args(iface, iface_seg, &subst, &wheres, module, imp.span, diags);
        let assoc = self.resolve_assoc_bindings(imp, Some(iface), diags);
        // Two impls of one interface whose heads and arguments unify would both apply to some type (IM4).
        let mut mine = vec![pattern.clone()];
        mine.extend(args.iter().cloned());
        let overlaps = self.globals.impls.iter().any(|info| {
            info.iface == iface && info.head == Head::Builtin && {
                let mut theirs = info.args.clone();
                theirs.extend(info.iface_args.iter().cloned());
                self.globals.impl_patterns_overlap(&mine, &theirs)
            }
        });
        if overlaps {
            diags.error(
                Code::OVERLAPPING_IMPLS,
                imp.span,
                format!(
                    "this implementation of `{}` overlaps an earlier one: some type would have both",
                    self.globals.interfaces[iface].name
                ),
            );
            return;
        }
        let index = self.globals.impls.len();
        self.globals.impls.push(ImplInfo {
            head: Head::Builtin,
            iface,
            iface_args: args,
            params,
            args: vec![pattern.clone()],
            wheres: wheres.clone(),
            free: free.clone(),
            assoc,
            span: imp.span,
        });
        self.pending_assoc.push(crate::session::PendingAssoc {
            index,
            decl: imp,
            generic: None,
            self_ty: Some(pattern.clone()),
            subst,
            bounds: wheres,
            module,
            iface: Some((iface, iface_seg)),
            template: None,
        });
        for (k, method) in imp.methods.iter().enumerate() {
            let name = method.name.name.clone();
            if imp.methods[..k].iter().any(|m| m.name.name == name) {
                diags.error(Code::DUPLICATE_NAME, method.name.span, format!("`{name}` is defined more than once"));
                continue;
            }
            // One type cannot have two members of one name, so two impls whose heads unify cannot both define it.
            let clash = self.globals.builtin_impl_methods.get(&name).into_iter().flatten().any(|&id| {
                let other = self.globals.extensions[id].from_impl.map(|i| &self.globals.impls[i]);
                other.is_some_and(|o| self.globals.impl_patterns_overlap(&o.args, std::slice::from_ref(&pattern)))
            });
            if clash {
                diags.error(
                    Code::DUPLICATE_NAME,
                    method.name.span,
                    format!("`{pattern}` already has a member named `{name}`"),
                );
                continue;
            }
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
                span: method.name.span,
                from_impl: Some(index),
            });
            self.globals.builtin_impl_methods.entry(name).or_default().push(id);
            self.extension_srcs.push(crate::session::ExtensionSrc {
                recv: &imp.ty,
                func: method,
                wheres: &imp.where_clause,
                module,
                from_impl: Some(index),
            });
        }
    }

    /// A derive of `Eq`, `Ord`, `Clone`, `Default`, or `Hash` is the type's own implementation of that interface, so
    /// a hand-written implementation next to it would be a second one (E0007, `spec/derives.md`, issues #918, #1191).
    /// Returns whether `imp` was rejected.
    fn reject_derived_comparison(
        &self,
        imp: &ast::ImplBlock,
        iface: usize,
        list: &[ast::Type],
        ty: &dyn std::fmt::Display,
        diags: &mut Diagnostics,
    ) -> bool {
        let derives = crate::derives::parse_derives(list);
        let conflict = if let Some(ops) = self.globals.op_ifaces.as_ref()
            && iface == ops.eq
            && derives.eq
        {
            Some(("Eq", if derives.ord { "Ord" } else { "Eq" }))
        } else if let Some(ops) = self.globals.op_ifaces.as_ref()
            && iface == ops.ord
            && derives.ord
        {
            Some(("Ord", "Ord"))
        } else if Some(iface) == self.globals.clone_iface && derives.clone {
            Some(("Clone", "Clone"))
        } else if Some(iface) == self.globals.default_iface && derives.default {
            Some(("Default", "Default"))
        } else if Some(iface) == self.globals.hash_iface && derives.hash {
            Some(("Hash", "Hash"))
        } else {
            None
        };
        let Some((name, derive)) = conflict else { return false };
        diags.error(
            Code::DUPLICATE_NAME,
            imp.span,
            format!(
                "`{ty}` derives `{derive}`, which is already its `{name}` implementation; remove the derive or this block"
            ),
        );
        true
    }

    /// The orphan rule (E0142): inherent methods and `Drop` belong to the type's package, and an interface may be
    /// implemented for a foreign type only when this package declares the interface.
    fn check_impl_coherence(
        &self,
        kind: &ImplKind,
        type_pkg: usize,
        imp: &ast::ImplBlock,
        module: usize,
        diags: &mut Diagnostics,
    ) -> bool {
        let package = self.globals.package_of(module);
        let local_type = type_pkg == package;
        match kind {
            ImplKind::Inherent if !local_type => {
                let d = diags.error(
                    Code::ORPHAN_RULE,
                    imp.span,
                    "inherent methods can only be added to a type declared in this package",
                );
                d.label(imp.span, "foreign type");
                d.help("wrap the foreign type in a local struct to add methods to it");
                false
            }
            ImplKind::Drop if !local_type => {
                let d = diags.error(
                    Code::ORPHAN_RULE,
                    imp.span,
                    "`Drop` can only be implemented for a type declared in this package",
                );
                d.label(imp.span, "foreign type");
                false
            }
            ImplKind::From | ImplKind::TryFrom if !local_type => {
                let name = if matches!(kind, ImplKind::From) { "From" } else { "TryFrom" };
                let d = diags.error(
                    Code::ORPHAN_RULE,
                    imp.span,
                    format!("`{name}` can only be implemented for a type declared in this package"),
                );
                d.label(imp.span, "foreign type");
                false
            }
            ImplKind::User(i)
                if !local_type && self.globals.package_of(self.globals.interfaces[*i].module) != package =>
            {
                let d = diags.error(
                    Code::ORPHAN_RULE,
                    imp.span,
                    "this package declares neither the type nor the interface",
                );
                d.label(imp.span, "orphan implementation");
                d.help(
                    "wrap the foreign type in a local struct (newtype pattern) to implement a foreign interface for it",
                );
                false
            }
            _ => true,
        }
    }

    /// What kind of impl block this is, from the interface it names, and the interface segment that carries its
    /// type arguments. `None` after reporting an unknown or unsupported interface.
    fn impl_kind<'a>(
        &self,
        imp: &'a ast::ImplBlock,
        module: usize,
        diags: &mut Diagnostics,
    ) -> Option<(ImplKind, Option<&'a ast::PathSegment>)> {
        let Some(t) = &imp.interface else { return Some((ImplKind::Inherent, None)) };
        let ast::TypeKind::Path(segs) = &t.kind else {
            diags.error(
                Code::UNSUPPORTED, // e9000: impl-interface-path-kind
                t.span,
                "this kind of interface path is not implemented in this compiler yet",
            );
            return None;
        };
        let (lookup, seg, qualified) = if segs.len() == 1 {
            (module, &segs[0], false)
        } else {
            let names: Vec<String> = segs[..segs.len() - 1].iter().map(|s| s.name.name.clone()).collect();
            let Some(target) = self.globals.resolve_module_path(module, &names) else {
                diags.error(Code::UNKNOWN_NAME, t.span, format!("unknown module `{}`", names.join(".")));
                return None;
            };
            (target, segs.last().expect("the path has a last segment"), true)
        };
        let name = &seg.name.name;
        if !qualified {
            if name == "Drop" {
                return Some((ImplKind::Drop, None));
            }
            if name == "From" || name == "TryFrom" {
                if seg.args.len() != 1 {
                    diags.error(
                        Code::ARG_COUNT,
                        t.span,
                        format!("`{name}` takes one type argument, but {} were given", seg.args.len()),
                    );
                    return None;
                }
                let kind = if name == "From" { ImplKind::From } else { ImplKind::TryFrom };
                return Some((kind, Some(seg)));
            }
            // `Eq`, `Ord`, `Clone`, `Default`, and `Hash` are also `std` interfaces: a block of any of them is a
            // hand-written implementation (`spec/derives.md`, issues #918 and #1191).
            let builtin_iface = match name.as_str() {
                "Eq" => self.globals.op_ifaces.as_ref().map(|ops| ops.eq),
                "Ord" => self.globals.op_ifaces.as_ref().map(|ops| ops.ord),
                "Clone" => self.globals.clone_iface,
                "Default" => self.globals.default_iface,
                "Hash" => self.globals.hash_iface,
                _ => None,
            };
            if let Some(iface) = builtin_iface {
                if !seg.args.is_empty() {
                    diags.error(Code::TYPE_MISMATCH, t.span, format!("`{name}` takes no type arguments"));
                    return None;
                }
                return Some((ImplKind::User(iface), None));
            }
            if BUILTIN_INTERFACES.contains(&name.as_str()) {
                if !seg.args.is_empty() {
                    diags.error(Code::TYPE_MISMATCH, t.span, format!("`{name}` takes no type arguments"));
                    return None;
                }
                return Some((ImplKind::Builtin, None));
            }
        }
        let found =
            if qualified { self.globals.exported_iface(lookup, name) } else { self.globals.iface_name(module, name) };
        let Some(i) = found else {
            diags.error(Code::UNKNOWN_NAME, t.span, format!("unknown interface `{name}`"));
            return None;
        };
        if qualified
            && self.globals.package_of(lookup) != self.globals.package_of(module)
            && self.globals.modules[lookup].iface_priv.get(name).copied().unwrap_or(false)
        {
            diags.error(Code::PRIVATE_ITEM, seg.name.span, format!("interface `{name}` is `priv` in another package"));
        }
        Some((ImplKind::User(i), Some(seg)))
    }

    /// Resolves a generic interface's type arguments for an impl (`Type: Iterator<i32>`), checks their number and
    /// the interface's bounds on its parameters, and returns them. `env` holds the impl's `where` bounds.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn resolve_iface_args(
        &self,
        iface: usize,
        seg: Option<&ast::PathSegment>,
        subst: &[(String, Ty)],
        env: &[(String, Vec<Bound>)],
        module: usize,
        span: Span,
        diags: &mut Diagnostics,
    ) -> Vec<Ty> {
        let info = &self.globals.interfaces[iface];
        let args = seg.map(|s| s.args.as_slice()).unwrap_or(&[]);
        if args.len() != info.params.len() {
            diags.error(
                Code::TYPE_MISMATCH,
                span,
                format!("`{}` takes {} type argument(s), but {} were given", info.name, info.params.len(), args.len()),
            );
            return vec![Ty::Error; info.params.len()];
        }
        let resolved: Vec<Ty> =
            args.iter().map(|a| self.globals.resolve_type_in(a, None, subst, module, diags)).collect();
        for (k, arg) in resolved.iter().enumerate() {
            for bound in info.bounds.get(k).into_iter().flatten() {
                if !self.globals.satisfies_with(arg, bound, env, subst) {
                    let span = args[k].span;
                    diags.error(
                        Code::BOUND_NOT_SATISFIED,
                        span,
                        format!(
                            "`{arg}` does not implement `{}`, which the parameter of `{}` requires",
                            self.globals.bound_name(bound),
                            info.name
                        ),
                    );
                }
            }
        }
        resolved
    }

    /// An impl on a generic type: it becomes a template that is instantiated with every instance its arguments
    /// match, which are concrete (`Stack<i32>`), names (`Pair<i32, B>`), or both (`Holder<List<T>>`). `params` are
    /// the names the impl gives the type's arguments, and `head` is where the type's arguments are written.
    #[allow(clippy::too_many_arguments)]
    fn register_generic_impl(
        &mut self,
        imp: &'t ast::ImplBlock,
        module: usize,
        params: Vec<String>,
        head: GenericHead<'t>,
        kind: ImplKind,
        iface_seg: Option<&'t ast::PathSegment>,
        diags: &mut Diagnostics,
    ) {
        let GenericHead { g, seg, subst: head_subst, bounds: head_bounds, module: head_module } = head;
        let adt_bounds = self.globals.generic_adts[g].bounds.clone();
        let defaults = self.globals.generic_adts[g].defaults.clone();
        let missing_defaulted = seg.args.len() <= adt_bounds.len()
            && defaults[seg.args.len().min(defaults.len())..].iter().all(Option::is_some);
        if seg.args.len() > adt_bounds.len() || (seg.args.len() < adt_bounds.len() && !missing_defaulted) {
            diags.error(
                Code::TYPE_MISMATCH,
                imp.ty.span,
                format!(
                    "`{}` takes {} type argument(s), but {} were given",
                    seg.name.name,
                    adt_bounds.len(),
                    seg.args.len()
                ),
            );
            return;
        }
        // The names written only in the interface's arguments are the impl's free parameters (IM11).
        let free = self.free_impl_params(iface_seg, &params, module);
        let mut params = params;
        params.extend(free.iter().cloned());
        let subst: Vec<(String, Ty)> = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
        // The type's arguments, resolved where they are written: in the impl's module with its names in scope, or
        // in an alias's module with the alias's parameters standing for what the impl wrote for them.
        let written: Vec<Ty> = seg
            .args
            .iter()
            .zip(&adt_bounds)
            .map(|(a, bounds)| match Globals::const_param_ty(bounds) {
                Some(declared) => self.globals.eval_const_arg(a, declared, &head_subst, head_module, diags),
                None => self.globals.resolve_type_bounded(a, None, &head_subst, &head_bounds, head_module, diags),
            })
            .collect();
        if written.iter().any(mentions_error) {
            // A nested generic type whose instance is still to be allocated: try again after the other impls.
            self.impl_needs_instance = !self.globals.requests.borrow().is_empty();
            return;
        }
        // The written arguments meet the type's bounds, as at any other use of it (E0141). A trailing default
        // is checked where the type is used, after every impl block (including `Global: Allocator`) exists.
        let mut pattern = written.clone();
        let adt = &self.globals.generic_adts[g];
        if matches!(kind, ImplKind::Inherent | ImplKind::Drop) && seg.args.is_empty() && !adt.params.is_empty() {
            // An inherent or `Drop` block written without arguments covers every instance, defaults included:
            // `Buffer { fn ... }` adds methods to `Buffer<A>` for every `A` (`spec/allocators.md`, AL5).
            pattern = adt.params.iter().map(|p| param_ty(p)).collect();
        } else {
            let mut env = subst.clone();
            for (name, ty) in adt.params.iter().zip(&written) {
                env.push((name.clone(), ty.clone()));
            }
            for i in written.len()..adt_bounds.len() {
                let Some(default) = &defaults[i] else { break };
                let ty = self.globals.resolve_type_in(default, None, &env, adt.module, diags);
                pattern.push(ty.clone());
                env.push((adt.params[i].clone(), ty));
            }
            if pattern.iter().any(mentions_error) {
                return;
            }
        }
        self.globals.check_adt_bounds(g, &written, imp.ty.span, diags);
        let plain = crate::impl_match::is_plain_pattern(&pattern);
        if matches!(kind, ImplKind::Builtin) {
            reject_assoc_bindings(imp, diags);
            copy_by_hand(imp.span, diags);
            return;
        }
        // A `Drop` implementation covers every instance: the drop glue of one instance cannot differ from the
        // type's others (`spec/impls.md`, IM7).
        if matches!(kind, ImplKind::Drop) {
            reject_assoc_bindings(imp, diags);
            if !plain || !imp.where_clause.is_empty() {
                diags.error(
                    Code::INVALID_DROP_IMPL,
                    imp.span,
                    "a `Drop` implementation covers every instance of its type, so it cannot name specific type \
                     arguments or have a `where` clause",
                );
                return;
            }
        }
        // The bounds the type's arguments carry under the names the impl gives them.
        let mut assoc_bounds: Vec<(String, Vec<Bound>)> = Vec::new();
        for (written, bs) in pattern.iter().zip(&adt_bounds) {
            if let Ty::Param(n) = written
                && !assoc_bounds.iter().any(|(m, _)| m == &**n)
            {
                assoc_bounds.push((n.to_string(), bs.clone()));
            }
        }
        let mut wheres = self.impl_wheres(imp, module, &params, &assoc_bounds, diags);
        // An array length the pattern names is a `usize` const parameter of every method (IM1).
        for (name, bs) in &head_bounds {
            if bs.iter().any(|b| matches!(b, Bound::ConstOf(_))) && params.contains(name) {
                wheres.push((name.clone(), bs.clone()));
            }
        }
        // The bounds the impl's names keep while its associated bindings are resolved: the bounds of the type's
        // arguments they matched, and the impl's own `where` clause (`spec/associated-types.md`, AT2).
        assoc_bounds.extend(wheres.iter().cloned());
        let iface = kind.user_interface();
        let iface_args = match iface {
            Some(i) => {
                let info = &self.globals.generic_adts[g];
                let list = if info.is_enum {
                    &self.tpl.enums[info.decl].derives
                } else {
                    &self.tpl.structs[info.decl].derives
                };
                if self.reject_derived_comparison(imp, i, list, &info.name, diags) {
                    return;
                }
                // The methods are checked once the type's own are known (`validate::check_impl_methods`).
                let args = self.resolve_iface_args(i, iface_seg, &subst, &wheres, module, imp.span, diags);
                // The binding of each associated type, filled in once the instance whose arguments are the
                // impl's pattern exists (`re_resolve_pending_assoc`).
                let assoc = self.resolve_assoc_bindings(imp, Some(i), diags);
                // The later of two overlapping impls is left out, so its methods do not also clash with the
                // earlier one's on the instances both apply to.
                if self.check_impl_overlap(g, i, &pattern, &args, imp.span, diags) {
                    return;
                }
                let impl_index = self.globals.impls.len();
                self.globals.impls.push(ImplInfo {
                    head: Head::Generic(g),
                    iface: i,
                    iface_args: args.clone(),
                    params: params.clone(),
                    args: pattern.clone(),
                    wheres: wheres.clone(),
                    free: free.clone(),
                    assoc,
                    span: imp.span,
                });
                // The instance whose arguments are the pattern may not exist yet; resolve the bindings again once
                // it does, so `Self` in a binding means that instance (`spec/associated-types.md`, AT2).
                self.pending_assoc.push(crate::session::PendingAssoc {
                    index: impl_index,
                    decl: imp,
                    generic: Some((g, pattern.clone())),
                    self_ty: None,
                    subst: subst.clone(),
                    bounds: assoc_bounds.clone(),
                    module,
                    iface: Some((i, iface_seg)),
                    template: Some(self.tpl.impls.len()),
                });
                args
            }
            None => {
                // An inherent block (or a conversion) has no interface to bind associated types for; a `Drop`
                // block was already checked above.
                if !matches!(kind, ImplKind::Drop) {
                    reject_assoc_bindings(imp, diags);
                }
                Vec::new()
            }
        };
        // The instance an impl on specific arguments is checked on: the one whose arguments are its pattern. It is
        // symbolic when the pattern has names left (`Pair<i32, B>`), and its methods' bodies are checked there.
        if !plain {
            self.globals.requests.borrow_mut().push(crate::generics::Request::Adt(g, pattern.clone()));
        }
        let is_drop = matches!(kind, ImplKind::Drop);
        self.tpl.impls_of.entry(g).or_default().push(self.tpl.impls.len());
        self.tpl.impls.push(ImplTemplate {
            decl: imp,
            module,
            template: g,
            params,
            args: pattern,
            wheres,
            free,
            iface,
            iface_args,
            is_drop,
        });
    }

    /// Validates the `type Name = Ty` entries of an impl block (`spec/associated-types.md`, AT2) and returns the
    /// bindings it keeps, in the order written. The types are filled in by `re_resolve_pending_assoc` once the
    /// impl's instance exists.
    fn resolve_assoc_bindings(
        &self,
        imp: &ast::ImplBlock,
        iface: Option<usize>,
        diags: &mut Diagnostics,
    ) -> Vec<(String, Ty)> {
        let Some(iface) = iface else {
            reject_assoc_bindings(imp, diags);
            return Vec::new();
        };
        let declared = self.globals.interfaces[iface].assoc.clone();
        let iface_name = self.globals.interfaces[iface].name.clone();
        let mut out: Vec<(String, Ty)> = Vec::new();
        for b in &imp.assoc {
            if !declared.iter().any(|n| n == &b.name.name) {
                let declared_text = if declared.is_empty() {
                    "it declares no associated types".to_string()
                } else {
                    format!("it declares `{}`", declared.join("`, `"))
                };
                diags.error(
                    Code::ASSOC_BINDING,
                    b.span,
                    format!("interface `{iface_name}` has no associated type `{}`: {declared_text}", b.name.name),
                );
                continue;
            }
            if out.iter().any(|(n, _)| n == &b.name.name) {
                diags.error(
                    Code::DUPLICATE_NAME,
                    b.span,
                    format!("associated type `{}` is bound more than once; the first binding is used", b.name.name),
                );
                continue;
            }
            out.push((b.name.name.clone(), Ty::Error));
        }
        for name in &declared {
            if !out.iter().any(|(n, _)| n == name) {
                diags.error(
                    Code::ASSOC_BINDING,
                    imp.span,
                    format!("this implementation of `{iface_name}` is missing the associated type `{name}`"),
                );
            }
        }
        out
    }

    /// The type an impl block names, with every alias in its head expanded (`spec/type-aliases.md`, AL5), and the
    /// names the impl gives the type's arguments: every name in the written arguments that is not a type.
    /// `Stack<T>` has one, `Pair<i32, B>` has one, and `Stack<i32>` has none (`spec/impls.md`, IM1); `Stacked<T>`
    /// for `type Stacked<T> = Stack<T>` has one too. `None` after an error.
    fn impl_head(
        &self,
        imp: &'t ast::ImplBlock,
        module: usize,
        diags: &mut Diagnostics,
    ) -> Option<(Vec<String>, ImplHead<'t>)> {
        let named = match &imp.ty.kind {
            ast::TypeKind::Path(segs) => self.head_type_name(segs, module).map(|name| (name, &segs[segs.len() - 1])),
            _ => None,
        };
        let Some((name, seg)) = named else {
            return Some((Vec::new(), ImplHead::Plain(self.globals.resolve_type(&imp.ty, None, module, diags))));
        };
        if !matches!(name, TypeName::GenericAdt(_) | TypeName::Alias(_) | TypeName::GenericAlias(_)) {
            return Some((Vec::new(), ImplHead::Plain(self.globals.resolve_type(&imp.ty, None, module, diags))));
        }
        let mut params = Vec::new();
        let mut repeated = false;
        for arg in &seg.args {
            repeated |= !self.collect_impl_params(arg, module, &mut params, diags);
        }
        if repeated {
            return None;
        }
        // A length written as a name in an array of the pattern (`Walk<&mut [T; N]>`) is a `usize` const parameter.
        let mut lengths = Vec::new();
        for arg in &seg.args {
            self.collect_array_lengths(arg, module, &mut lengths);
        }
        let mut bounds = Vec::new();
        for name in lengths {
            if !params.contains(&name) {
                params.push(name.clone());
            }
            bounds.push((name, vec![Bound::ConstOf(Ty::Int(carrot_tir::IntTy::Usize))]));
        }
        let subst: Vec<(String, Ty)> = params.iter().map(|p| (p.clone(), param_ty(p))).collect();
        let head = self.expand_impl_head(&imp.ty, subst, bounds, module, diags)?;
        Some((params, head))
    }

    /// `ty` with every alias at its head expanded, until it names a generic type or is some other type. An alias is
    /// a substitution: its definition is read in its own module, with its parameters standing for what was written
    /// for them, resolved where they were written (`spec/type-aliases.md`, AL2, AL5). `None` after an error; an
    /// alias that expands into itself is E0009 (AL4).
    fn expand_impl_head(
        &self,
        ty: &'t ast::Type,
        subst: Vec<(String, Ty)>,
        bounds: Vec<(String, Vec<Bound>)>,
        module: usize,
        diags: &mut Diagnostics,
    ) -> Option<ImplHead<'t>> {
        if let ast::TypeKind::Path(segs) = &ty.kind
            && let Some(name) = self.head_type_name(segs, module)
        {
            let seg = &segs[segs.len() - 1];
            let depth = &self.globals.alias_depth;
            match name {
                TypeName::GenericAdt(g) => {
                    return Some(ImplHead::Generic(GenericHead { g, seg, subst, bounds, module }));
                }
                // An alias without parameters written with arguments is reported by the resolution below.
                TypeName::Alias(j) if seg.args.is_empty() => {
                    // A cycle of aliases without parameters is E0009 at its declaration (`resolve_alias`).
                    if depth.get() >= crate::aliases::MAX_EXPANSION_DEPTH {
                        return None;
                    }
                    let src = &self.alias_decls[j];
                    let (decl, alias_module): (&'t ast::TypeAliasDecl, usize) = (src.decl, src.module);
                    depth.set(depth.get() + 1);
                    let head = self.expand_impl_head(&decl.ty, Vec::new(), Vec::new(), alias_module, diags);
                    depth.set(depth.get() - 1);
                    return head;
                }
                TypeName::GenericAlias(a) => {
                    let (env, param_bounds) =
                        self.globals.generic_alias_env(a, ty.span, &seg.args, None, &subst, &bounds, module, diags)?;
                    let alias = &self.globals.generic_aliases[a];
                    let (decl, alias_module): (&'t ast::TypeAliasDecl, usize) = (alias.decl, alias.module);
                    depth.set(depth.get() + 1);
                    let head = self.expand_impl_head(&decl.ty, env, param_bounds, alias_module, diags);
                    depth.set(depth.get() - 1);
                    return head;
                }
                _ => {}
            }
        }
        Some(ImplHead::Plain(self.globals.resolve_type_bounded(ty, None, &subst, &bounds, module, diags)))
    }

    /// What the last segment of a type path names, as seen from `module`: a plain name in its scope, or a name the
    /// module path before it exports.
    fn head_type_name(&self, segs: &[ast::PathSegment], module: usize) -> Option<TypeName> {
        let last = segs.last()?;
        if segs.len() == 1 {
            return self.globals.type_name(module, &last.name.name);
        }
        let names: Vec<String> = segs[..segs.len() - 1].iter().map(|s| s.name.name.clone()).collect();
        let target = self.globals.resolve_module_path(module, &names)?;
        self.globals.exported_type(target, &last.name.name)
    }

    /// The names in an impl's type arguments that no type goes by: they stand for whatever the argument is. A name
    /// stands for one argument, so a name written twice is E0007 (`spec/impls.md`, IM1); the result is false then.
    fn collect_impl_params(
        &self,
        ty: &ast::Type,
        module: usize,
        out: &mut Vec<String>,
        diags: &mut Diagnostics,
    ) -> bool {
        match &ty.kind {
            ast::TypeKind::Path(segs) if segs.len() == 1 && segs[0].args.is_empty() => {
                let name = &segs[0].name.name;
                if self.globals.type_name(module, name).is_some() || builtin_type(name).is_some() {
                    return true;
                }
                if out.contains(name) {
                    diags.error(Code::DUPLICATE_NAME, ty.span, format!("type parameter `{name}` is declared twice"));
                    return false;
                }
                out.push(name.clone());
                true
            }
            ast::TypeKind::Path(segs) => {
                let mut ok = true;
                for arg in segs.iter().flat_map(|seg| &seg.args) {
                    ok = self.collect_impl_params(arg, module, out, diags) && ok;
                }
                ok
            }
            ast::TypeKind::Tuple(items) => {
                let mut ok = true;
                for t in items {
                    ok = self.collect_impl_params(t, module, out, diags) && ok;
                }
                ok
            }
            ast::TypeKind::Slice(t) | ast::TypeKind::Array(t, _) | ast::TypeKind::Ref { ty: t, .. } => {
                self.collect_impl_params(t, module, out, diags)
            }
            _ => true,
        }
    }

    /// The names written as array lengths inside an impl's pattern that no constant in scope binds: `N` in
    /// `Walk<&mut [T; N]>` (`spec/impls.md`, IM1).
    fn collect_array_lengths(&self, ty: &ast::Type, module: usize, out: &mut Vec<String>) {
        match &ty.kind {
            ast::TypeKind::Path(segs) => {
                for arg in segs.iter().flat_map(|seg| &seg.args) {
                    self.collect_array_lengths(arg, module, out);
                }
            }
            ast::TypeKind::Tuple(items) => {
                for t in items {
                    self.collect_array_lengths(t, module, out);
                }
            }
            ast::TypeKind::Slice(t) | ast::TypeKind::Ref { ty: t, .. } => self.collect_array_lengths(t, module, out),
            ast::TypeKind::Array(t, len) => {
                self.collect_array_lengths(t, module, out);
                if let ast::ExprKind::Name { name, args } = &len.kind
                    && args.is_empty()
                    && !self.globals.modules[module].values.contains_key(&name.name)
                    && !out.contains(&name.name)
                {
                    out.push(name.name.clone());
                }
            }
            _ => {}
        }
    }

    /// E0143: two impls of one interface for one generic type apply to a common instance when their argument
    /// patterns and interface arguments unify (`spec/impls.md`, IM4). `where` clauses do not tell them apart.
    /// Returns whether the impl overlaps an earlier one.
    fn check_impl_overlap(
        &self,
        template: usize,
        iface: usize,
        pattern: &[Ty],
        iface_args: &[Ty],
        span: Span,
        diags: &mut Diagnostics,
    ) -> bool {
        let mut mine = pattern.to_vec();
        mine.extend(iface_args.iter().cloned());
        let earlier = self.globals.impls.iter().find(|info| {
            info.iface == iface && info.head == Head::Generic(template) && {
                let mut theirs = info.args.clone();
                theirs.extend(info.iface_args.iter().cloned());
                self.globals.impl_patterns_overlap(&mine, &theirs)
            }
        });
        if earlier.is_none() {
            return false;
        }
        diags.error(
            Code::OVERLAPPING_IMPLS,
            span,
            format!(
                "this implementation of `{}` overlaps an earlier one: some instance of the type would have both",
                self.globals.interfaces[iface].name
            ),
        );
        true
    }

    /// The bounds an impl block's `where` clause puts on the names it gives the type's arguments.
    ///
    /// `base` holds the bounds the type's declaration gives its arguments, under the names the impl writes them.
    /// A predicate on an associated-type projection of one of the impl's parameters (`where I.Item: Eq`, AT7) is kept
    /// as a projected bound on that parameter, and is resolved after the plain predicates, with them in scope.
    fn impl_wheres(
        &self,
        imp: &ast::ImplBlock,
        module: usize,
        params: &[String],
        base: &[(String, Vec<Bound>)],
        diags: &mut Diagnostics,
    ) -> Vec<(String, Vec<Bound>)> {
        let subst: Vec<(String, Ty)> = params.iter().map(|p| (p.clone(), crate::generics::param_ty(p))).collect();
        let mut wheres: Vec<(String, Vec<Bound>)> = Vec::new();
        let mut projections = Vec::new();
        for pred in &imp.where_clause {
            let name = match &pred.ty.kind {
                ast::TypeKind::Path(s) if s.len() == 1 && s[0].args.is_empty() && params.contains(&s[0].name.name) => {
                    Some(s[0].name.name.clone())
                }
                _ => None,
            };
            match name {
                Some(name) => wheres.push((
                    name,
                    pred.bounds.iter().filter_map(|b| self.globals.resolve_bound(b, &subst, module, diags)).collect(),
                )),
                None => projections.push(pred),
            }
        }
        for pred in projections {
            let bounds_so_far: Vec<(String, Vec<Bound>)> = base.iter().cloned().chain(wheres.iter().cloned()).collect();
            let subject = self.globals.resolve_type_bounded(&pred.ty, None, &subst, &bounds_so_far, module, diags);
            let param_names: Vec<&str> = params.iter().map(String::as_str).collect();
            match projection_owner(&subject, &param_names).map(|i| params[i].clone()) {
                Some(name) => {
                    let extra: Vec<Bound> = pred
                        .bounds
                        .iter()
                        .filter_map(|b| self.globals.resolve_bound(b, &subst, module, diags))
                        .map(|b| Bound::Projected(subject.clone(), Box::new(b)))
                        .collect();
                    wheres.push((name, extra));
                }
                None if subject != Ty::Error => {
                    diags.error(
                        Code::UNSUPPORTED, // e9000: impl-where-non-param
                        pred.ty.span,
                        "a `where` clause on something other than a type parameter or its associated type is not implemented in this compiler yet",
                    );
                }
                None => {}
            }
        }
        wheres
    }

    /// `Type: From<Source> { fn from(value: Source): Type }` and `Type: TryFrom<Source> { fn try_from(value: Source):
    /// Result<Type, E> }`. The conversion method is not one of the type's named members: a type converts from each
    /// source type once, `Type.from(v)` and `Type.try_from(v)` pick the block by the type of `v`, and `?` picks a
    /// `From` block by its error type (`spec/errors.md`, ERR3; `spec/stdlib.md`, "Conversions"). The other methods of
    /// the block are ordinary members. The signature is checked once the signatures exist (resolve.rs).
    #[allow(clippy::too_many_arguments)]
    fn register_conversion_impl(
        &mut self,
        imp: &'t ast::ImplBlock,
        module: usize,
        self_ty: &Ty,
        key: (bool, usize),
        iface_seg: Option<&ast::PathSegment>,
        method: &str,
        diags: &mut Diagnostics,
    ) {
        let iface = if method == "from" { "From" } else { "TryFrom" };
        let source = iface_seg
            .and_then(|s| s.args.first())
            .map(|t| self.globals.resolve_type_in(t, None, &[], module, diags))
            .unwrap_or(Ty::Error);
        let mut named = imp.methods.iter().filter(|m| m.name.name == method);
        let Some(m) = named.next() else {
            let d = diags.error(
                Code::MISSING_INTERFACE_METHOD,
                imp.span,
                format!("this implementation of `{iface}` is missing the method `{method}`"),
            );
            d.label(imp.span, format!("missing `{method}`"));
            return;
        };
        if let Some(again) = named.next() {
            diags.error(
                Code::DUPLICATE_NAME,
                again.name.span,
                format!("`{self_ty}` already has a member named `{method}`"),
            );
            return;
        }
        if !m.generics.is_empty() || !m.where_clause.is_empty() {
            diags.error(
                Code::TYPE_MISMATCH,
                m.name.span,
                format!("a `{iface}` conversion cannot be generic: `{method}` is called with exactly one argument"),
            );
            return;
        }
        // Each target converts from a source type once (`spec/errors.md`, ERR3). The two generated blocks of an
        // error enum are separate impl blocks, so the duplicate is detected here rather than as a duplicate member:
        // a source written through a qualified path (`std.IoError` and `IoError`) is the same type here but not in
        // the source text the syntax check compares.
        if let Some(earlier) = self.globals.conversions_into(self_ty, method).iter().find(|c| c.source == source) {
            let d = diags.error(
                Code::DUPLICATE_FROM,
                imp.span,
                format!("`{self_ty}` already converts from `{source}`; a type converts from each source type once"),
            );
            d.label(imp.span, format!("duplicate conversion from `{source}`"));
            d.label(earlier.span, format!("first conversion from `{source}` here"));
            return;
        }
        if self.globals.has_method(key, method) {
            diags.error(
                Code::DUPLICATE_NAME,
                m.name.span,
                format!("`{self_ty}` already has a member named `{method}`"),
            );
            return;
        }
        for other in imp.methods.iter().filter(|x| x.name.name != method) {
            self.add_method(key, self_ty, other, module, &MethodScope::plain(), false, diags);
        }
        let label = format!("{self_ty}.{method}<{source}>");
        let func = self.push_method(self_ty, m, module, &MethodScope::plain(), label, diags);
        self.globals.from_methods.push(func);
        let conversion = FromImpl { target: self_ty.clone(), source, func, span: m.name.span };
        if method == "from" {
            self.globals.from_impls.push(conversion);
        } else {
            self.globals.try_from_impls.push(conversion);
        }
    }

    /// `Type<T>: Drop { ... }` for one instance of the generic type, with what the block's names stand for.
    pub(crate) fn register_generic_drop(
        &mut self,
        imp: &'t ast::ImplBlock,
        module: usize,
        self_ty: &Ty,
        scope: &MethodScope,
        diags: &mut Diagnostics,
    ) {
        let Some(key) = adt_key(self_ty) else { return };
        self.register_drop_impl(imp, module, self_ty, key, scope, diags);
    }

    /// `Type: Drop { fn drop(mut self) { ... } }`: the one method the drop glue calls.
    fn register_drop_impl(
        &mut self,
        imp: &'t ast::ImplBlock,
        module: usize,
        self_ty: &Ty,
        key: (bool, usize),
        scope: &MethodScope,
        diags: &mut Diagnostics,
    ) {
        if imp.methods.len() != 1 {
            diags.error(
                Code::INVALID_DROP_IMPL,
                imp.span,
                "a `Drop` implementation must contain exactly one `drop` method",
            );
            return;
        }
        let m = &imp.methods[0];
        if m.name.name != "drop" {
            diags.error(Code::INVALID_DROP_IMPL, m.name.span, "a `Drop` implementation must define `drop`");
            return;
        }
        let is_variant = match self_ty {
            Ty::Enum(a) => self.src.enums[a.id].decl.variants.iter().any(|v| v.name.name == m.name.name),
            _ => false,
        };
        if self.globals.has_method(key, &m.name.name) || is_variant || self.globals.drop_methods.contains_key(&key) {
            diags.error(
                Code::DUPLICATE_NAME,
                m.name.span,
                format!("`{self_ty}` already has a member named `{}`", m.name.name),
            );
            return;
        }
        let mut item = FnItem::plain(m, format!("{self_ty}.drop"), module, Some(self_ty.clone()));
        item.subst = scope.subst.to_vec();
        item.bounds = scope.bounds.to_vec();
        item.symbolic = scope.symbolic;
        item.check_body = scope.check_body;
        let id = self.push_fn(item);
        self.globals.drop_methods.insert(key, id);
        match key.0 {
            false => {
                if self.globals.structs[key.1].is_union {
                    diags.error(Code::C_ABI, self.globals.fn_spans[id.0], "a union cannot implement Drop (CU1)");
                } else {
                    self.globals.structs[key.1].drop_method = Some(id);
                }
            }
            true => self.globals.enums[key.1].drop_method = Some(id),
        }
        self.drop_checks.push((id, m.span));
    }
}

/// E0144: an impl block with no interface has no associated type to bind (`spec/associated-types.md`, AT2).
fn reject_assoc_bindings(imp: &ast::ImplBlock, diags: &mut Diagnostics) {
    for b in &imp.assoc {
        diags.error(
            Code::ASSOC_BINDING,
            b.span,
            "an impl block with no interface cannot bind an associated type; add `: Interface` to the block or \
             remove the `type` entry",
        );
    }
}

/// `Copy` is a compiler-verified bitwise-copy marker with no methods, so it can only be derived (`spec/derives.md`,
/// issue #1191).
fn copy_by_hand(span: Span, diags: &mut Diagnostics) {
    let d = diags.error(
        Code::DERIVE_REQUIREMENT,
        span,
        "`Copy` cannot be implemented by hand; derive it on the type declaration (`struct T: Copy { ... }`)",
    );
    d.label(span, "`Copy` is a compiler-verified marker and can only be derived");
    d.help("list `: Copy` after the type name instead of writing an impl block");
}

/// The type an impl block names, once the aliases in its head are expanded (`spec/type-aliases.md`, AL5).
enum ImplHead<'t> {
    /// An instance pattern of a generic type.
    Generic(GenericHead<'t>),
    /// Any other type, resolved.
    Plain(Ty),
}

/// Where the arguments of a generic type in an impl head are written: the segment that carries them, with what
/// the names in them stand for and the module whose names apply. That is the impl's own module and names, or the
/// module of the alias the type is reached through, with the alias's parameters (`spec/type-aliases.md`, AL2).
struct GenericHead<'t> {
    g: usize,
    seg: &'t ast::PathSegment,
    subst: Vec<(String, Ty)>,
    bounds: Vec<(String, Vec<Bound>)>,
    module: usize,
}

/// What an impl block implements.
#[derive(Clone)]
enum ImplKind {
    /// `Type { ... }`: methods of the type itself.
    Inherent,
    /// `Type: Drop { ... }`.
    Drop,
    /// `Type: From<Source> { fn from(value: Source): Type }`.
    From,
    /// `Type: TryFrom<Source> { fn try_from(value: Source): Result<Type, E> }`.
    TryFrom,
    /// A built-in interface other than `Drop`, which is only derived for now.
    Builtin,
    /// `Type: Interface { ... }` for an interface declared in the program (an index into the interfaces).
    User(usize),
}

impl ImplKind {
    fn user_interface(&self) -> Option<usize> {
        match self {
            ImplKind::User(i) => Some(*i),
            _ => None,
        }
    }
}

/// Whether a built-in impl head failed to resolve somewhere: in itself or in an element or member type.
fn mentions_error(ty: &Ty) -> bool {
    match ty {
        Ty::Error => true,
        Ty::Slice(t) | Ty::Array(t, _) | Ty::Ref { inner: t, .. } => mentions_error(t),
        Ty::Tuple(items) => items.iter().any(mentions_error),
        _ => false,
    }
}

/// E0140: an implementation must define every method of its interface that has no default.
pub(crate) fn check_missing_methods(globals: &Globals, imp: &ast::ImplBlock, iface: usize, diags: &mut Diagnostics) {
    let info = &globals.interfaces[iface];
    for m in info.methods.iter().filter(|m| !m.has_default) {
        if !imp.methods.iter().any(|d| d.name.name == m.name) {
            let what = if m.is_const { "associated constant" } else { "method" };
            let d = diags.error(
                Code::MISSING_INTERFACE_METHOD,
                imp.span,
                format!("this implementation of `{}` is missing the {what} `{}`", info.name, m.name),
            );
            d.label(imp.span, format!("missing `{}`", m.name));
        }
    }
}

/// The identifiers that follow a `.` in `text`: the members a body names.
fn dotted_names(text: &str) -> impl Iterator<Item = &str> {
    text.split('.').skip(1).filter_map(|rest| {
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(rest.len());
        (end > 0).then(|| &rest[..end])
    })
}

/// What the methods of one impl block see of the type parameters, and how they are checked.
pub(crate) struct MethodScope<'a> {
    pub(crate) subst: &'a [(String, Ty)],
    pub(crate) bounds: &'a [(String, Vec<Bound>)],
    /// The impl's free parameters (IM11): each method takes them as type parameters of its own, before its own.
    pub(crate) free: &'a [String],
    /// Checked against bounds only (the impl of a generic type with its parameters still open).
    pub(crate) symbolic: bool,
    /// Whether the bodies are checked. A symbolic copy that exists only to be found by name is not.
    pub(crate) check_body: bool,
}

impl MethodScope<'_> {
    /// An impl of a plain type: nothing to substitute, checked as written.
    pub(crate) fn plain() -> MethodScope<'static> {
        MethodScope { subst: &[], bounds: &[], free: &[], symbolic: false, check_body: true }
    }
}

/// An impl's inherited methods that cannot be created until its interface arguments have instances.
pub(crate) struct PendingDefaults<'t> {
    imp: &'t ast::ImplBlock,
    module: usize,
    iface: usize,
    self_ty: Ty,
    subst: Vec<(String, Ty)>,
    bounds: Vec<(String, Vec<Bound>)>,
    check_body: bool,
    on_demand: bool,
}

impl<'t> Sema<'t> {
    /// Registers the methods of an impl block for one type, and the default methods of its interface that the
    /// block does not override.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn register_methods(
        &mut self,
        imp: &'t ast::ImplBlock,
        module: usize,
        iface: Option<(usize, Vec<Ty>)>,
        self_ty: &Ty,
        scope: MethodScope,
        on_demand: bool,
        diags: &mut Diagnostics,
    ) {
        let Some(key) = adt_key(self_ty) else { return };
        // The inherent methods of a concrete instance from `std` or a dependency are created when a lookup names them
        // (`spec/query.md`, QL12): most of a `List<T>`'s methods are never called on any one `List<T>`. A library has
        // every method that is not an instance of a generic one, so its own code holds them (`spec/ctlib.md`, CL14).
        let defer = self.lazy_methods
            && !(self.library && scope.subst.is_empty())
            && iface.is_none()
            && !scope.symbolic
            && !self.globals.packages[self.globals.package_of(module)].is_root;
        for m in &imp.methods {
            self.add_method(key, self_ty, m, module, &scope, defer, diags);
        }
        let Some((iface, args)) = iface else { return };
        // Symbolic calls go through bounds. Iteration defaults are also on demand: eagerly adding
        // an adapter of Self would instantiate adapters without end.
        if scope.symbolic || Some(iface) == self.globals.iterator_iface || self.globals.parallel_ifaces.contains(&iface)
        {
            return;
        }
        if args.iter().any(crate::resolve::ty_has_error) {
            if self.tpl.ifaces[iface]
                .methods
                .iter()
                .any(|im| im.has_body && !imp.methods.iter().any(|m| m.name.name == im.decl.name.name))
            {
                self.pending_defaults.push(PendingDefaults {
                    imp,
                    module,
                    iface,
                    self_ty: self_ty.clone(),
                    subst: scope.subst.to_vec(),
                    bounds: scope.bounds.to_vec(),
                    check_body: scope.check_body,
                    on_demand,
                });
            }
            return;
        }
        self.register_default_methods(imp, iface, &args, self_ty, scope.bounds, scope.check_body, diags);
    }

    /// Fills in defaults whose interface arguments were unresolved at declaration or receiver instantiation.
    /// Re-resolve written arguments in the impl's module and with its bindings, not the interface's module.
    pub(crate) fn resolve_pending_defaults(&mut self, diags: &mut Diagnostics, retry_diags: &mut Diagnostics) -> bool {
        let first = self.fn_items.len();
        for pending in std::mem::take(&mut self.pending_defaults) {
            let Some(ast::TypeKind::Path(segments)) = pending.imp.interface.as_ref().map(|ty| &ty.kind) else {
                continue;
            };
            let Some(segment) = segments.last() else { continue };
            let requests_before = self.globals.requests.borrow().len();
            let mut found = Diagnostics::default();
            let args = self.resolve_iface_args(
                pending.iface,
                Some(segment),
                &pending.subst,
                &pending.bounds,
                pending.module,
                pending.imp.span,
                &mut found,
            );
            if args.iter().any(crate::resolve::ty_has_error) || self.globals.requests.borrow().len() != requests_before
            {
                // A cached alias can be unresolved without this lookup requesting anything: the pass
                // that resolved the alias queued its instances already. Keep the default until the
                // checker as a whole settles, and report these diagnostics only on its final pass.
                retry_diags.absorb(found);
                self.pending_defaults.push(pending);
                continue;
            }
            diags.absorb(found);
            let before = self.fn_items.len();
            self.register_default_methods(
                pending.imp,
                pending.iface,
                &args,
                &pending.self_ty,
                &pending.bounds,
                pending.check_body,
                diags,
            );
            if pending.on_demand {
                self.on_demand_fns.extend((before..self.fn_items.len()).filter(|&i| !self.fn_items[i].symbolic));
            }
        }
        self.fn_items.len() != first
    }

    #[allow(clippy::too_many_arguments)]
    fn register_default_methods(
        &mut self,
        imp: &ast::ImplBlock,
        iface: usize,
        args: &[Ty],
        self_ty: &Ty,
        impl_bounds: &[(String, Vec<Bound>)],
        check_body: bool,
        diags: &mut Diagnostics,
    ) {
        let Some(key) = adt_key(self_ty) else { return };
        let interface: &'t ast::InterfaceDecl = self.tpl.ifaces[iface];
        let info = &self.globals.interfaces[iface];
        let iface_module = info.module;
        // A default is written in the interface's module. Impl parameters cannot shadow its names,
        // but their bounds still apply to the types the impl substituted.
        let subst: Vec<(String, Ty)> = info.params.iter().cloned().zip(args.iter().cloned()).collect();
        let mut bounds: Vec<(String, Vec<Bound>)> = info
            .params
            .iter()
            .zip(&info.bounds)
            .map(|(p, bs)| (p.clone(), bs.iter().map(|b| self.globals.subst_bound(b, &subst)).collect()))
            .collect();
        bounds.extend_from_slice(impl_bounds);
        let scope = MethodScope { subst: &subst, bounds: &bounds, free: &[], symbolic: false, check_body };
        for method in &interface.methods {
            if method.has_body && !imp.methods.iter().any(|m| m.name.name == method.decl.name.name) {
                self.add_method(key, self_ty, &method.decl, iface_module, &scope, false, diags);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn add_method(
        &mut self,
        key: (bool, usize),
        self_ty: &Ty,
        decl: &'t ast::FnDecl,
        module: usize,
        scope: &MethodScope,
        defer: bool,
        diags: &mut Diagnostics,
    ) {
        // `Type.name`, `.size`, `.align`, `.fields`, and `.variants` are the reflection members, so a function
        // without `self` cannot take one of those names (`spec/reflection.md`, RFL3). A method with `self` is
        // called on a value and does not conflict.
        let has_self = matches!(decl.params.first().map(|p| &p.kind), Some(ast::ParamKind::SelfParam));
        if !has_self && crate::fncx::RESERVED_MEMBERS.contains(&decl.name.name.as_str()) {
            diags.error(
                Code::RESERVED_MEMBER,
                decl.name.span,
                format!(
                    "`{}` is reserved for reflection, so `{self_ty}.{}` cannot be a function; give it another name",
                    decl.name.name, decl.name.name
                ),
            );
            return;
        }
        let clashes_with_variant = match self_ty {
            Ty::Enum(a) => self.src.enums[a.id].decl.variants.iter().any(|v| v.name.name == decl.name.name),
            _ => false,
        };
        let shares_conversion = matches!(decl.name.name.as_str(), "from" | "try_from")
            && !self.globals.conversions_into(self_ty, &decl.name.name).is_empty();
        if self.globals.has_method(key, &decl.name.name) || clashes_with_variant || shares_conversion {
            diags.error(
                Code::DUPLICATE_NAME,
                decl.name.span,
                format!("`{self_ty}` already has a member named `{}`", decl.name.name),
            );
            return;
        }
        let mut method = MethodInfo {
            func: Func::Deferred(self.deferred_srcs.len()),
            is_priv: decl.is_priv,
            is_const: decl.is_const,
            span: decl.name.span,
            package: self.globals.package_of(module),
        };
        if defer && !self.is_eager_method(&decl.name.name) {
            let deferred = crate::session::DeferredMethod {
                self_ty: self_ty.clone(),
                decl,
                module,
                subst: scope.subst.to_vec(),
                bounds: scope.bounds.to_vec(),
                free: scope.free.to_vec(),
                check_body: scope.check_body,
            };
            self.globals.methods.insert(key, decl.name.name.clone(), method);
            self.deferred_srcs.push(Some(deferred));
            return;
        }
        let label = format!("{self_ty}.{}", decl.name.name);
        let id = self.push_method(self_ty, decl, module, scope, label, diags);
        // A `std` type may write `clone(self): Self` by hand: it is then `Clone`, and the clone glue calls it. Only the
        // standard library does this, for the types whose copy is not a field-by-field one (`Shared`, `CString`).
        if has_self && decl.name.name == "clone" && decl.params.len() == 1 {
            let pkg = &self.globals.packages[self.globals.package_of(module)];
            // The type's own name, without its module (`std.sync.Shared<T>`, or `sync.Shared<T>` when `std` is the
            // package being built) and its type arguments.
            let full = self_ty.to_string();
            let head = full.split('<').next().unwrap_or(&full);
            let plain = head.rsplit('.').next().unwrap_or(head);
            let named = ["CString", "Shared", "List", "Map", "Heap"].contains(&plain);
            if pkg.name == "std" && named {
                match key.0 {
                    false => self.globals.structs[key.1].derives.clone_method = Some(id),
                    true => self.globals.enums[key.1].derives.clone_method = Some(id),
                }
            }
        }
        method.func = Func::Created(id);
        self.globals.methods.insert(key, decl.name.name.clone(), method);
        if key.1 < if key.0 { self.start.enumeration } else { self.start.strukt } {
            self.globals.extended_types.push(key);
        }
    }

    /// Whether a method named `name` is always created with its type: the compiler looks these up itself (the derive
    /// and conversion glue, iteration, allocators, `Display`), and an interface method is called through its bound.
    fn is_eager_method(&mut self, name: &str) -> bool {
        const EAGER: [&str; 19] = [
            "clone",
            "eq",
            "lt",
            "hash_from",
            "default",
            "iter",
            "into_iter",
            "next",
            "to_string",
            "into",
            "as_slice",
            "size",
            "align",
            "from",
            "try_from",
            "allocate",
            "reallocate",
            "deallocate",
            "drop",
        ];
        if self.eager_method_names.is_empty() {
            self.eager_method_names = EAGER.iter().map(|n| n.to_string()).collect();
        }
        for i in self.eager_ifaces..self.tpl.ifaces.len() {
            self.eager_method_names.extend(self.tpl.ifaces[i].methods.iter().map(|m| m.decl.name.name.clone()));
        }
        self.eager_ifaces = self.tpl.ifaces.len();
        self.eager_method_names.contains(name)
    }

    /// Creates a deferred method a lookup asked for (`spec/query.md`, QL12). Returns whether it did.
    ///
    /// The methods of the same type that its body names (`.name`) are created with it: they are almost always called,
    /// and creating them now saves the pass that would otherwise ask for each in turn.
    pub(crate) fn create_deferred_method(&mut self, key: (bool, usize), name: String, diags: &mut Diagnostics) -> bool {
        let mut work = vec![name];
        let mut created = false;
        while let Some(name) = work.pop() {
            let Some(Func::Deferred(source)) = self.globals.methods.get(key, &name).map(|m| m.func) else { continue };
            let d = self.deferred_srcs[source].take().expect("a deferred method is created once");
            let scope = MethodScope {
                subst: &d.subst,
                bounds: &d.bounds,
                free: &d.free,
                symbolic: false,
                check_body: d.check_body,
            };
            let label = format!("{}.{name}", d.self_ty);
            let id = self.push_method(&d.self_ty, d.decl, d.module, &scope, label, diags);
            self.globals.methods.create(key, &name, id);
            created = true;
            let span = d.decl.body.span();
            let text = &self.sources.get(span.file).text;
            let body = text.get(span.lo as usize..span.hi as usize).unwrap_or("");
            for named in dotted_names(body) {
                if self.globals.methods.get(key, named).is_some_and(|m| m.created().is_none()) {
                    work.push(named.to_string());
                }
            }
        }
        created
    }

    /// Creates the function of one method and returns its id. `label` is its name: `Type.name`, or `Type.from<Source>`
    /// for a conversion, whose symbol must differ from the other conversions of its type. The name is not entered in
    /// the type's members, so a conversion block (`register_conversion_impl`) can add one per source type.
    fn push_method(
        &mut self,
        self_ty: &Ty,
        decl: &'t ast::FnDecl,
        module: usize,
        scope: &MethodScope,
        label: String,
        diags: &mut Diagnostics,
    ) -> FuncId {
        // A method-level type parameter is opaque in the identity function; each call instantiates it. It comes
        // first so that the method's own `F` wins over an impl parameter with the same name in a default method.
        // The impl's free parameters (`spec/impls.md`, IM11) are type parameters of each method too, before its own:
        // only a call, through its arguments, says what they stand for.
        let free: Vec<String> = scope.free.to_vec();
        let mut subst: Vec<(String, Ty)> = Vec::new();
        for name in free.iter().chain(decl.generics.iter().map(|g| &g.name.name)) {
            subst.push((name.clone(), param_ty(name)));
        }
        subst.extend(scope.subst.iter().filter(|(n, _)| !free.contains(n)).cloned());
        // A free parameter's bounds are its `where` clauses, and a clause on another name that mentions it
        // (`where C: FromIterator<T>`) becomes a bound the call checks once `T` is known.
        let mut free_bounds: Vec<Vec<Bound>> = free
            .iter()
            .map(|f| scope.bounds.iter().filter(|(n, _)| n == f).flat_map(|(_, bs)| bs.iter().cloned()).collect())
            .collect();
        for (n, bs) in scope.bounds.iter().filter(|(n, _)| !free.contains(n)) {
            for b in bs.iter().filter(|b| free.iter().any(|f| self.globals.bound_mentions(b, f))) {
                let subject = self.globals.subst_ty(&param_ty(n), &subst);
                free_bounds[0].push(Bound::Projected(subject, Box::new(b.clone())));
            }
        }
        let base_subst: Vec<(String, Ty)> = scope.subst.iter().filter(|(n, _)| !free.contains(n)).cloned().collect();
        let base_bounds: Vec<(String, Vec<Bound>)> =
            scope.bounds.iter().filter(|(n, _)| !free.contains(n)).cloned().collect();
        let mut method_bounds = free_bounds.clone();
        method_bounds.extend(crate::declare::method_bounds(decl, &subst, &self.globals, module, diags));
        let generics: Vec<String> =
            free.iter().cloned().chain(decl.generics.iter().map(|g| g.name.name.clone())).collect();
        let mut bounds: Vec<(String, Vec<Bound>)> = Vec::new();
        for (g, bs) in generics.iter().zip(&method_bounds) {
            bounds.push((g.clone(), bs.clone()));
        }
        bounds.extend(base_bounds.iter().cloned());
        let item = FnItem {
            decl,
            name: label.clone(),
            module,
            self_ty: Some(self_ty.clone()),
            subst,
            bounds,
            symbolic: scope.symbolic || !generics.is_empty(),
            // With free parameters, a clause such as `where C: Gather<T>` is an assumption only while `C` is still a
            // name: the type's symbolic instance checks the body under it, and every call checks its own instance.
            check_body: scope.check_body && (free.is_empty() || scope.symbolic),
            is_unsafe: decl.is_unsafe,
            is_exported: false,
        };
        let id = self.push_fn(item);
        if !generics.is_empty() {
            let template = crate::session::MethodTemplate {
                decl,
                identity: id,
                name: label,
                module,
                self_ty: Some(self_ty.clone()),
                base_subst,
                base_bounds,
                params: generics,
                bounds: method_bounds,
                free_bounds,
                is_unsafe: decl.is_unsafe,
            };
            let index = self.tpl.methods.len();
            self.tpl.methods.push(template);
            self.globals.method_templates.insert(
                id,
                crate::generics::GenericMethod {
                    template: index,
                    identity: id,
                    params: self.tpl.methods[index].params.clone(),
                    bounds: self.tpl.methods[index].bounds.clone(),
                    hidden: decl.generics.iter().any(|g| g.hidden),
                },
            );
        }
        id
    }
}
