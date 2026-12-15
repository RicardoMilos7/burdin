//! Expansion of parameterized tests (`#[case]`, `#[values]`, `#[cases_from]`), fixtures (`#[fixture]`,
//! `#[use_fixture]`), `TestContext`, lifecycle hooks (`#[before_each]`, `#[after_each]`), file-driven tests
//! (`#[files]`), property tests (`#[property]`), and `#[virtual_time]` wrappers (#1219, #1220, #1223, #1224,
//! #1229, #1231, #1234).

use crate::builtins::builtin;
use crate::globals::Global;
use crate::session::{FnItem, Sema};
use carrot_diag::{Code, Diagnostics, FileId, Span};
use carrot_syntax::ast;
use carrot_tir as tir;
use std::path::{Path, PathBuf};

/// Metadata about a `#[fixture]` function available in the current scope (#1220).
#[derive(Clone, Debug)]
pub(crate) struct FixtureInfo {
    pub(crate) fn_name: String,
    pub(crate) alias: Option<String>,
    /// Return type string as written (e.g. `"TestDb"`), or inner `T` if returning `Result<T, _>`.
    pub(crate) ret_type: String,
    pub(crate) returns_result: bool,
    /// `(param_name, type_text, use_fixture_alias)` for recursive fixture dependencies.
    pub(crate) params: Vec<(String, String, Option<String>)>,
}

/// Lifecycle hooks in scope for a test (#1231).
#[derive(Clone, Debug, Default)]
pub(crate) struct HookScope {
    pub(crate) before_each: Vec<String>,
    pub(crate) after_each: Vec<String>,
    pub(crate) fixtures: Vec<FixtureInfo>,
}

/// Renders an AST `Type` to a normalized string for fixture / parameter matching.
pub(crate) fn type_text(ty: &ast::Type) -> String {
    match &ty.kind {
        ast::TypeKind::Path(segs) => {
            let parts: Vec<String> = segs
                .iter()
                .map(|s| {
                    if s.args.is_empty() {
                        s.name.name.clone()
                    } else {
                        let args: Vec<String> = s.args.iter().map(type_text).collect();
                        format!("{}<{}>", s.name.name, args.join(", "))
                    }
                })
                .collect();
            parts.join(".")
        }
        ast::TypeKind::Slice(inner) => format!("[{}]", type_text(inner)),
        ast::TypeKind::Array(inner, _) => format!("[{}]", type_text(inner)),
        ast::TypeKind::Tuple(ts) => {
            let parts: Vec<String> = ts.iter().map(type_text).collect();
            format!("({})", parts.join(", "))
        }
        ast::TypeKind::Unit => "()".to_string(),
        _ => "_".to_string(),
    }
}

/// The text of a parameter's type for matching a fixture or `TestContext`: a reference parameter (`t: &mut
/// TestContext`, `s: &Seeded`, edition 2027) matches by the type it points to, as the parameter conventions before 2027
/// did; the wrapper passes the value with the call forms before 2027, which reach either signature (BP12).
fn param_type_text(ty: &ast::Type) -> String {
    match &ty.kind {
        ast::TypeKind::Ref { ty: inner, .. } => type_text(inner),
        _ => type_text(ty),
    }
}

/// Collects `#[fixture]`, `#[before_each]`, and `#[after_each]` items from an item list.
pub(crate) fn collect_scope_hooks(items: &[ast::Item], scope: &mut HookScope) {
    for item in items {
        let ast::Item::Fn(f) = item else { continue };
        for ann in &f.annotations {
            match ann.name.name.as_str() {
                "before_each" => scope.before_each.push(f.name.name.clone()),
                "after_each" => scope.after_each.push(f.name.name.clone()),
                "fixture" => {
                    let alias = ann.args.first().and_then(|a| match &a.expr.kind {
                        ast::ExprKind::Str(s) => Some(s.clone()),
                        _ => None,
                    });
                    let (ret_type, returns_result) = match &f.ret {
                        Some(ty) => match &ty.kind {
                            ast::TypeKind::Path(segs)
                                if segs.len() == 1 && segs[0].name.name == "Result" && !segs[0].args.is_empty() =>
                            {
                                (type_text(&segs[0].args[0]), true)
                            }
                            _ => (type_text(ty), false),
                        },
                        None => ("()".to_string(), false),
                    };
                    let params = f
                        .params
                        .iter()
                        .filter_map(|p| {
                            let ast::ParamKind::Named { name, ty } = &p.kind else { return None };
                            let use_alias = p.annotations.iter().find(|a| a.name.name == "use_fixture").and_then(|a| {
                                a.args.first().and_then(|arg| match &arg.expr.kind {
                                    ast::ExprKind::Str(s) => Some(s.clone()),
                                    _ => None,
                                })
                            });
                            Some((name.name.clone(), param_type_text(ty), use_alias))
                        })
                        .collect();
                    scope.fixtures.push(FixtureInfo {
                        fn_name: f.name.name.clone(),
                        alias,
                        ret_type,
                        returns_result,
                        params,
                    });
                }
                _ => {}
            }
        }
    }
}

/// Renders a simple const AST expression back to Carrot source text for case expansion.
fn expr_text(sources: &carrot_diag::SourceMap, expr: &ast::Expr) -> String {
    let file = sources.get(expr.span.file);
    let lo = (expr.span.lo as usize).min(file.text.len());
    let hi = (expr.span.hi as usize).min(file.text.len());
    if lo < hi {
        file.text[lo..hi].to_string()
    } else {
        match &expr.kind {
            ast::ExprKind::Int(n) => n.to_string(),
            ast::ExprKind::Bool(b) => b.to_string(),
            ast::ExprKind::Str(s) => format!("{s:?}"),
            _ => "()".to_string(),
        }
    }
}

/// Resolves a fixture dependency graph for `(ty_text, use_alias)`, emitting setup statements and returning the
/// local variable name holding the fixture value (#1220).
#[allow(clippy::too_many_arguments)]
fn resolve_fixture_chain(
    ty_text: &str,
    use_alias: Option<&str>,
    fixtures: &[FixtureInfo],
    visiting: &mut Vec<String>,
    setup: &mut Vec<String>,
    counter: &mut usize,
    span: Span,
    diags: &mut Diagnostics,
) -> Option<String> {
    let matches: Vec<&FixtureInfo> = fixtures
        .iter()
        .filter(|f| match use_alias {
            Some(alias) => f.alias.as_deref() == Some(alias),
            None => f.ret_type == ty_text && f.alias.is_none(),
        })
        .collect();
    if matches.is_empty() {
        let what = match use_alias {
            Some(alias) => format!("named fixture `{alias}`"),
            None => format!("fixture providing `{ty_text}`"),
        };
        diags.error(Code::TEST_ATTRIBUTE, span, format!("no {what} is in scope"));
        return None;
    }
    if matches.len() > 1 {
        diags.error(
            Code::TEST_ATTRIBUTE,
            span,
            format!("multiple fixtures provide `{ty_text}`; disambiguate with `#[fixture(name: \"...\")]` and `#[use_fixture(\"...\")]`"),
        );
        return None;
    }
    let fix = matches[0];
    if visiting.contains(&fix.fn_name) {
        diags.error(Code::TEST_ATTRIBUTE, span, format!("fixture cycle detected involving `{}`", fix.fn_name));
        return None;
    }
    visiting.push(fix.fn_name.clone());
    let mut call_args = Vec::new();
    for (_, pty, palias) in &fix.params {
        let arg_var = resolve_fixture_chain(pty, palias.as_deref(), fixtures, visiting, setup, counter, span, diags)?;
        call_args.push(arg_var);
    }
    visiting.pop();
    let var = format!("__carrot_fix_{}", *counter);
    *counter += 1;
    let call = format!("{}({})", fix.fn_name, call_args.join(", "));
    if fix.returns_result {
        setup.push(format!(
            "    let {var} = match {call} {{\n        Result.Ok(__v) => __v,\n        Result.Err(__fe) => {{\n            eprintln(\"fixture \\\"{}\\\" failed: {{__fe}}\")\n            return Result.Err(__fe)\n        }}\n    }}",
            fix.fn_name
        ));
    } else {
        setup.push(format!("    let {var} = {call}"));
    }
    Some(var)
}

/// Builds the generator expression for one `#[property]` parameter, honoring `#[gen(range: ..., len: ..., with: ...)]`
/// (#1223).
fn property_gen_expr(param: &ast::Param, ttxt: &str) -> String {
    if let Some(gen_ann) = param.annotations.iter().find(|a| a.name.name == "gen") {
        let mut range_spec: Option<String> = None;
        let mut len_spec: Option<String> = None;
        let mut with_fn: Option<String> = None;
        for arg in &gen_ann.args {
            let key = arg.name.as_ref().map(|n| n.name.as_str()).unwrap_or("");
            if let ast::ExprKind::Str(s) = &arg.expr.kind {
                match key {
                    "range" => range_spec = Some(s.clone()),
                    "len" => len_spec = Some(s.clone()),
                    "with" => with_fn = Some(s.clone()),
                    _ => {}
                }
            }
        }
        if let Some(f) = with_fn {
            return format!("{f}(mut __g)");
        }
        if let Some(r) = range_spec
            && let Some((lo, hi)) = parse_int_range(&r)
        {
            return format!("(__g.range_i64({lo}, {hi}) as {ttxt})");
        }
        if let Some(l) = len_spec
            && let Some((lo, hi)) = parse_int_range(&l)
        {
            if ttxt == "String" {
                return format!(
                    "{{ let __n = __g.range_usize({lo} as usize, {hi} as usize); let mut __s = String.new(); let mut __j: usize = 0; while __j < __n {{ __s.push(((97 + (__g.next_u64() % 26)) as u8) as char); __j = __j + 1 }}; __s }}"
                );
            }
            if ttxt == "List<i32>" {
                return format!(
                    "{{ let __n = __g.range_usize({lo} as usize, {hi} as usize); let mut __v: List<i32> = List.new(); let mut __j: usize = 0; while __j < __n {{ __v.push(i32.arbitrary(mut __g)); __j = __j + 1 }}; __v }}"
                );
            }
        }
    }
    format!("{ttxt}.arbitrary(mut __g)")
}

fn parse_int_range(spec: &str) -> Option<(i64, i64)> {
    if let Some((a, b)) = spec.split_once("..=") {
        let lo = a.trim().parse::<i64>().ok()?;
        let hi = b.trim().parse::<i64>().ok()?;
        Some((lo, hi.saturating_add(1)))
    } else if let Some((a, b)) = spec.split_once("..") {
        let lo = a.trim().parse::<i64>().ok()?;
        let hi = b.trim().parse::<i64>().ok()?;
        Some((lo, hi))
    } else {
        None
    }
}

/// Simple TOML `[[cases]]` parser for `#[cases_from("*.toml")]` (#1219).
fn parse_toml_cases(content: &str) -> Vec<Vec<(String, String)>> {
    let mut rows: Vec<Vec<(String, String)>> = Vec::new();
    let mut current: Option<Vec<(String, String)>> = None;
    for raw in content.lines() {
        let line = strip_toml_comment(raw).trim();
        if line.is_empty() {
            continue;
        }
        if line == "[[cases]]" {
            if let Some(row) = current.take() {
                rows.push(row);
            }
            current = Some(Vec::new());
            continue;
        }
        if line.starts_with('[') {
            if let Some(row) = current.take() {
                rows.push(row);
            }
            continue;
        }
        if let Some(row) = current.as_mut()
            && let Some((k, v)) = line.split_once('=')
        {
            let key = k.trim().to_string();
            let val = v.trim().to_string();
            row.push((key, val));
        }
    }
    if let Some(row) = current {
        rows.push(row);
    }
    rows
}

fn strip_toml_comment(line: &str) -> &str {
    let mut in_str = false;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
        } else if ch == '"' {
            in_str = true;
        } else if ch == '#' {
            return &line[..i];
        }
    }
    line
}

/// Simple glob matcher supporting `*` and `?` for `#[files("testdata/*.in")]` (#1234).
fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let (mut star_p, mut star_t) = (None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_p = Some(pi);
            star_t = ti;
            pi += 1;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Expands a relative glob pattern from `base_dir` into sorted matching file paths (#1234).
fn expand_glob(base_dir: &Path, pattern: &str, exclude: Option<&str>) -> Vec<PathBuf> {
    let normalized = pattern.replace('\\', "/");
    let (dir_part, file_pat) = match normalized.rsplit_once('/') {
        Some((d, f)) => (base_dir.join(d), f),
        None => (base_dir.to_path_buf(), normalized.as_str()),
    };
    let Ok(entries) = std::fs::read_dir(&dir_part) else { return Vec::new() };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        if !glob_match(file_pat, name) {
            continue;
        }
        if let Some(ex) = exclude
            && glob_match(ex, name)
        {
            continue;
        }
        out.push(path);
    }
    out.sort();
    out
}

/// Parses a synthesized wrapper function into an `ast::FnDecl` and leaks it for `'t` storage.
fn parse_wrapper(src: &str, file_id: FileId) -> Option<&'static ast::FnDecl> {
    let mut dummy = Diagnostics::default();
    let parsed = carrot_syntax::parse(file_id, src, &mut dummy);
    for item in parsed.into_tree().items {
        if let ast::Item::Fn(mut f) = item {
            // The wrapper is the compiler's code, written in the forms before 2027 (`mut __t` at a call) whatever
            // the package's edition: marking it generated checks it that way and never deprecates it (BP12).
            f.name.span = f.body.span;
            return Some(Box::leak(Box::new(f)));
        }
    }
    None
}

/// One expanded case ready to become a 0-arg wrapper function + `tir::TestEntry`.
struct ExpandedCase {
    suffix: Option<String>,
    /// Expressions for non-fixture, non-TestContext parameters, in order.
    param_exprs: Vec<String>,
    attrs: tir::TestAttrs,
}

impl<'t> Sema<'t> {
    /// Expands a test with parameters, cases, values, cases_from, files, property, fixtures, TestContext,
    /// hooks, or virtual_time into one or more `tir::TestEntry` declarations.
    /// Returns `true` if this handled declaration, or `false` if the plain zero-arg path should run.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn declare_expanded_test(
        &mut self,
        module: usize,
        module_path: &str,
        groups: &[String],
        hooks: &HookScope,
        base_attrs: &tir::TestAttrs,
        test: &'t ast::TestDecl,
        diags: &mut Diagnostics,
    ) -> bool {
        let has_cases = test
            .annotations
            .iter()
            .any(|a| matches!(a.name.name.as_str(), "case" | "cases_from" | "files" | "property"));
        let has_values = test.params.iter().any(|p| p.annotations.iter().any(|a| a.name.name == "values"));
        let needs_wrapper = !test.params.is_empty()
            || has_cases
            || has_values
            || !hooks.before_each.is_empty()
            || !hooks.after_each.is_empty()
            || base_attrs.virtual_time
            || base_attrs.deterministic_seed.is_some();
        if !needs_wrapper {
            return false;
        }

        // First declare the test's body function (`__carrot_test_N_body`), which keeps the test's declared params.
        let body_name = test.body_func.name.name.clone();
        if self.globals.modules[module].values.contains_key(&body_name) || builtin(&body_name).is_some() {
            diags.error(Code::DUPLICATE_NAME, test.name_span, format!("`{body_name}` is defined more than once"));
            return true;
        }
        let body_full = self.globals.qualified(module, &body_name);
        let body_id = self.push_fn(FnItem::plain(&test.body_func, body_full, module, None));
        self.globals.modules[module].values.insert(body_name.clone(), Global::Func(body_id));
        self.globals.modules[module].value_priv.insert(body_name.clone(), true);

        // Classify each parameter: TestContext, Fixture, or Data (case/values/files/property).
        enum ParamRole {
            Context,
            Fixture(String, Option<String>),
            Data(String, String, Vec<String>), // (param_name, ty_text, #[values] exprs)
        }
        let mut roles = Vec::new();
        for p in &test.params {
            let ast::ParamKind::Named { name, ty } = &p.kind else { continue };
            let ttxt = param_type_text(ty);
            if ttxt == "TestContext" || ttxt == "testing.TestContext" {
                roles.push(ParamRole::Context);
                continue;
            }
            let values: Vec<String> = p
                .annotations
                .iter()
                .filter(|a| a.name.name == "values")
                .flat_map(|a| a.args.iter().map(|arg| expr_text(self.sources, &arg.expr)))
                .collect();
            let use_fix = p.annotations.iter().find(|a| a.name.name == "use_fixture").and_then(|a| {
                a.args.first().and_then(|arg| match &arg.expr.kind {
                    ast::ExprKind::Str(s) => Some(s.clone()),
                    _ => None,
                })
            });
            let is_fixture = use_fix.is_some()
                || (!has_cases
                    && values.is_empty()
                    && hooks.fixtures.iter().any(|f| f.ret_type == ttxt && f.alias.is_none()));
            if is_fixture {
                roles.push(ParamRole::Fixture(ttxt, use_fix));
            } else {
                roles.push(ParamRole::Data(name.name.clone(), ttxt, values));
            }
        }

        let data_params: Vec<(usize, &str, &str, &[String])> = roles
            .iter()
            .enumerate()
            .filter_map(|(i, r)| match r {
                ParamRole::Data(n, t, vals) => Some((i, n.as_str(), t.as_str(), vals.as_slice())),
                _ => None,
            })
            .collect();

        // Build the list of expanded cases.
        let mut cases: Vec<ExpandedCase> = Vec::new();

        // 1. `#[property(cases: N)]` (#1223)
        if let Some(prop_cases) = base_attrs.property_cases {
            let wrapper_name = test.func.name.name.clone();
            let src_file = Path::new(&self.sources.get(test.name_span.file).path);
            let reg_dir = src_file
                .parent()
                .map(|p| p.join("regressions"))
                .unwrap_or_else(|| PathBuf::from("tests/regressions"))
                .to_string_lossy()
                .replace('\\', "/");
            let reg_name: String = test
                .name
                .chars()
                .map(|c| if c.is_ascii_alphanumeric() || c == '_' || c == '-' { c } else { '_' })
                .collect();

            let mut gen_lines = Vec::new();
            let mut call_args = Vec::new();
            let mut data_vars: Vec<(String, String)> = Vec::new(); // (var_name, param_name)
            for (idx, role) in roles.iter().enumerate() {
                match role {
                    ParamRole::Context => {
                        gen_lines.push("        let mut __t = testing.TestContext.new()".to_string());
                        call_args.push("mut __t".to_string());
                    }
                    ParamRole::Fixture(ttxt, alias) => {
                        let mut visiting = Vec::new();
                        let mut counter = idx * 10;
                        let mut fix_setup = Vec::new();
                        if let Some(v) = resolve_fixture_chain(
                            ttxt,
                            alias.as_deref(),
                            &hooks.fixtures,
                            &mut visiting,
                            &mut fix_setup,
                            &mut counter,
                            test.name_span,
                            diags,
                        ) {
                            for line in fix_setup {
                                gen_lines.push(format!("    {line}"));
                            }
                            call_args.push(v);
                        }
                    }
                    ParamRole::Data(pname, ttxt, _) => {
                        let var = format!("__p_{pname}");
                        let gen_expr = property_gen_expr(&test.params[idx], ttxt);
                        gen_lines.push(format!("        let mut {var} = {gen_expr}"));
                        call_args.push(format!("{var}.clone()"));
                        data_vars.push((var, pname.clone()));
                    }
                }
            }
            // Build greedy shrinking block for all data parameters (#1223).
            let mut shrink_blocks = String::new();
            for (var, _) in &data_vars {
                let mut cand_args = Vec::new();
                for arg in &call_args {
                    if *arg == format!("{var}.clone()") {
                        cand_args.push("__cand.clone()".to_string());
                    } else {
                        cand_args.push(arg.clone());
                    }
                }
                shrink_blocks.push_str(&format!(
                    "\
                    if !__improved {{
                        for __cand in {var}.shrink() {{
                            match {body_name}({}) {{
                                Result.Ok(_) => {{}}
                                Result.Err(__se) => {{
                                    {var} = __cand.clone()
                                    __last_err = __se
                                    __shrinks = __shrinks + 1
                                    __improved = true
                                    break
                                }}
                            }}
                        }}
                    }}
",
                    cand_args.join(", ")
                ));
            }
            let counterexample_fmt = if data_vars.is_empty() {
                String::new()
            } else {
                let parts: Vec<String> = data_vars.iter().map(|(v, p)| format!("{p}={{{v}:?}}")).collect();
                format!(" counterexample: ({})", parts.join(", "))
            };
            let src = format!(
                "\
priv fn {wrapper_name}(): Result<()> {{
    let __base_seed = testing.seed()
    let mut __seeds: List<u64> = testing.load_regression_seeds({reg_dir:?}, {reg_name:?})
    let mut __k: u64 = 0
    while __k < {prop_cases} {{
        __seeds.push(__base_seed + __k + 1)
        __k = __k + 1
    }}
    let mut __idx: usize = 0
    while __idx < __seeds.len() {{
        let __seed = __seeds[__idx]
        let mut __g = testing.Gen.from_seed(__seed)
{}
        match {body_name}({}) {{
            Result.Ok(_) => {{}}
            Result.Err(__e) => {{
                let mut __last_err = __e
                let mut __shrinks: u64 = 0
                let mut __steps: u64 = 0
                while __steps < 64 {{
                    let mut __improved = false
{shrink_blocks}
                    if !__improved {{
                        break
                    }}
                    __steps = __steps + 1
                }}
                testing.save_regression_seed({reg_dir:?}, {reg_name:?}, __seed)
                eprintln(\"property failed (seed={{__seed}}, shrinks={{__shrinks}}){counterexample_fmt}: {{__last_err}}\")
                return Result.Err(__last_err)
            }}
        }}
        __idx = __idx + 1
    }}
    Result.Ok(())
}}
",
                gen_lines.join("\n"),
                call_args.join(", "),
            );
            if let Some(wrapper_ast) = parse_wrapper(&src, test.name_span.file) {
                let full = self.globals.qualified(module, &wrapper_name);
                let fid = self.push_fn(FnItem::plain(wrapper_ast, full, module, None));
                self.globals.modules[module].values.insert(wrapper_name.clone(), Global::Func(fid));
                self.globals.modules[module].value_priv.insert(wrapper_name.clone(), true);
                self.tests.push(tir::TestEntry {
                    name: test.name.clone(),
                    module: module_path.to_string(),
                    groups: groups.to_vec(),
                    span: test.name_span,
                    func: fid,
                    body: body_id,
                    attrs: base_attrs.clone(),
                });
            }
            // Register a fuzz target backed by `Gen.from_bytes(data)` so `carrot fuzz` and `--fuzz-replay`
            // work directly on `#[property]` tests (#1223).
            let fuzz_fn_name = format!("__carrot_prop_fuzz_{}", self.fuzzes.len());
            let fuzz_src = format!(
                "\
priv fn {fuzz_fn_name}(data: [u8]) {{
    let mut __g = testing.Gen.from_bytes(data)
{}
    match {body_name}({}) {{
        Result.Ok(_) => {{}}
        Result.Err(__e) => panic(format(\"property fuzz failure: {{__e}}\").as_str()),
    }}
}}
",
                gen_lines.join("\n"),
                call_args.join(", "),
            );
            if let Some(fuzz_ast) = parse_wrapper(&fuzz_src, test.name_span.file) {
                let full = self.globals.qualified(module, &fuzz_fn_name);
                let fz_id = self.push_fn(FnItem::plain(fuzz_ast, full, module, None));
                self.globals.modules[module].values.insert(fuzz_fn_name.clone(), Global::Func(fz_id));
                self.globals.modules[module].value_priv.insert(fuzz_fn_name, true);
                self.fuzzes.push(tir::FuzzEntry {
                    name: test.name.clone(),
                    module: module_path.to_string(),
                    span: test.name_span,
                    func: fz_id,
                });
            }
            return true;
        }

        // 2. `#[case(...)]` (#1219)
        let case_anns: Vec<&ast::Annotation> = test.annotations.iter().filter(|a| a.name.name == "case").collect();
        if !case_anns.is_empty() {
            for (idx, ann) in case_anns.iter().enumerate() {
                let mut label: Option<String> = None;
                let mut cattrs = base_attrs.clone();
                let mut exprs = Vec::new();
                for arg in &ann.args {
                    match arg.name.as_ref().map(|n| n.name.as_str()) {
                        Some("name") => {
                            if let ast::ExprKind::Str(s) = &arg.expr.kind {
                                label = Some(s.clone());
                            }
                        }
                        Some("should_panic") => {
                            if let ast::ExprKind::Bool(true) = &arg.expr.kind {
                                cattrs.should_panic = true;
                            } else if let ast::ExprKind::Str(s) = &arg.expr.kind {
                                cattrs.should_panic = true;
                                cattrs.should_panic_message = Some(s.clone());
                            }
                        }
                        Some("ignore") => {
                            if let ast::ExprKind::Bool(true) = &arg.expr.kind {
                                cattrs.ignore = true;
                            } else if let ast::ExprKind::Str(s) = &arg.expr.kind {
                                cattrs.ignore = true;
                                cattrs.ignore_reason = Some(s.clone());
                            }
                        }
                        Some("timeout") => {
                            if let ast::ExprKind::Int(ms) = &arg.expr.kind {
                                cattrs.timeout_ms = u64::try_from(*ms).ok();
                            }
                        }
                        _ => exprs.push(expr_text(self.sources, &arg.expr)),
                    }
                }
                if exprs.len() != data_params.len() {
                    diags.error(
                        Code::ARG_COUNT,
                        ann.span,
                        format!(
                            "`#[case]` gave {} argument(s), but test `{}` has {} data parameter(s)",
                            exprs.len(),
                            test.name,
                            data_params.len()
                        ),
                    );
                    continue;
                }
                cases.push(ExpandedCase {
                    suffix: Some(label.unwrap_or_else(|| idx.to_string())),
                    param_exprs: exprs,
                    attrs: cattrs,
                });
            }
        } else if let Some(cf_ann) = test.annotations.iter().find(|a| a.name.name == "cases_from") {
            // 3. `#[cases_from("path.json")]` (#1219)
            let rel = cf_ann.args.first().and_then(|a| match &a.expr.kind {
                ast::ExprKind::Str(s) => Some(s.clone()),
                _ => None,
            });
            if let Some(rel_path) = rel {
                let src_file = Path::new(&self.sources.get(cf_ann.span.file).path);
                let base_dir = src_file.parent().unwrap_or_else(|| Path::new("."));
                let full_path = if base_dir.join(&rel_path).exists() {
                    base_dir.join(&rel_path)
                } else {
                    base_dir.parent().map(|p| p.join(&rel_path)).unwrap_or_else(|| PathBuf::from(&rel_path))
                };
                match std::fs::read_to_string(&full_path) {
                    Ok(content) => {
                        self.globals.embedded.borrow_mut().push(full_path.to_string_lossy().into_owned());
                        if rel_path.ends_with(".toml") {
                            let rows = parse_toml_cases(&content);
                            if rows.is_empty() {
                                diags.error(
                                    Code::TEST_ATTRIBUTE,
                                    cf_ann.span,
                                    format!("`{rel_path}` in `#[cases_from]` has no `[[cases]]` entries"),
                                );
                            }
                            for (idx, row) in rows.iter().enumerate() {
                                let mut exprs = Vec::new();
                                for (_, pname, _, _) in &data_params {
                                    if let Some(v) = row.iter().find(|(k, _)| k == pname).map(|(_, v)| v) {
                                        exprs.push(v.clone());
                                    }
                                }
                                let suffix = row
                                    .iter()
                                    .find(|(k, _)| k == "name")
                                    .map(|(_, v)| v.trim_matches('"').to_string())
                                    .unwrap_or_else(|| idx.to_string());
                                let mut case_attrs = base_attrs.clone();
                                if let Some((_, v)) = row.iter().find(|(k, _)| k == "ignore") {
                                    if v == "true" {
                                        case_attrs.ignore = true;
                                    } else if v.starts_with('"') {
                                        case_attrs.ignore = true;
                                        case_attrs.ignore_reason = Some(v.trim_matches('"').to_string());
                                    }
                                }
                                if let Some((_, v)) = row.iter().find(|(k, _)| k == "should_panic") {
                                    if v == "true" {
                                        case_attrs.should_panic = true;
                                    } else if v.starts_with('"') {
                                        case_attrs.should_panic = true;
                                        case_attrs.should_panic_message = Some(v.trim_matches('"').to_string());
                                    }
                                }
                                if let Some((_, v)) = row.iter().find(|(k, _)| k == "timeout")
                                    && let Ok(ms) = v.parse::<u64>()
                                {
                                    case_attrs.timeout_ms = Some(ms);
                                }
                                if exprs.len() == data_params.len() {
                                    cases.push(ExpandedCase {
                                        suffix: Some(suffix),
                                        param_exprs: exprs,
                                        attrs: case_attrs,
                                    });
                                }
                            }
                        } else {
                            match carrot_json::json::Json::parse(&content) {
                                Ok(carrot_json::json::Json::Arr(rows)) => {
                                    for (idx, row) in rows.iter().enumerate() {
                                        let mut exprs = Vec::new();
                                        match row {
                                            carrot_json::json::Json::Arr(items) => {
                                                for item in items {
                                                    exprs.push(json_to_carrot_expr(item));
                                                }
                                            }
                                            carrot_json::json::Json::Obj(fields) => {
                                                for (_, pname, _, _) in &data_params {
                                                    if let Some((_, v)) = fields.iter().find(|(k, _)| k == pname) {
                                                        exprs.push(json_to_carrot_expr(v));
                                                    }
                                                }
                                            }
                                            _ => {}
                                        }
                                        if exprs.len() == data_params.len() {
                                            cases.push(ExpandedCase {
                                                suffix: Some(idx.to_string()),
                                                param_exprs: exprs,
                                                attrs: base_attrs.clone(),
                                            });
                                        }
                                    }
                                }
                                _ => {
                                    diags.error(
                                        Code::TEST_ATTRIBUTE,
                                        cf_ann.span,
                                        format!("`{rel_path}` in `#[cases_from]` is not a valid JSON array"),
                                    );
                                }
                            }
                        }
                    }
                    Err(_) => {
                        diags.error(
                            Code::TEST_ATTRIBUTE,
                            cf_ann.span,
                            format!("cannot read `#[cases_from]` file `{rel_path}`"),
                        );
                    }
                }
            }
        } else if let Some(files_ann) = test.annotations.iter().find(|a| a.name.name == "files") {
            // 4. `#[files("testdata/*.in", exclude: "...")]` (#1234)
            let mut glob_pat = None;
            let mut exclude_pat = None;
            for arg in &files_ann.args {
                match arg.name.as_ref().map(|n| n.name.as_str()) {
                    Some("exclude") => {
                        if let ast::ExprKind::Str(s) = &arg.expr.kind {
                            exclude_pat = Some(s.clone());
                        }
                    }
                    _ => {
                        if let ast::ExprKind::Str(s) = &arg.expr.kind {
                            glob_pat = Some(s.clone());
                        }
                    }
                }
            }
            if let Some(pat) = glob_pat {
                let src_file = Path::new(&self.sources.get(files_ann.span.file).path);
                let base_dir = src_file.parent().unwrap_or_else(|| Path::new("."));
                let mut matched = expand_glob(base_dir, &pat, exclude_pat.as_deref());
                if matched.is_empty()
                    && let Some(parent) = base_dir.parent()
                {
                    matched = expand_glob(parent, &pat, exclude_pat.as_deref());
                }
                if matched.is_empty() {
                    diags.error(
                        Code::TEST_ATTRIBUTE,
                        files_ann.span,
                        format!("`#[files(\"{pat}\")]` matched no files"),
                    );
                }
                for path in matched {
                    self.globals.embedded.borrow_mut().push(path.to_string_lossy().into_owned());
                    let fname = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
                    let abs_str = path.to_string_lossy().replace('\\', "/");
                    let content = std::fs::read_to_string(&path).unwrap_or_default();
                    let raw_bytes = std::fs::read(&path).unwrap_or_default();
                    let mut exprs = Vec::new();
                    for (_, _, ttxt, _) in &data_params {
                        match *ttxt {
                            "Path" | "path.Path" => exprs.push(format!("Path.new({abs_str:?})")),
                            "String" => exprs.push(format!("String.from({content:?})")),
                            "str" => exprs.push(format!("{content:?}")),
                            "List<u8>" => {
                                let mut build = String::from("{ let mut __b: List<u8> = List.new(); ");
                                for b in &raw_bytes {
                                    build.push_str(&format!("__b.push({b} as u8); "));
                                }
                                build.push_str("__b }");
                                exprs.push(build);
                            }
                            _ => exprs.push(format!("String.from({content:?})")),
                        }
                    }
                    cases.push(ExpandedCase { suffix: Some(fname), param_exprs: exprs, attrs: base_attrs.clone() });
                }
            }
        } else if has_values {
            // 5. `#[values(...)]` Cartesian product (#1219)
            let mut combos: Vec<(Vec<String>, Vec<String>)> = vec![(Vec::new(), Vec::new())];
            for (_, pname, _, vals) in &data_params {
                if vals.is_empty() {
                    continue;
                }
                let mut next = Vec::new();
                for (labels, exprs) in &combos {
                    for v in *vals {
                        let mut nl = labels.clone();
                        nl.push(format!("{pname}={v}"));
                        let mut ne = exprs.clone();
                        ne.push(v.clone());
                        next.push((nl, ne));
                    }
                }
                combos = next;
            }
            for (labels, exprs) in combos {
                cases.push(ExpandedCase {
                    suffix: Some(labels.join(", ")),
                    param_exprs: exprs,
                    attrs: base_attrs.clone(),
                });
            }
        } else {
            // Single test (fixtures / TestContext / hooks / virtual_time).
            if !data_params.is_empty() {
                for (_, pname, ttxt, _) in &data_params {
                    diags.error(
                        Code::TEST_ATTRIBUTE,
                        test.name_span,
                        format!("no fixture or `#[case]` provides parameter `{pname}: {ttxt}`"),
                    );
                }
                return true;
            }
            cases.push(ExpandedCase { suffix: None, param_exprs: Vec::new(), attrs: base_attrs.clone() });
        }

        // Emit one 0-arg wrapper function + `tir::TestEntry` per expanded case!
        let base_fn_name = test.func.name.name.clone();
        for (case_idx, expanded) in cases.into_iter().enumerate() {
            let wrapper_name = match &expanded.suffix {
                Some(_) => format!("{base_fn_name}_case_{case_idx}"),
                None => base_fn_name.clone(),
            };
            let test_name = match &expanded.suffix {
                Some(s) => format!("{}[{s}]", test.name),
                None => test.name.clone(),
            };
            let mut setup_lines = Vec::new();
            let mut call_args = Vec::new();
            let mut has_ctx = false;
            let mut data_cursor = 0usize;
            let mut fix_counter = 0usize;
            if expanded.attrs.virtual_time {
                setup_lines.push("    time.enable_virtual_time()".to_string());
            }
            if let Some(det_seed) = expanded.attrs.deterministic_seed {
                if det_seed == 0 {
                    setup_lines.push("    task.enable_deterministic(testing.seed())".to_string());
                } else {
                    setup_lines.push(format!("    task.enable_deterministic({det_seed})"));
                }
            }
            for hook in &hooks.before_each {
                setup_lines.push(format!("    {hook}()"));
            }
            for role in &roles {
                match role {
                    ParamRole::Context => {
                        has_ctx = true;
                        setup_lines.push("    let mut __carrot_t = testing.TestContext.new()".to_string());
                        call_args.push("mut __carrot_t".to_string());
                    }
                    ParamRole::Fixture(ttxt, alias) => {
                        let mut visiting = Vec::new();
                        if let Some(var) = resolve_fixture_chain(
                            ttxt,
                            alias.as_deref(),
                            &hooks.fixtures,
                            &mut visiting,
                            &mut setup_lines,
                            &mut fix_counter,
                            test.name_span,
                            diags,
                        ) {
                            call_args.push(var);
                        }
                    }
                    ParamRole::Data(_, _, _) => {
                        if let Some(expr) = expanded.param_exprs.get(data_cursor) {
                            call_args.push(expr.clone());
                        }
                        data_cursor += 1;
                    }
                }
            }
            let mut teardown_lines = Vec::new();
            for hook in hooks.after_each.iter().rev() {
                teardown_lines.push(format!("    {hook}()"));
            }
            if has_ctx {
                teardown_lines.push("    let __ctx_res = __carrot_t.finish()".to_string());
            }
            let ctx_return = if has_ctx {
                "\
        Result.Ok(_) => match __ctx_res {
            Result.Ok(_) => Result.Ok(()),
            Result.Err(__ce) => {
                eprintln(\"{__ce}\")
                Result.Err(__ce)
            }
        },"
            } else {
                "        Result.Ok(_) => Result.Ok(()),"
            };
            let det_trace_line = if expanded.attrs.deterministic_seed.is_some() {
                "            eprintln(\"{}\", task.deterministic_trace())\n"
            } else {
                ""
            };
            let src = format!(
                "\
priv fn {wrapper_name}(): Result<()> {{
{}
    let __res = {body_name}({})
{}
    match __res {{
{ctx_return}
        Result.Err(__e) => {{
            eprintln(\"{{__e}}\")
{det_trace_line}            __e.print_trace()
            Result.Err(__e)
        }}
    }}
}}
",
                setup_lines.join("\n"),
                call_args.join(", "),
                teardown_lines.join("\n"),
            );
            if let Some(wrapper_ast) = parse_wrapper(&src, test.name_span.file) {
                let full = self.globals.qualified(module, &wrapper_name);
                let fid = self.push_fn(FnItem::plain(wrapper_ast, full, module, None));
                self.globals.modules[module].values.insert(wrapper_name.clone(), Global::Func(fid));
                self.globals.modules[module].value_priv.insert(wrapper_name, true);
                self.tests.push(tir::TestEntry {
                    name: test_name,
                    module: module_path.to_string(),
                    groups: groups.to_vec(),
                    span: test.name_span,
                    func: fid,
                    body: body_id,
                    attrs: expanded.attrs,
                });
            }
        }
        true
    }
}

fn json_to_carrot_expr(v: &carrot_json::json::Json) -> String {
    match v {
        carrot_json::json::Json::Null => "Option.None".to_string(),
        carrot_json::json::Json::Bool(b) => b.to_string(),
        carrot_json::json::Json::Num(n) => {
            if n.fract() == 0.0 {
                format!("{}", *n as i64)
            } else {
                format!("{n}")
            }
        }
        carrot_json::json::Json::Str(s) => format!("{s:?}"),
        carrot_json::json::Json::Arr(arr) => {
            let parts: Vec<String> = arr.iter().map(json_to_carrot_expr).collect();
            format!("[{}]", parts.join(", "))
        }
        carrot_json::json::Json::Obj(_) => "()".to_string(),
    }
}
