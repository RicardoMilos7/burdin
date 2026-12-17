//! The entry points of body checking: one constant, or one function.

use super::{AssertionScope, FnCx};
use crate::globals::Globals;
use crate::session::{FnItem, Sema};
use crate::types::compatible;
use carrot_diag::{Code, Diagnostics, SourceMap};
use carrot_syntax::ast;
use carrot_tir::{self as tir, LocalKind, Signature, Ty};

/// Validates the default-argument declarations of one function (`spec/arguments.md`, AG1-AG3) and attaches a
/// synthetic `ConstId` to each valid parameter default so call sites reference it as a compile-time constant.
/// Invalid defaults still receive an error-typed placeholder so calls do not report a misleading E0004 ("has no
/// default") on top of the declaration error.
pub(crate) fn check_default_signatures<'t, F>(
    globals: &Globals,
    item: &FnItem<'t>,
    sig: &mut Signature,
    mut alloc_const: F,
    diags: &mut Diagnostics,
) where
    F: FnMut(usize, &str, &'t ast::Expr) -> tir::ConstId,
{
    let f = item.decl;
    // A default may not precede a required parameter: a positional call could not tell which one an argument
    // fills, so the parameters with defaults must come last.
    let mut first_default: Option<&ast::Param> = None;
    for p in &f.params {
        let ast::ParamKind::Named { name, .. } = &p.kind else { continue };
        match (&p.default, first_default) {
            (None, Some(defaulted)) => {
                let note = defaulted.default.as_ref().map(|d| d.span).unwrap_or(defaulted.span);
                diags
                    .error(
                        Code::INVALID_DEFAULT,
                        name.span,
                        format!(
                            "parameter `{}` has no default but follows one; the parameters with defaults must come last (spec/arguments.md, AG1)",
                            name.name
                        ),
                    )
                    .label(name.span, "required parameter after a parameter with a default")
                    .label(note, "first parameter with a default here");
            }
            (Some(_), None) => first_default = Some(p),
            _ => {}
        }
    }
    let named_ast = f.params.iter().filter(|p| matches!(p.kind, ast::ParamKind::Named { .. }));
    let named_sig = sig.params.iter_mut().enumerate().filter(|(_, p)| p.name.is_some());
    for (p, (param_idx, ps)) in named_ast.zip(named_sig) {
        let Some(default) = &p.default else { continue };
        let placeholder = tir::Expr { kind: tir::ExprKind::Unit, ty: Ty::Error, span: default.span };
        if ps.ty == Ty::Error {
            ps.default = Some(placeholder);
            continue;
        }
        if ps.mut_param {
            let d = diags.error(
                Code::INVALID_DEFAULT,
                default.span,
                "a `mut` parameter cannot have a default value: the callee writes to the caller's place, and a default has no place (spec/arguments.md, AG1)",
            );
            d.label(p.span, "declared `mut` here");
            ps.default = Some(placeholder);
            continue;
        }
        if globals.ty_has_param(&ps.ty) {
            let d = diags.error(
                Code::INVALID_DEFAULT,
                default.span,
                "a default value cannot depend on a type parameter; give the parameter a concrete type (spec/arguments.md, AG2)",
            );
            d.label(p.span, "parameter type uses a type parameter");
            ps.default = Some(placeholder);
            continue;
        }
        if !globals.materializable(&ps.ty) {
            let d = diags.error(
                Code::NOT_MATERIALIZABLE,
                default.span,
                format!(
                    "a default argument of type `{}` cannot be evaluated at compile time: its value is computed by \
                     the compiler and copied into every call, so it must be a scalar, `str`, `String`, or a struct, \
                     enum, tuple, array, `Option`, or `Result` of those (spec/arguments.md, AG2; spec/const-eval.md, CE3)",
                    ps.ty
                ),
            );
            d.label(default.span, "not a materializable compile-time type");
            ps.default = Some(placeholder);
            continue;
        }
        if item.symbolic {
            ps.default = Some(placeholder);
            continue;
        }
        let param_name = ps.name.as_deref().unwrap_or("");
        let cid = alloc_const(param_idx, param_name, default);
        ps.default = Some(tir::Expr { kind: tir::ExprKind::Const(cid), ty: ps.ty.clone(), span: default.span });
    }
}

/// Checks one default-argument expression as a compile-time constant in the function's declaration context, with
/// no parameters, `self`, or locals in scope (`spec/arguments.md`, AG2; `spec/const-eval.md`, CE2).
#[allow(clippy::too_many_arguments)]
pub(crate) fn check_default_const(
    globals: &Globals,
    item: &FnItem,
    param_name: &str,
    default: &ast::Expr,
    want: &Ty,
    closures: std::rc::Rc<std::cell::RefCell<Vec<tir::Closure>>>,
    sources: &SourceMap,
    diags: &mut Diagnostics,
) -> tir::Const {
    let mut cx = FnCx::new(
        globals,
        diags,
        Ty::Unit,
        item.self_ty.clone(),
        item.module,
        false,
        item.symbolic,
        closures,
        sources,
        item.name.clone(),
    );
    // Evaluated at compile time, so it may not name a static (`spec/globals.md`, GL1).
    cx.const_init = true;
    cx.subst = item.subst.clone();
    cx.bounds = item.bounds.clone();
    let value = cx.expr(default, Some(want));
    let value = cx.expect_ty(value, want);
    let locals = std::mem::take(&mut cx.locals);
    tir::Const {
        name: format!("default `{param_name}` of `{}`", item.name),
        kind: tir::ConstKind::Const,
        span: default.span,
        value,
        locals,
    }
}

/// Checks the initializer of a constant against its declared type. Any expression of a materializable type is
/// allowed: the interpreter evaluates it after the memory checks (`spec/const-eval.md`, CE2). The closures it
/// creates go to the program's list, because the engine may call them.
pub(crate) fn check_const(
    globals: &Globals,
    decl: &ast::ConstDecl,
    module: usize,
    ty: &Ty,
    closures: std::rc::Rc<std::cell::RefCell<Vec<tir::Closure>>>,
    sources: &SourceMap,
    diags: &mut Diagnostics,
) -> tir::Const {
    let mut cx =
        FnCx::new(globals, diags, Ty::Unit, None, module, false, false, closures, sources, decl.name.name.clone());
    // The initializer is evaluated at compile time, so it may not name a static (`spec/globals.md`, GL1).
    cx.const_init = true;
    let value = cx.expr(&decl.value, Some(ty));
    let value = cx.expect_ty(value, ty);
    if !globals.materializable(ty) {
        cx.diags.error(
            Code::NOT_MATERIALIZABLE,
            decl.ty.span,
            format!(
                "a `const` of type `{ty}` cannot be evaluated at compile time: its value is computed by the \
                 compiler and copied into every use, so it must be a scalar, `str`, `String`, or a struct, enum, \
                 tuple, array, `Option`, or `Result` of those (spec/const-eval.md, CE3)"
            ),
        );
    } else if decl.kind != ast::ConstKind::Const {
        // A static is never dropped, so it must be plain data (GL2). Every plain, materializable type is `Sync`, so a
        // static needs no `Sync` check of its own (GL3).
        if !globals.plain(ty) {
            cx.diags.error(
                Code::STATIC_NOT_PLAIN,
                decl.ty.span,
                format!(
                    "a static cannot have type `{ty}`: it is never dropped, so its type must own no memory and have \
                     no destructor (a scalar, `str`, or a struct, enum, tuple, array, `Option`, or `Result` of those) \
                     (spec/globals.md, GL2)"
                ),
            );
        }
    }
    let kind = match decl.kind {
        ast::ConstKind::Const => tir::ConstKind::Const,
        ast::ConstKind::Static => tir::ConstKind::Static,
        ast::ConstKind::StaticMut => tir::ConstKind::StaticMut,
    };
    let locals = std::mem::take(&mut cx.locals);
    tir::Const { name: globals.qualified(module, &decl.name.name), kind, span: decl.name.span, value, locals }
}

/// A function without code. A symbolic function is checked against its bounds and then replaced by one of these:
/// only its diagnostics matter.
fn stub(item: &FnItem) -> tir::Function {
    tir::Function {
        name: item.name.clone(),
        span: item.decl.span,
        params: Vec::new(),
        ret: Ty::Unit,
        ret_origins: Vec::new(),
        symbolic: true,
        exported: item.is_exported,
        internal: false,
        body_checked: true,
        memory_checked: false,
        no_const_conds: false,
        code: tir::Code::new(Vec::new(), tir::Block { stmts: Vec::new(), tail: None, close: item.decl.span }).into(),
        memory: Default::default(),
    }
}

/// Checks the body of one function against its signature.
pub(crate) fn check_function(
    sema: &Sema,
    index: usize,
    closures: std::rc::Rc<std::cell::RefCell<Vec<tir::Closure>>>,
    diags: &mut Diagnostics,
) -> tir::Function {
    check_function_with(sema, index, closures, diags, false).0
}

/// The types a function with `impl Interface` as its return type returns: its tail and every `return`, with the
/// declared result not checked (`crate::opaque`). Empty when the function has no body to check.
pub(crate) fn infer_return(sema: &Sema, index: usize, diags: &mut Diagnostics) -> Vec<Ty> {
    let closures = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    check_function_with(sema, index, closures, diags, true).1
}

/// Checks one function body. With `infer`, the result is not declared, and the second value is the types the body
/// returns (the tail and each `return`, without `!`).
fn check_function_with(
    sema: &Sema,
    index: usize,
    closures: std::rc::Rc<std::cell::RefCell<Vec<tir::Closure>>>,
    diags: &mut Diagnostics,
    infer: bool,
) -> (tir::Function, Vec<Ty>) {
    let globals = &sema.globals;
    let item = &sema.fn_items[index];
    let sig = &globals.sigs[index];
    if !item.check_body || !item.decl.has_body {
        return (stub(item), Vec::new());
    }
    let f = item.decl;
    // A function generated by `derives (Debug)` has one span for every token. What is wrong with it is reported
    // at the offending field by the derive check (E0130), so its own diagnostics would only repeat that. Only the
    // derived `debug` is suppressed: the generated `Display` of an `error enum` needs its own message-template
    // diagnostics (E0193), and so does a generated `from`.
    let derived = f.name.span == f.body.span && f.name.name == "debug";
    let before = diags.len();
    let ret = if infer { Ty::Error } else { sig.ret.clone() };
    let mut cx = FnCx::new(
        globals,
        diags,
        ret.clone(),
        item.self_ty.clone(),
        item.module,
        item.is_unsafe,
        item.symbolic,
        closures,
        sema.sources,
        f.name.name.clone(),
    );
    if sema.mode == crate::EntryMode::Lint && !sema.test_functions.contains(&index) {
        let entry = &globals.modules[sema.entry];
        cx.assertions = if !sema.test_functions.is_empty()
            && globals.modules[item.module].package == entry.package
            && !entry.values.contains_key("main")
        {
            AssertionScope::Helper(None)
        } else {
            AssertionScope::Build
        };
    }
    cx.ret_span = f.ret.as_ref().map(|r| r.span);
    cx.origin = globals.instance_origins.get(&item.name).copied();
    cx.infer_returns = infer;
    cx.generated = f.is_generated();
    cx.subst = item.subst.clone();
    cx.bounds = item.bounds.clone();
    let params = cx.declare_params(f, sig);
    let (mut body, mut body_ty) = cx.block(&f.body, Some(&ret));
    let generic_instance = !cx.symbolic && !cx.subst.is_empty();
    if !cx.infer_returns && !generic_instance {
        cx.check_discarded_assert_results(&body);
    }
    // A `String` tail where the return type is `str` is borrowed, as `return` borrows it.
    if body_ty == Ty::String
        && ret == Ty::Str
        && let Some(tail) = body.tail.take()
    {
        body.tail = Some(Box::new(cx.coerce_arg(*tail, &ret)));
        body_ty = Ty::Str;
    }
    // An `impl Interface` return whose type is not known has its error reported where it is found.
    let unresolved = globals.opaque_unresolved(&ret) || globals.opaque_unresolved(&body_ty);
    if !compatible(&body_ty, &ret) && !unresolved {
        let span = match f.body.stmts.last() {
            Some(ast::Stmt::Expr(e)) => e.span,
            Some(ast::Stmt::Let { span, .. }) => *span,
            None => f.body.span,
        };
        // The same closure-aware codes as an annotated position: returning a borrowing closure is E0171, not a
        // bare type mismatch.
        let origin_msg = if f.is_const {
            format!("expected `{ret}` because of the constant's type")
        } else {
            format!("expected `{ret}` because of return type")
        };
        let origin = cx.ret_span.map(|s| (s, origin_msg.as_str()));
        if let Some(tail) = body.tail.as_deref()
            && tail.span == span
            && tail.ty == body_ty
        {
            cx.report_expr_mismatch_with(tail, &ret, origin);
        } else {
            cx.report_mismatch_with(span, &ret, &body_ty, origin);
        }
    }
    let mut candidates = std::mem::take(&mut cx.returned);
    if body_ty != Ty::Never {
        candidates.push(body_ty);
    }
    let locals = std::mem::take(&mut cx.locals);
    let origin = cx.origin;
    drop(cx);
    if derived {
        diags.truncate(before);
    }
    if let Some(call) = origin
        && crate::types::move_to_calls(diags, before, call)
    {
        // The errors are now at a call in another body, which can change without this one.
        globals.impure.set(true);
    }
    if item.symbolic {
        return (stub(item), candidates);
    }
    let function = tir::Function {
        name: item.name.clone(),
        span: f.span,
        params,
        ret,
        ret_origins: Vec::new(),
        symbolic: false,
        exported: item.is_exported,
        internal: item.decl.is_priv && globals.std_modules.contains(&item.module),
        body_checked: true,
        memory_checked: false,
        no_const_conds: false,
        code: tir::Code::new(locals, body).into(),
        memory: Default::default(),
    };
    (function, candidates)
}

impl FnCx<'_> {
    /// Declares the parameters of `f` as locals, with the conventions its signature gave them.
    fn declare_params(&mut self, f: &ast::FnDecl, sig: &Signature) -> Vec<tir::LocalId> {
        let mut params = Vec::new();
        let mut sig_params = sig.params.iter();
        for p in &f.params {
            let (name, mutable, name_span) = match &p.kind {
                ast::ParamKind::Named { name, .. } => {
                    (name.name.as_str(), p.convention == ast::Convention::Mut, name.span)
                }
                ast::ParamKind::SelfParam if sig.has_self && params.is_empty() => {
                    // `&mut self` before edition 2027 is reported, and read as `mut self` so the body is still checked.
                    let exclusive = p.convention == ast::Convention::Mut
                        || (p.convention == ast::Convention::RefMut && self.edition() < crate::Edition::E2027);
                    ("self", exclusive, p.span)
                }
                ast::ParamKind::SelfParam => continue,
            };
            let Some(ps) = sig_params.next() else { break };
            // An edition 2027 `&T` or `&mut T` parameter is a reference in the body: the caller passes the address of
            // its place, as for any `by_ref` parameter, and the local holds it (BP14). A by-value parameter that is
            // read-only because its type is `Copy` is still owned: a view of it cannot be returned (BP7).
            let (ty, ref_param) = match ps.written {
                tir::ParamSurface::Ref => (Ty::Ref { mutable: false, inner: Box::new(ps.ty.clone()) }, true),
                tir::ParamSurface::RefMut => (Ty::Ref { mutable: true, inner: Box::new(ps.ty.clone()) }, true),
                _ => (ps.ty.clone(), false),
            };
            let owned = ps.own || ps.written == tir::ParamSurface::Value;
            let kind = if owned { LocalKind::OwnParam } else { LocalKind::BorrowedParam };
            let id = self.declare(name, ty, mutable, kind, name_span);
            self.locals[id.0].by_ref = ps.by_ref && !ref_param;
            self.locals[id.0].ref_param = ref_param;
            self.param_locals.push(id);
            if ps.written == tir::ParamSurface::Legacy {
                self.legacy_forms.push((id, ps.call_form));
            }
            if name == "self" {
                self.self_local = Some(id);
            }
            params.push(id);
        }
        if sig.track_caller {
            let id = self.declare("__carrot_caller_loc", Ty::Str, false, LocalKind::BorrowedParam, f.name.span);
            self.locals[id.0].by_ref = false;
            self.caller_loc = Some(id);
            params.push(id);
        }
        params
    }
}
