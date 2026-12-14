//! Black-box CLI tests for issues #355, #356, #357, #358, #359, #360, #361, #364, #383, and #473:
//! target selection, the manifest schema, lockfile `--frozen`, publish checks, the semver
//! compatibility lint, `carrot remove` and `carrot add` tables, registry guards, actionable
//! errors, and `[patch]` overrides.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("carrot-issues-{label}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn carrot(args: &[&str], cwd: &Path, home: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_carrot"))
        .args(args)
        .current_dir(cwd)
        .env("CARROT_HOME", home)
        .env_remove("CARROT_REGISTRY_TOKEN")
        .env_remove("CARROT_REGISTRY")
        .env_remove("CARROT_CONFIG")
        .output()
        .expect("run carrot")
}

fn git(args: &[&str], cwd: &Path) {
    let out = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {args:?} failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, content).unwrap();
}

fn stdout(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).to_string()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).to_string()
}

fn exe(path: &Path) -> PathBuf {
    path.with_extension(std::env::consts::EXE_EXTENSION)
}

/// A path package with one library module.
fn library(root: &Path, name: &str, version: &str, body: &str) {
    write_file(&root.join("carrot.toml"), &format!("[package]\nname = \"{name}\"\nversion = \"{version}\"\n"));
    write_file(&root.join("src/lib.ct"), body);
}

#[test]
fn manifest_schema_errors_name_the_line_and_suggest_the_fix() {
    let root = temp_dir("356");
    let home = root.join("home");
    let app = root.join("app");
    write_file(&app.join("src/main.ct"), "fn main() {}\n");

    // A typo'd `[package]` key (issue #356, #364).
    write_file(&app.join("carrot.toml"), "[package]\nname = \"app\"\nversoin = \"0.1.0\"\n");
    let out = carrot(&["check"], &app, &home);
    assert!(!out.status.success());
    let text = stderr(&out);
    assert!(text.contains("unknown key `versoin`"), "{text}");
    assert!(text.contains("did you mean `version`?"), "{text}");
    assert!(text.contains(":3:"), "{text}");

    // An unknown section suggests the closest section.
    write_file(&app.join("carrot.toml"), "[package]\nname = \"app\"\n[dependencie]\n");
    let out = carrot(&["check"], &app, &home);
    assert!(!out.status.success() && stderr(&out).contains("did you mean `dependencies`?"), "{}", stderr(&out));

    // An unknown key in a dependency table suggests the closest key.
    write_file(
        &app.join("carrot.toml"),
        "[package]\nname = \"app\"\n[dependencies]\nlib = { path = \"../lib\", optonal = true }\n",
    );
    let out = carrot(&["check"], &app, &home);
    assert!(!out.status.success() && stderr(&out).contains("did you mean `optional`?"), "{}", stderr(&out));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn add_dev_and_optional_then_remove() {
    let root = temp_dir("360");
    let home = root.join("home");
    library(&root.join("kit"), "kit", "0.1.0", "fn answer(): i64 { 42 }\n");
    library(&root.join("widget"), "widget", "0.2.0", "fn w(): i64 { 1 }\n");
    let app = root.join("app");
    write_file(&app.join("carrot.toml"), "[package]\nname = \"app\"\nversion = \"0.1.0\"\n");
    write_file(&app.join("src/main.ct"), "fn main() {}\n");

    // `--dev` and `--version` write into [dev-dependencies] (issue #360).
    let out = carrot(&["add", "kit", "--path", "../kit", "--dev", "--version", "^0.1"], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));
    let manifest = std::fs::read_to_string(app.join("carrot.toml")).unwrap();
    assert!(manifest.contains("[dev-dependencies]"), "{manifest}");
    assert!(manifest.contains("kit = { path = \"../kit\", version = \"^0.1\" }"), "{manifest}");

    // `--build` is refused with the reason: build.ct uses [dependencies].
    let out = carrot(&["add", "kit", "--path", "../kit", "--build"], &app, &home);
    assert_eq!(out.status.code(), Some(2));
    assert!(stderr(&out).contains("`--build` is not supported"), "{}", stderr(&out));

    // Removing a name that is not declared suggests the closest one (issue #364).
    let out = carrot(&["remove", "kitt"], &app, &home);
    assert!(!out.status.success());
    let text = stderr(&out);
    assert!(text.contains("has no dependency `kitt`"), "{text}");
    assert!(text.contains("did you mean `kit`?"), "{text}");

    // `--optional` and `--no-default-features` ride along on a normal dependency.
    let out = carrot(&["add", "widget", "--path", "../widget", "--optional", "--no-default-features"], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));
    let manifest = std::fs::read_to_string(app.join("carrot.toml")).unwrap();
    assert!(
        manifest.contains("widget = { path = \"../widget\", optional = true, default-features = false }"),
        "{manifest}"
    );

    // `remove` deletes the one line and re-resolves; the lockfile no longer pins the package.
    let out = carrot(&["remove", "kit"], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stdout(&out).contains("Removed dependency `kit` (from [dev-dependencies])"), "{}", stdout(&out));
    let manifest = std::fs::read_to_string(app.join("carrot.toml")).unwrap();
    assert!(!manifest.contains("kit ="), "{manifest}");
    let out = carrot(&["remove", "widget"], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn target_selection_flags() {
    let root = temp_dir("355");
    let home = root.join("home");
    let app = root.join("app");
    write_file(&app.join("carrot.toml"), "[package]\nname = \"dual\"\nversion = \"0.1.0\"\n");
    write_file(&app.join("src/main.ct"), "fn main() { println(\"main\") }\n");
    write_file(&app.join("src/bin/extra.ct"), "fn main() { println(\"extra\") }\n");
    write_file(&app.join("examples/demo.ct"), "fn main() { println(\"demo\") }\n");
    write_file(&app.join("tests/it.ct"), "test \"it works\" {\n    assert(1 == 1)?\n}\n");
    write_file(&app.join("benches/b.ct"), "bench \"b\" {\n    let _ = 1\n}\n");

    // `run --bin` names one binary; a typo suggests the closest (issues #355, #364).
    let out = carrot(&["run", "--bin", "extra"], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "extra");
    let out = carrot(&["run", "--bin", "exta"], &app, &home);
    assert!(!out.status.success());
    let text = stderr(&out);
    assert!(text.contains("did you mean `extra`?"), "{text}");
    assert!(text.contains("its binaries are: dual, extra"), "{text}");

    // `build --bins` builds every binary; `build --bin <name> -o` exactly one.
    let out = carrot(&["build", "--bins"], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(exe(&app.join("dual")).is_file(), "main binary missing");
    assert!(exe(&app.join("extra")).is_file(), "extra binary missing");
    let only = root.join("only");
    let out = carrot(&["build", "--bin", "extra", "-o", only.to_str().unwrap()], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(only.is_file() || exe(&only).is_file(), "-o output missing beside {}", only.display());

    // Conflicting selections are usage errors.
    let out = carrot(&["build", "--bin", "extra", "--bins"], &app, &home);
    assert_eq!(out.status.code(), Some(2));
    let out = carrot(&["run", "--all-targets"], &app, &home);
    assert_eq!(out.status.code(), Some(2));

    // `check --all-targets` checks the binaries, the example, the integration test, and the bench.
    let out = carrot(&["check", "--all-targets"], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(stderr(&out).contains("checking bin extra"), "{}", stderr(&out));

    // Two broken targets both report, and the summary names them (per-target errors, BT11).
    write_file(&app.join("examples/demo.ct"), "fn main( {\n");
    write_file(&app.join("benches/b.ct"), "bench \"b\" {\n    let _ = nope\n}\n");
    let out = carrot(&["check", "--all-targets"], &app, &home);
    assert!(!out.status.success());
    let text = stderr(&out);
    assert!(text.contains("example demo") && text.contains("bench b"), "{text}");
    assert!(text.contains("targets failed: example demo, bench b"), "{text}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn test_lib_runs_only_the_library_tests() {
    let root = temp_dir("355-lib");
    let home = root.join("home");
    let app = root.join("app");
    write_file(&app.join("carrot.toml"), "[package]\nname = \"mathlib\"\nversion = \"0.1.0\"\n");
    write_file(
        &app.join("src/lib.ct"),
        "fn double(x: i64): i64 {\n    x * 2\n}\n\ntest \"unit double\" {\n    assert(double(3) == 6)?\n}\n",
    );
    write_file(
        &app.join("tests/integration.ct"),
        "use mathlib.double\n\ntest \"integration double\" {\n    assert(double(10) == 20)?\n}\n",
    );
    // A doc comment with a code block is a doc test the default run includes.
    write_file(
        &app.join("src/lib.ct"),
        "/// Doubles.\n///\n/// ```\n/// use mathlib.double\n/// fn main() { println(\"{double(2)}\") }\n/// ```\nfn double(x: i64): i64 {\n    x * 2\n}\n\ntest \"unit double\" {\n    assert(double(3) == 6)?\n}\n",
    );

    let all = carrot(&["test", "--list"], &app, &home);
    assert!(all.status.success(), "{}", stderr(&all));
    assert!(stdout(&all).contains("integration double"), "{}", stdout(&all));

    let lib = carrot(&["test", "--lib", "--list"], &app, &home);
    assert!(lib.status.success(), "{}", stderr(&lib));
    let listed = stdout(&lib);
    assert!(listed.contains("unit double"), "{listed}");
    assert!(!listed.contains("integration double"), "{listed}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn frozen_refuses_to_update_the_lockfile() {
    let root = temp_dir("357");
    let home = root.join("home");
    library(&root.join("lib"), "lib", "0.1.0", "fn f(): i64 { 1 }\n");
    let app = root.join("app");
    write_file(&app.join("carrot.toml"), "[package]\nname = \"app\"\nversion = \"0.1.0\"\n");
    write_file(&app.join("src/main.ct"), "fn main() {}\n");
    let out = carrot(&["add", "lib", "--path", "../lib"], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));
    let lock_before = std::fs::read_to_string(app.join("carrot.lock")).unwrap();

    // The library moves to 0.2.0: the lockfile is stale.
    library(&root.join("lib"), "lib", "0.2.0", "fn f(): i64 { 1 }\n");
    let out = carrot(&["check", "--frozen"], &app, &home);
    assert!(!out.status.success());
    let text = stderr(&out);
    assert!(text.contains("--locked/--frozen forbids updating it"), "{text}");
    assert!(text.contains("`lib` is version 0.2.0 but carrot.lock records 0.1.0"), "{text}");
    assert!(text.contains("`carrot update`"), "{text}");
    assert_eq!(std::fs::read_to_string(app.join("carrot.lock")).unwrap(), lock_before, "--frozen wrote the lockfile");

    // Without the flag the lockfile is brought up to date.
    let out = carrot(&["check"], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));
    assert!(std::fs::read_to_string(app.join("carrot.lock")).unwrap().contains("0.2.0"));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn patch_override_replaces_a_dependency() {
    let root = temp_dir("383");
    let home = root.join("home");
    library(&root.join("liborig"), "lib", "0.1.0", "fn value(): i64 { 1 }\n");
    library(&root.join("libfork"), "lib", "0.1.1", "fn value(): i64 { 2 }\n");
    let app = root.join("app");
    write_file(
        &app.join("carrot.toml"),
        "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\nlib = { path = \"../liborig\" }\n\n\
         [patch]\nlib = { path = \"../libfork\" }\ngone = { path = \"../libfork\" }\n",
    );
    write_file(&app.join("src/main.ct"), "use lib.value\n\nfn main() { println(\"{value()}\") }\n");

    let out = carrot(&["run"], &app, &home);
    assert!(out.status.success(), "{}", stderr(&out));
    assert_eq!(stdout(&out).trim(), "2", "the patch, not the original, ran");
    let text = stderr(&out);
    assert!(text.contains("warning: "), "{text}");
    assert!(text.contains("`[patch]` entry `gone`"), "{text}");
    assert!(text.contains("is not used"), "{text}");

    let lock = std::fs::read_to_string(app.join("carrot.lock")).expect("a patched graph is pinned");
    assert!(lock.contains("source = \"patch\""), "{lock}");
    assert!(lock.contains("0.1.1"), "{lock}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn publish_checks_metadata_dirty_tree_and_semver() {
    let root = temp_dir("358");
    let home = root.join("home");
    let reg = root.join("registry");
    let pkg = root.join("widge");
    let manifest = |license: bool| {
        let mut text = String::from("[package]\nname = \"widge\"\nversion = \"0.1.0\"\ndescription = \"A widget\"\n");
        if license {
            text.push_str("license = \"MIT\"\nrepository = \"https://example.com/widge\"\n");
        }
        text
    };
    write_file(&pkg.join("carrot.toml"), &manifest(true));
    write_file(&pkg.join("src/lib.ct"), "fn hello(): i64 { 42 }\nfn gone(): i64 { 1 }\n");
    write_file(&pkg.join("README.md"), "# widge\n");
    write_file(&pkg.join(".gitignore"), "target/\n");
    git(&["init", "-b", "main"], &pkg);
    git(&["add", "."], &pkg);
    git(&["commit", "-m", "v1"], &pkg);

    // The dry run lists exactly what would be uploaded (issue #358).
    let dry = carrot(&["publish", "--dry-run"], &pkg, &home);
    assert!(dry.status.success(), "{}", stderr(&dry));
    let listed = stdout(&dry);
    assert!(listed.contains("Verified widge@0.1.0"), "{listed}");
    assert!(listed.contains("Would publish"), "{listed}");
    assert!(listed.contains("src/lib.ct"), "{listed}");
    assert!(listed.contains("README.md"), "{listed}");

    // Missing license/metadata is an error naming the line to add.
    write_file(&pkg.join("carrot.toml"), &manifest(false));
    let out = carrot(&["publish", "--dry-run", "--allow-dirty"], &pkg, &home);
    assert!(!out.status.success());
    let text = stderr(&out);
    assert!(text.contains("has no `[package] license`"), "{text}");
    assert!(text.contains("license = \"MIT\""), "{text}");
    write_file(&pkg.join("carrot.toml"), &manifest(true));

    // A dirty tree refuses; --allow-dirty publishes anyway.
    write_file(&pkg.join("src/lib.ct"), "fn hello(): i64 { 42 }\nfn gone(): i64 { 1 }\n// touched\n");
    let out = carrot(&["publish", "--dry-run"], &pkg, &home);
    assert!(!out.status.success());
    assert!(stderr(&out).contains("uncommitted changes"), "{}", stderr(&out));
    assert!(stderr(&out).contains("--allow-dirty"), "{}", stderr(&out));

    // Publish 0.1.0, then a patch bump that removes a public function: the semver lint warns (issue #359)
    // but the publish succeeds.
    let login = carrot(&["login", "secret-token"], &pkg, &home);
    assert!(login.status.success(), "{}", stderr(&login));
    let first = carrot(&["publish", "--registry", reg.to_str().unwrap(), "--allow-dirty"], &pkg, &home);
    assert!(first.status.success(), "{}", stderr(&first));
    assert!(stdout(&first).contains("Published widge@0.1.0"));

    write_file(&pkg.join("carrot.toml"), &manifest(true).replace("0.1.0", "0.1.1"));
    write_file(&pkg.join("src/lib.ct"), "fn hello(): i64 { 43 }\n");
    let second = carrot(&["publish", "--registry", reg.to_str().unwrap(), "--allow-dirty"], &pkg, &home);
    assert!(second.status.success(), "{}", stderr(&second));
    let text = stderr(&second);
    assert!(text.contains("warning: "), "{text}");
    assert!(text.contains("breaking API change under a patch bump from 0.1.0 to 0.1.1"), "{text}");
    assert!(text.contains("fn gone was removed"), "{text}");

    // An HTTP registry is named as unsupported, with the format that is (issue #361).
    let out = carrot(&["search", "widge", "--registry", "https://example.com/reg"], &pkg, &home);
    assert!(!out.status.success());
    let text = stderr(&out);
    assert!(text.contains("HTTP registry"), "{text}");
    assert!(text.contains("not supported yet"), "{text}");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn registry_owner_logout_info_and_uninstall_commands() {
    let root = temp_dir("473");
    let home = root.join("home");
    let registry = root.join("registry");
    let app = root.join("app");
    std::fs::create_dir_all(&app).unwrap();
    write_file(
        &registry.join("index/widget.json"),
        r#"[{"name":"widget","version":"1.2.3","checksum":"sha256:abc","description":"A useful widget","yanked":false,"archive":"archives/widget-1.2.3.tar"},{"name":"widget","version":"1.3.0","checksum":"sha256:def","description":"A newer widget","yanked":true,"archive":"archives/widget-1.3.0.tar"}]"#,
    );

    let logged_in = carrot(&["login", "secret"], &app, &home);
    assert!(logged_in.status.success(), "{}", stderr(&logged_in));
    let extra_login = carrot(&["login", "other-secret", "--registry", "extra"], &app, &home);
    assert!(extra_login.status.success(), "{}", stderr(&extra_login));
    let extra_logout = carrot(&["logout", "--registry", "extra"], &app, &home);
    assert!(extra_logout.status.success(), "{}", stderr(&extra_logout));
    assert!(home.join("credentials.toml").is_file(), "logging out of one registry preserves other credentials");
    let add = carrot(&["owner", "add", "widget", "alice", "--registry", registry.to_str().unwrap()], &app, &home);
    assert!(add.status.success(), "{}", stderr(&add));
    assert_eq!(stdout(&add), "Updated owners for widget\n");
    let listed = carrot(&["owner", "list", "widget", "--registry", registry.to_str().unwrap()], &app, &home);
    assert!(listed.status.success(), "{}", stderr(&listed));
    assert_eq!(stdout(&listed), "alice\n");
    let info = carrot(&["info", "widget", "--registry", registry.to_str().unwrap()], &app, &home);
    assert!(info.status.success(), "{}", stderr(&info));
    assert_eq!(stdout(&info), "widget v1.2.3\nA useful widget\nchecksum: sha256:abc\nowners: alice\n");
    let remove = carrot(&["owner", "remove", "widget", "alice", "--registry", registry.to_str().unwrap()], &app, &home);
    assert!(remove.status.success(), "{}", stderr(&remove));
    let missing_owner =
        carrot(&["owner", "remove", "widget", "alice", "--registry", registry.to_str().unwrap()], &app, &home);
    assert!(!missing_owner.status.success());
    assert!(stderr(&missing_owner).contains("owner `alice` is not listed"));
    let unknown = carrot(&["info", "missing", "--registry", registry.to_str().unwrap()], &app, &home);
    assert!(!unknown.status.success());
    assert!(stderr(&unknown).contains("package `missing` not found"));
    let bad_owner = carrot(&["owner", "rename", "widget"], &app, &home);
    assert_eq!(bad_owner.status.code(), Some(2));
    assert!(stderr(&bad_owner).contains("unknown owner action `rename`"));
    let no_owner_package = carrot(&["owner", "list", "missing", "--registry", registry.to_str().unwrap()], &app, &home);
    assert!(!no_owner_package.status.success());
    assert!(stderr(&no_owner_package).contains("package `missing` not found"));
    assert_eq!(carrot(&["owner"], &app, &home).status.code(), Some(2));
    assert_eq!(carrot(&["info"], &app, &home).status.code(), Some(2));

    let bin_dir = home.join("bin");
    let binary = exe(&bin_dir.join("widget-tool"));
    write_file(&binary, "fixture binary");
    write_file(
        &home.join("installed.toml"),
        &format!(
            "[[package]]\nname = \"widget\"\nversion = \"1.2.3\"\nsource = \"path+/fixture\"\nbins = [\"{}\"]\n",
            binary.file_name().unwrap().to_string_lossy()
        ),
    );
    let uninstalled = carrot(&["uninstall", "widget"], &app, &home);
    assert!(uninstalled.status.success(), "{}", stderr(&uninstalled));
    assert_eq!(stdout(&uninstalled), "Uninstalled widget\n");
    assert!(!binary.exists());
    let absent_install = carrot(&["uninstall", "widget"], &app, &home);
    assert!(!absent_install.status.success());
    assert!(stderr(&absent_install).contains("package `widget` is not installed"));
    assert_eq!(carrot(&["uninstall"], &app, &home).status.code(), Some(2));

    let logged_out = carrot(&["logout"], &app, &home);
    assert!(logged_out.status.success(), "{}", stderr(&logged_out));
    assert_eq!(stdout(&logged_out), "Removed saved registry credentials\n");
    let no_credentials = carrot(&["logout"], &app, &home);
    assert!(no_credentials.status.success(), "{}", stderr(&no_credentials));
    assert_eq!(stdout(&no_credentials), "No saved registry credentials\n");
    let unexpected_logout_arg = carrot(&["logout", "extra"], &app, &home);
    assert_eq!(unexpected_logout_arg.status.code(), Some(2));
    let unauthorized =
        carrot(&["owner", "add", "widget", "bob", "--registry", registry.to_str().unwrap()], &app, &home);
    assert!(!unauthorized.status.success());
    assert!(stderr(&unauthorized).contains("no registry token found"));

    let _ = std::fs::remove_dir_all(&root);
}
