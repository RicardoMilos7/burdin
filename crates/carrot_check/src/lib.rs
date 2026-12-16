//! The memory checks of a type-checked program (spec/memory-rules.md): return origins, moves and drops,
//! mutability and exclusivity, and borrows. Each check looks at one function body at a time, from signatures only.

mod borrows;
mod moves;
mod origins;

use carrot_diag::Diagnostics;
use carrot_tir::{AnyIface, Block, Bodies, Function, LazyVec, Program, Signature, TypeDefs};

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
pub fn check_bodies(bodies: Bodies<'_>, diags: &mut Diagnostics) {
    let Bodies { functions, closures, consts, structs, enums, signatures, any_ifaces } = bodies;
    // The return origin of a signature is inferred from the body (RT): first to a fixpoint, then reported.
    origins::check(signatures, functions, enums, diags);

    let defs = TypeDefs { structs, enums };
    let checked: Vec<usize> = functions.made().filter(|(_, f)| to_check(f)).map(|(i, _)| i).collect();
    for &i in &checked {
        let env = Env { defs, sigs: signatures, any_ifaces, functions };
        let (moved, debug_kills, events) = moves::check_function(&functions[i], env, diags);
        let f = &mut functions[i];
        (f.moved, f.debug_kills, f.events) = (moved, debug_kills, events);
    }
    let env = Env { defs, sigs: signatures, any_ifaces, functions };
    for closure in closures.iter_mut().filter(|c| to_check(&c.func)) {
        let (moved, debug_kills, events) = moves::check_function(&closure.func, env, diags);
        let f = &mut closure.func;
        (f.moved, f.debug_kills, f.events) = (moved, debug_kills, events);
    }
    for &i in &checked {
        let env = Env { defs, sigs: signatures, any_ifaces, functions };
        let events = borrows::check(&functions[i], env, &[], diags);
        add_events(&mut functions[i], events);
    }
    let env = Env { defs, sigs: signatures, any_ifaces, functions };
    for closure in closures.iter_mut().filter(|c| to_check(&c.func)) {
        let outer: Vec<_> = closure.captures.iter().map(|c| c.local).collect();
        let events = borrows::check(&closure.func, env, &outer, diags);
        add_events(&mut closure.func, events);
        origins::check_closure(&closure.func, signatures, diags);
    }
    // A constant's initializer is code the interpreter runs (`spec/const-eval.md`, CE2), so it follows the same
    // move and borrow rules as a function body that returns the value.
    for c in consts {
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
