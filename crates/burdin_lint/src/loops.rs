//! `constant_loop_condition` (`spec/lint.md`, LN43): a `while` whose condition cannot change while the loop runs, and
//! whose body has no way out. The loop runs forever, or never, and a loop that was meant to end is a bug.
//!
//! The check is on the syntax tree and prefers silence. The condition must be built only from literals, names,
//! fields, operators, and casts (a call may read anything). Every name in it must be left alone by the body: not
//! assigned, not borrowed with `&mut`, not marked `mut` at a call, not the receiver of a method call, not captured by
//! a closure, not shadowed. A dereference is not pure either: a pointer may name memory another thread writes. A body with a `break`, a `return`, a `?`, or a call that never returns can end the loop,
//! so such a loop is not reported. A name that starts with a capital letter may be a `static mut`, which a called
//! function can change, so a condition with one is not reported either.

use crate::walk::{Visit, for_each_fn, walk_expr, walk_pattern};
use crate::{Ctx, Finding, Lint};
use burdin_syntax::ast::*;
use std::collections::HashSet;

const NEVER_RETURNS: [&str; 5] = ["panic", "unreachable", "todo", "unimplemented", "exit"];

pub fn check(cx: &Ctx, out: &mut Vec<Finding>) {
    for source in &cx.input.files {
        let mut finder = Finder { out: &mut *out };
        for_each_fn(source.ast, &|span| cx.is_generated(span), &mut |_, f| finder.block(&f.body));
    }
}

struct Finder<'a> {
    out: &'a mut Vec<Finding>,
}

impl Visit for Finder<'_> {
    fn expr(&mut self, e: &Expr) {
        if let ExprKind::While { cond, body } = &e.kind
            && let Some(roots) = constant_roots(cond)
        {
            let mut scan = Scan { roots: &roots, changed: false, exits: false };
            scan.block(body);
            if !scan.changed && !scan.exits {
                let reason = if roots.is_empty() {
                    "the condition is made of literals, so every iteration sees the same value"
                } else {
                    "nothing in the loop body changes what the condition reads"
                };
                self.out.push(
                    Finding::new(Lint::ConstantLoopCondition, cond.span, "the condition of this loop never changes")
                        .note(reason)
                        .note("the loop has no `break` or `return`, so it runs forever or not at all; use `loop` if it is meant to run forever"),
                );
            }
        }
        walk_expr(self, e);
    }
}

/// The names a condition reads, when it is made only of pure parts; `None` when it holds a call or anything else that
/// could read state the body changes.
fn constant_roots(cond: &Expr) -> Option<HashSet<String>> {
    let mut roots = HashSet::new();
    pure(cond, &mut roots).then_some(roots)
}

fn pure(e: &Expr, roots: &mut HashSet<String>) -> bool {
    match &e.kind {
        ExprKind::Int(_) | ExprKind::Float(_) | ExprKind::Char(_) | ExprKind::Str(_) | ExprKind::Bool(_) => true,
        ExprKind::Unit => true,
        ExprKind::Name { name, .. } => {
            roots.insert(name.name.clone());
            !name.name.starts_with(char::is_uppercase)
        }
        ExprKind::SelfValue => {
            roots.insert("self".to_string());
            true
        }
        ExprKind::Binary(_, a, b) => pure(a, roots) && pure(b, roots),
        ExprKind::Unary(UnOp::Neg | UnOp::Not, a) => pure(a, roots),
        ExprKind::Cast(a, _) | ExprKind::Field(a, _) | ExprKind::TupleField(a, _, _) => pure(a, roots),
        ExprKind::Index(a, b) => pure(a, roots) && pure(b, roots),
        ExprKind::Tuple(items) => items.iter().all(|i| pure(i, roots)),
        _ => false,
    }
}

/// The local a place expression starts from.
fn root_of(e: &Expr) -> Option<&str> {
    match &e.kind {
        ExprKind::Name { name, .. } => Some(&name.name),
        ExprKind::SelfValue => Some("self"),
        ExprKind::Field(a, _) | ExprKind::TupleField(a, _, _) | ExprKind::Index(a, _) => root_of(a),
        ExprKind::Unary(UnOp::Deref, a) => root_of(a),
        _ => None,
    }
}

/// Whether the loop body can change what the condition reads, or leave the loop.
struct Scan<'a> {
    roots: &'a HashSet<String>,
    changed: bool,
    exits: bool,
}

impl Scan<'_> {
    fn is_root(&self, e: &Expr) -> bool {
        root_of(e).is_some_and(|r| self.roots.contains(r))
    }

    fn mentions_root(&self, e: &Expr) -> bool {
        struct Names<'r>(&'r HashSet<String>, bool);
        impl Visit for Names<'_> {
            fn expr(&mut self, e: &Expr) {
                match &e.kind {
                    ExprKind::Name { name, .. } if self.0.contains(&name.name) => self.1 = true,
                    ExprKind::SelfValue if self.0.contains("self") => self.1 = true,
                    _ => {}
                }
                walk_expr(self, e);
            }
        }
        let mut names = Names(self.roots, false);
        names.expr(e);
        names.1
    }
}

impl Visit for Scan<'_> {
    fn expr(&mut self, e: &Expr) {
        match &e.kind {
            ExprKind::Assign(place, _) | ExprKind::CompoundAssign(_, place, _) if self.is_root(place) => {
                self.changed = true;
            }
            ExprKind::Unary(UnOp::RefMut, place) if self.is_root(place) => self.changed = true,
            ExprKind::For { iter, mutable: true, .. } if self.is_root(iter) => self.changed = true,
            ExprKind::Call(callee, args) => {
                if let ExprKind::Field(receiver, _) = &callee.kind
                    && self.is_root(receiver)
                {
                    self.changed = true;
                }
                if args.iter().any(|a| a.mut_marker && self.mentions_root(&a.expr)) {
                    self.changed = true;
                }
                if let ExprKind::Name { name, .. } = &callee.kind
                    && NEVER_RETURNS.contains(&name.name.as_str())
                {
                    self.exits = true;
                }
            }
            ExprKind::Closure { .. } if self.mentions_root(e) => self.changed = true,
            ExprKind::Break { .. } | ExprKind::Return(_) | ExprKind::Try(_) => self.exits = true,
            _ => {}
        }
        walk_expr(self, e);
    }

    fn pattern(&mut self, p: &Pattern) {
        if let PatternKind::Binding { name, .. } = &p.kind
            && self.roots.contains(&name.name)
        {
            self.changed = true;
        }
        walk_pattern(self, p);
    }
}
