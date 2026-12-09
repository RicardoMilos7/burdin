//! Project and user configuration (`.burdin/config.toml`) and `BURDIN_*` environment variables (issue #351).
//!
//! Precedence (highest to lowest):
//! 1. CLI flags (`--target-dir`, `-j`/`--jobs`, `--offline`, `--registry`, `--color`/`--no-color`, `--token`)
//! 2. Environment variables (`BURDIN_TARGET_DIR`, `BURDIN_JOBS`, `BURDIN_OFFLINE`, `BURDIN_REGISTRY`,
//!    `BURDIN_COLOR` / `NO_COLOR`, `BURDIN_REGISTRY_TOKEN`)
//! 3. Explicit config file (`BURDIN_CONFIG`)
//! 4. Project config (`<dir>/.burdin/config.toml`, walking up to the workspace root when in a workspace)
//! 5. User config (`<BURDIN_HOME>/config.toml`)
//! 6. Built-in defaults

use std::path::{Path, PathBuf};

/// Parsed `[build]`, `[net]`, `[term]`, and `[registry]` settings from `.burdin/config.toml` and `<BURDIN_HOME>/config.toml`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BurdinConfig {
    /// `[build].target-dir`: resolved target directory path.
    pub target_dir: Option<PathBuf>,
    /// `[build].jobs`: default parallelism (`>= 1`).
    pub jobs: Option<usize>,
    /// `[net].offline`: default offline mode.
    pub offline: Option<bool>,
    /// `[term].color`: `"auto"`, `"always"`, or `"never"`.
    pub color: Option<String>,
    /// `[registry].default`: default registry URL or local directory.
    pub registry: Option<String>,
    /// `[registry].token`: optional registry token.
    pub registry_token: Option<String>,
}

impl BurdinConfig {
    /// Loads configuration for a project or working directory `dir`, merging user config (`<BURDIN_HOME>/config.toml`)
    /// with project config (`<root>/.burdin/config.toml`), or reading `BURDIN_CONFIG` alone when set.
    pub fn load(dir: &Path) -> Result<Self, String> {
        if let Some(env_path) = std::env::var_os("BURDIN_CONFIG").filter(|v| !v.is_empty()) {
            let path = PathBuf::from(env_path);
            if !path.is_file() {
                return Err(format!("BURDIN_CONFIG points to {}, which does not exist", path.display()));
            }
            return Self::parse_file(&path);
        }

        let mut merged = Self::default();

        // 1. User config (`<BURDIN_HOME>/config.toml`)
        if let Some(home) = burdin_home_dir() {
            let user_cfg = home.join("config.toml");
            if user_cfg.is_file() {
                merged = Self::parse_file(&user_cfg)?;
            }
        }

        // 2. Project config: walk from `dir` up to workspace root (or `dir` itself).
        if let Some(project_cfg) = find_project_config(dir) {
            let proj = Self::parse_file(&project_cfg)?;
            merged.merge_from(proj);
        }

        Ok(merged)
    }

    /// Best-effort load: returns defaults if a config file is missing or cannot be read.
    pub fn load_or_default(dir: &Path) -> Self {
        Self::load(dir).unwrap_or_default()
    }

    /// Overlays `higher` precedence settings on top of `self`.
    pub fn merge_from(&mut self, higher: Self) {
        if higher.target_dir.is_some() {
            self.target_dir = higher.target_dir;
        }
        if higher.jobs.is_some() {
            self.jobs = higher.jobs;
        }
        if higher.offline.is_some() {
            self.offline = higher.offline;
        }
        if higher.color.is_some() {
            self.color = higher.color;
        }
        if higher.registry.is_some() {
            self.registry = higher.registry;
        }
        if higher.registry_token.is_some() {
            self.registry_token = higher.registry_token;
        }
    }

    /// Parses one `config.toml` file, resolving relative `target-dir` paths against the project root
    /// (the parent of `.burdin/` for `<root>/.burdin/config.toml`, or the config's directory otherwise).
    pub fn parse_file(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        let base = if path.parent().and_then(|p| p.file_name()).and_then(|n| n.to_str()) == Some(".burdin") {
            path.parent().and_then(|p| p.parent()).unwrap_or_else(|| Path::new("."))
        } else {
            path.parent().unwrap_or_else(|| Path::new("."))
        };
        Self::parse_text(&text, base, path)
    }

    /// Parses TOML text for `[build]`, `[net]`, `[term]`, and `[registry]` sections.
    /// Unknown sections (such as `[source.*]`) are ignored so one `.burdin/config.toml` can hold all settings.
    pub fn parse_text(text: &str, base_dir: &Path, path: &Path) -> Result<Self, String> {
        let mut cfg = Self::default();
        let mut section: Option<&str> = None;

        for (idx, raw) in text.lines().enumerate() {
            let line_no = idx + 1;
            let line = strip_comment(raw).trim();
            if line.is_empty() {
                continue;
            }
            if line.starts_with('[') && line.ends_with(']') {
                let header = line[1..line.len() - 1].trim();
                section = match header {
                    "build" => Some("build"),
                    "net" => Some("net"),
                    "term" => Some("term"),
                    "registry" => Some("registry"),
                    _ => None,
                };
                continue;
            }
            let Some(sec) = section else {
                continue;
            };
            let Some((key, val)) = line.split_once('=') else {
                return Err(format!("{}:{line_no}: expected `key = value`", path.display()));
            };
            let key = key.trim();
            let val = val.trim();

            match (sec, key) {
                ("build", "target-dir" | "target_dir") => {
                    let s = parse_string(val)
                        .ok_or_else(|| format!("{}:{line_no}: `target-dir` must be a string", path.display()))?;
                    let p = PathBuf::from(s);
                    cfg.target_dir = Some(if p.is_absolute() { p } else { base_dir.join(p) });
                }
                ("build", "jobs") => {
                    let n: usize = val
                        .parse()
                        .map_err(|_| format!("{}:{line_no}: `jobs` must be a positive integer", path.display()))?;
                    if n == 0 {
                        return Err(format!("{}:{line_no}: `jobs` must be at least 1", path.display()));
                    }
                    cfg.jobs = Some(n);
                }
                ("net", "offline") => {
                    let b = parse_bool(val)
                        .ok_or_else(|| format!("{}:{line_no}: `offline` must be `true` or `false`", path.display()))?;
                    cfg.offline = Some(b);
                }
                ("term", "color") => {
                    let s = parse_string(val)
                        .ok_or_else(|| format!("{}:{line_no}: `color` must be a string", path.display()))?;
                    if !matches!(s.as_str(), "auto" | "always" | "never") {
                        return Err(format!(
                            "{}:{line_no}: `color` must be `auto`, `always`, or `never`",
                            path.display()
                        ));
                    }
                    cfg.color = Some(s);
                }
                ("registry", "default") => {
                    let s = parse_string(val)
                        .ok_or_else(|| format!("{}:{line_no}: `default` must be a string", path.display()))?;
                    let p = PathBuf::from(&s);
                    if !s.contains("://") && !p.is_absolute() {
                        cfg.registry = Some(base_dir.join(p).display().to_string());
                    } else {
                        cfg.registry = Some(s);
                    }
                }
                ("registry", "token") => {
                    let s = parse_string(val)
                        .ok_or_else(|| format!("{}:{line_no}: `token` must be a string", path.display()))?;
                    cfg.registry_token = Some(s);
                }
                _ => {}
            }
        }

        Ok(cfg)
    }

    /// Resolves effective target directory: `BURDIN_TARGET_DIR`, then config `[build].target-dir`, then `default`.
    pub fn effective_target_dir(&self, default: PathBuf) -> PathBuf {
        if let Some(env_dir) = std::env::var_os("BURDIN_TARGET_DIR").filter(|v| !v.is_empty()) {
            return PathBuf::from(env_dir);
        }
        if let Some(ref cfg_dir) = self.target_dir {
            return cfg_dir.clone();
        }
        default
    }

    /// Resolves effective jobs: CLI `-j`, then `BURDIN_JOBS`, then config `[build].jobs`, then 0 (auto).
    pub fn effective_jobs(&self, cli_jobs: Option<usize>) -> usize {
        if let Some(n) = cli_jobs {
            return n;
        }
        if let Some(n) = crate::env_jobs() {
            return n;
        }
        self.jobs.unwrap_or(0)
    }

    /// Resolves effective offline mode: CLI `--offline`, then `BURDIN_OFFLINE`, then config `[net].offline`, then `false`.
    pub fn effective_offline(&self, cli_offline: bool) -> bool {
        if cli_offline {
            return true;
        }
        if let Some(env_val) = env_bool("BURDIN_OFFLINE") {
            return env_val;
        }
        self.offline.unwrap_or(false)
    }

    /// Resolves effective color setting from `BURDIN_COLOR`, then config `[term].color`.
    /// Returns `None` if neither is set (caller then applies `NO_COLOR` / terminal auto-detection).
    pub fn env_or_config_color(&self) -> Option<String> {
        if let Ok(val) = std::env::var("BURDIN_COLOR") {
            let trimmed = val.trim().to_ascii_lowercase();
            if matches!(trimmed.as_str(), "auto" | "always" | "never") {
                return Some(trimmed);
            }
        }
        self.color.clone()
    }
}

/// Parses a boolean environment variable (`1`/`true`/`yes`/`on` => `true`, `0`/`false`/`no`/`off` => `false`).
pub fn env_bool(name: &str) -> Option<bool> {
    let val = std::env::var(name).ok()?;
    match val.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// Finds `<dir>/.burdin/config.toml`, checking `dir` first and then the workspace root if in a workspace.
fn find_project_config(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join(".burdin").join("config.toml");
    if direct.is_file() {
        return Some(direct);
    }
    if let Ok(Some(root)) = crate::workspace::root_of(dir) {
        let ws = root.join(".burdin").join("config.toml");
        if ws.is_file() {
            return Some(ws);
        }
    }
    None
}

/// Returns the Burdin home directory (`BURDIN_HOME`, or platform default).
fn burdin_home_dir() -> Option<PathBuf> {
    if let Some(home) = std::env::var_os("BURDIN_HOME").filter(|v| !v.is_empty()) {
        return Some(PathBuf::from(home));
    }
    if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(|p| PathBuf::from(p).join("burdin"))
    } else if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library/Application Support/burdin"))
    } else {
        std::env::var_os("XDG_DATA_HOME")
            .filter(|v| !v.is_empty())
            .map(|x| PathBuf::from(x).join("burdin"))
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share/burdin")))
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
        match ch {
            '\\' if in_quotes => escaped = true,
            '"' => in_quotes = !in_quotes,
            '#' if !in_quotes => return &line[..i],
            _ => {}
        }
    }
    line
}

fn parse_string(val: &str) -> Option<String> {
    if val.starts_with('"') && val.ends_with('"') && val.len() >= 2 {
        let inner = &val[1..val.len() - 1];
        let mut out = String::with_capacity(inner.len());
        let mut chars = inner.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                match chars.next()? {
                    '\\' => out.push('\\'),
                    '"' => out.push('"'),
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    other => out.push(other),
                }
            } else {
                out.push(c);
            }
        }
        Some(out)
    } else {
        None
    }
}

fn parse_bool(val: &str) -> Option<bool> {
    match val {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_all_sections_and_ignores_source() {
        let text = r#"
[build]
target-dir = "out/target"
jobs = 3

[net]
offline = true

[term]
color = "never"

[registry]
default = "local-reg"
token = "tok-123"

[source.default]
replace-with = "vendored"
"#;
        let base = Path::new("/proj");
        let cfg = BurdinConfig::parse_text(text, base, Path::new("/proj/.burdin/config.toml")).unwrap();
        assert_eq!(cfg.target_dir, Some(base.join("out/target")));
        assert_eq!(cfg.jobs, Some(3));
        assert_eq!(cfg.offline, Some(true));
        assert_eq!(cfg.color.as_deref(), Some("never"));
        assert_eq!(cfg.registry, Some(base.join("local-reg").display().to_string()));
        assert_eq!(cfg.registry_token.as_deref(), Some("tok-123"));
    }

    #[test]
    fn merge_overlays_only_set_fields() {
        let mut user = BurdinConfig {
            target_dir: Some(PathBuf::from("/user/target")),
            jobs: Some(2),
            offline: Some(false),
            color: Some("always".to_string()),
            registry: Some("/user/reg".to_string()),
            registry_token: None,
        };
        let project = BurdinConfig {
            target_dir: None,
            jobs: Some(8),
            offline: Some(true),
            color: None,
            registry: None,
            registry_token: None,
        };
        user.merge_from(project);
        assert_eq!(user.target_dir, Some(PathBuf::from("/user/target")));
        assert_eq!(user.jobs, Some(8));
        assert_eq!(user.offline, Some(true));
        assert_eq!(user.color.as_deref(), Some("always"));
        assert_eq!(user.registry.as_deref(), Some("/user/reg"));
    }

    #[test]
    fn rejects_invalid_values() {
        let base = Path::new("/proj");
        let p = Path::new("/proj/.burdin/config.toml");
        assert!(BurdinConfig::parse_text("[build]\njobs = 0\n", base, p).is_err());
        assert!(BurdinConfig::parse_text("[net]\noffline = \"yes\"\n", base, p).is_err());
        assert!(BurdinConfig::parse_text("[term]\ncolor = \"rainbow\"\n", base, p).is_err());
    }
}
