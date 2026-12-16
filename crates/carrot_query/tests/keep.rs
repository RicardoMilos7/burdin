//! What a process finds of the work of the one before it (`spec/query.md`, QL13). Each `Db` here stands for one run of
//! the compiler: it analyzes once, and the file is all the next one gets.

mod common;

use carrot_query::{Db, Options};
use common::*;
use std::path::{Path, PathBuf};

/// A directory of one test, removed when the test ends.
struct Dir(PathBuf);

impl Dir {
    fn new(test: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("carrot-keep-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn file(&self) -> PathBuf {
        self.0.join("app.ctincr")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn options(file: &Path) -> Options {
    Options { keep_in: Some(file.to_path_buf()), ..Options::default() }
}

/// One run over `files`: the database after its analysis, and its diagnostics. They must be the ones of a run that
/// keeps nothing.
fn run(files: &[(&str, &str)], options: Options) -> (Db, String) {
    let mut db = Db::from_files(files, options.clone()).unwrap();
    let analysis = db.analyze().unwrap();
    let text = render(&db, &analysis);
    let mut fresh = Db::from_files(files, Options { keep_in: None, no_cache: false, ..options }).unwrap();
    let analysis = fresh.analyze().unwrap();
    assert_eq!(text, render(&fresh, &analysis));
    (db, text)
}

/// The fixture with `math.ct` replaced.
fn with_math(text: &str) -> Vec<(&str, &str)> {
    files().into_iter().map(|(path, old)| (path, if path == "math.ct" { text } else { old })).collect()
}

#[test]
fn a_run_with_no_edit_checks_and_parses_nothing() {
    let dir = Dir::new("same");
    run(&files(), options(&dir.file()));
    let before = std::fs::metadata(dir.file()).unwrap().modified().unwrap();
    let (db, _) = run(&files(), options(&dir.file()));
    assert!(db.stats().files_parsed.is_empty(), "{:?}", db.stats().files_parsed);
    assert!(db.stats().bodies_checked.is_empty(), "{:?}", db.stats().bodies_checked);
    assert!(db.stats().memory_checked.is_empty(), "{:?}", db.stats().memory_checked);
    // With nothing new to keep, the file is left alone.
    assert_eq!(std::fs::metadata(dir.file()).unwrap().modified().unwrap(), before);
}

#[test]
fn an_edited_body_is_the_only_one_checked_by_every_run_after_it() {
    let dir = Dir::new("edit");
    run(&files(), options(&dir.file()));
    // Each edit changes the length of `add`, so `mul`, which follows it, moves, and its records with it.
    for body in ["0 + a + b", "let x = a\n    let y = b\n\n    x + y", "b + a"] {
        let text = replace(MATH, "a + b", body);
        let (db, diagnostics) = run(&with_math(&text), options(&dir.file()));
        assert_eq!(diagnostics, "");
        assert_eq!(db.stats().files_parsed, ["math.ct"]);
        assert_eq!(checked(&db), ["math.add"]);
        assert_eq!(db.stats().memory_checked, ["math.add"]);
    }
}

#[test]
fn a_diagnostic_is_reported_by_every_run_where_the_text_is_now() {
    let dir = Dir::new("diagnostics");
    let broken = replace(MATH, "a * b", "a * \"two\"");
    let (_, first) = run(&with_math(&broken), options(&dir.file()));
    assert!(first.contains("error[E0003]"), "{first}");
    let moved = replace(&broken, "a + b", "\n\n\n    a + b");
    let (db, second) = run(&with_math(&moved), options(&dir.file()));
    assert!(second.contains("error[E0003]") && second != first, "{second}");
    assert_eq!(checked(&db), ["math.add"]);
    let (_, fixed) = run(&files(), options(&dir.file()));
    assert_eq!(fixed, "");
}

#[test]
fn a_syntax_error_leaves_what_was_kept_for_the_run_that_fixes_it() {
    let dir = Dir::new("syntax");
    run(&files(), options(&dir.file()));
    let kept = std::fs::read(dir.file()).unwrap();
    let (_, text) = run(&with_math(&replace(MATH, "a + b", "a + + (")), options(&dir.file()));
    assert!(text.contains("error["), "{text}");
    assert_eq!(std::fs::read(dir.file()).unwrap(), kept);
    let (db, _) = run(&files(), options(&dir.file()));
    assert!(checked(&db).is_empty(), "{:?}", checked(&db));
}

#[test]
fn a_changed_declaration_checks_the_bodies_again_and_keeps_the_trees() {
    let dir = Dir::new("declaration");
    run(&files(), options(&dir.file()));
    let text = format!("{MATH}\nfn more(): i32 {{ 1 }}\n");
    let (db, diagnostics) = run(&with_math(&text), options(&dir.file()));
    assert_eq!(diagnostics, "");
    assert_eq!(db.stats().files_parsed, ["math.ct"]);
    assert!(checked(&db).iter().any(|name| name == "main.main"));
}

#[test]
fn a_new_file_moves_the_others_and_keeps_their_trees() {
    let dir = Dir::new("file");
    run(&files(), options(&dir.file()));
    let mut more = vec![("a_first.ct", "fn one(): i32 {\n    1\n}\n")];
    more.extend(files());
    let (db, diagnostics) = run(&more, options(&dir.file()));
    assert_eq!(diagnostics, "");
    assert_eq!(db.stats().files_parsed, ["a_first.ct"]);
    let (db, _) = run(&more, options(&dir.file()));
    assert!(checked(&db).is_empty(), "{:?}", checked(&db));
}

#[test]
fn other_options_share_nothing() {
    let dir = Dir::new("options");
    run(&files(), options(&dir.file()));
    let (db, _) = run(&files(), Options { release: true, ..options(&dir.file()) });
    assert!(checked(&db).iter().any(|name| name == "main.main"));
}

#[test]
fn a_damaged_file_is_no_file() {
    let dir = Dir::new("damage");
    run(&files(), options(&dir.file()));
    let whole = std::fs::read(dir.file()).unwrap();
    let mut flipped = whole.clone();
    let middle = flipped.len() / 2;
    flipped[middle] ^= 0x40;
    for bytes in [&[][..], &whole[..12], &whole[..whole.len() - 1], &flipped] {
        std::fs::write(dir.file(), bytes).unwrap();
        let (db, _) = run(&files(), options(&dir.file()));
        assert!(checked(&db).iter().any(|name| name == "main.main"));
        // The run wrote a whole one again.
        let (db, _) = run(&files(), options(&dir.file()));
        assert!(checked(&db).is_empty());
    }
}

#[test]
fn a_directory_that_cannot_be_written_is_not_an_error() {
    let dir = Dir::new("readonly");
    // A file where the directory should be.
    std::fs::write(dir.0.join("blocked"), "").unwrap();
    run(&files(), options(&dir.0.join("blocked").join("app.ctincr")));
}

#[test]
fn a_body_is_checked_again_when_a_file_it_embeds_changes() {
    let dir = Dir::new("embed");
    let src = dir.0.join("main.ct");
    let text = "fn note(): str {\n    embed(\"note.txt\")\n}\n\nfn main() {\n    println(note())\n}\n";
    std::fs::write(&src, text).unwrap();
    let note = dir.0.join("note.txt");
    let analyze = || {
        let mut db = Db::open(&src, options(&dir.file())).unwrap();
        let analysis = db.analyze().unwrap();
        let program = format!("{:?}", analysis.program);
        (checked(&db), render(&db, &analysis), program)
    };
    std::fs::write(&note, "first note").unwrap();
    analyze();
    let (bodies, _, program) = analyze();
    assert!(bodies.is_empty(), "{bodies:?}");
    assert!(program.contains("first note"));
    assert!(program.contains("note.txt"), "the file is still an input of the build");
    std::fs::write(&note, "other note").unwrap();
    let (bodies, _, program) = analyze();
    assert_eq!(bodies, ["note"]);
    assert!(program.contains("other note") && !program.contains("first note"));
    // A file that is gone is an error each time, and back again is not.
    std::fs::remove_file(&note).unwrap();
    for _ in 0..2 {
        let (_, diagnostics, _) = analyze();
        assert!(diagnostics.contains("note.txt"), "{diagnostics}");
    }
    std::fs::write(&note, "first note").unwrap();
    let (_, diagnostics, program) = analyze();
    assert_eq!(diagnostics, "");
    assert!(program.contains("first note"));
}

#[test]
fn an_error_in_an_instance_stays_at_the_call_that_makes_it() {
    let dir = Dir::new("calls");
    let text = "struct User {\n    id: i32,\n}\n\nfn get<T, const F: str>(x: T): T.field<F> {\n    x.{F}\n}\n\n\
                fn before(): i32 {\n    1\n}\n\nfn main() {\n    let _ = get<User, \"nope\">(User { id: before() })\n}\n";
    for text in [text.to_string(), text.to_string(), replace(text, "    1\n", "    let a = 1\n    a\n")] {
        let mut lines = text.lines().zip(1..);
        let call = lines.find(|(line, _)| line.contains("nope")).unwrap().1;
        let (_, diagnostics) = run(&[("main.ct", &text)], options(&dir.file()));
        assert!(diagnostics.contains(&format!("main.ct:{call}:")), "{diagnostics}");
    }
}
