//! `carrot add`: one dependency into `carrot.toml`, resolved, and `carrot.lock` brought up to date
//! (`spec/packages.md`, PKG11-PKG14).
//!
//! The command resolves the new dependency and the whole graph against the manifest it is about to write, and
//! writes nothing until that succeeded, so a failed `add` leaves both files as they were. The manifest is edited as
//! text: one line in `[dependencies]` is added or replaced and every other line, comment, and blank line stays.

use crate::git;
use crate::resolve;
use carrot_query::lockfile::{self, GitRef, quote};
use carrot_query::package::{self, is_ident, source_path_text};
use carrot_query::workspace;
use std::path::{Component, Path, PathBuf};

/// Where the new dependency comes from, as the command line gave it.
pub enum Source {
    /// A directory, relative to the working directory or absolute.
    Path(PathBuf),
    Git {
        url: String,
        reference: GitRef,
        subdir: Option<String>,
    },
}

pub struct Request {
    /// The directory of the `carrot.toml` to edit.
    pub manifest_dir: PathBuf,
    /// The name `use` reaches the dependency by; `None` takes the dependency's package name.
    pub name: Option<String>,
    pub source: Source,
    /// `--dev`: declare in `[dev-dependencies]` instead of `[dependencies]` (PKG55).
    pub dev: bool,
    /// `--optional`: declare `optional = true` (PKG55); only with a normal dependency.
    pub optional: bool,
    /// `--version <req>`: a SemVer requirement written beside the source (PKG38).
    pub version: Option<String>,
    /// `--features <list>`: features of the dependency to enable (PKG25).
    pub features: Vec<String>,
    /// `--no-default-features`: declare `default-features = false` (PKG25).
    pub default_features: bool,
}

impl Request {
    /// A plain dependency: no table choice, no extras.
    pub fn plain(manifest_dir: PathBuf, name: Option<String>, source: Source) -> Request {
        Request {
            manifest_dir,
            name,
            source,
            dev: false,
            optional: false,
            version: None,
            features: Vec::new(),
            default_features: true,
        }
    }
}

/// The extra inline-table entries `add` writes from a request, each starting with `, ` (PKG55).
fn extras_text(request: &Request) -> String {
    let mut out = String::new();
    if let Some(version) = &request.version {
        out.push_str(&format!(", version = {}", quote(version)));
    }
    if request.optional {
        out.push_str(", optional = true");
    }
    if !request.default_features {
        out.push_str(", default-features = false");
    }
    if !request.features.is_empty() {
        let items: Vec<String> = request.features.iter().map(|f| quote(f)).collect();
        out.push_str(&format!(", features = [{}]", items.join(", ")));
    }
    out
}

/// What `add` did, for the command's report.
#[derive(Debug)]
pub struct Added {
    pub name: String,
    /// The manifest already had a dependency by this name, and its line was replaced.
    pub replaced: bool,
    /// The source as the report shows it: `path ../lib`, or `git <url>, tag v1, commit 1a2b3c4d5e6f`.
    pub source: String,
}

pub fn add(request: &Request) -> Result<Added, String> {
    let manifest_dir = request
        .manifest_dir
        .canonicalize()
        .map_err(|e| format!("cannot open {}: {e}", request.manifest_dir.display()))?;
    let manifest_path = manifest_dir.join("carrot.toml");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("cannot read {}: {e}", source_path_text(&manifest_path)))?;
    let manifest = package::parse_manifest_text(&text, &manifest_path)?;
    if request.dev && request.optional {
        return Err("a dev-dependency cannot be optional: `--optional` and `--dev` do not combine".to_string());
    }
    if let Some(version) = &request.version {
        carrot_query::semver::VersionReq::parse(version)
            .map_err(|e| format!("invalid `--version` requirement `{version}`: {e}"))?;
    }
    let extras = extras_text(request);

    // The dependency itself: where it is, its package name, and the manifest entry that names it.
    let (dep_dir, value, shown, fresh_commit) = match &request.source {
        Source::Path(path) => {
            let dep_dir = path.canonicalize().map_err(|e| format!("cannot open {}: {e}", path.display()))?;
            let relative = relative_path(&manifest_dir, &dep_dir);
            let value = format!("{{ path = {}{extras} }}", quote(&relative));
            (dep_dir, value, format!("path {relative}"), None)
        }
        Source::Git { url, reference, subdir } => {
            let subdir = match subdir {
                Some(raw) => Some(lockfile::normalize_git_subdir(raw)?),
                None => None,
            };
            let commit = git::resolve(url, reference)?;
            let checkout = git::checkout(url, &commit)?;
            let dep_dir = lockfile::git_package_dir(&checkout, subdir.as_deref())?;
            let mut value = format!("{{ git = {}", quote(url));
            let mut shown = format!("git {url}");
            if let Some((key, ref_value)) = reference.key_value() {
                value.push_str(&format!(", {key} = {}", quote(ref_value)));
                shown.push_str(&format!(", {key} {ref_value}"));
            }
            if let Some(sub) = &subdir {
                value.push_str(&format!(", subdir = {}", quote(sub)));
                shown.push_str(&format!(", subdir {sub}"));
            }
            value.push_str(&extras);
            value.push_str(" }");
            shown.push_str(&format!(", commit {}", &commit[..12.min(commit.len())]));
            (dep_dir, value, shown, Some((commit, subdir)))
        }
    };
    let dep_manifest = dep_dir.join("carrot.toml");
    if !dep_manifest.is_file() {
        return Err(match &request.source {
            Source::Git { url, subdir: Some(raw), .. } => {
                let sub = lockfile::normalize_git_subdir(raw).unwrap_or_else(|_| raw.clone());
                let short =
                    fresh_commit.as_ref().map(|(commit, _)| &commit[..12.min(commit.len())]).unwrap_or("unknown");
                format!("git repository `{url}` at {short} has no carrot.toml in subdir `{sub}`")
            }
            _ => format!("{} is not a Carrot package: it has no carrot.toml", source_path_text(&dep_dir)),
        });
    }
    let dep_name = package::parse_manifest(&dep_manifest)?.name;
    let name = request.name.clone().unwrap_or(dep_name);
    check_name(&name)?;
    if dep_dir == manifest_dir {
        return Err(format!("package `{}` cannot depend on itself", manifest.name));
    }

    let section = if request.dev { "dev-dependencies" } else { "dependencies" };
    let (new_text, replaced) = set_dependency_in(&text, &name, &value, section);
    // Resolve the whole graph against the new manifest before writing either file. Every commit the lockfile pins
    // stays, except the added dependency's: it builds the commit just resolved, so adding a branch again moves it
    // to the branch's head (PKG13).
    // A member's lockfile is the workspace's, beside the workspace root's manifest (WS14).
    let lock_dir = workspace::lock_dir(&manifest_dir)?;
    let mut existing = lockfile::read(&lock_dir)?;
    if let (Source::Git { url, reference, .. }, Some(lock), Some((commit, subdir))) =
        (&request.source, existing.as_mut(), &fresh_commit)
    {
        for package in &mut lock.packages {
            if let Some(git) =
                package.git.as_mut().filter(|g| &g.url == url && &g.reference == reference && g.subdir == *subdir)
            {
                git.commit = commit.clone();
                package.checksum = None;
            }
        }
    }
    let resolution = resolve::resolve(&manifest_dir, Some(&new_text), existing.as_ref(), false)?;
    std::fs::write(&manifest_path, &new_text)
        .map_err(|e| format!("cannot write {}: {e}", source_path_text(&manifest_path)))?;
    resolve::write(&lock_dir, &resolution.lock)?;
    Ok(Added { name, replaced, source: shown })
}

/// What `carrot remove` asks for (`spec/packages.md`, PKG55).
pub struct RemoveRequest {
    /// The directory of the `carrot.toml` to edit.
    pub manifest_dir: PathBuf,
    /// The name `use` reaches the dependency by.
    pub name: String,
}

/// What `remove` did, for the command's report.
#[derive(Debug)]
pub struct Removed {
    pub name: String,
    /// The table the line came from: `dependencies`, `dev-dependencies`, a target table, or `patch`.
    pub section: String,
    /// Warnings the re-resolution produced (an unused `[patch]` left behind), for the command to print.
    pub warnings: Vec<String>,
}

/// `carrot remove <name>`: delete the dependency's one line from the manifest, re-resolve the graph, and bring
/// `carrot.lock` up to date (PKG55). Like `add`, nothing is written until the new graph resolves. A name the
/// manifest does not declare is an error naming the declared ones, with the closest as a suggestion (PKG58).
pub fn remove(request: &RemoveRequest) -> Result<Removed, String> {
    let manifest_dir = request
        .manifest_dir
        .canonicalize()
        .map_err(|e| format!("cannot open {}: {e}", request.manifest_dir.display()))?;
    let manifest_path = manifest_dir.join("carrot.toml");
    let text = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("cannot read {}: {e}", source_path_text(&manifest_path)))?;
    let manifest = package::parse_manifest_text(&text, &manifest_path)?;
    let declared: Vec<&str> =
        manifest.deps.iter().chain(&manifest.dev_deps).chain(&manifest.patches).map(|dep| dep.name.as_str()).collect();
    let Some((new_text, section)) = delete_dependency_line(&text, &request.name) else {
        if package::official_names().iter().any(|official| official == &request.name) {
            return Err(format!(
                "`{}` is an official package, loaded by `use {}`: it is not declared in `carrot.toml`, so there \
                 is no line to remove; remove the `use` instead",
                request.name, request.name
            ));
        }
        let known = if declared.is_empty() {
            "the package declares no dependencies".to_string()
        } else {
            format!("the declared dependencies are: {}", declared.join(", "))
        };
        return Err(format!(
            "package `{}` has no dependency `{}`{}: {known}",
            manifest.name,
            request.name,
            package::suggestion_text(&request.name, &declared)
        ));
    };
    // Resolve the whole graph against the manifest without the line before writing either file (PKG55).
    let lock_dir = workspace::lock_dir(&manifest_dir)?;
    let existing = lockfile::read(&lock_dir)?;
    let resolution = resolve::resolve(&manifest_dir, Some(&new_text), existing.as_ref(), false)?;
    std::fs::write(&manifest_path, &new_text)
        .map_err(|e| format!("cannot write {}: {e}", source_path_text(&manifest_path)))?;
    if resolution.has_pinned || existing.is_some() {
        resolve::write(&lock_dir, &resolution.lock)?;
    }
    Ok(Removed { name: request.name.clone(), section, warnings: resolution.warnings })
}

/// The manifest `text` with the line declaring `name` deleted, and the table it came from: the first line for
/// `name` in a dependency table (`[dependencies]`, `[dev-dependencies]`, a `[target.<platform>.<kind>]` table,
/// `[workspace.dependencies]`, or `[patch]`), as written with the dotted `name.workspace = true` spelling too.
/// Every other line is kept byte for byte.
fn delete_dependency_line(text: &str, name: &str) -> Option<(String, String)> {
    let mut section = String::new();
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let mut at = None;
    let mut found_section = String::new();
    for (index, raw) in lines.iter().enumerate() {
        let line = package_line(raw);
        if line.starts_with('[') {
            section = line.trim_start_matches('[').trim_end_matches(']').trim().to_string();
            continue;
        }
        let is_dep_table =
            matches!(section.as_str(), "dependencies" | "dev-dependencies" | "patch" | "workspace.dependencies")
                || (section.starts_with("target.")
                    && (section.ends_with(".dependencies") || section.ends_with(".dev-dependencies")));
        if !is_dep_table {
            continue;
        }
        let Some((key, _)) = line.split_once('=') else { continue };
        let key = key.trim().strip_suffix(".workspace").map(str::trim).unwrap_or_else(|| key.trim());
        if key == name {
            at = Some(index);
            found_section = section.clone();
            break;
        }
    }
    let index = at?;
    lines.remove(index);
    Some((lines.concat(), found_section))
}

/// The `use` name of a dependency: an identifier that is not a reserved word and not `std`.
fn check_name(name: &str) -> Result<(), String> {
    if !is_ident(name) {
        return Err(format!(
            "`{name}` is not a valid dependency name: a name starts with a letter or `_` and has only letters, \
             digits, and `_`"
        ));
    }
    if carrot_syntax::token::TokenKind::keyword(name).is_some() {
        return Err(format!("`{name}` is a reserved word and cannot name a dependency"));
    }
    if name == "std" {
        return Err("`std` is the name of the standard library and cannot name a dependency".to_string());
    }
    Ok(())
}

/// `to` relative to `from`, both canonical, with `/` separators. When there is no relative path (another drive on
/// Windows), the absolute path.
fn relative_path(from: &Path, to: &Path) -> String {
    let from: Vec<Component> = from.components().collect();
    let to_parts: Vec<Component> = to.components().collect();
    if from.first() != to_parts.first() {
        return source_path_text(to).replace('\\', "/");
    }
    let common = from.iter().zip(&to_parts).take_while(|(a, b)| a == b).count();
    let mut parts: Vec<String> = vec!["..".to_string(); from.len() - common];
    parts.extend(to_parts[common..].iter().map(|c| c.as_os_str().to_string_lossy().to_string()));
    if parts.is_empty() { ".".to_string() } else { parts.join("/") }
}

/// The manifest `text` with `name = value` in `[dependencies]`: the line for `name` replaced when there is one,
/// otherwise a new line after the section's last entry, or a new section at the end. Every other line is kept, and
/// the file's line ending (`\n` or `\r\n`) is used. Returns the text and whether a line was replaced.
pub fn set_dependency(text: &str, name: &str, value: &str) -> (String, bool) {
    set_dependency_in(text, name, value, "dependencies")
}

/// [`set_dependency`] in the named dependency table (`dependencies` or `dev-dependencies`, PKG55).
pub fn set_dependency_in(text: &str, name: &str, value: &str, section: &str) -> (String, bool) {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let entry = format!("{name} = {value}{newline}");
    let mut lines: Vec<String> = text.split_inclusive('\n').map(str::to_string).collect();
    let header = |line: &str| {
        let line = package_line(line);
        line.starts_with('[').then(|| line.trim_start_matches('[').trim_end_matches(']').trim().to_string())
    };
    let Some(start) = lines.iter().position(|line| header(line).as_deref() == Some(section)) else {
        let mut out = text.to_string();
        if !out.is_empty() && !out.ends_with('\n') {
            out.push_str(newline);
        }
        if !out.trim().is_empty() {
            out.push_str(newline);
        }
        out.push_str(&format!("[{section}]{newline}"));
        out.push_str(&entry);
        return (out, false);
    };
    let end = lines[start + 1..].iter().position(|line| header(line).is_some()).map_or(lines.len(), |i| start + 1 + i);
    for line in &mut lines[start + 1..end] {
        let key = package_line(line).split_once('=').map(|(key, _)| key.trim().to_string());
        if key.as_deref() == Some(name) {
            *line = entry;
            return (lines.concat(), true);
        }
    }
    // After the last entry of the section, so blank lines and comments before the next section stay where they are.
    let last_entry = (start + 1..end).rev().find(|&i| !package_line(&lines[i]).is_empty()).unwrap_or(start);
    if !lines[last_entry].ends_with('\n') {
        lines[last_entry].push_str(newline);
    }
    lines.insert(last_entry + 1, entry);
    (lines.concat(), false)
}

/// A manifest line without its comment and surrounding space.
fn package_line(line: &str) -> &str {
    package::strip_comment(line).trim()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_section_is_appended() {
        let (text, replaced) = set_dependency("[package]\nname = \"app\"\n", "lib", "{ path = \"../lib\" }");
        assert_eq!(text, "[package]\nname = \"app\"\n\n[dependencies]\nlib = { path = \"../lib\" }\n");
        assert!(!replaced);
        let (text, _) = set_dependency("[package]\nname = \"app\"", "lib", "\"../lib\"");
        assert_eq!(text, "[package]\nname = \"app\"\n\n[dependencies]\nlib = \"../lib\"\n");
    }

    #[test]
    fn an_entry_goes_after_the_last_one_and_keeps_comments() {
        let before = "[package]\nname = \"app\"\n\n[dependencies]\n# mine\na = \"../a\" # first\n\n# lint\n[lint]\n";
        let (text, replaced) = set_dependency(before, "b", "\"../b\"");
        assert_eq!(
            text,
            "[package]\nname = \"app\"\n\n[dependencies]\n# mine\na = \"../a\" # first\nb = \"../b\"\n\n# lint\n[lint]\n"
        );
        assert!(!replaced);
    }

    #[test]
    fn an_existing_entry_is_replaced_in_place() {
        let before = "[dependencies]\na = \"../a\"\nb = \"../b\"\n[build]\n";
        let (text, replaced) = set_dependency(before, "a", "{ git = \"x\" }");
        assert_eq!(text, "[dependencies]\na = { git = \"x\" }\nb = \"../b\"\n[build]\n");
        assert!(replaced);
    }

    #[test]
    fn crlf_files_stay_crlf() {
        let (text, _) = set_dependency("[package]\r\nname = \"app\"\r\n[dependencies]\r\n", "a", "\"../a\"");
        assert_eq!(text, "[package]\r\nname = \"app\"\r\n[dependencies]\r\na = \"../a\"\r\n");
    }

    #[test]
    fn relative_paths_use_forward_slashes() {
        let base = std::env::temp_dir();
        assert_eq!(relative_path(&base.join("a").join("app"), &base.join("a").join("lib")), "../lib");
        assert_eq!(relative_path(&base.join("app"), &base.join("app").join("vendor").join("x")), "vendor/x");
        assert_eq!(relative_path(&base, &base), ".");
    }

    #[test]
    fn a_dev_dependency_goes_in_the_dev_table() {
        let (text, replaced) =
            set_dependency_in("[package]\nname = \"app\"\n", "kit", "\"../kit\"", "dev-dependencies");
        assert_eq!(text, "[package]\nname = \"app\"\n\n[dev-dependencies]\nkit = \"../kit\"\n");
        assert!(!replaced);
        let before = "[dev-dependencies]\nkit = \"../kit\"\n[dependencies]\nlib = \"../lib\"\n";
        let (text, replaced) = set_dependency_in(before, "kit", "{ path = \"../kit2\" }", "dev-dependencies");
        assert_eq!(text, "[dev-dependencies]\nkit = { path = \"../kit2\" }\n[dependencies]\nlib = \"../lib\"\n");
        assert!(replaced);
    }

    #[test]
    fn remove_deletes_one_line_and_keeps_the_rest() {
        let before = "[package]\nname = \"app\"\n\n[dependencies]\n# mine\nlib = \"../lib\" # first\nutil = \"../util\"\n\n[dev-dependencies]\nkit = \"../kit\"\n";
        let (text, section) = delete_dependency_line(before, "lib").unwrap();
        assert_eq!(section, "dependencies");
        assert_eq!(
            text,
            "[package]\nname = \"app\"\n\n[dependencies]\n# mine\nutil = \"../util\"\n\n[dev-dependencies]\nkit = \"../kit\"\n"
        );
        let (text, section) = delete_dependency_line(before, "kit").unwrap();
        assert_eq!(section, "dev-dependencies");
        assert!(!text.contains("kit"));
        assert!(delete_dependency_line(before, "gone").is_none());
        // A dependency-shaped line in another table is not a dependency.
        let other = "[package]\nname = \"lib\"\n[lint]\nlib = \"warn\"\n";
        assert!(delete_dependency_line(other, "lib").is_none());
    }

    #[test]
    fn dependency_names_are_checked() {
        assert!(check_name("json").is_ok());
        assert!(check_name("my-lib").unwrap_err().contains("not a valid"));
        assert!(check_name("fn").unwrap_err().contains("reserved word"));
        assert!(check_name("std").unwrap_err().contains("standard library"));
    }
}
