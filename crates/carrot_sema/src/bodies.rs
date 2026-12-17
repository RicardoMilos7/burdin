//! Checking the bodies of constants and functions, through the body cache (`crate::cache`).

use crate::cache::{CheckCache, Facts, Fingerprinter, ItemKey, Mark, Reaches, Value, fp_of_str};
use crate::fncx::{check_const, check_default_const, check_function};
use crate::globals::Globals;
use crate::session::{FnHeader, FnItem, NOT_FROZEN, Sema};
use carrot_diag::{Diagnostics, Span};
use carrot_syntax::ast;
use carrot_tir::visit::VisitMut;
use carrot_tir::{self as tir, FxHashMap as HashMap, FxHashSet as HashSet};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::hash::Hash;
use std::rc::Rc;

pub(crate) struct CheckedBodies {
    pub(crate) fns: HashMap<usize, tir::Function>,
    pub(crate) used_clean_fns: Vec<usize>,
    /// The frozen bodies (`Sema::frozen`) the program reaches.
    pub(crate) used_frozen: Vec<usize>,
    pub(crate) consts: Vec<Option<tir::Const>>,
    pub(crate) closures: Vec<tir::Closure>,
}

impl Sema<'_> {
    /// Checks the constants and the reachable function bodies, through the body cache (`spec/check.md`, CK13).
    /// Every function in the entry package (`is_root`) is checked eagerly; dependency functions (including `std`)
    /// are checked on demand when reachable from checked code, constants, vtables, allocators, or mentioned types.
    /// A symbolic body's closures are checked for diagnostics and dropped. `None` means the run was cancelled
    /// (`CheckCache::set_cancel`) before every body was checked.
    pub(crate) fn check_bodies(&mut self, diags: &mut Diagnostics, cache: &mut CheckCache) -> Option<CheckedBodies> {
        self.clean_consts.resize(self.const_decls.len(), None);
        self.clean_const_deps.resize_with(self.const_decls.len(), || None);
        // The closures of the bodies an earlier round froze keep their ids: they come first (`spec/ctlib.md`, CL11).
        let closures = Rc::new(RefCell::new(self.frozen_closures.clone()));
        let mut pass = cache.begin_pass(&self.globals, self.declared_files, || self.instance_fingerprint());
        // Which cache entry each function and closure of this pass comes from ([`crate::BodyKeys`]).
        let mut fn_keys: HashMap<usize, crate::cache::Fp> = HashMap::default();
        let mut closure_keys: HashMap<usize, (crate::cache::Fp, usize)> = HashMap::default();
        let note_closures = |keys: &mut HashMap<usize, (crate::cache::Fp, usize)>, key, from: usize, to: usize| {
            if let Some(key) = key {
                (from..to).for_each(|c| {
                    keys.insert(c, (key, c - from));
                });
            }
        };
        let needs_const_check = (self.clean_consts.iter().enumerate())
            .any(|(i, clean)| clean.is_none() && self.is_std_dep_module(self.const_decls[i].module));
        let std_key = if !needs_const_check || crate::std_cache::is_disabled() {
            None
        } else {
            crate::std_cache::compute_key(&self.globals, self.sources, self.traces)
        };
        let std_cached = std_key.as_deref().and_then(crate::std_cache::load);
        let mut new_std_entries = crate::std_cache::StdConstCache::default();
        let mut consts: Vec<Option<tir::Const>> =
            Vec::with_capacity(self.const_decls.len() + self.default_consts.len());
        for i in 0..self.const_decls.len() {
            if cache.cancelled() {
                return None;
            }
            if i < self.library_consts && self.clean_consts[i].is_some() {
                // Part of the libraries' state, which the fingerprint of the declarations covers.
                consts.push(None);
                continue;
            }
            if self.clean_consts[i].is_some() {
                cache.record_std_cache_hit();
                consts.push(None);
                continue;
            }
            let src = &self.const_decls[i];
            let is_std_dep = self.is_std_dep_module(src.module);
            if is_std_dep && let Some(cached_map) = &std_cached {
                let mod_path = self.globals.modules[src.module].path.join(".");
                if let Some(hit) = cached_map.entries.get(&(mod_path, src.decl.name.name.clone())) {
                    let mut c = hit.clone();
                    crate::std_cache::remap_const_file(&mut c, src.decl.span.file);
                    cache.record_std_cache_hit();
                    self.clean_consts[i] = Some(c);
                    consts.push(None);
                    continue;
                }
            }
            let closures_before = closures.borrow().len();
            let mark = Mark::take(&self.globals, diags, closures_before);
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
                    diags,
                ))
            });
            note_closures(&mut closure_keys, pass.last, closures_before, closures.borrow().len());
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
            if mark.registries_and_diags_unchanged(&self.globals, diags)
                && closures.borrow().len() == closures_before
                && !const_has_error(&c)
            {
                self.clean_consts[i] = Some(c);
                consts.push(None);
            } else {
                consts.push(Some(c));
            }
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
            consts.push(Some(check_default_const(
                &self.globals,
                item,
                &d.param_name,
                d.default,
                ty,
                closures.clone(),
                self.sources,
                diags,
            )));
        }
        // Check concrete-typed defaults on uncalled generic functions of the entry package so errors in them are
        // still reported.
        for i in self.start.func..self.fn_items.len() {
            let item = &self.fn_items[i];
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
                    || ps.mut_param
                    || self.globals.ty_has_param(&ps.ty)
                    || !self.globals.materializable(&ps.ty)
                {
                    continue;
                }
                checked_default_spans.insert(span_key(default.span));
                let sink = Rc::new(RefCell::new(Vec::new()));
                let param_name = ps.name.as_deref().unwrap_or("");
                let _ =
                    check_default_const(&self.globals, item, param_name, default, &ps.ty, sink, self.sources, diags);
            }
        }

        // Demand-driven body checking (`spec/check.md`, CK13): seed the worklist with every entry-package function,
        // exported function, constant/default reference, vtable entry, allocator hook, and blocking-extern shim.
        let n_fns = self.fn_items.len();
        let mut checked_fns: HashMap<usize, tir::Function> = HashMap::default();
        let mut used_clean_fns = Vec::new();
        let mut used_frozen = Vec::new();
        let mut library_failed: Vec<usize> = Vec::new();
        let mut demand = DemandWalker::new(&self.globals, n_fns);

        for i in self.start.func..n_fns {
            let item = &self.fn_items[i];
            // A library round checks every body that has code, as the build of any program could need it (CL11).
            if self.on_demand_fns.contains(&i) {
                continue;
            }
            if self.is_root_module(item.module) || (self.library && !item.symbolic) {
                demand.enqueue(tir::FuncId(i));
            }
        }
        // A program defines the C symbols of the packages it uses; a library, those of its own package.
        let reached = self.globals.reached_packages();
        for &(id, _) in &self.export_srcs {
            let package = self.globals.package_of(self.fn_items[id.0].module);
            if self.fn_items[id.0].is_exported && (self.library || self.library_program.is_some() || reached[package]) {
                demand.enqueue(id);
            }
        }
        if let Some(layer) = self.library_program {
            for (i, _) in self.frozen_in.iter().enumerate().filter(|&(_, &owner)| owner == layer as u32) {
                demand.enqueue(tir::FuncId(i));
            }
            // Code generation gives the library's loops their safepoints, whatever the library itself calls.
            self.task_poll.into_iter().for_each(|poll| demand.enqueue(poll));
        }
        // Anything referenced by a checked constant or default-argument constant is reachable.
        for (i, maybe_c) in consts.iter().enumerate() {
            if maybe_c.is_none()
                && let Some((fns, adts)) = self.clean_const_deps.get(i).and_then(Option::as_ref)
            {
                demand.replay(fns, adts);
                continue;
            }
            let c = match maybe_c {
                Some(c) => c,
                None => self.clean_consts[i].as_ref().expect("clean const slot"),
            };
            if maybe_c.is_none() && i < self.clean_const_deps.len() {
                demand.start_recording();
                for local in &c.locals {
                    demand.note_ty(&local.ty);
                }
                demand.expr(&c.value);
                self.clean_const_deps[i] = Some(demand.take_recording());
            } else {
                for local in &c.locals {
                    demand.note_ty(&local.ty);
                }
                demand.expr(&c.value);
            }
        }
        // Closures created while checking constants are walked as well. A frozen closure is walked through the body
        // that creates it, whose recorded edges include the closure's.
        let mut walked_closures = self.frozen_closures.len();
        {
            let borrowed = closures.borrow();
            while walked_closures < borrowed.len() {
                demand.walk_function(&borrowed[walked_closures].func);
                walked_closures += 1;
            }
        }
        if self.globals.externs.iter().any(|e| e.blocking)
            && let Some(shim) = self.offload_shim
        {
            demand.enqueue(shim);
        }
        let mut walked_vtables = 0usize;
        let mut walked_allocators = 0usize;
        demand.drain_registries(&mut walked_vtables, &mut walked_allocators);

        while let Some(i) = demand.worklist.pop_front() {
            if cache.cancelled() {
                return None;
            }
            if self.is_frozen(i)
                && let Some(frozen) = &self.frozen[i]
            {
                demand.replay(&frozen.direct_fns, &frozen.direct_adts);
                used_frozen.push(i);
                demand.drain_registries(&mut walked_vtables, &mut walked_allocators);
                continue;
            }
            let item = &self.fn_items[i];
            self.codegen_calls(item).for_each(|poll| demand.enqueue(poll));
            let sink_len = if item.symbolic { 0 } else { closures.borrow().len() };
            if let Some(cached) = self.clean_bodies.get(&i)
                && cached.opaque_epoch == self.opaque_epoch
                && (cached.closures.is_empty() || cached.closure_base == sink_len)
            {
                if let Some(key) = cached.key {
                    fn_keys.insert(i, key);
                }
                if !item.symbolic {
                    if !cached.closures.is_empty() {
                        closures.borrow_mut().extend(cached.closures.iter().cloned());
                        note_closures(&mut closure_keys, cached.key, sink_len, closures.borrow().len());
                    }
                    demand.replay(&cached.direct_fns, &cached.direct_adts);
                    let borrowed = closures.borrow();
                    let facts = cache.facts(cached.key);
                    walked_closures = demand.walk_closures(&borrowed, walked_closures, facts.as_deref());
                }
                cache.record_std_cache_hit();
                used_clean_fns.push(i);
                demand.drain_registries(&mut walked_vtables, &mut walked_allocators);
                continue;
            }
            // A symbolic function has no code, so its closures must not reach the program.
            let sink = if item.symbolic { Rc::new(RefCell::new(Vec::new())) } else { closures.clone() };
            // A library round keeps each body's diagnostics apart: a body that does not check is not frozen, and a
            // later round checks it again if a program reaches it (`spec/ctlib.md`, CL11).
            let mut scratch = Diagnostics::default();
            let body_diags: &mut Diagnostics = if self.library { &mut scratch } else { &mut *diags };
            let mark = Mark::take(&self.globals, body_diags, sink_len);
            let live = |diags: &mut Diagnostics| {
                Value::Function(check_function(
                    &self.globals,
                    item,
                    &self.globals.sigs[i],
                    sink.clone(),
                    self.sources,
                    diags,
                ))
            };
            // A declaration that is only found by name has no body to check and nothing to remember.
            let (value, key) = if item.check_body {
                let key = self.item_key(item);
                let value = cache.run(&mut pass, &self.globals, &key, body_diags, &sink, live);
                (value, pass.last)
            } else {
                (live(body_diags), None)
            };
            if let Some(key) = key {
                fn_keys.insert(i, key);
                if !item.symbolic {
                    note_closures(&mut closure_keys, Some(key), sink_len, closures.borrow().len());
                }
            }
            let Value::Function(mut f) = value else { unreachable!("a function produces a function") };
            // A body taken from the cache comes with what there is to know about it, so its code is not read.
            let facts = cache.facts(key).or_else(|| {
                cache.note_facts(key, || {
                    let mut recorder = DemandWalker::new(&self.globals, 0);
                    let made = if item.symbolic { 0..0 } else { sink_len..closures.borrow().len() };
                    Facts {
                        reaches: if item.symbolic { Default::default() } else { recorder.reached_by(&f) },
                        closures: (closures.borrow()[made].iter())
                            .map(|c| (recorder.reached_by(&c.func), tir::visit::has_const_conds(&c.func.body)))
                            .collect(),
                        has_error: fn_has_error(&f),
                        const_conds: tir::visit::has_const_conds(&f.body),
                    }
                })
            });
            let has_error = match &facts {
                Some(facts) => {
                    f.no_const_conds = !facts.const_conds;
                    if !item.symbolic {
                        for (c, (_, const_conds)) in closures.borrow_mut()[sink_len..].iter_mut().zip(&facts.closures) {
                            c.func.no_const_conds = !const_conds;
                        }
                    }
                    facts.has_error
                }
                None => fn_has_error(&f),
            };
            if self.library && (!body_diags.is_empty() || has_error) {
                library_failed.push(i);
            }
            if !item.symbolic {
                let (direct_fns, direct_adts) = match &facts {
                    Some(facts) => {
                        demand.replay(&facts.reaches.0, &facts.reaches.1);
                        facts.reaches.clone()
                    }
                    None => {
                        demand.start_recording();
                        demand.walk_function(&f);
                        demand.take_recording()
                    }
                };
                let borrowed = closures.borrow();
                walked_closures = demand.walk_closures(&borrowed, walked_closures, facts.as_deref());
                drop(borrowed);
                if item.check_body && mark.registries_and_diags_unchanged(&self.globals, body_diags) && !has_error {
                    let added_closures = closures.borrow()[sink_len..].to_vec();
                    let body = crate::session::CleanBody {
                        func: f,
                        key,
                        closures: added_closures,
                        closure_base: sink_len,
                        opaque_epoch: self.opaque_epoch,
                        direct_fns,
                        direct_adts,
                    };
                    self.clean_bodies.insert(i, body);
                    used_clean_fns.push(i);
                } else {
                    checked_fns.insert(i, f);
                }
            } else {
                if item.check_body && mark.registries_and_diags_unchanged(&self.globals, body_diags) && !has_error {
                    let body = crate::session::CleanBody {
                        func: f,
                        key,
                        closures: Vec::new(),
                        closure_base: sink_len,
                        opaque_epoch: self.opaque_epoch,
                        direct_fns: Vec::new(),
                        direct_adts: Vec::new(),
                    };
                    self.clean_bodies.insert(i, body);
                    used_clean_fns.push(i);
                } else {
                    checked_fns.insert(i, f);
                }
            }
            demand.drain_registries(&mut walked_vtables, &mut walked_allocators);
        }

        self.library_failed = library_failed;
        cache.end_pass(&pass, fn_keys, closure_keys);
        let closures = match Rc::try_unwrap(closures) {
            Ok(cell) => cell.into_inner(),
            // Every `FnCx` that received a clone has been dropped by now.
            Err(_) => unreachable!("every closure sink was dropped"),
        };
        Some(CheckedBodies { fns: checked_fns, used_clean_fns, used_frozen, consts, closures })
    }

    /// Whether an earlier round froze the body of function `i`.
    fn is_frozen(&self, i: usize) -> bool {
        self.frozen_in.get(i).is_some_and(|&layer| layer != NOT_FROZEN)
    }

    /// The functions code generation calls itself once `item` is in the program: safepoints, when tasks run.
    fn codegen_calls(&self, item: &FnItem<'_>) -> impl Iterator<Item = tir::FuncId> + use<> {
        self.task_poll.filter(|_| item.name == "std.task.worker_main").into_iter()
    }

    /// Materializes the final function and constant vectors after `settle` finishes, moving clean entries without
    /// cloning them. The functions of earlier rounds that the program does not reach are left to be made from their
    /// headers (`spec/ctlib.md`, CL12).
    pub(crate) fn materialize_bodies(
        &mut self,
        mut checked: CheckedBodies,
    ) -> (tir::LazyVec<'static, tir::Function>, Vec<tir::Const>, Vec<tir::Closure>) {
        let headers = self.fn_headers.clone();
        let mut functions = tir::LazyVec::new(headers.len(), Rc::new(move |i| headers[i].function()));
        for i in functions.len()..self.fn_items.len() {
            functions.push(match checked.fns.remove(&i) {
                Some(f) => f,
                None => self.header(i).function(),
            });
        }
        for (i, f) in checked.fns {
            functions.set(i, f);
        }
        for i in checked.used_clean_fns {
            if let Some(cached) = self.clean_bodies.remove(&i) {
                functions.set(i, cached.func);
            }
        }
        // A package the program has only because of the bundle of the official packages defines no C symbol in it
        // (`spec/ctlib.md`, CL17).
        if !self.library && self.library_program.is_none() {
            let reached = self.globals.reached_packages();
            for &(id, _) in &self.export_srcs {
                if !reached[self.globals.package_of(self.fn_items[id.0].module)] {
                    let mut function = self.header(id.0).function();
                    function.exported = false;
                    functions.set(id.0, function);
                }
            }
        }
        let mut consts: Vec<tir::Const> = checked
            .consts
            .into_iter()
            .enumerate()
            .map(|(i, maybe)| match maybe {
                Some(c) => c,
                None => self.clean_consts[i].take().expect("clean const slot"),
            })
            .collect();
        let mut closures = checked.closures;
        // A library round leaves what earlier rounds froze as it is, for the rounds after it.
        if !self.library {
            self.strip_unused_frozen_closures(&checked.used_frozen, &consts, &mut closures);
            // Specialize only the finished program (including an archive's program), never the state we freeze.
            let mut strip = StripTraces(&self.globals);
            if !self.traces {
                for (_, f) in functions.made_mut() {
                    strip.block(&mut f.body);
                }
                for c in &mut closures {
                    strip.block(&mut c.func.body);
                }
                for c in &mut consts {
                    strip.expr(&mut c.value);
                }
            }
            for i in checked.used_frozen {
                if let Some(mut frozen) = self.frozen[i].take() {
                    // Do not decode a lazy body just to find out it has no trace sites.
                    if !self.traces && frozen.direct_fns.iter().any(|&id| strip.is_helper(id)) {
                        strip.block(&mut frozen.func.body);
                    }
                    functions.set(i, *frozen.func);
                }
            }
        }
        (functions, consts, closures)
    }

    fn header(&self, i: usize) -> FnHeader {
        let item = &self.fn_items[i];
        FnHeader {
            name: item.name.clone(),
            span: item.decl.span,
            symbolic: item.symbolic,
            exported: item.is_exported,
            internal: item.decl.is_priv && self.globals.std_modules.contains(&item.module),
        }
    }

    /// Empties the closures of the frozen bodies the program does not reach (`spec/ctlib.md`, CL11). They keep their
    /// ids, so the closures after them do not move, but lose their captures and body: a capture's type may own a
    /// destructor nothing else reaches, and code generation builds a record destructor for every closure.
    fn strip_unused_frozen_closures(
        &self,
        used_frozen: &[usize],
        consts: &[tir::Const],
        closures: &mut [tir::Closure],
    ) {
        let n = self.frozen_closures.len().min(closures.len());
        if n == 0 {
            return;
        }
        let mut reached = vec![false; n];
        let mut stack: Vec<usize> = Vec::new();
        for &i in used_frozen {
            if let Some(frozen) = &self.frozen[i] {
                stack.extend(frozen.closures.iter().copied());
            }
        }
        for c in consts {
            stack.extend(closure_ids_in_expr(&c.value));
        }
        while let Some(c) = stack.pop() {
            if c < n && !reached[c] {
                reached[c] = true;
                stack.extend(closure_ids(&closures[c].func.body));
            }
        }
        for (c, closure) in closures[..n].iter_mut().enumerate() {
            if !reached[c] {
                closure.captures.clear();
                let f = &mut closure.func;
                f.params.clear();
                f.code = tir::Code::empty(f.span).into();
                f.body_checked = false;
            }
        }
    }

    /// Keeps the bodies a library round checked, so later rounds reuse them (`spec/ctlib.md`, CL11). Each body keeps
    /// the functions and types it reaches, its closures' included, so a later round's demand walk replays them.
    ///
    /// The checked constants are kept too. A default argument's constant becomes a hidden constant of its own, so
    /// its id stays where it is when a later round declares more constants: a default's id otherwise follows every
    /// declared constant.
    pub(crate) fn freeze(
        &mut self,
        functions: tir::LazyVec<'static, tir::Function>,
        consts: Vec<tir::Const>,
        closures: Vec<tir::Closure>,
    ) {
        for d in std::mem::take(&mut self.default_consts) {
            let item = &self.fn_items[d.func_id];
            let module = item.module;
            let ty = item
                .decl
                .params
                .iter()
                .find(|p| p.default.as_ref().is_some_and(|e| e.span == d.default.span))
                .and_then(|p| match &p.kind {
                    ast::ParamKind::Named { ty, .. } => Some(ty.clone()),
                    ast::ParamKind::SelfParam => None,
                })
                .expect("a default belongs to a named parameter");
            let name = format!("#default.{}.{}", item.name, d.param_name);
            let decl: &'static ast::ConstDecl = Box::leak(Box::new(ast::ConstDecl {
                is_priv: true,
                kind: ast::ConstKind::Const,
                name: ast::Ident { name: name.clone(), span: d.default.span },
                ty,
                value: d.default.clone(),
                span: d.default.span,
            }));
            let id = self.push_hidden_const(decl, name, module);
            self.globals.const_tys[id.0] = self.globals.sigs[d.func_id].params[d.param_idx].ty.clone();
        }
        debug_assert_eq!(self.const_decls.len(), consts.len());
        self.const_clean = vec![true; self.const_decls.len()];
        self.clean_consts = consts.into_iter().map(Some).collect();
        let first = self.start.func;
        let mut demand = DemandWalker::new(&self.globals, functions.len());
        let mut frozen = Vec::with_capacity(functions.len() - first);
        let failed: HashSet<usize> = self.library_failed.iter().copied().collect();
        for (i, mut f) in functions.into_made().skip_while(|&(i, _)| i < first) {
            if !f.body_checked || f.symbolic || failed.contains(&i) {
                frozen.push(None);
                continue;
            }
            demand.start_recording();
            demand.walk_function(&f);
            let mut stack = closure_ids(&f.body);
            let mut seen: HashSet<usize> = HashSet::default();
            while let Some(c) = stack.pop() {
                if seen.insert(c) {
                    demand.walk_function(&closures[c].func);
                    stack.extend(closure_ids(&closures[c].func.body));
                }
            }
            self.codegen_calls(&self.fn_items[i]).for_each(|poll| demand.enqueue(poll));
            let (direct_fns, direct_adts) = demand.take_recording();
            let own_closures = closure_ids(&f.body);
            settle_function(&mut f);
            frozen.push(Some(crate::session::FrozenBody {
                func: Box::new(f),
                direct_fns,
                direct_adts,
                closures: own_closures,
            }));
        }
        self.thaw_callers(&mut frozen);
        let layer = self.library_keys.len() as u32;
        for body in frozen {
            self.frozen_in.push(if body.is_some() { layer } else { NOT_FROZEN });
            self.fn_headers.push(self.header(self.frozen.len()));
            self.frozen.push(body);
        }
        debug_assert_eq!(self.frozen.len(), self.fn_items.len());
        self.frozen_closures = closures;
        self.frozen_closures.iter_mut().for_each(|c| settle_function(&mut c.func));
        // Every clean body is frozen now, or did not check.
        self.clean_bodies.clear();
    }

    /// Drops from `frozen`, the bodies of this round's functions, every one that can reach a function that did not
    /// check, so the kept bodies need no other: the program of the libraries alone (`spec/ctlib.md`, CL14) is made of
    /// them. `std` has such bodies, the helpers of its tests.
    fn thaw_callers(&self, frozen: &mut [Option<crate::session::FrozenBody>]) {
        let first = self.start.func;
        let mut callers: HashMap<usize, Vec<usize>> = HashMap::default();
        // An earlier round already left out the callers of what did not check in it.
        let mut stack = self.library_failed.clone();
        for (i, body) in frozen.iter().enumerate() {
            let Some(body) = body else { continue };
            let mut demand = DemandWalker::new(&self.globals, self.fn_items.len());
            demand.replay(&body.direct_fns, &body.direct_adts);
            for callee in demand.worklist {
                callers.entry(callee).or_default().push(i);
                if callee < first && !self.is_frozen(callee) && !self.fn_items[callee].symbolic {
                    stack.push(callee);
                }
            }
        }
        while let Some(i) = stack.pop() {
            for caller in callers.remove(&i).unwrap_or_default() {
                if frozen[caller].take().is_some() {
                    stack.push(first + caller);
                }
            }
        }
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
    /// instances are named by their type arguments, so this identifies the instances exactly; the keys of the
    /// libraries the round starts from stand for theirs.
    fn instance_fingerprint(&self) -> crate::cache::Fp {
        let mut h = Fingerprinter::new();
        self.library_keys.hash(&mut h);
        (self.start.func..self.fn_items.len()).for_each(|i| self.fn_items[i].name.hash(&mut h));
        self.globals.structs.iter_from(self.start.strukt).for_each(|(_, s)| s.name.hash(&mut h));
        self.globals.enums.iter_from(self.start.enumeration).for_each(|(_, e)| e.name.hash(&mut h));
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

/// Records what a program on top of the library need not do again for a body of it.
fn settle_function(f: &mut tir::Function) {
    f.memory_checked = true;
    f.no_const_conds = !tir::visit::has_const_conds(&f.body);
}

/// Lower the private calls emitted by `FnCx::trace_call` for a build without traces. Creation still boxes its
/// argument, and propagation passes the same owned error through; only the location literals disappear.
struct StripTraces<'a>(&'a Globals);

impl StripTraces<'_> {
    fn is_helper(&self, id: tir::FuncId) -> bool {
        Some(id) == self.0.error_at || Some(id) == self.0.error_frame
    }
}

impl VisitMut for StripTraces<'_> {
    fn expr(&mut self, e: &mut tir::Expr) {
        tir::visit::walk_expr_mut(self, e);
        let tir::ExprKind::Call(id, args, order) = &mut e.kind else { return };
        // All four generated location literals share the whole call's span, unlike explicit arguments in std.
        // The snapshot codec remaps their file ids and offsets together with the call.
        if !self.is_helper(*id) || !order.is_empty() || args.len() != 5 || args[1..].iter().any(|a| a.span != e.span) {
            return;
        }
        if Some(*id) == self.0.error_frame {
            *e = args.swap_remove(0);
        } else if let Some(plain) = self.0.error_plain {
            *id = plain;
            args.truncate(1);
        }
    }
}

/// Discovers dependency functions reachable from checked bodies (`spec/check.md`, CK13), mirroring codegen's
/// reachability walker (`carrot_codegen::emit::reach`) plus compile-time `ConstCond` expressions.
struct DemandWalker<'a> {
    globals: &'a Globals,
    queued: Vec<bool>,
    worklist: VecDeque<usize>,
    seen_types: HashSet<(bool, usize)>,
    rec_fns: Option<Vec<tir::FuncId>>,
    rec_adts: Option<Vec<(bool, usize)>>,
}

impl<'a> DemandWalker<'a> {
    fn new(globals: &'a Globals, n_fns: usize) -> Self {
        DemandWalker {
            globals,
            queued: vec![false; n_fns],
            worklist: VecDeque::new(),
            seen_types: HashSet::default(),
            rec_fns: None,
            rec_adts: None,
        }
    }

    fn start_recording(&mut self) {
        self.rec_fns = Some(Vec::new());
        self.rec_adts = Some(Vec::new());
    }

    fn take_recording(&mut self) -> (Vec<tir::FuncId>, Vec<(bool, usize)>) {
        (self.rec_fns.take().unwrap_or_default(), self.rec_adts.take().unwrap_or_default())
    }

    /// What `f` reaches, without asking for it.
    fn reached_by(&mut self, f: &tir::Function) -> Reaches {
        self.start_recording();
        self.walk_function(f);
        self.take_recording()
    }

    /// Asks for what the closures from `first` on reach, which are the ones a body just added: `facts` are the body's.
    /// Returns how many closures there are.
    fn walk_closures(&mut self, closures: &[tir::Closure], first: usize, facts: Option<&Facts>) -> usize {
        match facts.filter(|facts| facts.closures.len() == closures.len() - first) {
            Some(facts) => facts.closures.iter().for_each(|((fns, adts), _)| self.replay(fns, adts)),
            None => closures[first..].iter().for_each(|c| self.walk_function(&c.func)),
        }
        closures.len()
    }

    fn replay(&mut self, fns: &[tir::FuncId], adts: &[(bool, usize)]) {
        for &id in fns {
            self.enqueue(id);
        }
        for &(is_enum, id) in adts {
            self.note_adt(is_enum, id);
        }
    }

    fn enqueue(&mut self, id: tir::FuncId) {
        if let Some(rec) = &mut self.rec_fns {
            rec.push(id);
        }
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
                if let Some(rec) = &mut self.rec_adts {
                    rec.push((is_enum, a.id));
                }
                self.note_adt(is_enum, a.id);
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

    fn note_adt(&mut self, is_enum: bool, id: usize) {
        if !self.seen_types.insert((is_enum, id)) {
            return;
        }
        let (drop_method, derives, fields): (Option<tir::FuncId>, &tir::Derives, Vec<&tir::Ty>) = if is_enum {
            let e = &self.globals.enums[id];
            (e.drop_method, &e.derives, e.variants.iter().flat_map(|v| v.fields.iter().map(|f| &f.ty)).collect())
        } else {
            let s = &self.globals.structs[id];
            (s.drop_method, &s.derives, s.fields.iter().map(|f| &f.ty).collect())
        };
        if let Some(d) = drop_method {
            self.enqueue(d);
        }
        if let Some(c) = derives.clone_method {
            self.enqueue(c);
        }
        let key = (is_enum, id);
        if !derives.eq
            && let Some(eq) = self.globals.methods.func(key, "eq")
        {
            self.enqueue(eq);
        }
        if !derives.ord
            && let Some(lt) = self.globals.methods.func(key, "lt")
        {
            self.enqueue(lt);
        }
        if !derives.clone
            && let Some(c) = self.globals.methods.func(key, "clone")
        {
            self.enqueue(c);
        }
        if !derives.hash
            && let Some(h) = self.globals.methods.func(key, "hash_from")
        {
            self.enqueue(h);
        }
        for f in fields {
            self.note_ty(f);
        }
    }

    fn expr(&mut self, e: &tir::Expr) {
        use tir::ExprKind as K;
        self.note_ty(&e.ty);
        match &e.kind {
            K::Call(f, args, _) => {
                self.enqueue(*f);
                // A checked conversion may become a plain one in the final program. Record both dependencies,
                // including in the edges replayed from a frozen library body.
                if Some(*f) == self.globals.error_at
                    && let Some(plain) = self.globals.error_plain
                {
                    self.enqueue(plain);
                }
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
            K::ConstCond(inner) | K::ConstAssert { cond: inner, .. } => self.expr(inner),
            K::StringAsStr(inner)
            | K::Unary(_, inner)
            | K::Cast(inner)
            | K::Deref(inner)
            | K::PtrDeref(inner)
            | K::DerefRef(inner)
            | K::Field(inner, _) => self.expr(inner),
            K::Assign(a, b)
            | K::CompoundAssign(_, a, b)
            | K::OpAssign(_, a, b)
            | K::Binary(_, a, b)
            | K::Index(a, b) => {
                self.expr(a);
                self.expr(b);
            }
            K::Range { lo, hi, .. } => {
                self.expr(lo);
                self.expr(hi);
            }
            K::Ref { place, .. } | K::AnyView { place, .. } => self.expr(place),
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

struct ErrorTyFinder {
    found: bool,
}

impl tir::visit::Visit for ErrorTyFinder {
    fn expr(&mut self, e: &tir::Expr) {
        if self.found {
            return;
        }
        if crate::resolve::ty_has_error(&e.ty) {
            self.found = true;
            return;
        }
        tir::visit::walk_expr(self, e);
    }
}

fn const_has_error(c: &tir::Const) -> bool {
    if c.locals.iter().any(|l| crate::resolve::ty_has_error(&l.ty)) {
        return true;
    }
    let mut finder = ErrorTyFinder { found: false };
    tir::visit::Visit::expr(&mut finder, &c.value);
    finder.found
}

fn fn_has_error(f: &tir::Function) -> bool {
    if crate::resolve::ty_has_error(&f.ret) || f.locals.iter().any(|l| crate::resolve::ty_has_error(&l.ty)) {
        return true;
    }
    let mut finder = ErrorTyFinder { found: false };
    tir::visit::Visit::block(&mut finder, &f.body);
    finder.found
}

/// Collects the closures an expression or block creates directly (not those its closures create).
struct ClosureFinder(Vec<usize>);

impl tir::visit::Visit for ClosureFinder {
    fn expr(&mut self, e: &tir::Expr) {
        if let tir::ExprKind::Closure { closure, .. } = &e.kind {
            self.0.push(*closure);
        }
        tir::visit::walk_expr(self, e);
    }
}

/// The closures an expression creates directly.
fn closure_ids_in_expr(e: &tir::Expr) -> Vec<usize> {
    let mut finder = ClosureFinder(Vec::new());
    tir::visit::walk_expr(&mut finder, e);
    finder.0
}

/// The closures a block creates directly.
pub(crate) fn closure_ids(b: &tir::Block) -> Vec<usize> {
    let mut finder = ClosureFinder(Vec::new());
    tir::visit::walk_block(&mut finder, b);
    finder.0
}

#[cfg(test)]
mod tests {
    use crate::{Edition, EntryMode, Module, Package, check};
    use carrot_diag::{Diagnostics, SourceMap};

    #[test]
    fn lowering_trace_calls_keeps_the_value_and_leaves_explicit_calls_alone() {
        use carrot_diag::{FileId, Span};
        use carrot_tir::visit::VisitMut;
        use carrot_tir::{Expr, ExprKind, FuncId, Ty};

        let globals = crate::globals::Globals {
            error_at: Some(FuncId(1)),
            error_plain: Some(FuncId(2)),
            error_frame: Some(FuncId(3)),
            ..Default::default()
        };
        let span = Span::new(FileId(0), 0, 20);
        let value = Expr { kind: ExprKind::Unit, ty: Ty::Unit, span };
        let call = |id, arg: Expr, location| {
            let mut args = vec![arg];
            args.extend(vec![Expr { span: location, ..value.clone() }; 4]);
            Expr { kind: ExprKind::Call(FuncId(id), args, Vec::new()), ty: Ty::Unit, span }
        };
        let mut strip = super::StripTraces(&globals);
        let mut generated = call(3, call(1, value.clone(), span), span);
        strip.expr(&mut generated);
        let ExprKind::Call(FuncId(2), args, _) = generated.kind else { panic!("expected a plain conversion") };
        assert_eq!(args.len(), 1);
        assert!(matches!(args[0].kind, ExprKind::Unit));

        let mut explicit = call(3, value.clone(), Span::new(FileId(0), 6, 9));
        strip.expr(&mut explicit);
        assert!(matches!(explicit.kind, ExprKind::Call(FuncId(3), _, _)));
    }

    fn check_with_dep(dep_src: &str, app_src: &str, dep_as_root: bool) -> (carrot_tir::Program, Diagnostics) {
        let mut sources = SourceMap::default();
        let dep_id = sources.add("dep/src/lib.ct".to_string(), dep_src.to_string());
        let app_id = sources.add("app/src/main.ct".to_string(), app_src.to_string());
        let mut diags = Diagnostics::default();
        let dep_ast = carrot_syntax::parse(dep_id, dep_src, &mut diags);
        let app_ast = carrot_syntax::parse(app_id, app_src, &mut diags);
        assert!(!diags.has_errors(), "test inputs should parse cleanly");
        let packages = if dep_as_root {
            vec![Package {
                name: "dep".to_string(),
                is_root: true,
                edition: Edition::E2024,
                deps: Vec::new(),
                root_module: Some(0),
                official: Vec::new(),
                library: crate::library::Library::No,
                content: None,
                link_libs: Vec::new(),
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
                    library: crate::library::Library::No,
                    content: None,
                    link_libs: Vec::new(),
                    modules: vec![Module { file: dep_id, path: vec!["lib".to_string()], ast: &dep_ast }],
                },
                Package {
                    name: "app".to_string(),
                    is_root: true,
                    edition: Edition::E2024,
                    deps: vec![("dep".to_string(), 0)],
                    root_module: Some(0),
                    official: Vec::new(),
                    library: crate::library::Library::No,
                    content: None,
                    link_libs: Vec::new(),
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
