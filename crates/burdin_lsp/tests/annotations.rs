//! Annotations in the editor (`spec/lsp.md`, LS12, LS13, LS18; `spec/reflection.md`, RFL16-RFL18): the names a
//! position can take under their `on`, `requires`, and `conflicts` rules, from the file, the package, and the official
//! packages with the `use` that brings one in; named arguments and their values; a declaration's head; signature help;
//! semantic tokens; and the quick fixes.

mod common;

use burdin_lsp::json::Json;
use common::*;
use std::path::PathBuf;

/// The default capabilities with `snippetSupport` on.
fn snippet_caps() -> Json {
    let mut caps = default_caps();
    let mut text_document = caps.get("textDocument").clone();
    let mut completion = text_document.get("completion").clone();
    let mut completion_item = completion.get("completionItem").clone();
    completion_item.set("snippetSupport", true);
    completion.set("completionItem", completion_item);
    text_document.set("completion", completion);
    caps.set("textDocument", text_document);
    caps
}

const MARKS: &str = "\
/// How a field is shown.
enum Style {
    Plain,
    Bold,
}

annotation Shown on field {
    label: str
    style: Style = Style.Plain
    wide: bool = false
}

annotation Boxed on struct
";

struct Session {
    client: Client,
    uri: String,
    text: String,
    version: i64,
    root: PathBuf,
}

/// A package whose `main.bd` is `main`, beside a `marks` module.
fn open(main: &str) -> Session {
    let root = fresh_dir("annotations");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("burdin.toml"), "[package]\nname = \"annotations\"\n").unwrap();
    std::fs::write(root.join("src/marks.bd"), MARKS).unwrap();
    std::fs::write(root.join("src/main.bd"), main).unwrap();
    let mut client = Client::with(&[&root], snippet_caps(), Json::Null);
    let (uri, text) = client.open(&root.join("src/main.bd"));
    Session { client, uri, text, version: 1, root }
}

impl Session {
    fn edit(&mut self, text: &str) {
        self.version += 1;
        self.client.change(&self.uri, self.version, text);
        self.text = text.to_string();
    }

    /// The completion items right after the first `needle`.
    fn complete(&mut self, needle: &str) -> Vec<Json> {
        let params = self.client.at(&self.uri, &self.text, needle, 0, needle.len());
        self.client.call("textDocument/completion", params).get("items").as_array().to_vec()
    }

    fn done(self) {
        assert_eq!(self.client.shutdown(), 0);
        let _ = std::fs::remove_dir_all(self.root);
    }
}

fn labels(items: &[Json]) -> Vec<&str> {
    items.iter().map(|i| i.get("label").as_str().unwrap()).collect()
}

fn item<'a>(items: &'a [Json], label: &str) -> &'a Json {
    items
        .iter()
        .find(|i| i.get("label").as_str() == Some(label))
        .unwrap_or_else(|| panic!("`{label}` missing: {:?}", labels(items)))
}

fn imports(item: &Json) -> String {
    item.get("additionalTextEdits").as_array().iter().map(|e| e.get("newText").as_str().unwrap()).collect()
}

const RULES: &str = "\
annotation Column on field
annotation Key on field requires Column
annotation Ignored on field conflicts Column
annotation Table on struct

struct Row {
    #[|]
    id: u32
}

fn main() {}
";

/// `RULES` with `list` in place of the `|`.
fn rules(list: &str) -> String {
    RULES.replace('|', list)
}

#[test]
fn names_follow_the_on_requires_and_conflicts_rules() {
    let mut s = open(&rules(""));
    let all = s.complete("    #[");
    let names = labels(&all);
    assert!(["Column", "Key", "Ignored", "Shown"].iter().all(|n| names.contains(n)), "{names:?}");
    assert!(!names.contains(&"Table") && !names.contains(&"Boxed"), "a struct's annotation on a field: {names:?}");
    // One that requires another comes with it, after those that need nothing.
    let key = item(&all, "Key");
    assert_eq!(key.get("insertText").as_str(), Some("Key, Column"), "{}", key.to_text());
    assert!(key.get("sortText").as_str() > item(&all, "Column").get("sortText").as_str());
    // Written already: it and what conflicts with it are gone, in this list and in the ones beside it.
    s.edit(&rules("Column, "));
    let after = s.complete("#[Column, ");
    assert!(!labels(&after).contains(&"Column") && !labels(&after).contains(&"Ignored"), "{:?}", labels(&after));
    assert_eq!(item(&after, "Key").get("insertText"), &Json::Null);
    s.edit(&rules("]\n    #[Ignored"));
    let other = s.complete("    #[");
    assert!(!labels(&other).contains(&"Column") && !labels(&other).contains(&"Key"), "{:?}", labels(&other));
    // What a written one requires comes first.
    s.edit(&rules("Key, "));
    let required = s.complete("#[Key, ");
    assert_eq!(labels(&required)[0], "Column", "{:?}", labels(&required));
    assert!(item(&required, "Column").get("detail").as_str().unwrap().contains("required by `Key`"));
    // Above the struct, its own annotations.
    s.edit(&rules("").replace("struct Row", "#[\nstruct Row"));
    let top = s.complete("\n#[");
    assert!(labels(&top).contains(&"Table") && !labels(&top).contains(&"Column"), "{:?}", labels(&top));
    s.done();
}

#[test]
fn annotations_of_other_modules_and_official_packages_bring_their_use() {
    let mut s = open("struct Row {\n    #[]\n    id: u32\n}\n\nfn main() {}\n");
    let items = s.complete("    #[");
    // A module of the package: the `use`, and an argument for each required field.
    let shown = item(&items, "Shown");
    assert_eq!(imports(shown), "use marks.Shown\n\n", "{}", shown.to_text());
    assert_eq!(shown.get("insertText").as_str(), Some("Shown(label: \"${1}\")"));
    // An official package nothing has loaded.
    let arg = item(&items, "Arg");
    assert_eq!(imports(arg), "use args.Arg\n\n", "{}", arg.to_text());
    assert!(!labels(&items).contains(&"Command"), "`Command` is not written on a field");
    // `Command` is a struct and an annotation of `args`: the annotation is offered above a struct.
    s.edit("#[]\nstruct Row {\n    id: u32\n}\n\nfn main() {}\n");
    let top = s.complete("#[");
    assert_eq!(imports(item(&top, "Command")), "use args.Command\n\n");
    assert_eq!(imports(item(&top, "Boxed")), "use marks.Boxed\n\n");
    // Imported: offered by its name alone, and not among the values.
    s.edit("use args.Arg\n\nstruct Row {\n    #[]\n    id: u32\n}\n\nfn main() {\n    A\n}\n");
    assert_eq!(imports(item(&s.complete("    #["), "Arg")), "");
    let values = s.complete("    A");
    assert!(!values.iter().any(|i| i.get("label").as_str() == Some("Arg")), "{:?}", labels(&values));
    s.done();
}

#[test]
fn arguments_and_their_values_complete() {
    let main = "use marks.Shown\n\nstruct Row {\n    #[Shown()]\n    id: u32\n}\n\nfn main() {}\n";
    let mut s = open(main);
    let fields = s.complete("#[Shown(");
    assert_eq!(labels(&fields), ["label", "style", "wide"]);
    assert_eq!(item(&fields, "label").get("insertText").as_str(), Some("label: \"${1}\""));
    s.edit(&main.replace("Shown()", "Shown(wide: )"));
    let flags = s.complete("wide: ");
    assert!(["true", "false"].iter().all(|n| labels(&flags).contains(n)), "{:?}", labels(&flags));
    s.edit(&main.replace("Shown()", "Shown(label: \"a\", style: )"));
    let styles = s.complete("style: ");
    assert!(["Style.Plain", "Style.Bold"].iter().all(|n| labels(&styles).contains(n)), "{:?}", labels(&styles));
    assert_eq!(imports(item(&styles, "Style.Bold")), "use marks.Style\n");
    // A leading dot expects the field's type.
    s.edit(&main.replace("Shown()", "Shown(label: \"a\", style: .)"));
    let leading = s.complete("style: .");
    assert!(labels(&leading).contains(&"Bold"), "{:?}", labels(&leading));
    // An official annotation's fields, before anything imports it.
    s.edit("struct Row {\n    #[Arg()]\n    id: u32\n}\n\nfn main() {}\n");
    let official = s.complete("#[Arg(");
    assert!(["short", "long", "help"].iter().all(|n| labels(&official).contains(n)), "{:?}", labels(&official));
    assert_eq!(imports(item(&official, "help")), "use args.Arg\n\n");
    // Signature help, at the argument named.
    s.edit(&main.replace("Shown()", "Shown(wide: true)"));
    let params = s.client.at(&s.uri, &s.text, "wide: true", 0, 7);
    let help = s.client.call("textDocument/signatureHelp", params);
    assert_eq!(
        help.get("signatures").as_array()[0].get("label").as_str(),
        Some("Shown(label: str, style: Style = Style.Plain, wide: bool = false)")
    );
    assert_eq!(help.get("activeParameter").as_i64(), Some(2));
    s.done();
}

#[test]
fn a_declaration_head_and_a_query_complete() {
    let mut s = open("annotation Column on field\nannotation Key \n\nfn main() {}\n");
    let clauses = s.complete("annotation Key ");
    assert_eq!(labels(&clauses), ["conflicts", "on", "requires"]);
    s.edit("annotation Column on field\nannotation Key on field, \n\nfn main() {}\n");
    let targets = s.complete("on field, ");
    assert!(labels(&targets).contains(&"variant") && !labels(&targets).contains(&"field"), "{:?}", labels(&targets));
    s.edit("annotation Column on field\nannotation Key requires \n\nfn main() {}\n");
    let rules = s.complete("requires ");
    assert!(labels(&rules).contains(&"Column") && !labels(&rules).contains(&"Key"), "{:?}", labels(&rules));
    assert_eq!(imports(item(&rules, "Shown")), "use marks.Shown\n\n");
    s.edit("annotation Column on field\n\nstruct Row {\n    id: u32\n}\n\nfn main() {\n    Row.has<\n}\n");
    let query = s.complete("Row.has<");
    assert!(labels(&query).contains(&"Column") && !labels(&query).contains(&"Row"), "{:?}", labels(&query));
    // `annotation` is offered where an item starts.
    s.edit("ann\n\nfn main() {}\n");
    assert!(labels(&s.complete("ann")).contains(&"annotation"));
    s.done();
}

#[test]
fn quick_fixes_import_an_annotation_and_add_a_requirement() {
    let unimported = "struct Row {\n    #[Shown(label: \"a\")]\n    id: u32\n}\n\nfn main() {}\n";
    let unmet = "annotation Column on field\nannotation Key on field requires Column\n\nstruct Row {\n    #[Key]\n    id: u32\n}\n\nfn main() {}\n";
    let cases = [
        (unimported, "import `marks.Shown`", "use marks.Shown\n\nstruct Row"),
        (unmet, "add `Column`", "#[Column, Key]"),
    ];
    for (text, title, expected) in cases {
        let mut s = open(text);
        let uri = s.uri.clone();
        let diagnostics = s.client.diagnostics(&uri, |p| !p.get("diagnostics").as_array().is_empty());
        let range = diagnostics[0].get("range").clone();
        let params = doc(&uri)
            .with("range", range)
            .with("context", Json::obj().with("diagnostics", Json::Arr(diagnostics.clone())));
        let actions = s.client.call("textDocument/codeAction", params);
        let action = actions
            .as_array()
            .iter()
            .find(|a| a.get("title").as_str() == Some(title))
            .unwrap_or_else(|| panic!("no `{title}`: {}", actions.to_text()));
        let edits = action.at(&["edit", "changes", &uri]).as_array();
        let applied = apply(&s.text, edits, s.client.encoding);
        assert!(applied.contains(expected), "{applied}");
        s.edit(&applied);
        s.client.diagnostics(&uri, |p| p.get("diagnostics").as_array().is_empty());
        s.done();
    }
}

/// `Type.` offers the associated functions of the interfaces the type declares, defaults included, whatever annotations
/// stand above the declaration; a value offers only the methods that take `self`.
#[test]
fn a_type_completes_the_associated_functions_of_its_interfaces() {
    let main = "use args.{Args, Command, Positional}

#[Command(name: \"candelario\")]
struct Cli: Args, Deserialize {
    #[
        Positional(default: \"one\", required: true, help: \"Number of the program, e.g: one\"),
    ] day: String,
}

fn main() {
    let args = Cli.
}
";
    let mut s = open(main);
    let items = s.complete("= Cli.");
    let names = labels(&items);
    assert!(
        ["command", "parse_env", "parse_args", "try_parse", "deserialize"].iter().all(|n| names.contains(n)),
        "{names:?}"
    );
    s.edit(&main.replace("let args = Cli.", "let args = Cli.parse_env()\n    args."));
    let items = s.complete("    args.");
    let names = labels(&items);
    assert!(names.contains(&"day") && !names.contains(&"parse_env"), "{names:?}");
    s.done();
}
