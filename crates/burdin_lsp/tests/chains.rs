//! Hover, signature help, and inlay hints along method chains, closures, and code the checker rejected (`spec/lsp.md`,
//! LS11, LS13, LS14, LS21). An error in a chain leaves the rest of it untyped in the analysis, so the server reads the
//! declarations along the chain instead of showing the checker's error type (`{error}`), which it never shows.

mod common;

use burdin_lsp::json::Json;
use common::*;

fn whole(text: &str) -> Json {
    let lines = text.lines().count() as u32;
    burdin_lsp::text::range_json(0, 0, lines + 1, 0)
}

struct Session {
    client: Client,
    uri: String,
    text: String,
}

fn open() -> Session {
    let root = fixture("chains");
    let mut client = Client::new(&[&root]);
    let (uri, text) = client.open(&root.join("src/main.bd"));
    // `bogus` is not a method of `Command`, and `Map.new` takes no type arguments: both are errors on purpose.
    let diagnostics = client.diagnostics(&uri, |_| true);
    assert!(!diagnostics.is_empty());
    Session { client, uri, text }
}

impl Session {
    fn call(&mut self, method: &str, needle: &str, delta: usize) -> Json {
        let params = self.client.at(&self.uri, &self.text, needle, 0, delta);
        self.client.call(method, params)
    }

    fn hover(&mut self, needle: &str, delta: usize) -> String {
        let hover = self.call("textDocument/hover", needle, delta);
        let markdown = hover.at(&["contents", "value"]).as_str().unwrap_or("").to_string();
        assert!(!markdown.contains("{error}"), "{needle}: {markdown}");
        markdown
    }
}

#[test]
fn a_chain_after_an_error_still_hovers_its_methods_and_closure_parameters() {
    let mut s = open();
    // After the misspelled `bogus` the analysis types nothing, but `version` is still known by name, and nothing ever
    // shows the error type.
    assert!(
        s.hover(".about(", 1).contains("fn about(own self, _text: str): Builder"),
        "a method, not the field `about`"
    );
    assert!(s.hover(".configure(", 1).contains("fn configure("));
    // The closure's parameter has the type the declaration of `configure` gives it (`edit: Fn(Opt): Opt`).
    let a = s.hover("a.short", 0);
    assert!(a.contains("a: Opt"), "{a}");
    assert!(s.hover(".short('v')", 1).contains("method of `Opt`"));
    assert!(s.hover(".count()", 1).contains("fn count("));
    assert!(s.hover(".bogus()", 1).is_empty(), "an unknown method has nothing to show");
    // The local's type is the one its initializer's chain ends with.
    let cli = s.hover("cli =", 0);
    assert!(cli.contains("let cli"), "{cli}");
    // A local whose initializer the checker rejected still has its declaration's type, and its methods resolve.
    assert!(s.hover("seen.insert", 0).contains("let seen: Map"), "{}", s.hover("seen.insert", 0));
    assert!(s.hover("seen.insert", 5).contains("method of `Map`"));
    // Signature help names the receiver's method, not another type's method of the same name (`String.insert`).
    let help = s.call("textDocument/signatureHelp", "seen.insert(\"", 13);
    let label = help.get("signatures").as_array()[0].get("label").as_str().unwrap().to_string();
    assert!(label.contains("key: K"), "{label}");
    assert_eq!(s.client.shutdown(), 0);
}

#[test]
fn iterator_adapters_hover_as_methods_and_a_module_path_names_a_type() {
    let mut s = open();
    for (needle, method) in [(".map(", "fn map<"), (".filter(", "fn filter<"), (".collect<", "fn collect<")] {
        let markdown = s.hover(needle, 1);
        assert!(markdown.contains(method) && markdown.contains("method of `Iterator`"), "{needle}: {markdown}");
    }
    assert!(s.hover("p.norm", 0).contains("p: &Point"));
    // `args.ArgsError.new` in an expression: the module's type, not the prelude's `args()` function.
    assert!(s.hover("ArgsError.new(args.ErrorKind.Help, \"tool\")\n}", 10).contains("fn new("));
    let help = s.call("textDocument/signatureHelp", ".filter(|n|", 8);
    let signature = &help.get("signatures").as_array()[0];
    let label = signature.get("label").as_str().unwrap().to_string();
    // The parameters are the list after the generic parameters, not the `FnMut(&T)` in a bound.
    let parameters = signature.get("parameters").as_array();
    let first = &parameters[0].get("label").as_array();
    let start = first[0].as_i64().unwrap() as usize;
    let end = first[1].as_i64().unwrap() as usize;
    let utf16: Vec<u16> = label.encode_utf16().collect();
    assert_eq!(String::from_utf16(&utf16[start..end]).unwrap(), "own self", "{label}");
    assert_eq!(s.client.shutdown(), 0);
}

/// The `Iterator` methods whose functions are in `std` (`sum`, `max`, `cloned`; `spec/iterators.md`, IT9, IT13) hover
/// as methods with the function's documentation, and an adapter's item type is the one its impl block names.
#[test]
fn iterator_methods_in_std_hover_as_methods_and_type_the_closures_after_them() {
    let mut s = open();
    for (needle, method) in [
        (".sum()", "fn sum(own self): T where T: Number"),
        (".max()", "fn max(own self): Option<T> where T: Ord"),
        (".cloned()", "fn cloned<U: Clone>(own self): ClonedIter<Self, U> where Self: Iterator<&U>"),
    ] {
        let markdown = s.hover(needle, 1);
        assert!(markdown.contains(method) && markdown.contains("method of `Iterator`"), "{needle}: {markdown}");
    }
    assert!(s.hover(".sum()", 1).contains("starting from 0"), "the documentation of `iter_sum`");
    let location = s.call("textDocument/definition", ".sum()", 1);
    assert!(location.get("uri").as_str().is_some_and(|u| u.ends_with("/iter.bd")), "{}", location.to_text());
    // `ClonedIter<I, U> : Iterator<U>` makes the item of `names.keys().cloned()` a `String`.
    let key = s.hover("|key|", 1);
    assert!(key.contains("key: String"), "{key}");
    // After the rejected `sorted()` the item is the `T` of `ListIntoIter<T, A> : Iterator<T>`, with `A` left out.
    let view = s.hover("|view|", 1);
    assert!(view.contains("view: &String"), "{view}");
    let total = s.hover("total =", 0);
    assert!(total.contains("let total: i32"), "{total}");
    assert_eq!(s.client.shutdown(), 0);
}

#[test]
fn inlay_hints_name_only_arguments_the_user_wrote() {
    let mut s = open();
    let params = doc(&s.uri).with("range", whole(&s.text));
    let hints = s.client.call("textDocument/inlayHint", params);
    let lines: Vec<&str> = s.text.lines().collect();
    for hint in hints.as_array() {
        let line = hint.at(&["position", "line"]).as_i64().unwrap() as usize;
        let label = hint.get("label").as_str().unwrap_or("");
        // The derived `Clone` and `Debug` report their calls at the derive list, and `println` turns into calls of
        // its own: neither is an argument the user wrote.
        assert!(!lines[line].starts_with("struct") && !lines[line].contains("println"), "{label} on {}", lines[line]);
    }
    let labels: Vec<&str> = hints.as_array().iter().filter_map(|h| h.get("label").as_str()).collect();
    assert!(labels.contains(&"f:") && labels.contains(&"items:"), "{labels:?}");
    assert_eq!(s.client.shutdown(), 0);
}

fn labels(items: &[Json]) -> Vec<String> {
    items.iter().map(|i| i.get("label").as_str().unwrap().to_string()).collect()
}

#[test]
fn completion_after_a_module_path_and_in_a_derive_list() {
    let mut s = open();
    let edited = s.text.replace(
        "    args.ArgsError.new(args.ErrorKind.Help, \"tool\")\n",
        "    args.ArgsError.\n}\n\nstruct Cli: Deserialize, A {\n    verbose: u8\n}\n\nfn other(): args.Com {\n    make_error()\n",
    );
    s.client.change(&s.uri, 2, &edited);
    s.text = edited;
    // `args.ArgsError.`: the type's associated functions.
    let params = s.client.at(&s.uri, &s.text, "args.ArgsError.\n", 0, 15);
    let items = s.client.call("textDocument/completion", params).get("items").as_array().to_vec();
    assert!(labels(&items).contains(&"new".to_string()), "{:?}", labels(&items));
    assert!(!labels(&items).contains(&"with_hint".to_string()), "a method is not an associated function");
    // A return type after `args.`: the package's types and modules, not its functions.
    let params = s.client.at(&s.uri, &s.text, "args.Com {", 0, 5);
    let items = s.client.call("textDocument/completion", params).get("items").as_array().to_vec();
    let names = labels(&items);
    assert!(names.contains(&"Command".to_string()) && names.contains(&"Matches".to_string()), "{names:?}");
    assert!(!names.contains(&"split_args".to_string()), "{names:?}");
    // A derive list offers an official package's derive, and accepting it imports it with the names its body needs.
    let params = s.client.at(&s.uri, &s.text, "Deserialize, A", 0, 14);
    let items = s.client.call("textDocument/completion", params).get("items").as_array().to_vec();
    let args = items
        .iter()
        .find(|i| i.get("label").as_str() == Some("Args"))
        .unwrap_or_else(|| panic!("`Args` missing: {:?}", labels(&items)));
    let edit = args.get("additionalTextEdits").as_array()[0].get("newText").as_str().unwrap().to_string();
    assert_eq!(edit, "use args.Args\n", "`Command` is imported already");
    assert_eq!(s.client.shutdown(), 0);
}

#[test]
fn module_paths_reexports_and_the_value_of_a_question_mark() {
    let mut s = open();
    // `args` before a `.` is the package, not the prelude's `args()` function its `use` hides.
    assert!(s.hover("args.Matches", 0).contains("module args"));
    // `Matches` is declared in a module of `args` and re-exported by its root.
    assert!(s.hover("args.Matches", 6).contains("struct Matches"));
    // `?` has the type of the payload, not of a node the compiler made for it (the trace frame's line number).
    let value = s.call("textDocument/hover", "helper()?", 8);
    let markdown = value.at(&["contents", "value"]).as_str().unwrap().to_string();
    assert!(markdown.contains("u32"), "{markdown}");
    // `Color.` lists this package's enum, not the private ones of the same name elsewhere.
    let params = s.client.at(&s.uri, &s.text, "Color.Red", 0, 6);
    let items = s.client.call("textDocument/completion", params).get("items").as_array().to_vec();
    let mut names = labels(&items);
    names.sort();
    assert_eq!(names, ["Green", "Red", "align", "fields", "kind", "name", "params", "path", "size", "variants"]);
    assert_eq!(s.client.shutdown(), 0);
}

/// Issue #1246: completing after `.` on a tuple suggests its positional fields (`0`, `1`, ...) with their element
/// types, including chained tuple accesses like `nested.1.`.
#[test]
fn tuple_field_completion_suggests_positional_fields_and_nested_tuples() {
    let mut s = open();
    let extra = "\nfn tuple_demo(pair: (i32, String), nested: (usize, (bool, f64))) {\n    let a = pair.\n    let b = nested.1.\n}\n";
    let edited = format!("{}{extra}", s.text);
    s.client.change(&s.uri, 2, &edited);
    s.text = edited;

    let params = s.client.at(&s.uri, &s.text, "pair.\n", 0, 5);
    let items = s.client.call("textDocument/completion", params).get("items").as_array().to_vec();
    let f0 = items.iter().find(|i| i.get("label").as_str() == Some("0")).expect("`0` field");
    let f1 = items.iter().find(|i| i.get("label").as_str() == Some("1")).expect("`1` field");
    assert_eq!(f0.get("kind").as_i64(), Some(5));
    assert_eq!(f0.get("detail").as_str(), Some("i32"));
    assert_eq!(f1.get("kind").as_i64(), Some(5));
    assert_eq!(f1.get("detail").as_str(), Some("String"));

    let params = s.client.at(&s.uri, &s.text, "nested.1.\n", 0, 9);
    let items = s.client.call("textDocument/completion", params).get("items").as_array().to_vec();
    let n0 = items.iter().find(|i| i.get("label").as_str() == Some("0")).expect("nested `0` field");
    let n1 = items.iter().find(|i| i.get("label").as_str() == Some("1")).expect("nested `1` field");
    assert_eq!(n0.get("detail").as_str(), Some("bool"));
    assert_eq!(n1.get("detail").as_str(), Some("f64"));

    assert_eq!(s.client.shutdown(), 0);
}

/// Issue #1247: hovering over parameters of an incomplete brace-less lambda (such as `.fold(0, |acc, x| )`) still
/// displays their inferred types.
#[test]
fn hover_on_incomplete_braceless_lambda_parameters_shows_inferred_types() {
    let mut s = open();
    let extra = "\nfn fold_demo(xs: [i32; 3]) {\n    let sum = xs.fold(0, |acc, x| )\n}\n";
    let edited = format!("{}{extra}", s.text);
    s.client.change(&s.uri, 2, &edited);
    s.text = edited;

    let acc = s.hover("|acc, x|", 1);
    assert!(acc.contains("acc: i32"), "expected inferred type for `acc`, got:\n{acc}");
    let x = s.hover("|acc, x|", 6);
    assert!(x.contains("x: i32"), "expected inferred type for `x`, got:\n{x}");

    assert_eq!(s.client.shutdown(), 0);
}

/// Issue #1259: values of type `impl Interface` (such as `impl Iterator<i32>`) offer the interface's methods in
/// completions and hover.
#[test]
fn completions_and_hover_on_impl_iterator_offer_interface_methods() {
    let mut s = open();
    let extra = "\nfn make_nums(): impl Iterator<i32> {\n    [1, 2, 3].into_iter()\n}\nfn use_impl_iter() {\n    let it = make_nums()\n    let _ = it.\n}\n";
    let edited = format!("{}{extra}", s.text);
    s.client.change(&s.uri, 2, &edited);
    s.text = edited;

    let params = s.client.at(&s.uri, &s.text, "let _ = it.\n", 0, 11);
    let items = s.client.call("textDocument/completion", params).get("items").as_array().to_vec();
    let labels: Vec<&str> = items.iter().filter_map(|i| i.get("label").as_str()).collect();
    for expected in ["next", "map", "filter", "collect"] {
        assert!(
            labels.contains(&expected),
            "expected `{expected}` in completions on `impl Iterator<i32>`, got: {labels:?}"
        );
    }

    assert_eq!(s.client.shutdown(), 0);
}

/// Issue #1258: `_` type wildcards infer the element type in `let list: List<_> = ...` and `.collect<List<_>>()`.
#[test]
fn type_wildcard_infers_list_element_type_in_let_and_collect() {
    let mut s = open();
    let extra = "\nfn wildcard_demo() {\n    let list_a: List<_> = [1, 2, 3].into_iter().collect()\n    let list_b = [1, 2, 3].into_iter().map(|x| x * 2).collect<List<_>>()\n}\n";
    let edited = format!("{}{extra}", s.text);
    s.client.change(&s.uri, 2, &edited);
    s.text = edited;

    let a = s.hover("list_a: List<_>", 0);
    assert!(a.contains("List<i32>"), "expected `List<i32>` for `list_a`, got:\n{a}");
    let b = s.hover("list_b =", 0);
    assert!(b.contains("List<i32>"), "expected `List<i32>` for `list_b`, got:\n{b}");

    assert_eq!(s.client.shutdown(), 0);
}
