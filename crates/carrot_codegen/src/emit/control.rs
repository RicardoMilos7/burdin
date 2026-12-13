//! Control flow: loops, `if`, and `match`.

use super::pattern::{collect_bindings, pattern_moves};
use super::place::is_lvalue;
use super::{Codegen, GenResult, LoopTargets, Mode, SafepointMode, llvm_err};
use carrot_tir::{self as tir, Pat, Ty};
use inkwell::basic_block::BasicBlock;
use inkwell::values::{BasicValueEnum, FunctionValue, PointerValue};
use inkwell::{AddressSpace, IntPredicate};

impl<'ctx, 'a> Codegen<'ctx, 'a> {
    fn loop_poll(&self, body: &tir::Block) -> Option<FunctionValue<'ctx>> {
        if self.safepoint_mode == SafepointMode::Disabled {
            return None;
        }
        let (poll, scheduler_file) = self.task_safepoint?;
        let file = body.close.file;
        // The standard library may hold runtime locks or run on behalf of the worker itself.
        // Its loops opt in at explicit points.
        (file != scheduler_file && !self.sources.get(file).path.starts_with("<std>")).then_some(poll)
    }

    /// Whether this loop should be versioned on `in_task()` at loop entry so plain OS threads run without
    /// safepoint overhead (issue #1457). Only optimized builds version loops, only outermost eligible loops
    /// (`SafepointMode::Auto`) branch, and very large loop bodies are skipped to bound code size.
    fn should_version_loop(&self, body: &tir::Block) -> bool {
        self.optimized
            && self.safepoint_mode == SafepointMode::Auto
            && self.loop_poll(body).is_some()
            && body.stmts.len() <= 64
    }

    /// Emits `emit` once on a fast `!in_task()` path (no safepoints) and once on an `in_task()` path (with
    /// safepoints), gated by the current task pointer at loop entry.
    fn version_loop(&mut self, body: &tir::Block, mut emit: impl FnMut(&mut Self) -> GenResult<()>) -> GenResult<()> {
        if !self.should_version_loop(body) {
            return emit(self);
        }
        let tls_get = self.rt_function("carrot_rt_tls_get")?;
        let worker = self
            .builder
            .build_call(tls_get, &[], "safepoint.worker")
            .map_err(llvm_err)?
            .try_as_basic_value()
            .basic()
            .expect("carrot_rt_tls_get returns ptr")
            .into_pointer_value();
        let fast_bb = self.new_block("loop.notask");
        let polled_bb = self.new_block("loop.task");
        let done_bb = self.new_block("loop.version.end");
        let worker_bb = self.new_block("safepoint.worker.present");
        let has_worker = self.builder.build_is_not_null(worker, "safepoint.has_worker").map_err(llvm_err)?;
        self.builder.build_conditional_branch(has_worker, worker_bb, fast_bb).map_err(llvm_err)?;
        self.builder.position_at_end(worker_bb);
        // Worker.current is the fifth pointer-sized field in `Worker repr(C)`. A worker record can remain
        // installed on an OS thread after joining a task, so its presence alone does not mean this code is
        // running inside a task (`std/src/task.ct`, `current_worker`).
        let current_addr = unsafe {
            self.builder.build_gep(
                self.cx.i8_type(),
                worker,
                &[self.cx.i64_type().const_int(32, false)],
                "safepoint.current.addr",
            )
        }
        .map_err(llvm_err)?;
        let current = self
            .builder
            .build_load(self.cx.ptr_type(AddressSpace::default()), current_addr, "safepoint.current")
            .map_err(llvm_err)?;
        let in_task =
            self.builder.build_is_not_null(current.into_pointer_value(), "safepoint.in_task").map_err(llvm_err)?;
        self.builder.build_conditional_branch(in_task, polled_bb, fast_bb).map_err(llvm_err)?;

        let prev = self.safepoint_mode;
        self.builder.position_at_end(fast_bb);
        self.safepoint_mode = SafepointMode::Disabled;
        emit(self)?;
        self.builder.build_unconditional_branch(done_bb).map_err(llvm_err)?;

        self.builder.position_at_end(polled_bb);
        self.safepoint_mode = SafepointMode::Enabled;
        emit(self)?;
        self.builder.build_unconditional_branch(done_bb).map_err(llvm_err)?;

        self.safepoint_mode = prev;
        self.builder.position_at_end(done_bb);
        Ok(())
    }

    fn loop_back_edge(&self, header: BasicBlock<'ctx>, poll: Option<FunctionValue<'ctx>>) -> GenResult<()> {
        if let Some(poll) = poll {
            // Count back-edges in a local slot so LLVM can keep the counter in a register.
            let ty = self.cx.i32_type();
            let budget = ty.const_int(4096, false);
            let counter = self.alloca(ty.into(), "safepoint.budget")?;
            self.entry_builder.build_store(counter, budget).map_err(llvm_err)?;
            let count = self.builder.build_load(ty, counter, "").map_err(llvm_err)?.into_int_value();
            let remaining = self.builder.build_int_sub(count, ty.const_int(1, false), "").map_err(llvm_err)?;
            self.builder.build_store(counter, remaining).map_err(llvm_err)?;
            let expired =
                self.builder.build_int_compare(IntPredicate::EQ, remaining, ty.const_zero(), "").map_err(llvm_err)?;
            let slow = self.new_block("safepoint.poll");
            self.builder.build_conditional_branch(expired, slow, header).map_err(llvm_err)?;
            self.builder.position_at_end(slow);
            self.builder.build_store(counter, budget).map_err(llvm_err)?;
            self.builder.build_call(poll, &[], "").map_err(llvm_err)?;
        }
        self.builder.build_unconditional_branch(header).map_err(llvm_err)?;
        Ok(())
    }

    /// Drops every scope above `depth`, from the innermost out; used by `break`, `continue`, and `return` (DR6).
    pub(super) fn drop_scopes_above(&mut self, depth: usize) -> GenResult<()> {
        for index in (depth..self.scopes.len()).rev() {
            self.drop_scope(index)?;
        }
        Ok(())
    }

    /// Emits a loop's body with its targets: `break` and `continue` go to `break_bb` and `continue_bb`, and a
    /// labeled one finds this loop by `label`. `result` is the slot a `break` value is stored in, for a `loop`
    /// used as a value.
    pub(super) fn loop_body(
        &mut self,
        body: &'a tir::Block,
        continue_bb: BasicBlock<'ctx>,
        break_bb: BasicBlock<'ctx>,
        label: Option<&str>,
        result: Option<inkwell::values::PointerValue<'ctx>>,
    ) -> GenResult<()> {
        self.loops.push(LoopTargets {
            label: label.map(str::to_string),
            continue_bb,
            break_bb,
            temp_depth: self.temps.len(),
            scope_depth: self.scopes.len(),
            result,
        });
        self.block(body, Mode::Use)?;
        self.loops.pop();
        Ok(())
    }

    /// A `loop` (with its label, if any) used as a value: it allocates the slot a `break` stores into, runs the
    /// loop, and loads what the `break` left there.
    pub(super) fn loop_value(
        &mut self,
        e: &'a tir::Expr,
        label: Option<&str>,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        let result = match self.llvm_ty(&e.ty) {
            Some(t) => Some(self.alloca(t, "loop.result")?),
            None => None,
        };
        self.loop_expr(e, label, result)?;
        match (result, self.llvm_ty(&e.ty)) {
            (Some(slot), Some(t)) => Ok(Some(self.builder.build_load(t, slot, "").map_err(llvm_err)?)),
            _ => Ok(None),
        }
    }

    /// The index of the loop a jump names: the innermost loop for an unlabeled one, or the loop with that label
    /// (sema has checked that one encloses the jump).
    pub(super) fn jump_index(&self, label: Option<&str>) -> usize {
        match label {
            None => self.loops.len() - 1,
            Some(name) => self
                .loops
                .iter()
                .rposition(|lp| lp.label.as_deref() == Some(name))
                .expect("checked: a labeled loop encloses it"),
        }
    }

    /// A loop expression, with the label written before it, if any. Its body's `break` and `continue` find it by
    /// that label. `result` holds the value a `break` gives back for a `loop`.
    pub(super) fn loop_expr(
        &mut self,
        e: &'a tir::Expr,
        label: Option<&str>,
        result: Option<inkwell::values::PointerValue<'ctx>>,
    ) -> GenResult<()> {
        use tir::ExprKind as K;
        match &e.kind {
            K::While(cond, body) => {
                self.version_loop(body, |this| {
                    let header = this.new_block("while.cond");
                    let body_bb = this.new_block("while.body");
                    let exit = this.new_block("while.end");
                    let poll = this.loop_poll(body);
                    let latch = poll.map_or(header, |_| this.new_block("while.next"));
                    this.builder.build_unconditional_branch(header).map_err(llvm_err)?;
                    this.builder.position_at_end(header);
                    let c = this.expr_mode(cond, Mode::Use)?;
                    let c = this.need_int(c, &Ty::Bool);
                    this.builder.build_conditional_branch(c, body_bb, exit).map_err(llvm_err)?;
                    this.builder.position_at_end(body_bb);
                    this.loop_body(body, latch, exit, label, None)?;
                    this.builder.build_unconditional_branch(latch).map_err(llvm_err)?;
                    if poll.is_some() {
                        this.builder.position_at_end(latch);
                        this.loop_back_edge(header, poll)?;
                    }
                    this.builder.position_at_end(exit);
                    Ok(())
                })?;
            }
            K::Loop(body) => {
                self.version_loop(body, |this| {
                    let body_bb = this.new_block("loop.body");
                    let exit = this.new_block("loop.end");
                    let poll = this.loop_poll(body);
                    let latch = poll.map_or(body_bb, |_| this.new_block("loop.next"));
                    this.builder.build_unconditional_branch(body_bb).map_err(llvm_err)?;
                    this.builder.position_at_end(body_bb);
                    this.loop_body(body, latch, exit, label, result)?;
                    this.builder.build_unconditional_branch(latch).map_err(llvm_err)?;
                    if poll.is_some() {
                        this.builder.position_at_end(latch);
                        this.loop_back_edge(body_bb, poll)?;
                    }
                    this.builder.position_at_end(exit);
                    Ok(())
                })?;
            }
            K::ForRange { var, lo, hi, inclusive, body } => {
                self.for_range(*var, lo, hi, *inclusive, body, label)?;
            }
            K::ForRangeValue { var, range, body } => {
                self.for_range_value(*var, range, body, label)?;
            }
            K::ForArray { pat, array, body } => {
                self.for_array(pat, array, body, label)?;
            }
            K::ForSlice { pat, slice, body } => {
                self.for_slice(pat, slice, body, label)?;
            }
            K::ForMap { pat, map, body } => {
                self.for_map(pat, map, body, label)?;
            }
            _ => unreachable!("loop_expr is called with a loop"),
        }
        Ok(())
    }

    pub(super) fn for_range(
        &mut self,
        var: Option<tir::LocalId>,
        lo: &'a tir::Expr,
        hi: &'a tir::Expr,
        inclusive: bool,
        body: &'a tir::Block,
        label: Option<&str>,
    ) -> GenResult<()> {
        let Ty::Int(ity) = lo.ty.clone() else {
            // The range diverges (for example `return..x`); nothing after it runs.
            self.expr_mode(lo, Mode::Use)?;
            self.expr_mode(hi, Mode::Use)?;
            return Ok(());
        };
        let lo_v = self.expr_mode(lo, Mode::Use)?;
        let lo_v = self.need_int(lo_v, &lo.ty);
        let hi_v = self.expr_mode(hi, Mode::Use)?;
        let hi_v = self.need_int(hi_v, &lo.ty);
        // `for i in 0..xs.len()` gives `i` a range that proves `xs[i]` in bounds for the whole body (issue #428).
        let fact = match (&lo.kind, &hi.kind, var, inclusive) {
            (tir::ExprKind::Int(0), tir::ExprKind::Method(tir::Method::Len, args), Some(var), false) => {
                match args.as_slice() {
                    [base] => match &base.kind {
                        tir::ExprKind::Local(collection) => Some((var, *collection)),
                        _ => None,
                    },
                    _ => None,
                }
            }
            _ => None,
        };
        self.range_loop(var, ity, inclusive, lo_v, hi_v, fact, body, label)
    }

    /// `for i in range`: evaluates the range value once and iterates its endpoints.
    pub(super) fn for_range_value(
        &mut self,
        var: Option<tir::LocalId>,
        range: &'a tir::Expr,
        body: &'a tir::Block,
        label: Option<&str>,
    ) -> GenResult<()> {
        let (elem, inclusive) = match self.defs().range_parts(&range.ty) {
            Some((inner, inclusive)) => (inner.clone(), inclusive),
            // The range already failed to type-check; evaluate it for its side effects and stop.
            None => {
                self.expr_mode(range, Mode::Use)?;
                return Ok(());
            }
        };
        let Ty::Int(ity) = elem else {
            self.expr_mode(range, Mode::Use)?;
            return Ok(());
        };
        let value = self.expr_mode(range, Mode::Use)?;
        let value = self.need(value, &range.ty);
        let value = value.into_struct_value();
        let lo_v = self.builder.build_extract_value(value, 0, "range.lo").map_err(llvm_err)?.into_int_value();
        let hi_v = self.builder.build_extract_value(value, 1, "range.hi").map_err(llvm_err)?.into_int_value();
        self.range_loop(var, ity, inclusive, lo_v, hi_v, None, body, label)
    }

    /// The shared loop for both range forms. `fact` is a bounds-check fact the body may use.
    #[allow(clippy::too_many_arguments)]
    fn range_loop(
        &mut self,
        var: Option<tir::LocalId>,
        ity: carrot_tir::IntTy,
        inclusive: bool,
        lo_v: inkwell::values::IntValue<'ctx>,
        hi_v: inkwell::values::IntValue<'ctx>,
        fact: Option<(tir::LocalId, tir::LocalId)>,
        body: &'a tir::Block,
        label: Option<&str>,
    ) -> GenResult<()> {
        let signed = ity.signed();
        self.version_loop(body, |this| {
            let counter = this.alloca(this.int_ty(ity).into(), "for.counter")?;
            this.builder.build_store(counter, lo_v).map_err(llvm_err)?;
            let header = this.new_block("for.cond");
            let body_bb = this.new_block("for.body");
            let latch = this.new_block("for.next");
            let exit = this.new_block("for.end");
            this.builder.build_unconditional_branch(header).map_err(llvm_err)?;

            this.builder.position_at_end(header);
            let cur = this.builder.build_load(this.int_ty(ity), counter, "i").map_err(llvm_err)?.into_int_value();
            let pred = match (inclusive, signed) {
                (true, true) => IntPredicate::SLE,
                (true, false) => IntPredicate::ULE,
                (false, true) => IntPredicate::SLT,
                (false, false) => IntPredicate::ULT,
            };
            let go = this.builder.build_int_compare(pred, cur, hi_v, "").map_err(llvm_err)?;
            this.builder.build_conditional_branch(go, body_bb, exit).map_err(llvm_err)?;

            this.builder.position_at_end(body_bb);
            if let Some(var) = var
                && let Some(slot) = this.slots[var.0]
            {
                this.builder.build_store(slot, cur).map_err(llvm_err)?;
            }
            if let Some(fact) = fact {
                this.bounds_facts.push(fact);
            }
            this.loop_body(body, latch, exit, label, None)?;
            if fact.is_some() {
                this.bounds_facts.pop();
            }
            this.builder.build_unconditional_branch(latch).map_err(llvm_err)?;

            // `cur < hi` (or `cur != hi` for an inclusive range) holds here, so the increment cannot overflow.
            this.builder.position_at_end(latch);
            let cur = this.builder.build_load(this.int_ty(ity), counter, "i").map_err(llvm_err)?.into_int_value();
            let inc = this.new_block("for.inc");
            if inclusive {
                let last = this.builder.build_int_compare(IntPredicate::EQ, cur, hi_v, "").map_err(llvm_err)?;
                this.builder.build_conditional_branch(last, exit, inc).map_err(llvm_err)?;
            } else {
                this.builder.build_unconditional_branch(inc).map_err(llvm_err)?;
            }
            this.builder.position_at_end(inc);
            let one = this.int_ty(ity).const_int(1, false);
            let next = this.builder.build_int_add(cur, one, "").map_err(llvm_err)?;
            this.builder.build_store(counter, next).map_err(llvm_err)?;
            this.loop_back_edge(header, this.loop_poll(body))?;

            this.builder.position_at_end(exit);
            Ok(())
        })
    }

    pub(super) fn if_expr(
        &mut self,
        cond: &'a tir::Expr,
        then: &'a tir::Block,
        other: Option<&'a tir::Expr>,
        ty: &Ty,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        let c = self.expr_mode(cond, Mode::Use)?;
        let c = self.need_int(c, &Ty::Bool);
        let result = match self.llvm_ty(ty) {
            Some(t) => Some(self.alloca(t, "if.result")?),
            None => None,
        };
        let then_bb = self.new_block("if.then");
        let else_bb = self.new_block("if.else");
        let merge = self.new_block("if.end");
        self.builder.build_conditional_branch(c, then_bb, else_bb).map_err(llvm_err)?;

        self.builder.position_at_end(then_bb);
        let v = self.block(then, Mode::Move)?;
        if let (Some(slot), Some(v)) = (result, v) {
            self.builder.build_store(slot, v).map_err(llvm_err)?;
        }
        self.builder.build_unconditional_branch(merge).map_err(llvm_err)?;

        self.builder.position_at_end(else_bb);
        if let Some(other) = other {
            let v = self.expr_mode(other, Mode::Move)?;
            if let (Some(slot), Some(v)) = (result, v) {
                self.builder.build_store(slot, v).map_err(llvm_err)?;
            }
        }
        self.builder.build_unconditional_branch(merge).map_err(llvm_err)?;

        self.builder.position_at_end(merge);
        match (result, self.llvm_ty(ty)) {
            (Some(slot), Some(t)) => Ok(Some(self.builder.build_load(t, slot, "").map_err(llvm_err)?)),
            _ => Ok(None),
        }
    }

    pub(super) fn match_expr(
        &mut self,
        scrutinee: &'a tir::Expr,
        arms: &'a [tir::Arm],
        ty: &Ty,
    ) -> GenResult<Option<BasicValueEnum<'ctx>>> {
        // A place scrutinee is matched in place: moving bindings take parts out of it (MV8). A temporary is
        // spilled; it is dropped at the end of the statement unless an arm moves parts out of it (which the
        // generated code cannot track), in which case its ownership passes to the bindings.
        let direct = self.direct_place_ptr(scrutinee)?;
        let place = match direct {
            Some(ptr) => Some(ptr),
            None => {
                let v = self.expr_mode(scrutinee, Mode::Use)?;
                let slot = match self.llvm_ty(&scrutinee.ty) {
                    Some(t) => {
                        let slot = self.alloca(t, "match.value")?;
                        let v = self.need(v, &scrutinee.ty);
                        self.builder.build_store(slot, v).map_err(llvm_err)?;
                        Some(slot)
                    }
                    None => None,
                };
                if arms.iter().all(|a| !pattern_moves(&a.pat)) {
                    self.add_temp_slot(
                        slot.unwrap_or_else(|| self.cx.ptr_type(AddressSpace::default()).get_undef()),
                        &scrutinee.ty,
                    );
                }
                slot
            }
        };
        let base = if direct.is_some() { self.place_path(scrutinee) } else { None };
        let result = match self.llvm_ty(ty) {
            Some(t) => Some(self.alloca(t, "match.result")?),
            None => None,
        };
        let merge = self.new_block("match.end");
        // Dense variant dispatch (issue #1415): when every arm is an unguarded variant pattern whose payload
        // subpatterns only bind or ignore, or a single wildcard/binding default, dispatch on the tag with one
        // `switch` instead of a compare per arm. The drop and compare glue below already dispatch this way;
        // the general path stays for guards and subpattern tests, which must read the payload only on a tag hit.
        let dispatch = self.variant_dispatch(arms, place, &scrutinee.ty);
        let mut arm_blocks: Vec<BasicBlock<'ctx>> = Vec::new();
        if let Some((enum_id, variants)) = &dispatch {
            let entry_bb = self.builder.get_insert_block().expect("a block is open");
            for _ in arms {
                arm_blocks.push(self.new_block("match.arm"));
            }
            let default_bb = match variants.iter().position(|v| v.is_none()) {
                Some(default) => arm_blocks[default],
                None => {
                    let bb = self.new_block("match.unreachable");
                    self.builder.position_at_end(bb);
                    self.builder.build_unreachable().map_err(llvm_err)?;
                    bb
                }
            };
            // The unreachable default was terminated above; the tag load and switch belong in the block the
            // match started in.
            self.builder.position_at_end(entry_bb);
            let ptr = place.expect("a dispatched enum has storage");
            let i32_ty = self.cx.i32_type();
            let tag = self.load_tag(ptr, *enum_id)?;
            let cases: Vec<_> = variants
                .iter()
                .enumerate()
                .filter_map(|(arm, v)| v.map(|index| (i32_ty.const_int(index as u64, false), arm_blocks[arm])))
                .collect();
            self.builder.build_switch(tag, default_bb, &cases).map_err(llvm_err)?;
        }
        for (arm_index, arm) in arms.iter().enumerate() {
            let arm_bb = if dispatch.is_some() { arm_blocks[arm_index] } else { self.new_block("match.arm") };
            let next = if dispatch.is_some() { None } else { Some(self.new_block("match.next")) };
            if dispatch.is_none() {
                let ok = self.pat_test(&arm.pat, place, &scrutinee.ty)?;
                self.builder
                    .build_conditional_branch(ok, arm_bb, next.expect("the compare chain has a next block"))
                    .map_err(llvm_err)?;
            }
            self.builder.position_at_end(arm_bb);
            self.scopes.push(Vec::new());
            self.pat_bind(&arm.pat, place, &scrutinee.ty, base.as_ref(), &mut Vec::new())?;
            let mut bound = Vec::new();
            collect_bindings(&arm.pat, &mut bound);
            for id in bound {
                self.scopes.last_mut().expect("an arm scope is open").push(id);
            }
            if let Some(guard) = &arm.guard {
                let g = self.expr_mode(guard, Mode::Use)?;
                let g = self.need_int(g, &Ty::Bool);
                let body_bb = self.new_block("match.body");
                let fail_bb = self.new_block("match.guard.fail");
                self.builder.build_conditional_branch(g, body_bb, fail_bb).map_err(llvm_err)?;
                // A failed guard does not take the arm: the parts the pattern bound are still owned by the
                // scrutinee, so put their drop flags back. The binding slots are discarded unread.
                self.builder.position_at_end(fail_bb);
                if let Some((root, base)) = &base {
                    let mut paths = Vec::new();
                    self.pattern_moved_paths(&arm.pat, &scrutinee.ty, &mut Vec::new(), &mut paths);
                    for path in paths {
                        let mut full = base.clone();
                        full.extend(path);
                        self.set_initialized(*root, &full);
                    }
                }
                self.builder
                    .build_unconditional_branch(next.expect("a guarded arm is never dispatched by switch"))
                    .map_err(llvm_err)?;
                self.builder.position_at_end(body_bb);
            }
            let v = self.expr_mode(&arm.body, Mode::Move)?;
            // The arm's bindings drop at the end of the arm (MV8).
            self.drop_scope(self.scopes.len() - 1)?;
            self.scopes.pop();
            if let (Some(slot), Some(v)) = (result, v) {
                self.builder.build_store(slot, v).map_err(llvm_err)?;
            }
            self.builder.build_unconditional_branch(merge).map_err(llvm_err)?;
            if let Some(next) = next {
                self.builder.position_at_end(next);
            }
        }
        // The checker proved the arms exhaustive.
        if dispatch.is_none() {
            self.builder.build_unreachable().map_err(llvm_err)?;
        }
        self.builder.position_at_end(merge);
        match (result, self.llvm_ty(ty)) {
            (Some(slot), Some(t)) => Ok(Some(self.builder.build_load(t, slot, "").map_err(llvm_err)?)),
            _ => Ok(None),
        }
    }

    /// The switch dispatch for a `match` on an enum (issue #1415): `Some((enum id, per-arm variant index))`,
    /// with `None` for the single wildcard/binding default arm, when every arm is unguarded and every payload
    /// subpattern only binds or ignores. `None` (fall back to the compare chain) otherwise, and when the arms
    /// neither cover every variant nor have a default.
    fn variant_dispatch(
        &self,
        arms: &[tir::Arm],
        place: Option<PointerValue<'ctx>>,
        ty: &Ty,
    ) -> Option<(usize, Vec<Option<usize>>)> {
        let Ty::Enum(def) = ty else { return None };
        place?;
        let variant_count = self.program.enums[def.id].variants.len();
        let mut seen = vec![false; variant_count];
        let mut per_arm = Vec::with_capacity(arms.len());
        let mut default_seen = false;
        for arm in arms {
            if arm.guard.is_some() {
                return None;
            }
            match &arm.pat {
                Pat::Variant(index, subs) if subs.iter().all(|s| matches!(s, Pat::Wild | Pat::Binding(..))) => {
                    let index = *index;
                    if index >= variant_count || seen[index] {
                        return None;
                    }
                    seen[index] = true;
                    per_arm.push(Some(index));
                }
                Pat::Wild | Pat::Binding(..) if !default_seen => {
                    default_seen = true;
                    per_arm.push(None);
                }
                _ => return None,
            }
        }
        if default_seen || seen.iter().all(|covered| *covered) { Some((def.id, per_arm)) } else { None }
    }

    /// `for pattern in array`: binds each element in order.
    pub(super) fn for_array(
        &mut self,
        pat: &'a Pat,
        array: &'a tir::Expr,
        body: &'a tir::Block,
        label: Option<&str>,
    ) -> GenResult<()> {
        let Ty::Array(elem, n) = &array.ty else {
            // The array expression diverges; nothing after it runs.
            self.expr_mode(array, Mode::Use)?;
            return Ok(());
        };
        let base = self.place_ptr(array)?;
        let array_t = self.llvm_ty(&array.ty);
        self.version_loop(body, |this| {
            let counter = this.alloca(this.usize_ty.into(), "for.index")?;
            this.builder.build_store(counter, this.usize_ty.const_zero()).map_err(llvm_err)?;
            let header = this.new_block("for.cond");
            let body_bb = this.new_block("for.body");
            let latch = this.new_block("for.next");
            let exit = this.new_block("for.end");
            this.builder.build_unconditional_branch(header).map_err(llvm_err)?;

            this.builder.position_at_end(header);
            let i = this.builder.build_load(this.usize_ty, counter, "i").map_err(llvm_err)?.into_int_value();
            let len = this.usize_ty.const_int(*n, false);
            let go = this.builder.build_int_compare(IntPredicate::ULT, i, len, "").map_err(llvm_err)?;
            this.builder.build_conditional_branch(go, body_bb, exit).map_err(llvm_err)?;

            this.builder.position_at_end(body_bb);
            let elem_ptr = match (base, array_t) {
                (Some(base), Some(t)) => {
                    let zero = this.usize_ty.const_zero();
                    // SAFETY (LLVM): i < n.
                    Some(unsafe { this.builder.build_in_bounds_gep(t, base, &[zero, i], "") }.map_err(llvm_err)?)
                }
                _ => None,
            };
            this.pat_bind(pat, elem_ptr, elem, None, &mut Vec::new())?;
            this.loop_body(body, latch, exit, label, None)?;
            this.builder.build_unconditional_branch(latch).map_err(llvm_err)?;

            this.builder.position_at_end(latch);
            let i = this.builder.build_load(this.usize_ty, counter, "i").map_err(llvm_err)?.into_int_value();
            let next = this.builder.build_int_add(i, this.usize_ty.const_int(1, false), "").map_err(llvm_err)?;
            this.builder.build_store(counter, next).map_err(llvm_err)?;
            this.loop_back_edge(header, this.loop_poll(body))?;
            this.builder.position_at_end(exit);
            Ok(())
        })
    }

    /// `for pattern in map`: binds each live `(key, value)` pair; the map is borrowed. The hash table's slots are
    /// scanned in order and empty ones are skipped, so the iteration order is unspecified.
    pub(super) fn for_map(
        &mut self,
        pat: &'a Pat,
        map: &'a tir::Expr,
        body: &'a tir::Block,
        label: Option<&str>,
    ) -> GenResult<()> {
        let Some((key, value, _)) = self.map_info(&map.ty) else {
            self.expr_mode(map, Mode::Use)?;
            return Ok(());
        };
        let (key, value) = (&key, &value);
        let pair = Ty::Tuple(vec![(**key).clone(), (**value).clone()]);
        let entry = Self::map_entry_ty(key, value);
        let entry_t = self.llvm_ty(&entry).expect("a map entry has a type").into_struct_type();
        let v = self.expr_mode(map, Mode::Use)?;
        // `for` borrows the map (IT1): a map that is not a place is a temporary of the statement, dropped with its
        // entries after the loop (DR5).
        if !is_lvalue(map) {
            self.add_temp_value(v, &map.ty)?;
        }
        let s = self.need(v, &map.ty).into_struct_value();
        let base = self.builder.build_extract_value(s, 0, "map.ptr").map_err(llvm_err)?.into_pointer_value();
        let cap = self.builder.build_extract_value(s, 2, "map.cap").map_err(llvm_err)?.into_int_value();
        self.version_loop(body, |this| {
            let counter = this.alloca(this.usize_ty.into(), "for.index")?;
            this.builder.build_store(counter, this.usize_ty.const_zero()).map_err(llvm_err)?;
            let header = this.new_block("for.cond");
            let body_bb = this.new_block("for.body");
            let bind = this.new_block("for.bind");
            let latch = this.new_block("for.next");
            let exit = this.new_block("for.end");
            this.builder.build_unconditional_branch(header).map_err(llvm_err)?;

            this.builder.position_at_end(header);
            let i = this.builder.build_load(this.usize_ty, counter, "i").map_err(llvm_err)?.into_int_value();
            let go = this.builder.build_int_compare(IntPredicate::ULT, i, cap, "").map_err(llvm_err)?;
            this.builder.build_conditional_branch(go, body_bb, exit).map_err(llvm_err)?;

            this.builder.position_at_end(body_bb);
            // SAFETY (LLVM): i < cap.
            let slot = unsafe { this.builder.build_in_bounds_gep(entry_t, base, &[i], "") }.map_err(llvm_err)?;
            let hash_field = this.builder.build_struct_gep(entry_t, slot, 2, "").map_err(llvm_err)?;
            let hash =
                this.builder.build_load(this.cx.i64_type(), hash_field, "map.hash").map_err(llvm_err)?.into_int_value();
            let occupied = this
                .builder
                .build_int_compare(IntPredicate::NE, hash, this.cx.i64_type().const_zero(), "")
                .map_err(llvm_err)?;
            this.builder.build_conditional_branch(occupied, bind, latch).map_err(llvm_err)?;

            this.builder.position_at_end(bind);
            // The entry is `(key, value, hash)`; a `(key, value)` tuple shares the first two fields' layout, so the
            // pattern binds views into the map at the same addresses the key and value occupy.
            this.pat_bind(pat, Some(slot), &pair, None, &mut Vec::new())?;
            this.loop_body(body, latch, exit, label, None)?;
            this.builder.build_unconditional_branch(latch).map_err(llvm_err)?;

            this.builder.position_at_end(latch);
            let i = this.builder.build_load(this.usize_ty, counter, "i").map_err(llvm_err)?.into_int_value();
            let next = this.builder.build_int_add(i, this.usize_ty.const_int(1, false), "").map_err(llvm_err)?;
            this.builder.build_store(counter, next).map_err(llvm_err)?;
            this.loop_back_edge(header, this.loop_poll(body))?;
            this.builder.position_at_end(exit);
            Ok(())
        })
    }

    pub(super) fn for_slice(
        &mut self,
        pat: &'a Pat,
        slice: &'a tir::Expr,
        body: &'a tir::Block,
        label: Option<&str>,
    ) -> GenResult<()> {
        let Ty::Slice(elem) = &slice.ty else {
            // The slice expression diverges; nothing after it runs.
            self.expr_mode(slice, Mode::Use)?;
            return Ok(());
        };
        let elem = (**elem).clone();
        let v = self.expr_mode(slice, Mode::Use)?;
        let s = self.need(v, &slice.ty).into_struct_value();
        let base = self.builder.build_extract_value(s, 0, "slice.ptr").map_err(llvm_err)?.into_pointer_value();
        let len = self.builder.build_extract_value(s, 1, "slice.len").map_err(llvm_err)?.into_int_value();
        self.version_loop(body, |this| {
            let counter = this.alloca(this.usize_ty.into(), "for.index")?;
            this.builder.build_store(counter, this.usize_ty.const_zero()).map_err(llvm_err)?;
            let header = this.new_block("for.cond");
            let body_bb = this.new_block("for.body");
            let latch = this.new_block("for.next");
            let exit = this.new_block("for.end");
            this.builder.build_unconditional_branch(header).map_err(llvm_err)?;

            this.builder.position_at_end(header);
            let i = this.builder.build_load(this.usize_ty, counter, "i").map_err(llvm_err)?.into_int_value();
            let go = this.builder.build_int_compare(IntPredicate::ULT, i, len, "").map_err(llvm_err)?;
            this.builder.build_conditional_branch(go, body_bb, exit).map_err(llvm_err)?;

            this.builder.position_at_end(body_bb);
            let elem_ptr = match this.llvm_ty(&elem) {
                Some(t) => {
                    // SAFETY (LLVM): i < len.
                    Some(unsafe { this.builder.build_in_bounds_gep(t, base, &[i], "") }.map_err(llvm_err)?)
                }
                None => None,
            };
            this.pat_bind(pat, elem_ptr, &elem, None, &mut Vec::new())?;
            this.loop_body(body, latch, exit, label, None)?;
            this.builder.build_unconditional_branch(latch).map_err(llvm_err)?;

            this.builder.position_at_end(latch);
            let i = this.builder.build_load(this.usize_ty, counter, "i").map_err(llvm_err)?.into_int_value();
            let next = this.builder.build_int_add(i, this.usize_ty.const_int(1, false), "").map_err(llvm_err)?;
            this.builder.build_store(counter, next).map_err(llvm_err)?;
            this.loop_back_edge(header, this.loop_poll(body))?;
            this.builder.position_at_end(exit);
            Ok(())
        })
    }
}
