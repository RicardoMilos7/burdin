//! Packages the standard library as `std.ctlib` (`spec/ctlib.md`, CL10), which `package.rs` embeds.
//!
//! The library holds the source of every module in `std_modules.rs`, its syntax tree (so a build decodes the tree
//! instead of parsing the text, CL7), the index of what each module declares, and the package's hashes. Building it here means the compiler never indexes `std` at run time, and the embedded
//! library always matches the sources the compiler was built from. The output is deterministic, so a release build
//! stays reproducible.

include!("std_modules.rs");

fn main() {
    println!("cargo:rerun-if-env-changed=CARROT_VERSION");
    let version = std::env::var("CARROT_VERSION")
        .ok()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| std::env::var("CARGO_PKG_VERSION").expect("cargo sets CARGO_PKG_VERSION"));
    println!("cargo:rustc-env=CARROT_QUERY_COMPILER_VERSION={version}");

    let manifest_dir = std::path::PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets it"));
    let std_src = manifest_dir.join("../../std/src");
    println!("cargo:rerun-if-changed=std_modules.rs");
    let mut modules = Vec::with_capacity(STD_MODULES.len());
    for name in STD_MODULES {
        let path = std_src.join(format!("{name}.ct"));
        println!("cargo:rerun-if-changed={}", path.display());
        let source = std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        // A module that does not parse cleanly (a warning included) keeps only its source: the compiler parses it and
        // reports what the parser says, as for any other file.
        let mut diags = carrot_diag::Diagnostics::default();
        let ast = carrot_syntax::parse(carrot_diag::FileId(0), &source, &mut diags);
        let syntax = diags.is_empty().then(|| carrot_ctlib::ast_codec::encode_file(carrot_diag::FileId(0), &ast));
        let path = vec![name.to_string()];
        let visibility = carrot_ctlib::Visibility::std_module(&path);
        let mut module = carrot_ctlib::index_module_with(path, format!("<std>/{name}.ct"), source, visibility);
        module.syntax = syntax;
        modules.push(module);
    }
    let (interface_hash, implementation_hash) = carrot_ctlib::package_hashes(&modules);
    let library = carrot_ctlib::LibraryData {
        name: "std".to_string(),
        // `std/carrot.toml` says the same: the library is written in the forms of edition 2027 (#1270).
        edition: "2027".to_string(),
        root_module: None,
        key: format!("std {}", std::env::var("CARGO_PKG_VERSION").expect("cargo sets it")),
        interface_hash,
        implementation_hash,
        modules,
        extra: Vec::new(),
    };
    let bytes = carrot_ctlib::format::write(&library);
    // A library the compiler cannot open must fail the build, not the first program it compiles.
    carrot_ctlib::Library::open(&bytes).expect("the standard library's ctlib opens");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets it")).join("std.ctlib");
    std::fs::write(&out, &bytes).unwrap_or_else(|e| panic!("cannot write {}: {e}", out.display()));
}
