use carrot_diag::Severity;
use carrot_query::{Db, Options};
use carrot_tir::{
    BROWSER_EXPORT_PREFIX,
    target::{self, Target},
};

/// The target is process-global. Keep the WASI/native comparisons in this standalone test executable.
#[test]
fn browser_host_calls_and_exports_are_explicit_and_target_scoped() {
    let check = |source: &str| {
        let mut db = Db::from_files(&[("main.ct", source)], Options::default()).unwrap();
        let analysis = db.analyze().unwrap();
        let errors = analysis
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| (d.code.0, d.message.clone()))
            .collect::<Vec<_>>();
        let exports = analysis.program.as_ref().map(|program| {
            program.functions.made().filter_map(|(_, f)| f.exported.then_some(f.name.clone())).collect::<Vec<_>>()
        });
        (errors, exports.unwrap_or_default())
    };

    let guest = r#"
use std.browser_host
fn main() {}
extern "js" fn ask(value: f64): i32 {
    let pending = browser_host.request_f64("app.scale", value).unwrap()
    pending.id()
}
"#;
    target::set(Some(Target::parse("wasm32-unknown-unknown").unwrap()));
    let (errors, exports) = check(guest);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(exports, [format!("{BROWSER_EXPORT_PREFIX}ask")]);

    for (source, code) in [
        ("fn main() { let _ = unsafe { __browser_poll(1) } }", "E0002"),
        ("extern \"js\" fn raw(p: CPtr<u8>): i32 { 0 }\nfn main() {}", "E0162"),
        ("extern \"js\" fn memory(): i32 { 0 }\nfn main() {}", "E0162"),
        ("extern \"C\" fn raw(): i32 { 0 }\nfn main() {}", "E0314"),
    ] {
        let (errors, _) = check(source);
        assert!(errors.iter().any(|(found, _)| *found == code), "{source}: {errors:?}");
    }
    for fallback in [None, Some(Target::parse("wasm32-wasi").unwrap())] {
        target::set(fallback);
        let (errors, _) = check(guest);
        assert!(errors.iter().any(|(code, _)| *code == "E0162"), "{errors:?}");
        let (errors, _) = check(
            r#"
use std.browser_host
fn main() { let _ = browser_host.request_text("app.greet", "hi") }
"#,
        );
        assert!(errors.is_empty(), "{errors:?}");
    }
    target::set(None);
}
