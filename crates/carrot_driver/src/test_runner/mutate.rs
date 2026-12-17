//! Mutation testing (`carrot test --mutate`, issue #1226).
//!
//! Discovers type-safe mutation sites on the checked TIR of user functions (excluding `#[no_mutate]`, std, and
//! test functions), applies one mutation at a time, emits a temporary test binary, and runs the test suite against
//! it with a scaled timeout. A mutant that no test catches survives.

use crate::{Args, CompileOptions, EntryMode, SourceOverrides, TempDir, TestFormat, emit_program, front_end};
use carrot_diag::{SourceMap, Span, json_escape};
use carrot_tir as tir;
use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
enum MutationKind {
    BinOp { from: tir::BinOp, to: tir::BinOp },
    BoolLit { from: bool, to: bool },
    OptionSomeToNone,
    RemoveStmt,
    IntBoundary { from: i128, to: i128 },
}

/// Saved original state for reversible structural mutations (Option.Some payload or removed statement).
enum SavedMutation {
    None,
    VariantFields(Vec<(usize, tir::Expr)>),
    ExprKind(tir::ExprKind),
}

#[derive(Clone, Debug)]
struct Mutant {
    func_idx: usize,
    site_ordinal: usize,
    span: Span,
    kind: MutationKind,
    desc_from: String,
    desc_to: String,
}

#[derive(Clone, Debug)]
struct MutantResult {
    location: String,
    desc_from: String,
    desc_to: String,
    killed: bool,
    timed_out: bool,
}

fn is_option_enum_name(name: &str) -> bool {
    name == "Option" || name.starts_with("Option<") || name.ends_with(".Option") || name.contains(".Option<")
}

fn binop_symbol(op: tir::BinOp) -> &'static str {
    match op {
        tir::BinOp::Add => "+",
        tir::BinOp::Sub => "-",
        tir::BinOp::Mul => "*",
        tir::BinOp::Div => "/",
        tir::BinOp::Lt => "<",
        tir::BinOp::Le => "<=",
        tir::BinOp::Gt => ">",
        tir::BinOp::Ge => ">=",
        tir::BinOp::Eq => "==",
        tir::BinOp::Ne => "!=",
        tir::BinOp::And => "&&",
        tir::BinOp::Or => "||",
        _ => "?",
    }
}

fn binop_swap(op: tir::BinOp) -> Option<tir::BinOp> {
    match op {
        tir::BinOp::Lt => Some(tir::BinOp::Le),
        tir::BinOp::Le => Some(tir::BinOp::Lt),
        tir::BinOp::Gt => Some(tir::BinOp::Ge),
        tir::BinOp::Ge => Some(tir::BinOp::Gt),
        tir::BinOp::Eq => Some(tir::BinOp::Ne),
        tir::BinOp::Ne => Some(tir::BinOp::Eq),
        tir::BinOp::Add => Some(tir::BinOp::Sub),
        tir::BinOp::Sub => Some(tir::BinOp::Add),
        tir::BinOp::Mul => Some(tir::BinOp::Div),
        tir::BinOp::Div => Some(tir::BinOp::Mul),
        tir::BinOp::And => Some(tir::BinOp::Or),
        tir::BinOp::Or => Some(tir::BinOp::And),
        _ => None,
    }
}

fn collect_mutants_in_expr(
    program: &tir::Program,
    func_idx: usize,
    expr: &tir::Expr,
    in_loop_cond: bool,
    ordinal: &mut usize,
    out: &mut Vec<Mutant>,
) {
    match &expr.kind {
        tir::ExprKind::Binary(op, l, r) => {
            if let Some(swapped) = binop_swap(*op) {
                let ord = *ordinal;
                *ordinal += 1;
                out.push(Mutant {
                    func_idx,
                    site_ordinal: ord,
                    span: expr.span,
                    kind: MutationKind::BinOp { from: *op, to: swapped },
                    desc_from: binop_symbol(*op).to_string(),
                    desc_to: binop_symbol(swapped).to_string(),
                });
            }
            collect_mutants_in_expr(program, func_idx, l, in_loop_cond, ordinal, out);
            collect_mutants_in_expr(program, func_idx, r, in_loop_cond, ordinal, out);
        }
        tir::ExprKind::Bool(b) => {
            let ord = *ordinal;
            *ordinal += 1;
            out.push(Mutant {
                func_idx,
                site_ordinal: ord,
                span: expr.span,
                kind: MutationKind::BoolLit { from: *b, to: !*b },
                desc_from: b.to_string(),
                desc_to: (!*b).to_string(),
            });
        }
        tir::ExprKind::Int(v) if in_loop_cond => {
            let to = if *v == 0 {
                1
            } else if *v == 1 {
                0
            } else {
                *v - 1
            };
            let ord = *ordinal;
            *ordinal += 1;
            out.push(Mutant {
                func_idx,
                site_ordinal: ord,
                span: expr.span,
                kind: MutationKind::IntBoundary { from: *v, to },
                desc_from: v.to_string(),
                desc_to: to.to_string(),
            });
        }
        tir::ExprKind::Variant(variant, fields) => {
            if *variant == 1
                && let tir::Ty::Enum(adt) = &expr.ty
                && program.enums.get(adt.id).is_some_and(|e| is_option_enum_name(&e.name))
            {
                let ord = *ordinal;
                *ordinal += 1;
                out.push(Mutant {
                    func_idx,
                    site_ordinal: ord,
                    span: expr.span,
                    kind: MutationKind::OptionSomeToNone,
                    desc_from: "Option.Some(...)".to_string(),
                    desc_to: "Option.None".to_string(),
                });
            }
            for (_, f) in fields {
                collect_mutants_in_expr(program, func_idx, f, false, ordinal, out);
            }
        }
        tir::ExprKind::Unary(_, inner)
        | tir::ExprKind::Cast(inner)
        | tir::ExprKind::Field(inner, _)
        | tir::ExprKind::Return(Some(inner))
        | tir::ExprKind::Break { value: Some(inner), .. }
        | tir::ExprKind::BoxAny { value: inner, .. }
        | tir::ExprKind::AnyView { place: inner, .. } => {
            collect_mutants_in_expr(program, func_idx, inner, in_loop_cond, ordinal, out);
        }
        tir::ExprKind::If(c, t, e) => {
            collect_mutants_in_expr(program, func_idx, c, false, ordinal, out);
            collect_mutants_in_block(program, func_idx, t, ordinal, out);
            if let Some(eb) = e {
                collect_mutants_in_expr(program, func_idx, eb, false, ordinal, out);
            }
        }
        tir::ExprKind::While(cond, body) => {
            collect_mutants_in_expr(program, func_idx, cond, true, ordinal, out);
            collect_mutants_in_block(program, func_idx, body, ordinal, out);
        }
        tir::ExprKind::Loop(body) | tir::ExprKind::Block(body) => {
            collect_mutants_in_block(program, func_idx, body, ordinal, out);
        }
        tir::ExprKind::Call(_, args, _) | tir::ExprKind::Builtin(_, args) | tir::ExprKind::Method(_, args) => {
            for a in args {
                collect_mutants_in_expr(program, func_idx, a, false, ordinal, out);
            }
        }
        tir::ExprKind::Assign(l, r) => {
            collect_mutants_in_expr(program, func_idx, l, false, ordinal, out);
            collect_mutants_in_expr(program, func_idx, r, false, ordinal, out);
        }
        // `place op= value` on a user type: the call's first argument is the place again, and only `place` runs.
        tir::ExprKind::OpAssign(_, place, call) => {
            collect_mutants_in_expr(program, func_idx, place, false, ordinal, out);
            if let tir::ExprKind::Call(_, args, _) = &call.kind {
                for a in args.iter().skip(1) {
                    collect_mutants_in_expr(program, func_idx, a, false, ordinal, out);
                }
            }
        }
        tir::ExprKind::Match(scrut, arms) => {
            collect_mutants_in_expr(program, func_idx, scrut, false, ordinal, out);
            for arm in arms {
                if let Some(g) = &arm.guard {
                    collect_mutants_in_expr(program, func_idx, g, false, ordinal, out);
                }
                collect_mutants_in_expr(program, func_idx, &arm.body, false, ordinal, out);
            }
        }
        _ => {}
    }
}

fn collect_mutants_in_block(
    program: &tir::Program,
    func_idx: usize,
    block: &tir::Block,
    ordinal: &mut usize,
    out: &mut Vec<Mutant>,
) {
    for stmt in &block.stmts {
        match stmt {
            tir::Stmt::Let(_, init, else_blk) => {
                collect_mutants_in_expr(program, func_idx, init, false, ordinal, out);
                if let Some(eb) = else_blk {
                    collect_mutants_in_block(program, func_idx, eb, ordinal, out);
                }
            }
            tir::Stmt::Expr(e) => {
                if e.ty == tir::Ty::Unit
                    && matches!(
                        e.kind,
                        tir::ExprKind::Call(..)
                            | tir::ExprKind::Method(..)
                            | tir::ExprKind::Assign(..)
                            | tir::ExprKind::OpAssign(..)
                    )
                {
                    let ord = *ordinal;
                    *ordinal += 1;
                    out.push(Mutant {
                        func_idx,
                        site_ordinal: ord,
                        span: e.span,
                        kind: MutationKind::RemoveStmt,
                        desc_from: "<statement>".to_string(),
                        desc_to: "()".to_string(),
                    });
                }
                collect_mutants_in_expr(program, func_idx, e, false, ordinal, out);
            }
        }
    }
    if let Some(tail) = &block.tail {
        collect_mutants_in_expr(program, func_idx, tail, false, ordinal, out);
    }
}

#[allow(clippy::too_many_arguments)]
fn mutate_expr(
    option_ids: &HashSet<usize>,
    expr: &mut tir::Expr,
    in_loop_cond: bool,
    target: usize,
    ordinal: &mut usize,
    apply: bool,
    kind: &MutationKind,
    saved: &mut SavedMutation,
) -> bool {
    match &mut expr.kind {
        tir::ExprKind::Binary(op, l, r) => {
            if binop_swap(*op).is_some() {
                let ord = *ordinal;
                *ordinal += 1;
                if ord == target {
                    if let MutationKind::BinOp { from, to } = kind {
                        *op = if apply { *to } else { *from };
                    }
                    return true;
                }
            }
            mutate_expr(option_ids, l, in_loop_cond, target, ordinal, apply, kind, saved)
                || mutate_expr(option_ids, r, in_loop_cond, target, ordinal, apply, kind, saved)
        }
        tir::ExprKind::Bool(b) => {
            let ord = *ordinal;
            *ordinal += 1;
            if ord == target {
                if let MutationKind::BoolLit { from, to } = kind {
                    *b = if apply { *to } else { *from };
                }
                return true;
            }
            false
        }
        tir::ExprKind::Int(v) if in_loop_cond => {
            let ord = *ordinal;
            *ordinal += 1;
            if ord == target {
                if let MutationKind::IntBoundary { from, to } = kind {
                    *v = if apply { *to } else { *from };
                }
                return true;
            }
            false
        }
        tir::ExprKind::Variant(variant, fields) => {
            let is_option = matches!(&expr.ty, tir::Ty::Enum(adt) if option_ids.contains(&adt.id));
            let is_option_some = *variant == 1 && is_option;
            let is_restoring_option =
                !apply && *variant == 0 && matches!(kind, MutationKind::OptionSomeToNone) && is_option;
            if is_option_some || is_restoring_option {
                let ord = *ordinal;
                *ordinal += 1;
                if ord == target {
                    if apply {
                        *variant = 0;
                        *saved = SavedMutation::VariantFields(std::mem::take(fields));
                    } else if let SavedMutation::VariantFields(orig) = std::mem::replace(saved, SavedMutation::None) {
                        *variant = 1;
                        *fields = orig;
                    }
                    return true;
                }
            }
            fields.iter_mut().any(|(_, f)| mutate_expr(option_ids, f, false, target, ordinal, apply, kind, saved))
        }
        tir::ExprKind::Unary(_, inner)
        | tir::ExprKind::Cast(inner)
        | tir::ExprKind::Field(inner, _)
        | tir::ExprKind::Return(Some(inner))
        | tir::ExprKind::Break { value: Some(inner), .. }
        | tir::ExprKind::BoxAny { value: inner, .. }
        | tir::ExprKind::AnyView { place: inner, .. } => {
            mutate_expr(option_ids, inner, in_loop_cond, target, ordinal, apply, kind, saved)
        }
        tir::ExprKind::If(c, t, e) => {
            mutate_expr(option_ids, c, false, target, ordinal, apply, kind, saved)
                || mutate_block(option_ids, t, target, ordinal, apply, kind, saved)
                || e.as_mut().is_some_and(|eb| mutate_expr(option_ids, eb, false, target, ordinal, apply, kind, saved))
        }
        tir::ExprKind::While(cond, body) => {
            mutate_expr(option_ids, cond, true, target, ordinal, apply, kind, saved)
                || mutate_block(option_ids, body, target, ordinal, apply, kind, saved)
        }
        tir::ExprKind::Loop(body) | tir::ExprKind::Block(body) => {
            mutate_block(option_ids, body, target, ordinal, apply, kind, saved)
        }
        tir::ExprKind::Call(_, args, _) | tir::ExprKind::Builtin(_, args) | tir::ExprKind::Method(_, args) => {
            args.iter_mut().any(|a| mutate_expr(option_ids, a, false, target, ordinal, apply, kind, saved))
        }
        tir::ExprKind::Assign(l, r) => {
            mutate_expr(option_ids, l, false, target, ordinal, apply, kind, saved)
                || mutate_expr(option_ids, r, false, target, ordinal, apply, kind, saved)
        }
        tir::ExprKind::OpAssign(_, place, call) => {
            mutate_expr(option_ids, place, false, target, ordinal, apply, kind, saved)
                || match &mut call.kind {
                    tir::ExprKind::Call(_, args, _) => args
                        .iter_mut()
                        .skip(1)
                        .any(|a| mutate_expr(option_ids, a, false, target, ordinal, apply, kind, saved)),
                    _ => false,
                }
        }
        tir::ExprKind::Match(scrut, arms) => {
            mutate_expr(option_ids, scrut, false, target, ordinal, apply, kind, saved)
                || arms.iter_mut().any(|arm| {
                    arm.guard
                        .as_mut()
                        .is_some_and(|g| mutate_expr(option_ids, g, false, target, ordinal, apply, kind, saved))
                        || mutate_expr(option_ids, &mut arm.body, false, target, ordinal, apply, kind, saved)
                })
        }
        _ => false,
    }
}

fn mutate_block(
    option_ids: &HashSet<usize>,
    block: &mut tir::Block,
    target: usize,
    ordinal: &mut usize,
    apply: bool,
    kind: &MutationKind,
    saved: &mut SavedMutation,
) -> bool {
    for stmt in &mut block.stmts {
        let hit = match stmt {
            tir::Stmt::Let(_, init, else_blk) => {
                mutate_expr(option_ids, init, false, target, ordinal, apply, kind, saved)
                    || else_blk
                        .as_mut()
                        .is_some_and(|eb| mutate_block(option_ids, eb, target, ordinal, apply, kind, saved))
            }
            tir::Stmt::Expr(e) => {
                let removable = e.ty == tir::Ty::Unit
                    && (matches!(
                        e.kind,
                        tir::ExprKind::Call(..)
                            | tir::ExprKind::Method(..)
                            | tir::ExprKind::Assign(..)
                            | tir::ExprKind::OpAssign(..)
                    ) || (!apply
                        && matches!(kind, MutationKind::RemoveStmt)
                        && matches!(e.kind, tir::ExprKind::Unit)));
                if removable {
                    let ord = *ordinal;
                    *ordinal += 1;
                    if ord == target {
                        if apply {
                            *saved = SavedMutation::ExprKind(std::mem::replace(&mut e.kind, tir::ExprKind::Unit));
                        } else if let SavedMutation::ExprKind(orig) = std::mem::replace(saved, SavedMutation::None) {
                            e.kind = orig;
                        }
                        return true;
                    }
                }
                mutate_expr(option_ids, e, false, target, ordinal, apply, kind, saved)
            }
        };
        if hit {
            return true;
        }
    }
    block.tail.as_mut().is_some_and(|t| mutate_expr(option_ids, t, false, target, ordinal, apply, kind, saved))
}

fn format_span(sources: &SourceMap, span: Span) -> String {
    let file = sources.get(span.file);
    let (line, col) = file.line_col(span.lo);
    format!("{}:{line}:{col}", file.path)
}

/// Runs all tests in `exe` (indices `0..test_count`) with `timeout` per test.
/// Returns `(all_passed, any_timed_out)`.
fn run_test_binary(exe: &Path, test_count: usize, timeout: Duration) -> (bool, bool) {
    for idx in 0..test_count {
        let Ok(mut child) = Command::new(exe)
            .arg(idx.to_string())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return (false, false);
        };
        let start = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(status)) => {
                    if !status.success() {
                        return (false, false);
                    }
                    break;
                }
                Ok(None) => {
                    if start.elapsed() >= timeout {
                        let _ = child.kill();
                        let _ = child.wait();
                        return (false, true);
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
                Err(_) => return (false, false),
            }
        }
    }
    (true, false)
}

pub(crate) fn run(args: &Args) -> ExitCode {
    let options = CompileOptions {
        profile: args.profile.clone(),
        debug: args.debug,
        profile_alloc: false,
        profile_cpu: false,
        strip: args.strip,
        lto: args.lto,
        pgo_generate: args.pgo_generate,
        pgo_use: args.pgo_use.as_deref(),
        emit_ir: args.emit_ir.as_deref(),
        emit: None,
        check_only: false,
        incremental: false,
        link_libs: &args.link_libs,
        mode: EntryMode::Test,
        diagnostics: &args.diagnostics,
        const_steps: args.const_steps,
        emit_deps: None,
        report_clean: false,
        run_build_scripts: true,
        locked: args.locked,
        features: args.features.clone(),
        offline: args.offline,
        jobs: crate::jobs_or_default(args.jobs),
        sanitize: args.sanitize,
        fuzz_target: None,
        verbose: false,
    };
    let fe = match front_end(&args.target, &options, &SourceOverrides::default()) {
        Ok(fe) => fe,
        Err(code) => return code,
    };
    let mut program = fe.program.expect("test mode produces a program");
    let sources = fe.sources;
    // Every binary links what the package and its dependencies link (`spec/packages.md`, PKG34).
    let libs = fe.rust_libs;
    let test_count = program.tests.len();
    if test_count == 0 {
        eprintln!("note: no tests found to run against mutants");
        return ExitCode::SUCCESS;
    }

    let tmp = match TempDir::new() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("error: cannot create temporary directory: {e}");
            return ExitCode::from(2);
        }
    };
    // Emit baseline binary and verify tests pass before mutating.
    let baseline_exe = tmp.path.join("baseline").with_extension(std::env::consts::EXE_EXTENSION);
    if let Err(code) = emit_program(&program, &sources, "mutate_baseline", &baseline_exe, &options, &libs, &fe.loaded) {
        return code;
    }
    let baseline_start = Instant::now();
    let (ok, _) = run_test_binary(&baseline_exe, test_count, Duration::from_secs(30));
    if !ok {
        eprintln!("error: baseline tests failed before mutation testing");
        return ExitCode::from(1);
    }
    let baseline_ms = baseline_start.elapsed().as_millis().max(200) as u64;
    let mutant_timeout = Duration::from_millis(args.mutate_timeout_ms.unwrap_or((baseline_ms * 5).max(1000)));

    // Collect mutants in non-internal, non-test, non-`#[no_mutate]` user functions.
    let no_mutate: HashSet<usize> = program.no_mutate_funcs.iter().map(|id| id.0).collect();
    let test_funcs: HashSet<usize> = program.tests.iter().flat_map(|t| [t.func.0, t.body.0]).collect();
    let mut mutants = Vec::new();
    for (idx, func) in program.functions.iter().enumerate() {
        if func.internal || no_mutate.contains(&idx) || test_funcs.contains(&idx) {
            continue;
        }
        let file = sources.get(func.span.file);
        if file.path.starts_with("<std>") {
            continue;
        }
        if !args.filters.is_empty() && !args.filters.iter().any(|f| func.name.contains(f) || file.path.contains(f)) {
            continue;
        }
        let mut ord = 0usize;
        collect_mutants_in_block(&program, idx, &func.body, &mut ord, &mut mutants);
    }

    // Optional baseline file of known survivors (`--mutate-baseline`).
    let known_survivors: HashSet<String> = args
        .mutate_baseline
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default();

    // Emit all mutant binaries sequentially (in-place reversible TIR edit), then execute tests in parallel (`-j`).
    let mut built_mutants: Vec<(usize, std::path::PathBuf)> = Vec::with_capacity(mutants.len());
    let option_ids: HashSet<usize> =
        program.enums.iter().enumerate().filter(|(_, e)| is_option_enum_name(&e.name)).map(|(i, _)| i).collect();
    for (mi, m) in mutants.iter().enumerate() {
        let mut ord = 0usize;
        let mut saved = SavedMutation::None;
        mutate_block(
            &option_ids,
            &mut program.functions[m.func_idx].body,
            m.site_ordinal,
            &mut ord,
            true,
            &m.kind,
            &mut saved,
        );
        let exe = tmp.path.join(format!("mutant_{mi}")).with_extension(std::env::consts::EXE_EXTENSION);
        let built =
            emit_program(&program, &sources, &format!("mutant_{mi}"), &exe, &options, &libs, &fe.loaded).is_ok();
        let mut ord_rev = 0usize;
        mutate_block(
            &option_ids,
            &mut program.functions[m.func_idx].body,
            m.site_ordinal,
            &mut ord_rev,
            false,
            &m.kind,
            &mut saved,
        );
        if built {
            built_mutants.push((mi, exe));
        }
    }

    let workers = match crate::jobs_or_default(args.jobs) {
        0 => std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        n => n,
    }
    .min(built_mutants.len().max(1));
    let next_idx = std::sync::atomic::AtomicUsize::new(0);
    let slots: Vec<std::sync::Mutex<Option<MutantResult>>> =
        (0..built_mutants.len()).map(|_| std::sync::Mutex::new(None)).collect();
    std::thread::scope(|s| {
        for _ in 0..workers {
            s.spawn(|| {
                loop {
                    let pos = next_idx.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if pos >= built_mutants.len() {
                        break;
                    }
                    let (mi, ref exe) = built_mutants[pos];
                    let m = &mutants[mi];
                    let (all_passed, timed_out) = run_test_binary(exe, test_count, mutant_timeout);
                    let _ = std::fs::remove_file(exe);
                    *slots[pos].lock().unwrap() = Some(MutantResult {
                        location: format_span(&sources, m.span),
                        desc_from: m.desc_from.clone(),
                        desc_to: m.desc_to.clone(),
                        killed: !all_passed,
                        timed_out,
                    });
                }
            });
        }
    });
    let results: Vec<MutantResult> = slots.into_iter().filter_map(|m| m.into_inner().ok().flatten()).collect();

    let total = results.len();
    let killed = results.iter().filter(|r| r.killed).count();
    let mut new_survivors = 0usize;
    if args.format == TestFormat::Json {
        for r in &results {
            println!(
                "{{\"location\":\"{}\",\"from\":\"{}\",\"to\":\"{}\",\"killed\":{},\"timed_out\":{}}}",
                json_escape(&r.location),
                json_escape(&r.desc_from),
                json_escape(&r.desc_to),
                r.killed,
                r.timed_out
            );
        }
        println!("{{\"event\":\"mutate_finished\",\"killed\":{killed},\"total\":{total}}}");
    } else {
        for r in &results {
            if !r.killed {
                let key = format!("{} `{}` -> `{}`", r.location, r.desc_from, r.desc_to);
                if !known_survivors.contains(&key) {
                    new_survivors += 1;
                }
                println!("survived: {}  `{}` -> `{}`", r.location, r.desc_from, r.desc_to);
            }
        }
        let pct = (killed * 100).checked_div(total).unwrap_or(100);
        println!("mutation score: {killed}/{total} killed ({pct}%)");
    }

    if args.mutate_baseline.is_some() {
        if new_survivors == 0 { ExitCode::SUCCESS } else { ExitCode::from(1) }
    } else if killed == total {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
