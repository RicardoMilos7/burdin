//! Generate a JSON subprocess dispatcher from explicitly annotated Carrot functions.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::io::{self, Read as _};
use std::path::Path;
use std::process::ExitCode;

use carrot_diag::{Diagnostics, Json, SourceMap, Span};
use carrot_syntax::ast::{Convention, FnDecl, Item, ParamKind, StructDecl, Type, TypeKind};
use carrot_syntax::token::TokenKind;

#[path = "interop_clients.rs"]
mod clients;

const MAX_SOURCE: u64 = 4 * 1024 * 1024;

#[derive(Debug)]
struct Export {
    name: String,
    params: Vec<(String, String)>,
    result: String,
    fallible: bool,
}

type Fields = Vec<(String, String)>;
type TypeError = (Span, String);

struct Bindings {
    functions: Vec<Export>,
    types: BTreeMap<String, Fields>,
}

struct Types<'a> {
    allow_i64: bool,
    declared: BTreeMap<&'a str, &'a StructDecl>,
    visiting: BTreeSet<&'a str>,
    used: BTreeMap<String, Fields>,
}

pub(crate) fn run(args: &[String]) -> ExitCode {
    let opts = match crate::cli::interop()
        .try_get_matches_from(std::iter::once("interop").chain(args.iter().map(String::as_str)))
    {
        Ok(m) => m,
        Err(e) => {
            let _ = e.print();
            return ExitCode::from(2);
        }
    };
    let get = |key| opts.get_one::<String>(key).expect("required interop option").as_str();
    match generate(get("lang"), get("module"), Path::new(get("source")), Path::new(get("out"))) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn identifier(s: &str) -> bool {
    let mut chars = s.bytes();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == b'_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && s != "_"
        && TokenKind::keyword(s).is_none()
}

fn generate(lang: &str, module: &str, source: &Path, out: &Path) -> Result<(), String> {
    if !module.split('.').all(identifier) {
        return Err("error: --module must be a dotted Carrot import path with ASCII identifiers".into());
    }
    let source_err = |e| format!("error: cannot read {}: {e}", source.display());
    if source.extension().is_none_or(|ext| ext != "ct") {
        return Err("error: --source must name a .ct file".into());
    }
    if !source.metadata().map_err(source_err)?.is_file() {
        return Err("error: --source must be a regular file".into());
    }
    let mut input = String::new();
    fs::File::open(source).map_err(source_err)?.take(MAX_SOURCE + 1).read_to_string(&mut input).map_err(source_err)?;
    if input.len() as u64 > MAX_SOURCE {
        return Err("error: Carrot interop source exceeds 4 MiB".into());
    }
    let exports = discover(lang, &source.display().to_string(), &input)?;
    let runner = runner(module, &exports);
    let schema = schema(lang, module, &exports);
    let mut artifacts = vec![("main.ct", runner), ("bindings.json", schema)];
    if let Some(client) = clients::host_source(lang, &exports) {
        artifacts.push(client);
    }
    fs::create_dir(out).map_err(|e| format!("error: cannot create new output directory {}: {e}", out.display()))?;
    // Only operate on the known output files, never recursively delete an output directory.
    let mut files_created = Vec::new();
    let result: io::Result<()> = (|| {
        use std::io::Write as _;
        for (name, contents) in artifacts {
            let path = out.join(name);
            let mut file = fs::File::create_new(&path)?;
            files_created.push(path);
            file.write_all(contents.as_bytes())?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        for path in files_created {
            let _ = fs::remove_file(path);
        }
        let _ = fs::remove_dir(out);
        return Err(format!("error: cannot write generated files to {}: {e}", out.display()));
    }
    Ok(())
}

fn discover(lang: &str, path: &str, input: &str) -> Result<Bindings, String> {
    let mut sources = SourceMap::default();
    let id = sources.add(path.into(), input.into());
    let mut diags = Diagnostics::default();
    let tree = carrot_syntax::parse(id, input, &mut diags);
    if diags.has_errors() {
        return Err(diags.render(&sources));
    }
    let source = sources.get(id);
    let diagnostic = |span: Span, message: &str| {
        let (line, col) = source.line_col(span.lo);
        format!("{path}:{line}:{col}: error: {message}")
    };
    let local = tree.items.iter().any(|item| {
        matches!(item, Item::Annotation(decl)
        if decl.name.name == lang && decl.value.fields.is_empty()
        && (decl.targets.is_empty() || decl.targets.iter().any(|target| target.name == "fn")))
    });
    let imported = tree.uses.iter().any(|import| {
        import.items.iter().any(|name| name.name == lang)
            || (import.items.is_empty()
                && import.alias.as_ref().or_else(|| import.path.last()).is_some_and(|name| name.name == lang)
                && import.path.len() > 1)
    });
    let mut types = Types {
        allow_i64: lang != "javascript",
        declared: tree
            .items
            .iter()
            .filter_map(|item| match item {
                Item::Struct(decl) => Some((decl.name.name.as_str(), decl)),
                _ => None,
            })
            .collect(),
        visiting: BTreeSet::new(),
        used: BTreeMap::new(),
    };
    let mut exports = Vec::new();
    let mut names = BTreeSet::new();
    for item in &tree.items {
        let (f, top_level) = match item {
            Item::Fn(f) => (f, true),
            Item::Extension(ext) => (&ext.func, false),
            Item::ExternFn(ext) => (&ext.decl, false),
            _ => continue,
        };
        let mut markers = f.annotations.iter().filter(|a| a.name.name == lang);
        let Some(marker) = markers.next() else { continue };
        if !local && !imported {
            return Err(diagnostic(
                marker.span,
                &format!("declare `annotation {lang} on fn` or import the annotation explicitly"),
            ));
        }
        if !marker.args.is_empty() || markers.next().is_some() {
            return Err(diagnostic(marker.span, "a binding marker must appear once and takes no arguments"));
        }
        if !top_level || !names.insert(&f.name.name) {
            return Err(diagnostic(f.name.span, "binding requires a uniquely named top-level function"));
        }
        exports.push(export(f, &mut types).map_err(|(span, message)| diagnostic(span, &message))?);
    }
    if exports.is_empty() {
        return Err(format!("{path}: error: no functions marked #[{lang}]"));
    }
    Ok(Bindings { functions: exports, types: types.used })
}

fn export(f: &FnDecl, types: &mut Types<'_>) -> Result<Export, (Span, String)> {
    if f.is_priv
        || f.is_unsafe
        || f.is_vararg
        || !f.has_body
        || !f.generics.is_empty()
        || !f.where_clause.is_empty()
        || !f.preds.is_empty()
        || !identifier(&f.name.name)
        || f.name.name == "main"
    {
        return Err((f.name.span, "binding requires a named, public, safe, concrete function other than main".into()));
    }
    let mut params = Vec::new();
    let mut names = BTreeSet::new();
    for p in &f.params {
        match &p.kind {
            ParamKind::Named { name, ty }
                if identifier(&name.name)
                    && names.insert(&name.name)
                    && p.default.is_none()
                    && matches!(p.convention, Convention::Read | Convention::Own) =>
            {
                params.push((name.name.clone(), types.wire_type(ty, 0)?));
            }
            _ => {
                return Err((
                    p.span,
                    "binding requires a unique, named parameter without a default or mutable borrow".into(),
                ));
            }
        }
    }
    let mut fallible = false;
    let result = match f.ret.as_ref() {
        None => "()".into(),
        Some(Type { kind: TypeKind::Path(path), .. })
            if path.len() == 1 && path[0].name.name == "Result" && path[0].args.len() == 2 =>
        {
            fallible = true;
            types.wire_type(&path[0].args[0], 0)?
        }
        Some(ty) => types.wire_type(ty, 0)?,
    };
    Ok(Export { name: f.name.name.clone(), params, result, fallible })
}

impl<'a> Types<'a> {
    fn wire_type(&mut self, ty: &Type, depth: usize) -> Result<String, TypeError> {
        if depth > 12 {
            return Err((ty.span, "binding type nesting may not exceed 12 levels".into()));
        }
        if let TypeKind::Unit = ty.kind {
            return Ok("()".into());
        }
        if let TypeKind::Path(segments) = &ty.kind
            && let [segment] = segments.as_slice()
        {
            let name = segment.name.name.as_str();
            match (name, segment.args.as_slice()) {
                ("String" | "bool" | "i32" | "f64", []) => return Ok(name.into()),
                ("i64", []) if self.allow_i64 => return Ok(name.into()),
                ("i64", []) => {
                    return Err((
                        ty.span,
                        "JavaScript numbers cannot represent all i64 values exactly; use i32 or String".into(),
                    ));
                }
                ("List" | "Option", [inner]) => {
                    let inner = self.wire_type(inner, depth + 1)?;
                    // JSON null distinguishes None from Some only when T cannot itself encode as null.
                    if name == "Option" && (inner == "()" || inner.starts_with("Option<")) {
                        return Err((
                            ty.span,
                            "binding cannot distinguish nested Option or Option<()> values in JSON".into(),
                        ));
                    }
                    return Ok(format!("{name}<{inner}>"));
                }
                (_, []) if self.declared.contains_key(name) => {
                    self.dto(name, ty.span, depth)?;
                    return Ok(name.into());
                }
                _ => {}
            }
        }
        Err((ty.span, "unsupported binding type: use String, bool, i32, f64, (), List<T>, Option<T> or a local serializable struct".into()))
    }

    fn dto(&mut self, name: &str, span: Span, depth: usize) -> Result<(), TypeError> {
        if self.used.contains_key(name) {
            return Ok(());
        }
        let (&name, &decl) = self.declared.get_key_value(name).expect("known struct");
        if !self.visiting.insert(name) {
            return Err((span, "recursive records are not supported in bindings".into()));
        }
        let derives = |wanted| {
            decl.derives.iter().any(|d| {
                matches!(&d.kind, TypeKind::Path(path)
            if path.last().is_some_and(|s| s.name.name == wanted && s.args.is_empty()))
            })
        };
        if decl.is_priv
            || decl.is_union
            || !decl.generics.is_empty()
            || !identifier(name)
            || [
                "Path",
                "File",
                "OpenOptions",
                "Deserialize",
                "Read",
                "Write",
                "Result",
                "Option",
                "List",
                "String",
                "InteropArgs",
            ]
            .contains(&name)
            || name.starts_with("InteropArgs")
            || !decl.annotations.is_empty()
            || !derives("Serialize")
            || !derives("Deserialize")
        {
            return Err((
                decl.name.span,
                "binding records must be unannotated, public, concrete structs deriving Serialize and Deserialize"
                    .into(),
            ));
        }
        let mut fields = Vec::new();
        for field in &decl.fields {
            if field.is_priv || !identifier(&field.name.name) || !field.annotations.is_empty() {
                return Err((
                    field.name.span,
                    "binding record fields must be public and have no custom annotations".into(),
                ));
            }
            fields.push((field.name.name.clone(), self.wire_type(&field.ty, depth + 1)?));
        }
        self.visiting.remove(name);
        self.used.insert(name.into(), fields);
        Ok(())
    }
}

fn fields_schema(fields: &Fields) -> Json {
    Json::Arr(fields.iter().map(|(name, ty)| Json::obj([("name", Json::str(name)), ("type", Json::str(ty))])).collect())
}

fn schema(lang: &str, module: &str, bindings: &Bindings) -> String {
    let functions = bindings
        .functions
        .iter()
        .map(|f| {
            Json::obj([
                ("name", Json::str(&f.name)),
                ("parameters", fields_schema(&f.params)),
                ("result", Json::str(&f.result)),
                ("fallible", Json::Bool(f.fallible)),
            ])
        })
        .collect();
    let types = bindings
        .types
        .iter()
        .map(|(name, fields)| Json::obj([("name", Json::str(name)), ("fields", fields_schema(fields))]))
        .collect();
    let mut result = String::new();
    Json::obj([
        ("version", Json::Num(1)),
        ("language", Json::str(lang)),
        ("module", Json::str(module)),
        ("functions", Json::Arr(functions)),
        ("types", Json::Arr(types)),
    ])
    .write(&mut result);
    result.push('\n');
    result
}

fn runner(module: &str, bindings: &Bindings) -> String {
    let exports = &bindings.functions;
    let mut code = "// Generated by carrot interop. Do not edit.\n".to_string();
    for (index, f) in exports.iter().enumerate() {
        let _ = writeln!(code, "use {module}.{} as interop_fn_{index}", f.name);
    }
    for name in bindings.types.keys() {
        let _ = writeln!(code, "use {module}.{name}");
    }
    code.push_str(include_str!("templates/interop_dispatcher.ct"));
    for (i, f) in exports.iter().enumerate() {
        let _ = writeln!(code, "\npriv struct InteropArgs{i}: Deserialize {{");
        for (name, ty) in &f.params {
            let _ = writeln!(code, "    {name}: {ty},");
        }
        let _ = writeln!(
            code,
            "}}\npriv fn interop_call_{i}(request: str): String {{\n    let input = interop_ok(json.from_str_strict_integers<InteropArgs{i}>(request))"
        );
        let params = f.params.iter().map(|(name, _)| format!("input.{name}")).collect::<Vec<_>>().join(", ");
        let expr = format!("interop_fn_{i}({params})");
        let expr = if f.fallible { format!("interop_result({expr})") } else { expr };
        let _ = writeln!(code, "    let result = {expr}\n    interop_ok(json.to_string(&result))\n}}");
    }
    code.push_str("\npriv fn dispatch(operation: str, request: str): String {\n    match operation {\n");
    for (i, f) in exports.iter().enumerate() {
        let _ = writeln!(code, "        \"{}\" => interop_call_{i}(request),", f.name);
    }
    code.push_str("        _ => interop_fail(),\n    }\n}\n");
    code
}
