use carrot_diag::Severity;
use carrot_query::{Db, Options};
use carrot_tir::target::{self, Target};

#[test]
fn wasm_capability_diagnostics_follow_resolved_reachable_calls() {
    // The target is process-global. Keep these cases in one test, in this standalone test executable.
    let check = |source: &str| {
        let mut db = Db::from_files(&[("main.ct", source)], Options::default()).unwrap();
        let analysis = db.analyze().unwrap();
        analysis
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(|d| {
                let file = db.sources().get(d.span.file);
                let (line, _) = file.line_col(d.span.lo);
                (d.code.0, file.path.clone(), line, d.message.clone())
            })
            .collect::<Vec<_>>()
    };
    target::set(Some(Target::parse("wasm32-wasi").unwrap()));
    let cases = [
        ("use std.thread.spawn as launch\nfn main() {\n    let _ = launch(|| 1)\n}", "E0310", 3),
        ("use std.net\nfn main() {\n    let _ = net.lookup_host(\"example.invalid\", 80)\n}", "E0311", 3),
        ("use std.process\nfn main() {\n    let _ = process.run(\"echo hello\")\n}", "E0312", 3),
        ("use std.dylib.Library\nfn main() {\n    let _ = Library.open(\"libdemo.so\")\n}", "E0313", 3),
        ("extern \"C\" { fn native_demo(): i32 }\nfn main() {}", "E0314", 1),
        ("use std.thread\nfn main() {\n    let thunk = || { let _ = thread.spawn(|| 1) }\n    thunk()\n}", "E0310", 3),
    ];
    for (source, code, line) in cases {
        let found = check(source);
        assert!(
            !found.is_empty() && found.iter().all(|d| d.0 == code && d.1.ends_with("main.ct") && d.2 == line),
            "{source}: {found:?}"
        );
    }

    let portable = r#"
use std.fs
use std.target.{Arch, arch}
use std.thread
use std.time

priv fn native_only() {
    let _ = thread.spawn(|| 1)
}

fn main() {
    if arch != Arch.Wasm32 {
        native_only()
        let handle = thread.spawn(|| 1)
        let _ = handle
    }
    time.sleep(time.Duration.from_nanos(1))
    let _ = fs.read("local.txt")
}
"#;
    let found = check(portable);
    assert!(found.is_empty(), "{found:?}");

    let pointer_bytes = |bytes| {
        format!(
            r#"
fn main() {{
    let a: [u8; {bytes}] = (1 as usize).to_be_bytes()
    let b: [u8; {bytes}] = (-1 as isize).to_le_bytes()
    assert_eq(usize.from_be_bytes(a), 1 as usize)
    assert_eq(isize.from_le_bytes(b), -1 as isize)
    assert_eq((4 as isize).isqrt(), 2 as isize)
    assert_eq((1 as usize).rotate_left(2), 4 as usize)
}}
"#
        )
    };
    let wasm_bytes = check(&pointer_bytes(4));
    assert!(wasm_bytes.is_empty(), "{wasm_bytes:?}");

    target::set(None);
    let native_bytes = check(&pointer_bytes(8));
    assert!(native_bytes.is_empty(), "{native_bytes:?}");
    let native = check(cases[0].0);
    assert!(native.is_empty(), "{native:?}");
}
