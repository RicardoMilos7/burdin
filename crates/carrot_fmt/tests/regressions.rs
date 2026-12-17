//! Inputs the fuzzer found (issue #462), kept as plain tests: each one used to produce an internal error or a layout
//! that changed when it was formatted again. Every input must format, and the result must be a fixed point.

use carrot_fmt::{Options, format_source};

fn format(src: &str) -> String {
    let options = Options::default();
    let once = format_source(src, &options).unwrap_or_else(|e| panic!("{e}\n{src}"));
    let twice = format_source(&once, &options).expect("the output formats again");
    assert_eq!(once, twice, "not a fixed point");
    once
}

#[test]
fn a_parenthesized_type_never_gains_a_comma() {
    // `(T)` is `T`; `(T,)` would be a tuple.
    let out = format("fn main() {\n    let d: (// comment\n((((i32))))) = a\n}\n");
    assert!(!out.contains(",\n"), "{out}");
    assert!(out.contains("// comment"));
}

#[test]
fn a_tuple_field_of_an_integer_is_not_read_as_a_float() {
    let out = format("fn main() {\n    let a = 1.\n        2\n}\n");
    assert!(!out.contains("1.2"), "{out}");
}

#[test]
fn chained_tuple_field_access_stays_on_one_line() {
    // Issue #1248: `x.1.0` is a chained tuple field access, not an integer literal followed by `.0`.
    let out = format(
        "fn main() {\n    let p = xs.iter().enumerate().fold(1, |acc: i32, x: (usize, (i32, i32))| acc * x.1.0)\n}\n",
    );
    assert!(out.contains("x.1.0"), "{out}");
    assert!(!out.contains("x.1.\n"), "{out}");
}

#[test]
fn comments_after_a_priv_keyword_stay_separate_comments() {
    let out = format("priv// a\n// b\n// c\nfn f() {}\n");
    for c in ["// a", "// b", "// c"] {
        assert_eq!(out.matches(c).count(), 1, "{out}");
    }
    assert!(out.lines().all(|l| l.matches("//").count() <= 1), "two line comments share a line:\n{out}");
}

#[test]
fn two_trailing_line_comments_do_not_merge() {
    let out = format("fn main() {\n    it.next( // one\n) // two\n}\n");
    assert!(out.lines().all(|l| l.matches("//").count() <= 1), "{out}");
    assert!(out.contains("// one") && out.contains("// two"));
}

#[test]
fn an_own_line_comment_between_equals_and_the_value_settles() {
    let out = format("fn main() {\n    let total =\n        // note\n        b\n}\n");
    assert!(out.contains("// note"));
}

#[test]
fn a_comment_after_a_dot_settles() {
    let out = format("fn main() {\n    comment.\n\n/// Adds\n    total\n}\n");
    assert!(out.contains("/// Adds"));
}

#[test]
fn an_inline_block_comment_before_code_stays_inline() {
    let out = format("fn main() {\n    f(1,\n      2, /* b */ 3)\n}\n");
    assert!(out.contains("/* b */ 3"), "{out}");
}

#[test]
fn doc_blocks_in_unusual_runs_keep_their_text() {
    let out = format("/// ```\n/// not closed\nfn f() {}\n\n/// ```bur0din\n/// let   x\n/// ```\nfn g() {}\n");
    assert!(out.contains("/// not closed"));
    assert!(out.contains("/// let   x"), "{out}");
}

#[test]
fn an_inline_snapshot_keeps_its_marker_against_the_literal() {
    // `@"..."` is the inline snapshot of `assert_snapshot` (spec/test-runner.md, SN4); a block-form literal keeps
    // its text when the call is reflowed.
    let out = format("test \"t\" {\n    assert_snapshot(x, @ \"[]\")\n}\n");
    assert!(out.contains("assert_snapshot(x, @\"[]\")"), "{out}");
    let block = "test \"t\" {\n    assert_snapshot(a_long_value_name, display: true, @r#\"\n        one\n        two\n        \"#)\n}\n";
    let out = format(block);
    assert!(out.contains("@r#\"\n        one\n        two\n        \"#"), "{out}");
}

#[test]
fn a_fuzz_target_keeps_its_signature_and_body() {
    // `fuzz name(data: [u8]) { ... }` is an item of its own (`spec/fuzz.md`, FZ1), not a call of a function named
    // `fuzz`.
    let out = format("fuzz parse( data : [u8] ){\nlet n=data.len()\n}\nfn main() {}\n");
    assert_eq!(out, "fuzz parse(data: [u8]) {\n    let n = data.len()\n}\nfn main() {}\n");
}

#[test]
fn a_type_pattern_of_a_match_arm_keeps_its_colon() {
    // `name: T` and `_: T` are the type patterns of an `any` scrutinee (spec/existentials.md, AN15).
    let out = format(
        "fn f(own s: any Shape) {\n    match s {\n        c : Circle => 1,\n        _:Square => 2,\n        other => 3,\n    }\n}\n",
    );
    assert!(out.contains("c: Circle => 1,") && out.contains("_: Square => 2,"), "{out}");
}

#[test]
fn a_field_after_a_break_label_stays_on_its_own_line() {
    // `break 'a .5` on one line would give the `break` a target-typed value (`.5`), a different program.
    let out = format("fn main() {\n    'a: loop {\n        break 'a\n.5\n    }\n}\n");
    assert!(out.contains("break 'a\n"), "{out}");
}

#[test]
fn format_range_preserves_trailing_newlines_and_whitespace_outside_units() {
    let src = "fn main() {\n    let x = 1\n}\n\n";
    let out = carrot_fmt::format_range(src, 0, src.len(), &carrot_fmt::Options::default()).unwrap();
    assert_eq!(out, src);

    let blank = "\n\n";
    let out_blank = carrot_fmt::format_range(blank, 0, 1, &carrot_fmt::Options::default()).unwrap();
    assert_eq!(out_blank, blank);
}

#[test]
fn fmt_skip_and_off_on_regions_are_preserved_and_work_with_ranges() {
    let input = include_str!("../../../tests/fmt/fmt_skip.input");
    let golden = include_str!("../../../tests/fmt/fmt_skip.golden");
    let out = format(input);
    assert_eq!(out, golden);
    assert_eq!(format(&out), golden);

    // A range overlapping a `// fmt: off` region keeps the region verbatim.
    let off_start = input.find("// fmt: off").unwrap();
    let range_out = carrot_fmt::format_range(input, off_start, off_start + 30, &Options::default()).unwrap();
    assert_eq!(range_out, input);

    // Unclosed `// fmt: off` at end of block and at end of file.
    let unclosed = "fn main() {\n    // fmt: off\n    let  x = 1\n    // trailing\n}\n\n// fmt: off\nfn  g( ) { 2 }\n";
    let unclosed_out = format(unclosed);
    assert_eq!(unclosed_out, unclosed);
}

#[test]
fn comment_positions_settle_on_the_first_pass() {
    let input = include_str!("../../../tests/fmt/comment_positions.input");
    let golden = include_str!("../../../tests/fmt/comment_positions.golden");
    let first_pass = carrot_fmt::format_unverified(input, &Options::default()).unwrap();
    assert_eq!(first_pass, golden);
    assert_eq!(format(input), golden);
}

#[test]
fn style_review_cases_format_cleanly() {
    let input = include_str!("../../../tests/fmt/style_review.input");
    let golden = include_str!("../../../tests/fmt/style_review.golden");
    assert_eq!(format(input), golden);
}

#[test]
fn format_range_formats_statements_and_impl_members_in_context() {
    let src =
        "fn main() {\n    let  a=1\n    let  b=2\n}\n\nPoint {\n    fn  x(self){self.x}\n    fn  y(self){self.y}\n}\n";
    let lo = src.find("let  b=2").unwrap();
    let hi = lo + "let  b=2".len();
    let out = carrot_fmt::format_range(src, lo, hi, &Options::default()).unwrap();
    assert_eq!(
        out,
        "fn main() {\n    let  a=1\n    let b = 2\n}\n\nPoint {\n    fn  x(self){self.x}\n    fn  y(self){self.y}\n}\n"
    );
    let edit = carrot_fmt::format_range_edits(src, lo, hi, &Options::default()).unwrap().unwrap();
    assert_eq!(&src[edit.start..edit.end], " b=");
    assert_eq!(edit.text, "b = ");

    // Inside an impl block, selecting a method header formats only that method at 4-space indent.
    let m_lo = src.find("fn  y").unwrap();
    let m_out = carrot_fmt::format_range(src, m_lo, m_lo + 4, &Options::default()).unwrap();
    assert_eq!(
        m_out,
        "fn main() {\n    let  a=1\n    let  b=2\n}\n\nPoint {\n    fn  x(self){self.x}\n    fn y(self) {\n        self.y\n    }\n}\n"
    );
}

#[test]
fn format_partial_formats_valid_items_around_a_syntax_error() {
    let src = "fn  before( ){1}\n\nfn  broken( {\n\nfn  after( ){2}\n";
    let Err(carrot_fmt::PartialFormat::Syntax { diags, output }) = carrot_fmt::format_partial(src, &Options::default())
    else {
        panic!("expected syntax error");
    };
    assert!(diags.has_errors());
    assert_eq!(output.as_deref(), Some("fn before() {\n    1\n}\n\nfn  broken( {\n\nfn after() {\n    2\n}\n"));
}

#[test]
fn annotations_format_and_merge() {
    let src = "\
annotation Rename on struct,field{name:str}
annotation Skip on field

#[Table(\"users\")]
#[Rename(\"user\")]
struct User {
    #[Rename( \"id\" )] id: u64
    #[Skip] #[Count] cache: i64
}

enum Color {
    Red
    #[Rename(\"verde\")]
    Green
}
";
    let expected = "\
annotation Rename on struct, field {
    name: str,
}
annotation Skip on field

#[Table(\"users\"), Rename(\"user\")]
struct User {
    #[Rename(\"id\")] id: u64,
    #[Skip, Count] cache: i64,
}

enum Color {
    Red,
    #[Rename(\"verde\")] Green,
}
";
    let once = format(src);
    assert_eq!(once, expected);
    let twice = format(&once);
    assert_eq!(twice, expected);
}

#[test]
fn module_docs_stay_above_sorted_imports() {
    // #1566: the leading header belongs to the module, not to the formerly first import.
    for (input, expected) in [
        (
            "//! Rendering.\n//! Second line.\n\npriv use std.time.Instant\npriv use std.mem\n",
            "//! Rendering.\n//! Second line.\n\npriv use std.mem\npriv use std.time.Instant\n",
        ),
        ("//! Rendering.\nuse z\nuse a\n", "//! Rendering.\nuse a\nuse z\n"),
        (
            "// Module overview.\n\n// This belongs to z.\nuse z\nuse a\n",
            "// Module overview.\n\nuse a\n// This belongs to z.\nuse z\n",
        ),
        (
            "\r\n//! Rendering.\r\n\r\nuse z.{c}\r\nuse a\r\nuse z.{b}\r\n",
            "//! Rendering.\r\n\r\nuse a\r\nuse z.{b, c}\r\n",
        ),
    ] {
        let formatted = format(input);
        assert_eq!(formatted, expected);
        let docs = |source: &str| carrot_syntax::docs::module_docs(carrot_diag::FileId(0), source).map(|d| d.text);
        assert_eq!(docs(&formatted), docs(input));
    }
}

#[test]
fn ordinary_import_comments_still_travel_with_their_declaration() {
    let source = "// About z.\nuse z\nuse a\n";
    assert_eq!(format(source), "use a\n// About z.\nuse z\n");
    let skip = "//! Overview.\n// fmt: skip\nuse    z\nuse a\n";
    assert_eq!(format(skip), skip);
}

#[test]
fn partial_format_keeps_module_docs_before_valid_imports() {
    let src = "//! Overview.\n\nuse z\nuse a\n\nfn  broken( {\n";
    let Err(carrot_fmt::PartialFormat::Syntax { output, .. }) = carrot_fmt::format_partial(src, &Options::default())
    else {
        panic!("expected syntax error");
    };
    assert_eq!(output.as_deref(), Some("//! Overview.\n\nuse a\nuse z\n\nfn  broken( {\n"));
}
