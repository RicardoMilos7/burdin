//! Mutation testing (`burdin test --mutate`, issue #1226).
//!
//! Discovers type-safe mutation sites on the checked TIR of user functions (excluding `#[no_mutate]`, std, and
//! test functions), applies one mutation at a time, emits a temporary test binary, and runs the test suite against
//! it with a scaled timeout. A mutant that no test catches survives.

use crate::{Args, CompileOptions, EntryMode, SourceOverrides, TempDir, TestFormat, emit_program, front_end};
use burdin_diag::{SourceMap, Span, json_escape};
use burdin_tir as tir;
use std::collections::HashSet;
use std::path::Path;
use std::process::{Command, ExitCode, Stdio};
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
enum MutationKind {
    BinOp { from: tir::BinOp, to: tir::BinOp },
    BoolLit { from: bool, to: bool },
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

fn collect_mutants_in_expr(func_idx: usize, expr: &tir::Expr, ordinal: &mut usize, out: &mut Vec<Mutant>) {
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
            collect_mutants_in_expr(func_idx, l, ordinal, out);
            collect_mutants_in_expr(func_idx, r, ordinal, out);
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
        tir::ExprKind::Unary(_, inner)
        | tir::ExprKind::Cast(inner)
        | tir::ExprKind::Field(inner, _)
        | tir::ExprKind::Return(Some(inner))
        | tir::ExprKind::Break { value: Some(inner), .. }
        | tir::ExprKind::BoxAny { value: inner, .. } => {
            collect_mutants_in_expr(func_idx, inner, ordinal, out);
        }
        tir::ExprKind::If(c, t, e) => {
            collect_mutants_in_expr(func_idx, c, ordinal, out);
            collect_mutants_in_block(func_idx, t, ordinal, out);
            if let Some(eb) = e {
                collect_mutants_in_expr(func_idx, eb, ordinal, out);
            }
        }
        tir::ExprKind::While(cond, body) => {
            collect_mutants_in_expr(func_idx, cond, ordinal, out);
            collect_mutants_in_block(func_idx, body, ordinal, out);
        }
        tir::ExprKind::Loop(body) | tir::ExprKind::Block(body) => {
            collect_mutants_in_block(func_idx, body, ordinal, out);
        }
        tir::ExprKind::Call(_, args, _) | tir::ExprKind::Builtin(_, args) | tir::ExprKind::Method(_, args) => {
            for a in args {
                collect_mutants_in_expr(func_idx, a, ordinal, out);
            }
        }
        tir::ExprKind::Assign(l, r) => {
            collect_mutants_in_expr(func_idx, l, ordinal, out);
            collect_mutants_in_expr(func_idx, r, ordinal, out);
        }
        tir::ExprKind::Match(scrut, arms) => {
            collect_mutants_in_expr(func_idx, scrut, ordinal, out);
            for arm in arms {
                if let Some(g) = &arm.guard {
                    collect_mutants_in_expr(func_idx, g, ordinal, out);
                }
                collect_mutants_in_expr(func_idx, &arm.body, ordinal, out);
            }
        }
        _ => {}
    }
}

fn collect_mutants_in_block(func_idx: usize, block: &tir::Block, ordinal: &mut usize, out: &mut Vec<Mutant>) {
    for stmt in &block.stmts {
        match stmt {
            tir::Stmt::Let(_, init, else_blk) => {
                collect_mutants_in_expr(func_idx, init, ordinal, out);
                if let Some(eb) = else_blk {
                    collect_mutants_in_block(func_idx, eb, ordinal, out);
                }
            }
            tir::Stmt::Expr(e) => collect_mutants_in_expr(func_idx, e, ordinal, out),
        }
    }
    if let Some(tail) = &block.tail {
        collect_mutants_in_expr(func_idx, tail, ordinal, out);
    }
}

fn mutate_expr(expr: &mut tir::Expr, target: usize, ordinal: &mut usize, apply: bool, kind: &MutationKind) -> bool {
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
            mutate_expr(l, target, ordinal, apply, kind) || mutate_expr(r, target, ordinal, apply, kind)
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
        tir::ExprKind::Unary(_, inner)
        | tir::ExprKind::Cast(inner)
        | tir::ExprKind::Field(inner, _)
        | tir::ExprKind::Return(Some(inner))
        | tir::ExprKind::Break { value: Some(inner), .. }
        | tir::ExprKind::BoxAny { value: inner, .. } => mutate_expr(inner, target, ordinal, apply, kind),
        tir::ExprKind::If(c, t, e) => {
            mutate_expr(c, target, ordinal, apply, kind)
                || mutate_block(t, target, ordinal, apply, kind)
                || e.as_mut().is_some_and(|eb| mutate_expr(eb, target, ordinal, apply, kind))
        }
        tir::ExprKind::While(cond, body) => {
            mutate_expr(cond, target, ordinal, apply, kind) || mutate_block(body, target, ordinal, apply, kind)
        }
        tir::ExprKind::Loop(body) | tir::ExprKind::Block(body) => mutate_block(body, target, ordinal, apply, kind),
        tir::ExprKind::Call(_, args, _) | tir::ExprKind::Builtin(_, args) | tir::ExprKind::Method(_, args) => {
            args.iter_mut().any(|a| mutate_expr(a, target, ordinal, apply, kind))
        }
        tir::ExprKind::Assign(l, r) => {
            mutate_expr(l, target, ordinal, apply, kind) || mutate_expr(r, target, ordinal, apply, kind)
        }
        tir::ExprKind::Match(scrut, arms) => {
            mutate_expr(scrut, target, ordinal, apply, kind)
                || arms.iter_mut().any(|arm| {
                    arm.guard.as_mut().is_some_and(|g| mutate_expr(g, target, ordinal, apply, kind))
                        || mutate_expr(&mut arm.body, target, ordinal, apply, kind)
                })
        }
        _ => false,
    }
}

fn mutate_block(block: &mut tir::Block, target: usize, ordinal: &mut usize, apply: bool, kind: &MutationKind) -> bool {
    for stmt in &mut block.stmts {
        let hit = match stmt {
            tir::Stmt::Let(_, init, else_blk) => {
                mutate_expr(init, target, ordinal, apply, kind)
                    || else_blk.as_mut().is_some_and(|eb| mutate_block(eb, target, ordinal, apply, kind))
            }
            tir::Stmt::Expr(e) => mutate_expr(e, target, ordinal, apply, kind),
        };
        if hit {
            return true;
        }
    }
    block.tail.as_mut().is_some_and(|t| mutate_expr(t, target, ordinal, apply, kind))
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
        strip: args.strip,
        lto: args.lto,
        pgo_generate: args.pgo_generate,
        pgo_use: args.pgo_use.as_deref(),
        emit_ir: args.emit_ir.as_deref(),
        emit: None,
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
    if let Err(code) = emit_program(&program, &sources, "mutate_baseline", &baseline_exe, &options, &[], &[]) {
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
        collect_mutants_in_block(idx, &func.body, &mut ord, &mut mutants);
    }

    // Optional baseline file of known survivors (`--mutate-baseline`).
    let known_survivors: HashSet<String> = args
        .mutate_baseline
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
        .unwrap_or_default();

    let mut results = Vec::with_capacity(mutants.len());
    for (mi, m) in mutants.iter().enumerate() {
        let mut ord = 0usize;
        mutate_block(&mut program.functions[m.func_idx].body, m.site_ordinal, &mut ord, true, &m.kind);
        let exe = tmp.path.join(format!("mutant_{mi}")).with_extension(std::env::consts::EXE_EXTENSION);
        let built = emit_program(&program, &sources, &format!("mutant_{mi}"), &exe, &options, &[], &[]).is_ok();
        let mut ord_rev = 0usize;
        mutate_block(&mut program.functions[m.func_idx].body, m.site_ordinal, &mut ord_rev, false, &m.kind);
        if !built {
            continue;
        }
        let (all_passed, timed_out) = run_test_binary(&exe, test_count, mutant_timeout);
        let _ = std::fs::remove_file(&exe);
        results.push(MutantResult {
            location: format_span(&sources, m.span),
            desc_from: m.desc_from.clone(),
            desc_to: m.desc_to.clone(),
            killed: !all_passed,
            timed_out,
        });
    }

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
