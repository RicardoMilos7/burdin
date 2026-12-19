//! The move checker: enforces the move rules of `spec/memory-rules.md` (MV) on one function body and records
//! every place read in a move context, so that the code generator knows which drop flags to keep. It also observes
//! every point where a scope can end. A whole-local move is `always_dead` if every exit saw it moved and no
//! assignment needs its flags. The code generator then omits its flags and scope drop (issues #427, #1593).
//!
//! It also records the whole-local moves it can prove unconditional as debug kill sites (`spec/debug.md`, DBG4),
//! which the code generator uses to end a local's DWARF location after the moving statement. A kill is sound only
//! where the moving statement dominates everything after it in the instruction stream. Moves in an `if` or
//! `match` arm, a `let ... else` block, or the right operand of `&&` or `||` are conditional. So is a move
//! inside a loop of a local that was already in scope when the loop started: a path that runs the loop zero
//! times keeps that local alive.
//!
//! The analysis walks the typed tree in source order and keeps an initialization state for every local, as a
//! map from field paths to [`Status`]. A path with no entry of its own inherits its parent's state. `if`,
//! `match`, short-circuit operators, and loops merge branch states; a place moved on only some paths becomes
//! `Maybe`, which is what a runtime drop flag resolves.

use crate::Env;
use carrot_diag::{Code, Diagnostic, Diagnostics, Span};
use carrot_tir::place::{constant_index, temp_projection_path};
use carrot_tir::{self as tir, BindMode, LocalId, LocalKind, Pat, Ty, TypeDefs};
use std::collections::HashMap;

/// The one-line pointer every memory diagnostic carries to its step-by-step explanation (`spec/check.md`, CK11;
/// issue #593).
pub(crate) const TRACE_HELP: &str = "run `carrot check --explain` to trace the path to this error";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    Init,
    Moved,
    Maybe,
}

impl Status {
    fn merge(self, other: Status) -> Status {
        if self == other { self } else { Status::Maybe }
    }
}

#[derive(Clone, Copy)]
struct Entry {
    status: Status,
    /// Where the last move happened, for E0104.
    moved_at: Option<Span>,
}

/// The initialization state of one local.
#[derive(Clone, Default)]
struct LocalState {
    paths: HashMap<Vec<usize>, Entry>,
}

impl LocalState {
    /// The state of `path`, inheriting from its ancestors. Absent means initialized.
    fn get(&self, path: &[usize]) -> Status {
        if let Some(e) = self.paths.get(path) {
            return e.status;
        }
        match path.split_last() {
            Some((_, parent)) => self.get(parent),
            None => Status::Init,
        }
    }

    fn moved_span(&self, path: &[usize]) -> Option<Span> {
        if let Some(e) = self.paths.get(path) {
            return e.moved_at;
        }
        path.split_last().and_then(|(_, parent)| self.moved_span(parent))
    }

    /// Marks `path` as moved; every tracked descendant is moved with it.
    fn move_out(&mut self, path: &[usize], span: Span) {
        self.paths.insert(path.to_vec(), Entry { status: Status::Moved, moved_at: Some(span) });
        let descendants: Vec<Vec<usize>> =
            self.paths.keys().filter(|k| k.len() > path.len() && k.starts_with(path)).cloned().collect();
        for d in descendants {
            self.paths.insert(d, Entry { status: Status::Moved, moved_at: Some(span) });
        }
    }

    /// Marks `path` as initialized again; its descendants are initialized too.
    fn reinit(&mut self, path: &[usize]) {
        self.paths.retain(|k, _| !(k.starts_with(path) && k.len() >= path.len()));
        self.paths.insert(path.to_vec(), Entry { status: Status::Init, moved_at: None });
    }

    /// Whether any tracked place strictly inside `path` is moved or maybe moved.
    fn has_moved_inside(&self, path: &[usize]) -> bool {
        self.paths.iter().any(|(k, e)| k.len() > path.len() && k.starts_with(path) && e.status != Status::Init)
    }

    fn merge_with(&mut self, other: &LocalState) {
        let mut keys: Vec<Vec<usize>> = self.paths.keys().cloned().collect();
        for k in other.paths.keys() {
            if !self.paths.contains_key(k) {
                keys.push(k.clone());
            }
        }
        let merged: Vec<(Vec<usize>, Entry)> = keys
            .into_iter()
            .filter_map(|k| {
                let a = self.get(&k);
                let b = other.get(&k);
                let status = a.merge(b);
                if status == Status::Init {
                    return None;
                }
                let moved_at =
                    if status == Status::Moved { self.moved_span(&k).or_else(|| other.moved_span(&k)) } else { None };
                Some((k, Entry { status, moved_at }))
            })
            .collect();
        self.paths = merged.into_iter().collect();
    }
}

#[derive(Clone)]
struct LoopInfo {
    /// The label written before the loop, if any: the name a labeled `break` or `continue` gives.
    label: Option<String>,
    /// Locals that were already in scope when the loop started, in scope order.
    outer: Vec<LocalId>,
    /// States of the paths leaving through `break`.
    exits: Vec<Vec<LocalState>>,
    /// Moves of outer places made in the body, with the span to report E0104 at.
    moves: HashMap<(usize, Vec<usize>), Span>,
}

/// What an expression's value is used for. `Move` consumes it; `Use` only reads or borrows it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Move,
    Use,
}

struct Checker<'a> {
    env: Env<'a>,
    locals: &'a [tir::Local],
    diags: &'a mut Diagnostics,
    states: Vec<LocalState>,
    /// For each enclosing short-circuit RHS, the state on its skipped path of just the locals it changes.
    skipped: Vec<HashMap<LocalId, LocalState>>,
    /// The function's parameters: owned by the callee and dropped at its exits, but never in a scope frame.
    params: Vec<LocalId>,
    /// The locals in scope, innermost scope last.
    scopes: Vec<Vec<LocalId>>,
    loops: Vec<LoopInfo>,
    moved: Vec<tir::MovedPlace>,
    /// The whole-local moves that end a local's debug location after them (`spec/debug.md`, DBG4).
    debug_kills: Vec<tir::DebugKill>,
    /// How many conditional constructs enclose the expression being checked. A move at depth zero happens
    /// on every path that reaches the code after it (except in loops, checked separately).
    conditional: usize,
    /// Which locals have been initialized at least once (parameters start declared).
    declared: Vec<bool>,
    /// For every declared local: whether every exit saw it moved. `None` before the first observation,
    /// `Some(false)` once any exit could drop it or an earlier assignment needs its flags.
    dead_at_exits: Vec<Option<bool>>,
    /// Every ownership fact of the body, in source order (`spec/check.md`, CK10).
    events: Vec<tir::OwnershipEvent>,
    /// The destination a move in progress flows into, for the `move a -> b` annotation. It is set around the
    /// initializer of a `let`, the value of an assignment, and an `own` argument, and cleared inside the
    /// subexpressions that build a new aggregate.
    move_dest: Option<String>,
}

/// Checks the body of `f` and returns the places it moves, the whole-local moves whose statement is the last one
/// the local is alive at, and the ownership events it observed.
pub(crate) fn check_function(
    f: &tir::Function,
    env: Env,
    diags: &mut Diagnostics,
) -> (Vec<tir::MovedPlace>, Vec<tir::DebugKill>, Vec<tir::OwnershipEvent>) {
    let mut cx = Checker {
        env,
        locals: &f.locals,
        diags,
        states: vec![LocalState::default(); f.locals.len()],
        skipped: Vec::new(),
        params: f.params.clone(),
        scopes: vec![Vec::new()],
        loops: Vec::new(),
        moved: Vec::new(),
        debug_kills: Vec::new(),
        conditional: 0,
        declared: f.locals.iter().map(|local| matches!(local.kind, LocalKind::OwnParam)).collect(),
        dead_at_exits: vec![None; f.locals.len()],
        events: Vec::new(),
        move_dest: None,
    };
    // A parameter exists before the body runs; a borrowed one is never dropped but is still declared.
    for param in &f.params {
        let local = &f.locals[param.0];
        if local.span.lo < local.span.hi && !local.name.is_empty() && !local.name.starts_with("__") {
            cx.events.push(tir::OwnershipEvent {
                span: local.span,
                local: Some(*param),
                path: Vec::new(),
                kind: tir::OwnershipEventKind::Declare,
            });
        }
    }
    let falls = cx.block(&f.body, Mode::Move);
    cx.observe_exits();
    for place in &mut cx.moved {
        place.always_dead = place.path.is_empty() && cx.dead_at_exits[place.local.0] == Some(true);
    }
    // An owned parameter drops after the body's locals, in reverse declaration order (DR3).
    if falls {
        for param in f.params.iter().rev() {
            if cx.locals[param.0].kind == LocalKind::OwnParam {
                cx.drop_event(*param, f.body.close);
            }
        }
    }
    // Every moved place that keeps a runtime flag is a `drop flag` the annotation can show (DR7).
    let moved = cx.moved.clone();
    for place in &moved {
        if place.always_dead
            || cx.locals[place.local.0].name.is_empty()
            || cx.locals[place.local.0].name.starts_with("__")
        {
            continue;
        }
        let from = cx
            .events
            .iter()
            .find(|e| {
                e.local == Some(place.local)
                    && e.path == place.path
                    && matches!(e.kind, tir::OwnershipEventKind::Move { .. })
            })
            .map_or_else(|| cx.locals[place.local.0].span, |e| e.span);
        cx.events.push(tir::OwnershipEvent {
            span: from,
            local: Some(place.local),
            path: place.path.clone(),
            kind: tir::OwnershipEventKind::DropFlag,
        });
    }
    // Source order, with the events of one span in the order the checker recorded them.
    cx.events.sort_by_key(|e| (e.span.file.0, e.span.lo, e.span.hi));
    (cx.moved, cx.debug_kills, cx.events)
}

impl<'a> Checker<'a> {
    fn is_copy(&self, ty: &Ty) -> bool {
        self.env.defs.is_copy(ty)
    }

    fn error(&mut self, code: Code, span: Span, message: impl Into<String>) -> &mut Diagnostic {
        self.diags.error(code, span, message)
    }

    /// Records one ownership event (`spec/check.md`, CK10). A compiler-made local (an interpolated string's hidden
    /// formatter, a desugared loop counter) is not source the lens shows.
    fn event(&mut self, span: Span, local: Option<LocalId>, path: &[usize], kind: tir::OwnershipEventKind) {
        if local.is_some_and(|id| {
            let name = &self.locals[id.0].name;
            name.is_empty() || name.starts_with("__")
        }) {
            return;
        }
        self.events.push(tir::OwnershipEvent { span, local, path: path.to_vec(), kind });
    }

    /// Records that the place `id` + `path` is dropped at `span`, unless it is Copy or already moved out.
    /// Returns whether an overwrite here must consult the drop flags (DR4, DR7). Even a definitely moved
    /// place needs its flag at an assignment: code generation must skip dropping the old value there.
    fn drop_place_event(&mut self, id: LocalId, path: &[usize], ty: &Ty, span: Span) -> bool {
        if !self.declared[id.0] || !self.env.defs.needs_drop(ty) {
            return false;
        }
        let state = self.states[id.0].get(path);
        if state == Status::Moved {
            return true;
        }
        let conditional = state == Status::Maybe || self.states[id.0].has_moved_inside(path);
        self.event(span, Some(id), path, tir::OwnershipEventKind::Drop { conditional });
        conditional
    }

    /// Records the drop of a whole local at the end of its scope.
    fn drop_event(&mut self, id: LocalId, span: Span) {
        let ty = self.locals[id.0].ty.clone();
        self.drop_place_event(id, &[], &ty, span);
    }

    /// Closes the innermost scope and records the drops at its end. `reaches_end` is false when the scope always
    /// leaves through `return`, `break`, or `continue`, so its values are dropped by that early exit (DR6).
    fn end_scope(&mut self, span: Span, reaches_end: bool) {
        let scope = self.scopes.pop().expect("a scope is open");
        if reaches_end {
            // Locals drop in reverse order of declaration (DR2).
            for id in scope.into_iter().rev() {
                self.drop_event(id, span);
            }
        }
    }

    /// Whether `ty`'s `Clone` is the compiler's derived member (`spec/derives.md`).
    fn derived_clone(&self, ty: &Ty) -> bool {
        match ty {
            Ty::Struct(a) => {
                self.env.defs.structs.get(a.id).is_some_and(|d| d.derives.clone || d.derives.clone_method.is_some())
            }
            Ty::Enum(a) => {
                self.env.defs.enums.get(a.id).is_some_and(|d| d.derives.clone || d.derives.clone_method.is_some())
            }
            _ => false,
        }
    }

    /// Evaluates `e` with a move destination for the annotation, restoring the previous one afterwards.
    fn with_dest(&mut self, dest: Option<String>, mode: Mode, e: &tir::Expr) {
        let saved = std::mem::replace(&mut self.move_dest, dest);
        self.expr(e, mode);
        self.move_dest = saved;
    }

    /// The local and field path of a place expression. Field selections on any base extend the path; indexing
    /// and `Heap` dereferences keep the base's path (memory-rules.md, place). A field selection beyond one of them
    /// does not extend the path either: `a[i].f` and `(*h).f` are not places, so their tracked place is `a` and `h`.
    fn place_of(&self, e: &tir::Expr) -> Option<(LocalId, Vec<usize>)> {
        match &e.kind {
            tir::ExprKind::Local(id) => Some((*id, Vec::new())),
            tir::ExprKind::Field(base, i) => {
                let (root, mut path) = self.place_of(base)?;
                if is_tracked_place(&self.env.defs, base) {
                    path.push(*i);
                }
                Some((root, path))
            }
            tir::ExprKind::Index(base, index) => {
                let (root, mut path) = self.place_of(base)?;
                if is_tracked_place(&self.env.defs, base)
                    && is_indexed_place(&self.env.defs, &base.ty)
                    && let Some(index) = constant_index(index)
                {
                    path.push(index);
                }
                Some((root, path))
            }
            tir::ExprKind::Deref(base) => {
                let (root, mut path) = self.place_of(base)?;
                if is_tracked_place(&self.env.defs, base) && matches!(base.ty, Ty::Heap(_, _)) {
                    path.push(tir::MOVED_DEREF);
                }
                Some((root, path))
            }
            tir::ExprKind::DerefRef(base) => self.place_of(base),
            // A raw pointer's pointee belongs to C memory, not to the local's value, so `*p` is a view of the
            // pointer itself and adds no path step.
            tir::ExprKind::PtrDeref(base) => self.place_of(base),
            _ => None,
        }
    }

    /// Reports E0100 unless the place at `path` is fully initialized (including its parts).
    fn read_place(&mut self, root: LocalId, path: &[usize], span: Span) {
        let status = self.states[root.0].get(path);
        let partial = self.states[root.0].has_moved_inside(path);
        let name = &self.locals[root.0].name;
        match status {
            Status::Moved => {
                let name = name.clone();
                let moved_at = self.states[root.0].moved_span(path);
                let declared = self.locals[root.0].span;
                // `.clone()` at the move keeps the value, when the whole local moved where its name is written and
                // its type is `Clone` (`spec/fix.md`, FX13). It copies the value, which changes what the program
                // does when the move was meant, so a person decides.
                let clone_at = moved_at.filter(|m| {
                    path.is_empty()
                        && (m.hi - m.lo) as usize == name.len()
                        && !self.env.defs.is_copy(&self.locals[root.0].ty)
                        && self.env.defs.is_clone(&self.locals[root.0].ty)
                });
                let error = self.error(Code::MOVED, span, format!("use of moved value `{name}`"));
                error.label(span, "value used here after move");
                if declared.lo < declared.hi && declared != span {
                    error.note(declared, format!("`{name}` is declared here"));
                }
                if let Some(moved_at) = moved_at {
                    error.note(moved_at, "value moved here");
                }
                if let Some(at) = clone_at {
                    error.suggest_with(
                        Span::new(at.file, at.hi, at.hi),
                        format!("clone `{name}` where it is moved, so this use has its own value"),
                        ".clone()",
                        carrot_diag::Applicability::MaybeIncorrect,
                    );
                }
                error.note_without_span("spec/memory-rules.md, MV1: moving a non-Copy value transfers ownership");
                error.help(TRACE_HELP);
            }
            Status::Maybe => {
                let name = name.clone();
                let declared = self.locals[root.0].span;
                let error = self.error(Code::MOVED, span, format!("use of possibly moved value `{name}`"));
                error.label(span, "value used here");
                if declared.lo < declared.hi && declared != span {
                    error.note(declared, format!("`{name}` is declared here"));
                }
                error.note_without_span("spec/memory-rules.md, MV1: value may have been moved on an earlier branch");
                error.help(TRACE_HELP);
            }
            Status::Init if partial => {
                let name = name.clone();
                let declared = self.locals[root.0].span;
                let error = self.error(Code::MOVED, span, format!("use of partially moved value `{name}`"));
                error.label(span, "value used here");
                if declared.lo < declared.hi && declared != span {
                    error.note(declared, format!("`{name}` is declared here"));
                }
                error.note_without_span(
                    "spec/memory-rules.md, MV5: one or more fields of this value were already moved",
                );
                error.help(TRACE_HELP);
            }
            Status::Init => {}
        }
    }

    /// Reports a use of a moved value for every proper prefix of `path`. Unlike [`Self::read_place`], a move
    /// inside a sibling field does not count: MV5 keeps the other fields usable.
    fn read_ancestors(&mut self, root: LocalId, path: &[usize], span: Span) {
        for len in 0..path.len() {
            let status = self.states[root.0].get(&path[..len]);
            let name = self.locals[root.0].name.clone();
            match status {
                Status::Moved => {
                    let moved_at = self.states[root.0].moved_span(&path[..len]);
                    let error = self.error(Code::MOVED, span, format!("use of moved value `{name}`"));
                    if let Some(moved_at) = moved_at {
                        error.note(moved_at, "value moved here");
                    }
                    return;
                }
                Status::Maybe => {
                    self.error(Code::MOVED, span, format!("use of possibly moved value `{name}`"));
                    return;
                }
                Status::Init => {}
            }
        }
    }

    /// Save a local's state before the first move or assignment in each enclosing RHS. A read-only
    /// predicate then needs no local snapshots, no matter how many bindings the function has.
    fn state_mut(&mut self, root: LocalId) -> &mut LocalState {
        let state = &mut self.states[root.0];
        for skipped in &mut self.skipped {
            skipped.entry(root).or_insert_with(|| state.clone());
        }
        state
    }

    /// Moves the place at `path` out of `root` (MV1, MV7, MV5). Reports the errors that make a move illegal.
    fn move_place(&mut self, root: LocalId, path: &[usize], span: Span) {
        self.read_place(root, path, span);
        let local = &self.locals[root.0];
        if matches!(local.kind, LocalKind::BorrowedParam | LocalKind::View) {
            let name = local.name.clone();
            let declared = local.span;
            let error =
                self.error(Code::MOVE_FROM_BORROW, span, format!("cannot move out of `{name}`: it is only borrowed"));
            if declared.lo < declared.hi && declared != span {
                error.note(declared, format!("`{name}` is borrowed here, so it does not own its value"));
            }
            error.help(TRACE_HELP);
            return;
        }
        self.check_partial_move(&local.ty.clone(), path, span);
        self.state_mut(root).move_out(path, span);
        self.record_move(root, path, span);
        let target = self.move_dest.clone();
        self.event(span, Some(root), path, tir::OwnershipEventKind::Move { target });
        // A whole-local move at conditional depth zero, not inside a loop over a local already in scope when
        // the loop started, is the last statement the local is alive at: its debug location ends here (DBG4).
        if path.is_empty()
            && self.conditional == 0
            && !self.loops.iter().any(|lp| lp.outer.contains(&root))
            && !self.debug_kills.iter().any(|k| k.local == root && k.span == span)
        {
            self.debug_kills.push(tir::DebugKill { local: root, span });
        }
    }

    /// A field move out of a type that implements `Drop` is E0103.
    fn check_partial_move(&mut self, ty: &Ty, path: &[usize], span: Span) {
        if path.is_empty() {
            return;
        }
        if let Some((elem, _)) = self.env.defs.list_parts(ty) {
            // A constant `List` index selects one element.
            let elem = elem.clone();
            let (_, rest) = path.split_first().expect("path is not empty");
            self.check_partial_move(&elem, rest, span);
            return;
        }
        if self.env.defs.has_drop_impl(ty) {
            self.error(Code::PARTIAL_MOVE_FROM_DROP, span, "cannot move a field out of a type that implements `Drop`")
                .help(TRACE_HELP);
            return;
        }
        let (first, rest) = path.split_first().expect("path is not empty");
        match ty {
            Ty::Struct(a) => {
                if let Some(f) = self.env.defs.structs[a.id].fields.get(*first) {
                    let fty = f.ty.clone();
                    self.check_partial_move(&fty, rest, span);
                }
            }
            Ty::Tuple(ts) => {
                if let Some(t) = ts.get(*first) {
                    let t = t.clone();
                    self.check_partial_move(&t, rest, span);
                }
            }
            // A constant array index selects one element.
            Ty::Array(elem, _) => {
                let elem = (**elem).clone();
                self.check_partial_move(&elem, rest, span);
            }
            Ty::Heap(inner, _) => {
                if *first == tir::MOVED_DEREF {
                    let inner = (**inner).clone();
                    self.check_partial_move(&inner, rest, span);
                }
            }
            // `[0]` is the payload of an `Option`; `[variant, field]` selects an enum field. The variant selector
            // itself is not a value, but the field's type can still implement `Drop`.
            Ty::Enum(a) => {
                let Some((field, rest)) = rest.split_first() else { return };
                if let Some(f) = self.env.defs.enums[a.id].variants.get(*first).and_then(|v| v.fields.get(*field)) {
                    let fty = f.ty.clone();
                    self.check_partial_move(&fty, rest, span);
                }
            }
            _ => {}
        }
    }

    /// Checks the move bindings of a pattern that is matched against a value without a tracked place (a
    /// temporary scrutinee or a `let` initializer), where [`Self::move_place`] is not called: moving a field out
    /// of a type that implements `Drop` is still E0103.
    fn check_pattern_drop_moves(&mut self, pat: &Pat, root_ty: &Ty, ty: &Ty, path: &mut Vec<usize>, span: Span) {
        match pat {
            Pat::Binding(_, BindMode::Move) | Pat::At(_, BindMode::Move, _) => {
                self.check_partial_move(root_ty, path, span);
            }
            Pat::At(_, _, inner) => self.check_pattern_drop_moves(inner, root_ty, ty, path, span),
            Pat::Or(alts) => {
                for alt in alts {
                    self.check_pattern_drop_moves(alt, root_ty, ty, path, span);
                }
            }
            Pat::Slice { prefix, rest, suffix } => {
                self.check_slice_drop_moves(prefix, rest.as_deref(), suffix, root_ty, ty, path, span);
            }
            Pat::Product(subs) => {
                let tys: Vec<Ty> = match ty {
                    Ty::Tuple(ts) => ts.clone(),
                    Ty::Struct(a) => self.env.defs.structs[a.id].fields.iter().map(|f| f.ty.clone()).collect(),
                    _ => return,
                };
                for (i, sub) in subs.iter().enumerate() {
                    let Some(sub_ty) = tys.get(i) else { continue };
                    path.push(i);
                    self.check_pattern_drop_moves(sub, root_ty, sub_ty, path, span);
                    path.pop();
                }
            }
            Pat::Variant(index, subs) => {
                if let Ty::Enum(a) = ty {
                    let tys: Vec<Ty> =
                        self.env.defs.enums[a.id].variants[*index].fields.iter().map(|f| f.ty.clone()).collect();
                    for (i, sub) in subs.iter().enumerate() {
                        let Some(sub_ty) = tys.get(i) else { continue };
                        path.push(*index);
                        path.push(i);
                        self.check_pattern_drop_moves(sub, root_ty, sub_ty, path, span);
                        path.pop();
                        path.pop();
                    }
                }
            }
            _ => {}
        }
    }

    fn record_move(&mut self, root: LocalId, path: &[usize], span: Span) {
        let place = tir::MovedPlace { local: root, path: path.to_vec(), always_dead: false };
        if !self.moved.contains(&place) {
            self.moved.push(place);
        }
        for lp in &mut self.loops {
            if lp.outer.contains(&root) {
                lp.moves.insert((root.0, path.to_vec()), span);
            }
        }
    }

    fn init_place(&mut self, root: LocalId, path: &[usize]) {
        self.state_mut(root).reinit(path);
        if path.is_empty() {
            if !self.declared[root.0] {
                let span = self.locals[root.0].span;
                if span.lo < span.hi {
                    self.event(span, Some(root), &[], tir::OwnershipEventKind::Declare);
                }
            }
            self.declared[root.0] = true;
        }
    }

    /// Records whether every declared local is moved at a point where its scope can end, which is what makes a
    /// whole-local move statically dead and saves its drop flag (issue #427).
    fn observe_exits(&mut self) {
        // Only locals that can still leave through this exit are observed: those in scope, plus the
        // parameters. A local whose scope has ended keeps its state (ids are never reused), so observing it
        // again could only AND the same fact — and scanning every declared local at every block end made a
        // wide match quadratic in its arms (issue #1415).
        for id in self.outer_locals().into_iter().chain(self.params.iter().copied()) {
            let i = id.0;
            if !self.declared[i] {
                continue;
            }
            let dead = self.states[i].get(&[]) == Status::Moved;
            self.dead_at_exits[i] = Some(self.dead_at_exits[i].unwrap_or(true) && dead);
        }
    }

    // ----- expressions -----------------------------------------------------

    /// Opens a loop: the locals in scope now are the loop's outer locals, whose moves in the body the back edge
    /// checks (MV3).
    fn open_loop(&mut self, label: Option<&str>) {
        let outer = self.outer_locals();
        self.loops.push(LoopInfo { label: label.map(str::to_string), outer, exits: Vec::new(), moves: HashMap::new() });
    }

    /// A loop, with the label written before it, if any. Its body is checked once, with the back edge (MV3) and
    /// the exits of every `break` that leaves it.
    fn loop_expr(&mut self, e: &tir::Expr, label: Option<&str>) {
        use tir::ExprKind as K;
        match &e.kind {
            K::While(cond, body) => {
                // The condition runs before the first iteration and again after every iteration; analyzing it
                // inside the loop makes a move in it visible at the back edge (MV3).
                self.open_loop(label);
                self.expr(cond, Mode::Use);
                let after_cond = self.states.clone();
                let body_falls = self.block(body, Mode::Use);
                self.finish_loop(after_cond, body_falls);
            }
            K::Loop(body) => {
                let entry = self.states.clone();
                self.open_loop(label);
                let body_falls = self.block(body, Mode::Use);
                self.finish_loop(entry, body_falls);
            }
            K::ForRangeValue { var, range, body } => {
                self.expr(range, Mode::Use);
                let entry = self.states.clone();
                self.open_loop(label);
                self.scopes.push(Vec::new());
                if let Some(var) = var {
                    self.scopes.last_mut().expect("a scope is open").push(*var);
                }
                let body_falls = self.block(body, Mode::Use);
                self.end_scope(body.close, body_falls);
                self.finish_loop(entry, body_falls);
            }
            K::ForRange { var, lo, hi, body, .. } => {
                self.expr(lo, Mode::Use);
                self.expr(hi, Mode::Use);
                let entry = self.states.clone();
                self.open_loop(label);
                self.scopes.push(Vec::new());
                if let Some(var) = var {
                    self.scopes.last_mut().expect("a scope is open").push(*var);
                }
                let body_falls = self.block(body, Mode::Use);
                self.end_scope(body.close, body_falls);
                self.finish_loop(entry, body_falls);
            }
            K::ForArray { pat, array, body } => {
                self.expr(array, Mode::Use);
                let entry = self.states.clone();
                self.open_loop(label);
                self.scopes.push(Vec::new());
                let Ty::Array(elem, _) = &array.ty else {
                    // A type error already reported; the body still gets checked.
                    self.bind_pattern(pat, &Ty::Error, &mut Vec::new(), None, array.span);
                    let body_falls = self.block(body, Mode::Use);
                    self.end_scope(body.close, body_falls);
                    self.finish_loop(entry, body_falls);
                    return;
                };
                let elem = (**elem).clone();
                self.bind_pattern(pat, &elem, &mut Vec::new(), None, array.span);
                let body_falls = self.block(body, Mode::Use);
                self.end_scope(body.close, body_falls);
                self.finish_loop(entry, body_falls);
            }
            K::ForSlice { pat, slice, body } => {
                self.expr(slice, Mode::Use);
                let entry = self.states.clone();
                self.open_loop(label);
                self.scopes.push(Vec::new());
                let Ty::Slice(elem) = &slice.ty else {
                    // A type error already reported; the body still gets checked.
                    self.bind_pattern(pat, &Ty::Error, &mut Vec::new(), None, slice.span);
                    let body_falls = self.block(body, Mode::Use);
                    self.end_scope(body.close, body_falls);
                    self.finish_loop(entry, body_falls);
                    return;
                };
                let elem = (**elem).clone();
                self.bind_pattern(pat, &elem, &mut Vec::new(), None, slice.span);
                let body_falls = self.block(body, Mode::Use);
                self.end_scope(body.close, body_falls);
                self.finish_loop(entry, body_falls);
            }
            K::ForMap { pat, map, body } => {
                self.expr(map, Mode::Use);
                let entry = self.states.clone();
                self.open_loop(label);
                self.scopes.push(Vec::new());
                let pair = match self.env.defs.map_parts(&map.ty) {
                    Some((k, v, _)) => Ty::Tuple(vec![k.clone(), v.clone()]),
                    None => Ty::Error,
                };
                self.bind_pattern(pat, &pair, &mut Vec::new(), None, map.span);
                let body_falls = self.block(body, Mode::Use);
                self.end_scope(body.close, body_falls);
                self.finish_loop(entry, body_falls);
            }
            _ => unreachable!("loop_expr is called with a loop"),
        }
    }

    fn expr(&mut self, e: &tir::Expr, mode: Mode) {
        use tir::ExprKind as K;
        match &e.kind {
            K::Unit | K::Bool(_) | K::Int(_) | K::Float(_) | K::Char(_) | K::Str(_) | K::Bytes(_) | K::Const(_) => {}
            K::CFunction { .. } | K::LayoutOf { .. } => {}
            K::Local(id) => self.use_local(*id, &[], e.span, mode),
            // A static is storage the whole program shares, so a non-Copy value cannot leave it (spec/globals.md, GL3).
            K::Static(_) => {
                if mode == Mode::Move && !self.is_copy(&e.ty) {
                    self.error(
                        Code::MOVE_FROM_BORROW,
                        e.span,
                        "cannot move out of a static: it is storage the whole program shares",
                    )
                    .help(TRACE_HELP);
                }
            }
            K::Field(..) | K::Index(..) | K::Deref(_) | K::PtrDeref(_) | K::DerefRef(_) => self.place_expr(e, mode),
            K::Ref { place, .. } | K::AnyView { place, .. } => self.expr(place, Mode::Use),
            K::Slice { base, lo, hi, .. } => {
                self.expr(base, Mode::Use);
                self.expr(lo, Mode::Use);
                self.expr(hi, Mode::Use);
            }
            K::Call(f, args, order) => {
                let params = self.env.sigs[f.0].params.clone();
                // A call the compiler generated (an interpolated string's formatter) is not source code the
                // annotation shows; its arguments are still walked for their effects.
                let generated = self.env.is_internal(f.0);
                for i in carrot_tir::eval_order(args.len(), order) {
                    let a = &args[i];
                    let Some(p) = params.get(i) else {
                        self.with_dest(None, Mode::Use, a);
                        continue;
                    };
                    let convention = if p.own {
                        tir::CallConvention::Own
                    } else if p.mut_param || p.exclusive {
                        tir::CallConvention::Mut
                    } else {
                        tir::CallConvention::Read
                    };
                    let place = self.place_of(a);
                    let (root, path) = match &place {
                        Some((root, path)) => (Some(*root), path.as_slice()),
                        None => (None, &[][..]),
                    };
                    if !generated {
                        let parameter = p.name.clone().unwrap_or_else(|| format!("#{i}"));
                        self.event(a.span, root, path, tir::OwnershipEventKind::CallArg { parameter, convention });
                    }
                    self.with_dest(None, if p.own { Mode::Move } else { Mode::Use }, a);
                }
            }
            // Every `extern` parameter is passed by value and is a C scalar or a `CPtr`, so all are Copy and the
            // arguments are only read.
            K::ExternCall(_, args) => {
                for a in args {
                    self.expr(a, Mode::Use);
                }
            }
            K::Builtin(b, args) => match b {
                tir::Builtin::HeapNew => self.expr(&args[0], Mode::Move),
                // The barrier takes the value and hands it back (`spec/bench.md`, BN9).
                tir::Builtin::BlackBox => self.expr(&args[0], Mode::Move),
                tir::Builtin::ListNewIn | tir::Builtin::MapNewIn => self.expr(&args[0], Mode::Move),
                // `with_capacity_in(n, alloc)` stores the allocator value.
                tir::Builtin::ListWithCapacityIn | tir::Builtin::ListTryWithCapacityIn => {
                    self.expr(&args[0], Mode::Use);
                    self.expr(&args[1], Mode::Move);
                }
                tir::Builtin::HeapNewIn => {
                    self.expr(&args[0], Mode::Move);
                    self.expr(&args[1], Mode::Move);
                }
                tir::Builtin::ClosureOwn | tir::Builtin::BytesIntoString | tir::Builtin::StringIntoBytes => {
                    self.expr(&args[0], Mode::Move)
                }
                // The primitives that start a thread or a context consume the closure they run.
                tir::Builtin::Rt(op) if op.takes_closure() => {
                    for (i, a) in args.iter().enumerate() {
                        self.expr(a, if i + 1 == args.len() { Mode::Move } else { Mode::Use });
                    }
                }
                tir::Builtin::Replace => {
                    self.expr(&args[0], Mode::Use);
                    self.expr(&args[1], Mode::Move);
                }
                tir::Builtin::RawWrite => {
                    self.expr(&args[0], Mode::Use);
                    self.expr(&args[1], Mode::Move);
                }
                _ => {
                    for a in args {
                        self.expr(a, Mode::Use);
                    }
                }
            },
            K::Method(m, args) => {
                let method = *m;
                // Calls and borrows on a compiler-made local (the hidden formatter of an interpolated string)
                // are not facts about the source.
                let generated = args
                    .first()
                    .and_then(|recv| self.place_of(recv))
                    .is_some_and(|(root, _)| self.locals[root.0].name.starts_with("__"));
                // A derived `.clone()` is the one compiler-produced deep copy (`spec/derives.md`).
                if method == tir::Method::Clone
                    && !generated
                    && let Some(recv) = args.first()
                {
                    let derived = self.derived_clone(&recv.ty);
                    let place = self.place_of(recv);
                    let (root, path) = match &place {
                        Some((root, path)) => (Some(*root), path.as_slice()),
                        None => (None, &[][..]),
                    };
                    self.event(e.span, root, path, tir::OwnershipEventKind::Clone { derived });
                }
                if let Some(recv) = args.first()
                    && !generated
                {
                    let convention = if method.owns_argument(0) {
                        tir::CallConvention::Own
                    } else if method.mutates_receiver() {
                        tir::CallConvention::Mut
                    } else {
                        tir::CallConvention::Read
                    };
                    let place = self.place_of(recv);
                    let (root, path) = match &place {
                        Some((root, path)) => (Some(*root), path.as_slice()),
                        None => (None, &[][..]),
                    };
                    self.event(
                        recv.span,
                        root,
                        path,
                        tir::OwnershipEventKind::CallArg { parameter: "self".to_string(), convention },
                    );
                }
                for (i, a) in args.iter().enumerate() {
                    let owns = method.owns_argument(i);
                    if i > 0 && owns {
                        let parameter = format!("#{i}");
                        let place = self.place_of(a);
                        let (root, path) = match &place {
                            Some((root, path)) => (Some(*root), path.as_slice()),
                            None => (None, &[][..]),
                        };
                        self.event(
                            a.span,
                            root,
                            path,
                            tir::OwnershipEventKind::CallArg { parameter, convention: tir::CallConvention::Own },
                        );
                    }
                    self.with_dest(None, if owns { Mode::Move } else { Mode::Use }, a);
                }
            }
            // Boxing moves (or copies) the value into the heap allocation; `downcast` consumes the box.
            K::BoxAny { value, .. } => self.with_dest(None, Mode::Move, value),
            K::AnyIs { value, .. } => self.expr(value, Mode::Use),
            K::AnyDowncast { value, .. } => self.expr(value, Mode::Move),
            K::AnyUpcast { value, .. } => self.expr(value, Mode::Move),
            // A dynamic call borrows the box (it can never take `own self`); its arguments follow the interface
            // method's conventions.
            K::AnyCall { recv, params, args, eval_order, .. } => {
                let place = self.place_of(recv);
                let (root, path) = match &place {
                    Some((root, path)) => (Some(*root), path.as_slice()),
                    None => (None, &[][..]),
                };
                self.event(
                    recv.span,
                    root,
                    path,
                    tir::OwnershipEventKind::CallArg {
                        parameter: "self".to_string(),
                        convention: tir::CallConvention::Read,
                    },
                );
                self.with_dest(None, Mode::Use, recv);
                for i in carrot_tir::eval_order(args.len(), eval_order) {
                    let a = &args[i];
                    let Some(p) = params.get(i) else {
                        self.with_dest(None, Mode::Use, a);
                        continue;
                    };
                    let convention = if p.own {
                        tir::CallConvention::Own
                    } else if p.exclusive {
                        tir::CallConvention::Mut
                    } else {
                        tir::CallConvention::Read
                    };
                    let parameter = p.name.clone().unwrap_or_else(|| format!("#{i}"));
                    let place = self.place_of(a);
                    let (root, path) = match &place {
                        Some((root, path)) => (Some(*root), path.as_slice()),
                        None => (None, &[][..]),
                    };
                    self.event(a.span, root, path, tir::OwnershipEventKind::CallArg { parameter, convention });
                    let dest = if p.own { p.name.clone() } else { None };
                    self.with_dest(dest, if p.own { Mode::Move } else { Mode::Use }, a);
                }
            }
            // Building a closure moves each moved-in capture and reads each borrowed one (CL2-CL4).
            K::Closure { captures, .. } => {
                let saved = self.move_dest.take();
                for c in captures {
                    match c.mode {
                        tir::CaptureMode::Move => {
                            if self.is_copy(&c.ty) {
                                self.read_place(c.local, &[], e.span);
                            } else {
                                self.move_place(c.local, &[], e.span);
                            }
                        }
                        _ => self.read_place(c.local, &[], e.span),
                    }
                }
                self.move_dest = saved;
            }
            // Calling an `FnOnce` closure consumes it; an `Fn`/`FnMut` call only reads it (CL6). A closure
            // parameter is owned, so each argument is moved.
            K::ClosureCall { callee, args, kind } => {
                self.expr(callee, if *kind == tir::FnKind::FnOnce { Mode::Move } else { Mode::Use });
                for (i, a) in args.iter().enumerate() {
                    let parameter = format!("#{i}");
                    let place = self.place_of(a);
                    let (root, path) = match &place {
                        Some((root, path)) => (Some(*root), path.as_slice()),
                        None => (None, &[][..]),
                    };
                    self.event(
                        a.span,
                        root,
                        path,
                        tir::OwnershipEventKind::CallArg {
                            parameter: parameter.clone(),
                            convention: tir::CallConvention::Own,
                        },
                    );
                    self.with_dest(None, Mode::Move, a);
                }
            }
            K::StringAsStr(inner) => self.expr(inner, Mode::Use),
            // The value of a block, `if`, or `match` is an owned temporary whatever uses it, so its tail moves
            // out even where the expression is only borrowed (`f({ s })`, `{ s }.len()`; spec/memory-rules.md, MV9).
            K::Block(b) => {
                self.block(b, Mode::Move);
            }
            // A compile-time condition reads only constants, checked like any code.
            K::ConstCond(inner) => self.expr(inner, mode),
            K::ConstAssert { cond, .. } => self.expr(cond, mode),
            K::If(cond, then, other) => self.if_expr(cond, then, other.as_deref()),
            K::While(..)
            | K::Loop(_)
            | K::ForRangeValue { .. }
            | K::ForRange { .. }
            | K::ForArray { .. }
            | K::ForSlice { .. }
            | K::ForMap { .. } => self.loop_expr(e, None),
            K::Labeled(label, inner) => self.loop_expr(inner, Some(label.as_str())),
            K::Match(scrutinee, arms) => {
                self.expr(scrutinee, Mode::Use);
                let entry = self.states.clone();
                // Only the locals declared before the match are live across it: arm bindings get fresh ids and
                // are out of scope afterwards. Restoring and merging just those keeps a wide match linear in its
                // arms instead of arms × every local in the function (issue #1415).
                let live: Vec<usize> =
                    self.declared.iter().enumerate().filter_map(|(i, declared)| declared.then_some(i)).collect();
                let mut live_mask = vec![false; self.states.len()];
                for &i in &live {
                    live_mask[i] = true;
                }
                let root = self.place_of(scrutinee);
                // A pattern can move parts of a tracked place: fields, constant array or `List` indices, and the
                // fields of a `Heap` pointee. A runtime index or a slice element is not tracked.
                let crossing = root.is_some() && !is_tracked_place(&self.env.defs, scrutinee);
                let mut reported = false;
                let mut result: Option<Vec<LocalState>> = None;
                for arm in arms {
                    // Only one arm runs, so its moves are conditional (DBG4).
                    self.conditional += 1;
                    let moves = pattern_moves(&arm.pat);
                    if moves && crossing && !reported {
                        let (code, what) = if is_view_place(scrutinee) {
                            (Code::MOVE_FROM_BORROW, "cannot move out of a slice element")
                        } else {
                            (
                                Code::UNSUPPORTED, // e9000: move-runtime-index-match
                                "matching through a runtime index is not implemented in this compiler yet",
                            )
                        };
                        self.error(code, scrutinee.span, what);
                        reported = true;
                    }
                    for &i in &live {
                        self.states[i] = entry[i].clone();
                    }
                    self.scopes.push(Vec::new());
                    if moves && root.is_none() {
                        self.check_pattern_drop_moves(
                            &arm.pat,
                            &scrutinee.ty,
                            &scrutinee.ty,
                            &mut Vec::new(),
                            scrutinee.span,
                        );
                    }
                    let mut arm_bindings = Vec::new();
                    if !(moves && crossing) {
                        self.bind_pattern(&arm.pat, &scrutinee.ty, &mut Vec::new(), root.as_ref(), scrutinee.span);
                        collect_bindings(&arm.pat, &mut arm_bindings);
                    }
                    if let Some(g) = &arm.guard {
                        self.expr(g, Mode::Use);
                    }
                    self.expr(&arm.body, Mode::Move);
                    self.end_scope(arm.body.span, arm.body.ty != Ty::Never);
                    // A binding of the arm is dropped at the end of the arm (MV8).
                    if arm.body.ty != Ty::Never {
                        for id in arm_bindings.into_iter().rev() {
                            self.drop_event(id, arm.body.span);
                        }
                    }
                    // An arm that does not fall through contributes no state to the code after the match.
                    if arm.body.ty != Ty::Never {
                        match &mut result {
                            Some(acc) => {
                                for &i in &live {
                                    acc[i].merge_with(&self.states[i]);
                                }
                            }
                            None => result = Some(self.states.clone()),
                        }
                    }
                    self.conditional -= 1;
                }
                self.states = result.unwrap_or(entry.clone());
                // Arm-local states are dead after the match; put the entry states back so later exit
                // observations see them as they were before the match, never as an arm left them.
                for (i, state) in self.states.iter_mut().enumerate() {
                    if !live_mask[i] {
                        *state = entry[i].clone();
                    }
                }
            }
            K::Break { label, value } => {
                // The value leaves the loop with the jump, so a move in it counts here (as a `return` value does).
                if let Some(value) = value {
                    self.expr(value, Mode::Move);
                }
                let state = self.states.clone();
                if let Some(index) = self.loop_index(label.as_deref()) {
                    self.loops[index].exits.push(state);
                }
                self.observe_exits();
            }
            K::Continue(label) => {
                if let Some(index) = self.loop_index(label.as_deref()) {
                    self.check_loop_moves(index);
                }
                self.observe_exits();
            }
            K::Return(value) => {
                if let Some(v) = value {
                    self.expr(v, Mode::Move);
                }
                self.observe_exits();
            }
            K::Assign(place, value) | K::OpAssign(_, place, value) => {
                let dest = self.place_of(place).map(|(root, _)| self.locals[root.0].name.clone());
                self.with_dest(dest, Mode::Move, value);
                if let Some((root, path)) = self.place_of(place) {
                    self.place_subexpr(place);
                    if is_tracked_place(&self.env.defs, place) {
                        // Assigning to a field uses the values above it, but not its sibling fields (MV5).
                        self.read_ancestors(root, &path, place.span);
                        // The old value is dropped before the new one is stored (DR4).
                        let ty = place.ty.clone();
                        if self.drop_place_event(root, &path, &ty, place.span) {
                            // A final move can make the scope drop dead, but must not erase a flag this
                            // earlier assignment needs, including one for a moved field (#1593).
                            self.dead_at_exits[root.0] = Some(false);
                        }
                        self.init_place(root, &path);
                    } else {
                        // Assigning through a runtime index is not tracked; using the place only reads the base.
                        self.read_place(root, &path, place.span);
                    }
                } else {
                    self.expr(place, Mode::Use);
                }
            }
            // A built-in place has no drop and is read, then written, in place: the value is used first, as for `=`,
            // and the place must be initialized (spec/compound-assignment.md, CA2).
            K::CompoundAssign(_, place, value) => {
                self.expr(value, Mode::Use);
                self.expr(place, Mode::Use);
            }
            K::Binary(tir::BinOp::And | tir::BinOp::Or, l, r) => {
                self.expr(l, Mode::Use);
                // Only the LHS runs on both paths. A move or reinitialization in the RHS may be skipped,
                // so it cannot kill a debug location (DBG4) or prove a value dead at all exits (DR7).
                self.skipped.push(HashMap::new());
                self.conditional += 1;
                self.expr(r, Mode::Use);
                self.conditional -= 1;
                for (id, before) in self.skipped.pop().expect("a short-circuit RHS is open") {
                    if r.ty == Ty::Never {
                        self.states[id.0] = before;
                    } else {
                        self.states[id.0].merge_with(&before);
                    }
                }
            }
            K::Binary(_, l, r) => {
                self.expr(l, Mode::Use);
                self.expr(r, Mode::Use);
            }
            K::Range { lo, hi, .. } => {
                self.with_dest(None, Mode::Move, lo);
                self.with_dest(None, Mode::Move, hi);
            }
            K::Unary(_, operand) | K::Cast(operand) => self.expr(operand, Mode::Use),
            // The elements of a new aggregate move into the aggregate, not into whatever the aggregate is for.
            K::Array(elems) => {
                for el in elems {
                    self.with_dest(None, Mode::Move, el);
                }
            }
            K::ArrayRepeat(value, _) => self.with_dest(None, Mode::Move, value),
            K::Tuple(elems) => {
                for el in elems {
                    self.with_dest(None, Mode::Move, el);
                }
            }
            K::Struct(fields) | K::Variant(_, fields) => {
                for (_, v) in fields {
                    self.with_dest(None, Mode::Move, v);
                }
            }
        }
    }

    /// A place expression read in `mode`.
    fn place_expr(&mut self, e: &tir::Expr, mode: Mode) {
        self.place_subexpr(e);
        // A place behind a call (the referent of a user `Index` implementation's reference) has no local root
        // the checker can follow. Reading a non-Copy value from it would move out of borrowed content (MV7,
        // `spec/operators.md`, OP10).
        let place = self.place_of(e);
        if mode == Mode::Move && !self.is_copy(&e.ty) && place.is_none() {
            if is_view_place(e) || reaches_static(e) {
                self.error(Code::MOVE_FROM_BORROW, e.span, "cannot move out of borrowed content").help(TRACE_HELP);
            } else if let Some((root_expr, path)) = temp_projection_path(&self.env.defs, e) {
                let root_ty = root_expr.ty.clone();
                self.check_partial_move(&root_ty, &path, e.span);
            } else {
                self.report_runtime_index_move(e.span);
            }
            return;
        }
        let Some((root, path)) = place else { return };
        // The expression's own type is the place's type: an indexed element, a dereferenced pointee, or a field.
        let ty = e.ty.clone();
        if mode == Mode::Move && !self.is_copy(&ty) {
            // A move is tracked through fields, constant array and `List` indices, and `Heap` pointee fields.
            if !is_tracked_place(&self.env.defs, e) {
                if is_view_place(e) {
                    self.error(Code::MOVE_FROM_BORROW, e.span, "cannot move out of borrowed content").help(TRACE_HELP);
                } else {
                    self.report_runtime_index_move(e.span);
                }
                return;
            }
            self.move_place(root, &path, e.span);
        } else {
            if mode == Mode::Move && self.is_copy(&ty) {
                self.event(e.span, Some(root), &path, tir::OwnershipEventKind::Copy);
            }
            self.read_place(root, &path, e.span);
        }
    }

    fn report_runtime_index_move(&mut self, span: Span) {
        self.error(
            Code::UNSUPPORTED, // e9000: move-runtime-index-place
            span,
            "moving a non-Copy value through a runtime index is not implemented in this compiler yet",
        );
    }

    /// Evaluates the parts of a place expression that are not places themselves (indices, a call under a field).
    fn place_subexpr(&mut self, e: &tir::Expr) {
        use tir::ExprKind as K;
        match &e.kind {
            K::Field(base, _) | K::Deref(base) | K::PtrDeref(base) | K::DerefRef(base) => {
                self.place_subexpr(base);
            }
            K::Index(base, index) => {
                self.place_subexpr(base);
                self.expr(index, Mode::Use);
            }
            _ => {
                if self.place_of(e).is_none() {
                    self.expr(e, Mode::Use);
                }
            }
        }
    }

    fn use_local(&mut self, id: LocalId, path: &[usize], span: Span, mode: Mode) {
        if mode == Mode::Move && !self.is_copy(&self.locals[id.0].ty.clone()) {
            self.move_place(id, path, span);
        } else {
            if mode == Mode::Move {
                self.event(span, Some(id), path, tir::OwnershipEventKind::Copy);
            }
            self.read_place(id, path, span);
        }
    }

    fn if_expr(&mut self, cond: &tir::Expr, then: &tir::Block, other: Option<&tir::Expr>) {
        self.expr(cond, Mode::Use);
        let entry = self.states.clone();
        self.conditional += 1;
        let then_falls = self.block(then, Mode::Move);
        let then_state = self.states.clone();
        self.states = entry.clone();
        let else_falls = match other {
            Some(other) => {
                self.expr(other, Mode::Move);
                other.ty != Ty::Never
            }
            None => true,
        };
        self.conditional -= 1;
        // Only the branches that can reach the code after the `if` contribute to its state.
        self.states = match (then_falls, else_falls) {
            (true, true) => {
                let mut after = self.states.clone();
                for (a, b) in then_state.iter().zip(after.iter_mut()) {
                    b.merge_with(a);
                }
                after
            }
            (true, false) => then_state,
            (false, true) => self.states.clone(),
            (false, false) => entry,
        };
    }

    fn outer_locals(&self) -> Vec<LocalId> {
        self.scopes.iter().flatten().copied().collect()
    }

    /// Closes the innermost loop. `base` is the state of a path that runs the loop zero times (the state after
    /// the bounds of a `for`, or after the first evaluation of a `while` condition). `body_falls` is false when
    /// the body always leaves through `break`, `continue`, or `return`, so there is no back edge to check.
    fn finish_loop(&mut self, base: Vec<LocalState>, body_falls: bool) {
        if body_falls {
            let innermost = self.loops.len() - 1;
            self.check_loop_moves(innermost);
        }
        let lp = self.loops.pop().expect("a loop is open");
        let mut after = base;
        for exit in &lp.exits {
            for (a, b) in after.iter_mut().zip(exit) {
                a.merge_with(b);
            }
        }
        if body_falls {
            for (a, b) in after.iter_mut().zip(&self.states) {
                a.merge_with(b);
            }
        }
        self.states = after;
    }

    /// The index of the loop an unlabeled `break` or `continue` names (the innermost), or of the loop with the
    /// given label. `None` when there is no such loop open, which sema has already reported.
    fn loop_index(&self, label: Option<&str>) -> Option<usize> {
        match label {
            None => self.loops.len().checked_sub(1),
            Some(name) => self.loops.iter().rposition(|lp| lp.label.as_deref() == Some(name)),
        }
    }

    /// Reports a move in the body of loop `index` of a value it moved in an earlier iteration (MV3), checked at the
    /// back edge: where the body falls through, or where a `continue` goes on with the loop.
    fn check_loop_moves(&mut self, index: usize) {
        let lp = &self.loops[index];
        let mut reports: Vec<(Vec<usize>, Span)> = Vec::new();
        for ((local, path), span) in &lp.moves {
            if self.states[*local].get(path) != Status::Init {
                reports.push((path.clone(), *span));
            }
        }
        for (_, span) in reports {
            self.error(
                Code::MOVED_IN_LOOP,
                span,
                "this value is moved in a previous loop iteration; reinitialize it before the next one",
            )
            .help(TRACE_HELP);
        }
    }

    // ----- statements, patterns, and blocks ---------------------------------

    /// Checks a block and reports whether it can finish normally. Statements after one that diverges are
    /// unreachable, so they are not checked and the tail is ignored.
    fn block(&mut self, b: &tir::Block, mode: Mode) -> bool {
        self.scopes.push(Vec::new());
        let mut falls = true;
        for s in &b.stmts {
            match s {
                tir::Stmt::Let(pat, init, else_block) => {
                    // `let _ = e` does not bind, so a place in `e` is only read (DR5); an rvalue is a temporary.
                    let init_mode = if matches!(pat, Pat::Wild) { Mode::Use } else { Mode::Move };
                    // A destructuring `let` of a tracked place takes its parts the way `match` does (MV8): the place
                    // is read, and only the non-Copy parts the pattern binds move out of it. The rest stays in the
                    // place (`spec/rest-patterns.md`, RP2; `spec/struct-update.md`, SU4).
                    let root = if destructures(pat) && is_tracked_place(&self.env.defs, init) {
                        self.place_of(init)
                    } else {
                        None
                    };
                    match &root {
                        Some(_) => self.expr(init, Mode::Use),
                        None => {
                            // The value a `let` binds is where a move in its initializer goes (`move a -> b`).
                            let dest = if init_mode == Mode::Move { single_binding(pat, self.locals) } else { None };
                            self.with_dest(dest, init_mode, init);
                        }
                    }
                    // `let _ = e` binds nothing, so a value it leaves is a temporary (DR5).
                    if matches!(pat, Pat::Wild) && self.env.defs.needs_drop(&init.ty) {
                        let at = Span::new(init.span.file, init.span.hi.saturating_sub(1), init.span.hi);
                        self.event(at, None, &[], tir::OwnershipEventKind::Drop { conditional: false });
                    }
                    if init.ty == Ty::Never {
                        falls = false;
                        break;
                    }
                    if let Some(else_block) = else_block {
                        // The block runs only when the pattern fails, so its moves are conditional (DBG4).
                        let after_init = self.states.clone();
                        self.conditional += 1;
                        self.block(else_block, Mode::Use);
                        self.conditional -= 1;
                        self.states = after_init;
                    }
                    let ty = init.ty.clone();
                    if root.is_none() && pattern_moves(pat) {
                        self.check_pattern_drop_moves(pat, &ty, &ty, &mut Vec::new(), init.span);
                    }
                    self.bind_pattern(pat, &ty, &mut Vec::new(), root.as_ref(), init.span);
                    let mut bound = Vec::new();
                    collect_bindings(pat, &mut bound);
                    for id in bound {
                        self.init_place(id, &[]);
                        self.scopes.last_mut().expect("a scope is open").push(id);
                    }
                }
                tir::Stmt::Expr(e) => {
                    self.expr(e, Mode::Move);
                    // A value the statement leaves behind is a temporary, dropped at the end of the statement
                    // (DR5).
                    if self.env.defs.needs_drop(&e.ty) {
                        let at = Span::new(e.span.file, e.span.hi.saturating_sub(1), e.span.hi);
                        self.event(at, None, &[], tir::OwnershipEventKind::Drop { conditional: false });
                    }
                    if e.ty == Ty::Never {
                        falls = false;
                        break;
                    }
                }
            }
        }
        if falls && let Some(tail) = &b.tail {
            self.expr(tail, mode);
            if tail.ty == Ty::Never {
                falls = false;
            }
        }
        if falls {
            self.observe_exits();
        }
        self.end_scope(b.close, falls);
        falls
    }

    /// Initializes the bindings of `pat` and marks the parts it moves out of `root` (MV8). `root` is the
    /// scrutinee place, when it is a place.
    fn bind_pattern(
        &mut self,
        pat: &Pat,
        ty: &Ty,
        path: &mut Vec<usize>,
        root: Option<&(LocalId, Vec<usize>)>,
        span: Span,
    ) {
        match pat {
            Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Str(_) | Pat::Range(..) => {}
            Pat::Binding(id, mode) => {
                self.init_binding(*id, *mode, path, root, span);
            }
            Pat::At(id, mode, inner) => {
                self.init_binding(*id, *mode, path, root, span);
                self.bind_pattern(inner, ty, path, root, span);
            }
            Pat::Or(alts) => {
                for alt in alts {
                    self.bind_pattern(alt, ty, path, root, span);
                }
            }
            Pat::Slice { prefix, rest, suffix } => {
                self.bind_slice(prefix, rest.as_deref(), suffix, ty, path, root, span);
            }
            Pat::Product(subs) => {
                let tys: Vec<Ty> = match ty {
                    Ty::Tuple(ts) => ts.clone(),
                    Ty::Struct(a) => self.env.defs.structs[a.id].fields.iter().map(|f| f.ty.clone()).collect(),
                    Ty::Unit => Vec::new(),
                    _ => return,
                };
                for (i, sub) in subs.iter().enumerate() {
                    let Some(sub_ty) = tys.get(i) else { continue };
                    path.push(i);
                    self.bind_pattern(sub, sub_ty, path, root, span);
                    path.pop();
                }
            }
            Pat::Variant(index, subs) => {
                let Ty::Enum(a) = ty else { return };
                let tys: Vec<Ty> =
                    self.env.defs.enums[a.id].variants[*index].fields.iter().map(|f| f.ty.clone()).collect();
                for (i, sub) in subs.iter().enumerate() {
                    let Some(sub_ty) = tys.get(i) else { continue };
                    path.push(*index);
                    path.push(i);
                    self.bind_pattern(sub, sub_ty, path, root, span);
                    path.pop();
                    path.pop();
                }
            }
        }
    }

    /// Binds an array or slice pattern (`spec/array-patterns.md`, AP9). An array's elements are constant indices of
    /// its place, so a move of one is a partial move of that element, and a rest binding moves each element it covers.
    /// A slice is a view, so a binding cannot move out of it: E0101, and the bindings are only initialized.
    #[allow(clippy::too_many_arguments)]
    fn bind_slice(
        &mut self,
        prefix: &[Pat],
        rest: Option<&Pat>,
        suffix: &[Pat],
        ty: &Ty,
        path: &mut Vec<usize>,
        root: Option<&(LocalId, Vec<usize>)>,
        span: Span,
    ) {
        match ty {
            Ty::Array(elem, n) => {
                let elem = (**elem).clone();
                let suffix_start = (*n as usize).saturating_sub(suffix.len());
                for (i, sub) in prefix.iter().enumerate() {
                    path.push(i);
                    self.bind_pattern(sub, &elem, path, root, span);
                    path.pop();
                }
                if let Some(Pat::Binding(id, mode)) = rest {
                    // The rest is a new array: it is initialized here, and each element it takes is a partial move.
                    self.init_binding(*id, *mode, &[], None, span);
                    if *mode == BindMode::Move
                        && let Some((root, base)) = root
                    {
                        let dest = self.locals[id.0].name.clone();
                        let saved = self.move_dest.replace(dest);
                        for i in prefix.len()..suffix_start {
                            let mut full = base.clone();
                            full.extend_from_slice(path);
                            full.push(i);
                            self.move_place(*root, &full, span);
                        }
                        self.move_dest = saved;
                    }
                }
                for (j, sub) in suffix.iter().enumerate() {
                    path.push(suffix_start + j);
                    self.bind_pattern(sub, &elem, path, root, span);
                    path.pop();
                }
            }
            Ty::Slice(elem) => {
                let elem = (**elem).clone();
                if prefix.iter().chain(rest).chain(suffix).any(pattern_moves) {
                    self.error(Code::MOVE_FROM_BORROW, span, "cannot move out of a slice element");
                }
                for sub in prefix.iter().chain(rest).chain(suffix) {
                    self.bind_pattern(sub, &elem, &mut Vec::new(), None, span);
                }
            }
            _ => {}
        }
    }

    /// The move checks of an array or slice pattern whose scrutinee has no tracked place (a temporary, or a `let`
    /// initializer): the same rules as [`Self::bind_slice`], without the moves.
    #[allow(clippy::too_many_arguments)]
    fn check_slice_drop_moves(
        &mut self,
        prefix: &[Pat],
        rest: Option<&Pat>,
        suffix: &[Pat],
        root_ty: &Ty,
        ty: &Ty,
        path: &mut Vec<usize>,
        span: Span,
    ) {
        match ty {
            Ty::Array(elem, n) => {
                let elem = (**elem).clone();
                let suffix_start = (*n as usize).saturating_sub(suffix.len());
                for (i, sub) in prefix.iter().enumerate() {
                    path.push(i);
                    self.check_pattern_drop_moves(sub, root_ty, &elem, path, span);
                    path.pop();
                }
                if let Some(Pat::Binding(_, BindMode::Move)) = rest {
                    for i in prefix.len()..suffix_start {
                        path.push(i);
                        self.check_partial_move(root_ty, path, span);
                        path.pop();
                    }
                }
                for (j, sub) in suffix.iter().enumerate() {
                    path.push(suffix_start + j);
                    self.check_pattern_drop_moves(sub, root_ty, &elem, path, span);
                    path.pop();
                }
            }
            Ty::Slice(_) if prefix.iter().chain(rest).chain(suffix).any(pattern_moves) => {
                self.error(Code::MOVE_FROM_BORROW, span, "cannot move out of a slice element");
            }
            _ => {}
        }
    }

    fn init_binding(
        &mut self,
        id: LocalId,
        mode: BindMode,
        path: &[usize],
        root: Option<&(LocalId, Vec<usize>)>,
        span: Span,
    ) {
        self.init_place(id, &[]);
        if mode == BindMode::Move
            && let Some((root, base)) = root
        {
            let mut full = base.clone();
            full.extend_from_slice(path);
            let dest = self.locals[id.0].name.clone();
            let saved = self.move_dest.replace(dest);
            self.move_place(*root, &full, span);
            self.move_dest = saved;
        }
    }
}

/// An array or a `List`: a constant index into one selects an element of the tracked path.
fn is_indexed_place(defs: &TypeDefs, ty: &Ty) -> bool {
    matches!(ty, Ty::Array(..)) || defs.list_parts(ty).is_some()
}

/// A place the analysis can follow as a path in the local's type: a local, its fields, constant array and
/// `List` indices, and the fields of a `Heap` pointee.
fn is_tracked_place(defs: &TypeDefs, e: &tir::Expr) -> bool {
    match &e.kind {
        tir::ExprKind::Local(_) => true,
        tir::ExprKind::Field(base, _) => is_tracked_place(defs, base),
        tir::ExprKind::Index(base, index) => {
            is_tracked_place(defs, base) && is_indexed_place(defs, &base.ty) && constant_index(index).is_some()
        }
        tir::ExprKind::Deref(base) => is_tracked_place(defs, base) && matches!(base.ty, Ty::Heap(_, _)),
        _ => false,
    }
}

/// Whether a place expression goes through a reference or a slice, so its storage belongs to someone else.
/// Whether a place is part of a static, whose storage no function owns (spec/globals.md, GL3).
fn reaches_static(e: &tir::Expr) -> bool {
    match &e.kind {
        tir::ExprKind::Static(_) => true,
        tir::ExprKind::Field(base, _) | tir::ExprKind::Index(base, _) | tir::ExprKind::Deref(base) => {
            reaches_static(base)
        }
        _ => false,
    }
}

fn is_view_place(e: &tir::Expr) -> bool {
    match &e.kind {
        tir::ExprKind::DerefRef(_) | tir::ExprKind::PtrDeref(_) => true,
        tir::ExprKind::Index(base, _) => is_view_place(base) || matches!(base.ty, Ty::Slice(_)),
        tir::ExprKind::Field(base, _) | tir::ExprKind::Deref(base) => is_view_place(base),
        _ => false,
    }
}

/// Whether `pat` takes parts of its scrutinee rather than the whole value: every pattern but a plain binding, `name @`
/// binding, or `_`.
fn destructures(pat: &Pat) -> bool {
    !matches!(pat, Pat::Binding(..) | Pat::At(..) | Pat::Wild)
}

/// Whether any binding in `pat` takes its value by moving it out of the scrutinee.
fn pattern_moves(pat: &Pat) -> bool {
    match pat {
        Pat::Binding(_, BindMode::Move) => true,
        Pat::At(_, BindMode::Move, _) => true,
        Pat::At(_, _, inner) => pattern_moves(inner),
        Pat::Or(alts) => alts.iter().any(pattern_moves),
        Pat::Product(subs) | Pat::Variant(_, subs) => subs.iter().any(pattern_moves),
        Pat::Slice { prefix, rest, suffix } => prefix.iter().chain(rest.as_deref()).chain(suffix).any(pattern_moves),
        _ => false,
    }
}

/// The name a `let` pattern binds, when it binds exactly one name: the destination of a move in its initializer.
fn single_binding(pat: &Pat, locals: &[tir::Local]) -> Option<String> {
    let mut ids = Vec::new();
    collect_bindings(pat, &mut ids);
    match ids.as_slice() {
        [id] => locals.get(id.0).map(|local| local.name.clone()),
        _ => None,
    }
}

fn collect_bindings(pat: &Pat, out: &mut Vec<LocalId>) {
    match pat {
        Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Str(_) | Pat::Range(..) => {}
        Pat::Binding(id, _) => out.push(*id),
        Pat::At(id, _, inner) => {
            out.push(*id);
            collect_bindings(inner, out);
        }
        Pat::Or(alts) => {
            if let Some(first) = alts.first() {
                collect_bindings(first, out);
            }
        }
        Pat::Product(subs) | Pat::Variant(_, subs) => subs.iter().for_each(|s| collect_bindings(s, out)),
        Pat::Slice { prefix, rest, suffix } => {
            for s in prefix.iter().chain(rest.as_deref()).chain(suffix) {
                collect_bindings(s, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use carrot_diag::FileId;

    fn span(lo: u32) -> Span {
        Span::new(FileId(0), lo, lo + 1)
    }

    #[test]
    fn statuses_merge_to_maybe_only_when_they_differ() {
        assert_eq!(Status::Init.merge(Status::Init), Status::Init);
        assert_eq!(Status::Moved.merge(Status::Moved), Status::Moved);
        assert_eq!(Status::Maybe.merge(Status::Maybe), Status::Maybe);
        assert_eq!(Status::Init.merge(Status::Moved), Status::Maybe);
        assert_eq!(Status::Moved.merge(Status::Init), Status::Maybe);
        assert_eq!(Status::Moved.merge(Status::Maybe), Status::Maybe);
    }

    #[test]
    fn paths_inherit_the_state_of_their_parent() {
        let mut state = LocalState::default();
        assert_eq!(state.get(&[]), Status::Init);
        assert_eq!(state.get(&[0, 1]), Status::Init);
        state.move_out(&[0], span(4));
        assert_eq!(state.get(&[0]), Status::Moved);
        assert_eq!(state.get(&[0, 1]), Status::Moved, "a path inherits from its parent");
        assert_eq!(state.get(&[1]), Status::Init);
        assert_eq!(state.moved_span(&[0, 7]), Some(span(4)));
        assert_eq!(state.moved_span(&[1]), None);
        assert!(state.has_moved_inside(&[]));
        assert!(!state.has_moved_inside(&[0]));
        assert!(!state.has_moved_inside(&[1]));
    }

    #[test]
    fn moving_marks_tracked_descendants_and_reinit_clears_them() {
        let mut state = LocalState::default();
        state.move_out(&[1, 2], span(1));
        state.move_out(&[1, 3], span(2));
        assert_eq!(state.get(&[1, 2]), Status::Moved);
        assert_eq!(state.get(&[1, 3]), Status::Moved);
        state.reinit(&[1]);
        assert_eq!(state.get(&[1]), Status::Init);
        assert_eq!(state.get(&[1, 2]), Status::Init);
        assert_eq!(state.get(&[1, 3]), Status::Init);
    }

    #[test]
    fn merging_a_moved_path_with_an_initialized_one_makes_it_maybe() {
        let mut moved = LocalState::default();
        moved.move_out(&[0], span(5));
        moved.merge_with(&LocalState::default());
        assert_eq!(moved.get(&[0]), Status::Maybe);
        assert_eq!(moved.moved_span(&[0]), None, "a maybe-moved path has no single move site");
    }

    #[test]
    fn merging_two_moves_keeps_the_first_move_site() {
        let mut a = LocalState::default();
        a.move_out(&[0], span(1));
        let mut b = LocalState::default();
        b.move_out(&[0], span(9));
        a.merge_with(&b);
        assert_eq!(a.get(&[0]), Status::Moved);
        assert_eq!(a.moved_span(&[0]), Some(span(1)));
    }

    #[test]
    fn merging_initialized_paths_drops_their_entries() {
        let mut a = LocalState::default();
        a.move_out(&[0], span(1));
        a.reinit(&[0]);
        let mut b = LocalState::default();
        b.move_out(&[0], span(2));
        b.reinit(&[0]);
        a.merge_with(&b);
        assert!(a.paths.is_empty(), "an initialized place needs no entry");
    }
}
