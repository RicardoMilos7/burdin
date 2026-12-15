//! Constants: their values are computed at compile time and expanded at every use, so they must not depend on
//! themselves.

use crate::session::NamedSrc;
use carrot_diag::{Code, Diagnostics};
use carrot_syntax::ast;
use carrot_tir::visit::{Visit, walk_expr};
use carrot_tir::{self as tir, ConstId};

/// A constant is expanded at every use, so it must not refer to itself, directly or through other constants.
pub(crate) fn check_const_cycles(
    consts: &[tir::Const],
    decls: &tir::LazyVec<'_, NamedSrc<'_, ast::ConstDecl>>,
    start: usize,
    diags: &mut Diagnostics,
) {
    // A constant from before `start` names none after it.
    // Every constant the initializer names, anywhere in it. A cycle through a function call is found when the
    // interpreter evaluates the constant (`spec/const-eval.md`, CE2).
    fn refs(e: &tir::Expr, out: &mut Vec<ConstId>) {
        struct Refs<'a>(&'a mut Vec<ConstId>);
        impl Visit for Refs<'_> {
            fn expr(&mut self, e: &tir::Expr) {
                if let tir::ExprKind::Const(id) = &e.kind {
                    self.0.push(*id);
                }
                walk_expr(self, e);
            }
        }
        Refs(out).expr(e);
    }
    let deps: Vec<Vec<ConstId>> = consts
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let mut v = Vec::new();
            if i >= start {
                refs(&c.value, &mut v);
            }
            v
        })
        .collect();
    for i in start..decls.len() {
        if deps[i].iter().any(|d| reaches(d.0, i, &deps)) {
            diags.error(
                Code::CYCLIC_DECLARATION,
                decls[i].decl.name.span,
                format!("constant `{}` depends on itself", decls[i].decl.name.name),
            );
        }
    }
    fn reaches(from: usize, to: usize, deps: &[Vec<ConstId>]) -> bool {
        let mut seen = vec![false; deps.len()];
        let mut stack = vec![from];
        while let Some(n) = stack.pop() {
            if n == to {
                return true;
            }
            if !std::mem::replace(&mut seen[n], true) {
                stack.extend(deps[n].iter().map(|d| d.0));
            }
        }
        false
    }
}
