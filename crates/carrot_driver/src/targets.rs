//! Discovery and staging of `examples/`, `tests/` (integration tests), and `benches/` targets (issue #349).
//!
//! Layout inside a package directory `<pkg>`:
//! - `examples/<name>.ct` or `examples/<name>/main.ct` -> example target `<name>`
//! - `tests/<name>.ct` or `tests/<name>/main.ct`       -> integration test target `<name>`
//! - `benches/<name>.ct` or `benches/<name>/main.ct`   -> benchmark target `<name>`
//!
//! Each target is staged into a lightweight wrapper package under `<target_dir>/carrot/<profile>/targets/<kind>/<name>/`
//! whose `carrot.toml` declares `<pkg_name> = { path = "<abs_pkg_dir>" }` whenever `<pkg>/src/lib.ct` exists, so
//! examples, integration tests, and benches import the package's public library API via standard `use <pkg_name>::...`.

use carrot_query::package;
use std::path::{Path, PathBuf};

/// Kind of auxiliary package target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TargetKind {
    Example,
    Test,
    Bench,
}

impl TargetKind {
    pub(crate) fn dir_name(self) -> &'static str {
        match self {
            Self::Example => "examples",
            Self::Test => "tests",
            Self::Bench => "benches",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Example => "example",
            Self::Test => "integration test",
            Self::Bench => "bench",
        }
    }
}

/// One discovered target under `examples/`, `tests/`, or `benches/`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct DiscoveredTarget {
    pub(crate) name: String,
    pub(crate) kind: TargetKind,
    /// Entry `.ct` file (`<kind>/<name>.ct` or `<kind>/<name>/main.ct`).
    pub(crate) entry: PathBuf,
    /// True when the target is a directory (`<kind>/<name>/main.ct`).
    pub(crate) is_dir: bool,
}

/// Discovers all targets of `kind` in `pkg_dir`, sorted by name.
pub(crate) fn discover(pkg_dir: &Path, kind: TargetKind) -> Vec<DiscoveredTarget> {
    let dir = pkg_dir.join(kind.dir_name());
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_file() && path.extension().and_then(|e| e.to_str()) == Some("ct") {
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                && !stem.is_empty()
            {
                found.push(DiscoveredTarget { name: stem.to_string(), kind, entry: path, is_dir: false });
            }
        } else if path.is_dir() {
            let main_bd = path.join("main.ct");
            if main_bd.is_file()
                && let Some(name) = path.file_name().and_then(|s| s.to_str())
                && !name.is_empty()
            {
                found.push(DiscoveredTarget { name: name.to_string(), kind, entry: main_bd, is_dir: true });
            }
        }
    }
    found.sort_by(|a, b| a.name.cmp(&b.name));
    found
}

/// Finds a specific target by name, returning an error listing available targets if missing.
pub(crate) fn find_by_name(pkg_dir: &Path, kind: TargetKind, name: &str) -> Result<DiscoveredTarget, String> {
    let all = discover(pkg_dir, kind);
    if let Some(t) = all.iter().find(|t| t.name == name) {
        return Ok(t.clone());
    }
    if all.is_empty() {
        Err(format!(
            "no {} `{name}` found: `{}` has no `{}/` targets",
            kind.label(),
            pkg_dir.display(),
            kind.dir_name()
        ))
    } else {
        let names: Vec<&str> = all.iter().map(|t| t.name.as_str()).collect();
        Err(format!(
            "no {} `{name}` found{} (available: {})",
            kind.label(),
            package::suggestion_text(name, &names),
            names.join(", ")
        ))
    }
}

/// Stages a synthetic wrapper package for `target` under `stage_root/<kind>/<name>` and returns its directory.
///
/// If `pkg_dir` has `src/lib.ct`, the wrapper's `carrot.toml` adds `<pkg_name> = { path = "<abs_pkg_dir>" }` under
/// `[dependencies]`, so the target can `use <pkg_name>::...` as a normal library dependency.
pub(crate) fn stage_wrapper(pkg_dir: &Path, target: &DiscoveredTarget, stage_root: &Path) -> Result<PathBuf, String> {
    let manifest_path = pkg_dir.join("carrot.toml");
    let pkg_name = if manifest_path.is_file() {
        let manifest = package::parse_manifest(&manifest_path)?;
        Some(manifest.name)
    } else {
        None
    };

    let stage_dir = stage_root.join(target.kind.dir_name()).join(&target.name);
    let src_dir = stage_dir.join("src");
    if stage_dir.exists() {
        let _ = std::fs::remove_dir_all(&stage_dir);
    }
    std::fs::create_dir_all(&src_dir).map_err(|e| format!("cannot create {}: {e}", src_dir.display()))?;

    // Copy target sources into `src/`.
    if target.is_dir {
        let target_dir = target.entry.parent().expect("main.ct has parent");
        copy_dir_all(target_dir, &src_dir)?;
    } else {
        std::fs::copy(&target.entry, src_dir.join("main.ct"))
            .map_err(|e| format!("cannot copy {}: {e}", target.entry.display()))?;
    }

    // Write wrapper `carrot.toml`.
    let wrapper_name = format!("__carrot_{}_{}", target.kind.dir_name(), sanitize_ident(&target.name));
    let mut toml = format!("[package]\nname = \"{wrapper_name}\"\nversion = \"0.1.0\"\n");

    let has_lib = pkg_dir.join("src").join("lib.ct").is_file();
    if has_lib && let Some(ref name) = pkg_name {
        let abs_pkg = pkg_dir.canonicalize().unwrap_or_else(|_| pkg_dir.to_path_buf());
        let escaped = abs_pkg.display().to_string().replace('\\', "\\\\").replace('"', "\\\"");
        toml.push_str(&format!("\n[dependencies]\n{name} = {{ path = \"{escaped}\" }}\n"));
    }

    std::fs::write(stage_dir.join("carrot.toml"), toml)
        .map_err(|e| format!("cannot write wrapper carrot.toml: {e}"))?;

    Ok(stage_dir)
}

fn sanitize_ident(name: &str) -> String {
    name.chars().map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' }).collect()
}

fn copy_dir_all(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("cannot create {}: {e}", dst.display()))?;
    let entries = std::fs::read_dir(src).map_err(|e| format!("cannot read {}: {e}", src.display()))?;
    for entry in entries.flatten() {
        let from = entry.path();
        let to = dst.join(entry.file_name());
        if from.is_dir() {
            copy_dir_all(&from, &to)?;
        } else {
            std::fs::copy(&from, &to).map_err(|e| format!("cannot copy {}: {e}", from.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn discovers_file_and_dir_targets_sorted() {
        let tmp = std::env::temp_dir().join(format!("carrot-targets-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(tmp.join("examples/beta")).unwrap();
        std::fs::write(tmp.join("examples/alpha.ct"), "fn main() {}").unwrap();
        std::fs::write(tmp.join("examples/beta/main.ct"), "fn main() {}").unwrap();
        std::fs::write(tmp.join("examples/README.md"), "ignore").unwrap();

        let found = discover(&tmp, TargetKind::Example);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "alpha");
        assert!(!found[0].is_dir);
        assert_eq!(found[1].name, "beta");
        assert!(found[1].is_dir);

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
