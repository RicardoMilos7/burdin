//! Black-box CLI tests for issues #349 (examples, integration tests, benches layout)
//! and #351 (`.carrot/config.toml` and `CARROT_*` environment variables).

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
        let path = std::env::temp_dir().join(format!("carrot-349-351-{tag}-{}-{id}", std::process::id()));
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

fn make_sample_lib_pkg(root: &Path) {
    write(
        &root.join("carrot.toml"),
        "[package]\nname = \"mathlib\"\nversion = \"0.1.0\"\nauthors = [\"Test\"]\nlicense = \"MIT\"\ndescription = \"Sample math library\"\n",
    );
    write(
        &root.join("src/lib.ct"),
        "fn double(x: i64): i64 {\n    x * 2\n}\n\ntest \"unit double\" {\n    assert(double(3) == 6)?\n}\n",
    );
    write(
        &root.join("examples/hello.ct"),
        "use mathlib.double\n\nfn main() {\n    println(\"hello {double(21)}\")\n}\n",
    );
    write(
        &root.join("examples/sub/main.ct"),
        "use mathlib.double\n\nfn main() {\n    println(\"sub {double(5)}\")\n}\n",
    );
    write(
        &root.join("tests/integration.ct"),
        "use mathlib.double\n\ntest \"integration double\" {\n    assert(double(10) == 20)?\n}\n",
    );
    write(&root.join("benches/speed.ct"), "use mathlib.double\n\nbench \"bench double\" {\n    let _ = double(7)\n}\n");
}

#[test]
fn examples_build_and_run_and_missing_example_fails() {
    let tmp = TempDir::new("examples");
    make_sample_lib_pkg(&tmp.path);

    // `carrot run --example hello`
    let run_out =
        carrot().args(["run", &tmp.path.display().to_string(), "--example", "hello"]).output().expect("run example");
    assert_ok(&run_out, "carrot run --example hello");
    assert_eq!(String::from_utf8_lossy(&run_out.stdout).trim(), "hello 42");

    // `carrot run --example sub` (directory-style example `examples/sub/main.ct`)
    let run_sub =
        carrot().args(["run", &tmp.path.display().to_string(), "--example", "sub"]).output().expect("run sub example");
    assert_ok(&run_sub, "carrot run --example sub");
    assert_eq!(String::from_utf8_lossy(&run_sub.stdout).trim(), "sub 10");

    // `carrot build --examples` writes executables under target/carrot/dev/examples/
    let build_all =
        carrot().args(["build", &tmp.path.display().to_string(), "--examples"]).output().expect("build --examples");
    assert_ok(&build_all, "carrot build --examples");
    let ex_dir = tmp.path.join("target/carrot/debug/examples");
    assert!(ex_dir.join("hello").with_extension(std::env::consts::EXE_EXTENSION).is_file());
    assert!(ex_dir.join("sub").with_extension(std::env::consts::EXE_EXTENSION).is_file());

    // Unknown example reports available examples
    let missing = carrot()
        .args(["run", &tmp.path.display().to_string(), "--example", "nope"])
        .output()
        .expect("run missing example");
    assert!(!missing.status.success());
    let stderr = String::from_utf8_lossy(&missing.stderr);
    assert!(stderr.contains("no example `nope` found"), "stderr: {stderr}");
    assert!(stderr.contains("hello"), "stderr: {stderr}");
}

#[test]
fn integration_tests_and_benches_discovered_and_selectable() {
    let tmp = TempDir::new("tests-benches");
    make_sample_lib_pkg(&tmp.path);

    // `carrot test` runs both unit tests and `tests/integration.ct`
    let all_tests = carrot().args(["test", &tmp.path.display().to_string(), "--list"]).output().expect("list tests");
    assert_ok(&all_tests, "carrot test --list");
    let list_out = String::from_utf8_lossy(&all_tests.stdout);
    assert!(list_out.contains("unit double"), "stdout: {list_out}");
    assert!(list_out.contains("integration double"), "stdout: {list_out}");

    // `carrot test --test integration` runs only the integration test target
    let only_int = carrot()
        .args(["test", &tmp.path.display().to_string(), "--test", "integration"])
        .output()
        .expect("run --test integration");
    assert_ok(&only_int, "carrot test --test integration");
    let int_out = String::from_utf8_lossy(&only_int.stdout);
    assert!(int_out.contains("1 passed"), "stdout: {int_out}");

    // Unknown `--test` fails with available list
    let bad_test = carrot()
        .args(["test", &tmp.path.display().to_string(), "--test", "missing"])
        .output()
        .expect("run --test missing");
    assert!(!bad_test.status.success());
    assert!(String::from_utf8_lossy(&bad_test.stderr).contains("integration"));

    // `carrot bench --bench speed --list` discovers `benches/speed.ct`
    let bench_list = carrot()
        .args(["bench", &tmp.path.display().to_string(), "--bench", "speed", "--list"])
        .output()
        .expect("bench --bench speed --list");
    assert_ok(&bench_list, "carrot bench --bench speed --list");
    assert!(String::from_utf8_lossy(&bench_list.stdout).contains("bench double"));
}

#[test]
fn config_file_and_env_precedence_for_target_dir_and_registry() {
    let tmp = TempDir::new("config");
    let pkg = tmp.path.join("pkg");
    let reg = tmp.path.join("registry");
    let home = tmp.path.join("home");
    fs::create_dir_all(&reg).unwrap();
    fs::create_dir_all(&home).unwrap();

    make_sample_lib_pkg(&pkg);
    // Project `.carrot/config.toml` sets custom target-dir and default registry
    let reg_escaped = reg.display().to_string().replace('\\', "\\\\");
    write(
        &pkg.join(".carrot/config.toml"),
        &format!(
            "[build]\ntarget-dir = \"cfg-target\"\njobs = 2\n\n[registry]\ndefault = \"{reg_escaped}\"\ntoken = \"cfg-tok\"\n"
        ),
    );

    // 1. Project `.carrot/config.toml` target-dir is used by `carrot build --example hello`
    let build_cfg = carrot()
        .args(["build", &pkg.display().to_string(), "--example", "hello"])
        .env("CARROT_HOME", &home)
        .env_remove("CARROT_TARGET_DIR")
        .env_remove("CARROT_CONFIG")
        .output()
        .expect("build with config target-dir");
    assert_ok(&build_cfg, "build with config target-dir");
    assert!(
        pkg.join("cfg-target/carrot/debug/examples/hello").with_extension(std::env::consts::EXE_EXTENSION).is_file()
    );

    // 2. `CARROT_TARGET_DIR` overrides `.carrot/config.toml`
    let env_target = tmp.path.join("env-target");
    let build_env = carrot()
        .args(["build", &pkg.display().to_string(), "--example", "hello"])
        .env("CARROT_HOME", &home)
        .env("CARROT_TARGET_DIR", &env_target)
        .env_remove("CARROT_CONFIG")
        .output()
        .expect("build with CARROT_TARGET_DIR");
    assert_ok(&build_env, "build with CARROT_TARGET_DIR");
    assert!(env_target.join("carrot/debug/examples/hello").with_extension(std::env::consts::EXE_EXTENSION).is_file());

    // 3. `[registry].default` and `[registry].token` work with `carrot publish` and `carrot search`
    let pub_out = carrot()
        .args(["publish", &pkg.display().to_string()])
        .current_dir(&pkg)
        .env("CARROT_HOME", &home)
        .env_remove("CARROT_REGISTRY")
        .env_remove("CARROT_REGISTRY_TOKEN")
        .env_remove("CARROT_CONFIG")
        .output()
        .expect("publish via config registry");
    assert_ok(&pub_out, "publish via config registry");

    let search_out = carrot()
        .args(["search", "mathlib"])
        .current_dir(&pkg)
        .env("CARROT_HOME", &home)
        .env_remove("CARROT_REGISTRY")
        .env_remove("CARROT_CONFIG")
        .output()
        .expect("search via config registry");
    assert_ok(&search_out, "search via config registry");
    assert!(String::from_utf8_lossy(&search_out.stdout).contains("mathlib"));
}
