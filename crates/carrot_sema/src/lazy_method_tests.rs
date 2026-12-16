//! Methods created on demand (`spec/query.md`, QL12): the inherent methods of a concrete instance of a dependency's
//! type exist when a body names them, and a program with errors gets the diagnostics of an eager run.

use crate::{CheckCache, EntryMode, Module, Package, check_cached_with};
use carrot_diag::{Diagnostics, SourceMap};

const LIB: &str = "
struct Holder<T> {
    value: T
}

Holder<T> {
    fn get(self): T { self.helper() }
    fn helper(self): T { self.value }
    fn unused(self): T { self.value }
}
";

/// Checks `main` against the dependency `lib`, with or without lazy methods: the names of the functions of the
/// program, and the rendered error diagnostics.
fn run(main: &str, lazy: bool) -> (Vec<String>, String) {
    let mut sources = SourceMap::default();
    let main_file = sources.add("main.ct".to_string(), main.to_string());
    let lib_file = sources.add("lib.ct".to_string(), LIB.to_string());
    let mut diags = Diagnostics::default();
    let main_ast = carrot_syntax::parse(main_file, main, &mut diags);
    let lib_ast = carrot_syntax::parse(lib_file, LIB, &mut diags);
    assert!(!diags.has_errors());
    let packages = [
        Package {
            name: "app".to_string(),
            is_root: true,
            edition: Default::default(),
            deps: vec![("lib".to_string(), 1)],
            root_module: None,
            official: Vec::new(),
            library: crate::library::Library::No,
            content: None,
            link_libs: Vec::new(),
            modules: vec![Module { file: main_file, path: Vec::new(), ast: &main_ast }],
        },
        Package {
            name: "lib".to_string(),
            is_root: false,
            edition: Default::default(),
            deps: Vec::new(),
            root_module: Some(0),
            official: Vec::new(),
            library: crate::library::Library::No,
            content: None,
            link_libs: Vec::new(),
            modules: vec![Module { file: lib_file, path: vec!["lib".to_string()], ast: &lib_ast }],
        },
    ];
    let mut cache = CheckCache::disabled();
    let memory: Option<carrot_tir::MemoryCheck> = if lazy { Some(|_, _| {}) } else { None };
    let program =
        check_cached_with(&packages, 0, 0, EntryMode::Build, false, &sources, &mut diags, &mut cache, memory).unwrap();
    let names = program.functions.iter().map(|f| f.name.clone()).collect();
    let errors: Vec<String> = diags
        .iter()
        .filter(|d| d.severity == carrot_diag::Severity::Error)
        .map(|d| format!("{} {}:{} {}", d.code.0, d.span.lo, d.span.hi, d.message))
        .collect();
    (names, errors.join("\n"))
}

fn has(names: &[String], suffix: &str) -> bool {
    names.iter().any(|n| n.ends_with(suffix))
}

#[test]
fn a_named_method_is_created_and_an_unnamed_one_is_not() {
    let main = "use lib\n\nfn main() {\n    let h = lib.Holder<i32> { value: 1 }\n    let x = h.get()\n}\n";
    let (lazy, errors) = run(main, true);
    assert_eq!(errors, "");
    // `get` is called; `helper` is named by `get`'s body; `unused` is never named.
    assert!(has(&lazy, "Holder<i32>.get"), "{lazy:?}");
    assert!(has(&lazy, "Holder<i32>.helper"), "{lazy:?}");
    assert!(!has(&lazy, "Holder<i32>.unused"), "{lazy:?}");
    let (eager, errors) = run(main, false);
    assert_eq!(errors, "");
    assert!(has(&eager, "Holder<i32>.unused"), "{eager:?}");
}

#[test]
fn a_program_with_errors_gets_the_eager_diagnostics() {
    for main in [
        "use lib\n\nfn main() {\n    let h = lib.Holder<i32> { value: 1 }\n    let x = h.nope()\n}\n",
        "use lib\n\nfn main() {\n    let h = lib.Holder<i32> { value: 1 }\n    let x: bool = h.unused()\n}\n",
    ] {
        let (_, lazy) = run(main, true);
        let (_, eager) = run(main, false);
        assert!(!eager.is_empty(), "{main}");
        assert_eq!(lazy, eager, "{main}");
    }
}

#[test]
fn a_deferred_method_is_still_a_member() {
    // Calling the never-created method through a value created in the root package works like any other.
    let main =
        "use lib\n\nfn main() {\n    let h = lib.Holder<bool> { value: true }\n    let x: bool = h.unused()\n}\n";
    let (lazy, errors) = run(main, true);
    assert_eq!(errors, "");
    assert!(has(&lazy, "Holder<bool>.unused"), "{lazy:?}");
}
