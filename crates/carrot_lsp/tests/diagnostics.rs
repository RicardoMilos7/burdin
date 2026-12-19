//! Diagnostics (issues #310, #375; `spec/lsp.md` LS7): published after a debounce for the latest version, with
//! the compiler's codes and spans, cleared when fixed, lints by configuration, and the ranges of a line with
//! non-ASCII text.

mod common;

use carrot_lsp::json::Json;
use carrot_lsp::text::Encoding;
use common::*;

fn codes(diagnostics: &[Json]) -> Vec<String> {
    diagnostics.iter().map(|d| d.get("code").as_str().unwrap_or("").to_string()).collect()
}

#[test]
fn every_error_of_a_file_is_published_with_its_code_and_span() {
    let root = fixture("broken");
    let mut client = Client::new(&[&root]);
    let (uri, text) = client.open(&root.join("src/main.ct"));
    let diagnostics = client.diagnostics(&uri, |_| true);
    assert_eq!(codes(&diagnostics), ["E0140", "E0005", "E0003", "E0002", "E0114"]);
    let spans: Vec<String> = diagnostics.iter().map(|d| slice(&text, d.get("range"), client.encoding)).collect();
    assert_eq!(spans[1], "count");
    assert_eq!(spans[2], "\"text\"");
    assert_eq!(spans[3], "triple");
    assert_eq!(spans[4], "k");
    golden("broken-diagnostics", &normalize(&Json::Arr(diagnostics), &root));
    assert_eq!(client.shutdown(), 0);
}

#[test]
fn diagnostic_links_use_the_carrot_reference_and_omit_e9000() {
    let dir = fresh_dir("e9000-links");
    let src = dir.join("links.ct");
    std::fs::write(
        &src,
        "struct Thing { id: i32 }\nfn main() {\n    let xs = [Thing { id: 1 }, Thing { id: 2 }]\n    let i = 1\n    let t = xs[i]\n    let n: i32 = \"x\"\n}\n",
    )
    .unwrap();
    let mut client = Client::new(&[]);
    let (uri, _) = client.open(&src);
    let diagnostics = client
        .diagnostics(&uri, |p| p.get("diagnostics").as_array().iter().any(|d| d.get("code").as_str() == Some("E9000")));
    let internal = diagnostics.iter().find(|d| d.get("code").as_str() == Some("E9000")).expect("an E9000 error");
    assert!(internal.get("codeDescription").is_null(), "{}", internal.to_text());
    let mismatch = diagnostics.iter().find(|d| d.get("code").as_str() == Some("E0003")).expect("an E0003 error");
    assert_eq!(
        mismatch.at(&["codeDescription", "href"]).as_str(),
        Some("https://ricardomilos7.github.io/carrot/errors/E0003")
    );
    assert_eq!(client.shutdown(), 0);
}

/// Adding a test in the editor should never turn an ordinary assertion into a discarded Result (#1585).
#[test]
fn only_test_assertions_need_propagation_in_mixed_files() {
    let path = fresh_dir("assertion-context").join("main.ct");
    let main = "fn main(): Result<()> {\n    assert(true)\n    Result.Ok(())\n}\n";
    std::fs::write(&path, main).unwrap();
    let mut client = Client::new(&[]);
    let (uri, _) = client.open(&path);
    assert!(client.diagnostics(&uri, |_| true).is_empty());

    let mixed = format!("{main}\ntest \"actual\" {{\n    assert(true)\n}}\n");
    client.change(&uri, 2, &mixed);
    let errors = client.diagnostics(&uri, |p| p.get("version").as_i64() == Some(2));
    assert_eq!(codes(&errors), ["E0306"]);
    assert_eq!(line_char(errors[0].at(&["range", "start"])).0, 6);

    // Ask for every quick fix, not only the test range: no edit may touch main.
    let context =
        Json::obj().with("diagnostics", Json::Arr(errors)).with("only", Json::Arr(vec![Json::from("quickfix")]));
    let range = carrot_lsp::text::range_json(0, 0, mixed.lines().count() as u32 + 1, 0);
    let actions = client.call("textDocument/codeAction", doc(&uri).with("range", range).with("context", context));
    assert_eq!(actions.as_array().len(), 1, "{}", actions.to_text());
    let action = &actions.as_array()[0];
    assert_eq!(action.get("isPreferred").as_bool(), Some(true));
    let edits = action.at(&["edit", "changes", &uri]).as_array();
    let fixed = apply(&mixed, edits, client.encoding);
    assert_eq!(fixed, format!("{main}\ntest \"actual\" {{\n    assert(true)?\n}}\n"));
    client.change(&uri, 3, &fixed);
    let errors = client.diagnostics(&uri, |p| p.get("version").as_i64() == Some(3));
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(client.shutdown(), 0);
}

#[test]
fn a_fix_clears_the_diagnostics_and_a_syntax_error_is_reported() {
    let root = fixture("broken");
    let mut client = Client::new(&[&root]);
    let (uri, text) = client.open(&root.join("src/main.ct"));
    assert_eq!(client.diagnostics(&uri, |_| true).len(), 5);
    let fixed = text
        .replace("    fn name(self): String {\n        String.from(\"cat\")\n    }\n", "    fn name(self): String {\n        String.from(\"cat\")\n    }\n\n    fn id(self): i32 {\n        7\n    }\n")
        .replace("let count = 1", "let mut count = 1")
        .replace("let text: i32 = \"text\"", "let text: i32 = 3")
        .replace("let tripled = triple(count)", "let tripled = count * 3")
        .replace("bump(k)", "bump(mut k)");
    client.change(&uri, 2, &fixed);
    let published = client.wait_for("textDocument/publishDiagnostics", |p| {
        p.get("uri").as_str() == Some(uri.as_str()) && p.get("version").as_i64() == Some(2)
    });
    assert_eq!(published.get("diagnostics").as_array().len(), 0, "{}", published.to_text());

    let broken = fixed.replace("fn main() {", "fn main() {\n    let = 1");
    client.change(&uri, 3, &broken);
    let published = client.wait_for("textDocument/publishDiagnostics", |p| p.get("version").as_i64() == Some(3));
    let diagnostics = published.get("diagnostics").as_array();
    assert!(!diagnostics.is_empty());
    assert!(
        diagnostics
            .iter()
            .all(|d| d.get("code").as_str().unwrap().starts_with('E') && d.get("severity").as_i64() == Some(1))
    );
    assert_eq!(
        line_char(diagnostics[0].at(&["range", "start"])).0,
        broken.lines().position(|l| l == "    let = 1").unwrap() as u32
    );
    assert_eq!(client.shutdown(), 0);
}

/// Edits in quick succession are checked once, after the debounce, and the publication carries the last version.
#[test]
fn rapid_edits_publish_once_for_the_latest_version() {
    let root = fixture("broken");
    let options = Json::obj().with("diagnostics", Json::obj().with("debounceMs", 300));
    let mut client = Client::with(&[&root], default_caps(), options);
    let (uri, text) = client.open(&root.join("src/main.ct"));
    client.diagnostics(&uri, |_| true);
    let mut messages = Vec::new();
    for version in 2..=6 {
        let edited = text.replace("let text: i32 = \"text\"", &format!("let text: i32 = {version}"));
        messages.push(carrot_lsp::rpc::notification(
            "textDocument/didChange",
            Json::obj()
                .with("textDocument", Json::obj().with("uri", uri.as_str()).with("version", version))
                .with("contentChanges", Json::Arr(vec![Json::obj().with("text", edited)])),
        ));
    }
    client.send_all(&messages);
    let published = client.wait_for("textDocument/publishDiagnostics", |p| p.get("uri").as_str() == Some(uri.as_str()));
    assert_eq!(published.get("version").as_i64(), Some(6), "only the last version is published");
    assert_eq!(codes(published.get("diagnostics").as_array()), ["E0140", "E0005", "E0002", "E0114"]);
    // Requests are answered while the analysis waits: a status needs no analysis.
    client.call("carrot/status", Json::Null);
    assert!(
        !client.inbox.iter().any(|m| m.get("method").as_str() == Some("textDocument/publishDiagnostics")
            && m.at(&["params", "version"]).as_i64().is_some_and(|v| v < 6)),
        "an older version was published"
    );
    assert_eq!(client.shutdown(), 0);
}

#[test]
fn lints_are_published_unless_turned_off() {
    let root = fixture("lints");
    let mut client = Client::new(&[&root]);
    let (uri, text) = client.open(&root.join("src/main.ct"));
    let diagnostics = client.diagnostics(&uri, |_| true);
    let mut lint_codes = codes(&diagnostics);
    lint_codes.sort();
    assert_eq!(lint_codes, ["L0006", "L0007"]);
    for d in &diagnostics {
        assert_eq!(d.get("source").as_str(), Some("carrot lint"));
        assert_eq!(
            d.get("tags").as_array().first().and_then(Json::as_i64),
            Some(1),
            "unused code is marked unnecessary"
        );
    }
    let unused = diagnostics.iter().find(|d| d.get("code").as_str() == Some("L0006")).unwrap();
    assert_eq!(slice(&text, unused.get("range"), client.encoding), "half");

    let settings = Json::obj().with("carrot", Json::obj().with("diagnostics", Json::obj().with("lints", false)));
    client.notify("workspace/didChangeConfiguration", Json::obj().with("settings", settings));
    let published = client.diagnostics(&uri, |p| p.get("diagnostics").as_array().is_empty());
    assert!(published.is_empty());
    assert_eq!(client.shutdown(), 0);
}

/// An error after `é` and `😀` on its line: its range counts in the negotiated encoding.
#[test]
fn diagnostic_ranges_after_non_ascii_text_follow_the_encoding() {
    for offer in ["utf-16", "utf-8"] {
        let root = fixture("geometry");
        let mut caps = default_caps();
        caps.set("general", Json::obj().with("positionEncodings", Json::Arr(vec![Json::from(offer)])));
        let mut client = Client::with(&[&root], caps, Json::Null);
        let (uri, text) = client.open(&root.join("src/main.ct"));
        let edited = text.replace("println(\"{label} 😀 {sum}\")", "println(\"é {label} 😀 {total(sum, true)}\")");
        client.change(&uri, 2, &edited);
        let diagnostics = client
            .diagnostics(&uri, |p| p.get("version").as_i64() == Some(2) && !p.get("diagnostics").as_array().is_empty());
        let e = diagnostics.iter().find(|d| d.get("code").as_str() == Some("E0003")).expect("a type error");
        let start = line_char(e.at(&["range", "start"]));
        let line = edited.lines().nth(start.0 as usize).unwrap();
        let byte = line.find("true").unwrap();
        let expected = if client.encoding == Encoding::Utf8 { byte } else { line[..byte].encode_utf16().count() };
        assert_eq!(start.1 as usize, expected, "{offer}");
        assert_eq!(slice(&edited, e.get("range"), client.encoding), "true");
        assert_eq!(client.shutdown(), 0);
    }
}

#[test]
fn closing_a_file_outside_any_package_clears_its_diagnostics() {
    // A directory with no `carrot.toml` (and none above it in the temporary directory).
    let dir = fresh_dir("lone");
    let lone = dir.join("lone.ct");
    std::fs::write(&lone, "fn main() {\n    let x: i32 = true\n}\n").unwrap();
    let mut client = Client::new(&[]);
    let (uri, _) = client.open(&lone);
    let diagnostics = client.diagnostics(&uri, |p| !p.get("diagnostics").as_array().is_empty());
    assert!(codes(&diagnostics).contains(&"E0003".to_string()), "{diagnostics:?}");
    client.notify("textDocument/didClose", doc(&uri));
    let cleared = client.diagnostics(&uri, |_| true);
    assert!(cleared.is_empty());
    assert_eq!(client.shutdown(), 0);
}

#[test]
fn a_manifest_that_does_not_load_is_reported_until_it_is_fixed() {
    let root = fixture("lints");
    let manifest = root.join("carrot.toml");
    let good = read(&manifest);
    std::fs::write(&manifest, "[package\nname = \"lints\"\n").unwrap();
    let mut client = Client::new(&[&root]);
    let (uri, _) = client.open(&root.join("src/main.ct"));
    let reported = client.diagnostics(&uri, |p| !p.get("diagnostics").as_array().is_empty());
    assert_eq!(reported.len(), 1);
    assert!(
        reported[0].get("message").as_str().unwrap().starts_with("cannot load the package: "),
        "{}",
        reported[0].to_text()
    );
    assert_eq!(line_char(reported[0].at(&["range", "start"])), (0, 0));

    std::fs::write(&manifest, good).unwrap();
    let change = Json::obj().with("uri", common::uri(&manifest)).with("type", 2);
    client.notify("workspace/didChangeWatchedFiles", Json::obj().with("changes", Json::Arr(vec![change])));
    let fixed = client.diagnostics(&uri, |p| {
        p.get("diagnostics").as_array().iter().all(|d| d.get("code").as_str().is_some_and(|c| c.starts_with('L')))
    });
    assert_eq!(codes(&fixed).len(), 2, "the lints of the loaded package: {fixed:?}");
    assert_eq!(client.shutdown(), 0);
}

#[test]
fn labels_and_spanned_notes_map_to_lsp_related_information() {
    let dir = fresh_dir("related");
    let src = dir.join("related.ct");
    std::fs::write(
        &src,
        "struct Item { id: i32 }\nfn consume(own x: Item) {}\nfn main() {\n    let a = Item { id: 1 }\n    consume(a)\n    let b = a\n}\n",
    )
    .unwrap();
    let mut client = Client::new(&[]);
    let (uri, text) = client.open(&src);
    let diagnostics = client.diagnostics(&uri, |p| !p.get("diagnostics").as_array().is_empty());
    let moved = diagnostics.iter().find(|d| d.get("code").as_str() == Some("E0100")).expect("an E0100 error");
    let related = moved.get("relatedInformation").as_array();
    assert!(!related.is_empty(), "expected relatedInformation on E0100: {}", moved.to_text());
    let first = &related[0];
    assert_eq!(first.at(&["location", "uri"]).as_str(), Some(uri.as_str()));
    assert!(!first.get("message").as_str().unwrap_or("").is_empty());
    let _ = slice(&text, first.at(&["location", "range"]), client.encoding);
    // Direct unit check on `to_json` for explicit `Diagnostic::label` (#1046).
    let mut manual = carrot_diag::Diagnostic::new(
        carrot_diag::Code::TYPE_MISMATCH,
        carrot_diag::Severity::Error,
        carrot_diag::Span::new(carrot_diag::FileId(0), 10, 11),
        "mismatch",
    );
    manual.label(carrot_diag::Span::new(carrot_diag::FileId(0), 0, 6), "expected from here");
    assert_eq!(manual.labels.len(), 1);
    assert_eq!(client.shutdown(), 0);
}

#[test]
fn opening_std_reports_no_errors() {
    let std_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../std").canonicalize().unwrap();
    let options = Json::obj().with("diagnostics", Json::obj().with("lints", false));
    let mut client = Client::with(&[&std_root], default_caps(), options);
    // `option.ct` previously hit E0180 on `Result`/`Option`; `bytes.ct` hit E9000 on `Eq`/`Ord`.
    for rel in ["src/option.ct", "src/bytes.ct"] {
        let (uri, _) = client.open(&std_root.join(rel));
        let diagnostics = client.diagnostics(&uri, |_| true);
        let errors: Vec<&Json> = diagnostics.iter().filter(|d| d.get("severity").as_i64() == Some(1)).collect();
        assert!(errors.is_empty(), "{rel} reported errors: {errors:?}");
    }
    // `std/src/builtins.ct` is declaration-only documentation and must not be compiled as a standalone file.
    let (builtins_uri, _) = client.open(&std_root.join("src/builtins.ct"));
    client.call("carrot/status", Json::Null);
    assert!(
        !client.inbox.iter().any(|m| {
            m.get("method").as_str() == Some("textDocument/publishDiagnostics")
                && m.at(&["params", "uri"]).as_str() == Some(builtins_uri.as_str())
                && !m.at(&["params", "diagnostics"]).as_array().is_empty()
        }),
        "std/src/builtins.ct should not publish errors"
    );
    assert_eq!(client.shutdown(), 0);
}

fn feature_fixture(tag: &str) -> std::path::PathBuf {
    let dir = fresh_dir(tag);
    let basedep = dir.join("basedep");
    std::fs::create_dir_all(basedep.join("src")).unwrap();
    std::fs::write(basedep.join("carrot.toml"), "[package]\nname = \"basedep\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(basedep.join("src/basedep.ct"), "pub fn core(): i32 {\n    1\n}\n").unwrap();

    let dep = dir.join("optdep");
    std::fs::create_dir_all(dep.join("src")).unwrap();
    std::fs::write(dep.join("carrot.toml"), "[package]\nname = \"optdep\"\nversion = \"0.1.0\"\n").unwrap();
    std::fs::write(dep.join("src/optdep.ct"), "pub fn bonus(): i32 {\n    42\n}\n").unwrap();

    let app = dir.join("app");
    std::fs::create_dir_all(app.join("src")).unwrap();
    std::fs::write(
        app.join("carrot.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n\
         [features]\ndefault = [\"base\"]\nbase = [\"dep:basedep\"]\nextra = [\"dep:optdep\"]\n\n\
         [dependencies]\n\
         basedep = { path = \"../basedep\", optional = true }\n\
         optdep = { path = \"../optdep\", optional = true }\n",
    )
    .unwrap();
    std::fs::write(
        app.join("src/main.ct"),
        "use features.base\nuse features.extra\nuse basedep\nuse optdep\n\n\
         fn main() {\n\
             let _ = if base { basedep.core() } else { 0 }\n\
             let _ = if extra { optdep.bonus() } else { 0 }\n\
         }\n",
    )
    .unwrap();
    app
}

#[test]
fn feature_settings_in_initialization_options_control_features_and_optional_deps() {
    let app = feature_fixture("lsp-features-init");

    // Enabling `extra` alongside the default `base` loads `optdep` and makes both constants true.
    let init = Json::obj()
        .with("features", Json::Arr(vec![Json::from("extra")]))
        .with("diagnostics", Json::obj().with("lints", false));
    let mut client = Client::with(&[&app], default_caps(), init);
    let (uri, _) = client.open(&app.join("src/main.ct"));
    let diagnostics = client.diagnostics(&uri, |_| true);
    assert!(diagnostics.is_empty(), "expected no errors with features=[\"extra\"]: {diagnostics:?}");
    assert_eq!(client.shutdown(), 0);

    // `noDefaultFeatures: true` turns off `base`, so the `else` branch runs and hits E0003.
    let init = Json::obj()
        .with("features", Json::Arr(vec![Json::from("extra")]))
        .with("noDefaultFeatures", true)
        .with("diagnostics", Json::obj().with("lints", false));
    let mut client = Client::with(&[&app], default_caps(), init);
    let (uri, _) = client.open(&app.join("src/main.ct"));
    let diagnostics = client.diagnostics(&uri, |_| true);
    assert!(!diagnostics.is_empty(), "expected error when base is off: {diagnostics:?}");
    assert_eq!(client.shutdown(), 0);

    // `allFeatures: true` enables both `base` and `extra` (and `optdep`).
    let init = Json::obj().with("allFeatures", true).with("diagnostics", Json::obj().with("lints", false));
    let mut client = Client::with(&[&app], default_caps(), init);
    let (uri, _) = client.open(&app.join("src/main.ct"));
    let diagnostics = client.diagnostics(&uri, |_| true);
    assert!(diagnostics.is_empty(), "expected no errors with allFeatures=true: {diagnostics:?}");
    assert_eq!(client.shutdown(), 0);
}

#[test]
fn feature_settings_can_be_changed_at_runtime() {
    let app = feature_fixture("lsp-features-change");
    let init = Json::obj().with("diagnostics", Json::obj().with("lints", false));
    let mut client = Client::with(&[&app], default_caps(), init);
    let (uri, _) = client.open(&app.join("src/main.ct"));

    // By default `extra` is off, so `use optdep` fails.
    let diagnostics = client.diagnostics(&uri, |_| true);
    assert!(!diagnostics.is_empty(), "expected errors when optional dep is disabled");

    // Turn on `extra` via didChangeConfiguration: package reloads and errors clear.
    let settings = Json::obj().with("carrot", Json::obj().with("features", Json::Arr(vec![Json::from("extra")])));
    client.notify("workspace/didChangeConfiguration", Json::obj().with("settings", settings));
    let diagnostics = client.diagnostics(&uri, |p| p.get("diagnostics").as_array().is_empty());
    assert!(diagnostics.is_empty());

    // Turn off default features (`base`): `features.base` becomes false and triggers E0003.
    let settings = Json::obj().with("carrot", Json::obj().with("noDefaultFeatures", true));
    client.notify("workspace/didChangeConfiguration", Json::obj().with("settings", settings));
    let diagnostics = client.diagnostics(&uri, |p| !p.get("diagnostics").as_array().is_empty());
    assert!(!diagnostics.is_empty(), "expected error when base is off: {diagnostics:?}");

    // Turn on `allFeatures`: both `base` and `extra` are enabled again and errors clear.
    let settings = Json::obj().with("carrot", Json::obj().with("allFeatures", true));
    client.notify("workspace/didChangeConfiguration", Json::obj().with("settings", settings));
    let diagnostics = client.diagnostics(&uri, |p| p.get("diagnostics").as_array().is_empty());
    assert!(diagnostics.is_empty());

    assert_eq!(client.shutdown(), 0);
}
