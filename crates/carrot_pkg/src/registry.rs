//! Registry authentication, publishing, yanking, searching, ownership, and package info (`spec/packages.md`).
//!
//! Credentials are stored in `<CARROT_HOME>/credentials.toml` (outside any repository, with mode `0600` on Unix).
//! CI environments can supply `CARROT_REGISTRY_TOKEN` instead of running `carrot login`.
//!
//! Local directory registries (passed via `--registry <dir>`, `CARROT_REGISTRY`, or `[source.default]` in
//! `.carrot/config.toml`) store:
//! ```text
//! <registry>/index/<name>.json             JSON array of published versions
//! <registry>/archives/<name>-<version>.tar reproducible USTAR archive
//! ```

use crate::archive;
use crate::cache::carrot_home;
use crate::source::{Replacement, SourceConfig};
use carrot_json::json::Json;
use carrot_query::package;
use carrot_query::semver::Version;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One published version entry in `<registry>/index/<name>.json`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IndexEntry {
    pub name: String,
    pub version: String,
    pub checksum: String,
    pub description: Option<String>,
    pub yanked: bool,
    pub archive: String,
}

/// One search result returned by [`search`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
}

/// Summary of the latest non-yanked registry version, used by `carrot info`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageInfo {
    pub name: String,
    pub version: String,
    pub checksum: String,
    pub description: Option<String>,
    pub owners: Vec<String>,
}

/// Owner-list changes supported by `carrot owner`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerAction {
    Add,
    Remove,
    List,
}

/// Result of [`publish`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishResult {
    pub name: String,
    pub version: String,
    pub checksum: String,
    pub dry_run: bool,
    /// The files the archive holds, in archive order: exactly what a publish uploads (PKG53).
    pub files: Vec<String>,
    /// Warnings the publish produced (missing metadata, a breaking change under the bump), printed by the
    /// caller; a warning never fails the publish (PKG53, PKG54).
    pub warnings: Vec<String>,
    /// The registry the package goes to, when one is configured (PKG53).
    pub registry: Option<String>,
}

/// Options for [`publish`].
#[derive(Clone, Debug, Default)]
pub struct PublishOptions {
    pub registry: Option<String>,
    pub token: Option<String>,
    pub dry_run: bool,
    /// `--allow-dirty`: publish from a working tree with uncommitted changes (PKG53).
    pub allow_dirty: bool,
}

/// Options for [`yank`].
#[derive(Clone, Debug, Default)]
pub struct YankOptions {
    pub registry: Option<String>,
    pub token: Option<String>,
    pub undo: bool,
}

/// Options for [`search`].
#[derive(Clone, Debug)]
pub struct SearchOptions {
    pub registry: Option<String>,
    pub limit: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self { registry: None, limit: 10 }
    }
}

/// Path to `<CARROT_HOME>/credentials.toml`.
pub fn credentials_path() -> Result<PathBuf, String> {
    Ok(carrot_home()?.join("credentials.toml"))
}

/// Saves `token` for `registry` (or `"default"` when `None`) in `<CARROT_HOME>/credentials.toml`.
pub fn login(token: &str, registry: Option<&str>) -> Result<PathBuf, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err("registry token cannot be empty".to_string());
    }
    let path = credentials_path()?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    }
    let mut tokens = load_credentials_map(&path)?;
    let key = registry.unwrap_or("default").to_string();
    tokens.insert(key, token.to_string());

    let mut out = String::from("# Carrot registry credentials. Keep this file private and outside repositories.\n");
    for (k, v) in &tokens {
        if k == "default" {
            out.push_str(&format!("\n[registry]\ntoken = \"{}\"\n", escape_toml(v)));
        } else {
            out.push_str(&format!("\n[registries.\"{}\"]\ntoken = \"{}\"\n", escape_toml(k), escape_toml(v)));
        }
    }
    std::fs::write(&path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(path)
}

/// Removes credentials for one registry, or all saved credentials when no registry is specified.
pub fn logout(registry: Option<&str>) -> Result<bool, String> {
    let path = credentials_path()?;
    let mut tokens = load_credentials_map(&path)?;
    let changed = if let Some(registry) = registry {
        tokens.remove(registry).is_some()
    } else {
        let changed = path.is_file() || !tokens.is_empty();
        tokens.clear();
        changed
    };
    if !changed {
        return Ok(false);
    }
    if tokens.is_empty() {
        std::fs::remove_file(&path).map_err(|e| format!("cannot remove {}: {e}", path.display()))?;
    } else {
        let mut out = String::from("# Carrot registry credentials. Keep this file private and outside repositories.\n");
        for (k, v) in &tokens {
            if k == "default" {
                out.push_str(&format!("\n[registry]\ntoken = \"{}\"\n", escape_toml(v)));
            } else {
                out.push_str(&format!("\n[registries.\"{}\"]\ntoken = \"{}\"\n", escape_toml(k), escape_toml(v)));
            }
        }
        std::fs::write(&path, out).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(true)
}

/// Adds, removes, or lists package owners in a local registry. Mutations require a saved or supplied token.
pub fn owner(
    name: &str,
    owner: Option<&str>,
    action: OwnerAction,
    options: &YankOptions,
) -> Result<Vec<String>, String> {
    validate_registry_name(name)?;
    if action != OwnerAction::List {
        let _ = resolve_token(options.token.as_deref(), options.registry.as_deref())?;
    }
    let cwd = std::env::current_dir().ok();
    let reg_dir = resolve_registry_dir(options.registry.as_deref(), cwd.as_deref())?;
    let index = reg_dir.join("index").join(format!("{name}.json"));
    if !index.is_file() {
        return Err(format!("package `{name}` not found in registry"));
    }
    let path = reg_dir.join("owners").join(format!("{name}.json"));
    let mut owners = read_owners(&path)?;
    match action {
        OwnerAction::List => {}
        OwnerAction::Add => {
            let value = owner.ok_or_else(|| "`carrot owner add` requires an owner name".to_string())?;
            if value.trim().is_empty() {
                return Err("owner name cannot be empty".to_string());
            }
            if !owners.iter().any(|existing| existing == value) {
                owners.push(value.to_string());
                owners.sort();
                write_owners(&path, &owners)?;
            }
        }
        OwnerAction::Remove => {
            let value = owner.ok_or_else(|| "`carrot owner remove` requires an owner name".to_string())?;
            let Some(i) = owners.iter().position(|existing| existing == value) else {
                return Err(format!("owner `{value}` is not listed for package `{name}`"));
            };
            owners.remove(i);
            write_owners(&path, &owners)?;
        }
    }
    Ok(owners)
}

/// Looks up the latest non-yanked version of a package and its owner list.
pub fn info(name: &str, registry: Option<&str>) -> Result<PackageInfo, String> {
    validate_registry_name(name)?;
    let cwd = std::env::current_dir().ok();
    let reg_dir = resolve_registry_dir(registry, cwd.as_deref())?;
    let index = reg_dir.join("index").join(format!("{name}.json"));
    let entries = read_index_file(&index)?;
    let Some(entry) = entries.iter().rev().find(|entry| !entry.yanked) else {
        return Err(format!("package `{name}` not found in registry"));
    };
    let owners = read_owners(&reg_dir.join("owners").join(format!("{name}.json")))?;
    Ok(PackageInfo {
        name: entry.name.clone(),
        version: entry.version.clone(),
        checksum: entry.checksum.clone(),
        description: entry.description.clone(),
        owners,
    })
}

fn validate_registry_name(name: &str) -> Result<(), String> {
    if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')) {
        return Err(format!("invalid package name `{name}`"));
    }
    Ok(())
}

fn read_owners(path: &Path) -> Result<Vec<String>, String> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let json = Json::parse(&text).map_err(|e| format!("invalid owner list {}: {e}", path.display()))?;
    let Json::Arr(items) = json else {
        return Err(format!("invalid owner list {}: expected JSON array", path.display()));
    };
    Ok(items.into_iter().filter_map(|item| if let Json::Str(s) = item { Some(s) } else { None }).collect())
}

fn write_owners(path: &Path, owners: &[String]) -> Result<(), String> {
    let parent = path.parent().expect("owners file has parent");
    std::fs::create_dir_all(parent).map_err(|e| format!("cannot create {}: {e}", parent.display()))?;
    let values = owners.iter().cloned().map(Json::Str).collect();
    std::fs::write(path, Json::Arr(values).to_text()).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Resolves an authentication token from: CLI `--token`, `CARROT_REGISTRY_TOKEN`, or `<CARROT_HOME>/credentials.toml`.
pub fn resolve_token(cli_token: Option<&str>, registry: Option<&str>) -> Result<String, String> {
    if let Some(t) = cli_token {
        let t = t.trim();
        if !t.is_empty() {
            return Ok(t.to_string());
        }
    }
    if let Ok(env_token) = std::env::var("CARROT_REGISTRY_TOKEN") {
        let t = env_token.trim();
        if !t.is_empty() {
            return Ok(t.to_string());
        }
    }
    let path = credentials_path()?;
    let tokens = load_credentials_map(&path)?;
    if let Some(reg) = registry
        && let Some(t) = tokens.get(reg)
    {
        return Ok(t.clone());
    }
    if let Some(t) = tokens.get("default") {
        return Ok(t.clone());
    }
    if let Ok(cwd) = std::env::current_dir()
        && let Some(t) = carrot_query::config::CarrotConfig::load_or_default(&cwd).registry_token
        && !t.trim().is_empty()
    {
        return Ok(t);
    }
    Err("no registry token found: run `carrot login <token>` or set CARROT_REGISTRY_TOKEN".to_string())
}

/// Resolves the local registry directory from `--registry`, `CARROT_REGISTRY`, `[registry].default`, or `[source.default]` in `.carrot/config.toml`.
pub fn resolve_registry_dir(cli_registry: Option<&str>, project_dir: Option<&Path>) -> Result<PathBuf, String> {
    let dir_fallback = std::env::current_dir().ok();
    let cfg_dir = project_dir.or(dir_fallback.as_deref());
    let raw = if let Some(r) = cli_registry {
        r.to_string()
    } else if let Ok(env_reg) = std::env::var("CARROT_REGISTRY")
        && !env_reg.trim().is_empty()
    {
        env_reg
    } else if let Some(dir) = cfg_dir
        && let Ok(cfg) = carrot_query::config::CarrotConfig::load(dir)
        && let Some(r) = cfg.registry
    {
        r
    } else if let Some(dir) = cfg_dir
        && let Ok(cfg) = SourceConfig::load(dir)
        && let Ok(Some(Replacement::Registry(r))) = cfg.resolve("default")
    {
        r
    } else {
        return Err(
            "no registry configured: pass --registry <dir>, set CARROT_REGISTRY, or configure [registry].default / [source.default]"
                .to_string(),
        );
    };
    if raw.starts_with("http://") || raw.starts_with("https://") {
        return Err(format!(
            "registry `{raw}` is an HTTP registry, which is not supported yet: the registry index format v1 is a \
             directory of `index/<name>.json` files (PKG56); pass --registry <dir> or a file:// URL"
        ));
    }
    let stripped = raw.strip_prefix("file://").unwrap_or(&raw);
    Ok(PathBuf::from(stripped))
}

/// Validates metadata, packages `dir`, and publishes it to the registry.
pub fn publish(dir: &Path, options: &PublishOptions) -> Result<PublishResult, String> {
    let manifest_path = dir.join("carrot.toml");
    let manifest = package::parse_manifest(&manifest_path)?;
    let Some(ref raw_version) = manifest.version else {
        return Err(format!("`{}` has no `[package] version`; a version is required to publish", manifest.name));
    };
    let current_version = Version::parse(raw_version)
        .map_err(|e| format!("`{}` has invalid SemVer version `{raw_version}`: {e}", manifest.name))?;

    // Required publish metadata (PKG53): a description and a license are errors when missing (the message
    // names the manifest line to add); a repository and a readme are warnings, except a declared readme that
    // does not exist, which is an error.
    let mut warnings: Vec<String> = Vec::new();
    match &manifest.description {
        Some(description) if !description.trim().is_empty() => {}
        _ => {
            return Err(format!(
                "`{}` has no `[package] description`: a published package needs one; add a line such as \
                 `description = \"A one-line summary of the package\"` to `[package]` in carrot.toml",
                manifest.name
            ));
        }
    }
    match &manifest.license {
        Some(license) if !license.trim().is_empty() => {}
        _ => {
            return Err(format!(
                "`{}` has no `[package] license`: a published package needs one; add a line such as \
                 `license = \"MIT\"` to `[package]` in carrot.toml",
                manifest.name
            ));
        }
    }
    if manifest.repository.as_deref().is_none_or(|r| r.trim().is_empty()) {
        warnings.push(format!(
            "`{}` has no `[package] repository`: add the project's home page URL so users can find the source",
            manifest.name
        ));
    }
    match &manifest.readme {
        Some(readme) => {
            if !dir.join(readme).is_file() {
                return Err(format!(
                    "`{}` declares `readme = \"{readme}\"`, but {} does not exist",
                    manifest.name,
                    dir.join(readme).display()
                ));
            }
        }
        None => {
            if !dir.join("README.md").is_file() {
                warnings.push(format!(
                    "`{}` has no readme: add a README.md (or a `readme` key naming one) so the registry page \
                     is not empty",
                    manifest.name
                ));
            }
        }
    }

    // A dirty working tree publishes files its author has not committed (PKG53).
    if !options.allow_dirty
        && let Some(dirty) = dirty_tree_summary(dir)?
    {
        return Err(format!(
            "{} has uncommitted changes:\n{dirty}\ncommit or stash them, or pass --allow-dirty to publish anyway",
            dir.display()
        ));
    }

    let packaged = archive::package(dir)?;

    // SemVer compatibility with the last published version (PKG54): a warning, never a failure. It runs for
    // a dry run too, when a registry is configured and holds an earlier version of this package.
    let registry_dir = resolve_registry_dir(options.registry.as_deref(), Some(dir)).ok();
    if let Some(reg_dir) = &registry_dir
        && let Some(warning) = semver_warning(reg_dir, dir, &manifest, &current_version)?
    {
        warnings.push(warning);
    }
    let registry_text = registry_dir.as_deref().map(package::source_path_text);

    if options.dry_run {
        return Ok(PublishResult {
            name: manifest.name,
            version: raw_version.clone(),
            checksum: packaged.checksum,
            dry_run: true,
            files: packaged.names,
            warnings,
            registry: registry_text,
        });
    }

    let _token = resolve_token(options.token.as_deref(), options.registry.as_deref())?;
    let reg_dir = registry_dir
        .clone()
        .ok_or_else(|| "no registry configured: pass --registry <dir>, set CARROT_REGISTRY, or configure [registry].default / [source.default]".to_string())?;
    let index_dir = reg_dir.join("index");
    let archives_dir = reg_dir.join("archives");
    std::fs::create_dir_all(&index_dir).map_err(|e| format!("cannot create {}: {e}", index_dir.display()))?;
    std::fs::create_dir_all(&archives_dir).map_err(|e| format!("cannot create {}: {e}", archives_dir.display()))?;

    let index_file = index_dir.join(format!("{}.json", manifest.name));
    let mut entries = read_index_file(&index_file)?;
    if entries.iter().any(|e| e.version == *raw_version) {
        return Err(format!("package `{}@{raw_version}` is already published in the registry", manifest.name));
    }

    let archive_name = format!("{}-{raw_version}.tar", manifest.name);
    let dest_archive = archives_dir.join(&archive_name);
    std::fs::copy(&packaged.path, &dest_archive)
        .map_err(|e| format!("cannot copy archive to {}: {e}", dest_archive.display()))?;

    let description = manifest.description.clone();
    entries.push(IndexEntry {
        name: manifest.name.clone(),
        version: raw_version.clone(),
        checksum: packaged.checksum.clone(),
        description,
        yanked: false,
        archive: format!("archives/{archive_name}"),
    });
    write_index_file(&index_file, &entries)?;

    Ok(PublishResult {
        name: manifest.name,
        version: raw_version.clone(),
        checksum: packaged.checksum,
        dry_run: false,
        files: packaged.names,
        warnings,
        registry: registry_text,
    })
}

/// Marks `name@version` as yanked (or unyanked when `options.undo` is true).
pub fn yank(name: &str, version: &str, options: &YankOptions) -> Result<(), String> {
    let _token = resolve_token(options.token.as_deref(), options.registry.as_deref())?;
    let cwd = std::env::current_dir().ok();
    let reg_dir = resolve_registry_dir(options.registry.as_deref(), cwd.as_deref())?;
    let index_file = reg_dir.join("index").join(format!("{name}.json"));
    if !index_file.is_file() {
        return Err(format!("package `{name}` not found in registry"));
    }
    let mut entries = read_index_file(&index_file)?;
    let Some(entry) = entries.iter_mut().find(|e| e.version == version) else {
        return Err(format!("version `{version}` of package `{name}` not found in registry"));
    };
    entry.yanked = !options.undo;
    write_index_file(&index_file, &entries)?;
    Ok(())
}

/// Searches the registry index for packages matching `query` (case-insensitive substring).
pub fn search(query: &str, options: &SearchOptions) -> Result<Vec<SearchHit>, String> {
    let cwd = std::env::current_dir().ok();
    let reg_dir = resolve_registry_dir(options.registry.as_deref(), cwd.as_deref())?;
    let index_dir = reg_dir.join("index");
    if !index_dir.is_dir() {
        return Ok(Vec::new());
    }
    let needle = query.to_ascii_lowercase();
    let mut hits = Vec::new();
    let dir_entries = std::fs::read_dir(&index_dir).map_err(|e| format!("cannot read {}: {e}", index_dir.display()))?;
    for entry in dir_entries {
        let entry = entry.map_err(|e| format!("cannot read {}: {e}", index_dir.display()))?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let versions = read_index_file(&path)?;
        let Some(latest) = versions.iter().rev().find(|v| !v.yanked) else {
            continue;
        };
        let name_matches = latest.name.to_ascii_lowercase().contains(&needle);
        let desc_matches = latest.description.as_deref().unwrap_or("").to_ascii_lowercase().contains(&needle);
        if needle.is_empty() || name_matches || desc_matches {
            hits.push(SearchHit {
                name: latest.name.clone(),
                version: latest.version.clone(),
                description: latest.description.clone(),
            });
        }
    }
    hits.sort_by(|a, b| a.name.cmp(&b.name));
    hits.truncate(options.limit);
    Ok(hits)
}

fn read_index_file(path: &Path) -> Result<Vec<IndexEntry>, String> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let val = Json::parse(&text).map_err(|e| format!("invalid registry index {}: {e}", path.display()))?;
    let Json::Arr(items) = val else {
        return Err(format!("invalid registry index {}: expected JSON array", path.display()));
    };
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let str_field = |k: &str| match item.get(k) {
            Json::Str(s) => Some(s.clone()),
            _ => None,
        };
        let yanked = matches!(item.get("yanked"), Json::Bool(true));
        if let (Some(name), Some(version), Some(checksum), Some(archive)) =
            (str_field("name"), str_field("version"), str_field("checksum"), str_field("archive"))
        {
            out.push(IndexEntry { name, version, checksum, description: str_field("description"), yanked, archive });
        }
    }
    Ok(out)
}

fn write_index_file(path: &Path, entries: &[IndexEntry]) -> Result<(), String> {
    let arr: Vec<Json> = entries
        .iter()
        .map(|e| {
            Json::obj()
                .with("name", e.name.clone())
                .with("version", e.version.clone())
                .with("checksum", e.checksum.clone())
                .with("description", e.description.clone().map(Json::Str).unwrap_or(Json::Null))
                .with("yanked", e.yanked)
                .with("archive", e.archive.clone())
        })
        .collect();
    std::fs::write(path, Json::Arr(arr).to_text()).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

fn load_credentials_map(path: &Path) -> Result<BTreeMap<String, String>, String> {
    let mut map = BTreeMap::new();
    if !path.is_file() {
        return Ok(map);
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let mut section: Option<String> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') {
            let hdr = line[1..line.len() - 1].trim();
            if hdr == "registry" {
                section = Some("default".to_string());
            } else if let Some(rest) = hdr.strip_prefix("registries.") {
                let name = rest.trim().trim_matches('"').to_string();
                section = Some(name);
            } else {
                section = None;
            }
            continue;
        }
        if let Some(ref sec) = section
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "token"
        {
            let v = v.trim().trim_matches('"').to_string();
            map.insert(sec.clone(), v);
        }
    }
    Ok(map)
}

/// A summary of `dir`'s uncommitted changes when it is in a git working tree with some, else `None`
/// (PKG53). A directory that is not a repository has nothing to be dirty against.
fn dirty_tree_summary(dir: &Path) -> Result<Option<String>, String> {
    let inside = std::process::Command::new("git")
        .args(["-C", &dir.to_string_lossy(), "rev-parse", "--show-toplevel"])
        .output()
        .map_err(|e| format!("cannot run `git`: {e}"))?;
    if !inside.status.success() {
        return Ok(None);
    }
    let status = std::process::Command::new("git")
        .args(["-C", &dir.to_string_lossy(), "status", "--porcelain", "--", "."])
        .output()
        .map_err(|e| format!("cannot run `git status`: {e}"))?;
    if !status.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&status.stdout);
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    if lines.is_empty() {
        return Ok(None);
    }
    let mut summary = lines.iter().take(5).map(|l| format!("  {l}")).collect::<Vec<_>>().join("\n");
    if lines.len() > 5 {
        summary.push_str(&format!("\n  ... and {} more", lines.len() - 5));
    }
    Ok(Some(summary))
}

/// The semver-compatibility warning for publishing `manifest` at `current` beside the greatest earlier
/// version `reg_dir` holds, or `None` when there is none or the bump may break (PKG54).
fn semver_warning(
    reg_dir: &Path,
    dir: &Path,
    manifest: &package::Manifest,
    current: &Version,
) -> Result<Option<String>, String> {
    let index_file = reg_dir.join("index").join(format!("{}.json", manifest.name));
    let entries = read_index_file(&index_file)?;
    let mut previous: Option<(Version, String)> = None;
    for entry in &entries {
        if let Ok(version) = Version::parse(&entry.version)
            && version < *current
            && previous.as_ref().is_none_or(|(best, _)| version > *best)
        {
            previous = Some((version, entry.version.clone()));
        }
    }
    let Some((previous_version, previous_text)) = previous else {
        return Ok(None);
    };
    let archive_path = reg_dir.join("archives").join(format!("{}-{previous_text}.tar", manifest.name));
    let Ok(bytes) = std::fs::read(&archive_path) else {
        return Ok(None);
    };
    let old_files: Vec<(String, String)> = archive::read_tar(&bytes)?
        .into_iter()
        .filter(|(path, _)| path.starts_with("src/") && path.ends_with(".ct"))
        .map(|(path, data)| (path, String::from_utf8_lossy(&data).into_owned()))
        .collect();
    let mut new_files: Vec<(String, String)> = Vec::new();
    for (relative, path) in archive::selected_files(dir, manifest)? {
        if relative.starts_with("src/") && relative.ends_with(".ct") {
            let text = std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
            new_files.push((relative, text));
        }
    }
    let breaking = crate::semver_check::breaking_changes(
        &crate::semver_check::extract_api(&old_files),
        &crate::semver_check::extract_api(&new_files),
    );
    Ok(crate::semver_check::bump_warning(&previous_version, current, &breaking))
}

fn escape_toml(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

    #[test]
    fn info_and_owner_list_read_the_local_registry() {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!("carrot-registry-info-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let index = root.join("index/widget.json");
        std::fs::create_dir_all(index.parent().unwrap()).unwrap();
        std::fs::write(
            &index,
            r#"[{"name":"widget","version":"1.0.0","checksum":"sha256:old","description":"Old","yanked":false,"archive":"archives/old.tar"},{"name":"widget","version":"2.0.0","checksum":"sha256:new","description":"New","yanked":true,"archive":"archives/new.tar"}]"#,
        )
        .unwrap();
        let owners = vec!["alice".to_string(), "bob".to_string()];
        write_owners(&root.join("owners/widget.json"), &owners).unwrap();
        let options = YankOptions { registry: Some(root.to_string_lossy().into_owned()), ..YankOptions::default() };

        assert_eq!(owner("widget", None, OwnerAction::List, &options).unwrap(), owners);
        assert_eq!(
            info("widget", options.registry.as_deref()).unwrap(),
            PackageInfo {
                name: "widget".to_string(),
                version: "1.0.0".to_string(),
                checksum: "sha256:old".to_string(),
                description: Some("Old".to_string()),
                owners: vec!["alice".to_string(), "bob".to_string()],
            }
        );
        assert!(info("../widget", options.registry.as_deref()).unwrap_err().contains("invalid package name"));
        let _ = std::fs::remove_dir_all(root);
    }
}
