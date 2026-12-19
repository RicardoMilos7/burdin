//! Reachability: which functions a program can actually run.
//!
//! The program carries every function the checker saw, including the whole embedded standard library. A function
//! nothing can reach never runs, so its body is not emitted: the module keeps a declaration (so a call from another
//! unreachable body still type-checks) and a body that is just `unreachable`. That keeps a program's IR — and its
//! binary — proportional to what the program uses, which the code-generation checks rely on when they count drop
//! flags and bounds checks.
//!
//! The roots are `main`, the `test` and `bench` blocks, and the exported (`extern "C" fn`) functions. Everything they
//! call is reachable as well, and so are the functions no expression names: the entries of a vtable a reachable body
//! makes, and the `Drop`, comparison, and allocator functions of a type one mentions. So is every closure body a
//! reachable body creates: a closure inside a function nothing reaches is dead code too, which keeps the scheduler of
//! `std.task` out of a program that starts no task.

use crate::LibraryCode;
use crate::emit::Codegen;
use crate::emit::library_code::Selection;
use carrot_tir as tir;
use std::collections::{BTreeSet, HashMap, HashSet};

/// What the program can reach: flags indexed like `program.functions` and `program.closures`.
#[derive(Clone)]
pub(crate) struct Reach {
    pub(crate) functions: Vec<bool>,
    pub(crate) closures: Vec<bool>,
    pub(crate) task_safepoint: Option<usize>,
}

/// The function with this name, among those the program can use.
fn find(program: &tir::Program, name: &str) -> Option<usize> {
    program.functions.made().find(|(_, f)| f.name == name).map(|(i, _)| i)
}

impl Selection<'_> {
    /// What the program's own bodies reach, without entering any body an archive defines. This chooses a bounded
    /// first layer of library inliner copies, independently of the final reachability through those copies.
    pub(crate) fn reachable_without_library_bodies(&self) -> Reach {
        self.reachable_from(self.owned)
    }

    /// Reachability through the bodies already selected for the inliner, without roots added for the scheduler.
    pub(crate) fn reachable_with_imports(&self) -> Reach {
        let leaves: Vec<bool> = (0..self.program.functions.len()).map(|i| self.is_library_leaf(i)).collect();
        self.reachable_from(&leaves)
    }

    /// The functions and closure bodies the program can reach.
    pub(crate) fn reachable(&self) -> Reach {
        // The poll is inserted when the scheduler can run at all, which a walk that stops at the library's functions
        // would not see.
        let stopped = self.reachable_with_imports();
        match self.library_code {
            LibraryCode::Link if self.worker_checked() => {
                Reach { task_safepoint: self.reachable_from(&[]).task_safepoint, ..stopped }
            }
            // Any program may run tasks, so the code of every library polls, as that of the first does.
            LibraryCode::Build { layer: 1.., .. } => {
                let poll = find(self.program, "std.task.yield_if_needed");
                Reach { task_safepoint: poll.filter(|&i| self.owned[i]), ..stopped }
            }
            _ => stopped,
        }
    }

    /// Whether the program can start the scheduler of `std.task`, through the bodies of its libraries included.
    pub(crate) fn reaches_task_worker(&self) -> bool {
        self.worker_checked() && self.reachable_from(&[]).task_safepoint.is_some()
    }

    /// Whether the checker found a path to the task worker. Without one its body was never made.
    fn worker_checked(&self) -> bool {
        self.program.functions.made().any(|(_, f)| f.name == "std.task.worker_main" && f.body_checked)
    }

    /// [`Codegen::reachable`], without entering the bodies of the functions flagged in `leaves`.
    fn reachable_from(&self, leaves: &[bool]) -> Reach {
        let program = self.program;
        let mut reachable = vec![false; program.functions.len()];
        let mut closures_reached = vec![false; program.closures.len()];
        let mut pending: Vec<usize> = Vec::new();
        // The library archive holds what the libraries' public functions reach (`spec/ctlib.md`, CL14). A private
        // function they do not reach may be another platform's, and name C functions this one lacks.
        if matches!(self.library_code, LibraryCode::Build { .. }) {
            for i in 0..program.functions.len() {
                if self.is_own_library_function(i) && program.precompiled.as_ref().is_some_and(|p| !p.private[i]) {
                    mark(tir::FuncId(i), &mut reachable, &mut pending);
                }
            }
        }
        if let Some(main) = program.main {
            mark(main, &mut reachable, &mut pending);
        }
        // The static initializer runs before `main` (`spec/globals.md`, GL1), so it is reachable with it.
        if let Some(init) = program.static_init
            && !matches!(self.library_code, LibraryCode::Build { .. })
        {
            mark(init, &mut reachable, &mut pending);
        }
        // A library's artifact holds none of its test, bench, or fuzz blocks (`spec/library.md`, LB6).
        if !self.library {
            for test in &program.tests {
                mark(test.func, &mut reachable, &mut pending);
            }
            for hook in &program.test_hooks {
                mark(hook.func, &mut reachable, &mut pending);
            }
            // The bench dispatcher calls each bench the same way (`spec/bench.md`, BN4).
            for bench in &program.benches {
                mark(bench.func, &mut reachable, &mut pending);
            }
            // The test dispatcher replays every fuzz target; a fuzz build's entry point calls its own.
            for fuzz in &program.fuzzes {
                mark(fuzz.func, &mut reachable, &mut pending);
            }
        }
        for (i, f) in program.functions.made() {
            if f.exported && !matches!(self.library_code, LibraryCode::Build { .. }) {
                mark(tir::FuncId(i), &mut reachable, &mut pending);
            }
        }
        // A `Drop` implementation is reached when any reachable body mentions its type (see `Walker::note_ty`),
        // keeping unused std types' destructors out of small programs (issue #1119). So are the functions of an
        // allocator, and those of a vtable when a reachable body makes one: the program lists the vtables and the
        // allocators of everything the libraries hold (`spec/ctlib.md`, CL11), not only what it uses.
        // A `blocking` extern call goes through the standard library's offload shim, which no expression names
        // (`spec/io.md`, IO4). It is only rooted when the program actually declares one.
        if program.externs.iter().any(|e| e.blocking)
            && let Some(shim) = find(program, "std.reactor.offload_blocking")
        {
            mark(tir::FuncId(shim), &mut reachable, &mut pending);
        }
        let mut seen: HashSet<(bool, usize)> = HashSet::new();
        let mut calls: Vec<tir::FuncId> = Vec::new();
        let mut closures: Vec<usize> = Vec::new();
        let mut pending_closures: Vec<usize> = Vec::new();
        let mut task_safepoint = None;
        loop {
            if let Some(i) = pending.pop() {
                if leaves.get(i).copied().unwrap_or(false) {
                    continue;
                }
                let f = &program.functions[i];
                if f.name == "std.task.worker_main"
                    && let Some(poll) = find(program, "std.task.yield_if_needed")
                {
                    task_safepoint = Some(poll);
                    mark(tir::FuncId(poll), &mut reachable, &mut pending);
                }
                refs_in(program, &f.locals, &f.body, &mut calls, &mut closures, &mut seen);
            } else if let Some(c) = pending_closures.pop() {
                let f = &program.closures[c].func;
                refs_in(program, &f.locals, &f.body, &mut calls, &mut closures, &mut seen);
            } else {
                break;
            }
            for id in calls.drain(..) {
                mark(id, &mut reachable, &mut pending);
            }
            for c in closures.drain(..) {
                if !closures_reached[c] {
                    closures_reached[c] = true;
                    pending_closures.push(c);
                }
            }
        }
        Reach { functions: reachable, closures: closures_reached, task_safepoint }
    }
}

impl Codegen<'_, '_> {
    /// The functions and closure bodies the program can reach.
    pub(super) fn reachable(&self) -> Reach {
        self.selection().reachable()
    }

    /// Whether the program can start the scheduler of `std.task`, through the bodies of its libraries included.
    pub(crate) fn reaches_task_worker(&self) -> bool {
        self.selection().reaches_task_worker()
    }
}

/// For each function of `names`, the others of `names` that it uses, as indices of `names`: directly, or through
/// functions and closures that have no name there.
pub(crate) fn uses_among(program: &tir::Program, names: &[String]) -> Vec<Vec<usize>> {
    let places: HashMap<&str, usize> = names.iter().enumerate().map(|(i, name)| (name.as_str(), i)).collect();
    let place = |id: tir::FuncId| places.get(program.functions[id.0].name.as_str()).copied();
    let mut uses = vec![Vec::new(); names.len()];
    for (i, f) in program.functions.made().filter(|(_, f)| f.body_checked) {
        let Some(from) = place(tir::FuncId(i)) else { continue };
        let (mut calls, mut closures, mut seen) = (Vec::new(), Vec::new(), HashSet::new());
        let (mut entered, mut entered_closures) = (HashSet::from([i]), HashSet::new());
        let mut found = BTreeSet::new();
        refs_in(program, &f.locals, &f.body, &mut calls, &mut closures, &mut seen);
        loop {
            let body = if let Some(id) = calls.pop() {
                if let Some(to) = place(id) {
                    found.insert(to);
                    continue;
                }
                if !entered.insert(id.0) {
                    continue;
                }
                &program.functions[id.0]
            } else if let Some(c) = closures.pop() {
                if !entered_closures.insert(c) {
                    continue;
                }
                &program.closures[c].func
            } else {
                break;
            };
            refs_in(program, &body.locals, &body.body, &mut calls, &mut closures, &mut seen);
        }
        found.remove(&from);
        uses[from] = found.into_iter().collect();
    }
    uses
}

/// Whether the struct is a `List`, `ListIntoIter`, or `MapIntoIter` instance.
fn mark(id: tir::FuncId, reachable: &mut [bool], pending: &mut Vec<usize>) {
    if let Some(slot) = reachable.get_mut(id.0)
        && !*slot
    {
        *slot = true;
        pending.push(id.0);
    }
}

/// Every function `b` calls and every closure it creates, in any expression it contains.
fn refs_in(
    program: &tir::Program,
    locals: &[tir::Local],
    b: &tir::Block,
    calls: &mut Vec<tir::FuncId>,
    closures: &mut Vec<usize>,
    seen: &mut HashSet<(bool, usize)>,
) {
    let wasm = tir::target::current().is_wasm();
    let mut walk = Walker { program, out: calls, closures, seen, bindings: Vec::new(), locals: wasm.then_some(locals) };
    // Keep the conservative native walk. In WASM, a compile-time branch can leave native-only locals in this slot
    // table even after its statements are erased. Visit parameters here and surviving local bindings in the body.
    for local in locals {
        if !wasm || matches!(local.kind, tir::LocalKind::BorrowedParam | tir::LocalKind::OwnParam) {
            walk.note_ty(&local.ty);
        }
    }
    walk.block(b);
}

struct Walker<'a> {
    program: &'a tir::Program,
    out: &'a mut Vec<tir::FuncId>,
    closures: &'a mut Vec<usize>,
    /// The structs and enums whose values a reachable body mentions; their hand-written `eq` and `lt` are reachable,
    /// because the built-in comparisons (`==` on a list, `contains`, `sort`, map keys) call them (issue #918).
    seen: &'a mut HashSet<(bool, usize)>,
    /// On WASM, the types of lexical bindings are reachable only in the surviving block.
    locals: Option<&'a [tir::Local]>,
    bindings: Vec<tir::LocalId>,
}

impl Walker<'_> {
    fn block(&mut self, b: &tir::Block) {
        for stmt in &b.stmts {
            match stmt {
                tir::Stmt::Let(pat, init, else_block) => {
                    self.expr(init);
                    self.note_pat(pat);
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

    fn note_pat(&mut self, pat: &tir::Pat) {
        if let Some(locals) = self.locals {
            tir::visit::pat_locals(pat, &mut self.bindings);
            while let Some(id) = self.bindings.pop() {
                self.note_ty(&locals[id.0].ty);
            }
        }
    }

    fn all(&mut self, es: &[tir::Expr]) {
        for e in es {
            self.expr(e);
        }
    }

    /// Notes every struct and enum a type mentions, and the types of their fields.
    fn note_ty(&mut self, ty: &tir::Ty) {
        use tir::Ty;
        match ty {
            Ty::Struct(a) | Ty::Enum(a) => {
                let is_enum = matches!(ty, Ty::Enum(_));
                if !self.seen.insert((is_enum, a.id)) {
                    return;
                }
                let (derives, fields): (&tir::Derives, Vec<&Ty>) = if is_enum {
                    let e = &self.program.enums[a.id];
                    (&e.derives, e.variants.iter().flat_map(|v| v.fields.iter().map(|f| &f.ty)).collect())
                } else {
                    let s = &self.program.structs[a.id];
                    (&s.derives, s.fields.iter().map(|f| &f.ty).collect())
                };
                // Every mentioned struct or enum's `Drop` is reachable, and so are its hand-written `eq`, `lt`, and
                // `clone` methods: a derived comparison of a containing type calls them (`List` and `Map` included,
                // whose `Eq` is `std`'s).
                let drop_method =
                    if is_enum { self.program.enums[a.id].drop_method } else { self.program.structs[a.id].drop_method };
                self.out.extend(drop_method);
                self.out.extend(
                    [derives.eq_method, derives.lt_method, derives.clone_method, derives.hash_method]
                        .into_iter()
                        .flatten(),
                );
                for f in fields {
                    self.note_ty(f);
                }
                self.out.extend(self.program.allocator_functions(ty).into_iter().flatten());
            }
            Ty::Ref { inner: t, .. } | Ty::Slice(t) | Ty::Array(t, _) | Ty::CPtr(t) => self.note_ty(t),
            Ty::Heap(t, alloc) => {
                self.note_ty(t);
                if let tir::Alloc::Value(a) = alloc {
                    self.note_ty(a);
                }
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
                self.out.push(*f);
                self.all(args);
            }
            K::Closure { closure, captures } => {
                if self.locals.is_some() {
                    for capture in captures {
                        self.note_ty(&capture.ty);
                    }
                }
                self.closures.push(*closure);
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
            K::ForArray { pat, array, body }
            | K::ForSlice { pat, slice: array, body }
            | K::ForMap { pat, map: array, body } => {
                self.expr(array);
                self.note_pat(pat);
                self.block(body);
            }
            K::Match(scrutinee, arms) => {
                self.expr(scrutinee);
                for arm in arms {
                    self.note_pat(&arm.pat);
                    if let Some(guard) = &arm.guard {
                        self.expr(guard);
                    }
                    self.expr(&arm.body);
                }
            }
            K::Return(Some(e)) => self.expr(e),
            K::CFunction { id, external } => {
                if !external {
                    self.out.push(tir::FuncId(*id));
                }
            }
            K::Builtin(_, args) | K::Method(_, args) | K::ExternCall(_, args) => self.all(args),
            K::ClosureCall { callee, args, .. } => {
                self.expr(callee);
                self.all(args);
            }
            K::AnyCall { recv, args, .. } => {
                self.expr(recv);
                self.all(args);
            }
            K::BoxAny { value, vtable } => {
                self.out.extend(self.program.vtable_functions(*vtable));
                self.expr(value);
            }
            K::AnyIs { value, .. } | K::AnyDowncast { value, .. } | K::AnyUpcast { value, .. } => self.expr(value),
            // The interpreter replaces this before code generation (spec/const-eval.md, CE10); what it calls is
            // not reachable from the generated program.
            K::ConstCond(_) | K::ConstAssert { .. } => {}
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
            K::Ref { place, .. } => self.expr(place),
            K::AnyView { place, vtable, .. } => {
                self.out.extend(self.program.vtable_functions(*vtable));
                self.expr(place);
            }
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
            K::Unit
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
            K::Break { value, .. } => {
                if let Some(value) = value {
                    self.expr(value);
                }
            }
        }
    }
}
