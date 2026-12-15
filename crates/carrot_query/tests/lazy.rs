//! What an analysis takes out of the checked libraries (`spec/ctlib.md`, CL8 and CL12): the entries the program uses,
//! and not the rest of `std`.

use carrot_query::{Analysis, Db, Options};

const PROGRAM: &str = "fn main() {
    let words: List<String> = [\"a\".to_string()].to_list()
    for word in words.iter() {
        println(\"{word}\")
    }
}
";

/// The analysis of [`PROGRAM`] on the stored library: the first analysis of a run may have to build it, which reads
/// all of `std`.
fn analyzed() -> (Db, Analysis) {
    let analyze = || {
        let mut db = Db::from_files(&[("main.ct", PROGRAM)], Options::default()).expect("the package opens");
        let analysis = db.analyze().expect("not cancelled");
        assert!(analysis.diagnostics.is_empty(), "{}", analysis.diagnostics.render(db.sources()));
        (db, analysis)
    };
    analyze();
    analyze()
}

#[test]
fn a_program_reads_only_the_entries_it_uses() {
    let program = analyzed().1.program.expect("a clean program");
    let functions = (program.functions.made().count(), program.functions.len());
    let signatures = (program.signatures.made().count(), program.signatures.len());
    let structs = (program.structs.made().count(), program.structs.len());
    for (what, (made, all)) in [("functions", functions), ("signatures", signatures), ("structs", structs)] {
        assert!(made > 0 && all > 100, "{what}: {made} of {all}");
        assert!(made * 5 < all, "the program read {made} of the {all} {what} of its libraries");
    }
}

#[test]
fn a_module_nothing_names_stays_encoded() {
    let (sources, files) = analyzed().0.into_parts();
    let decoded: Vec<&str> =
        files.iter().filter(|(_, ast)| ast.is_decoded()).map(|(file, _)| sources.get(*file).path.as_str()).collect();
    assert!(files.len() > 50, "{} files", files.len());
    assert!(decoded.len() < 5, "decoded whole: {decoded:?}");
}
