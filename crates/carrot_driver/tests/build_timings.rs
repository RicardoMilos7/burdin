//! Black-box CLI tests for `carrot build --timings` (`spec/build-tool.md`, BT12, issue #472).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

fn carrot() -> Command {
    Command::new(env!("CARGO_BIN_EXE_carrot"))
}

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(tag: &str) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("carrot-472-{tag}-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("create temp dir");
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn write(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent dirs");
    }
    fs::write(path, content).expect("write file");
}

fn assert_ok(out: &Output, label: &str) {
    assert!(
        out.status.success(),
        "{label} failed (status {:?})\nstdout:\n{}\nstderr:\n{}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr),
    );
}

fn make_generic_pkg(root: &Path, name: &str) {
    write(
        &root.join("carrot.toml"),
        &format!(
            "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nauthors = [\"Test\"]\nlicense = \"MIT\"\ndescription = \"Timings test package\"\n"
        ),
    );
    write(
        &root.join("src/main.ct"),
        "struct Boxed<T> {\n    value: T,\n}\n\nfn id<T>(x: T): T {\n    x\n}\n\nfn main() {\n    let a = id(42)\n    let b = id(\"hi\")\n    let c = Boxed { value: a }\n    if c.value == 42 {\n        print(b)\n    }\n}\n",
    );
}

#[test]
fn timings_json_records_phases_codegen_units_and_generic_instances() {
    let dir = TempDir::new("json");
    let pkg = dir.path.join("app");
    make_generic_pkg(&pkg, "app");

    let exe = dir.path.join("app_bin");
    let out = carrot()
        .args(["build", pkg.to_str().unwrap(), "-o", exe.to_str().unwrap(), "--timings"])
        .output()
        .expect("run carrot build --timings");
    assert_ok(&out, "carrot build --timings");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("timings: wrote"), "expected timings path on stderr, got:\n{stderr}");

    let report_path = pkg.join("target/carrot-timings.json");
    assert!(report_path.is_file(), "expected report at {}", report_path.display());
    let report = fs::read_to_string(&report_path).expect("read timing report");
    assert!(report.contains("\"schema_version\":1"), "missing schema_version:\n{report}");
    assert!(report.contains("\"format\":\"json\""), "missing format:\n{report}");
    assert!(report.contains("\"profile\":\"dev\""), "missing profile:\n{report}");
    assert!(report.contains("\"name\":\"app\""), "missing unit name:\n{report}");
    assert!(report.contains("\"cached\":false"), "expected uncached build:\n{report}");
    assert!(report.contains("\"name\":\"parse and check\""), "missing parse and check phase:\n{report}");
    assert!(report.contains("\"name\":\"parse\""), "missing parse subphase:\n{report}");
    assert!(report.contains("\"name\":\"codegen\""), "missing codegen phase:\n{report}");
    assert!(report.contains("\"codegen_units\":["), "missing codegen_units:\n{report}");
    assert!(report.contains("\"name\":\"link\""), "missing link phase:\n{report}");
    assert!(report.contains("\"generic_instances\":{"), "missing generic_instances:\n{report}");
    assert!(report.contains("\"main.id<i32>\""), "missing main.id<i32> instance:\n{report}");
    assert!(report.contains("\"main.id<str>\""), "missing main.id<str> instance:\n{report}");
    assert!(report.contains("\"main.Boxed<i32>\""), "missing main.Boxed<i32> instance:\n{report}");

    // Second build hits the pre-check cache and records cache_kind: "pre-check".
    let out2 = carrot()
        .args(["build", pkg.to_str().unwrap(), "-o", exe.to_str().unwrap(), "--timings"])
        .output()
        .expect("run cached carrot build --timings");
    assert_ok(&out2, "cached carrot build --timings");
    let report2 = fs::read_to_string(&report_path).expect("read cached timing report");
    assert!(report2.contains("\"cached\":true"), "expected cached:true:\n{report2}");
    assert!(report2.contains("\"cache_kind\":\"pre-check\""), "expected pre-check cache:\n{report2}");
}

#[test]
fn timings_chrome_trace_and_custom_output_path() {
    let dir = TempDir::new("trace");
    let pkg = dir.path.join("app");
    make_generic_pkg(&pkg, "app");

    let exe = dir.path.join("app_bin");
    let trace_path = dir.path.join("reports/build.trace.json");
    let out = carrot()
        .args([
            "build",
            pkg.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
            "--timings=chrome-trace",
            "--timings-out",
            trace_path.to_str().unwrap(),
        ])
        .output()
        .expect("run carrot build --timings=chrome-trace");
    assert_ok(&out, "carrot build --timings=chrome-trace");
    assert!(trace_path.is_file(), "expected trace at {}", trace_path.display());

    let trace = fs::read_to_string(&trace_path).expect("read chrome trace");
    assert!(trace.contains("\"traceEvents\":["), "missing traceEvents:\n{trace}");
    assert!(trace.contains("\"displayTimeUnit\":\"ms\""), "missing displayTimeUnit:\n{trace}");
    assert!(trace.contains("\"name\":\"build: app\""), "missing unit event:\n{trace}");
    assert!(trace.contains("\"ph\":\"X\""), "missing complete event phase:\n{trace}");
    assert!(trace.contains("\"cat\":\"phase\""), "missing phase category:\n{trace}");
    assert!(trace.contains("\"cat\":\"codegen_unit\""), "missing codegen_unit category:\n{trace}");

    // `--timings-out` alone implies `--timings=json`, and `-q` suppresses the stderr note.
    let json_path = dir.path.join("reports/quiet.json");
    let out_quiet = carrot()
        .args([
            "build",
            pkg.to_str().unwrap(),
            "-o",
            exe.to_str().unwrap(),
            "--timings-out",
            json_path.to_str().unwrap(),
            "-q",
        ])
        .output()
        .expect("run quiet carrot build --timings-out");
    assert_ok(&out_quiet, "quiet carrot build --timings-out");
    assert!(
        out_quiet.stderr.is_empty(),
        "expected empty stderr with -q, got:\n{}",
        String::from_utf8_lossy(&out_quiet.stderr)
    );
    assert!(json_path.is_file(), "expected report at {}", json_path.display());
    let quiet_report = fs::read_to_string(&json_path).expect("read quiet report");
    assert!(quiet_report.contains("\"format\":\"json\""), "expected json format:\n{quiet_report}");
}

#[test]
fn timings_workspace_records_all_built_members() {
    let dir = TempDir::new("workspace");
    let ws = dir.path.join("ws");
    write(&ws.join("carrot.toml"), "[workspace]\nmembers = [\"alpha\", \"beta\"]\n");
    make_generic_pkg(&ws.join("alpha"), "alpha");
    make_generic_pkg(&ws.join("beta"), "beta");

    let report_path = dir.path.join("ws-timings.json");
    let out = carrot()
        .args([
            "build",
            ws.to_str().unwrap(),
            "--workspace",
            "--timings",
            "--timings-out",
            report_path.to_str().unwrap(),
        ])
        .output()
        .expect("run workspace build --timings");
    assert_ok(&out, "workspace build --timings");
    let report = fs::read_to_string(&report_path).expect("read workspace report");
    assert!(report.contains("\"name\":\"alpha\""), "missing alpha unit:\n{report}");
    assert!(report.contains("\"name\":\"beta\""), "missing beta unit:\n{report}");
}

#[test]
fn timings_error_and_usage_paths() {
    let dir = TempDir::new("errors");
    let pkg = dir.path.join("broken");
    write(
        &pkg.join("carrot.toml"),
        "[package]\nname = \"broken\"\nversion = \"0.1.0\"\nauthors = [\"Test\"]\nlicense = \"MIT\"\ndescription = \"Broken package\"\n",
    );
    write(&pkg.join("src/main.ct"), "fn main() {\n    let x: i64 = \"not a number\"\n}\n");

    // Unknown format is a usage error (exit 2).
    let bad_fmt =
        carrot().args(["build", pkg.to_str().unwrap(), "--timings=html"]).output().expect("run bad --timings format");
    assert_eq!(bad_fmt.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&bad_fmt.stderr).contains("unknown `--timings` format"));

    // `--timings` on non-build command is a usage error (exit 2).
    let wrong_cmd =
        carrot().args(["run", pkg.to_str().unwrap(), "--timings"]).output().expect("run carrot run --timings");
    assert_eq!(wrong_cmd.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&wrong_cmd.stderr).contains("only valid for `carrot build`"));

    // Failed compilation writes no report and exits 1.
    let report_path = dir.path.join("broken-timings.json");
    let failed = carrot()
        .args(["build", pkg.to_str().unwrap(), "--timings", "--timings-out", report_path.to_str().unwrap()])
        .output()
        .expect("run failing build --timings");
    assert_eq!(failed.status.code(), Some(1));
    assert!(!report_path.exists(), "failed build should not write a timing report");
}
