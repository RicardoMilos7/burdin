//! Compile-time conditions (`spec/const-eval.md`, CE4): an `if` whose condition is built only from literals, `const`
//! items (the `target`, `build`, and generated `features` facts among them), operators, and enum variant paths keeps
//! only the taken branch in the generated code. Checking only marks the condition; the interpreter evaluates it after the memory checks.

use super::{FnCx, mk};
use burdin_syntax::ast;
use burdin_tir::FxHashMap as HashMap;
use burdin_tir::{self as tir, ExprKind as K, Ty};

impl FnCx<'_> {
    /// Wraps `cond` in [`tir::ExprKind::ConstCond`] when it is a compile-time condition. Any other condition is
    /// returned as it is, and the `if` is an ordinary run-time `if`.
    pub(super) fn mark_const_condition(&self, cond: tir::Expr) -> tir::Expr {
        if !self.is_const_condition(&cond) {
            return cond;
        }
        let (ty, span) = (cond.ty.clone(), cond.span);
        mk(K::ConstCond(Box::new(cond)), ty, span)
    }

    /// Whether `e` is built only from the forms CE4 lists. A literal alone is one, so `if true { ... }` is too.
    fn is_const_condition(&self, e: &tir::Expr) -> bool {
        match &e.kind {
            K::Bool(_) | K::Int(_) | K::Float(_) | K::Char(_) | K::Str(_) | K::Unit | K::Const(_) => true,
            K::Unary(_, x) | K::Cast(x) => self.is_const_condition(x),
            K::Binary(_, a, b) => self.is_const_condition(a) && self.is_const_condition(b),
            K::Variant(_, fields) => fields.iter().all(|(_, f)| self.is_const_condition(f)),
            _ => false,
        }
    }
}

impl FnCx<'_> {
    /// `const assert(cond, "message")` (`spec/const-eval.md`, CE13). The condition is a `bool` const expression:
    /// the locals of the body are not visible in it, as in a `const` initializer, except the variables of an
    /// unrolled reflection loop, which stand for compile-time values. The interpreter evaluates it, per instance in
    /// a generic body, and reports E0226 when it is false.
    pub(super) fn const_assert(&mut self, a: &ast::ConstAssert) -> tir::Expr {
        let mut visible: HashMap<String, tir::LocalId> = HashMap::default();
        for scope in &self.scopes {
            for (name, id) in scope {
                if self.reflect.contains_key(id) {
                    visible.insert(name.clone(), *id);
                } else {
                    visible.remove(name);
                }
            }
        }
        let saved = std::mem::replace(&mut self.scopes, vec![visible]);
        let cond = self.expr(&a.cond, Some(&Ty::Bool));
        let cond = self.expect_ty(cond, &Ty::Bool);
        self.scopes = saved;
        let message = a.message.as_ref().map(|(text, _)| text.clone());
        mk(K::ConstAssert { cond: Box::new(cond), message, predicate: None }, Ty::Unit, a.span)
    }
}
