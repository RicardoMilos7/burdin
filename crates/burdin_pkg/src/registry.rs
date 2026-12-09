//! Registry authentication, publishing, yanking, and searching (`spec/packages.md`, PKG47-PKG50).
//!
//! Credentials are stored in `<BURDIN_HOME>/credentials.toml` (outside any repository, with mode `0600` on Unix).
//! CI environments can supply `BURDIN_REGISTRY_TOKEN` instead of running `burdin login`.
//!
//! Local directory registries (passed via `--registry <dir>`, `BURDIN_REGISTRY`, or `[source.default]` in
//! `.burdin/config.toml`) store:
//! ```text
//! <registry>/index/<name>.json             JSON array of published versions
//! <registry>/archives/<name>-<version>.tar reproducible USTAR archive
//! ```

use crate::archive;
use crate::cache::burdin_home;
use crate::source::{Replacement, SourceConfig};
use burdin_json::json::Json;
use burdin_query::package;
use burdin_query::semver::Version;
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

/// Result of [`publish`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishResult {
    pub name: String,
    pub version: String,
    pub checksum: String,
    pub dry_run: bool,
}

/// Options for [`publish`].
#[derive(Clone, Debug, Default)]
pub struct PublishOptions {
    pub registry: Option<String>,
    pub token: Option<String>,
    pub dry_run: bool,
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

/// Path to `<BURDIN_HOME>/credentials.toml`.
pub fn credentials_path() -> Result<PathBuf, String> {
    Ok(burdin_home()?.join("credentials.toml"))
}

/// Saves `token` for `registry` (or `"default"` when `None`) in `<BURDIN_HOME>/credentials.toml`.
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

    let mut out = String::from("# Burdin registry credentials. Keep this file private and outside repositories.\n");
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

/// Resolves an authentication token from: CLI `--token`, `BURDIN_REGISTRY_TOKEN`, or `<BURDIN_HOME>/credentials.toml`.
pub fn resolve_token(cli_token: Option<&str>, registry: Option<&str>) -> Result<String, String> {
    if let Some(t) = cli_token {
        let t = t.trim();
        if !t.is_empty() {
            return Ok(t.to_string());
        }
    }
    if let Ok(env_token) = std::env::var("BURDIN_REGISTRY_TOKEN") {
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
        && let Some(t) = burdin_query::config::BurdinConfig::load_or_default(&cwd).registry_token
        && !t.trim().is_empty()
    {
        return Ok(t);
    }
    Err("no registry token found: run `burdin login <token>` or set BURDIN_REGISTRY_TOKEN".to_string())
}

/// Resolves the local registry directory from `--registry`, `BURDIN_REGISTRY`, `[registry].default`, or `[source.default]` in `.burdin/config.toml`.
pub fn resolve_registry_dir(cli_registry: Option<&str>, project_dir: Option<&Path>) -> Result<PathBuf, String> {
    let dir_fallback = std::env::current_dir().ok();
    let cfg_dir = project_dir.or(dir_fallback.as_deref());
    let raw = if let Some(r) = cli_registry {
        r.to_string()
    } else if let Ok(env_reg) = std::env::var("BURDIN_REGISTRY")
        && !env_reg.trim().is_empty()
    {
        env_reg
    } else if let Some(dir) = cfg_dir
        && let Ok(cfg) = burdin_query::config::BurdinConfig::load(dir)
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
            "no registry configured: pass --registry <dir>, set BURDIN_REGISTRY, or configure [registry].default / [source.default]"
                .to_string(),
        );
    };
    let stripped = raw.strip_prefix("file://").unwrap_or(&raw);
    Ok(PathBuf::from(stripped))
}

/// Validates metadata, packages `dir`, and publishes it to the registry.
pub fn publish(dir: &Path, options: &PublishOptions) -> Result<PublishResult, String> {
    let manifest_path = dir.join("burdin.toml");
    let manifest = package::parse_manifest(&manifest_path)?;
    let Some(ref raw_version) = manifest.version else {
        return Err(format!("`{}` has no `[package] version`; a version is required to publish", manifest.name));
    };
    Version::parse(raw_version)
        .map_err(|e| format!("`{}` has invalid SemVer version `{raw_version}`: {e}", manifest.name))?;

    let packaged = archive::package(dir)?;

    if options.dry_run {
        return Ok(PublishResult {
            name: manifest.name,
            version: raw_version.clone(),
            checksum: packaged.checksum,
            dry_run: true,
        });
    }

    let _token = resolve_token(options.token.as_deref(), options.registry.as_deref())?;
    let reg_dir = resolve_registry_dir(options.registry.as_deref(), Some(dir))?;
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

    let description = extract_description(&manifest_path);
    entries.push(IndexEntry {
        name: manifest.name.clone(),
        version: raw_version.clone(),
        checksum: packaged.checksum.clone(),
        description,
        yanked: false,
        archive: format!("archives/{archive_name}"),
    });
    write_index_file(&index_file, &entries)?;

    Ok(PublishResult { name: manifest.name, version: raw_version.clone(), checksum: packaged.checksum, dry_run: false })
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

fn extract_description(manifest_path: &Path) -> Option<String> {
    let text = std::fs::read_to_string(manifest_path).ok()?;
    let mut in_package = false;
    for raw in text.lines() {
        let line = raw.trim();
        if line.starts_with('[') && line.ends_with(']') {
            in_package = line == "[package]";
            continue;
        }
        if in_package
            && let Some((k, v)) = line.split_once('=')
            && k.trim() == "description"
        {
            let v = v.trim();
            if v.starts_with('"') && v.ends_with('"') && v.len() >= 2 {
                return Some(v[1..v.len() - 1].to_string());
            }
        }
    }
    None
}

fn escape_toml(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}
