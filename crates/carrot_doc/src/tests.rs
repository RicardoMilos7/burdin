//! Unit tests of the documentation generator over small in-memory packages.

use super::*;
use carrot_diag::SourceMap;
use carrot_syntax::ast;

struct Fixture {
    sources: SourceMap,
    asts: Vec<(FileId, ast::File)>,
    paths: Vec<Vec<String>>,
    names: Vec<String>,
}

impl Fixture {
    /// `modules` is `(module path joined by '.', source)`; the empty string is a one-file target.
    fn new(modules: &[(&str, &str)]) -> Fixture {
        let mut sources = SourceMap::default();
        let mut asts = Vec::new();
        let mut paths = Vec::new();
        let mut names = Vec::new();
        for (path, text) in modules {
            let name = if path.is_empty() { "main".to_string() } else { format!("src/{}.ct", path.replace('.', "/")) };
            let id = sources.add(name.clone(), text.to_string());
            let mut diags = Diagnostics::default();
            let file = carrot_syntax::parse(id, text, &mut diags);
            assert!(!diags.has_errors(), "{}", diags.render(&sources));
            asts.push((id, file));
            paths.push(if path.is_empty() { Vec::new() } else { path.split('.').map(str::to_string).collect() });
            names.push(name);
        }
        Fixture { sources, asts, paths, names }
    }

    fn input(&self, private: bool) -> Input<'_> {
        let modules = self
            .asts
            .iter()
            .enumerate()
            .map(|(i, (file, ast))| ModuleInput {
                file: *file,
                path: &self.paths[i],
                ast,
                file_path: self.names[i].clone(),
                is_root: i == 0,
            })
            .collect();
        Input {
            sources: &self.sources,
            packages: vec![PackageInput {
                name: "pkg",
                deps: &[],
                modules,
                is_std: false,
                readme: None,
                examples: Vec::new(),
            }],
            entry: 0,
            private,
        }
    }

    fn api(&self, private: bool) -> (Api, String) {
        let (api, diags) = build(&self.input(private));
        (api, diags.render(&self.sources))
    }
}

const SHAPES: &str = "\
//! Shapes.

/// A point in the plane.
struct Point: Copy, Eq {
    /// The x coordinate.
    x: i32
    priv secret: i32
}

/// A shape with an area.
interface Shape {
    /// The area.
    fn area(self): f64
    fn name(self): String { String.from(\"shape\") }
}

Point {
    /// Makes a point.
    fn new(x: i32): Point { Point { x, secret: 0 } }
    priv fn hidden(self) {}
}

Point: Add {
    /// Adds the coordinates.
    fn add(self, other: Point): Point { Point { x: self.x + other.x, secret: 0 } }
}

Point: Shape {
    fn area(self): f64 { 0.0 }
}

fn Point.shifted(self, by: i32): Point { Point { x: self.x + by, secret: 0 } }

/// Doubles a number.
fn double(n: i32): i32 { n * 2 }
priv fn helper() {}
";

#[test]
fn items_members_and_signatures() {
    let f = Fixture::new(&[("", SHAPES)]);
    let (api, diags) = f.api(false);
    assert_eq!(diags, "");
    assert_eq!(api.modules.len(), 1);
    let m = &api.modules[0];
    assert_eq!(m.docs.as_ref().map(|d| d.text.as_str()), Some("Shapes."));
    let names: Vec<_> = m.items.iter().map(|i| (i.kind, i.name.as_str())).collect();
    assert_eq!(names, vec![(Kind::Struct, "Point"), (Kind::Interface, "Shape"), (Kind::Function, "double")]);
    let point = api.item(&[], "Point").unwrap();
    assert_eq!(point.signature, "struct Point: Copy, Eq");
    assert_eq!(point.docs.as_ref().unwrap().text, "A point in the plane.");
    // The private field and the private method are left out by default.
    assert_eq!(point.members.iter().map(|x| x.signature.as_str()).collect::<Vec<_>>(), vec!["x: i32"]);
    assert_eq!(point.methods.iter().map(|x| x.signature.as_str()).collect::<Vec<_>>(), vec!["fn new(x: i32): Point"]);
    let shape = api.item(&[], "Shape").unwrap();
    assert_eq!(
        shape.methods.iter().map(|x| x.kind).collect::<Vec<_>>(),
        vec![MemberKind::Required, MemberKind::Provided]
    );
}

#[test]
fn type_pages_gather_operators_interfaces_derives_and_extensions() {
    let f = Fixture::new(&[("", SHAPES)]);
    let (api, _) = f.api(false);
    let point = api.item(&[], "Point").unwrap();
    assert_eq!(point.operators.len(), 1);
    assert_eq!(point.operators[0].display, "a + b");
    assert_eq!(point.operators[0].name, "add");
    let interfaces: Vec<_> = point.implementations.iter().map(|i| (i.interface.as_str(), i.derived)).collect();
    assert_eq!(interfaces, vec![("Copy", true), ("Eq", true), ("Add", false), ("Shape", false)]);
    let shape_impl = point.implementations.iter().find(|i| i.interface == "Shape").unwrap();
    assert_eq!(shape_impl.members.len(), 1);
    assert!(matches!(&shape_impl.target, Some(Resolution::Item { name, .. }) if name == "Shape"));
    assert_eq!(point.extensions.len(), 1);
    assert_eq!(point.extensions[0].signature, "fn Point.shifted(self, by: i32): Point");
    assert_eq!(api.modules[0].extensions.len(), 1);
}

#[test]
fn compiler_internal_members_of_an_interface_are_left_out() {
    // A required `__` method is the protocol a compiler desugaring calls; it is not documented (spec/doc.md, DC7),
    // in an interface as in an impl block.
    let source = "\
/// A pipeline.
interface Pipeline {
    fn __len(self): usize
    fn __hook(self) {}
    /// The first item.
    fn first(self): i32
}
";
    let f = Fixture::new(&[("", source)]);
    let (api, diags) = f.api(false);
    assert_eq!(diags, "");
    let pipeline = api.item(&[], "Pipeline").unwrap();
    assert_eq!(pipeline.methods.iter().map(|x| x.signature.as_str()).collect::<Vec<_>>(), vec!["fn first(self): i32"]);
}

#[test]
fn private_items_need_the_flag() {
    let f = Fixture::new(&[("", SHAPES)]);
    let (api, _) = f.api(true);
    assert!(api.item(&[], "helper").is_some_and(|i| i.private));
    let point = api.item(&[], "Point").unwrap();
    assert_eq!(point.members.len(), 2);
    assert_eq!(point.methods.len(), 2);
    let (api, _) = f.api(false);
    assert!(api.item(&[], "helper").is_none());
}

#[test]
fn generic_instance_blocks_are_marked() {
    let src = "struct Stack<T> {\n    items: List<T>\n}\nStack<T> {\n    fn len(self): usize { 0 }\n}\nStack<i32> {\n    fn sum(self): i32 { 0 }\n}\n";
    let f = Fixture::new(&[("", src)]);
    let (api, _) = f.api(false);
    let stack = api.item(&[], "Stack").unwrap();
    let by_name: Vec<_> = stack.methods.iter().map(|m| (m.name.as_str(), m.instance.as_deref())).collect();
    assert_eq!(by_name, vec![("len", None), ("sum", Some("Stack<i32>"))]);
}

#[test]
fn error_enums_show_their_messages() {
    let src =
        "/// Failures.\nerror enum Failure {\n    /// Bad.\n    Bad(i32) from \"bad {0}\"\n    Worse \"worse\"\n}\n";
    let f = Fixture::new(&[("", src)]);
    let (api, _) = f.api(false);
    let e = api.item(&[], "Failure").unwrap();
    assert_eq!(e.kind, Kind::ErrorEnum);
    assert_eq!(
        e.members.iter().map(|m| m.signature.as_str()).collect::<Vec<_>>(),
        vec!["Bad(i32) from \"bad {0}\"", "Worse \"worse\""]
    );
    assert_eq!(e.members[0].docs.as_ref().unwrap().text, "Bad.");
    // The generated `Display`, `Error`, and `From` impls are not listed.
    assert!(e.implementations.is_empty());
}

#[test]
fn links_resolve_in_the_documented_package() {
    let shapes = "/// A circle.\nstruct Circle {\n    r: f64\n}\nCircle {\n    fn area(self): f64 { 0.0 }\n}\n";
    let main = "use shapes.Circle\n\n/// Uses [Circle], [Circle.area], [`shapes.Circle`], [List], [i32], [Circle.nope], and [Nope].\nfn f() {}\n";
    let f = Fixture::new(&[("main", main), ("shapes", shapes)]);
    let (api, diags) = f.api(false);
    let doc = api.item(&["main".to_string()], "f").unwrap().docs.as_ref().unwrap();
    let kinds: Vec<_> = doc
        .links
        .iter()
        .map(|l| {
            (l.target.as_str(), format!("{:?}", l.resolution).split(['{', '(']).next().unwrap().trim().to_string())
        })
        .collect();
    assert_eq!(
        kinds,
        vec![
            ("Circle", "Item".to_string()),
            ("Circle.area", "Item".to_string()),
            ("shapes.Circle", "Item".to_string()),
            ("List", "External".to_string()),
            ("i32", "External".to_string()),
            ("Circle.nope", "Broken".to_string()),
            ("Nope", "Broken".to_string()),
        ]
    );
    assert_eq!(diags.matches("warning[D0001]").count(), 2, "{diags}");
    assert!(diags.contains("main.ct:3:"), "{diags}");
}

#[test]
fn links_to_private_items_are_reported_once() {
    let src = "priv struct Secret {}\n/// See [Secret].\nfn f() {}\n";
    let f = Fixture::new(&[("", src)]);
    let (_, diags) = f.api(false);
    assert_eq!(diags.matches("warning[D0002]").count(), 1, "{diags}");
    let (api, diags) = f.api(true);
    assert_eq!(diags, "");
    assert!(matches!(api.item(&[], "f").unwrap().docs.as_ref().unwrap().links[0].resolution, Resolution::Item { .. }));
}

#[test]
fn a_root_use_is_a_reexport() {
    let lib = "//! The library.\nuse inner.{answer}\nuse inner\npriv use inner.{hidden}\n";
    let inner = "/// The answer.\nfn answer(): i32 { 42 }\n/// Kept out.\nfn hidden(): i32 { 1 }\n";
    let f = Fixture::new(&[("lib", lib), ("inner", inner)]);
    let (api, _) = f.api(false);
    let lib = api.module(&["lib".to_string()]).unwrap();
    let shown: Vec<_> = lib.reexports.iter().map(|r| (r.name.as_str(), r.path.as_str())).collect();
    assert_eq!(shown, vec![("answer", "inner.answer"), ("inner", "inner")]);
    assert!(matches!(&lib.reexports[1].target, Resolution::Module(p) if p == &["inner".to_string()]));
    let answer = api.item(&["inner".to_string()], "answer").unwrap();
    assert_eq!(answer.reexported_by, vec!["pkg".to_string()]);
}

#[test]
fn explicit_public_reexports_keep_definition_links_without_browsing_internals() {
    let lib = "//! Public library.
//! <!-- carrot-doc: public-reexports -->
use drawing.{Surface}
use tools
priv use verify.{helper}
";
    let drawing = "//! Internal rendering namespace.
/// Visible drawing surface.
struct Surface {}
/// Not part of the package interface.
fn debug_draw() {}
";
    let tools = "//! Public tools.
use detail.{tool}
";
    let detail = "/// Public through tools.
fn tool() {}
fn unpublished() {}
";
    let verify = "//! Test internals [missing].
fn helper() {}
";
    let f = Fixture::new(&[
        ("lib", lib),
        ("drawing", drawing),
        ("tools", tools),
        ("tools.detail", detail),
        ("verify", verify),
    ]);
    let (api, diags) = f.api(false);
    assert_eq!(diags, "");
    assert!(api.reexports_only);
    assert!(api.item(&["drawing".into()], "Surface").is_some());
    assert!(api.item(&["drawing".into()], "debug_draw").is_none());
    assert!(api.item(&["tools".into(), "detail".into()], "tool").is_some());
    assert!(api.module(&["verify".into()]).is_none());
    assert!(!api.module(&["drawing".into()]).unwrap().listed);
    assert!(api.module(&["tools".into()]).unwrap().listed);

    let pages = html::render(&api);
    let overview = &pages.iter().find(|p| p.path == "index.html").unwrap().text;
    let item_url = html::item_page(&["drawing".into()], Kind::Struct, "Surface");
    assert!(overview.contains(&item_url));
    assert!(pages.iter().any(|page| page.path == item_url));
    assert!(!overview.contains(&html::module_page(&["drawing".into()])));
    assert!(overview.contains(&html::module_page(&["tools".into()])));
    let search = &pages.iter().find(|p| p.path == html::INDEX_PATH).unwrap().text;
    assert!(!search.contains("debug_draw"));
    assert!(!search.contains("Internal rendering namespace"));
    assert!(search.contains("pkg.Surface"));

    let (private, _) = f.api(true);
    assert!(!private.reexports_only);
    assert!(private.module(&["verify".into()]).is_some());
    assert!(private.item(&["drawing".into()], "debug_draw").is_some());
}

#[test]
fn search_indexes_public_root_reexports_and_aliases() {
    let source = "use widgets.Choice as ComboChoice\nuse widgets.{text_input, Effect, Driver}\nuse widgets.Badge as StatusBadge\n\
                  use widgets as controls\npriv use widgets.private_helper as HiddenAlias\n";
    let widgets = "/// Choose one.\nstruct Choice {}\nfn text_input() {}\nenum Effect { Idle }\n\
                   struct Driver {}\nstruct Badge {}\nfn private_helper() {}\n";
    for public_only in [false, true] {
        let marker = if public_only { "//! <!-- carrot-doc: public-reexports -->\n" } else { "" };
        let lib = format!("{marker}{source}");
        let fixture = Fixture::new(&[("lib", &lib), ("widgets", widgets)]);
        let (api, _) = fixture.api(false);
        let pages = html::render(&api);
        let index = &pages.iter().find(|page| page.path == html::INDEX_PATH).unwrap().text;
        for (name, kind, url) in [
            ("ComboChoice", "struct", "widgets/struct.Choice.html"),
            ("text_input", "function", "widgets/fn.text_input.html"),
            ("Effect", "enum", "widgets/enum.Effect.html"),
            ("Driver", "struct", "widgets/struct.Driver.html"),
            ("StatusBadge", "struct", "widgets/struct.Badge.html"),
            ("controls", "module", "widgets/index.html"),
        ] {
            let entry = format!(r#""n":"{name}","p":"pkg.{name}","k":"{kind}","u":"{url}""#);
            assert_eq!(index.matches(&entry).count(), 1, "{entry} in {index}");
            assert!(pages.iter().any(|page| page.path == url), "{url}");
        }
        assert!(!index.contains("HiddenAlias"));
        assert!(index.contains("Choose one."));
    }
}

#[test]
fn extension_methods_say_where_they_come_from() {
    let text = "fn String.shout(self): String { self }\n";
    let main = "struct Name {}\nfn Name.twice(self): Name { self }\n";
    let f = Fixture::new(&[("main", main), ("text", text)]);
    let (api, _) = f.api(false);
    let ext = &api.item(&["main".to_string()], "Name").unwrap().extensions[0];
    let origin = ext.origin.as_ref().unwrap();
    assert_eq!(origin.module, "pkg");
    assert_eq!(origin.import.as_deref(), Some("use pkg.twice"));
    let shout = &api.module(&["text".to_string()]).unwrap().extensions[0];
    assert_eq!(shout.origin.as_ref().unwrap().import.as_deref(), Some("use text.shout"));
}

#[test]
fn html_pages_link_and_escape() {
    let src = "/// A <b>box</b> with `code` and [Other].\nstruct Box {\n    /// The size.\n    size: i32\n}\nstruct Other {}\n";
    let f = Fixture::new(&[("", src)]);
    let (api, _) = f.api(false);
    let pages = html::render(&api);
    let paths: Vec<_> = pages.iter().map(|p| p.path.as_str()).collect();
    assert!(paths.contains(&"index.html") && paths.contains(&"struct.Box.html") && paths.contains(&"static/doc.css"));
    assert!(paths.contains(&"search-index.js"));
    let page = &pages.iter().find(|p| p.path == "struct.Box.html").unwrap().text;
    assert!(page.contains("A &lt;b&gt;box&lt;/b&gt; with <code>code</code>"), "{page}");
    assert!(page.contains("<a href=\"struct.Other.html\">Other</a>"), "{page}");
    assert!(page.contains("id=\"field.size\""), "{page}");
    assert!(!page.contains("<script>alert"), "{page}");
}

#[test]
fn html_pages_below_the_root_reach_the_assets() {
    let f = Fixture::new(&[("geometry.shapes", "struct Circle {}\n"), ("main", "fn main() {}\n")]);
    let (api, _) = f.api(false);
    let pages = html::render(&api);
    let page = &pages.iter().find(|p| p.path == "geometry/shapes/struct.Circle.html").unwrap().text;
    assert!(page.contains("href=\"../../static/doc.css\""), "{page}");
    assert!(page.contains("href=\"../../geometry/shapes/index.html\""), "{page}");
}

#[test]
fn json_has_a_version_and_the_documented_api() {
    let f = Fixture::new(&[("", SHAPES)]);
    let (api, _) = f.api(false);
    let text = json::render(&api, &f.sources);
    assert!(text.starts_with("{\n  \"format_version\": 1,\n  \"package\": \"pkg\","), "{text}");
    assert!(text.contains("\"signature\": \"struct Point: Copy, Eq\""), "{text}");
    assert!(text.contains("\"display\": \"a + b\""), "{text}");
    assert!(text.contains("\"line\": 4"), "{text}");
}

#[test]
fn coverage_counts_public_items() {
    let src = "/// Documented.\n///\n/// ```\n/// f()\n/// ```\nfn a() {}\nfn b() {}\npriv fn c() {}\n/// Doc.\nstruct S {}\nS {\n    fn m(self) {}\n}\n";
    let f = Fixture::new(&[("", src)]);
    let (rows, missing) = coverage(&f.input(false));
    assert_eq!(rows, vec![CoverageRow { module: "pkg".to_string(), items: 4, documented: 2, with_examples: 1 }]);
    assert_eq!(missing.iter().map(|m| (m.name.as_str(), m.line)).collect::<Vec<_>>(), vec![("b", 7), ("S.m", 12)]);
    let text = render_coverage("pkg", &rows, &missing);
    assert!(text.contains("total"), "{text}");
    assert!(text.contains("undocumented public items:"), "{text}");
}

#[test]
fn annotations_are_documented_on_declarations_and_items() {
    let src = "\
/// Renames a field.
annotation Rename on struct, field, variant {
    name: str
}

/// Marks a field as skipped.
annotation Skip on field requires Rename

/// A user record.
#[Rename(\"users\")]
struct User {
    #[Rename(\"id\")] id: u64
    #[Skip] cache: i64
}
";
    let f = Fixture::new(&[("", src)]);
    let (api, _) = f.api(false);
    let m = &api.modules[0];
    let rename = m.items.iter().find(|i| i.kind == Kind::Annotation && i.name == "Rename").unwrap();
    assert_eq!(rename.signature, "annotation Rename on struct, field, variant");
    assert_eq!(rename.members.len(), 1);
    assert_eq!(rename.members[0].signature, "name: str");

    let skip = m.items.iter().find(|i| i.kind == Kind::Annotation && i.name == "Skip").unwrap();
    assert_eq!(skip.signature, "annotation Skip on field requires Rename");

    let user = m.items.iter().find(|i| i.kind == Kind::Struct && i.name == "User").unwrap();
    assert!(user.signature.starts_with("#[Rename(\"users\")] struct User"), "{}", user.signature);
    assert_eq!(user.members[0].signature, "#[Rename(\"id\")] id: u64");
    assert_eq!(user.members[1].signature, "#[Skip] cache: i64");
}

#[test]
fn overview_renders_readme_and_top_of_file_comments() {
    let f = Fixture::new(&[("lib", "// Root module summary.\n\nfn hello() {}\n")]);
    let mut input = f.input(false);
    input.packages[0].modules[0].is_root = true;
    input.packages[0].readme = Some("# Overview\n\nPackage README body.\n".to_string());
    let (api, _) = build(&input);
    let pages = html::render(&api);
    let index = &pages.iter().find(|p| p.path == "index.html").unwrap().text;
    assert!(index.contains("Root module summary."), "{index}");
    assert!(index.contains("Package README body."), "{index}");
    assert!(index.contains("doc-divider"), "{index}");
    assert!(index.contains("href=\"#doc-overview\""), "{index}");
}

#[test]
fn examples_page_lists_each_example_with_its_sources() {
    let f = Fixture::new(&[("lib", "fn hello() {}\n")]);
    let mut input = f.input(false);
    let file = |path: &str, source: &str| ExampleFile { path: path.to_string(), source: source.to_string() };
    input.packages[0].examples = vec![
        Example {
            name: "zeta".to_string(),
            readme: Some("# Zeta\n\nFrom the README.\n".to_string()),
            files: vec![file("src/main.ct", "// Ignored comment.\nfn main() {}\n")],
        },
        Example {
            name: "alpha".to_string(),
            readme: None,
            files: vec![file("src/main.ct", "// Says <hi> & more.\n//\n// Second line.\nfn main() {}\n")],
        },
    ];
    let (api, _) = build(&input);
    assert_eq!(api.examples.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["alpha", "zeta"]);
    assert_eq!(api.examples[0].description().as_deref(), Some("Says <hi> & more.\n\nSecond line."));
    assert_eq!(api.examples[1].description().as_deref(), Some("# Zeta\n\nFrom the README.\n"));
    let pages = html::render(&api);
    let page = &pages.iter().find(|p| p.path == "examples.html").expect("an examples page").text;
    assert!(page.contains("id=\"example-alpha\"") && page.contains("id=\"example-zeta\""), "{page}");
    assert!(page.find("example-alpha").unwrap() < page.find("example-zeta").unwrap(), "{page}");
    assert!(page.contains("Says &lt;hi&gt; &amp; more."), "{page}");
    assert!(!page.contains("Says <hi>"), "{page}");
    let index = &pages.iter().find(|p| p.path == "index.html").unwrap().text;
    assert!(index.contains("href=\"examples.html#example-alpha\""), "{index}");
    let search = &pages.iter().find(|p| p.path == html::INDEX_PATH).unwrap().text;
    assert!(search.contains("\"k\":\"example\""), "{search}");
}

#[test]
fn no_examples_means_no_page() {
    let f = Fixture::new(&[("lib", "fn hello() {}\n")]);
    let (api, _) = f.api(false);
    let pages = html::render(&api);
    assert!(pages.iter().all(|p| p.path != "examples.html"));
    assert!(!pages.iter().find(|p| p.path == "index.html").unwrap().text.contains("id=\"examples\""));
}

#[test]
fn c_declarations_and_exports_use_the_current_spelling() {
    let source = r#"
struct Point: C, Copy { x: i32 }
c {
    fn abs(value: i32): i32
}
c fn exit(code: i32)
c fn identity(value: i32): i32 { value }
"#;
    let fixture = Fixture::new(&[("", source)]);
    let (api, diagnostics) = fixture.api(false);
    assert_eq!(diagnostics, "");
    assert_eq!(api.item(&[], "Point").unwrap().signature, "struct Point: C, Copy");
    assert_eq!(api.item(&[], "abs").unwrap().signature, "c fn abs(value: i32): i32");
    assert_eq!(api.item(&[], "exit").unwrap().signature, "c fn exit(code: i32)");
    assert_eq!(api.item(&[], "identity").unwrap().signature, "c fn identity(value: i32): i32");
}
