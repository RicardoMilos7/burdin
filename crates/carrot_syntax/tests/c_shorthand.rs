use carrot_diag::{Diagnostics, SourceMap};
use carrot_syntax::ast::{File, FnKind, Item, TypeKind};

fn parse(source: &str) -> (File, String) {
    let mut sources = SourceMap::default();
    let file = sources.add("c.ct".into(), source.into());
    let mut diagnostics = Diagnostics::default();
    let ast = carrot_syntax::parse(file, source, &mut diagnostics);
    (ast, diagnostics.render(&sources))
}

#[test]
fn c_blocks_and_single_declarations_use_the_existing_c_abi_ast() {
    let source = "priv c {\nfn abs(x: i32): i32\npriv blocking unsafe fn wait(x: i32)\n}\nc priv blocking unsafe fn read(x: i32): i32\nc fn variadic(x: i32, ...): i32\n";
    let (file, errors) = parse(source);
    assert_eq!(errors, "");
    assert_eq!(file.items.len(), 3);
    let Item::Extern(block) = &file.items[0] else { panic!("expected a C block") };
    assert_eq!(block.abi, "C");
    assert!(block.is_priv);
    assert_eq!(block.decls.len(), 2);
    assert!(block.decls[1].is_priv);
    assert!(block.decls[1].is_blocking);
    assert!(block.decls[1].is_unsafe);
    assert!(!block.decls[1].has_body);
    let Item::Extern(single) = &file.items[1] else { panic!("expected a single C declaration") };
    assert_eq!(single.decls.len(), 1);
    assert!(single.decls[0].is_priv);
    assert!(single.decls[0].is_blocking);
    assert!(single.decls[0].is_unsafe);
    let Item::Extern(varargs) = &file.items[2] else { panic!("expected a variadic declaration") };
    assert!(varargs.decls[0].is_vararg);
}

#[test]
fn c_functions_with_bodies_export_the_c_abi() {
    let (file, errors) = parse("priv c unsafe fn square(x: i32): i32 { x * x }\n");
    assert_eq!(errors, "");
    let Item::ExternFn(export) = &file.items[0] else { panic!("expected a C export") };
    assert_eq!(export.abi, "C");
    assert!(export.decl.has_body);
    assert!(export.decl.is_unsafe);
    assert!(export.decl.is_priv);
    for source in ["c blocking fn bad() {}", "c { fn bad() {} }"] {
        let (_, errors) = parse(source);
        assert!(!errors.is_empty(), "accepted invalid C declaration: {source}");
    }
}

#[test]
fn c_function_pointer_types_are_typed_and_variadic() {
    let (file, errors) = parse("type Callback = c fn(i32): i64\ntype Variadic = c fn(CPtr<CChar>, ...): i32\n");
    assert_eq!(errors, "");
    let Item::TypeAlias(first) = &file.items[0] else { panic!("expected a type alias") };
    assert!(matches!(first.ty.kind, TypeKind::Fn { kind: FnKind::C, .. }));
    let Item::TypeAlias(second) = &file.items[1] else { panic!("expected a type alias") };
    assert!(matches!(second.ty.kind, TypeKind::Fn { kind: FnKind::CVariadic, .. }));
    assert!(!parse("type Bad = c fn(...): i32").1.is_empty());
}

#[test]
fn c_remains_an_identifier_outside_c_item_and_type_prefixes() {
    let (_, errors) = parse(
        "struct c { x: i32 }\nfn c(c: c): c { c }\nfn main() { let c = 1\nc }\ntype Alias = c\nfn after_type() {}\n",
    );
    assert_eq!(errors, "");
}

#[test]
fn old_extern_forms_get_actionable_replacement_errors() {
    for source in ["extern \"C\" { fn f() }", "extern \"C\" fn f() {}", "type Callback = extern \"C\" fn(): i32"] {
        let (_, errors) = parse(source);
        assert!(errors.contains("E0001"), "{errors}");
        assert!(errors.contains("replaced by `c"), "{errors}");
    }
}

#[test]
fn c_declarations_survive_error_recovery() {
    let (file, errors) = parse("let broken = )\nc fn next(x: i32): i32\nfn good() {}\n");
    assert!(!errors.is_empty());
    assert!(file.items.iter().any(|item| matches!(item, Item::Extern(block) if block.decls[0].name.name == "next")));
}
