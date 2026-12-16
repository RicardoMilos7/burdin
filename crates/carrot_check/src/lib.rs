//! The memory checks of a type-checked program (spec/memory-rules.md): return origins, moves and drops,
//! mutability and exclusivity, and borrows. Each check looks at one function body at a time, from signatures only,
//! so the bodies of each phase are checked on several threads (`par.rs`, issue #1485) with the diagnostics of a run
//! on one.

mod borrows;
mod moves;
mod origins;
mod par;

pub use par::set_jobs;

use carrot_diag::Diagnostics;
use carrot_tir::{AnyIface, Block, Bodies, Const, Function, LazyVec, Program, Signature, TypeDefs};

/// What the checks need to know about the rest of the program: type definitions and callee signatures.
#[derive(Clone, Copy)]
struct Env<'a> {
    defs: TypeDefs<'a>,
    sigs: &'a LazyVec<'static, Signature>,
    /// The vtable methods of every `any Interface`, whose receiver tells a dynamic call how it borrows the box.
    any_ifaces: &'a [AnyIface],
    /// Every function of the program, for what a call needs to know of its callee beyond the signature.
    functions: &'a LazyVec<'static, Function>,
}

impl Env<'_> {
    /// Whether the function is `Scope.spawn` (spec/tasks.md, TK7): the closure it is given borrows from the scope's
    /// surroundings until the scope body ends.
    fn is_scoped_spawn(&self, f: usize) -> bool {
        self.functions.get(f).is_some_and(|f| is_scope_spawn(&f.name))
    }

    /// Whether the function is a package-private function of the standard library. The ownership events leave out the
    /// calls the compiler makes to them itself (an interpolated string expands to such calls).
    fn is_internal(&self, f: usize) -> bool {
        self.functions.get(f).is_some_and(|f| f.internal)
    }
}

/// Runs every memory check on `program`, filling in what later stages need: the return origin of each function and
/// the places it moves (for drop flags). Errors go to `diags`. The bodies of a library were checked with it.
pub fn check(program: &mut Program, diags: &mut Diagnostics) {
    let Program { functions, closures, consts, structs, enums, signatures, any_ifaces, precompiled, .. } = program;
    let consts = &consts[precompiled.as_ref().map_or(0, |p| p.consts)..];
    check_bodies(Bodies { functions, closures, consts, structs, enums, signatures, any_ifaces }, diags);
}

/// [`check`], on the bodies of a program or of a library round.
///
/// The phases run in this order, each over every body before the next starts: return origins (a fixpoint over the
/// signatures), moves of functions, moves of closures, borrows of functions, borrows and origins of closures, and the
/// constants. Within a phase the bodies are independent: each is checked on some worker into its own diagnostics, and
/// the results are written back and the diagnostics appended in body order.
pub fn check_bodies(bodies: Bodies<'_>, diags: &mut Diagnostics) {
    let Bodies { functions, closures, consts, structs, enums, signatures, any_ifaces } = bodies;
    let checked: Vec<usize> = functions.made().filter(|(_, f)| to_check(f)).map(|(i, _)| i).collect();
    let open: Vec<usize> = (0..closures.len()).filter(|&c| to_check(&closures[c].func)).collect();
    let workers = par::workers(checked.len() + open.len() + consts.len());
    // The return origin of a signature is inferred from the body (RT): first to a fixpoint, then reported.
    origins::check(signatures, functions, &checked, enums, workers, diags);

    let defs = TypeDefs { structs, enums };
    let moved = {
        let shared = par::Shared::new((Env { defs, sigs: signatures, any_ifaces, functions }, &*closures));
        let fns = par::map(checked.len(), workers, |k| {
            let (env, _) = shared.get();
            let mut diags = Diagnostics::default();
            (moves::check_function(&env.functions[checked[k]], env, &mut diags), diags)
        });
        let cls = par::map(open.len(), workers, |k| {
            let (env, closures) = shared.get();
            let mut diags = Diagnostics::default();
            (moves::check_function(&closures[open[k]].func, env, &mut diags), diags)
        });
        (fns, cls)
    };
    for (&i, ((moved, debug_kills, events), found)) in checked.iter().zip(moved.0) {
        let f = &mut functions[i];
        (f.moved, f.debug_kills, f.events) = (moved, debug_kills, events);
        append(diags, found);
    }
    for (&c, ((moved, debug_kills, events), found)) in open.iter().zip(moved.1) {
        let f = &mut closures[c].func;
        (f.moved, f.debug_kills, f.events) = (moved, debug_kills, events);
        append(diags, found);
    }

    let borrowed = {
        let shared = par::Shared::new((Env { defs, sigs: signatures, any_ifaces, functions }, &*closures));
        let fns = par::map(checked.len(), workers, |k| {
            let (env, _) = shared.get();
            let mut diags = Diagnostics::default();
            (borrows::check(&env.functions[checked[k]], env, &[], &mut diags), diags)
        });
        let cls = par::map(open.len(), workers, |k| {
            let (env, closures) = shared.get();
            let closure = &closures[open[k]];
            let mut diags = Diagnostics::default();
            let outer: Vec<_> = closure.captures.iter().map(|c| c.local).collect();
            let events = borrows::check(&closure.func, env, &outer, &mut diags);
            origins::check_closure(&closure.func, env.sigs, &mut diags);
            (events, diags)
        });
        (fns, cls)
    };
    for (&i, (events, found)) in checked.iter().zip(borrowed.0) {
        add_events(&mut functions[i], events);
        append(diags, found);
    }
    for (&c, (events, found)) in open.iter().zip(borrowed.1) {
        add_events(&mut closures[c].func, events);
        append(diags, found);
    }

    // A constant's initializer is code the interpreter runs (`spec/const-eval.md`, CE2), so it follows the same
    // move and borrow rules as a function body that returns the value.
    let shared = par::Shared::new((Env { defs, sigs: signatures, any_ifaces, functions }, consts));
    for found in par::map(consts.len(), workers, |k| {
        let (env, consts) = shared.get();
        let mut diags = Diagnostics::default();
        check_const(&consts[k], env, &mut diags);
        diags
    }) {
        append(diags, found);
    }
}

/// The move and borrow checks of a constant's initializer, as the body of a function that returns its value.
fn check_const(c: &Const, env: Env<'_>, diags: &mut Diagnostics) {
    let func = Function {
        name: c.name.clone(),
        span: c.span,
        params: Vec::new(),
        ret: c.value.ty.clone(),
        ret_origins: Vec::new(),
        symbolic: false,
        exported: false,
        internal: false,
        body_checked: true,
        memory_checked: false,
        no_const_conds: false,
        code: carrot_tir::Code::new(
            c.locals.clone(),
            Block { stmts: Vec::new(), tail: Some(Box::new(c.value.clone())), close: c.span },
        )
        .into(),
        moved: Vec::new(),
        debug_kills: Vec::new(),
        events: Vec::new(),
    };
    moves::check_function(&func, env, diags);
    borrows::check(&func, env, &[], diags);
}

/// Appends what one body reported, in the order it reported it.
fn append(diags: &mut Diagnostics, found: Diagnostics) {
    for d in found.into_vec() {
        diags.push(d);
    }
}

/// Whether a body is this round's to check: it has code, and the library it may come from has not checked it.
fn to_check(f: &Function) -> bool {
    f.body_checked && !f.symbolic && !f.memory_checked
}

fn add_events(f: &mut Function, events: Vec<carrot_tir::OwnershipEvent>) {
    f.events.extend(events);
    f.events.sort_by_key(|e| (e.span.file.0, e.span.lo, e.span.hi));
}

/// Whether a function instance starts work whose borrows are pinned to the scope body.
fn is_scope_spawn(name: &str) -> bool {
    matches!(
        name.split('<').next(),
        Some(
            "std.task.Scope.spawn"
                | "std.task.Scope.spawn_with_stack"
                | "std.thread.Scope.spawn"
                | "std.thread.PoolScope.spawn"
        )
    )
}
