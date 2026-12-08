//! Completion, hover, and navigation on values whose type is a generic parameter with interface bounds (issue #1134;
//! `spec/lsp.md`, LS11-LS13). The analysis types a generic body as one of its instances, so `x` with `x: T` would show
//! `Dog`'s fields and `Dog`'s methods; these tests pin that the bounds answer instead: the methods they declare, the
//! default ones, those of the interfaces they require, and the ones the compiler provides through them.

mod common;

use burdin_lsp::json::Json;
use common::*;

struct Session {
    client: Client,
    uri: String,
    text: String,
    version: i64,
}

/// The `bounds` fixture's `main.bd`, open and analyzed without errors.
fn open() -> Session {
    let root = fixture("bounds");
    let mut client = Client::with(&[&root], default_caps(), Json::Null);
    let (uri, text) = client.open(&root.join("src/main.bd"));
    let diagnostics = client.diagnostics(&uri, |_| true);
    let errors: Vec<String> =
        diagnostics.iter().filter(|d| d.get("severity").as_i64() == Some(1)).map(Json::to_text).collect();
    assert!(errors.is_empty(), "{errors:?}");
    Session { client, uri, text, version: 1 }
}

impl Session {
    fn edit(&mut self, text: &str) {
        self.version += 1;
        self.client.change(&self.uri, self.version, text);
        self.text = text.to_string();
    }

    /// The labels completion offers at the first `needle`, `delta` bytes in.
    fn complete(&mut self, needle: &str, delta: usize) -> Vec<String> {
        let params = self.client.at(&self.uri, &self.text, needle, 0, delta);
        let items = self.client.call("textDocument/completion", params);
        items.get("items").as_array().iter().map(|i| i.get("label").as_str().unwrap().to_string()).collect()
    }

    /// The hover's markdown at the first `needle`, `delta` bytes in.
    fn hover(&mut self, needle: &str, delta: usize) -> String {
        let params = self.client.at(&self.uri, &self.text, needle, 0, delta);
        let hover = self.client.call("textDocument/hover", params);
        hover
            .at(&["contents", "value"])
            .as_str()
            .unwrap_or_else(|| panic!("no hover at {needle}: {hover:?}"))
            .to_string()
    }

    /// The line of the definition of the name at the first `needle`, `delta` bytes in.
    fn definition_line(&mut self, needle: &str, delta: usize) -> String {
        let params = self.client.at(&self.uri, &self.text, needle, 0, delta);
        let found = self.client.call("textDocument/definition", params);
        let location = match found.as_array() {
            [] => &found,
            [first, ..] => first,
        };
        let (line, _) = line_char(location.at(&["range", "start"]));
        self.text.lines().nth(line as usize).unwrap_or_default().trim().to_string()
    }
}

fn assert_offers(labels: &[String], names: &[&str], what: &str) {
    for name in names {
        assert!(labels.iter().any(|l| l == name), "{what}: `{name}` missing: {labels:?}");
    }
}

fn assert_withholds(labels: &[String], names: &[&str], what: &str) {
    for name in names {
        assert!(!labels.iter().any(|l| l == name), "{what}: `{name}` offered: {labels:?}");
    }
}

/// `x.` offers what the bounds give, wherever the bound is written: inline (`I: Iterator<i32>`), in a `where` clause,
/// through `requires` (`Heavy requires Named`), on the impl block around the method (`Shelf<T> where T: Heavy`), with
/// several bounds (`Display + Clone`), behind a nested `>>` (`Iterator<List<i32>>`), and in a function nothing calls.
/// An instance's members (`Dog`'s field `id`, `i32`'s `abs`) are never offered.
#[test]
fn a_bounded_receiver_offers_the_methods_of_its_bounds() {
    let mut s = open();
    let iterator = s.complete("it.next", 3);
    assert_offers(&iterator, &["next", "map", "filter", "fold", "count"], "`I: Iterator<i32>`");
    assert_withholds(&iterator, &["data", "pos", "next_back"], "`I: Iterator<i32>`");

    let named = s.complete("x.shout", 2);
    assert_offers(&named, &["name", "shout"], "`where T: Named`");
    assert_withholds(&named, &["id", "weight"], "`where T: Named`");

    let heavy = s.complete("x.weight", 2);
    assert_offers(&heavy, &["weight", "name", "shout"], "`T: Heavy`, which requires `Named`");
    assert_withholds(&heavy, &["id"], "`T: Heavy`");

    let field = s.complete("self.item.shout", 10);
    assert_offers(&field, &["weight", "name", "shout"], "a field `item: T` in `Shelf<T> where T: Heavy`");
    assert_withholds(&field, &["id"], "a field of type `T`");

    let shown = s.complete("x.clone", 2);
    assert_offers(&shown, &["to_string", "fmt", "clone"], "`T: Display + Clone`");
    assert_withholds(&shown, &["abs", "pow", "to_string_radix"], "`T: Display + Clone`");

    let nested = s.complete("items.count", 6);
    assert_offers(&nested, &["count", "map", "next"], "`I: Iterator<List<i32>>`");

    // An `Iterable` bound gives `iter()`; the adapters an `Iterable` type takes directly are not the bound's (E0141).
    let iterable = s.complete("xs.iter", 3);
    assert_offers(&iterable, &["iter"], "`C: Iterable<i32>`");
    assert_withholds(&iterable, &["fold", "map", "next", "len"], "`C: Iterable<i32>`");

    // A `let` without an annotation hides the parameter: `x` is an `i32` there.
    let shadowed = s.complete("x.abs", 2);
    assert_offers(&shadowed, &["abs", "pow"], "a shadowing `let x`");
    assert_withholds(&shadowed, &["weight"], "a shadowing `let x`");
    assert_eq!(s.client.shutdown(), 0);
}

/// The bounds answer while the line being typed does not parse: `x.` alone on its line.
#[test]
fn a_bounded_receiver_completes_on_an_unfinished_line() {
    let mut s = open();
    let typed = s.text.replacen("    x.shout()\n", "    x.\n    x.shout()\n", 1);
    s.edit(&typed);
    let labels = s.complete("x.\n", 2);
    assert_offers(&labels, &["name", "shout"], "`x.` alone");
    assert_withholds(&labels, &["id", "weight"], "`x.` alone");
    assert_eq!(s.client.shutdown(), 0);
}

/// Hover shows the parameter's declared type with its bounds, the generic parameter itself, and a bound's method as
/// the interface's (the one it requires, or the one the compiler provides), not as an instance's.
#[test]
fn hover_on_a_bounded_receiver_names_the_bounds() {
    let mut s = open();
    let parameter = s.hover("x.shout", 0);
    assert!(parameter.contains("x: &T\nwhere T: Named"), "{parameter}");
    assert!(!parameter.contains("Dog"), "{parameter}");
    let iterator = s.hover("it.next", 0);
    assert!(iterator.contains("it: &mut I\nwhere I: Iterator<i32>"), "{iterator}");

    let param = s.hover("I: Iterator<i32>>", 0);
    assert!(param.contains("I: Iterator<i32>") && param.contains("generic parameter"), "{param}");
    let nested = s.hover("I: Iterator<List", 0);
    assert!(nested.contains("I: Iterator<List<i32>>"), "{nested}");
    let in_body = s.hover("I): i32", 0);
    assert!(in_body.contains("I: Iterator<i32>"), "{in_body}");

    let next = s.hover("it.next", 4);
    assert!(next.contains("fn next(&mut self): Option<T>") && next.contains("method of `Iterator`"), "{next}");
    let weight = s.hover("x.weight", 3);
    assert!(weight.contains("fn weight(&self): i32") && weight.contains("method of `Heavy`"), "{weight}");
    assert!(!weight.contains("Dog"), "{weight}");
    let required = s.hover("self.item.shout", 11);
    assert!(required.contains("method of `Named`") && required.contains("The name, shouted."), "{required}");
    let clone = s.hover("x.clone", 3);
    assert!(clone.contains("fn clone(&self): Self") && clone.contains("method of `Clone`"), "{clone}");
    assert_eq!(s.client.shutdown(), 0);
}

/// Go to definition on a bound's method reaches the interface's declaration, not the instance's implementation.
#[test]
fn definition_of_a_bound_method_is_the_interface_method() {
    let mut s = open();
    assert_eq!(s.definition_line("x.weight", 3), "fn weight(&self): i32");
    assert_eq!(s.definition_line("x.shout", 3), "fn shout(&self): String {");
    assert_eq!(s.client.shutdown(), 0);
}
