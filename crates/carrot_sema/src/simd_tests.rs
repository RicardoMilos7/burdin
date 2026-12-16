//! End-to-end front-end validation of the SIMD intrinsic boundary, without LLVM or std.

use crate::{EntryMode, Module, Package};
use carrot_diag::{Diagnostics, SourceMap};

fn errors(source: &str) -> Vec<String> {
    let mut sources = SourceMap::default();
    let file = sources.add("simd.ct".into(), source.into());
    let mut diags = Diagnostics::default();
    let ast = carrot_syntax::parse(file, source, &mut diags);
    let packages = [Package {
        name: "simd_boundary".into(),
        is_root: true,
        edition: Default::default(),
        deps: vec![],
        root_module: None,
        official: vec![],
        library: crate::library::Library::No,
        content: None,
        link_libs: vec![],
        modules: vec![Module { file, path: vec![], ast: &ast }],
    }];
    crate::check(&packages, 0, 0, EntryMode::Build, false, &sources, &mut diags);
    diags
        .iter()
        .filter(|d| d.severity == carrot_diag::Severity::Error)
        .map(|d| format!("{} {}", d.code.0, d.message))
        .collect()
}

#[test]
fn numeric_arrays_lower_without_a_library_type_or_global_signature() {
    for source in [
        "fn main() { let _v = __simd_add([1; 4], [2; 4]) }",
        "fn main() { let _v: [f64; 4] = __simd_cast([1; 4]) }",
        "fn main() { let _v = __simd_select([true; 4], [1; 4], [2; 4]) }",
    ] {
        assert!(errors(source).is_empty(), "{source}: {:?}", errors(source));
    }
}

#[test]
fn invalid_shapes_and_domains_report_registered_errors() {
    for expression in [
        "__simd_add([1; 3], [2; 3])",
        "__simd_add([1; 0], [2; 0])",
        "__simd_add([1; 128], [2; 128])",
        "__simd_add([true; 4], [false; 4])",
        "__simd_add([1 as i128; 4], [2 as i128; 4])",
        "__simd_sqrt([1; 4])",
        "__simd_select([true; 2], [1; 4], [2; 4])",
        "__simd_add([1; 4], [2; 8])",
    ] {
        let found = errors(&format!("fn main() {{ let _v = {expression} }}"));
        assert!(found.iter().any(|e| e.starts_with("E0003")), "{expression}: {found:?}");
    }
}
