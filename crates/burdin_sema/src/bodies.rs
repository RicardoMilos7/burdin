//! Checking the bodies of constants and functions, through the body cache (`crate::cache`).

use crate::cache::{CheckCache, Fingerprinter, ItemKey, Value, fp_of_str};
use crate::fncx::{check_const, check_default_const, check_function};
use crate::globals::Globals;
use crate::session::{FnItem, Sema};
use burdin_diag::{Diagnostics, Span};
use burdin_syntax::ast;
use burdin_tir::{self as tir, FxHashSet as HashSet};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::hash::Hash;
use std::rc::Rc;

impl Sema<'_> {
    /// Checks the constants and the reachable function bodies, through the body cache (`spec/check.md`, CK13).
    /// Every function in the entry package (`is_root`) is checked eagerly; dependency functions (including `std`)
    /// are checked on demand when reachable from checked code, constants, vtables, allocators, or mentioned types.
    /// A symbolic body's closures are checked for diagnostics and dropped. `None` means the run was cancelled
    /// (`CheckCache::set_cancel`) before every body was checked.
    pub(crate) fn check_bodies(
        &self,
        diags: &mut Diagnostics,
        cache: &mut CheckCache,
    ) -> Option<(Vec<tir::Function>, Vec<tir::Const>, Vec<tir::Closure>)> {
        let closures = Rc::new(RefCell::new(Vec::new()));
        let mut pass = cache.begin_pass(&self.globals, self.instance_fingerprint());
        let std_key = if crate::std_cache::is_disabled() {
            None
        } else {
            crate::std_cache::compute_key(&self.globals, self.sources, self.traces)
        };
        let std_cached = std_key.as_deref().and_then(crate::std_cache::load);
        let mut new_std_entries = crate::std_cache::StdConstCache::default();
        let mut consts = Vec::with_capacity(self.const_decls.len());
        for (i, src) in self.const_decls.iter().enumerate() {
            if cache.cancelled() {
                return None;
            }
            let is_std_dep = self.is_std_dep_module(src.module);
            if is_std_dep && let Some(cached_map) = &std_cached {
                let mod_path = self.globals.modules[src.module].path.join(".");
                if let Some(hit) = cached_map.entries.get(&(mod_path, src.decl.name.name.clone())) {
                    let mut c = hit.clone();
                    crate::std_cache::remap_const_file(&mut c, src.decl.span.file);
                    cache.record_std_cache_hit(&mut pass);
                    consts.push(c);
                    continue;
                }
            }
            let diags_before = diags.len();
            let name = self.globals.qualified(src.module, &src.decl.name.name);
            let mut identity = Fingerprinter::new();
            ("const", src.module, &name).hash(&mut identity);
            let key = ItemKey {
                identity: identity.finish_fp(),
                text: self.text_fingerprint(src.decl.span),
                span: src.decl.span,
                name,
                symbolic: false,
            };
            let value = cache.run(&mut pass, &self.globals, &key, diags, &closures, |diags| {
                Value::Const(check_const(
                    &self.globals,
                    src.decl,
                    src.module,
                    &self.globals.const_tys[i],
                    closures.clone(),
                    self.sources,
                    self.traces,
                    diags,
                ))
            });
            let Value::Const(c) = value else { unreachable!("a constant produces a constant") };
            if is_std_dep
                && std_cached.is_none()
                && std_key.is_some()
                && diags.len() == diags_before
                && crate::std_cache::is_cacheable(&c)
            {
                let mod_path = self.globals.modules[src.module].path.join(".");
                new_std_entries.entries.insert((mod_path, src.decl.name.name.clone()), c.clone());
            }
            consts.push(c);
        }
        if std_cached.is_none()
            && let Some(key) = &std_key
            && !new_std_entries.entries.is_empty()
        {
            crate::std_cache::save(key, &new_std_entries);
        }
        // Check default-argument constants (`spec/arguments.md`, AG2) right after module `const`s, so their
        // `ConstId`s match `self.const_decls.len() + index` and any closures or generic requests they create
        // are collected with the program.
        let span_key = |s: Span| (s.file.0, s.lo, s.hi);
        let mut checked_default_spans: HashSet<(u32, u32, u32)> = HashSet::default();
        for d in &self.default_consts {
            if cache.cancelled() {
                return None;
            }
            let item = &self.fn_items[d.func_id];
            let ty = &self.globals.sigs[d.func_id].params[d.param_idx].ty;
            checked_default_spans.insert(span_key(d.default.span));
            consts.push(check_default_const(
                &self.globals,
                item,
                &d.param_name,
                d.default,
                ty,
                closures.clone(),
                self.sources,
                self.traces,
                diags,
            ));
        }
        // Check concrete-typed defaults on uncalled generic functions of the entry package so errors in them are
        // still reported.
        for (i, item) in self.fn_items.iter().enumerate() {
            if !item.symbolic || !self.is_root_module(item.module) {
                continue;
            }
            let sig = &self.globals.sigs[i];
            let named_ast = item.decl.params.iter().filter(|p| matches!(p.kind, ast::ParamKind::Named { .. }));
            let named_sig = sig.params.iter().filter(|p| p.name.is_some());
            for (p, ps) in named_ast.zip(named_sig) {
                let Some(default) = &p.default else { continue };
                if checked_default_spans.contains(&span_key(default.span))
                    || ps.ty == tir::Ty::Error
                    || p.convention == ast::Convention::Mut
                    || self.globals.ty_has_param(&ps.ty)
                    || !self.globals.materializable(&ps.ty)
                {
                    continue;
                }
                checked_default_spans.insert(span_key(default.span));
                let sink = Rc::new(RefCell::new(Vec::new()));
                let param_name = ps.name.as_deref().unwrap_or("");
                let _ = check_default_const(
                    &self.globals,
                    item,
                    param_name,
                    default,
                    &ps.ty,
                    sink,
                    self.sources,
                    self.traces,
                    diags,
                );
            }
        }

        // Demand-driven body checking (`spec/check.md`, CK13): seed the worklist with every entry-package function,
        // exported function, constant/default reference, vtable entry, allocator hook, and blocking-extern shim.
        let n_fns = self.fn_items.len();
        let mut checked_fns: Vec<Option<tir::Function>> = (0..n_fns).map(|_| None).collect();
        let mut demand = DemandWalker::new(&self.globals, n_fns);

        for (i, item) in self.fn_items.iter().enumerate() {
            if self.is_root_module(item.module) || item.is_exported {
                demand.enqueue(tir::FuncId(i));
            }
        }
        // Anything referenced by a checked constant or default-argument constant is reachable.
        for c in &consts {
            for local in &c.locals {
                demand.note_ty(&local.ty);
            }
            demand.expr(&c.value);
        }
        // Closures created while checking constants are walked as well.
        let mut walked_closures = 0usize;
        {
            let borrowed = closures.borrow();
            while walked_closures < borrowed.len() {
                demand.walk_function(&borrowed[walked_closures].func);
                walked_closures += 1;
            }
        }
        if self.globals.externs.iter().any(|e| e.blocking)
            && let Some(shim) = self.fn_items.iter().position(|f| f.name == "std.reactor.offload_blocking")
        {
            demand.enqueue(tir::FuncId(shim));
        }
        let mut walked_vtables = 0usize;
        let mut walked_allocators = 0usize;
        demand.drain_registries(&mut walked_vtables, &mut walked_allocators);

        while let Some(i) = demand.worklist.pop_front() {
            if cache.cancelled() {
                return None;
            }
            let item = &self.fn_items[i];
            // A symbolic function has no code, so its closures must not reach the program.
            let sink = if item.symbolic { Rc::new(RefCell::new(Vec::new())) } else { closures.clone() };
            let live = |diags: &mut Diagnostics| {
                Value::Function(check_function(
                    &self.globals,
                    item,
                    &self.globals.sigs[i],
                    sink.clone(),
                    self.sources,
                    self.traces,
                    diags,
                ))
            };
            // A declaration that is only found by name has no body to check and nothing to remember.
            let value = if item.check_body {
                let key = self.item_key(item);
                cache.run(&mut pass, &self.globals, &key, diags, &sink, live)
            } else {
                live(diags)
            };
            let Value::Function(f) = value else { unreachable!("a function produces a function") };
            if !item.symbolic {
                demand.walk_function(&f);
                let borrowed = closures.borrow();
                while walked_closures < borrowed.len() {
                    demand.walk_function(&borrowed[walked_closures].func);
                    walked_closures += 1;
                }
            }
            demand.drain_registries(&mut walked_vtables, &mut walked_allocators);
            checked_fns[i] = Some(f);
        }

        let functions: Vec<tir::Function> = checked_fns
            .into_iter()
            .enumerate()
            .map(|(i, maybe)| match maybe {
                Some(f) => f,
                None => {
                    let item = &self.fn_items[i];
                    tir::Function {
                        name: item.name.clone(),
                        span: item.decl.span,
                        params: Vec::new(),
                        ret: tir::Ty::Unit,
                        locals: Vec::new(),
                        body: tir::Block { stmts: Vec::new(), tail: None, close: item.decl.span },
                        moved: Vec::new(),
                        debug_kills: Vec::new(),
                        ret_origins: Vec::new(),
                        symbolic: item.symbolic,
                        exported: item.is_exported,
                        events: Vec::new(),
                        internal: item.decl.is_priv && self.globals.std_modules.contains(&item.module),
                        body_checked: false,
                    }
                }
            })
            .collect();

        let closures = match Rc::try_unwrap(closures) {
            Ok(cell) => cell.into_inner(),
            // Every `FnCx` that received a clone has been dropped by now.
            Err(_) => unreachable!("every closure sink was dropped"),
        };
        Some((functions, consts, closures))
    }

    /// Whether `module` belongs to the entry package (`is_root`).
    fn is_root_module(&self, module: usize) -> bool {
        let pkg = self.globals.modules[module].package;
        self.globals.packages[pkg].is_root
    }

    /// Whether `module` belongs to the non-root standard library package.
    fn is_std_dep_module(&self, module: usize) -> bool {
        let pkg = &self.globals.packages[self.globals.modules[module].package];
        pkg.name == "std" && !pkg.is_root
    }

    /// The fingerprint of every function, struct, and enum the program has so far, in allocation order. Generic
    /// instances are named by their type arguments, so this identifies the instances exactly.
    fn instance_fingerprint(&self) -> crate::cache::Fp {
        let mut h = Fingerprinter::new();
        self.fn_items.iter().for_each(|item| item.name.hash(&mut h));
        self.globals.structs.iter().for_each(|s| s.name.hash(&mut h));
        self.globals.enums.iter().for_each(|e| e.name.hash(&mut h));
        // A body that calls an `impl Interface` function depends on the concrete type it returns.
        self.globals.opaques.iter().for_each(|o| format!("{:?}", o.concrete).hash(&mut h));
        h.finish_fp()
    }

    /// The cache key of a function: the item, what its type parameters stand for, and the text of its declaration.
    fn item_key(&self, item: &FnItem<'_>) -> ItemKey {
        let mut identity = Fingerprinter::new();
        (
            "fn",
            &item.name,
            item.module,
            &item.self_ty,
            &item.subst,
            item.symbolic,
            item.check_body,
            item.is_unsafe,
            item.is_exported,
        )
            .hash(&mut identity);
        ItemKey {
            identity: identity.finish_fp(),
            text: self.text_fingerprint(item.decl.span),
            span: item.decl.span,
            name: item.name.clone(),
            symbolic: item.symbolic,
        }
    }

    /// The fingerprint of the source text a declaration spans. A generated declaration (a derive's `debug`) spans
    /// whatever its generator pointed at, and everything it is generated from is part of the declarations.
    fn text_fingerprint(&self, span: Span) -> crate::cache::Fp {
        let text = &self.sources.get(span.file).text;
        fp_of_str(text.get(span.lo as usize..span.hi as usize).unwrap_or(""))
    }
}

/// Discovers dependency functions reachable from checked bodies (`spec/check.md`, CK13), mirroring codegen's
/// reachability walker (`burdin_codegen::emit::reach`) plus compile-time `ConstCond` expressions.
struct DemandWalker<'a> {
    globals: &'a Globals,
    queued: Vec<bool>,
    worklist: VecDeque<usize>,
    seen_types: HashSet<(bool, usize)>,
}

impl<'a> DemandWalker<'a> {
    fn new(globals: &'a Globals, n_fns: usize) -> Self {
        DemandWalker { globals, queued: vec![false; n_fns], worklist: VecDeque::new(), seen_types: HashSet::default() }
    }

    fn enqueue(&mut self, id: tir::FuncId) {
        if let Some(slot) = self.queued.get_mut(id.0)
            && !*slot
        {
            *slot = true;
            self.worklist.push_back(id.0);
        }
    }

    fn drain_registries(&mut self, walked_vtables: &mut usize, walked_allocators: &mut usize) {
        {
            let any = self.globals.any.borrow();
            while *walked_vtables < any.vtables.len() {
                for &entry in &any.vtables[*walked_vtables].entries {
                    self.enqueue(entry);
                }
                *walked_vtables += 1;
            }
        }
        let alloc_len = self.globals.allocator_requests.borrow().len();
        if *walked_allocators < alloc_len {
            let fns = self.globals.allocator_fns();
            for entry in fns {
                self.enqueue(entry.allocate);
                self.enqueue(entry.reallocate);
                self.enqueue(entry.deallocate);
            }
            *walked_allocators = alloc_len;
        }
    }

    fn walk_function(&mut self, f: &tir::Function) {
        for local in &f.locals {
            self.note_ty(&local.ty);
        }
        self.note_ty(&f.ret);
        self.block(&f.body);
    }

    fn block(&mut self, b: &tir::Block) {
        for stmt in &b.stmts {
            match stmt {
                tir::Stmt::Let(_, init, else_block) => {
                    self.expr(init);
                    if let Some(b) = else_block {
                        self.block(b);
                    }
                }
                tir::Stmt::Expr(e) => self.expr(e),
            }
        }
        if let Some(tail) = &b.tail {
            self.expr(tail);
        }
    }

    fn all(&mut self, es: &[tir::Expr]) {
        for e in es {
            self.expr(e);
        }
    }

    fn note_ty(&mut self, ty: &tir::Ty) {
        use tir::Ty;
        match ty {
            Ty::Struct(a) | Ty::Enum(a) => {
                let is_enum = matches!(ty, Ty::Enum(_));
                if !self.seen_types.insert((is_enum, a.id)) {
                    return;
                }
                let (drop_method, derives, fields): (Option<tir::FuncId>, &tir::Derives, Vec<&Ty>) = if is_enum {
                    let e = &self.globals.enums[a.id];
                    (
                        e.drop_method,
                        &e.derives,
                        e.variants.iter().flat_map(|v| v.fields.iter().map(|f| &f.ty)).collect(),
                    )
                } else {
                    let s = &self.globals.structs[a.id];
                    (s.drop_method, &s.derives, s.fields.iter().map(|f| &f.ty).collect())
                };
                if let Some(d) = drop_method {
                    self.enqueue(d);
                }
                if let Some(c) = derives.clone_method {
                    self.enqueue(c);
                }
                let is_list = !is_enum
                    && matches!(
                        self.globals.structs[a.id].lang,
                        Some(tir::LangItem::List | tir::LangItem::ListIntoIter | tir::LangItem::MapIntoIter)
                    );
                if !is_list {
                    let key = (is_enum, a.id);
                    if !derives.eq
                        && let Some(&eq) = self.globals.methods.get(&(key, "eq".to_string()))
                    {
                        self.enqueue(eq);
                    }
                    if !derives.ord
                        && let Some(&lt) = self.globals.methods.get(&(key, "lt".to_string()))
                    {
                        self.enqueue(lt);
                    }
                }
                for f in fields {
                    self.note_ty(f);
                }
            }
            Ty::Ref { inner: t, .. } | Ty::Slice(t) | Ty::Array(t, _) | Ty::CPtr(t) | Ty::Heap(t, _) => {
                self.note_ty(t);
            }
            Ty::Tuple(ts) => {
                for t in ts {
                    self.note_ty(t);
                }
            }
            _ => {}
        }
    }

    fn expr(&mut self, e: &tir::Expr) {
        use tir::ExprKind as K;
        self.note_ty(&e.ty);
        match &e.kind {
            K::Call(f, args, _) => {
                self.enqueue(*f);
                self.all(args);
            }
            K::Block(b) => self.block(b),
            K::If(cond, then_block, else_expr) => {
                self.expr(cond);
                self.block(then_block);
                if let Some(e) = else_expr {
                    self.expr(e);
                }
            }
            K::While(cond, body) => {
                self.expr(cond);
                self.block(body);
            }
            K::Loop(body) => self.block(body),
            K::Labeled(_, inner) => self.expr(inner),
            K::ForRange { lo, hi, body, .. } => {
                self.expr(lo);
                self.expr(hi);
                self.block(body);
            }
            K::ForRangeValue { range, body, .. } => {
                self.expr(range);
                self.block(body);
            }
            K::ForArray { array, body, .. }
            | K::ForSlice { slice: array, body, .. }
            | K::ForList { list: array, body, .. }
            | K::ForMap { map: array, body, .. } => {
                self.expr(array);
                self.block(body);
            }
            K::Match(scrutinee, arms) => {
                self.expr(scrutinee);
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        self.expr(guard);
                    }
                    self.expr(&arm.body);
                }
            }
            K::Return(Some(e)) => self.expr(e),
            K::Builtin(_, args) | K::Method(_, args) | K::ExternCall(_, args) => self.all(args),
            K::ClosureCall { callee, args, .. } => {
                self.expr(callee);
                self.all(args);
            }
            K::AnyCall { recv, args, .. } => {
                self.expr(recv);
                self.all(args);
            }
            K::BoxAny { value, .. }
            | K::AnyIs { value, .. }
            | K::AnyDowncast { value, .. }
            | K::AnyUpcast { value, .. } => self.expr(value),
            K::ConstCond(inner) => self.expr(inner),
            K::StringAsStr(inner)
            | K::Unary(_, inner)
            | K::Cast(inner)
            | K::Deref(inner)
            | K::PtrDeref(inner)
            | K::DerefRef(inner)
            | K::Field(inner, _) => self.expr(inner),
            K::Assign(a, b) | K::CompoundAssign(_, a, b) | K::Binary(_, a, b) | K::Index(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            K::Range { lo, hi, .. } => {
                self.expr(lo);
                self.expr(hi);
            }
            K::Ref { place, .. } => self.expr(place),
            K::Slice { base, lo, hi, .. } => {
                self.expr(base);
                self.expr(lo);
                self.expr(hi);
            }
            K::Array(es) | K::Tuple(es) => self.all(es),
            K::ArrayRepeat(a, _) => self.expr(a),
            K::Struct(fields) | K::Variant(_, fields) => {
                for (_, e) in fields {
                    self.expr(e);
                }
            }
            K::Break { value, .. } => {
                if let Some(value) = value {
                    self.expr(value);
                }
            }
            K::Closure { .. }
            | K::Unit
            | K::Bool(_)
            | K::Int(_)
            | K::Float(_)
            | K::Char(_)
            | K::Str(_)
            | K::Bytes(_)
            | K::Local(_)
            | K::Const(_)
            | K::Static(_)
            | K::Continue(_)
            | K::Return(None)
            | K::LayoutOf { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Edition, EntryMode, Module, Package, check};
    use burdin_diag::{Diagnostics, SourceMap};

    fn check_with_dep(dep_src: &str, app_src: &str, dep_as_root: bool) -> (burdin_tir::Program, Diagnostics) {
        let mut sources = SourceMap::default();
        let dep_id = sources.add("dep/src/lib.bd".to_string(), dep_src.to_string());
        let app_id = sources.add("app/src/main.bd".to_string(), app_src.to_string());
        let mut diags = Diagnostics::default();
        let dep_ast = burdin_syntax::parse(dep_id, dep_src, &mut diags);
        let app_ast = burdin_syntax::parse(app_id, app_src, &mut diags);
        assert!(!diags.has_errors(), "test inputs should parse cleanly");
        let packages = if dep_as_root {
            vec![Package {
                name: "dep".to_string(),
                is_root: true,
                edition: Edition::E2024,
                deps: Vec::new(),
                root_module: Some(0),
                official: Vec::new(),
                modules: vec![Module { file: dep_id, path: vec!["lib".to_string()], ast: &dep_ast }],
            }]
        } else {
            vec![
                Package {
                    name: "dep".to_string(),
                    is_root: false,
                    edition: Edition::E2024,
                    deps: Vec::new(),
                    root_module: Some(0),
                    official: Vec::new(),
                    modules: vec![Module { file: dep_id, path: vec!["lib".to_string()], ast: &dep_ast }],
                },
                Package {
                    name: "app".to_string(),
                    is_root: true,
                    edition: Edition::E2024,
                    deps: vec![("dep".to_string(), 0)],
                    root_module: Some(0),
                    official: Vec::new(),
                    modules: vec![Module { file: app_id, path: vec!["main".to_string()], ast: &app_ast }],
                },
            ]
        };
        let entry_pkg = if dep_as_root { 0 } else { 1 };
        let mode = if dep_as_root { EntryMode::Test } else { EntryMode::Build };
        let program = check(&packages, entry_pkg, 0, mode, false, &sources, &mut diags);
        (program, diags)
    }

    #[test]
    fn dependency_body_checked_only_when_reachable() {
        let dep = "fn good(): i32 { 42 }\nfn broken(): i32 { undefined_var }\n";
        let app_clean = "use dep\nfn main() { let _ = dep.good() }\n";
        let (prog, diags) = check_with_dep(dep, app_clean, false);
        assert!(!diags.has_errors(), "unreachable dependency body should not be checked");
        let good = prog.functions.iter().find(|f| f.name.ends_with("good")).unwrap();
        let broken = prog.functions.iter().find(|f| f.name.ends_with("broken")).unwrap();
        assert!(good.body_checked);
        assert!(!broken.body_checked);

        let app_calls_broken = "use dep\nfn main() { let _ = dep.broken() }\n";
        let (prog2, diags2) = check_with_dep(dep, app_calls_broken, false);
        assert!(diags2.has_errors(), "reachable dependency body error must be reported");
        let broken2 = prog2.functions.iter().find(|f| f.name.ends_with("broken")).unwrap();
        assert!(broken2.body_checked);

        let (prog3, diags3) = check_with_dep(dep, "", true);
        assert!(diags3.has_errors(), "checking the dependency as root must report all its body errors");
        let broken3 = prog3.functions.iter().find(|f| f.name.ends_with("broken")).unwrap();
        assert!(broken3.body_checked);
    }
}
