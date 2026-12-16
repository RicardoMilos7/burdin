//! Portable names for the files of the official packages (`spec/ctlib.md`, CL19).
//!
//! The official packages are in a directory beside the compiler, which is somewhere else on every machine. What the
//! compiler keeps of them between runs, or ships in a release, names their files under `<packages>/` instead, as it
//! names the files of `std` under `<std>/`: a cache key, the location a trace frame or a panic reports, and the files an
//! `embed` read. Diagnostics, the editor, and the debugger keep the real paths.
//!
//! The loader of the packages says where the directory is ([`set_packages_root`]). Until it does, every path is its
//! own portable name.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

/// The prefix of a portable name.
pub const PACKAGES_PREFIX: &str = "<packages>/";

/// The directory of the official packages, as the loader gave it and as the paths of their files start.
static ROOT: RwLock<Option<Root>> = RwLock::new(None);

struct Root {
    given: PathBuf,
    /// The canonical directory with a separator at the end, as the paths of the packages' files start.
    text: String,
}

/// Records where the official packages are. The paths of their files are this directory, made canonical, followed by
/// the package's directory and file.
pub fn set_packages_root(root: &Path) {
    if ROOT.read().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|r| r.given == root) {
        return;
    }
    let canonical = root.canonicalize().unwrap_or_else(|_| root.to_path_buf());
    let mut text = path_text(&canonical);
    if !text.ends_with(['/', '\\']) {
        text.push(std::path::MAIN_SEPARATOR);
    }
    *ROOT.write().unwrap_or_else(|e| e.into_inner()) = Some(Root { given: root.to_path_buf(), text });
}

/// A path as text, without the extended-length prefix Windows gives a canonical path.
fn path_text(path: &Path) -> String {
    let text = path.display().to_string();
    match text.strip_prefix(r"\\?\") {
        Some(rest) if !rest.starts_with("UNC\\") => rest.to_string(),
        _ => text,
    }
}

/// The portable name of the file at `path`: `<packages>/json/src/json.ct` for a file of the official packages, and
/// `path` itself for any other.
pub fn portable_path(path: &str) -> Cow<'_, str> {
    let root = ROOT.read().unwrap_or_else(|e| e.into_inner());
    match root.as_ref().and_then(|root| path.strip_prefix(root.text.as_str())) {
        Some(rest) => Cow::Owned(format!("{PACKAGES_PREFIX}{}", rest.replace('\\', "/"))),
        None => Cow::Borrowed(path),
    }
}

/// The file a portable name stands for on this machine: the inverse of [`portable_path`].
pub fn resolve_portable(name: &str) -> PathBuf {
    let root = ROOT.read().unwrap_or_else(|e| e.into_inner());
    match (root.as_ref(), name.strip_prefix(PACKAGES_PREFIX)) {
        (Some(root), Some(rest)) => {
            let mut path = PathBuf::from(&root.text);
            path.extend(rest.split('/'));
            path
        }
        _ => PathBuf::from(name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_of_the_official_packages_has_a_portable_name_that_resolves_back() {
        let dir = std::env::temp_dir().join(format!("carrot-portable-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("json/src")).unwrap();
        set_packages_root(&dir);
        let file = dir.canonicalize().unwrap().join("json").join("src").join("json.ct");
        let text = path_text(&file);
        assert_eq!(portable_path(&text), "<packages>/json/src/json.ct");
        // The path as the compiler names files: without the extended-length prefix Windows gives a canonical one.
        assert_eq!(resolve_portable("<packages>/json/src/json.ct"), PathBuf::from(&text));
        assert_eq!(portable_path("/elsewhere/main.ct"), "/elsewhere/main.ct");
        assert_eq!(portable_path("<std>/list.ct"), "<std>/list.ct");
        assert_eq!(resolve_portable("/elsewhere/main.ct"), PathBuf::from("/elsewhere/main.ct"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
