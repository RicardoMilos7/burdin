//! Black-box CLI tests for issues #345, #346, and #347:
//! - #345: content-addressed package cache, source replacement, and offline mode
//! - #346: `burdin update`, `burdin tree`, and `burdin metadata`
//! - #347: `burdin login`, `burdin publish`, `burdin yank`, and `burdin search`

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("burdin-bt-{label}-{}-{id}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn burdin(args: &[&str], cwd: &Path, home: &Path, extra_env: &[(&str, &str)]) -> Output {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_burdin"));
    cmd.args(args)
        .current_dir(cwd)
        .env("BURDIN_HOME", home)
        .env_remove("BURDIN_REGISTRY_TOKEN")
        .env_remove("BURDIN_REGISTRY")
        .env_remove("BURDIN_CONFIG");
    for (k, v) in extra_env {
        cmd.env(k, v);
    }
    cmd.output().expect("run burdin")
}

fn git(args: &[&str], cwd: &Path) -> String {
    let out = Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com", "-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(cwd)
        .output()
        .expect("run git");
    assert!(
        out.status.success(),
        "git {:?} failed:\nstdout: {}\nstderr: {}",
        args,
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn write_file(path: &Path, content: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, content).unwrap();
}

#[test]
fn issue_345_source_replacement_and_offline_mode() {
    let root = temp_dir("345");
    let home = root.join("home");

    // Create a git dependency repository.
    let repo = root.join("colors-repo");
    write_file(&repo.join("burdin.toml"), "[package]\nname = \"colors\"\nversion = \"1.0.0\"\n");
    write_file(&repo.join("src/lib.bd"), "fn red(): i64 { 1 }\n");
    git(&["init", "-b", "main"], &repo);
    git(&["add", "."], &repo);
    git(&["commit", "-m", "v1"], &repo);
    let url = repo.to_string_lossy().replace('\\', "/");

    // Create app depending on the git repo.
    let app = root.join("app");
    write_file(
        &app.join("burdin.toml"),
        &format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[dependencies]\ncolors = {{ git = \"{url}\", branch = \"main\" }}\n"
        ),
    );
    write_file(&app.join("src/main.bd"), "use colors\nfn main() { let _ = colors.red() }\n");

    // Vendor dependencies so we have a vendored copy + burdin.lock.
    let vend = burdin(&["vendor"], &app, &home, &[]);
    assert!(vend.status.success(), "vendor failed: {}", String::from_utf8_lossy(&vend.stderr));

    // Delete the git cache and original repo to prove source replacement works completely offline.
    let _ = std::fs::remove_dir_all(home.join("git"));
    let _ = std::fs::remove_dir_all(&repo);

    // Configure `.burdin/config.toml` source replacement to point to `vendor`.
    write_file(
        &app.join(".burdin/config.toml"),
        &format!(
            "[source.\"{}\"]\nreplace-with = \"vendored\"\n\n[source.vendored]\ndirectory = \"vendor\"\n",
            url.replace('\\', "\\\\")
        ),
    );

    // `burdin check --locked --offline` succeeds using the vendored source replacement.
    let chk = burdin(&["check", "--locked", "--offline"], &app, &home, &[]);
    assert!(
        chk.status.success(),
        "check --locked --offline failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&chk.stdout),
        String::from_utf8_lossy(&chk.stderr)
    );

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn issue_346_update_tree_and_metadata() {
    let root = temp_dir("346");
    let home = root.join("home");

    // Create a git dependency repository with two commits on `main`.
    let repo = root.join("greeter-repo");
    write_file(&repo.join("burdin.toml"), "[package]\nname = \"greeter\"\nversion = \"0.1.0\"\n");
    write_file(&repo.join("src/lib.bd"), "fn code(): i64 { 1 }\n");
    git(&["init", "-b", "main"], &repo);
    git(&["add", "."], &repo);
    git(&["commit", "-m", "v1"], &repo);
    let commit1 = git(&["rev-parse", "HEAD"], &repo);
    let url = repo.to_string_lossy().replace('\\', "/");

    // Create a local path dependency `util`.
    let util = root.join("util");
    write_file(&util.join("burdin.toml"), "[package]\nname = \"util\"\nversion = \"0.2.0\"\n");
    write_file(&util.join("src/lib.bd"), "fn two(): i64 { 2 }\n");

    // Create `app` depending on both `greeter` (git) and `util` (path).
    let app = root.join("app");
    write_file(
        &app.join("burdin.toml"),
        &format!(
            "[package]\nname = \"app\"\nversion = \"0.1.0\"\n\n[features]\ndefault = [\"fast\"]\nfast = []\n\n[dependencies]\ngreeter = {{ git = \"{url}\", branch = \"main\" }}\nutil = {{ path = \"../util\", version = \"^0.2\" }}\n"
        ),
    );
    write_file(&app.join("src/main.bd"), "fn main() {}\n");

    // Initial check creates burdin.lock pinned to commit1.
    let chk = burdin(&["check"], &app, &home, &[]);
    assert!(chk.status.success(), "initial check failed: {}", String::from_utf8_lossy(&chk.stderr));
    let lock1 = std::fs::read_to_string(app.join("burdin.lock")).unwrap();
    assert!(lock1.contains(&commit1));

    // Push a second commit to greeter-repo.
    write_file(&repo.join("burdin.toml"), "[package]\nname = \"greeter\"\nversion = \"0.1.1\"\n");
    write_file(&repo.join("src/lib.bd"), "fn code(): i64 { 2 }\n");
    git(&["add", "."], &repo);
    git(&["commit", "-m", "v2"], &repo);
    let commit2 = git(&["rev-parse", "HEAD"], &repo);

    // `burdin update --dry-run -p greeter` reports the update without modifying burdin.lock.
    let dry = burdin(&["update", "--dry-run", "-p", "greeter"], &app, &home, &[]);
    assert!(dry.status.success(), "update --dry-run failed: {}", String::from_utf8_lossy(&dry.stderr));
    let dry_out = String::from_utf8_lossy(&dry.stdout);
    assert!(dry_out.contains("Would update `greeter`"), "dry_out was: {dry_out}");
    assert!(std::fs::read_to_string(app.join("burdin.lock")).unwrap().contains(&commit1));

    // `burdin update -p greeter` updates burdin.lock to commit2.
    let upd = burdin(&["update", "-p", "greeter"], &app, &home, &[]);
    assert!(upd.status.success(), "update failed: {}", String::from_utf8_lossy(&upd.stderr));
    let upd_out = String::from_utf8_lossy(&upd.stdout);
    assert!(upd_out.contains("Updated `greeter`"), "upd_out was: {upd_out}");
    assert!(std::fs::read_to_string(app.join("burdin.lock")).unwrap().contains(&commit2));

    // Unknown package fails cleanly.
    let bad_upd = burdin(&["update", "-p", "nonexistent"], &app, &home, &[]);
    assert!(!bad_upd.status.success());

    // `burdin tree` prints app, greeter, and util.
    let tr = burdin(&["tree"], &app, &home, &[]);
    assert!(tr.status.success(), "tree failed: {}", String::from_utf8_lossy(&tr.stderr));
    let tr_out = String::from_utf8_lossy(&tr.stdout);
    assert!(tr_out.contains("app v0.1.0"), "tree: {tr_out}");
    assert!(tr_out.contains("greeter v0.1.1"), "tree: {tr_out}");
    assert!(tr_out.contains("util v0.2.0"), "tree: {tr_out}");

    // `burdin tree --depth 0` prints only the root.
    let tr0 = burdin(&["tree", "--depth", "0"], &app, &home, &[]);
    assert!(tr0.status.success());
    let tr0_out = String::from_utf8_lossy(&tr0.stdout);
    assert!(!tr0_out.contains("util"), "depth 0 should omit deps: {tr0_out}");

    // `burdin tree --invert util` shows app depends on util.
    let inv = burdin(&["tree", "--invert", "util"], &app, &home, &[]);
    assert!(inv.status.success());
    let inv_out = String::from_utf8_lossy(&inv.stdout);
    assert!(inv_out.contains("util v0.2.0") && inv_out.contains("app v0.1.0"), "invert: {inv_out}");

    // `burdin metadata` emits valid JSON with packages, targets, features, resolve.
    let md = burdin(&["metadata", "--format-version", "1"], &app, &home, &[]);
    assert!(md.status.success(), "metadata failed: {}", String::from_utf8_lossy(&md.stderr));
    let md_out = String::from_utf8_lossy(&md.stdout);
    assert!(md_out.contains("\"version\":1"), "metadata: {md_out}");
    assert!(md_out.contains("\"name\":\"app\""), "metadata: {md_out}");
    assert!(md_out.contains("\"name\":\"greeter\""), "metadata: {md_out}");
    assert!(md_out.contains("\"name\":\"util\""), "metadata: {md_out}");
    assert!(md_out.contains("\"resolve\":{"), "metadata: {md_out}");

    // `burdin metadata --no-deps` omits resolve and only includes workspace members.
    let md_no = burdin(&["metadata", "--no-deps"], &app, &home, &[]);
    assert!(md_no.status.success());
    let md_no_out = String::from_utf8_lossy(&md_no.stdout);
    assert!(md_no_out.contains("\"name\":\"app\""), "metadata --no-deps: {md_no_out}");
    assert!(!md_no_out.contains("\"version\":\"0.2.0\""), "metadata --no-deps: {md_no_out}");
    assert!(md_no_out.contains("\"resolve\":null"), "metadata --no-deps: {md_no_out}");

    // Unsupported format version fails with exit 2.
    let md_bad = burdin(&["metadata", "--format-version", "99"], &app, &home, &[]);
    assert_eq!(md_bad.status.code(), Some(2));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn issue_347_login_publish_yank_and_search() {
    let root = temp_dir("347");
    let home = root.join("home");
    let reg = root.join("registry");
    let reg_str = reg.to_string_lossy().to_string();

    let pkg = root.join("mylib");
    write_file(
        &pkg.join("burdin.toml"),
        "[package]\nname = \"mylib\"\nversion = \"0.1.0\"\ndescription = \"A tiny test library\"\n",
    );
    write_file(&pkg.join("src/lib.bd"), "fn hello() -> i64 { 42 }\n");

    // `publish --dry-run` works without authentication.
    let dry = burdin(&["publish", "--dry-run"], &pkg, &home, &[]);
    assert!(dry.status.success(), "dry-run failed: {}", String::from_utf8_lossy(&dry.stderr));
    assert!(String::from_utf8_lossy(&dry.stdout).contains("Verified mylib@0.1.0"));

    // `publish` without a token fails.
    let unauth = burdin(&["publish", "--registry", &reg_str], &pkg, &home, &[]);
    assert!(!unauth.status.success());
    assert!(String::from_utf8_lossy(&unauth.stderr).contains("no registry token"));

    // `burdin login` saves token in BURDIN_HOME/credentials.toml (outside the repo).
    let login = burdin(&["login", "secret-token-123"], &pkg, &home, &[]);
    assert!(login.status.success(), "login failed: {}", String::from_utf8_lossy(&login.stderr));
    assert!(home.join("credentials.toml").is_file());
    assert!(!pkg.join("credentials.toml").exists());

    // `burdin publish` succeeds using the saved token.
    let pub1 = burdin(&["publish", "--registry", &reg_str], &pkg, &home, &[]);
    assert!(pub1.status.success(), "publish failed: {}", String::from_utf8_lossy(&pub1.stderr));
    assert!(String::from_utf8_lossy(&pub1.stdout).contains("Published mylib@0.1.0"));

    // Publishing the same version again fails.
    let dup = burdin(&["publish", "--registry", &reg_str], &pkg, &home, &[]);
    assert!(!dup.status.success());
    assert!(String::from_utf8_lossy(&dup.stderr).contains("already published"));

    // `burdin search` finds the published package.
    let srch = burdin(&["search", "mylib", "--registry", &reg_str], &pkg, &home, &[]);
    assert!(srch.status.success(), "search failed: {}", String::from_utf8_lossy(&srch.stderr));
    let srch_out = String::from_utf8_lossy(&srch.stdout);
    assert!(srch_out.contains("mylib = \"0.1.0\""), "search output: {srch_out}");
    assert!(srch_out.contains("A tiny test library"), "search output: {srch_out}");

    // `burdin yank` using BURDIN_REGISTRY_TOKEN (CI mode, no credentials file needed).
    let empty_home = root.join("ci-home");
    let yk = burdin(
        &["yank", "mylib@0.1.0", "--registry", &reg_str],
        &pkg,
        &empty_home,
        &[("BURDIN_REGISTRY_TOKEN", "ci-secret")],
    );
    assert!(yk.status.success(), "yank failed: {}", String::from_utf8_lossy(&yk.stderr));
    assert!(String::from_utf8_lossy(&yk.stdout).contains("Yanked mylib@0.1.0"));

    // Yanked package no longer appears in search.
    let srch2 = burdin(&["search", "mylib", "--registry", &reg_str], &pkg, &home, &[]);
    assert!(srch2.status.success());
    assert!(String::from_utf8_lossy(&srch2.stdout).contains("No packages found"));

    // `burdin yank --undo` restores it.
    let unyk = burdin(
        &["yank", "mylib@0.1.0", "--undo", "--registry", &reg_str],
        &pkg,
        &empty_home,
        &[("BURDIN_REGISTRY_TOKEN", "ci-secret")],
    );
    assert!(unyk.status.success(), "unyank failed: {}", String::from_utf8_lossy(&unyk.stderr));
    assert!(String::from_utf8_lossy(&unyk.stdout).contains("Unyanked mylib@0.1.0"));

    let srch3 = burdin(&["search", "mylib", "--registry", &reg_str], &pkg, &home, &[]);
    assert!(srch3.status.success());
    assert!(String::from_utf8_lossy(&srch3.stdout).contains("mylib = \"0.1.0\""));

    let _ = std::fs::remove_dir_all(&root);
}
