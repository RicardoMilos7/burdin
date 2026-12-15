//! Which functions code generation emits (the same roots and the same walk as `carrot_codegen`'s reachability pass),
//! so the inspection commands agree with the binary about what is in it.

use carrot_tir::visit::{Visit, walk_expr};
use carrot_tir::{Expr, ExprKind, FuncId, Program, Ty};
use std::collections::HashSet;

/// The functions code generation starts from: `main`, the `test` and `bench` blocks, and the exported functions.
/// A type's `Drop`, `eq`, `lt`, `clone`, and allocator methods are reached when a reachable body mentions that type,
/// and a vtable's when one makes it (matching `carrot_codegen`'s reachability pass, issue #1119).
pub fn roots(program: &Program) -> Vec<usize> {
    let mut roots: Vec<usize> = Vec::new();
    roots.extend(program.main.map(|id| id.0));
    roots.extend(program.tests.iter().map(|t| t.func.0));
    roots.extend(program.benches.iter().map(|b| b.func.0));
    roots.extend(program.functions.iter().enumerate().filter(|(_, f)| f.exported).map(|(i, _)| i));
    roots.retain(|&i| i < program.functions.len());
    roots
}

/// Every function a body calls and every closure it creates, in body order. A box into an `any` counts as a call of
/// the vtable's methods, and a closure's body belongs to the function that creates it.
pub struct Refs<'p> {
    program: &'p Program,
    /// The calls, with the span of the call expression.
    pub calls: Vec<(FuncId, carrot_diag::Span)>,
    seen_closures: HashSet<usize>,
    seen_types: HashSet<(bool, usize)>,
}

impl<'p> Refs<'p> {
    pub fn new(program: &'p Program) -> Refs<'p> {
        Refs { program, calls: Vec::new(), seen_closures: HashSet::new(), seen_types: HashSet::new() }
    }

    /// Collects the calls of one function into `calls` (cleared first).
    pub fn of_function(&mut self, f: &carrot_tir::Function) {
        self.calls.clear();
        self.seen_closures.clear();
        for local in &f.locals {
            self.note_ty(&local.ty, f.span);
        }
        self.block(&f.body);
    }

    /// Notes every struct and enum a type mentions, marking its `Drop` and hand-written comparison/clone methods
    /// reachable (matching `carrot_codegen::emit::reach::Walker::note_ty`).
    fn note_ty(&mut self, ty: &Ty, span: carrot_diag::Span) {
        match ty {
            Ty::Struct(a) | Ty::Enum(a) => {
                let is_enum = matches!(ty, Ty::Enum(_));
                if !self.seen_types.insert((is_enum, a.id)) {
                    return;
                }
                let (drop_method, derives, fields): (Option<FuncId>, &carrot_tir::Derives, Vec<Ty>) = if is_enum {
                    let e = &self.program.enums[a.id];
                    (
                        e.drop_method,
                        &e.derives,
                        e.variants.iter().flat_map(|v| v.fields.iter().map(|f| f.ty.clone())).collect(),
                    )
                } else {
                    let s = &self.program.structs[a.id];
                    (s.drop_method, &s.derives, s.fields.iter().map(|f| f.ty.clone()).collect())
                };
                for id in [drop_method, derives.eq_method, derives.lt_method, derives.clone_method, derives.hash_method]
                    .into_iter()
                    .flatten()
                {
                    if id.0 < self.program.functions.len() {
                        self.calls.push((id, span));
                    }
                }
                for f in &fields {
                    self.note_ty(f, span);
                }
                let allocator = self.program.allocator_functions(ty).into_iter().flatten();
                self.calls.extend(allocator.map(|id| (id, span)));
            }
            Ty::Ref { inner: t, .. } | Ty::Slice(t) | Ty::Array(t, _) | Ty::CPtr(t) => {
                self.note_ty(t, span);
            }
            Ty::Heap(t, alloc) => {
                self.note_ty(t, span);
                if let carrot_tir::Alloc::Value(a) = alloc {
                    self.note_ty(a, span);
                }
            }
            Ty::Tuple(ts) => {
                for t in ts {
                    self.note_ty(t, span);
                }
            }
            _ => {}
        }
    }
}

impl Visit for Refs<'_> {
    fn expr(&mut self, e: &Expr) {
        self.note_ty(&e.ty, e.span);
        match &e.kind {
            ExprKind::Call(id, _, _) if id.0 < self.program.functions.len() => self.calls.push((*id, e.span)),
            ExprKind::BoxAny { vtable, .. } | ExprKind::AnyView { vtable, .. } => {
                let entries = self.program.vtable_functions(*vtable);
                self.calls.extend(entries.into_iter().map(|id| (id, e.span)));
            }
            ExprKind::Closure { closure, .. } if self.seen_closures.insert(*closure) => {
                let func = &self.program.closures[*closure].func;
                for local in &func.locals {
                    self.note_ty(&local.ty, func.span);
                }
                self.block(&func.body);
            }
            _ => {}
        }
        walk_expr(self, e);
    }
}

/// Flags indexed like `program.functions`: whether code generation emits the function's body.
pub fn functions(program: &Program) -> Vec<bool> {
    let mut reached = vec![false; program.functions.len()];
    let mut pending: Vec<usize> = Vec::new();
    for root in roots(program) {
        if !reached[root] {
            reached[root] = true;
            pending.push(root);
        }
    }
    let mut refs = Refs::new(program);
    while let Some(i) = pending.pop() {
        refs.of_function(&program.functions[i]);
        for (callee, _) in &refs.calls {
            if !reached[callee.0] && !program.functions[callee.0].symbolic {
                reached[callee.0] = true;
                pending.push(callee.0);
            }
        }
    }
    reached
}
