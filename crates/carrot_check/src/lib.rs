//! The memory checks of a type-checked program (spec/memory-rules.md): return origins, moves and drops,
//! mutability and exclusivity, and borrows. Each check looks at one function body at a time, from signatures only,
//! so the bodies of each phase are checked on several threads (`par.rs`, issue #1485) with the diagnostics of a run
//! on one.

mod borrows;
mod moves;
mod origins;
mod par;

pub use par::set_jobs;

use carrot_diag::{Diagnostic, Diagnostics, Span};
use carrot_tir::{
    AnyIface, Block, Bodies, Const, DebugKill, Function, LazyVec, MovedPlace, OwnershipEvent, Program, Signature,
    TypeDefs,
};

pub use origins::Summary;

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
    check_reusing(program, diags, None);
}

/// [`check`], through what an earlier run on the same program found ([`check_bodies_reusing`]).
pub fn check_reusing(program: &mut Program, diags: &mut Diagnostics, earlier: Option<Earlier<'_>>) -> Run {
    let Program { functions, closures, consts, structs, enums, signatures, any_ifaces, precompiled, .. } = program;
    let consts = &consts[precompiled.as_ref().map_or(0, |p| p.consts)..];
    check_bodies_reusing(Bodies { functions, closures, consts, structs, enums, signatures, any_ifaces }, diags, earlier)
}

/// [`check`], on the bodies of a program or of a library round.
pub fn check_bodies(bodies: Bodies<'_>, diags: &mut Diagnostics) {
    check_bodies_reusing(bodies, diags, None);
}

/// One body the memory checks look at: a function or a closure, by its index in the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Body {
    Function(usize),
    Closure(usize),
}

/// Everything the memory checks did to one body: what they wrote into it and what they reported, by phase. A caller
/// that checks the same program again (the query library, `spec/query.md`, QL3) keeps it, and hands it back for a
/// body that is unchanged in an unchanged program.
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    /// The functions the body calls.
    pub callees: Vec<usize>,
    /// A function's return-origin summary after each pass of the fixpoint; empty for a closure.
    pub summaries: Vec<origins::Summary>,
    /// What the return-origin phase reported.
    pub origin_diags: Vec<Diagnostic>,
    /// What the move phase reported.
    pub move_diags: Vec<Diagnostic>,
    /// What the borrow phase reported (with a closure's stored views).
    pub borrow_diags: Vec<Diagnostic>,
    pub moved: Vec<MovedPlace>,
    pub debug_kills: Vec<DebugKill>,
    pub events: Vec<OwnershipEvent>,
}

impl Outcome {
    /// Calls `f` on every span the outcome holds.
    pub fn for_each_span_mut(&mut self, f: &mut dyn FnMut(&mut Span)) {
        for d in self.origin_diags.iter_mut().chain(&mut self.move_diags).chain(&mut self.borrow_diags) {
            d.for_each_span_mut(f);
        }
        self.debug_kills.iter_mut().for_each(|k| f(&mut k.span));
        self.events.iter_mut().for_each(|e| f(&mut e.span));
    }
}

/// What a caller knows from an earlier run of [`check_bodies_reusing`] on the same program: a program whose
/// signatures, types, and function and closure numbering are those of that run, and in which only some bodies may
/// differ.
pub struct Earlier<'a> {
    /// The outcome of the body in that run, when the body is the same. A body this gives nothing for is checked.
    pub outcome: &'a mut dyn FnMut(Body) -> Option<Outcome>,
    /// The final return-origin summary function `i` had in that run, whether or not its body is the same.
    pub summary: &'a dyn Fn(usize) -> Option<origins::Summary>,
}

/// What [`check_bodies_reusing`] did: the outcome of every body it looked at, and which ones it checked.
#[derive(Default)]
pub struct Run {
    pub outcomes: Vec<(Body, Outcome)>,
    /// The functions whose moves and borrows were checked, not taken from the earlier run.
    pub checked: Vec<usize>,
}

/// [`check_bodies`], reusing what an earlier run found for the bodies `earlier` says are unchanged, with the same
/// result as checking every body. With `earlier`, it also returns the outcome of every body, for the next run.
///
/// The phases run in this order, each over every body before the next starts: return origins (a fixpoint over the
/// signatures), moves of functions, moves of closures, borrows of functions, borrows and origins of closures, and the
/// constants. Within a phase the bodies are independent: each is checked on some worker into its own diagnostics, and
/// the results are written back and the diagnostics appended in body order.
///
/// A body's result depends on its code, on the program's signatures and types, and on the return-origin summaries of
/// the functions it calls. So an unchanged body keeps its outcome when every function it calls ended with the summary
/// it had before; the summaries themselves are replayed, pass by pass, for each function that reaches only unchanged
/// functions, and computed for the rest, which gives the fixpoint a full run gives (`origins::fixpoint`).
pub fn check_bodies_reusing(bodies: Bodies<'_>, diags: &mut Diagnostics, mut earlier: Option<Earlier<'_>>) -> Run {
    let Bodies { functions, closures, consts, structs, enums, signatures, any_ifaces } = bodies;
    let checked: Vec<usize> = functions.made().filter(|(_, f)| to_check(f)).map(|(i, _)| i).collect();
    let open: Vec<usize> = (0..closures.len()).filter(|&c| to_check(&closures[c].func)).collect();
    let workers = par::workers(checked.len() + open.len() + consts.len());
    let keep = earlier.is_some();
    let mut fn_before: Vec<Option<Outcome>> = match &mut earlier {
        Some(e) => checked.iter().map(|&i| (e.outcome)(Body::Function(i))).collect(),
        None => vec![None; checked.len()],
    };
    let mut cl_before: Vec<Option<Outcome>> = match &mut earlier {
        Some(e) => open.iter().map(|&c| (e.outcome)(Body::Closure(c))).collect(),
        None => vec![None; open.len()],
    };
    // What each body calls: the summaries its results read.
    let fn_callees: Vec<Vec<usize>> = {
        let todo: Vec<usize> = (0..checked.len()).filter(|&k| fn_before[k].is_none()).collect();
        let shared = par::Shared::new(&*functions);
        let mut found =
            par::map(todo.len(), workers, |n| origins::callees_of(&shared.get()[checked[todo[n]]])).into_iter();
        (0..checked.len())
            .map(|k| match &mut fn_before[k] {
                Some(before) => std::mem::take(&mut before.callees),
                None => found.next().expect("one callee list per function"),
            })
            .collect()
    };
    let cl_callees: Vec<Vec<usize>> = (0..open.len())
        .map(|k| match &mut cl_before[k] {
            Some(before) => std::mem::take(&mut before.callees),
            None if keep => origins::callees_of(&closures[open[k]].func),
            None => Vec::new(),
        })
        .collect();

    // The return origin of a signature is inferred from the body (RT): first to a fixpoint, then reported. A function
    // replays its earlier summaries when it and everything it reaches among the checked functions are unchanged.
    let position: std::collections::HashMap<usize, usize> = checked.iter().enumerate().map(|(k, &i)| (i, k)).collect();
    let replayed = {
        let mut changed: Vec<bool> =
            fn_before.iter().map(|b| b.as_ref().is_none_or(|b| b.summaries.is_empty())).collect();
        let mut callers: Vec<Vec<usize>> = vec![Vec::new(); checked.len()];
        for (k, callees) in fn_callees.iter().enumerate() {
            for f in callees {
                if let Some(&j) = position.get(f) {
                    callers[j].push(k);
                }
            }
        }
        let mut work: Vec<usize> = (0..checked.len()).filter(|&k| changed[k]).collect();
        while let Some(j) = work.pop() {
            for &k in &callers[j] {
                if !changed[k] {
                    changed[k] = true;
                    work.push(k);
                }
            }
        }
        changed.into_iter().map(|c| !c).collect::<Vec<bool>>()
    };
    let replay: Vec<Option<&[origins::Summary]>> = (0..checked.len())
        .map(|k| replayed[k].then(|| fn_before[k].as_ref().map(|b| b.summaries.as_slice())).flatten())
        .collect();
    let histories = origins::fixpoint(signatures, functions, &checked, &fn_callees, &replay, workers);
    for &i in &checked {
        functions[i].ret_origins = signatures[i].ret_origins.clone();
    }
    // Which functions ended with the summary they had before: the ones an unchanged caller may rely on.
    let stable: std::collections::HashMap<usize, bool> = match &earlier {
        Some(e) => checked
            .iter()
            .map(|&i| {
                let now = (&signatures[i].ret_origins, signatures[i].ret_through);
                (i, (e.summary)(i).is_some_and(|(origins, through)| (&origins, through) == now))
            })
            .collect(),
        None => Default::default(),
    };
    let reads_stable = |callees: &[usize]| callees.iter().all(|f| stable.get(f).is_none_or(|&s| s));
    let fn_reuse: Vec<bool> =
        (0..checked.len()).map(|k| fn_before[k].is_some() && reads_stable(&fn_callees[k])).collect();
    let cl_reuse: Vec<bool> = (0..open.len()).map(|k| cl_before[k].is_some() && reads_stable(&cl_callees[k])).collect();
    let fn_todo: Vec<usize> = (0..checked.len()).filter(|&k| !fn_reuse[k]).collect();
    let cl_todo: Vec<usize> = (0..open.len()).filter(|&k| !cl_reuse[k]).collect();

    let mut origin_found = {
        let todo: Vec<usize> = fn_todo.iter().map(|&k| checked[k]).collect();
        origins::report(signatures, functions, enums, &todo, workers).into_iter()
    };
    let mut fn_out: Vec<Outcome> = Vec::with_capacity(checked.len());
    for k in 0..checked.len() {
        let mut outcome = if fn_reuse[k] { fn_before[k].take().unwrap_or_default() } else { Outcome::default() };
        if !fn_reuse[k] {
            outcome.origin_diags = origin_found.next().expect("one report per function");
        }
        append(diags, &outcome.origin_diags);
        outcome.callees = fn_callees[k].clone();
        outcome.summaries = histories[k].clone();
        fn_out.push(outcome);
    }
    let mut cl_out: Vec<Outcome> = (0..open.len())
        .map(|k| {
            let mut outcome = if cl_reuse[k] { cl_before[k].take().unwrap_or_default() } else { Outcome::default() };
            outcome.callees = cl_callees[k].clone();
            outcome
        })
        .collect();

    let defs = TypeDefs { structs, enums };
    let moved = {
        let shared = par::Shared::new((Env { defs, sigs: signatures, any_ifaces, functions }, &*closures));
        let fns = par::map(fn_todo.len(), workers, |n| {
            let (env, _) = shared.get();
            let mut diags = Diagnostics::default();
            (moves::check_function(&env.functions[checked[fn_todo[n]]], env, &mut diags), diags)
        });
        let cls = par::map(cl_todo.len(), workers, |n| {
            let (env, closures) = shared.get();
            let mut diags = Diagnostics::default();
            (moves::check_function(&closures[open[cl_todo[n]]].func, env, &mut diags), diags)
        });
        (fns, cls)
    };
    for (&k, ((moved, debug_kills, events), found)) in fn_todo.iter().zip(moved.0) {
        let out = &mut fn_out[k];
        (out.moved, out.debug_kills, out.events, out.move_diags) = (moved, debug_kills, events, found.into_vec());
    }
    for (&k, ((moved, debug_kills, events), found)) in cl_todo.iter().zip(moved.1) {
        let out = &mut cl_out[k];
        (out.moved, out.debug_kills, out.events, out.move_diags) = (moved, debug_kills, events, found.into_vec());
    }
    fn_out.iter().for_each(|out| append(diags, &out.move_diags));
    cl_out.iter().for_each(|out| append(diags, &out.move_diags));

    let borrowed = {
        let shared = par::Shared::new((Env { defs, sigs: signatures, any_ifaces, functions }, &*closures));
        let fns = par::map(fn_todo.len(), workers, |n| {
            let (env, _) = shared.get();
            let mut diags = Diagnostics::default();
            (borrows::check(&env.functions[checked[fn_todo[n]]], env, &[], &mut diags), diags)
        });
        let cls = par::map(cl_todo.len(), workers, |n| {
            let (env, closures) = shared.get();
            let closure = &closures[open[cl_todo[n]]];
            let mut diags = Diagnostics::default();
            let outer: Vec<_> = closure.captures.iter().map(|c| c.local).collect();
            let events = borrows::check(&closure.func, env, &outer, &mut diags);
            origins::check_closure(&closure.func, env.sigs, &mut diags);
            (events, diags)
        });
        (fns, cls)
    };
    for (&k, (events, found)) in fn_todo.iter().zip(borrowed.0) {
        add_events(&mut fn_out[k].events, events);
        fn_out[k].borrow_diags = found.into_vec();
    }
    for (&k, (events, found)) in cl_todo.iter().zip(borrowed.1) {
        add_events(&mut cl_out[k].events, events);
        cl_out[k].borrow_diags = found.into_vec();
    }
    fn_out.iter().for_each(|out| append(diags, &out.borrow_diags));
    cl_out.iter().for_each(|out| append(diags, &out.borrow_diags));

    // A constant's initializer is code the interpreter runs (`spec/const-eval.md`, CE2), so it follows the same
    // move and borrow rules as a function body that returns the value.
    let shared = par::Shared::new((Env { defs, sigs: signatures, any_ifaces, functions }, consts));
    for found in par::map(consts.len(), workers, |k| {
        let (env, consts) = shared.get();
        let mut diags = Diagnostics::default();
        check_const(&consts[k], env, &mut diags);
        diags
    }) {
        append(diags, &found.into_vec());
    }

    // What the checks found goes into the bodies; a caller that keeps it gets a copy.
    let write = |f: &mut Function, out: &mut Outcome| {
        if keep {
            (f.moved, f.debug_kills, f.events) = (out.moved.clone(), out.debug_kills.clone(), out.events.clone());
        } else {
            (f.moved, f.debug_kills, f.events) =
                (std::mem::take(&mut out.moved), std::mem::take(&mut out.debug_kills), std::mem::take(&mut out.events));
        }
    };
    for (k, out) in fn_out.iter_mut().enumerate() {
        write(&mut functions[checked[k]], out);
    }
    for (k, out) in cl_out.iter_mut().enumerate() {
        write(&mut closures[open[k]].func, out);
    }
    let mut run = Run { outcomes: Vec::new(), checked: fn_todo.iter().map(|&k| checked[k]).collect() };
    if keep {
        run.outcomes.extend(checked.iter().map(|&i| Body::Function(i)).zip(fn_out));
        run.outcomes.extend(open.iter().map(|&c| Body::Closure(c)).zip(cl_out));
    }
    run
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
fn append(diags: &mut Diagnostics, found: &[Diagnostic]) {
    for d in found {
        diags.push(d.clone());
    }
}

/// Whether a body is this round's to check: it has code, and the library it may come from has not checked it.
fn to_check(f: &Function) -> bool {
    f.body_checked && !f.symbolic && !f.memory_checked
}

fn add_events(to: &mut Vec<OwnershipEvent>, events: Vec<OwnershipEvent>) {
    to.extend(events);
    to.sort_by_key(|e| (e.span.file.0, e.span.lo, e.span.hi));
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
