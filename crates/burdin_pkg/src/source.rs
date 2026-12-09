//! Source replacement and registry mirrors (`spec/packages.md`, PKG43).
//!
//! Configuration is read from (in order of precedence):
//! 1. `BURDIN_CONFIG` environment variable (if set, path to a TOML file);
//! 2. `<project-or-workspace-root>/.burdin/config.toml`;
//! 3. `<BURDIN_HOME>/config.toml`.
//!
//! Example `.burdin/config.toml`:
//! ```toml
//! [source."https://example.com/colors.git"]
//! replace-with = "vendored"
//!
//! [source.vendored]
//! directory = "vendor"
//! ```
//! or:
//! ```toml
//! [source."https://example.com/colors.git"]
//! replace-with = "mirror"
//!
//! [source.mirror]
//! git = "/path/to/mirror/colors.git"
//! ```
//! or:
//! ```toml
//! [source.default]
//! replace-with = "local-reg"
//!
//! [source.local-reg]
//! registry = "/path/to/registry"
//! ```

use crate::cache::burdin_home;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One `[source.<name>]` table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceEntry {
    pub replace_with: Option<String>,
    pub directory: Option<PathBuf>,
    pub git: Option<String>,
    pub registry: Option<String>,
}

/// What a source resolves to after following `replace-with` chains.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Replacement {
    /// Read packages from a local vendored directory (`<dir>/<package-name>`).
    Directory(PathBuf),
    /// Fetch from an alternate git URL (mirror).
    Git(String),
    /// Use an alternate registry URL or directory.
    Registry(String),
}

/// Loaded source replacement configuration.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SourceConfig {
    pub sources: BTreeMap<String, SourceEntry>,
}

impl SourceConfig {
    /// Loads source configuration for a project rooted at `root`.
    pub fn load(root: &Path) -> Result<Self, String> {
        if let Some(env_path) = std::env::var_os("BURDIN_CONFIG") {
            let path = PathBuf::from(env_path);
            if path.is_file() {
                return Self::parse_file(&path);
            }
            return Err(format!("BURDIN_CONFIG points to {}, which does not exist", path.display()));
        }
        let project_cfg = root.join(".burdin").join("config.toml");
        if project_cfg.is_file() {
            return Self::parse_file(&project_cfg);
        }
        if let Ok(home) = burdin_home() {
            let home_cfg = home.join("config.toml");
            if home_cfg.is_file() {
                return Self::parse_file(&home_cfg);
            }
        }
        Ok(Self::default())
    }

    /// Parses a `config.toml` file, resolving relative `directory` paths against the config's project root.
    pub fn parse_file(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        // If the config is `<root>/.burdin/config.toml`, resolve relative paths against `<root>`.
        let base = if path.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) == Some(".burdin") {
            path.parent().and_then(|p| p.parent()).unwrap_or_else(|| Path::new("."))
        } else {
            path.parent().unwrap_or_else(|| Path::new("."))
        };
        Self::parse_text(&text, base, path)
    }

    pub fn parse_text(text: &str, base_dir: &Path, path: &Path) -> Result<Self, String> {
        let mut sources: BTreeMap<String, SourceEntry> = BTreeMap::new();
        let mut current: Option<String> = None;
        for (idx, raw) in text.lines().enumerate() {
            let line_no = idx + 1;
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                let header = line[1..line.len() - 1].trim();
                if let Some(rest) = header.strip_prefix("source.") {
                    let name = unquote_header(rest.trim())
                        .ok_or_else(|| format!("{}:{line_no}: invalid [source] header", path.display()))?;
                    current = Some(name.clone());
                    sources.entry(name).or_default();
                } else {
                    current = None;
                }
                continue;
            }
            let Some(ref name) = current else {
                continue;
            };
            let Some((key, val)) = line.split_once('=') else {
                return Err(format!("{}:{line_no}: expected `key = value`", path.display()));
            };
            let key = key.trim();
            let val = parse_string(val.trim())
                .ok_or_else(|| format!("{}:{line_no}: expected a quoted string for `{key}`", path.display()))?;
            let entry = sources.entry(name.clone()).or_default();
            match key {
                "replace-with" => entry.replace_with = Some(val),
                "directory" => {
                    let p = PathBuf::from(&val);
                    entry.directory = Some(if p.is_absolute() { p } else { base_dir.join(p) });
                }
                "git" => entry.git = Some(val),
                "registry" => entry.registry = Some(val),
                _ => {}
            }
        }
        Ok(Self { sources })
    }

    /// Resolves any replacement configured for `source_name` (e.g. a git URL or `"default"`).
    pub fn resolve(&self, source_name: &str) -> Result<Option<Replacement>, String> {
        let mut current = source_name;
        let mut seen = Vec::new();
        for _ in 0..16 {
            let Some(entry) = self.sources.get(current) else {
                return Ok(None);
            };
            if let Some(ref next) = entry.replace_with {
                if seen.iter().any(|s| s == next) {
                    return Err(format!("source replacement cycle involving `{next}`"));
                }
                seen.push(current.to_string());
                current = next.as_str();
                continue;
            }
            if let Some(ref dir) = entry.directory {
                return Ok(Some(Replacement::Directory(dir.clone())));
            }
            if let Some(ref git) = entry.git {
                return Ok(Some(Replacement::Git(git.clone())));
            }
            if let Some(ref reg) = entry.registry {
                return Ok(Some(Replacement::Registry(reg.clone())));
            }
            return Ok(None);
        }
        Err(format!("source replacement chain for `{source_name}` is too deep"))
    }
}

fn strip_comment(line: &str) -> &str {
    let mut in_quotes = false;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quotes {
            escaped = true;
        } else if ch == '"' {
            in_quotes = !in_quotes;
        } else if ch == '#' && !in_quotes {
            return &line[..i];
        }
    }
    line
}

fn unquote_header(s: &str) -> Option<String> {
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        parse_string(s)
    } else if !s.is_empty() && !s.contains('"') {
        Some(s.to_string())
    } else {
        None
    }
}

fn parse_string(s: &str) -> Option<String> {
    if !(s.starts_with('"') && s.ends_with('"') && s.len() >= 2) {
        return None;
    }
    let inner = &s[1..s.len() - 1];
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next()? {
                '\\' => out.push('\\'),
                '"' => out.push('"'),
                'n' => out.push('\n'),
                't' => out.push('\t'),
                other => {
                    out.push('\\');
                    out.push(other);
                }
            }
        } else {
            out.push(ch);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_source_replacement_and_mirrors() {
        let text = r#"
[source."https://example.com/colors.git"]
replace-with = "vendored"

[source.vendored]
directory = "vendor"

[source.default]
replace-with = "local-reg"

[source.local-reg]
registry = "/tmp/reg"
"#;
        let cfg = SourceConfig::parse_text(text, Path::new("/proj"), Path::new("/proj/.burdin/config.toml")).unwrap();
        assert_eq!(
            cfg.resolve("https://example.com/colors.git").unwrap(),
            Some(Replacement::Directory(PathBuf::from("/proj/vendor")))
        );
        assert_eq!(cfg.resolve("default").unwrap(), Some(Replacement::Registry("/tmp/reg".to_string())));
        assert_eq!(cfg.resolve("unknown").unwrap(), None);
    }

    #[test]
    fn detects_replacement_cycle() {
        let text = r#"
[source.a]
replace-with = "b"
[source.b]
replace-with = "a"
"#;
        let cfg = SourceConfig::parse_text(text, Path::new("/proj"), Path::new("config.toml")).unwrap();
        assert!(cfg.resolve("a").unwrap_err().contains("cycle"));
    }
}
