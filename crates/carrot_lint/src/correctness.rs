//! The correctness lints that need types: `unused_result` (LN41), `unused_must_use` (LN42), and `unreachable_pattern`
//! (LN44) (`spec/lint.md`).
//!
//! They read the typed tree one function body at a time. `unused_result` and `unused_must_use` look at the statements
//! of a block whose value is thrown away; `unreachable_pattern` asks the compiler's exhaustiveness machinery whether
//! an arm can still match a value that no earlier arm matches.

use crate::walk::Visit as AstVisit;
use crate::walk::{for_each_fn, walk_expr as ast_walk_expr};
use crate::{Ctx, Finding, Lint};
use carrot_diag::{FileId, Span};
use carrot_syntax::ast::{self, ExprKind as AstKind};
use carrot_tir::visit::{Visit, walk_block, walk_expr};
use carrot_tir::{Arm, Block, Expr, ExprKind, LangItem, Program, Stmt, Ty, TypeDefs};
use std::collections::{HashMap, HashSet};

type Key = (FileId, u32, u32);

fn key(span: Span) -> Key {
    (span.file, span.lo, span.hi)
}

pub fn check(cx: &Ctx, out: &mut Vec<Finding>) {
    let program = cx.input.program;
    let defs = TypeDefs { structs: &program.structs, enums: &program.enums };
    let info = AstInfo::collect(cx);
    let mut found = Vec::new();
    let bodies = program
        .functions
        .made()
        .map(|(_, f)| (f.span, &f.body))
        .chain(program.closures.iter().map(|c| (c.span, &c.func.body)));
    for (span, body) in bodies {
        if !cx.in_package(span) || cx.is_generated(span) {
            continue;
        }
        let mut walk = Walk { cx, program, defs: &defs, info: &info, out: &mut found };
        walk.block(body);
    }
    out.extend(found);
}

/// What the typed tree lacks: the span of each `match` arm's pattern, and the structs the package declares itself.
struct AstInfo {
    /// The pattern span of each arm of a `match`, by the span of the whole `match`; an `else` arm gets the arm's span.
    /// A `match` that tests types (`any` downcasts) is left out: its arms are not ordinary patterns.
    matches: HashMap<Key, Vec<Span>>,
    local_structs: HashSet<String>,
}

impl AstInfo {
    fn collect(cx: &Ctx) -> AstInfo {
        let mut info = AstInfo { matches: HashMap::new(), local_structs: HashSet::new() };
        struct Matches<'a>(&'a mut HashMap<Key, Vec<Span>>);
        impl AstVisit for Matches<'_> {
            fn expr(&mut self, e: &ast::Expr) {
                if let AstKind::Match(_, arms) = &e.kind
                    && !arms
                        .iter()
                        .any(|a| matches!(a.pattern.as_ref().map(|p| &p.kind), Some(ast::PatternKind::Typed { .. })))
                {
                    let spans = arms.iter().map(|a| a.pattern.as_ref().map_or(a.span, |p| p.span)).collect();
                    self.0.insert(key(e.span), spans);
                }
                ast_walk_expr(self, e);
            }
        }
        for source in &cx.input.files {
            for item in &source.ast.items {
                if let ast::Item::Struct(s) = item {
                    info.local_structs.insert(s.name.name.clone());
                }
            }
            for_each_fn(source.ast, &|span| cx.is_generated(span), &mut |_, f| {
                Matches(&mut info.matches).block(&f.body)
            });
        }
        info
    }
}

struct Walk<'a> {
    cx: &'a Ctx<'a>,
    program: &'a Program,
    defs: &'a TypeDefs<'a>,
    info: &'a AstInfo,
    out: &'a mut Vec<Finding>,
}

impl Visit for Walk<'_> {
    fn block(&mut self, b: &Block) {
        for s in &b.stmts {
            if let Stmt::Expr(e) = s {
                self.dropped(e);
            }
        }
        walk_block(self, b);
    }

    fn expr(&mut self, e: &Expr) {
        if let ExprKind::Match(scrutinee, arms) = &e.kind {
            self.arms(e.span, &scrutinee.ty, arms);
        }
        walk_expr(self, e);
    }
}

impl Walk<'_> {
    /// An expression statement: its value is dropped on the spot.
    fn dropped(&mut self, e: &Expr) {
        if !self.cx.in_package(e.span) || e.span.lo == e.span.hi {
            return;
        }
        match &e.ty {
            Ty::Enum(a) => {
                let name = match self.program.enums[a.id].lang {
                    Some(LangItem::Result) => "Result",
                    Some(LangItem::Option) => "Option",
                    _ => return,
                };
                self.out.push(
                    Finding::new(Lint::UnusedResult, e.span, format!("unused `{name}` value"))
                        .note(match name {
                            "Result" => "the call may have failed, and nothing looks at the error; handle it with `?` or a `match`, or write `let _ = ...` to ignore it on purpose",
                            _ => "the value is dropped without being looked at; use it, or write `let _ = ...` to ignore it on purpose",
                        }),
                );
            }
            Ty::Struct(a) => {
                if let Some(what) = self.must_use_struct(&a.name, self.program.structs[a.id].lang) {
                    self.out.push(
                        Finding::new(Lint::UnusedMustUse, e.span, format!("unused {what} that does nothing until it is used"))
                            .note("an iterator is lazy: this statement builds it and drops it without running it; consume it with a `for` loop or a method such as `count()`, `to_list()`, or `for_each(...)`"),
                    );
                }
            }
            _ => {}
        }
    }

    /// Whether a struct is a standard-library iterator, and a description of it. The standard library's iterator
    /// types are the language-known ones and the adapters, which are named `...Iter`; a type the package declares
    /// itself is never one.
    fn must_use_struct(&self, name: &str, lang: Option<LangItem>) -> Option<&'static str> {
        if matches!(
            lang,
            Some(
                LangItem::ListIntoIter
                    | LangItem::ArrayIntoIter
                    | LangItem::MapIntoIter
                    | LangItem::RangeIter
                    | LangItem::RangeIterInclusive
            )
        ) {
            return Some("iterator");
        }
        let bare = name.split('<').next().unwrap_or(name);
        let bare = bare.rsplit('.').next().unwrap_or(bare);
        (bare.ends_with("Iter") && bare != "Iter" && !self.info.local_structs.contains(bare))
            .then_some("iterator adapter")
    }

    /// `unreachable_pattern`: an arm that matches nothing the arms before it leave out.
    fn arms(&mut self, span: Span, scrutinee: &Ty, arms: &[Arm]) {
        let Some(spans) = self.info.matches.get(&key(span)) else { return };
        if spans.len() != arms.len() || !self.cx.in_package(span) {
            return;
        }
        let mut ty = scrutinee;
        while let Ty::Ref { inner, .. } = ty {
            ty = inner;
        }
        let mut previous: Vec<&carrot_tir::Pat> = Vec::new();
        for (arm, pattern) in arms.iter().zip(spans) {
            if !previous.is_empty() && !carrot_tir::exhaust::useful(ty, &previous, &arm.pat, self.defs) {
                self.out.push(
                    Finding::new(Lint::UnreachablePattern, *pattern, "unreachable pattern")
                        .note("the arms before it already match every value this arm matches, so it can never run"),
                );
            }
            if arm.guard.is_none() {
                previous.push(&arm.pat);
            }
        }
    }
}
