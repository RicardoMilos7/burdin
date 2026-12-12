//! Black-box CLI tests for SemVer version requirement checking and conflict diagnostics (issue #344, PKG38-PKG41).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let id = COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("carrot_semver_{label}_{}_{id}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write file");
}

fn run_carrot(args: &[&str], cwd: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_carrot")).args(args).current_dir(cwd).output().expect("run carrot")
}

#[test]
fn matching_version_requirement_succeeds() {
    let tmp = TempDir::new("match");
    let lib = tmp.path().join("lib");
    let app = tmp.path().join("app");

    write_file(&lib.join("carrot.toml"), "[package]\nname = \"lib\"\nversion = \"1.4.2\"\n");
    write_file(&lib.join("src/lib.ct"), "fn answer(): i32 {\n    42\n}\n");

    write_file(
        &app.join("carrot.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlib = { path = \"../lib\", version = \">=1.2.0, <2.0.0\" }\n",
    );
    write_file(&app.join("src/main.ct"), "use lib\n\nfn main() {\n    let _ = lib.answer()\n}\n");

    let out = run_carrot(&["check"], &app);
    assert!(out.status.success(), "expected check to succeed, stderr:\n{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn version_mismatch_reports_conflict_diagnostic() {
    let tmp = TempDir::new("mismatch");
    let lib = tmp.path().join("lib");
    let app = tmp.path().join("app");

    write_file(&lib.join("carrot.toml"), "[package]\nname = \"lib\"\nversion = \"1.0.0\"\n");
    write_file(&lib.join("src/lib.ct"), "fn answer(): i32 { 42 }\n");

    write_file(
        &app.join("carrot.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlib = { path = \"../lib\", version = \"^2.0.0\" }\n",
    );
    write_file(&app.join("src/main.ct"), "fn main() {}\n");

    let out = run_carrot(&["check"], &app);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("failed to resolve version for package `lib`:"), "stderr:\n{stderr}");
    assert!(stderr.contains("`app` requires `lib ^2.0.0`"), "stderr:\n{stderr}");
    assert!(stderr.contains("available versions of `lib`: 1.0.0"), "stderr:\n{stderr}");
}

#[test]
fn diamond_version_conflict_lists_all_dependents() {
    let tmp = TempDir::new("diamond");
    let shared = tmp.path().join("shared");
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    let app = tmp.path().join("app");

    write_file(&shared.join("carrot.toml"), "[package]\nname = \"shared\"\nversion = \"1.5.0\"\n");
    write_file(&shared.join("src/lib.ct"), "fn v(): int { 1 }\n");

    write_file(
        &a.join("carrot.toml"),
        "[package]\nname = \"a\"\nversion = \"0.1.0\"\n\n[dependencies]\nshared = { path = \"../shared\", version = \"^1.0\" }\n",
    );
    write_file(&a.join("src/lib.ct"), "use shared\nfn fa(): int { shared.v() }\n");

    write_file(
        &b.join("carrot.toml"),
        "[package]\nname = \"b\"\nversion = \"0.1.0\"\n\n[dependencies]\nshared = { path = \"../shared\", version = \"^2.0\" }\n",
    );
    write_file(&b.join("src/lib.ct"), "use shared\nfn fb(): int { shared.v() }\n");

    write_file(
        &app.join("carrot.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\na = { path = \"../a\" }\nb = { path = \"../b\" }\n",
    );
    write_file(&app.join("src/main.ct"), "fn main() {}\n");

    let out = run_carrot(&["check"], &app);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("failed to resolve version for package `shared`:"), "stderr:\n{stderr}");
    assert!(stderr.contains("`a` requires `shared ^1.0`"), "stderr:\n{stderr}");
    assert!(stderr.contains("`b` requires `shared ^2.0`"), "stderr:\n{stderr}");
    assert!(stderr.contains("available versions of `shared`: 1.5.0"), "stderr:\n{stderr}");
}

#[test]
fn missing_package_version_fails_when_required() {
    let tmp = TempDir::new("noversion");
    let lib = tmp.path().join("lib");
    let app = tmp.path().join("app");

    write_file(&lib.join("carrot.toml"), "[package]\nname = \"lib\"\n");
    write_file(&lib.join("src/lib.ct"), "fn x(): int { 1 }\n");

    write_file(
        &app.join("carrot.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlib = { path = \"../lib\", version = \"^1.0\" }\n",
    );
    write_file(&app.join("src/main.ct"), "fn main() {}\n");

    let out = run_carrot(&["check"], &app);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("has no `[package] version`"), "stderr:\n{stderr}");
}

#[test]
fn malformed_version_requirement_fails_with_manifest_line() {
    let tmp = TempDir::new("badreq");
    let lib = tmp.path().join("lib");
    let app = tmp.path().join("app");

    write_file(&lib.join("carrot.toml"), "[package]\nname = \"lib\"\nversion = \"1.0.0\"\n");
    write_file(&lib.join("src/lib.ct"), "fn x(): int { 1 }\n");

    write_file(
        &app.join("carrot.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlib = { path = \"../lib\", version = \"==1.0.0\" }\n",
    );
    write_file(&app.join("src/main.ct"), "fn main() {}\n");

    let out = run_carrot(&["check"], &app);
    assert_eq!(out.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("carrot.toml:6"), "stderr:\n{stderr}");
}

#[test]
fn workspace_with_locked_and_offline_checks_version_requirements() {
    let tmp = TempDir::new("workspace");
    let root = tmp.path();

    write_file(&root.join("carrot.toml"), "[workspace]\nmembers = [\"lib\", \"app\"]\n");
    write_file(&root.join("lib/carrot.toml"), "[package]\nname = \"lib\"\nversion = \"1.2.3\"\n");
    write_file(&root.join("lib/src/lib.ct"), "fn answer(): i32 { 42 }\n");

    write_file(
        &root.join("app/carrot.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlib = { path = \"../lib\", version = \"~1.2.0\" }\n",
    );
    write_file(&root.join("app/src/main.ct"), "use lib\nfn main() { let _ = lib.answer() }\n");

    let out = run_carrot(&["check", "--locked", "--offline"], &root.join("app"));
    assert!(
        out.status.success(),
        "expected workspace check --locked --offline to succeed, stderr:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
