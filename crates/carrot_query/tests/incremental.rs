//! What an edit makes the database redo (`spec/query.md`, QL5): counters for parsing and for checking bodies.

mod common;

use carrot_query::Db;
use common::*;

#[test]
fn the_first_analysis_checks_everything_and_reports_nothing() {
    let mut db = open();
    let analysis = db.analyze().unwrap();
    assert_eq!(render(&db, &analysis), "");
    assert!(analysis.program.is_some());
    let user = checked(&db);
    for name in ["main.main", "math.add", "math.mul", "main.total_area", "main.scaled", "report.describe"] {
        assert!(user.iter().any(|n| n == name), "`{name}` was not checked: {user:?}");
    }
    // The bodies of `std` come checked, from its library (`spec/ctlib.md`, CL11).
    assert_eq!(db.stats().bodies_checked.len(), user.len(), "{:?}", db.stats().bodies_checked);
}

#[test]
fn an_analysis_with_no_edit_checks_and_parses_nothing() {
    let mut db = open();
    db.analyze().unwrap();
    db.analyze().unwrap();
    assert!(db.stats().bodies_checked.is_empty(), "{:?}", db.stats().bodies_checked);
    assert!(db.stats().files_parsed.is_empty());
    assert!(db.stats().bodies_reparsed.is_empty());
    assert!(db.stats().bodies_reused > 10, "{}", db.stats().bodies_reused);
}

#[test]
fn editing_a_function_body_rechecks_only_that_function() {
    let mut db = open();
    db.analyze().unwrap();
    // `add` is called by `total_area` in another file; its signature is unchanged, so only its body is redone.
    db.set_file("math.ct", &replace(MATH, "a + b", "a + b + 0"));
    let analysis = db.analyze().unwrap();
    assert_eq!(render(&db, &analysis), "");
    assert_eq!(checked(&db), ["math.add"]);
    // The file was updated by reparsing the body, not parsed again.
    assert!(db.stats().files_parsed.is_empty(), "{:?}", db.stats().files_parsed);
    assert_eq!(db.stats().bodies_reparsed, ["math.ct"]);
}

#[test]
fn a_body_edit_moves_the_functions_after_it_without_checking_them() {
    let mut db = open();
    db.analyze().unwrap();
    // A longer body, with extra lines: `mul` comes after `add` in the file and its position changes.
    db.set_file("math.ct", &replace(MATH, "a + b", "let sum = a + b\n    let again = sum + 0\n    again"));
    let analysis = db.analyze().unwrap();
    assert_eq!(render(&db, &analysis), "");
    assert_eq!(checked(&db), ["math.add"]);
}

#[test]
fn a_new_error_in_a_body_is_reported_at_its_new_position_and_only_then() {
    let mut db = open();
    db.analyze().unwrap();
    db.set_file("math.ct", &replace(MATH, "a * b", "\n\n    a * \"two\""));
    let analysis = db.analyze().unwrap();
    assert_eq!(checked(&db), ["math.mul"]);
    let text = render(&db, &analysis);
    assert!(text.contains("math.ct:8:9: error[E0003]"), "{text}");
    // Fixing it brings the diagnostics back to none, again checking only that body.
    db.set_file("math.ct", MATH);
    let analysis = db.analyze().unwrap();
    assert_eq!(render(&db, &analysis), "");
    assert_eq!(checked(&db), ["math.mul"]);
}

#[test]
fn a_diagnostic_in_an_untouched_function_follows_it_when_an_earlier_body_changes() {
    // `mul` has an error; editing `add` above it moves `mul` but does not change it, so its cached diagnostic
    // must move with it.
    let broken = replace(MATH, "a * b", "a * \"two\"");
    let mut db = Db::from_files(
        &[("main.ct", MAIN), ("math.ct", &broken), ("geometry/shapes.ct", SHAPES), ("report.ct", REPORT)],
        Default::default(),
    )
    .unwrap();
    let first = db.analyze().unwrap();
    assert!(render(&db, &first).contains("math.ct:6:9: error[E0003]"), "{}", render(&db, &first));
    db.set_file("math.ct", &replace(&broken, "a + b", "a + b\n"));
    let second = db.analyze().unwrap();
    assert_eq!(checked(&db), ["math.add"]);
    assert!(render(&db, &second).contains("math.ct:7:9: error[E0003]"), "{}", render(&db, &second));
}

#[test]
fn editing_a_signature_rechecks_its_callers() {
    let mut db = open();
    db.analyze().unwrap();
    db.set_file("math.ct", &replace(MATH, "fn mul(a: i32, b: i32): i32 {", "fn mul(a: i32, b: i32, c: i32): i32 {"));
    let analysis = db.analyze().unwrap();
    // The caller now passes the wrong number of arguments.
    assert!(render(&db, &analysis).contains("main.ct:10:5: error[E0004]"), "{}", render(&db, &analysis));
    let user = checked(&db);
    for name in ["math.mul", "main.scaled"] {
        assert!(user.iter().any(|n| n == name), "`{name}` was not rechecked: {user:?}");
    }
}

#[test]
fn adding_an_item_rechecks_what_can_see_it() {
    let mut db = open();
    db.analyze().unwrap();
    db.set_file("math.ct", &format!("{MATH}\nfn sub(a: i32, b: i32): i32 {{\n    a - b\n}}\n"));
    let analysis = db.analyze().unwrap();
    assert_eq!(render(&db, &analysis), "");
    let user = checked(&db);
    assert!(user.iter().any(|n| n == "math.sub"), "{user:?}");
    assert!(user.iter().any(|n| n == "main.main"), "{user:?}");
}

#[test]
fn a_syntax_error_reports_and_still_checks_the_other_modules() {
    let mut db = open();
    db.analyze().unwrap();
    db.set_file("math.ct", &replace(MATH, "a + b", "a + "));
    let analysis = db.analyze().unwrap();
    // The program is not returned, because the broken file's tree is partial (spec/check.md, CK4).
    assert!(analysis.program.is_none());
    assert!(render(&db, &analysis).contains("math.ct:"), "{}", render(&db, &analysis));
    // The other modules are checked too, without the cache: their answers of the partial program are not stored.
    assert!(checked(&db).iter().any(|n| n == "main.main"), "{:?}", checked(&db));
    // Fixing it again costs one body: the answers of the last good program were kept.
    db.set_file("math.ct", MATH);
    let analysis = db.analyze().unwrap();
    assert_eq!(render(&db, &analysis), "");
    assert_eq!(checked(&db), ["math.add"]);
}

/// The memory checks of the functions the last analysis checked from scratch that the fixture wrote, sorted.
fn memory_checked(db: &Db) -> Vec<String> {
    let mut names: Vec<String> = db.stats().memory_checked.iter().filter(|n| !n.starts_with("std.")).cloned().collect();
    names.sort();
    names
}

#[test]
fn a_body_edit_runs_the_memory_checks_of_that_body_only() {
    let mut db = open();
    db.analyze().unwrap();
    assert!(memory_checked(&db).contains(&"main.main".to_string()), "{:?}", memory_checked(&db));
    db.set_file("math.ct", &replace(MATH, "a + b", "a + b + 0"));
    let analysis = db.analyze().unwrap();
    assert_eq!(render(&db, &analysis), "");
    assert_eq!(memory_checked(&db), ["math.add"]);
    assert!(db.stats().memory_reused > 5, "{}", db.stats().memory_reused);
    // Nothing changed since: every body's checks are reused.
    db.analyze().unwrap();
    assert!(db.stats().memory_checked.is_empty(), "{:?}", db.stats().memory_checked);
}

/// `first` returns a view of its first argument; the edit makes it return the second, which `keep` takes from a
/// local of an inner block.
const ORIGINS: &str = "fn first(a: &i32, b: &i32): &i32 {
    a
}

fn keep(): i32 {
    let x = 1
    let r = {
        let y = 2
        first(&x, &y)
    }
    *r
}

fn main() {
    let v = keep()
}
";

#[test]
fn a_callee_whose_return_origin_changes_rechecks_its_unchanged_callers() {
    let mut db = standalone(&[("main.ct", ORIGINS)]);
    let analysis = db.analyze().unwrap();
    assert_eq!(render(&db, &analysis), "");
    let edited = replace(ORIGINS, "    a\n", "    b\n");
    db.set_file("main.ct", &edited);
    let analysis = db.analyze().unwrap();
    // Only `first`'s body changed, but `keep` reads its summary, which did: `keep` is checked again and reports.
    assert_eq!(checked(&db), ["main.first"]);
    assert_eq!(memory_checked(&db), ["main.first", "main.keep"]);
    let report = render(&db, &analysis);
    assert!(report.contains("E0123"), "{report}");
    let fresh_db = standalone(&[("main.ct", &edited)]);
    assert_eq!(report, render(&fresh_db, &fresh(&edited)));
    // And back: the error goes away with the change that made it.
    db.set_file("main.ct", ORIGINS);
    let analysis = db.analyze().unwrap();
    assert_eq!(render(&db, &analysis), "");
}

/// The analysis of a fresh database of one file.
fn fresh(text: &str) -> carrot_query::Analysis {
    standalone(&[("main.ct", text)]).analyze().unwrap()
}

#[test]
fn a_memory_error_in_an_untouched_function_is_reported_again_at_its_new_position() {
    let text = "fn grow(n: i32): i32 {
    n + 1
}

fn lose(): i32 {
    let s = \"text\".to_string()
    let t = s
    s.len() as i32
}

fn main() {
    let v = grow(1) + lose()
}
";
    let mut db = Db::from_files(&[("main.ct", text)], carrot_query::Options::default()).unwrap();
    let analysis = db.analyze().unwrap();
    let before = render(&db, &analysis);
    assert!(before.contains("E0100"), "{before}");
    let edited = replace(text, "n + 1", "let m = n\n    m + 1");
    db.set_file("main.ct", &edited);
    let analysis = db.analyze().unwrap();
    // `lose` moved down a line; its move error comes from the memo, at its new place.
    assert_eq!(memory_checked(&db), ["main.grow"]);
    let after = render(&db, &analysis);
    let mut fresh = Db::from_files(&[("main.ct", edited.as_str())], carrot_query::Options::default()).unwrap();
    let fresh_analysis = fresh.analyze().unwrap();
    assert_eq!(after, render(&fresh, &fresh_analysis));
    assert_ne!(after, before);
}
