//! The index of a module, built from its source (`spec/ctlib.md`, CL5): the names it declares, public and private,
//! and the package's hashes (CL6).

use crate::format::ModuleData;
use carrot_diag::{Diagnostics, FileId};
use carrot_sha256::Sha256;
use carrot_syntax::ast::{self, Item, TypeKind};
use carrot_syntax::token::TokenKind;
use std::collections::BTreeSet;

/// Which of a module's names the prelude copies into every module of a program, for a module of the standard
/// library (`carrot_sema`'s `prelude.rs`): the values of `target`, `build`, and `testing` and the annotations of
/// `serialize` are reached only through their module. A package other than `std` has no prelude; its names are
/// reached through `use`, so for them every non-`priv` item is public.
#[derive(Clone, Copy, Debug, Default)]
pub struct Visibility {
    /// The module's values (functions and constants) are reached only through the module.
    pub values_qualified: bool,
    /// The module's annotations are reached only through the module.
    pub annotations_qualified: bool,
}

impl Visibility {
    /// The prelude's rule for the standard module `path`.
    pub fn std_module(path: &[String]) -> Visibility {
        let one = |name: &str| matches!(path, [m] if m == name);
        Visibility {
            values_qualified: one("target") || one("build") || one("testing"),
            annotations_qualified: one("serialize"),
        }
    }
}

/// The names a top-level item declares, public and private. An enum's variants are not declared: a program writes
/// them after the enum's name (`Shape.Circle`), or where the enum is already known. Impl blocks and extension methods
/// declare no top-level name.
fn declare(item: &Item, vis: Visibility, items: &mut Vec<String>, private: &mut Vec<String>) {
    let mut add = |name: &ast::Ident, is_priv: bool| {
        if is_priv { private.push(name.name.clone()) } else { items.push(name.name.clone()) }
    };
    let value = |is_priv: bool| is_priv || vis.values_qualified;
    match item {
        Item::Fn(decl) => add(&decl.name, value(decl.is_priv)),
        Item::ExternFn(decl) => add(&decl.decl.name, value(decl.decl.is_priv)),
        Item::Extern(block) => {
            for decl in &block.decls {
                add(&decl.name, value(block.is_priv || decl.is_priv));
            }
        }
        Item::Const(decl) => add(&decl.name, value(decl.is_priv)),
        Item::Struct(decl) => add(&decl.name, decl.is_priv),
        Item::Enum(decl) => add(&decl.name, decl.is_priv),
        Item::ErrorEnum(decl) => add(&decl.name, decl.is_priv),
        Item::TypeAlias(decl) => add(&decl.name, decl.is_priv),
        Item::Interface(decl) => add(&decl.name, decl.is_priv),
        Item::Annotation(decl) => add(&decl.name, decl.is_priv || vis.annotations_qualified),
        Item::ConstAssert(_) | Item::Extension(_) | Item::Impl(_) => {}
    }
}

/// The index of one module: what it declares, and its text.
pub fn index_module(path: Vec<String>, file: String, source: String) -> ModuleData {
    index_module_with(path, file, source, Visibility::default())
}

/// [`index_module`] with the prelude's rule for the module.
pub fn index_module_with(path: Vec<String>, file: String, source: String, vis: Visibility) -> ModuleData {
    let mut diags = Diagnostics::default();
    let parsed = carrot_syntax::parse(FileId(0), &source, &mut diags);
    let mut items = Vec::new();
    let mut private_items = Vec::new();
    for item in &parsed.items {
        declare(item, vis, &mut items, &mut private_items);
    }
    items.sort();
    items.dedup();
    private_items.sort();
    private_items.dedup();
    // A name declared both ways (a `priv` helper beside a public item of the same name) is public.
    private_items.retain(|name| items.binary_search(name).is_err());
    ModuleData { path, file, source, items, private_items, syntax: None }
}

/// The two hashes of a package (CL6). The interface hash covers each module's path and its text with every private
/// function body cut out ([`interface_text`]): what a dependent's checker reads, and what it compiles itself. The implementation
/// hash covers each module's path and whole text. Bodies are cut by the spans the parser records
/// (`ast::File::bodies`); a module that does not parse is hashed whole in both.
pub fn package_hashes(modules: &[ModuleData]) -> ([u8; 32], [u8; 32]) {
    let mut interface = Sha256::new();
    let mut implementation = Sha256::new();
    interface.update(b"carrot-ctlib-interface\0");
    implementation.update(b"carrot-ctlib-implementation\0");
    for module in modules {
        let path = module.path.join(".");
        for hasher in [&mut interface, &mut implementation] {
            hasher.update(&(path.len() as u64).to_le_bytes());
            hasher.update(path.as_bytes());
        }
        implementation.update(&(module.source.len() as u64).to_le_bytes());
        implementation.update(module.source.as_bytes());
        let surface = interface_text(&module.source);
        interface.update(&(surface.len() as u64).to_le_bytes());
        interface.update(surface.as_bytes());
    }
    (interface.finish(), implementation.finish())
}

/// `source` with the inside of every private body ([`private_body_spans`]) replaced by nothing, and with no comments:
/// the part of a module a change to which can change what another module's checker sees, or the code another package
/// holds. A body that stays is kept as it is written, with its line, because a panic in a dependent's copy of it says
/// where it happened.
pub fn interface_text(source: &str) -> String {
    let mut diags = Diagnostics::default();
    let parsed = carrot_syntax::parse(FileId(0), source, &mut diags);
    if diags.has_errors() {
        return source.to_string();
    }
    let private = private_body_spans(&parsed);
    let mut bodies: Vec<(u32, u32)> = parsed.bodies.iter().map(|s| (s.lo, s.hi)).collect();
    bodies.sort();
    let mut out = String::new();
    // Tokens, not bytes: a comment or a change of layout outside the bodies does not change the interface.
    let tokens = |out: &mut String, lo: usize, hi: usize| {
        let mut diags = Diagnostics::default();
        let lexed = carrot_syntax::lexer::lex_range(FileId(0), source, lo, hi, &mut diags);
        for token in lexed.tokens.iter().filter(|t| t.kind != TokenKind::Eof) {
            out.push_str(&source[token.span.lo as usize..token.span.hi as usize]);
            out.push(' ');
        }
    };
    let (mut at, mut line, mut counted) = (0usize, 1usize, 0usize);
    for (lo, hi) in bodies {
        let body = (lo, hi);
        let (lo, hi) = (lo as usize, hi as usize);
        if lo < at || hi > source.len() {
            continue;
        }
        tokens(&mut out, at, lo);
        if private.contains(&body) {
            out.push_str("{}\n");
        } else {
            line += source[counted..lo].matches('\n').count();
            counted = lo;
            out.push_str(&format!("@{line} {}\n", &source[lo..hi]));
        }
        at = hi;
    }
    tokens(&mut out, at, source.len());
    out
}

/// The spans of the bodies no other package compiles: those of functions and methods without type parameters, on a
/// type without arguments, whose signature names every type it returns. Everything else is part of the interface: a
/// dependent instantiates a generic body and an interface's default method itself, learns the type behind a returned
/// `impl Interface` from the body, and links an exported function it compiles itself.
pub fn private_body_spans(file: &ast::File) -> BTreeSet<(u32, u32)> {
    let mut spans = BTreeSet::new();
    let mut body = |decl: &ast::FnDecl| {
        if decl.generics.is_empty() && !decl.ret.as_ref().is_some_and(names_opaque) {
            spans.insert((decl.body.span.lo, decl.body.span.hi));
        }
    };
    let has_args = |ty: &ast::Type| !matches!(&ty.kind, TypeKind::Path(s) if s.iter().all(|seg| seg.args.is_empty()));
    for item in &file.items {
        match item {
            Item::Fn(decl) => body(decl),
            Item::Extension(ext) if !has_args(&ext.recv) => body(&ext.func),
            Item::Impl(block) if !has_args(&block.ty) => block.methods.iter().for_each(&mut body),
            _ => {}
        }
    }
    spans
}

/// Whether `ty` has an `impl Interface` in it.
fn names_opaque(ty: &ast::Type) -> bool {
    match &ty.kind {
        TypeKind::Impl(_) => true,
        TypeKind::Path(segments) => segments.iter().flat_map(|s| &s.args).any(names_opaque),
        TypeKind::Any(t) | TypeKind::Array(t, _) | TypeKind::Slice(t) | TypeKind::Ref { ty: t, .. } => names_opaque(t),
        TypeKind::Fn { params, ret, .. } => params.iter().any(names_opaque) || ret.as_deref().is_some_and(names_opaque),
        TypeKind::Projection(p) => names_opaque(&p.self_ty),
        TypeKind::Tuple(ts) => ts.iter().any(names_opaque),
        TypeKind::SelfType | TypeKind::Unit | TypeKind::Const(_) | TypeKind::Never | TypeKind::Infer => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_declares_its_public_and_private_items() {
        let m = index_module(
            vec!["int".into()],
            "<std>/int.ct".into(),
            "enum Color { Red, Green }\npriv fn i32_abs(x: i32): i32 { x }\nfn str.shout(self): str { self }\n\
             Color: Display { fn fmt(&self, f: &mut Formatter) {} }\n"
                .into(),
        );
        assert_eq!(m.items, ["Color"]);
        assert_eq!(m.private_items, ["i32_abs"]);
        let target = index_module_with(
            vec!["target".into()],
            "<std>/target.ct".into(),
            "const os: str = \"linux\"\nenum Os { Linux }\n".into(),
            Visibility::std_module(&["target".to_string()]),
        );
        assert_eq!(target.items, ["Os"]);
        assert_eq!(target.private_items, ["os"], "a `target` value is reached through its module");
    }

    #[test]
    fn a_private_body_edit_changes_only_the_implementation_hash() {
        let module = |source: &str| index_module(vec!["m".into()], "m.ct".into(), source.into());
        let a = package_hashes(&[module("fn f(): i32 {\n    1\n}\n")]);
        let body = package_hashes(&[module("fn f(): i32 {\n    // changed\n    2\n}\n")]);
        let signature = package_hashes(&[module("fn f(): i64 {\n    1\n}\n")]);
        let generic = package_hashes(&[module("fn g<T>(x: T): T {\n    x\n}\n")]);
        let generic_body = package_hashes(&[module("fn g<T>(x: T): T {\n    let y = x\n    y\n}\n")]);
        assert_eq!(a.0, body.0, "a body edit changed the interface hash");
        assert_ne!(a.1, body.1, "a body edit did not change the implementation hash");
        assert_ne!(a.0, signature.0, "a signature edit did not change the interface hash");
        assert_ne!(generic.0, generic_body.0, "a generic body is part of the interface");
        // A body a dependent compiles is kept with its place; one it only calls is not, wherever it is.
        let opaque = |body: &str| package_hashes(&[module(&format!("fn h(): impl Display {{ {body} }}\n"))]).0;
        assert_ne!(opaque("1"), opaque("true"), "the body decides the type behind an `impl`");
        let placed = |lines: &str| {
            package_hashes(&[module(&format!("fn f(): i32 {{{lines} 1 }}\nfn g<T>(x: T): T {{ x }}\n"))]).0
        };
        assert_ne!(placed(" "), placed("\n\n"), "a generic body moved");
        let last =
            |lines: &str| package_hashes(&[module(&format!("fn f(): i32 {{{lines} 1 }}\nfn g(): i32 {{ 2 }}\n"))]).0;
        assert_eq!(last(" "), last("\n\n"));
    }
}
