//! `carrot add --git` and `sync` against a local repository, end to end without the driver: the cache layout, the
//! pinned commit, the checksum, `--locked`, and the loader reading the checkout the lockfile pins
//! (`spec/packages.md`, PKG3-PKG8). One test, because it points `CARROT_HOME` at its own directory.

use carrot_pkg::add::{Request, Source, add};
use carrot_pkg::resolve::{Synced, sync};
use carrot_query::lockfile::{self, GitRef};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The tests set `CARROT_HOME`, which is process-wide, so they take turns.
static ENV: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(["-c", "init.defaultBranch=main", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false"])
        .args(["-c", "core.autocrlf=false", "-c", "user.name=carrot", "-c", "user.email=carrot@example.com"])
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git runs");
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

fn package(dir: &Path, name: &str, body: &str) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(dir.join("carrot.toml"), format!("[package]\nname = \"{name}\"\nversion = \"1.0.0\"\n")).unwrap();
    fs::write(dir.join("src").join(format!("{name}.ct")), body).unwrap();
}

/// A `file://` URL for a local directory, as `git clone` accepts it on every platform.
fn file_url(path: &Path) -> String {
    let text = carrot_query::package::source_path_text(&path.canonicalize().unwrap()).replace('\\', "/");
    if text.starts_with('/') { format!("file://{text}") } else { format!("file:///{text}") }
}

#[test]
fn a_git_dependency_is_added_pinned_checked_and_loaded() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipped: no git on PATH");
        return;
    }
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let work: PathBuf = std::env::temp_dir().join(format!("carrot-pkg-git-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();
    // SAFETY: the tests take `ENV` in turn, so no other thread reads the variable while it is set.
    unsafe { std::env::set_var("CARROT_HOME", work.join("home")) };

    let repo = work.join("colors");
    package(&repo, "colors", "fn shade(): i32 {\n    1\n}\n");
    git(&repo, &["init", "--quiet"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "--quiet", "-m", "one"]);
    git(&repo, &["tag", "v1"]);
    let v1 = git(&repo, &["rev-parse", "HEAD"]);
    fs::write(repo.join("src").join("colors.ct"), "fn shade(): i32 {\n    2\n}\n").unwrap();
    git(&repo, &["commit", "--quiet", "-am", "two"]);
    let url = file_url(&repo);

    let app = work.join("app");
    package(&app, "app", "fn main() {}\n");
    fs::rename(app.join("src").join("app.ct"), app.join("src").join("main.ct")).unwrap();
    let request = Request::plain(
        app.clone(),
        None,
        Source::Git { url: url.clone(), reference: GitRef::Tag("v1".into()), subdir: None },
    );
    let added = add(&request).unwrap();
    assert_eq!(added.name, "colors");
    assert_eq!(added.source, format!("git {url}, tag v1, commit {}", &v1[..12]));
    assert!(
        fs::read_to_string(app.join("carrot.toml"))
            .unwrap()
            .contains(&format!("colors = {{ git = \"{url}\", tag = \"v1\" }}"))
    );

    let lock = lockfile::read(&app).unwrap().expect("a lockfile");
    let colors = lock.package("colors").unwrap();
    let source = colors.git.as_ref().unwrap();
    assert_eq!(source.commit, v1);
    assert_eq!(source.reference, GitRef::Tag("v1".into()));
    let checkout = lockfile::git_checkout_dir(&url, &v1).unwrap();
    assert!(checkout.join("carrot.toml").is_file(), "no checkout at {}", checkout.display());
    assert!(!checkout.join(".git").exists());
    assert_eq!(colors.checksum.as_deref(), Some(carrot_pkg::resolve::checksum(&checkout).unwrap().as_str()));
    assert_eq!(fs::read_to_string(checkout.join("src").join("colors.ct")).unwrap(), "fn shade(): i32 {\n    1\n}\n");

    // The lockfile matches, so `--locked` passes, and the loader reads the pinned checkout.
    assert_eq!(sync(&app, true).unwrap(), Synced::UpToDate);
    let workspace = carrot_query::package::load(&app).unwrap();
    let loaded = workspace.packages.iter().find(|p| p.name == "colors").unwrap();
    assert_eq!(loaded.dir.as_deref().map(|d| d.canonicalize().unwrap()), Some(checkout.canonicalize().unwrap()));

    // A changed checkout fails the checksum.
    fs::write(checkout.join("src").join("colors.ct"), "changed\n").unwrap();
    let error = sync(&app, false).unwrap_err();
    assert!(error.contains("do not match the checksum"), "{error}");
    fs::remove_dir_all(&checkout).unwrap();
    assert_eq!(sync(&app, true).unwrap(), Synced::UpToDate, "deleting the checkout fetches it again");

    let _ = fs::remove_dir_all(&work);
}

#[test]
fn a_workspace_locks_every_member() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipped: no git on PATH");
        return;
    }
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let work: PathBuf = std::env::temp_dir().join(format!("carrot-pkg-workspace-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();
    // SAFETY: the tests take `ENV` in turn, so no other thread reads the variable while it is set.
    unsafe { std::env::set_var("CARROT_HOME", work.join("home")) };

    let repo = work.join("colors");
    package(&repo, "colors", "fn shade(): i32 {\n    1\n}\n");
    git(&repo, &["init", "--quiet"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "--quiet", "-m", "one"]);
    let url = file_url(&repo);

    // A virtual root with two members: `app` reaches the git dependency, `lib` depends on `app`.
    let root = work.join("ws");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("carrot.toml"), "[workspace]\nmembers = [\"app\", \"lib\"]\n").unwrap();
    let app = root.join("app");
    package(&app, "app", "fn main() {}\n");
    fs::write(
        app.join("carrot.toml"),
        format!("[package]\nname = \"app\"\nversion = \"1.0.0\"\n\n[dependencies]\ncolors = {{ git = \"{url}\" }}\n"),
    )
    .unwrap();
    let lib = root.join("lib");
    package(&lib, "lib", "fn plus(): i32 {\n    1\n}\n");
    fs::write(
        lib.join("carrot.toml"),
        "[package]\nname = \"lib\"\nversion = \"1.0.0\"\n\n[dependencies]\napp = { path = \"../app\" }\n",
    )
    .unwrap();

    // A command in a member's directory writes one lockfile, at the workspace root, with every member in it.
    sync(&lib, false).unwrap();
    assert!(root.join("carrot.lock").is_file(), "no lockfile at the workspace root");
    assert!(!lib.join("carrot.lock").exists(), "a member wrote its own lockfile");
    let lock = lockfile::read(&root).unwrap().expect("a lockfile");
    for name in ["app", "colors", "lib"] {
        assert!(lock.package(name).is_some(), "carrot.lock has no `{name}`");
    }
    assert_eq!(sync(&root, true).unwrap(), Synced::UpToDate);

    let _ = fs::remove_dir_all(&work);
}

#[test]
fn monorepo_subdirectories_at_one_pinned_commit_are_added_locked_and_loaded() {
    if Command::new("git").arg("--version").output().is_err() {
        eprintln!("skipped: no git on PATH");
        return;
    }
    let _guard = ENV.lock().unwrap_or_else(|e| e.into_inner());
    let work: PathBuf = std::env::temp_dir().join(format!("carrot-pkg-git-subdir-{}", std::process::id()));
    let _ = fs::remove_dir_all(&work);
    fs::create_dir_all(&work).unwrap();
    // SAFETY: the tests take `ENV` in turn, so no other thread reads the variable while it is set.
    unsafe { std::env::set_var("CARROT_HOME", work.join("home")) };

    let repo = work.join("mono");
    package(&repo.join("packages/alpha"), "alpha", "fn one(): i32 {\n    1\n}\n");
    package(&repo.join("packages/beta"), "beta", "fn two(): i32 {\n    2\n}\n");
    package(&repo.join("packages/beta_alt"), "beta", "fn two(): i32 {\n    20\n}\n");
    // Also place a package at the root so root + subdir coexist at the same commit.
    package(&repo, "monoroot", "fn zero(): i32 {\n    0\n}\n");
    git(&repo, &["init", "--quiet"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "--quiet", "-m", "one"]);
    git(&repo, &["tag", "v1"]);
    let v1 = git(&repo, &["rev-parse", "HEAD"]);
    fs::write(repo.join("packages/alpha/src/alpha.ct"), "fn one(): i32 {\n    10\n}\n").unwrap();
    git(&repo, &["commit", "--quiet", "-am", "two"]);
    let url = file_url(&repo);

    let app = work.join("app");
    package(&app, "app", "fn main() {}\n");
    fs::rename(app.join("src/app.ct"), app.join("src/main.ct")).unwrap();

    // Add alpha, beta, and root from the same repo and commit.
    let added_alpha = add(&Request::plain(
        app.clone(),
        None,
        Source::Git { url: url.clone(), reference: GitRef::Tag("v1".into()), subdir: Some("packages/alpha/".into()) },
    ))
    .unwrap();
    assert_eq!(added_alpha.name, "alpha");
    assert_eq!(added_alpha.source, format!("git {url}, tag v1, subdir packages/alpha, commit {}", &v1[..12]));

    let added_beta = add(&Request::plain(
        app.clone(),
        None,
        Source::Git { url: url.clone(), reference: GitRef::Tag("v1".into()), subdir: Some("packages/beta".into()) },
    ))
    .unwrap();
    assert_eq!(added_beta.name, "beta");

    let added_root = add(&Request::plain(
        app.clone(),
        None,
        Source::Git { url: url.clone(), reference: GitRef::Tag("v1".into()), subdir: None },
    ))
    .unwrap();
    assert_eq!(added_root.name, "monoroot");

    let manifest_before = fs::read_to_string(app.join("carrot.toml")).unwrap();
    let lock_before = fs::read_to_string(app.join("carrot.lock")).unwrap();
    assert!(
        manifest_before.contains(&format!("alpha = {{ git = \"{url}\", tag = \"v1\", subdir = \"packages/alpha\" }}"))
    );
    assert!(
        manifest_before.contains(&format!("beta = {{ git = \"{url}\", tag = \"v1\", subdir = \"packages/beta\" }}"))
    );
    assert!(manifest_before.contains(&format!("monoroot = {{ git = \"{url}\", tag = \"v1\" }}")));

    // Invalid, escaping, and missing subdirs fail without touching manifest or lockfile.
    for (bad, needle) in [
        ("../outside", "`..`"),
        ("/abs/path", "relative path"),
        (".", "omit `subdir`"),
        ("packages/missing", "does not exist"),
    ] {
        let err = add(&Request::plain(
            app.clone(),
            Some("bad".into()),
            Source::Git { url: url.clone(), reference: GitRef::Tag("v1".into()), subdir: Some(bad.into()) },
        ))
        .unwrap_err();
        assert!(err.contains(needle), "subdir={bad:?}: {err}");
        assert_eq!(fs::read_to_string(app.join("carrot.toml")).unwrap(), manifest_before);
        assert_eq!(fs::read_to_string(app.join("carrot.lock")).unwrap(), lock_before);
    }

    // Lockfile records exact subdir for alpha and beta and omits it for monoroot.
    let lock = lockfile::read(&app).unwrap().expect("a lockfile");
    let alpha = lock.package("alpha").unwrap().git.as_ref().unwrap();
    let beta = lock.package("beta").unwrap().git.as_ref().unwrap();
    let monoroot = lock.package("monoroot").unwrap().git.as_ref().unwrap();
    assert_eq!(alpha.commit, v1);
    assert_eq!(beta.commit, v1);
    assert_eq!(monoroot.commit, v1);
    assert_eq!(alpha.subdir.as_deref(), Some("packages/alpha"));
    assert_eq!(beta.subdir.as_deref(), Some("packages/beta"));
    assert_eq!(monoroot.subdir, None);

    // `--locked` passes and loader resolves each package to its chosen directory.
    assert_eq!(sync(&app, true).unwrap(), Synced::UpToDate);
    let checkout = lockfile::git_checkout_dir(&url, &v1).unwrap().canonicalize().unwrap();
    let loaded = carrot_query::package::load(&app).unwrap();
    let dir_of = |name: &str| {
        loaded.packages.iter().find(|p| p.name == name).unwrap().dir.as_deref().unwrap().canonicalize().unwrap()
    };
    assert_eq!(dir_of("alpha"), checkout.join("packages/alpha"));
    assert_eq!(dir_of("beta"), checkout.join("packages/beta"));
    assert_eq!(dir_of("monoroot"), checkout);

    // `tree` and `metadata` resolve and show subdir packages.
    let tree = carrot_pkg::tree::render_tree(&app, &carrot_pkg::tree::TreeOptions::default()).unwrap();
    assert!(
        tree.contains("alpha v1.0.0") && tree.contains("beta v1.0.0") && tree.contains("monoroot v1.0.0"),
        "{tree}"
    );
    let metadata =
        carrot_pkg::metadata::collect_metadata(&app, &carrot_pkg::metadata::MetadataOptions::default()).unwrap();
    assert!(metadata.contains("?subdir=packages/alpha"), "{metadata}");
    assert!(metadata.contains("?subdir=packages/beta"), "{metadata}");

    // Changing a dependency's subdir is detected by `--locked` and reported in `differences`.
    let changed_manifest = manifest_before.replace("subdir = \"packages/beta\"", "subdir = \"packages/beta_alt\"");
    fs::write(app.join("carrot.toml"), &changed_manifest).unwrap();
    let err = sync(&app, true).unwrap_err();
    assert!(err.contains("subdir packages/beta_alt") && err.contains("not in carrot.lock"), "{err}");
    let updated = carrot_pkg::resolve::resolve(&app, None, Some(&lock), false).unwrap();
    let diffs = carrot_pkg::resolve::differences(Some(&lock), &updated.lock).join("\n");
    assert!(diffs.contains("subdir packages/beta_alt") && diffs.contains("subdir packages/beta"), "{diffs}");

    let _ = fs::remove_dir_all(&work);
}
