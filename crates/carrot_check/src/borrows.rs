//! The borrow checker (memory-rules.md, RF).
//!
//! Loans are created by `&`/`&mut`, by slicing and `as_str`, and by calling a function whose second-class result
//! is derived from an argument (RF5). A loan lives from its creation to the last use of the locals that hold it
//! (RF2); reusing the storage while the loan is live is E0111.
//!
//! Liveness is computed per statement: for every local, the highest top-level statement index that uses it. A
//! statement nested in a loop is part of the enclosing top-level statement, so a loan used inside a loop is live
//! for the whole loop. This is conservative for liveness and simple to keep sound, which is the right trade for
//! the stage 0 analysis.

use crate::Env;
use carrot_diag::{Code, Diagnostics, Span};
use carrot_tir::visit::Visit as _;
use carrot_tir::{self as tir, BindMode, LocalId, Pat, Ty};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Access {
    /// A read, and a shared borrow: only a live mutable loan conflicts.
    Read,
    /// A write: any live loan conflicts.
    Write,
    /// `&mut place`: any live loan conflicts.
    BorrowMut,
    /// A move: any live loan conflicts.
    Move,
}

struct Loan {
    root: LocalId,
    path: Vec<usize>,
    mutable: bool,
    /// The locals that hold the reference, a copy of it, or a view derived from it.
    holders: Vec<LocalId>,
    /// The top-level statement the loan was created in; with no holders it lives only there.
    start: usize,
    /// Where the borrow was created, for the explanation of a conflict (issue #593).
    span: Span,
    /// A loan taken by a task of a `scope`: it lasts to the end of the scope body, whatever holds it (TK7).
    pinned: bool,
    /// The receiver-result loan of a direct shared Map.get used as a synthetic match scrutinee.
    shared_map_result: bool,
}

struct Checker<'a> {
    env: Env<'a>,
    locals: &'a [tir::Local],
    last_use: Vec<Option<usize>>,
    loans: Vec<Loan>,
    /// The top-level statement being checked.
    stmt: usize,
    /// Set while a call under `*` is checked: its reference result is consumed by the dereference, so no result
    /// loan is recorded for it (`spec/operators.md`, OP10).
    skip_result_loan: bool,
    /// How many loops enclose the expression being checked.
    loop_depth: usize,
    /// A while condition can be evaluated again before the match's usual enclosing statement is left.
    in_while_condition: bool,
    /// The captured variables of the closure being checked: the only places a scoped task may borrow, because every
    /// local of the scope body is gone before the scope waits for its tasks.
    outer: &'a [LocalId],
    reported: Vec<Span>,
    diags: &'a mut Diagnostics,
    /// The borrow events of the body, in source order (`spec/check.md`, CK10).
    events: Vec<tir::OwnershipEvent>,
    /// Set while a call the compiler generated (an interpolated string's formatter) is checked: its borrows are
    /// real, but they are not facts about the source the lens shows.
    suppress_events: bool,
}

/// Checks the borrows of one function body and returns the events it observed.
pub(crate) fn check(
    f: &tir::Function,
    env: Env,
    outer: &[LocalId],
    diags: &mut Diagnostics,
) -> Vec<tir::OwnershipEvent> {
    let mut last_use = vec![None; f.locals.len()];
    for (i, stmt) in f.body.stmts.iter().enumerate() {
        uses_stmt(stmt, i, &mut last_use);
    }
    if let Some(tail) = &f.body.tail {
        uses_expr(tail, f.body.stmts.len(), &mut last_use);
    }
    let mut cx = Checker {
        env,
        locals: &f.locals,
        last_use,
        loans: Vec::new(),
        stmt: 0,
        skip_result_loan: false,
        loop_depth: 0,
        in_while_condition: false,
        outer,
        reported: Vec::new(),
        diags,
        events: Vec::new(),
        suppress_events: false,
    };
    cx.body(&f.body);
    cx.events
}

impl<'a> Checker<'a> {
    fn error(&mut self, span: Span, loan: Option<(Span, bool)>) {
        if self.reported.contains(&span) {
            return;
        }
        self.reported.push(span);
        let created = loan;
        let error =
            self.diags.error(Code::BORROW_CONFLICT, span, "this access conflicts with a borrow that is still live");
        error.label(span, "conflicting access here");
        if let Some((created, mutable)) = created
            && created != span
        {
            error.label(
                created,
                if mutable { "the exclusive borrow is created here" } else { "the borrow is created here" },
            );
        }
        error.note_without_span("spec/memory-rules.md, RF2: a value cannot be accessed while exclusively borrowed, or mutated while borrowed");
        error.help(crate::moves::TRACE_HELP);
    }

    fn is_copy(&self, ty: &Ty) -> bool {
        self.env.defs.is_copy(ty)
    }

    fn loan_live(&self, loan: &Loan, stmt: usize) -> bool {
        if loan.start > stmt {
            return false;
        }
        if loan.pinned {
            return true;
        }
        let mut end: Option<usize> = None;
        for holder in &loan.holders {
            if let Some(last) = self.last_use[holder.0] {
                end = Some(end.map_or(last, |e: usize| e.max(last)));
            }
        }
        match end {
            Some(end) => end >= stmt,
            None => loan.start == stmt,
        }
    }

    fn conflict(&self, e: &tir::Expr, access: Access) -> Option<&Loan> {
        let (root, path, _) = carrot_tir::place::tir_place(e)?;
        self.loans.iter().find(|loan| {
            loan.root == root
                && (path.starts_with(&loan.path) || loan.path.starts_with(&path))
                && self.loan_live(loan, self.stmt)
                && match access {
                    Access::Read => loan.mutable,
                    Access::Write | Access::BorrowMut | Access::Move => true,
                }
        })
    }

    /// Checks an access to the place `e`, then evaluates the parts of it that are not the place itself (indices,
    /// calls under a field).
    fn access_place(&mut self, e: &tir::Expr, access: Access) {
        let loan = self.conflict(e, access).map(|loan| (loan.span, loan.mutable));
        if loan.is_some() {
            self.error(e.span, loan);
        }
        self.place_subexpr(e);
    }

    fn place_subexpr(&mut self, e: &tir::Expr) {
        use tir::ExprKind as K;
        match &e.kind {
            K::Local(_) => {}
            // A reference returned by a call and consumed by `*` lasts only for this access: its result loan is
            // skipped, and a re-borrow of the referent is recorded through the call's origin by `add_loan`.
            K::DerefRef(base) => {
                let saved = self.skip_result_loan;
                self.skip_result_loan = true;
                self.place_subexpr(base);
                self.skip_result_loan = saved;
            }
            K::Field(base, _) | K::Deref(base) | K::PtrDeref(base) => self.place_subexpr(base),
            K::Index(base, index) => {
                self.place_subexpr(base);
                self.expr(index, Mode::Use);
            }
            _ => self.expr(e, Mode::Use),
        }
    }

    /// The place for a shared reference. Only a written borrow can gain the owning field prefix;
    /// ordinary access places, exclusive loans and EX1 keep their conservative paths.
    fn shared_ref_place(&self, reference: Span, place: &tir::Expr) -> Option<tir::place::Place> {
        let (root, path, direct) = tir::place::tir_place(place)?;
        // The unary expression includes a leading `&` (and possibly parentheses). Repeated
        // format arguments synthesize a shared Ref with exactly the operand's span instead.
        if !direct
            && path.is_empty()
            && reference.file == place.span.file
            && reference.lo < place.span.lo
            && place.span.lo < place.span.hi
            && place.span.hi <= reference.hi
            && let Some(owner) = self.owned_index_field(place)
        {
            return Some(owner);
        }
        Some((root, path))
    }

    /// Retain the direct owning field before a single built-in index. Never keep an element index
    /// or element field, and do not look through a reference stored in a field or an indexed element.
    fn owned_index_field(&self, e: &tir::Expr) -> Option<tir::place::Place> {
        use tir::ExprKind as K;
        let mut indexed = e;
        while let K::Field(base, _) = &indexed.kind {
            if indexed.ty.is_second_class() {
                return None;
            }
            indexed = base;
        }
        let K::Index(container, _) = &indexed.kind else { return None };
        if indexed.ty.is_second_class() || !self.owns_index_storage(&container.ty) {
            return None;
        }

        let mut owner = container.as_ref();
        let mut fields = Vec::new();
        while let K::Field(base, field) = &owner.kind {
            if owner.ty.is_second_class() {
                return None;
            }
            fields.push(*field);
            owner = base;
        }
        if fields.is_empty() || owner.ty.is_second_class() {
            return None;
        }
        let root = match &owner.kind {
            K::Local(id) if matches!(self.locals[id.0].kind, tir::LocalKind::Owned | tir::LocalKind::OwnParam) => *id,
            K::DerefRef(base) => {
                // ABI dereference of a direct exclusive parameter (the usual &mut self). Further
                // dereferences, including a reborrow stored in a local, have no proof of ownership here.
                let K::Local(id) = base.kind else { return None };
                let local = &self.locals[id.0];
                if !local.ref_param
                    || !matches!(&local.ty, Ty::Ref { mutable: true, inner } if inner.as_ref() == &owner.ty)
                {
                    return None;
                }
                id
            }
            _ => return None,
        };
        fields.reverse();
        Some((root, fields))
    }

    fn owns_index_storage(&self, ty: &Ty) -> bool {
        if ty.is_second_class() {
            return false;
        }
        match ty {
            Ty::Array(..) => true,
            Ty::Struct(list) => {
                let def = &self.env.defs.structs[list.id];
                if def.lang != Some(tir::LangItem::List) {
                    return false;
                }
                // The allocator field of the language's List is canonical. Do not accept a custom
                // allocator merely because its display name ends in "Global".
                matches!(
                    def.fields.last().map(|field| &field.ty),
                    Some(Ty::Struct(alloc)) if self.env.defs.structs[alloc.id].name == "std.alloc.Global"
                )
            }
            _ => false,
        }
    }

    /// Records a loan on the place `e`, if it is one. Its holders are attached by the enclosing `let`.
    fn add_loan(&mut self, e: &tir::Expr, mutable: bool) {
        match tir::place::tir_place(e) {
            Some((root, path, _)) => self.record_loan(root, path, e.span, mutable),
            None => {
                for (root, path) in self.reference_origin(e) {
                    self.record_loan(root, path, e.span, mutable);
                }
            }
        }
    }

    fn record_loan(&mut self, root: LocalId, path: Vec<usize>, span: Span, mutable: bool) {
        let kind = if mutable { tir::OwnershipEventKind::BorrowMut } else { tir::OwnershipEventKind::BorrowRead };
        if !self.suppress_events && !self.locals[root.0].name.starts_with("__") {
            self.events.push(tir::OwnershipEvent { span, local: Some(root), path: path.clone(), kind });
        }
        self.loans.push(Loan {
            root,
            path,
            mutable,
            holders: Vec::new(),
            start: self.stmt,
            span,
            pinned: false,
            shared_map_result: false,
        });
    }

    /// Records an exclusive borrow that a call takes without a `&mut` expression in the source (`mut` arguments,
    /// mutating methods, and the cases a method's `self` convention makes exclusive).
    fn add_exclusive_access(&mut self, e: &tir::Expr) {
        if let Some((root, path, _)) = carrot_tir::place::tir_place(e)
            && !self.suppress_events
            && !self.locals[root.0].name.starts_with("__")
        {
            self.events.push(tir::OwnershipEvent {
                span: e.span,
                local: Some(root),
                path,
                kind: tir::OwnershipEventKind::BorrowMut,
            });
        }
    }

    /// The storage a borrowed expression views when it is not itself a plain place: a call's reference result
    /// derives from its origin argument (RF5). A user `Index` implementation lowers to exactly such a call, so a
    /// re-borrow of an element (`&mut v[i]`) is tracked against the container (`spec/operators.md`, OP10).
    fn reference_origin(&self, e: &tir::Expr) -> Vec<(LocalId, Vec<usize>)> {
        use tir::ExprKind as K;
        match &e.kind {
            K::DerefRef(base) | K::Field(base, _) => self.reference_origin(base),
            K::Call(f, args, _) => {
                let Some(sig) = self.env.sigs.get(f.0) else { return Vec::new() };
                // A chainable view (`xs.iter()`, `xs.as_slice()`) takes its loan where its receiver is a place, and
                // `mut self` on it must not borrow the view's source exclusively.
                if !sig.ret.is_second_class() || matches!(sig.ret, Ty::Slice(_) | Ty::Str) {
                    return Vec::new();
                }
                // A result that derives from several arguments (a struct holding views of two sources) borrows
                // from the storage of each of them (RT3a).
                let mut places = Vec::new();
                for index in &sig.ret_origins {
                    let Some(arg) = args.get(*index) else { continue };
                    match carrot_tir::place::tir_place(arg) {
                        Some((root, path, _)) => places.push((root, path)),
                        None => places.extend(self.reference_origin(arg)),
                    }
                }
                places
            }
            _ => Vec::new(),
        }
    }

    /// Identify an exclusive loan held only by a fresh Option<&mut T>. Binding patterns are lowered to
    /// { let __match = value; match __match { ... } }; patterns without bindings match the call directly.
    /// Keep a source-level binding, any other live holder, pinned task or ambiguous set of origins conservative.
    fn lookup_loan(&self, scrutinee: &tir::Expr, start: usize) -> Option<usize> {
        if !matches!(self.env.defs.option_payload(&scrutinee.ty), Some(Ty::Ref { mutable: true, .. })) {
            return None;
        }
        let (from, holder) = match scrutinee.kind {
            tir::ExprKind::Local(id) if self.locals[id.0].kind == tir::LocalKind::Scrutinee => (0, Some(id)),
            tir::ExprKind::Method(..) | tir::ExprKind::Call(..) => (start, None),
            _ => return None,
        };
        let mut candidates =
            (from..self.loans.len()).rev().take_while(|&i| self.loans[i].start == self.stmt).filter(|&i| {
                let loan = &self.loans[i];
                loan.mutable && !loan.pinned && loan.holders == holder.as_slice()
            });
        let loan = candidates.next()?;
        candidates.next().is_none().then_some(loan)
    }

    /// Tag just the receiver-result loan of the direct standard shared lookup. Arguments can take their
    /// own temporary loans first (for example the key); those are not proof of a returned reference.
    fn mark_shared_map_lookup(&mut self, pat: &Pat, init: &tir::Expr, start: usize) {
        use tir::ExprKind as K;
        let Pat::Binding(holder, _) = pat else { return };
        if self.locals[holder.0].kind != tir::LocalKind::Scrutinee || self.skip_result_loan {
            return;
        }
        let K::Call(callee, args, _) = &init.kind else { return };
        let [receiver, _key] = args.as_slice() else { return };
        let Some((_, value, _)) = self.env.defs.map_parts(&receiver.ty) else { return };
        if !matches!(self.env.defs.option_payload(&init.ty), Some(Ty::Ref { mutable: false, inner }) if inner.as_ref() == value)
            || !self
                .env
                .functions
                .get(callee.0)
                .is_some_and(|f| f.name.starts_with("std.map.Map<") && f.name.ends_with(">.get"))
        {
            return;
        }
        let Some(sig) = self.env.sigs.get(callee.0) else { return };
        if !sig.has_self
            || sig.ret != init.ty
            || sig.ret_through
            || sig.ret_origins.as_slice() != [0]
            || !sig.params.first().is_some_and(|p| !p.own && !p.exclusive)
        {
            return;
        }
        let Some((root, path, _)) = tir::place::tir_place(receiver) else { return };
        // `call` records this single direct origin after evaluating every argument. Match its exact place as
        // well: an older argument/temporary loan does not represent the lookup result.
        if let Some(loan) = self.loans.get_mut(start..).and_then(|fresh| fresh.last_mut())
            && !loan.mutable
            && !loan.pinned
            && loan.span == receiver.span
            && loan.root == root
            && loan.path == path
            && loan.holders.as_slice() == [*holder]
        {
            loan.shared_map_result = true;
        }
    }

    /// A full Some(binding) followed by a guardless None/fallback can reach its second arm only on absence.
    fn shared_map_lookup_loan(
        &self,
        scrutinee: &tir::Expr,
        arms: &[tir::Arm],
        result: &Ty,
    ) -> Option<(usize, LocalId, LocalId)> {
        if self.loop_depth != 0 || self.in_while_condition || *result != Ty::Unit && !plain_scalar(result) {
            return None;
        }
        let tir::ExprKind::Local(holder) = scrutinee.kind else { return None };
        if self.locals[holder.0].kind != tir::LocalKind::Scrutinee
            || !matches!(self.env.defs.option_payload(&scrutinee.ty), Some(Ty::Ref { mutable: false, .. }))
        {
            return None;
        }
        let [present, absent] = arms else { return None };
        let Pat::Variant(1, fields) = &present.pat else { return None };
        let [Pat::Binding(payload, _)] = fields.as_slice() else { return None };
        if present.guard.is_some()
            || absent.guard.is_some()
            || self.locals[payload.0].mutable
            || !(matches!(absent.pat, Pat::Wild) || matches!(&absent.pat, Pat::Variant(0, fields) if fields.is_empty()))
        {
            return None;
        }
        let mut candidates = self
            .loans
            .iter()
            .enumerate()
            .rev()
            .take_while(|(_, loan)| loan.start == self.stmt)
            .filter(|(_, loan)| loan.shared_map_result && !loan.pinned && loan.holders.as_slice() == [holder]);
        let (index, _) = candidates.next()?;
        candidates.next().is_none().then_some((index, holder, *payload))
    }

    // ----- statements ---------------------------------------------------------

    fn body(&mut self, b: &tir::Block) {
        for (i, stmt) in b.stmts.iter().enumerate() {
            self.stmt = i;
            self.statement(stmt);
        }
        self.stmt = b.stmts.len();
        if let Some(tail) = &b.tail {
            self.expr(tail, Mode::Use);
        }
    }

    fn loop_block(&mut self, b: &tir::Block) {
        self.loop_depth += 1;
        self.block(b);
        self.loop_depth -= 1;
    }

    fn block(&mut self, b: &tir::Block) {
        for stmt in &b.stmts {
            self.statement(stmt);
        }
        if let Some(tail) = &b.tail {
            self.expr(tail, Mode::Use);
        }
    }

    fn statement(&mut self, stmt: &tir::Stmt) {
        let start = self.loans.len();
        match stmt {
            tir::Stmt::Let(pat, init, else_block) => {
                // `let _ = e` only reads a place; any other pattern takes the value (moves are checked elsewhere).
                let mode = if matches!(pat, Pat::Wild) { Mode::Use } else { Mode::Move };
                self.expr(init, mode);
                if let Some(else_block) = else_block {
                    self.block(else_block);
                }
                self.attach_holders(pat, init, start);
                if else_block.is_none() {
                    self.end_loop_bool_local_loan(pat, init, start);
                    self.mark_shared_map_lookup(pat, init, start);
                }
            }
            tir::Stmt::Expr(e) => self.expr(e, Mode::Move),
        }
        // Any loan created by this statement that no used binding holds and no scoped task pinned ends with the
        // statement (RF2 / DR5), even inside a nested block whose statements share `self.stmt`.
        let mut i = start;
        while i < self.loans.len() {
            let loan = &self.loans[i];
            let held = loan.holders.iter().any(|h| self.last_use[h.0].is_some());
            if !loan.pinned && !held {
                self.loans.remove(i);
            } else {
                i += 1;
            }
        }
    }

    /// Gives the loans created by a `let` initializer to the bindings that hold them, and extends loans held by
    /// locals the initializer copies from.
    fn attach_holders(&mut self, pat: &Pat, init: &tir::Expr, start: usize) {
        let mut holders = Vec::new();
        view_bindings(pat, self.locals, &mut holders);
        let mut used = Vec::new();
        locals_used(init, &mut used);
        self.hold(&holders, &used, start);
    }

    /// Makes `holders` hold the loans created since `start` and the loans held by any of the locals in `used`.
    fn hold(&mut self, holders: &[LocalId], used: &[LocalId], start: usize) {
        if holders.is_empty() {
            return;
        }
        for (i, loan) in self.loans.iter_mut().enumerate() {
            if i >= start {
                // A loan created by this initializer belongs to the binding.
                for id in holders {
                    if !loan.holders.contains(id) {
                        loan.holders.push(*id);
                    }
                }
            } else if loan.holders.iter().any(|h| used.contains(h)) {
                // `let q = r`: q carries a copy of the reference or a view derived from it.
                for id in holders {
                    if !loan.holders.contains(id) {
                        loan.holders.push(*id);
                    }
                }
            }
        }
    }

    // ----- expressions --------------------------------------------------------

    fn expr(&mut self, e: &tir::Expr, mode: Mode) {
        use tir::ExprKind as K;
        match &e.kind {
            K::CFunction { .. }
            | K::Unit
            | K::Bool(_)
            | K::Int(_)
            | K::Float(_)
            | K::Char(_)
            | K::Str(_)
            | K::Bytes(_)
            | K::Const(_)
            | K::Static(_)
            | K::Continue(_)
            | K::LayoutOf { .. } => {}
            K::Break { value, .. } => {
                if let Some(value) = value {
                    self.expr(value, Mode::Move);
                }
            }
            K::Local(_) | K::Field(..) | K::Deref(..) | K::PtrDeref(..) | K::DerefRef(..) | K::Index(..) => {
                let access = if mode == Mode::Move && !self.is_copy(&e.ty) { Access::Move } else { Access::Read };
                self.access_place(e, access);
            }
            K::Ref { place, mutable: false } => {
                self.access_place(place, Access::Read);
                if let Some((root, path)) = self.shared_ref_place(e.span, place) {
                    self.record_loan(root, path, place.span, false);
                } else {
                    for (root, path) in self.reference_origin(place) {
                        self.record_loan(root, path, place.span, false);
                    }
                }
            }
            K::Ref { place, mutable } | K::AnyView { place, mutable, .. } => {
                self.access_place(place, if *mutable { Access::BorrowMut } else { Access::Read });
                self.add_loan(place, *mutable);
            }
            K::Slice { base, lo, hi, .. } => {
                self.access_place(base, Access::Read);
                self.add_loan(base, false);
                self.expr(lo, Mode::Use);
                self.expr(hi, Mode::Use);
            }
            K::StringAsStr(inner) => {
                self.access_place(inner, Access::Read);
                self.add_loan(inner, false);
            }
            // Building a borrowing closure takes the same loan as `&`/`&mut` on each captured place (CL7); the
            // loan is held by the closure value (attached by the enclosing `let`) until its last use.
            K::Closure { captures, .. } => {
                for c in captures {
                    let place = tir::Expr { kind: tir::ExprKind::Local(c.local), ty: c.ty.clone(), span: e.span };
                    match c.mode {
                        tir::CaptureMode::Borrow => {
                            self.access_place(&place, Access::Read);
                            self.add_loan(&place, false);
                        }
                        tir::CaptureMode::BorrowMut => {
                            self.access_place(&place, Access::BorrowMut);
                            self.add_loan(&place, true);
                        }
                        tir::CaptureMode::Move => self.access_place(&place, Access::Move),
                    }
                }
            }
            K::ClosureCall { callee, args, kind } => {
                match kind {
                    tir::FnKind::Fn => self.access_place(callee, Access::Read),
                    tir::FnKind::FnMut => {
                        self.add_exclusive_access(callee);
                        self.access_place(callee, Access::BorrowMut);
                    }
                    tir::FnKind::FnOnce => self.expr(callee, Mode::Move),
                }
                for arg in args {
                    self.expr(arg, Mode::Move);
                }
                // A view returned by the closure derives from the closure value it was called through.
                if e.ty.is_second_class() {
                    let mutable = matches!(e.ty, Ty::Ref { mutable: true, .. });
                    self.add_loan(callee, mutable);
                }
            }
            K::Call(f, args, order) => self.call(f.0, args, order),
            // C functions borrow nothing from Carrot values: their arguments are scalars and raw pointers.
            K::ExternCall(_, args) => {
                for arg in args {
                    self.expr(arg, Mode::Use);
                }
            }
            K::Builtin(b, args) => match b {
                tir::Builtin::HeapNew => self.expr(&args[0], Mode::Move),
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
                // The barrier takes the value and hands it back (`spec/bench.md`, BN9).
                tir::Builtin::BlackBox => self.expr(&args[0], Mode::Move),
                tir::Builtin::Rt(op) if op.takes_closure() => {
                    for (i, arg) in args.iter().enumerate() {
                        self.expr(arg, if i + 1 == args.len() { Mode::Move } else { Mode::Use });
                    }
                }
                tir::Builtin::Swap => {
                    self.add_exclusive_access(&args[0]);
                    self.add_exclusive_access(&args[1]);
                    self.access_place(&args[0], Access::BorrowMut);
                    self.access_place(&args[1], Access::BorrowMut);
                }
                tir::Builtin::RawWrite => {
                    self.expr(&args[0], Mode::Use);
                    self.expr(&args[1], Mode::Move);
                }
                tir::Builtin::Replace => {
                    self.add_exclusive_access(&args[0]);
                    self.access_place(&args[0], Access::BorrowMut);
                    self.expr(&args[1], Mode::Move);
                }
                // The text views the bytes it was made from, so the result keeps that view borrowed.
                tir::Builtin::ViewAsText => {
                    self.expr(&args[0], Mode::Use);
                    self.add_loan(&args[0], false);
                }
                _ => {
                    for arg in args {
                        self.expr(arg, Mode::Use);
                    }
                }
            },
            // Boxing moves (or copies) the value into the box; `downcast` consumes the box; `is` only reads it.
            K::BoxAny { value, .. } => self.expr(value, Mode::Move),
            K::AnyUpcast { value, .. } => self.expr(value, Mode::Move),
            K::AnyIs { value, .. } => self.expr(value, Mode::Use),
            K::AnyDowncast { value, .. } => self.expr(value, Mode::Move),
            // A dynamic call borrows the box: shared for `self`, exclusive for `mut self`. Its result is always
            // an owned type (object safety), so it holds no loan after the call.
            K::AnyCall { recv, iface, slot, params, args, eval_order } => {
                let exclusive = self
                    .env
                    .any_ifaces
                    .get(*iface)
                    .and_then(|i| i.methods.get(*slot))
                    .and_then(|m| m.sig.params.first())
                    .is_some_and(|p| p.exclusive);
                if exclusive {
                    self.add_exclusive_access(recv);
                    self.access_place(recv, Access::BorrowMut);
                } else {
                    self.access_place(recv, Access::Read);
                }
                for i in carrot_tir::eval_order(args.len(), eval_order) {
                    let a = &args[i];
                    let Some(p) = params.get(i) else {
                        self.expr(a, Mode::Use);
                        continue;
                    };
                    if p.own {
                        self.expr(a, Mode::Move);
                    } else if p.exclusive {
                        self.add_exclusive_access(a);
                        self.access_place(a, Access::BorrowMut);
                    } else {
                        self.expr(a, Mode::Use);
                    }
                }
            }
            K::Method(m, args) => {
                if m.mutates_receiver() {
                    self.add_exclusive_access(&args[0]);
                    self.access_place(&args[0], Access::BorrowMut);
                    // A mutable view of a map value or of a list element, or a mutable iterator, keeps that
                    // storage exclusively borrowed (`Iterator.next` also mutates its receiver and returns a view,
                    // but the loan of its source is already held).
                    if matches!(
                        m,
                        tir::Method::MapGetMut
                            | tir::Method::MapGetOrInsert
                            | tir::Method::MapGetOr
                            | tir::Method::IterMut
                            | tir::Method::ListGetMut
                            | tir::Method::ListFirstMut
                            | tir::Method::ListLastMut
                    ) {
                        self.add_loan(&args[0], true);
                    }
                    for (i, arg) in args.iter().enumerate().skip(1) {
                        self.expr(arg, if m.owns_argument(i) { Mode::Move } else { Mode::Use });
                    }
                } else if m.result_borrows_receiver() || *m == tir::Method::AsStr {
                    // The entry operations consume the entry, value, or closure they are given; their result is a
                    // view of the storage the entry borrows, so that loan stays live for the result's holders.
                    if m.owns_argument(0) {
                        self.expr(&args[0], Mode::Move);
                    } else {
                        self.access_place(&args[0], Access::Read);
                    }
                    let mutable = matches!(e.ty, Ty::Ref { mutable: true, .. });
                    self.add_loan(&args[0], mutable);
                    for (i, arg) in args.iter().enumerate().skip(1) {
                        self.expr(arg, if m.owns_argument(i) { Mode::Move } else { Mode::Use });
                    }
                } else if *m == tir::Method::Clone {
                    self.expr(&args[0], Mode::Use);
                } else {
                    for (i, arg) in args.iter().enumerate() {
                        self.expr(arg, if m.owns_argument(i) { Mode::Move } else { Mode::Use });
                    }
                }
            }
            K::Block(b) => self.block(b),
            // A compile-time condition only reads constants; its value is a new one.
            K::ConstCond(inner) => self.expr(inner, mode),
            // A compile-time assertion reads only constants, and its value is `()`.
            K::ConstAssert { cond, .. } => self.expr(cond, Mode::Use),
            K::If(cond, then, other) => {
                let before = self.loans.len();
                self.expr(cond, Mode::Use);
                // Both branches start after the whole condition, not after an individual &&/|| operand.
                // Only this condition's anonymous temporary loans can end here (RF2).
                if self.loans.len() > before && cond.ty == Ty::Bool && self.closed_condition_read(cond) {
                    self.end_unheld_loans(before);
                }
                self.block(then);
                if let Some(other) = other {
                    self.expr(other, Mode::Use);
                }
            }
            K::While(cond, body) => {
                let saved = self.in_while_condition;
                self.in_while_condition = true;
                self.expr(cond, Mode::Use);
                self.in_while_condition = saved;
                self.loop_block(body);
            }
            K::Loop(body) => self.loop_block(body),
            K::Labeled(_, inner) => self.expr(inner, mode),
            K::ForRange { lo, hi, body, .. } => {
                self.expr(lo, Mode::Use);
                self.expr(hi, Mode::Use);
                self.loop_block(body);
            }
            K::ForRangeValue { range, body, .. } => {
                self.expr(range, Mode::Use);
                self.loop_block(body);
            }
            K::ForArray { array, body, .. } => {
                // The loop borrows the collection for as long as it runs, so the body cannot change it.
                self.access_place(array, Access::Read);
                self.add_loan(array, false);
                self.loop_block(body);
            }
            K::ForSlice { slice, body, .. } => {
                // The loop borrows the collection for as long as it runs, so the body cannot change it.
                self.access_place(slice, Access::Read);
                self.add_loan(slice, false);
                self.loop_block(body);
            }
            K::ForMap { map, body, .. } => {
                // The loop borrows the collection for as long as it runs, so the body cannot change it.
                self.access_place(map, Access::Read);
                self.add_loan(map, false);
                self.loop_block(body);
            }
            K::Match(scrutinee, arms) => {
                let start = self.loans.len();
                self.expr(scrutinee, Mode::Use);
                let mut used = Vec::new();
                locals_used(scrutinee, &mut used);
                // A failed guard can already have copied a view out of the pattern. Be conservative then.
                let unguarded = arms.iter().all(|arm| arm.guard.is_none());
                let lookup = self.lookup_loan(scrutinee, start).filter(|_| unguarded);
                let shared_lookup = self.shared_map_lookup_loan(scrutinee, arms, &e.ty);
                let isolate_local = unguarded && lookup.is_none() && self.loop_depth == 0 && !self.in_while_condition;
                for (arm_index, arm) in arms.iter().enumerate() {
                    // A view binding holds the loans of the scrutinee, so a view copied out of the arm keeps the
                    // collection borrowed (`held = x`).
                    let mut holders = Vec::new();
                    view_bindings(&arm.pat, self.locals, &mut holders);
                    self.hold(&holders, &used, start);
                    if let Some(guard) = &arm.guard {
                        self.expr(guard, Mode::Use);
                    }
                    // Neither None nor an ignored temporary (including an if-let fallback) can use the
                    // lookup's element. Suspend just that loan here; restore it for a later Some arm and
                    // any view copied out of a successful arm. All other loans stay live throughout.
                    let ignored = matches!(arm.pat, Pat::Wild)
                        || matches!(&arm.pat, Pat::Variant(_, fields) if fields.is_empty());
                    let shared_absent = shared_lookup.and_then(|(i, holder, payload)| {
                        let loan = self.loans.get(i)?;
                        // If the success arm added an independent holder or pinned the loan,
                        // keep it conservative rather than applying the absence shortcut.
                        (arm_index == 1
                            && loan.shared_map_result
                            && !loan.pinned
                            && loan.holders.contains(&holder)
                            && loan.holders.iter().all(|h| *h == holder || *h == payload))
                        .then_some(i)
                    });
                    let suspended = lookup.filter(|_| ignored).or(shared_absent).map(|i| (i, self.loans.remove(i)));
                    if isolate_local && holders.is_empty() {
                        self.scalar_match_arm(&arm.body);
                    } else {
                        self.expr(&arm.body, Mode::Use);
                    }
                    if let Some((i, loan)) = suspended {
                        self.loans.insert(i, loan);
                    }
                }
            }
            K::Return(value) => {
                let start = self.loans.len();
                if let Some(value) = value {
                    self.expr(value, Mode::Move);
                }
                // `return` exits the function immediately, so loans created for the returned value cannot
                // conflict with code that only runs when this branch was not taken.
                self.loans.truncate(start);
            }
            K::Assign(place, value) | K::OpAssign(_, place, value) => {
                let start = self.loans.len();
                self.expr(value, Mode::Move);
                if let Some((root, path, _)) = carrot_tir::place::tir_place(place)
                    && path.is_empty()
                {
                    // `held = x` copies a view: the loans the value's locals hold are held by `held` too.
                    let mut used = Vec::new();
                    locals_used(value, &mut used);
                    let copied: Vec<usize> =
                        (0..start).filter(|&i| self.loans[i].holders.iter().any(|h| used.contains(h))).collect();
                    // The local no longer holds the old value: the loans it held may end here. A new
                    // reference or view stored in it is held by it (as in a `let`).
                    for loan in &mut self.loans {
                        loan.holders.retain(|h| *h != root);
                    }
                    if self.locals[root.0].ty.is_second_class() {
                        for (i, loan) in self.loans.iter_mut().enumerate() {
                            if (i >= start || copied.contains(&i)) && !loan.holders.contains(&root) {
                                loan.holders.push(root);
                            }
                        }
                    }
                }
                self.access_place(place, Access::Write);
            }
            K::CompoundAssign(_, place, value) => {
                self.expr(value, Mode::Use);
                self.access_place(place, Access::Write);
            }
            K::Binary(_, l, r) => {
                self.expr(l, Mode::Use);
                self.expr(r, Mode::Use);
            }
            K::Range { lo, hi, .. } => {
                self.expr(lo, Mode::Use);
                self.expr(hi, Mode::Use);
            }
            // A reference converted to a raw pointer leaves the safe borrow domain: the pointer may only be used
            // inside `unsafe`, where the programmer is responsible for the pointer's validity (memory-rules.md,
            // RF; issue #76). The conversion still conflicts with live loans on the place.
            K::Cast(inner) if matches!(e.ty, Ty::CPtr(_)) => match &inner.kind {
                K::Ref { place, mutable } => {
                    let access = if *mutable { Access::BorrowMut } else { Access::Read };
                    self.access_place(place, access);
                }
                _ => self.expr(inner, Mode::Use),
            },
            K::Unary(_, inner) | K::Cast(inner) | K::ArrayRepeat(inner, _) => self.expr(inner, Mode::Use),
            K::Array(elems) | K::Tuple(elems) => {
                for el in elems {
                    self.expr(el, Mode::Move);
                }
            }
            K::Struct(fields) | K::Variant(_, fields) => {
                for (_, v) in fields {
                    self.expr(v, Mode::Move);
                }
            }
        }
    }

    /// Proves a plain boolean condition only reads places or non-dropping views through built-in operations.
    /// Reject unknown calls, blocks (which include lowered unsafe blocks), aggregates, raw pointers and open
    /// types. In particular an owned temporary may still run its destructor after a branch (DR5).
    fn closed_condition_read(&self, e: &tir::Expr) -> bool {
        use tir::{ExprKind as K, Method as M};
        if matches!(
            e.ty,
            Ty::Error
                | Ty::Never
                | Ty::Param(_)
                | Ty::Const(_)
                | Ty::Projection { .. }
                | Ty::TryFromError { .. }
                | Ty::FieldOf { .. }
                | Ty::Fn { .. }
                | Ty::Any(_)
                | Ty::CPtr(_)
        ) {
            return false;
        }
        let read = |e: &tir::Expr| self.closed_condition_read(e);
        // Comparisons of aggregates can call user implementations, even when the operator is a built-in node.
        let scalar =
            |ty: &Ty| matches!(ty, Ty::Unit | Ty::Bool | Ty::Int(_) | Ty::Float(_) | Ty::Char | Ty::Str | Ty::String);
        match &e.kind {
            K::Unit | K::Bool(_) | K::Int(_) | K::Float(_) | K::Char(_) | K::Str(_) | K::Bytes(_) | K::Local(_) => true,
            K::Const(_) => !self.env.defs.needs_drop(&e.ty),
            K::Field(base, _) | K::Deref(base) | K::DerefRef(base) | K::StringAsStr(base) => read(base),
            K::Index(base, index) => read(base) && read(index),
            K::Slice { base, lo, hi, .. } => read(base) && read(lo) && read(hi),
            K::Ref { place, .. } => read(place),
            K::Method(M::AsStr | M::AsBytes | M::AsSlice | M::Len | M::StartsWith | M::ListIsEmpty, args) => {
                !self.env.defs.needs_drop(&e.ty) && args.iter().all(read)
            }
            K::Binary(_, l, r) => scalar(&l.ty) && scalar(&r.ty) && read(l) && read(r),
            K::Unary(_, arg) => scalar(&arg.ty) && read(arg),
            _ => false,
        }
    }

    /// A nested Bool initializer can finish a shared lexical loan even though every statement in
    /// the loop has the same top-level index. Keep this a closed read, not general scope-based liveness.
    fn end_loop_bool_local_loan(&mut self, dest: &Pat, init: &tir::Expr, start: usize) {
        use tir::ExprKind as K;
        if self.loop_depth == 0
            || self.in_while_condition
            || init.ty != Ty::Bool
            || !matches!(dest, Pat::Binding(_, BindMode::Copy))
        {
            return;
        }
        let K::Block(block) = &init.kind else { return };
        // A source block closes at its own right brace, not a synthesized match or temporary wrapper.
        if block.close.file != init.span.file
            || block.close.hi != init.span.hi
            || block.close.hi.saturating_sub(block.close.lo) != 1
        {
            return;
        }
        let [tir::Stmt::Let(Pat::Binding(holder, BindMode::Copy), binding, None)] = block.stmts.as_slice() else {
            return;
        };
        let local = &self.locals[holder.0];
        if local.mutable
            || local.kind != tir::LocalKind::Owned
            || binding.ty != local.ty
            || !matches!(&local.ty, Ty::Ref { mutable: false, inner } if !inner.is_second_class())
            || !block.tail.as_ref().is_some_and(|tail| tail.ty == Ty::Bool && self.closed_condition_read(tail))
        {
            return;
        }
        let Some(place) = self.loop_bool_view_source(binding) else { return };
        let origin = if matches!(binding.kind, K::Ref { mutable: false, .. }) {
            self.shared_ref_place(binding.span, place)
        } else {
            tir::place::tir_place(place).map(|(root, path, _)| (root, path))
        };
        let Some((root, path)) = origin else { return };
        let Some(fresh) = self.loans.get(start..) else { return };
        let mut exact = fresh.iter().enumerate().filter(|(_, loan)| {
            !loan.mutable
                && !loan.pinned
                && loan.span == place.span
                && loan.root == root
                && loan.path == path
                && loan.holders.as_slice() == [*holder]
        });
        // The block and its non-dropping tail are done. Leave outer, unrelated, ambiguous, task,
        // and multiply-held loans alone; no other loop borrower changes its statement index.
        if let Some((index, _)) = exact.next()
            && exact.next().is_none()
        {
            self.loans.remove(start + index);
        }
    }

    /// The precise source of an ordinary shared view or a receiver view from `getter(index).unwrap()`.
    /// Use the checked signature (RF5), not the callee body: a caller's cached checks depend only on
    /// the callee's signature and return-origin summary. The recognized Option unwrap cannot capture
    /// or extend the view. No opaque use of the named reference is allowed in the Bool tail.
    fn loop_bool_view_source<'e>(&self, value: &'e tir::Expr) -> Option<&'e tir::Expr> {
        use tir::ExprKind as K;
        if let K::Ref { place, mutable: false } = &value.kind {
            return self.closed_condition_read(place).then_some(place.as_ref());
        }
        let K::Call(unwrap, args, _) = &value.kind else { return None };
        let [lookup, caller] = args.as_slice() else { return None };
        if caller.ty != Ty::Str
            || !matches!(caller.kind, K::Str(_) | K::Local(_))
            || self.env.defs.option_payload(&lookup.ty) != Some(&value.ty)
            || self.env.defs.needs_drop(&lookup.ty)
            || !self
                .env
                .functions
                .get(unwrap.0)
                .is_some_and(|f| f.name.starts_with("std.option.ext.Option<T>.unwrap<") && f.name.ends_with('>'))
        {
            return None;
        }
        let K::Call(getter, args, _) = &lookup.kind else { return None };
        let [receiver, index] = args.as_slice() else { return None };
        let sig = self.env.sigs.get(getter.0)?;
        let [self_param, index_param] = sig.params.as_slice() else { return None };
        if !sig.has_self
            || sig.ret != lookup.ty
            || sig.ret_through
            || sig.ret_origins.as_slice() != [0]
            || self_param.own
            || self_param.exclusive
            || index_param.exclusive
            || receiver.ty.is_second_class()
            || !matches!(index.ty, Ty::Int(_))
            || !self.closed_condition_read(receiver)
            || !self.closed_condition_read(index)
        {
            return None;
        }
        Some(receiver)
    }

    /// Ends temporaries created after a proven evaluation boundary, preserving any holders and scoped-task loans.
    /// Compact only the suffix: earlier loans and the retained loans' order must not change.
    fn end_unheld_loans(&mut self, start: usize) {
        let mut next = start;
        for i in start..self.loans.len() {
            if self.loans[i].pinned || !self.loans[i].holders.is_empty() {
                self.loans.swap(next, i);
                next += 1;
            }
        }
        self.loans.truncate(next);
    }

    /// Check the statements in order, ending only proven arm-local loans after their final direct scalar copy.
    /// Use a separate plan rather than adjusting the top-level statement index used by all other loans.
    fn scalar_match_arm(&mut self, body: &tir::Expr) {
        let tir::ExprKind::Block(block) = &body.kind else {
            self.expr(body, Mode::Use);
            return;
        };
        if !matches!(body.ty, Ty::Unit) && !plain_scalar(&body.ty) {
            self.block(block);
            return;
        }
        let confined = ArmScalarLoans::confined(block, self.locals, |span, place| self.shared_ref_place(span, place));
        if confined.0.is_empty() {
            self.block(block);
            return;
        }

        let start = self.loans.len();
        for (index, stmt) in block.stmts.iter().enumerate() {
            self.statement(stmt);
            if let Some(holder) = direct_scalar_copy(stmt)
                && let Some(source) = confined.0.get(&holder)
                && source.last_copy == Some(index)
            {
                // This statement's evaluation is complete. Its primitive copy cannot carry the
                // borrow, so only this exact loan can end; every arm-entry and unrelated loan stays.
                let mut write = start;
                for read in start..self.loans.len() {
                    if !source.matches_loan(&self.loans[read], holder) {
                        self.loans.swap(write, read);
                        write += 1;
                    }
                }
                self.loans.truncate(write);
            }
        }
        if let Some(tail) = &block.tail {
            self.expr(tail, Mode::Use);
        }
    }

    fn call(&mut self, f: usize, args: &[tir::Expr], order: &[usize]) {
        // A call the compiler generated (an interpolated string's formatter) borrows for real, but the lens does
        // not show its internals.
        let generated = self.env.is_internal(f);
        let saved = self.suppress_events;
        self.suppress_events = saved || generated;
        let sig = &self.env.sigs[f];
        let loans_before = self.loans.len();
        for i in carrot_tir::eval_order(args.len(), order) {
            // A view of a place as an `any` (AN3) is that place borrowed for the call.
            let arg = match &args[i].kind {
                tir::ExprKind::AnyView { place, .. } => &**place,
                _ => &args[i],
            };
            let Some(param) = sig.params.get(i) else {
                self.expr(arg, Mode::Use);
                continue;
            };
            if param.own {
                self.expr(arg, Mode::Move);
            } else if param.exclusive {
                // An exclusive borrow for the call (`mut` parameter or `mut self`). The exclusion between
                // arguments of the same call is checked in sema (EX1).
                self.add_exclusive_access(arg);
                self.access_place(arg, Access::BorrowMut);
            } else {
                self.expr(arg, Mode::Use);
            }
        }
        if self.env.is_scoped_spawn(f) {
            self.scoped_spawn(loans_before, args);
        }
        // A second-class result derived from an argument keeps that argument borrowed until the last use of the
        // result (RF5). When the result is first-class, any temporary unheld loan created for an argument (such as
        // `StringAsStr(s)` in `if s.is_empty() { s = ... }`) ends when the call returns.
        // A result that reaches its arguments only through views they hold borrows what those views borrow, which
        // the binding takes over from the arguments' holders; the arguments themselves stay free. A mutable result
        // gets that only from an iterator that promises distinct items (memory-rules.md, RT6).
        let through = sig.ret_through && (sig.distinct_items || !self.holds_mut_view(&sig.ret, 0));
        if !self.skip_result_loan && sig.ret.is_second_class() && !through {
            for &index in &sig.ret_origins {
                let Some(param) = sig.params.get(index) else { continue };
                // A result that derives from an `own` parameter borrows from a value the callee drops, which the
                // origin check already rejects (RT2).
                if param.own {
                    continue;
                }
                let Some(arg) = args.get(index) else { continue };
                let mutable = param.exclusive || matches!(sig.ret, Ty::Ref { mutable: true, .. });
                self.add_loan(arg, mutable);
            }
        } else if !sig.ret.is_second_class() && !self.env.is_scoped_spawn(f) {
            self.end_unheld_loans(loans_before);
        }
        self.suppress_events = saved;
    }
}

impl Checker<'_> {
    /// Whether a value of this type may hold a mutable view: a `&mut`, or a struct, enum, tuple, or array holding one.
    fn holds_mut_view(&self, ty: &Ty, depth: usize) -> bool {
        if depth > 16 {
            return true;
        }
        match ty {
            Ty::Ref { mutable: true, .. } => true,
            Ty::Ref { inner, .. } | Ty::Slice(inner) | Ty::Array(inner, _) => self.holds_mut_view(inner, depth + 1),
            Ty::Tuple(items) => items.iter().any(|t| self.holds_mut_view(t, depth + 1)),
            Ty::Struct(adt) if ty.is_second_class() => {
                self.env.defs.structs[adt.id].fields.iter().any(|f| self.holds_mut_view(&f.ty, depth + 1))
            }
            Ty::Enum(adt) if ty.is_second_class() => self.env.defs.enums[adt.id]
                .variants
                .iter()
                .flat_map(|v| &v.fields)
                .any(|f| self.holds_mut_view(&f.ty, depth + 1)),
            _ => false,
        }
    }

    /// A scoped spawn (spec/tasks.md, TK7): the task can run until the scope ends. The loans the closure took are
    /// pinned to the end of the body. The task may borrow only places that
    /// outlive the body (its own captures); borrowing a local of the body, or the same mutable place from a loop that
    /// starts several tasks, is an error.
    fn scoped_spawn(&mut self, loans_before: usize, args: &[tir::Expr]) {
        use tir::ExprKind as K;
        let Some(task) = args.last() else { return };
        match &task.kind {
            K::Closure { captures, .. } => {
                for c in captures {
                    if c.mode != tir::CaptureMode::Move && !self.outer.contains(&c.local) {
                        self.diags.error(
                            Code::CLOSURE_ESCAPES,
                            task.span,
                            "a scoped task cannot borrow a local of the scope body: the task can run after the body ends",
                        );
                    }
                }
            }
            // A closure kept in a variable: its loans are held by that variable, so pin them too.
            K::Local(id) => {
                if task.ty.is_second_class() {
                    self.diags.error(
                        Code::CLOSURE_ESCAPES,
                        task.span,
                        "a scoped task's closure must be written at the spawn call when it borrows, so the checker can see what it borrows",
                    );
                }
                let id = *id;
                for loan in &mut self.loans {
                    if loan.holders.contains(&id) {
                        loan.pinned = true;
                    }
                }
            }
            _ => {}
        }
        let in_loop = self.loop_depth > 0;
        let mut repeated = false;
        for loan in &mut self.loans[loans_before..] {
            loan.pinned = true;
            repeated |= in_loop && loan.mutable;
        }
        if repeated {
            self.error(task.span, None);
        }
    }
}

fn plain_scalar(ty: &Ty) -> bool {
    matches!(ty, Ty::Bool | Ty::Int(_) | Ty::Float(_) | Ty::Char)
}

/// Candidate source loans for an arm, keyed by their direct, immutable reference bindings. Every
/// occurrence except a direct, by-value scalar copy disqualifies a binding. A naked dereference in
/// other contexts is not enough: it may be reborrowed, passed by reference, or captured.
#[derive(Default)]
struct ArmScalarLoans(HashMap<LocalId, ArmScalarLoan>);

struct ArmScalarLoan {
    root: LocalId,
    path: Vec<usize>,
    span: Span,
    last_copy: Option<usize>,
}

impl ArmScalarLoan {
    fn matches_loan(&self, loan: &Loan, holder: LocalId) -> bool {
        !loan.pinned
            && !loan.mutable
            && loan.holders.as_slice() == [holder]
            && loan.root == self.root
            && loan.path.as_slice() == self.path.as_slice()
            && loan.span == self.span
    }
}

fn direct_scalar_copy(stmt: &tir::Stmt) -> Option<LocalId> {
    use tir::ExprKind as K;

    let tir::Stmt::Let(Pat::Binding(_, BindMode::Copy), init, None) = stmt else { return None };
    if let K::DerefRef(inner) = &init.kind
        && let K::Local(id) = inner.kind
        && plain_scalar(&init.ty)
    {
        return Some(id);
    }
    None
}

impl ArmScalarLoans {
    fn confined(
        block: &tir::Block,
        locals: &[tir::Local],
        shared_ref_place: impl Fn(Span, &tir::Expr) -> Option<tir::place::Place>,
    ) -> Self {
        use tir::ExprKind as K;
        let mut confined = Self::default();
        for (index, stmt) in block.stmts.iter().enumerate() {
            if let Some(id) = direct_scalar_copy(stmt) {
                if let Some(source) = confined.0.get_mut(&id) {
                    source.last_copy = Some(index);
                }
                continue;
            }
            match stmt {
                tir::Stmt::Let(pat, init, else_block) => {
                    confined.expr(init);
                    if let Some(other) = else_block {
                        confined.block(other);
                    } else if let Pat::Binding(id, BindMode::Copy | BindMode::Move) = pat
                        && let K::Ref { place, mutable: false } = &init.kind
                        && plain_scalar(&place.ty)
                        && !locals[id.0].mutable
                        && locals[id.0].span.lo != locals[id.0].span.hi
                        && let Some((root, path)) = shared_ref_place(init.span, place)
                    {
                        confined.0.insert(*id, ArmScalarLoan { root, path, span: place.span, last_copy: None });
                    }
                }
                tir::Stmt::Expr(e) => confined.expr(e),
            }
        }
        if let Some(tail) = &block.tail {
            confined.expr(tail);
        }
        confined.0.retain(|_, source| source.last_copy.is_some());
        confined
    }
}

impl tir::visit::Visit for ArmScalarLoans {
    fn expr(&mut self, e: &tir::Expr) {
        use tir::ExprKind as K;
        if self.0.is_empty() {
            return;
        }
        match &e.kind {
            K::Local(id) => {
                self.0.remove(id);
            }
            K::Closure { captures, .. } => {
                for capture in captures {
                    self.0.remove(&capture.local);
                }
            }
            _ => tir::visit::walk_expr(self, e),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Move,
    Use,
}

/// The bindings of a pattern whose value is a view of the initializer: view bindings, and bindings of a
/// second-class type (which are copies of a reference).
fn view_bindings(pat: &Pat, locals: &[tir::Local], out: &mut Vec<LocalId>) {
    match pat {
        Pat::Wild | Pat::Bool(_) | Pat::Int(_) | Pat::Char(_) | Pat::Str(_) | Pat::Range(..) => {}
        Pat::Binding(id, mode) => {
            if *mode == BindMode::View || locals[id.0].ty.is_second_class() {
                out.push(*id);
            }
        }
        Pat::At(id, mode, inner) => {
            if *mode == BindMode::View || locals[id.0].ty.is_second_class() {
                out.push(*id);
            }
            view_bindings(inner, locals, out);
        }
        Pat::Or(alts) => {
            if let Some(first) = alts.first() {
                view_bindings(first, locals, out);
            }
        }
        Pat::Product(subs) | Pat::Variant(_, subs) => {
            for sub in subs {
                view_bindings(sub, locals, out);
            }
        }
        Pat::Slice { prefix, rest, suffix } => {
            for sub in prefix.iter().chain(rest.as_deref()).chain(suffix) {
                view_bindings(sub, locals, out);
            }
        }
    }
}

/// Every local an expression mentions, for the holder transfer of `let q = r` and for liveness.
fn locals_used(e: &tir::Expr, out: &mut Vec<LocalId>) {
    use tir::ExprKind as K;
    match &e.kind {
        K::Local(id) => out.push(*id),
        K::CFunction { .. }
        | K::Unit
        | K::Bool(_)
        | K::Int(_)
        | K::Float(_)
        | K::Char(_)
        | K::Str(_)
        | K::Bytes(_)
        | K::Const(_)
        | K::Static(_)
        | K::Continue(_)
        | K::LayoutOf { .. }
        | K::Return(None) => {}
        K::Break { value, .. } => {
            if let Some(value) = value {
                locals_used(value, out);
            }
        }
        K::Field(base, _)
        | K::Deref(base)
        | K::PtrDeref(base)
        | K::DerefRef(base)
        | K::Unary(_, base)
        | K::Cast(base) => locals_used(base, out),
        K::Index(base, index) => {
            locals_used(base, out);
            locals_used(index, out);
        }
        K::Ref { place, .. } | K::AnyView { place, .. } => locals_used(place, out),
        K::Slice { base, lo, hi, .. } => {
            locals_used(base, out);
            locals_used(lo, out);
            locals_used(hi, out);
        }
        K::StringAsStr(inner)
        | K::Return(Some(inner))
        | K::ArrayRepeat(inner, _)
        | K::BoxAny { value: inner, .. }
        | K::AnyIs { value: inner, .. }
        | K::AnyDowncast { value: inner, .. }
        | K::AnyUpcast { value: inner, .. }
        | K::ConstCond(inner)
        | K::ConstAssert { cond: inner, .. } => locals_used(inner, out),
        K::Array(elems) | K::Tuple(elems) => elems.iter().for_each(|x| locals_used(x, out)),
        K::Struct(fields) | K::Variant(_, fields) => fields.iter().for_each(|(_, x)| locals_used(x, out)),
        K::Call(_, args, _) | K::ExternCall(_, args) | K::Builtin(_, args) | K::Method(_, args) => {
            args.iter().for_each(|x| locals_used(x, out));
        }
        K::AnyCall { recv, args, .. } => {
            locals_used(recv, out);
            args.iter().for_each(|x| locals_used(x, out));
        }
        K::Closure { captures, .. } => out.extend(captures.iter().map(|c| c.local)),
        K::ClosureCall { callee, args, .. } => {
            locals_used(callee, out);
            args.iter().for_each(|x| locals_used(x, out));
        }
        K::Binary(_, l, r) | K::Assign(l, r) | K::CompoundAssign(_, l, r) | K::OpAssign(_, l, r) => {
            locals_used(l, out);
            locals_used(r, out);
        }
        K::Range { lo, hi, .. } => {
            locals_used(lo, out);
            locals_used(hi, out);
        }
        K::Block(b) => locals_used_block(b, out),
        K::If(cond, then, other) => {
            locals_used(cond, out);
            locals_used_block(then, out);
            if let Some(other) = other {
                locals_used(other, out);
            }
        }
        K::While(cond, body) => {
            locals_used(cond, out);
            locals_used_block(body, out);
        }
        K::Loop(body) => locals_used_block(body, out),
        K::Labeled(_, inner) => locals_used(inner, out),
        K::ForRange { lo, hi, body, .. } => {
            locals_used(lo, out);
            locals_used(hi, out);
            locals_used_block(body, out);
        }
        K::ForRangeValue { range, body, .. } => {
            locals_used(range, out);
            locals_used_block(body, out);
        }
        K::ForArray { array, body, .. } => {
            locals_used(array, out);
            locals_used_block(body, out);
        }
        K::ForSlice { slice, body, .. } => {
            locals_used(slice, out);
            locals_used_block(body, out);
        }
        K::ForMap { map, body, .. } => {
            locals_used(map, out);
            locals_used_block(body, out);
        }
        K::Match(scrutinee, arms) => {
            locals_used(scrutinee, out);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    locals_used(guard, out);
                }
                locals_used(&arm.body, out);
            }
        }
    }
}

fn locals_used_block(b: &tir::Block, out: &mut Vec<LocalId>) {
    for stmt in &b.stmts {
        match stmt {
            tir::Stmt::Let(_, init, _) => locals_used(init, out),
            tir::Stmt::Expr(e) => locals_used(e, out),
        }
    }
    if let Some(tail) = &b.tail {
        locals_used(tail, out);
    }
}

/// The highest top-level statement index that uses each local.
fn uses_expr(e: &tir::Expr, stmt: usize, last: &mut [Option<usize>]) {
    use tir::ExprKind as K;
    match &e.kind {
        K::Local(id) => last[id.0] = Some(last[id.0].map_or(stmt, |s: usize| s.max(stmt))),
        K::CFunction { .. }
        | K::Unit
        | K::Bool(_)
        | K::Int(_)
        | K::Float(_)
        | K::Char(_)
        | K::Str(_)
        | K::Bytes(_)
        | K::Const(_)
        | K::Static(_)
        | K::Continue(_)
        | K::LayoutOf { .. }
        | K::Return(None) => {}
        K::Break { value, .. } => {
            if let Some(value) = value {
                uses_expr(value, stmt, last);
            }
        }
        K::Field(base, _)
        | K::Deref(base)
        | K::PtrDeref(base)
        | K::DerefRef(base)
        | K::Unary(_, base)
        | K::Cast(base) => uses_expr(base, stmt, last),
        K::Index(base, index) => {
            uses_expr(base, stmt, last);
            uses_expr(index, stmt, last);
        }
        K::Ref { place, .. } | K::AnyView { place, .. } => uses_expr(place, stmt, last),
        K::Slice { base, lo, hi, .. } => {
            uses_expr(base, stmt, last);
            uses_expr(lo, stmt, last);
            uses_expr(hi, stmt, last);
        }
        K::StringAsStr(inner)
        | K::Return(Some(inner))
        | K::ArrayRepeat(inner, _)
        | K::BoxAny { value: inner, .. }
        | K::AnyIs { value: inner, .. }
        | K::AnyDowncast { value: inner, .. }
        | K::AnyUpcast { value: inner, .. }
        | K::ConstCond(inner)
        | K::ConstAssert { cond: inner, .. } => uses_expr(inner, stmt, last),
        K::Array(elems) | K::Tuple(elems) => elems.iter().for_each(|x| uses_expr(x, stmt, last)),
        K::Struct(fields) | K::Variant(_, fields) => fields.iter().for_each(|(_, x)| uses_expr(x, stmt, last)),
        K::Call(_, args, _) | K::ExternCall(_, args) | K::Builtin(_, args) | K::Method(_, args) => {
            args.iter().for_each(|x| uses_expr(x, stmt, last));
        }
        K::AnyCall { recv, args, .. } => {
            uses_expr(recv, stmt, last);
            args.iter().for_each(|x| uses_expr(x, stmt, last));
        }
        K::Closure { captures, .. } => {
            for c in captures {
                last[c.local.0] = Some(last[c.local.0].map_or(stmt, |s: usize| s.max(stmt)));
            }
        }
        K::ClosureCall { callee, args, .. } => {
            uses_expr(callee, stmt, last);
            args.iter().for_each(|x| uses_expr(x, stmt, last));
        }
        K::Binary(_, l, r) | K::Assign(l, r) | K::CompoundAssign(_, l, r) | K::OpAssign(_, l, r) => {
            uses_expr(l, stmt, last);
            uses_expr(r, stmt, last);
        }
        K::Range { lo, hi, .. } => {
            uses_expr(lo, stmt, last);
            uses_expr(hi, stmt, last);
        }
        K::Block(b) => uses_block(b, stmt, last),
        K::If(cond, then, other) => {
            uses_expr(cond, stmt, last);
            uses_block(then, stmt, last);
            if let Some(other) = other {
                uses_expr(other, stmt, last);
            }
        }
        K::While(cond, body) => {
            uses_expr(cond, stmt, last);
            uses_block(body, stmt, last);
        }
        K::Loop(body) => uses_block(body, stmt, last),
        K::Labeled(_, inner) => uses_expr(inner, stmt, last),
        K::ForRange { lo, hi, body, .. } => {
            uses_expr(lo, stmt, last);
            uses_expr(hi, stmt, last);
            uses_block(body, stmt, last);
        }
        K::ForRangeValue { range, body, .. } => {
            uses_expr(range, stmt, last);
            uses_block(body, stmt, last);
        }
        K::ForArray { array, body, .. } => {
            uses_expr(array, stmt, last);
            uses_block(body, stmt, last);
        }
        K::ForSlice { slice, body, .. } => {
            uses_expr(slice, stmt, last);
            uses_block(body, stmt, last);
        }
        K::ForMap { map, body, .. } => {
            uses_expr(map, stmt, last);
            uses_block(body, stmt, last);
        }
        K::Match(scrutinee, arms) => {
            uses_expr(scrutinee, stmt, last);
            for arm in arms {
                if let Some(guard) = &arm.guard {
                    uses_expr(guard, stmt, last);
                }
                uses_expr(&arm.body, stmt, last);
            }
        }
    }
}

fn uses_block(b: &tir::Block, stmt: usize, last: &mut [Option<usize>]) {
    for s in &b.stmts {
        match s {
            tir::Stmt::Let(_, init, _) => uses_expr(init, stmt, last),
            tir::Stmt::Expr(e) => uses_expr(e, stmt, last),
        }
    }
    if let Some(tail) = &b.tail {
        uses_expr(tail, stmt, last);
    }
}

fn uses_stmt(stmt: &tir::Stmt, index: usize, last: &mut [Option<usize>]) {
    match stmt {
        tir::Stmt::Let(_, init, _) => uses_expr(init, index, last),
        tir::Stmt::Expr(e) => uses_expr(e, index, last),
    }
}
