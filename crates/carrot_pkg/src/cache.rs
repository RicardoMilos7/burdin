//! Content-addressed package cache (`spec/packages.md`, PKG42).
//!
//! ```text
//! <home>/cache/pkg/<sha256-hex>/   verified files of one package, keyed by its content checksum
//! ```
//!
//! Entries are written to a temporary sibling directory and atomically renamed into place. On every read, the
//! directory's checksum is verified against its key; a corrupt entry is removed so the caller can recover by
//! re-fetching or restoring from a vendored copy.

use crate::resolve::checksum;
use carrot_query::lockfile::git_cache_dir;
use std::path::{Path, PathBuf};

/// The Carrot home directory (`CARROT_HOME`, or the platform application-data directory).
pub fn carrot_home() -> Result<PathBuf, String> {
    git_cache_dir()?.parent().map(Path::to_path_buf).ok_or_else(|| "cannot locate Carrot home directory".to_string())
}

/// The result of verifying a content-addressed cache entry.
#[derive(Debug, PartialEq, Eq)]
pub enum CacheStatus {
    /// The entry exists and its files match the expected checksum.
    Valid(PathBuf),
    /// The entry is not present in the cache.
    Missing,
    /// The entry exists but its files do not match the expected checksum.
    Corrupt { path: PathBuf, expected: String, actual: String },
}

/// The root directory of the content-addressed package cache: `<home>/cache/pkg`.
pub fn pkg_cache_dir() -> Result<PathBuf, String> {
    Ok(carrot_home()?.join("cache").join("pkg"))
}

/// Strips the optional `sha256:` prefix and validates that the remaining key is 64 hex digits.
fn normalize_key(sum: &str) -> Result<String, String> {
    let hex = sum.strip_prefix("sha256:").unwrap_or(sum);
    if hex.len() != 64 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("invalid sha256 checksum `{sum}`"));
    }
    Ok(hex.to_ascii_lowercase())
}

/// The path of the cache entry for `expected_checksum`.
pub fn entry_dir(expected_checksum: &str) -> Result<PathBuf, String> {
    let hex = normalize_key(expected_checksum)?;
    Ok(pkg_cache_dir()?.join(hex))
}

/// Checks whether the cache entry for `expected_checksum` is present and intact.
pub fn verify(expected_checksum: &str) -> Result<CacheStatus, String> {
    let hex = normalize_key(expected_checksum)?;
    let expected = format!("sha256:{hex}");
    let dir = pkg_cache_dir()?.join(&hex);
    if !dir.is_dir() {
        return Ok(CacheStatus::Missing);
    }
    let actual = checksum(&dir)?;
    if actual == expected {
        Ok(CacheStatus::Valid(dir))
    } else {
        Ok(CacheStatus::Corrupt { path: dir, expected, actual })
    }
}

/// Returns the cached directory for `expected_checksum` if it exists and passes verification.
/// If the entry is corrupt, it is removed so the caller can recover cleanly, and `Ok(None)` is returned.
pub fn get(expected_checksum: &str) -> Result<Option<PathBuf>, String> {
    match verify(expected_checksum)? {
        CacheStatus::Valid(dir) => Ok(Some(dir)),
        CacheStatus::Missing => Ok(None),
        CacheStatus::Corrupt { path, .. } => {
            let _ = std::fs::remove_dir_all(&path);
            Ok(None)
        }
    }
}

/// Stores `src_dir` in the content-addressed cache under `expected_checksum`.
/// Fails if `src_dir`'s checksum does not match `expected_checksum`.
pub fn put(src_dir: &Path, expected_checksum: &str) -> Result<PathBuf, String> {
    let hex = normalize_key(expected_checksum)?;
    let expected = format!("sha256:{hex}");
    let actual = checksum(src_dir)?;
    if actual != expected {
        return Err(format!("cannot cache {}: checksum is {actual}, expected {expected}", src_dir.display()));
    }
    let root = pkg_cache_dir()?;
    std::fs::create_dir_all(&root).map_err(|e| format!("cannot create {}: {e}", root.display()))?;
    let target = root.join(&hex);
    if target.is_dir() {
        if checksum(&target).ok().as_deref() == Some(expected.as_str()) {
            return Ok(target);
        }
        // Existing entry is corrupt; remove it before replacing.
        let _ = std::fs::remove_dir_all(&target);
    }
    let tmp = root.join(format!(".tmp-{hex}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    copy_tree(src_dir, &tmp, true)?;
    if std::fs::rename(&tmp, &target).is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
        if !target.is_dir() {
            return Err(format!("cannot move cached package to {}", target.display()));
        }
    }
    Ok(target)
}

/// Recovers a corrupt or missing cache entry from `src_dir` after verifying its checksum.
pub fn recover_from(expected_checksum: &str, src_dir: &Path) -> Result<PathBuf, String> {
    let dir = entry_dir(expected_checksum)?;
    if dir.exists() {
        let _ = std::fs::remove_dir_all(&dir);
    }
    put(src_dir, expected_checksum)
}

fn copy_tree(src: &Path, dst: &Path, top: bool) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("cannot create {}: {e}", dst.display()))?;
    let entries = std::fs::read_dir(src).map_err(|e| format!("cannot read {}: {e}", src.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("cannot read {}: {e}", src.display()))?;
        let name = entry.file_name();
        if top && (name == ".git" || name == "target") {
            continue;
        }
        if name == "carrot.lock" && (top || src.join("carrot.toml").is_file()) {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        let meta = entry.metadata().map_err(|e| format!("cannot stat {}: {e}", from.display()))?;
        if meta.is_dir() {
            copy_tree(&from, &to, false)?;
        } else if meta.is_file() {
            std::fs::copy(&from, &to)
                .map_err(|e| format!("cannot copy {} to {}: {e}", from.display(), to.display()))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn put_verify_corrupt_and_recover() {
        let root = std::env::temp_dir().join(format!("carrot-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let home = root.join("home");
        let pkg = root.join("pkg");
        std::fs::create_dir_all(pkg.join("src")).unwrap();
        std::fs::write(pkg.join("carrot.toml"), "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n").unwrap();
        std::fs::write(pkg.join("src/lib.ct"), "fn answer() -> i64 { 42 }\n").unwrap();

        let prev = std::env::var_os("CARROT_HOME");
        // SAFETY: unit test runs single-threaded for this env var or uses unique dir.
        unsafe { std::env::set_var("CARROT_HOME", &home) };

        let sum = checksum(&pkg).unwrap();
        assert_eq!(verify(&sum).unwrap(), CacheStatus::Missing);

        let cached = put(&pkg, &sum).unwrap();
        assert!(cached.is_dir());
        assert_eq!(verify(&sum).unwrap(), CacheStatus::Valid(cached.clone()));

        // Corrupt the cached entry.
        std::fs::write(cached.join("src/lib.ct"), "fn answer() -> i64 { 0 }\n").unwrap();
        assert!(matches!(verify(&sum).unwrap(), CacheStatus::Corrupt { .. }));

        // `get` detects corruption, removes the corrupt entry, and returns None.
        assert_eq!(get(&sum).unwrap(), None);
        assert!(!cached.exists());

        // `recover_from` restores the entry cleanly.
        let recovered = recover_from(&sum, &pkg).unwrap();
        assert_eq!(verify(&sum).unwrap(), CacheStatus::Valid(recovered));

        if let Some(v) = prev {
            unsafe { std::env::set_var("CARROT_HOME", v) };
        } else {
            unsafe { std::env::remove_var("CARROT_HOME") };
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
